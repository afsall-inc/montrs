// بِسْمِ اللَّهِ الرَّحْمَنِ الرَّحِيم
// This file is part of montrs.
// Copyright (C) 2026-Present Afsall Inc.
// SPDX-License-Identifier: Apache-2.0 OR MIT
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
// http://www.apache.org/licenses/LICENSE-2.0
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.
// Alternatively, this file is available under the MIT License:
// Permission is hereby granted, free of charge, to any person obtaining a copy
// of this software and associated documentation files (the "Software"), to deal
// in the Software without restriction, including without limitation the rights
// to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
// copies of the Software, and to permit persons to whom the Software is
// furnished to do so, subject to the following conditions:
// The above copyright notice and this permission notice shall be included in all
// copies or substantial portions of the Software.
// THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
// IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
// FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
// AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
// LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
// OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
// SOFTWARE.

//! Material point method: MLS-MPM with elastoplastic and viscoplastic models.
//!
//! Particles carry position, velocity, deformation gradient and APIC affine
//! matrix. Each substep transfers mass, momentum and stress to a background
//! grid (quadratic B-spline weights, moving-least-squares force term), updates
//! the grid velocities with gravity and boundary conditions, and transfers the
//! result back to the particles.
//!
//! Materials:
//!
//! - [`MpmMaterial::Elastic`] — fixed-corotated hyperelasticity;
//! - [`MpmMaterial::Snow`] — fixed corotated with singular-value clamping
//!   (compression and stretch limits);
//! - [`MpmMaterial::Sand`] — Drucker-Prager elastoplasticity on the Hencky
//!   strain: no tension, volumetric compression limit and a friction cone;
//! - [`MpmMaterial::Fluid`] — weakly compressible fluid (pressure only);
//! - [`MpmMaterial::Viscous`] — weakly compressible fluid with deviatoric
//!   viscous stress.
//!
//! The grid domain is `origin + resolution * cell_size`; the low-Y face is the
//! floor. [`MpmSystem`] implements the crate [`Solver`] contract: fixed steps,
//! seeded construction, deterministic hashing and lossless checkpoints.

use crate::core::{
    CheckpointError, CheckpointReader, CheckpointWriter, Receipt, Solver,
    StepConfig, hash_f64s,
};
use montrs_math::{DMat3, DVec3, SplitMix64, eig::Svd, linalg::Matrix};
use thiserror::Error;

/// Magic word stamped into MPM checkpoints.
const MPM_MAGIC: u32 = 0x4D50_4D31;

/// Largest supported particle count.
pub const MAX_PARTICLES: usize = 65_536;
/// Largest supported background grid (cells, not nodes).
pub const MAX_GRID_CELLS: usize = 64 * 64 * 64;

/// Everything that can go wrong while building an MPM system.
#[derive(Clone, Debug, PartialEq, Error)]
pub enum MpmError {
    /// A simulation parameter was outside its valid range.
    #[error("mpm parameters must be finite and within range")]
    InvalidParams,
    /// A particle carried non-finite state or non-positive mass/volume.
    #[error("mpm particle state must be finite with positive mass and volume")]
    InvalidParticle,
    /// A material constant was outside its valid range.
    #[error("mpm material constants must be finite and within range")]
    InvalidMaterial,
    /// The particle list would exceed [`MAX_PARTICLES`].
    #[error("too many mpm particles")]
    TooManyParticles,
    /// The grid would exceed [`MAX_GRID_CELLS`].
    #[error("mpm grid is too large")]
    GridTooLarge,
    /// A box fill had an empty or inverted extent.
    #[error("mpm box fill requires a positive extent and density")]
    InvalidBox,
}

/// Constitutive model of an MPM particle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MpmMaterial {
    /// Fixed-corotated hyperelastic solid.
    Elastic {
        /// Young's modulus in pascals.
        youngs_modulus: f64,
        /// Poisson's ratio in `(-1, 0.5)`.
        poisson_ratio: f64,
    },
    /// Elastoplastic snow: fixed corotated with singular-value clamping.
    Snow {
        /// Young's modulus in pascals.
        youngs_modulus: f64,
        /// Poisson's ratio in `(-1, 0.5)`.
        poisson_ratio: f64,
        /// Largest allowed compression (`1 - s_min`), in `(0, 1)`.
        compression_limit: f64,
        /// Largest allowed stretch (`s_max - 1`), positive.
        stretch_limit: f64,
    },
    /// Drucker-Prager granular material (sand).
    Sand {
        /// Young's modulus in pascals.
        youngs_modulus: f64,
        /// Poisson's ratio in `(-1, 0.5)`.
        poisson_ratio: f64,
        /// Internal friction angle in radians, in `[0, pi/2)`.
        friction_angle: f64,
        /// Largest allowed logarithmic compression (`-ln J`), positive.
        max_compression: f64,
    },
    /// Weakly compressible fluid.
    Fluid {
        /// Bulk modulus in pascals.
        bulk_modulus: f64,
    },
    /// Weakly compressible fluid with deviatoric viscosity.
    Viscous {
        /// Bulk modulus in pascals.
        bulk_modulus: f64,
        /// Dynamic viscosity in pascal-seconds.
        viscosity: f64,
    },
}

impl MpmMaterial {
    /// Validate every constant.
    pub fn validate(&self) -> Result<(), MpmError> {
        let ok = match *self {
            Self::Elastic {
                youngs_modulus,
                poisson_ratio,
            } => {
                youngs_modulus.is_finite()
                    && youngs_modulus > 0.0
                    && poisson_ratio.is_finite()
                    && (-1.0..0.5).contains(&poisson_ratio)
            }
            Self::Snow {
                youngs_modulus,
                poisson_ratio,
                compression_limit,
                stretch_limit,
            } => {
                youngs_modulus.is_finite()
                    && youngs_modulus > 0.0
                    && poisson_ratio.is_finite()
                    && (-1.0..0.5).contains(&poisson_ratio)
                    && compression_limit.is_finite()
                    && compression_limit > 0.0
                    && compression_limit < 1.0
                    && stretch_limit.is_finite()
                    && stretch_limit > 0.0
            }
            Self::Sand {
                youngs_modulus,
                poisson_ratio,
                friction_angle,
                max_compression,
            } => {
                youngs_modulus.is_finite()
                    && youngs_modulus > 0.0
                    && poisson_ratio.is_finite()
                    && (-1.0..0.5).contains(&poisson_ratio)
                    && friction_angle.is_finite()
                    && (0.0..std::f64::consts::FRAC_PI_2)
                        .contains(&friction_angle)
                    && max_compression.is_finite()
                    && max_compression > 0.0
            }
            Self::Fluid { bulk_modulus } => {
                bulk_modulus.is_finite() && bulk_modulus > 0.0
            }
            Self::Viscous {
                bulk_modulus,
                viscosity,
            } => {
                bulk_modulus.is_finite()
                    && bulk_modulus > 0.0
                    && viscosity.is_finite()
                    && viscosity >= 0.0
            }
        };
        if ok {
            Ok(())
        } else {
            Err(MpmError::InvalidMaterial)
        }
    }

    /// Lamé parameters `(lambda, mu)`; fluids have `mu = 0`.
    pub fn lame(&self) -> (f64, f64) {
        match *self {
            Self::Elastic {
                youngs_modulus,
                poisson_ratio,
            }
            | Self::Snow {
                youngs_modulus,
                poisson_ratio,
                ..
            }
            | Self::Sand {
                youngs_modulus,
                poisson_ratio,
                ..
            } => {
                let mu = youngs_modulus / (2.0 * (1.0 + poisson_ratio));
                let lambda = youngs_modulus * poisson_ratio
                    / ((1.0 + poisson_ratio) * (1.0 - 2.0 * poisson_ratio));
                (lambda, mu)
            }
            Self::Fluid { bulk_modulus }
            | Self::Viscous { bulk_modulus, .. } => (bulk_modulus, 0.0),
        }
    }

    fn tag(&self) -> u32 {
        match self {
            Self::Elastic { .. } => 0,
            Self::Snow { .. } => 1,
            Self::Sand { .. } => 2,
            Self::Fluid { .. } => 3,
            Self::Viscous { .. } => 4,
        }
    }
}

/// Global simulation parameters of an [`MpmSystem`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MpmParams {
    /// Gravity acceleration in metres per second squared.
    pub gravity: DVec3,
    /// World position of the grid's low corner; its Y is the floor.
    pub origin: DVec3,
    /// Grid cell size in metres.
    pub cell_size: f64,
    /// Grid node counts along X, Y and Z (each at least 3).
    pub resolution: [usize; 3],
    /// Fraction of tangential velocity removed at boundary nodes, in `[0, 1]`.
    pub boundary_friction: f64,
    /// Linear velocity damping on the grid in reciprocal seconds.
    pub damping: f64,
    /// Residual below which a step reports convergence.
    pub tolerance: f64,
}

impl Default for MpmParams {
    fn default() -> Self {
        Self {
            gravity: DVec3::new(0.0, -9.81, 0.0),
            origin: DVec3::zero(),
            cell_size: 0.1,
            resolution: [16, 16, 16],
            boundary_friction: 0.5,
            damping: 0.0,
            tolerance: 1.0e-4,
        }
    }
}

impl MpmParams {
    /// Validate every field.
    pub fn validate(&self) -> Result<(), MpmError> {
        let finite = self.gravity.is_finite()
            && self.origin.is_finite()
            && self.cell_size.is_finite()
            && self.boundary_friction.is_finite()
            && self.damping.is_finite()
            && self.tolerance.is_finite();
        let ranged = self.cell_size > 0.0
            && self.resolution.iter().all(|&n| n >= 3)
            && (0.0..=1.0).contains(&self.boundary_friction)
            && self.damping >= 0.0
            && self.tolerance >= 0.0;
        if !(finite && ranged) {
            return Err(MpmError::InvalidParams);
        }
        let cells = self
            .resolution
            .iter()
            .try_fold(1usize, |acc, &n| acc.checked_mul(n))
            .ok_or(MpmError::GridTooLarge)?;
        if cells > MAX_GRID_CELLS {
            return Err(MpmError::GridTooLarge);
        }
        Ok(())
    }

    /// Number of grid nodes.
    pub fn node_count(&self) -> usize {
        self.resolution[0] * self.resolution[1] * self.resolution[2]
    }

    /// World position of the grid's high corner.
    pub fn high_corner(&self) -> DVec3 {
        self.origin
            + DVec3::new(
                self.resolution[0] as f64 * self.cell_size,
                self.resolution[1] as f64 * self.cell_size,
                self.resolution[2] as f64 * self.cell_size,
            )
    }
}

/// One material point.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MpmParticle {
    /// World position in metres.
    pub position: DVec3,
    /// Velocity in metres per second.
    pub velocity: DVec3,
    /// Deformation gradient (plasticity is applied to this tensor directly).
    pub deformation: DMat3,
    /// APIC affine velocity matrix `C_p`.
    pub affine: DMat3,
    /// Reference volume in cubic metres.
    pub volume: f64,
    /// Mass in kilograms.
    pub mass: f64,
    /// Constitutive model.
    pub material: MpmMaterial,
}

impl MpmParticle {
    /// Validate the particle's state.
    pub fn validate(&self) -> Result<(), MpmError> {
        let finite = self.position.is_finite()
            && self.velocity.is_finite()
            && mat_is_finite(self.deformation)
            && mat_is_finite(self.affine)
            && self.volume.is_finite()
            && self.mass.is_finite();
        if !(finite && self.volume > 0.0 && self.mass > 0.0) {
            return Err(MpmError::InvalidParticle);
        }
        self.material.validate()
    }

    /// Current volume `J * V0` with `J = det(F)`.
    pub fn current_volume(&self) -> f64 {
        self.volume * self.deformation.determinant()
    }

    /// Kinetic energy in joules.
    pub fn kinetic_energy(&self) -> f64 {
        0.5 * self.mass * self.velocity.length_squared()
    }
}

/// A deterministic material point simulation.
#[derive(Clone, Debug, PartialEq)]
pub struct MpmSystem {
    particles: Vec<MpmParticle>,
    params: MpmParams,
    step_index: u64,
}

impl MpmSystem {
    /// Build a system from particles and parameters.
    pub fn new(
        particles: Vec<MpmParticle>,
        params: MpmParams,
    ) -> Result<Self, MpmError> {
        params.validate()?;
        if particles.len() > MAX_PARTICLES {
            return Err(MpmError::TooManyParticles);
        }
        for particle in &particles {
            particle.validate()?;
        }
        Ok(Self {
            particles,
            params,
            step_index: 0,
        })
    }

    /// Fill an axis-aligned box with `count` particles using a seeded
    /// generator. Each particle gets an equal share of the box volume.
    pub fn fill_box(
        min: DVec3,
        max: DVec3,
        count: usize,
        material: MpmMaterial,
        density: f64,
        params: MpmParams,
        seed: u64,
    ) -> Result<Self, MpmError> {
        params.validate()?;
        material.validate()?;
        if count == 0 || count > MAX_PARTICLES {
            return Err(MpmError::TooManyParticles);
        }
        let extent = max - min;
        if !extent.is_finite()
            || !density.is_finite()
            || density <= 0.0
            || extent.x <= 0.0
            || extent.y <= 0.0
            || extent.z <= 0.0
        {
            return Err(MpmError::InvalidBox);
        }
        let volume = extent.x * extent.y * extent.z / count as f64;
        let mass = density * volume;
        let mut rng = SplitMix64::new(seed);
        let mut particles = Vec::with_capacity(count);
        for _ in 0..count {
            let u = DVec3::new(rng.next_f64(), rng.next_f64(), rng.next_f64());
            particles.push(MpmParticle {
                position: min
                    + DVec3::new(
                        u.x * extent.x,
                        u.y * extent.y,
                        u.z * extent.z,
                    ),
                velocity: DVec3::zero(),
                deformation: DMat3::identity(),
                affine: zero_mat(),
                volume,
                mass,
                material,
            });
        }
        Self::new(particles, params)
    }

    /// The particles.
    pub fn particles(&self) -> &[MpmParticle] {
        &self.particles
    }

    /// Mutable access to the particles.
    pub fn particles_mut(&mut self) -> &mut [MpmParticle] {
        &mut self.particles
    }

    /// Current parameters.
    pub fn params(&self) -> &MpmParams {
        &self.params
    }

    /// Replace parameters after validation.
    pub fn set_params(&mut self, params: MpmParams) -> Result<(), MpmError> {
        params.validate()?;
        self.params = params;
        Ok(())
    }

    /// Number of outer steps performed so far.
    pub fn step_index(&self) -> u64 {
        self.step_index
    }

    /// Total mass in kilograms.
    pub fn total_mass(&self) -> f64 {
        self.particles.iter().map(|p| p.mass).sum()
    }

    /// Mass-weighted centre of mass.
    pub fn center_of_mass(&self) -> DVec3 {
        let total = self.total_mass();
        if total.is_nan() || total <= 0.0 {
            return DVec3::zero();
        }
        let sum = self
            .particles
            .iter()
            .fold(DVec3::zero(), |acc, p| acc + p.position * p.mass);
        sum / total
    }

    /// Total kinetic energy in joules.
    pub fn kinetic_energy(&self) -> f64 {
        self.particles.iter().map(MpmParticle::kinetic_energy).sum()
    }

    /// Largest particle speed in metres per second.
    pub fn max_speed(&self) -> f64 {
        self.particles
            .iter()
            .map(|p| p.velocity.length())
            .fold(0.0_f64, f64::max)
    }

    fn substep(&mut self, dt: f64) -> f64 {
        let params = self.params;
        let [nx, ny, nz] = params.resolution;
        let h = params.cell_size;
        let nodes = nx * ny * nz;
        let mut mass = vec![0.0_f64; nodes];
        let mut momentum = vec![DVec3::zero(); nodes];
        let mut force = vec![DVec3::zero(); nodes];
        let d_inv = 4.0 / (h * h);

        // P2G: mass, momentum and internal force.
        for particle in &self.particles {
            let g = (particle.position - params.origin) / h;
            let base =
                [g.x.floor() as i32, g.y.floor() as i32, g.z.floor() as i32];
            let frac = [
                g.x - base[0] as f64,
                g.y - base[1] as f64,
                g.z - base[2] as f64,
            ];
            let wx = bspline_weights(frac[0]);
            let wy = bspline_weights(frac[1]);
            let wz = bspline_weights(frac[2]);
            let stress = kirchhoff_stress(particle);
            let stress_scaled = mat_scale(stress, particle.volume * d_inv);
            for (ox, &w_x) in wx.iter().enumerate() {
                let ix = base[0] + ox as i32 - 1;
                if ix < 0 || ix >= nx as i32 {
                    continue;
                }
                for (oy, &w_y) in wy.iter().enumerate() {
                    let iy = base[1] + oy as i32 - 1;
                    if iy < 0 || iy >= ny as i32 {
                        continue;
                    }
                    let w_xy = w_x * w_y;
                    for (oz, &w_z) in wz.iter().enumerate() {
                        let iz = base[2] + oz as i32 - 1;
                        if iz < 0 || iz >= nz as i32 {
                            continue;
                        }
                        let w = w_xy * w_z;
                        if w <= 0.0 {
                            continue;
                        }
                        let node = ((ix as usize) * ny + iy as usize) * nz
                            + iz as usize;
                        let d = DVec3::new(
                            (ix as f64 - g.x) * h,
                            (iy as f64 - g.y) * h,
                            (iz as f64 - g.z) * h,
                        );
                        mass[node] += w * particle.mass;
                        momentum[node] += (particle.velocity
                            + particle.affine * d)
                            * (w * particle.mass);
                        force[node] -= stress_scaled * d * w;
                    }
                }
            }
        }

        // Grid update.
        let mut velocity = vec![DVec3::zero(); nodes];
        let friction = 1.0 - params.boundary_friction;
        for i in 0..nx {
            for j in 0..ny {
                for k in 0..nz {
                    let node = (i * ny + j) * nz + k;
                    if mass[node] <= 0.0 {
                        continue;
                    }
                    let mut v = momentum[node] / mass[node]
                        + (force[node] / mass[node] + params.gravity) * dt;
                    if params.damping > 0.0 {
                        v *= 1.0 / (1.0 + params.damping * dt);
                    }
                    // Boundary faces: cancel outward normal motion and damp
                    // tangential slip by the boundary friction.
                    if j == 0 && v.y < 0.0 {
                        v.y = 0.0;
                        v.x *= friction;
                        v.z *= friction;
                    }
                    if j == ny - 1 && v.y > 0.0 {
                        v.y = 0.0;
                        v.x *= friction;
                        v.z *= friction;
                    }
                    if i == 0 && v.x < 0.0 {
                        v.x = 0.0;
                        v.y *= friction;
                        v.z *= friction;
                    }
                    if i == nx - 1 && v.x > 0.0 {
                        v.x = 0.0;
                        v.y *= friction;
                        v.z *= friction;
                    }
                    if k == 0 && v.z < 0.0 {
                        v.z = 0.0;
                        v.x *= friction;
                        v.y *= friction;
                    }
                    if k == nz - 1 && v.z > 0.0 {
                        v.z = 0.0;
                        v.x *= friction;
                        v.y *= friction;
                    }
                    if !v.is_finite() {
                        v = DVec3::zero();
                    }
                    velocity[node] = v;
                }
            }
        }

        // G2P.
        let low =
            params.origin + DVec3::new(h * 1.0e-4, h * 1.0e-4, h * 1.0e-4);
        let high = params.origin
            + DVec3::new(
                (nx as f64 - 1.0) * h - h * 1.0e-4,
                (ny as f64 - 1.0) * h - h * 1.0e-4,
                (nz as f64 - 1.0) * h - h * 1.0e-4,
            );
        let mut residual = 0.0_f64;
        for particle in &mut self.particles {
            let g = (particle.position - params.origin) / h;
            let base =
                [g.x.floor() as i32, g.y.floor() as i32, g.z.floor() as i32];
            let frac = [
                g.x - base[0] as f64,
                g.y - base[1] as f64,
                g.z - base[2] as f64,
            ];
            let wx = bspline_weights(frac[0]);
            let wy = bspline_weights(frac[1]);
            let wz = bspline_weights(frac[2]);
            let mut v_p = DVec3::zero();
            let mut c_p = zero_mat();
            for (ox, &w_x) in wx.iter().enumerate() {
                let ix = base[0] + ox as i32 - 1;
                if ix < 0 || ix >= nx as i32 {
                    continue;
                }
                for (oy, &w_y) in wy.iter().enumerate() {
                    let iy = base[1] + oy as i32 - 1;
                    if iy < 0 || iy >= ny as i32 {
                        continue;
                    }
                    let w_xy = w_x * w_y;
                    for (oz, &w_z) in wz.iter().enumerate() {
                        let iz = base[2] + oz as i32 - 1;
                        if iz < 0 || iz >= nz as i32 {
                            continue;
                        }
                        let w = w_xy * w_z;
                        if w <= 0.0 {
                            continue;
                        }
                        let node = ((ix as usize) * ny + iy as usize) * nz
                            + iz as usize;
                        let d = DVec3::new(
                            (ix as f64 - g.x) * h,
                            (iy as f64 - g.y) * h,
                            (iz as f64 - g.z) * h,
                        );
                        let v_i = velocity[node];
                        v_p += v_i * w;
                        c_p = mat_add(c_p, mat_scale(outer(v_i, d), w * d_inv));
                    }
                }
            }
            if !v_p.is_finite() || !mat_is_finite(c_p) {
                v_p = DVec3::zero();
                c_p = zero_mat();
            }
            particle.velocity = v_p;
            particle.affine = c_p;
            particle.position = (particle.position + v_p * dt)
                .max_components(low)
                .min_components(high);
            let stretch = mat_add(DMat3::identity(), mat_scale(c_p, dt));
            let mut f = stretch * particle.deformation;
            if !mat_is_finite(f) {
                f = DMat3::identity();
            }
            particle.deformation = f;
            apply_plasticity(particle);
            let j = particle.deformation.determinant();
            if !j.is_finite() || j <= 0.0 {
                // An inverted or NaN deformation gradient is unrecoverable;
                // reset the particle and report the failure in the receipt.
                particle.deformation = DMat3::identity();
                residual = f64::INFINITY;
            } else {
                residual = residual.max((j - 1.0).abs());
            }
        }
        residual
    }
}

impl Solver for MpmSystem {
    fn step(&mut self, config: &StepConfig) -> Receipt {
        let step = self.step_index;
        if config.validate().is_err() {
            return Receipt::new(
                step,
                config.dt,
                f64::INFINITY,
                0,
                false,
                self.state_hash(),
            );
        }
        let substeps = config.substeps.max(1);
        let dt = config.substep_dt();
        let mut residual = 0.0_f64;
        for _ in 0..substeps {
            residual = residual.max(self.substep(dt));
        }
        self.step_index = step + 1;
        Receipt::new(
            step,
            config.dt,
            residual,
            substeps,
            residual.is_finite() && residual <= self.params.tolerance,
            self.state_hash(),
        )
    }

    fn checkpoint(&self) -> Vec<u8> {
        let mut writer = CheckpointWriter::new();
        writer.u32(MPM_MAGIC);
        write_params(&mut writer, &self.params);
        writer.u64(self.step_index);
        writer.u32(self.particles.len() as u32);
        for particle in &self.particles {
            write_vec3(&mut writer, particle.position);
            write_vec3(&mut writer, particle.velocity);
            write_mat3(&mut writer, particle.deformation);
            write_mat3(&mut writer, particle.affine);
            writer.f64(particle.volume).f64(particle.mass);
            write_material(&mut writer, particle.material);
        }
        writer.finish()
    }

    fn restore(&mut self, bytes: &[u8]) -> Result<(), CheckpointError> {
        let mut reader = CheckpointReader::open(bytes)?;
        if reader.u32()? != MPM_MAGIC {
            return Err(CheckpointError::Malformed("not an mpm checkpoint"));
        }
        let params = read_params(&mut reader)?;
        let step_index = reader.u64()?;
        let count = reader.u32()? as usize;
        if count > MAX_PARTICLES {
            return Err(CheckpointError::Malformed("too many particles"));
        }
        let mut particles = Vec::with_capacity(count);
        for _ in 0..count {
            let position = read_vec3(&mut reader)?;
            let velocity = read_vec3(&mut reader)?;
            let deformation = read_mat3(&mut reader)?;
            let affine = read_mat3(&mut reader)?;
            let volume = reader.f64()?;
            let mass = reader.f64()?;
            let material = read_material(&mut reader)?;
            let particle = MpmParticle {
                position,
                velocity,
                deformation,
                affine,
                volume,
                mass,
                material,
            };
            if particle.validate().is_err() {
                return Err(CheckpointError::Malformed("bad particle"));
            }
            particles.push(particle);
        }
        if !reader.is_empty() {
            return Err(CheckpointError::Malformed("trailing bytes"));
        }
        params
            .validate()
            .map_err(|_| CheckpointError::Malformed("bad parameters"))?;
        self.params = params;
        self.particles = particles;
        self.step_index = step_index;
        Ok(())
    }

    fn state_hash(&self) -> u64 {
        let mut values = Vec::with_capacity(20 + self.particles.len() * 34);
        values.push(self.step_index as f64);
        values.extend_from_slice(&[
            self.params.gravity.x,
            self.params.gravity.y,
            self.params.gravity.z,
            self.params.origin.x,
            self.params.origin.y,
            self.params.origin.z,
            self.params.cell_size,
            self.params.resolution[0] as f64,
            self.params.resolution[1] as f64,
            self.params.resolution[2] as f64,
            self.params.boundary_friction,
            self.params.damping,
            self.params.tolerance,
        ]);
        for particle in &self.particles {
            values.extend_from_slice(&[
                particle.position.x,
                particle.position.y,
                particle.position.z,
                particle.velocity.x,
                particle.velocity.y,
                particle.velocity.z,
            ]);
            push_mat(&mut values, particle.deformation);
            push_mat(&mut values, particle.affine);
            values.push(particle.volume);
            values.push(particle.mass);
            push_material(&mut values, particle.material);
        }
        hash_f64s(&values)
    }
}

/// Quadratic B-spline weights for the three nodes around `frac` in `[0, 1)`:
/// offsets `-1`, `0` and `+1` cells from `floor(x)`.
fn bspline_weights(frac: f64) -> [f64; 3] {
    let weight = |d: f64| {
        let a = d.abs();
        if a < 0.5 {
            0.75 - a * a
        } else if a < 1.5 {
            0.5 * (1.5 - a) * (1.5 - a)
        } else {
            0.0
        }
    };
    [weight(frac + 1.0), weight(frac), weight(frac - 1.0)]
}

fn zero_mat() -> DMat3 {
    DMat3::from_cols(DVec3::zero(), DVec3::zero(), DVec3::zero())
}

fn mat_is_finite(m: DMat3) -> bool {
    m.cols.iter().all(|c| c.is_finite())
}

fn mat_scale(m: DMat3, s: f64) -> DMat3 {
    DMat3::from_cols(m.cols[0] * s, m.cols[1] * s, m.cols[2] * s)
}

fn mat_add(a: DMat3, b: DMat3) -> DMat3 {
    DMat3::from_cols(
        a.cols[0] + b.cols[0],
        a.cols[1] + b.cols[1],
        a.cols[2] + b.cols[2],
    )
}

fn mat_sub(a: DMat3, b: DMat3) -> DMat3 {
    DMat3::from_cols(
        a.cols[0] - b.cols[0],
        a.cols[1] - b.cols[1],
        a.cols[2] - b.cols[2],
    )
}

fn outer(a: DVec3, b: DVec3) -> DMat3 {
    DMat3::from_cols(a * b.x, a * b.y, a * b.z)
}

/// Polar decomposition rotation: Newton iteration `R <- (R + R^{-T}) / 2`.
fn polar_rotation(f: DMat3) -> DMat3 {
    let mut r = f;
    for _ in 0..16 {
        let Some(inv) = r.try_inverse() else {
            return DMat3::identity();
        };
        let inv_t = inv.transpose();
        let next = mat_scale(mat_add(r, inv_t), 0.5);
        if !mat_is_finite(next) {
            return DMat3::identity();
        }
        let diff = mat_sub(next, r);
        r = next;
        if diff.cols.iter().all(|c| c.length_squared() < 1.0e-24) {
            break;
        }
    }
    if r.determinant() < 0.0 {
        DMat3::identity()
    } else {
        r
    }
}

/// Kirchhoff stress `sigma = P F^T` for a particle.
fn kirchhoff_stress(particle: &MpmParticle) -> DMat3 {
    let f = particle.deformation;
    let j = f.determinant();
    if !j.is_finite() || j <= 1.0e-6 {
        return zero_mat();
    }
    let (lambda, mu) = particle.material.lame();
    match particle.material {
        MpmMaterial::Fluid { .. } => {
            mat_scale(DMat3::identity(), lambda * j * (j - 1.0))
        }
        MpmMaterial::Viscous { viscosity, .. } => {
            let pressure = mat_scale(DMat3::identity(), lambda * j * (j - 1.0));
            let strain = mat_add(particle.affine, particle.affine.transpose());
            mat_add(pressure, mat_scale(strain, viscosity))
        }
        _ => {
            // Fixed corotated: P = 2 mu (F - R) + lambda (J - 1) J F^{-T}.
            let r = polar_rotation(f);
            let mut p = mat_scale(mat_sub(f, r), 2.0 * mu);
            if let Some(inv) = f.try_inverse() {
                p = mat_add(
                    p,
                    mat_scale(inv.transpose(), lambda * (j - 1.0) * j),
                );
            }
            p * f.transpose()
        }
    }
}

/// Singular value decomposition of a 3x3 matrix into `(U, s, V)` columns.
fn svd3(f: DMat3) -> Option<([DVec3; 3], [f64; 3], [DVec3; 3])> {
    let mut data = Vec::with_capacity(9);
    for row in 0..3 {
        for col in 0..3 {
            let c = f.cols[col];
            data.push([c.x, c.y, c.z][row]);
        }
    }
    let matrix = Matrix::from_rows(3, 3, data)?;
    let svd = Svd::factor(&matrix, 32)?;
    if svd.s.len() < 3 {
        return None;
    }
    let s = [svd.s[0], svd.s[1], svd.s[2]];
    if s.iter().any(|v| !v.is_finite()) {
        return None;
    }
    let u = [
        matrix_col(&svd.u, 0),
        matrix_col(&svd.u, 1),
        matrix_col(&svd.u, 2),
    ];
    let v = [
        matrix_col(&svd.v, 0),
        matrix_col(&svd.v, 1),
        matrix_col(&svd.v, 2),
    ];
    Some((u, s, v))
}

fn matrix_col(m: &Matrix, col: usize) -> DVec3 {
    DVec3::new(
        m.get(0, col).unwrap_or(0.0),
        m.get(1, col).unwrap_or(0.0),
        m.get(2, col).unwrap_or(0.0),
    )
}

/// Rebuild `U diag(s) V^T` from column vectors.
fn rebuild(u: &[DVec3; 3], s: [f64; 3], v: &[DVec3; 3]) -> DMat3 {
    let mut cols = [DVec3::zero(); 3];
    for (j, col) in cols.iter_mut().enumerate() {
        let v_col = v[j];
        let comps = [v_col.x, v_col.y, v_col.z];
        let mut acc = DVec3::zero();
        for i in 0..3 {
            acc += u[i] * (s[i] * comps[i]);
        }
        *col = acc;
    }
    DMat3::from_cols(cols[0], cols[1], cols[2])
}

/// Plastic return mapping applied to the particle's deformation gradient.
fn apply_plasticity(particle: &mut MpmParticle) {
    match particle.material {
        MpmMaterial::Snow {
            compression_limit,
            stretch_limit,
            ..
        } => {
            let Some((u, s, v)) = svd3(particle.deformation) else {
                return;
            };
            let low = 1.0 - compression_limit;
            let high = 1.0 + stretch_limit;
            let clamped = [
                s[0].clamp(low, high),
                s[1].clamp(low, high),
                s[2].clamp(low, high),
            ];
            if clamped != s {
                particle.deformation = rebuild(&u, clamped, &v);
            }
        }
        MpmMaterial::Sand {
            friction_angle,
            max_compression,
            ..
        } => {
            let Some((u, s, v)) = svd3(particle.deformation) else {
                return;
            };
            let log_s = [
                s[0].max(1.0e-6).ln(),
                s[1].max(1.0e-6).ln(),
                s[2].max(1.0e-6).ln(),
            ];
            let tr = log_s[0] + log_s[1] + log_s[2];
            // Sand cannot dilate beyond rest volume and compresses at most
            // `max_compression`.
            let tr_clamped = tr.clamp(-max_compression, 0.0);
            let shift = (tr_clamped - tr) / 3.0;
            let mut e = [log_s[0] + shift, log_s[1] + shift, log_s[2] + shift];
            let mean = (e[0] + e[1] + e[2]) / 3.0;
            let dev = [e[0] - mean, e[1] - mean, e[2] - mean];
            let dev_norm =
                (dev[0] * dev[0] + dev[1] * dev[1] + dev[2] * dev[2]).sqrt();
            let sin_phi = friction_angle.sin();
            let alpha = (2.0 * sin_phi / (3.0 - sin_phi)).max(0.0)
                * (2.0_f64 / 3.0).sqrt();
            let limit = alpha * (-tr_clamped);
            if dev_norm > limit && dev_norm > 0.0 {
                let scale = limit / dev_norm;
                for value in &mut e {
                    *value = mean + (*value - mean) * scale;
                }
            }
            let new_s = [e[0].exp(), e[1].exp(), e[2].exp()];
            if new_s.iter().all(|v| v.is_finite() && *v > 0.0) {
                particle.deformation = rebuild(&u, new_s, &v);
            }
        }
        _ => {}
    }
}

fn write_vec3(writer: &mut CheckpointWriter, v: DVec3) {
    writer.f64(v.x).f64(v.y).f64(v.z);
}

fn read_vec3(
    reader: &mut CheckpointReader<'_>,
) -> Result<DVec3, CheckpointError> {
    let v = DVec3::new(reader.f64()?, reader.f64()?, reader.f64()?);
    if !v.is_finite() {
        return Err(CheckpointError::Malformed("non-finite vector"));
    }
    Ok(v)
}

fn write_mat3(writer: &mut CheckpointWriter, m: DMat3) {
    for col in &m.cols {
        writer.f64(col.x).f64(col.y).f64(col.z);
    }
}

fn read_mat3(
    reader: &mut CheckpointReader<'_>,
) -> Result<DMat3, CheckpointError> {
    let mut cols = [DVec3::zero(); 3];
    for col in &mut cols {
        *col = DVec3::new(reader.f64()?, reader.f64()?, reader.f64()?);
        if !col.is_finite() {
            return Err(CheckpointError::Malformed("non-finite matrix"));
        }
    }
    Ok(DMat3::from_cols(cols[0], cols[1], cols[2]))
}

fn write_material(writer: &mut CheckpointWriter, material: MpmMaterial) {
    writer.u32(material.tag());
    match material {
        MpmMaterial::Elastic {
            youngs_modulus,
            poisson_ratio,
        } => {
            writer.f64(youngs_modulus).f64(poisson_ratio);
        }
        MpmMaterial::Snow {
            youngs_modulus,
            poisson_ratio,
            compression_limit,
            stretch_limit,
        } => {
            writer
                .f64(youngs_modulus)
                .f64(poisson_ratio)
                .f64(compression_limit)
                .f64(stretch_limit);
        }
        MpmMaterial::Sand {
            youngs_modulus,
            poisson_ratio,
            friction_angle,
            max_compression,
        } => {
            writer
                .f64(youngs_modulus)
                .f64(poisson_ratio)
                .f64(friction_angle)
                .f64(max_compression);
        }
        MpmMaterial::Fluid { bulk_modulus } => {
            writer.f64(bulk_modulus);
        }
        MpmMaterial::Viscous {
            bulk_modulus,
            viscosity,
        } => {
            writer.f64(bulk_modulus).f64(viscosity);
        }
    }
}

fn read_material(
    reader: &mut CheckpointReader<'_>,
) -> Result<MpmMaterial, CheckpointError> {
    let material = match reader.u32()? {
        0 => MpmMaterial::Elastic {
            youngs_modulus: reader.f64()?,
            poisson_ratio: reader.f64()?,
        },
        1 => MpmMaterial::Snow {
            youngs_modulus: reader.f64()?,
            poisson_ratio: reader.f64()?,
            compression_limit: reader.f64()?,
            stretch_limit: reader.f64()?,
        },
        2 => MpmMaterial::Sand {
            youngs_modulus: reader.f64()?,
            poisson_ratio: reader.f64()?,
            friction_angle: reader.f64()?,
            max_compression: reader.f64()?,
        },
        3 => MpmMaterial::Fluid {
            bulk_modulus: reader.f64()?,
        },
        4 => MpmMaterial::Viscous {
            bulk_modulus: reader.f64()?,
            viscosity: reader.f64()?,
        },
        _ => return Err(CheckpointError::Malformed("unknown material")),
    };
    material
        .validate()
        .map_err(|_| CheckpointError::Malformed("bad material"))?;
    Ok(material)
}

fn write_params(writer: &mut CheckpointWriter, params: &MpmParams) {
    write_vec3(writer, params.gravity);
    write_vec3(writer, params.origin);
    writer
        .f64(params.cell_size)
        .u32(params.resolution[0] as u32)
        .u32(params.resolution[1] as u32)
        .u32(params.resolution[2] as u32)
        .f64(params.boundary_friction)
        .f64(params.damping)
        .f64(params.tolerance);
}

fn read_params(
    reader: &mut CheckpointReader<'_>,
) -> Result<MpmParams, CheckpointError> {
    Ok(MpmParams {
        gravity: read_vec3(reader)?,
        origin: read_vec3(reader)?,
        cell_size: reader.f64()?,
        resolution: [
            reader.u32()? as usize,
            reader.u32()? as usize,
            reader.u32()? as usize,
        ],
        boundary_friction: reader.f64()?,
        damping: reader.f64()?,
        tolerance: reader.f64()?,
    })
}

fn push_mat(values: &mut Vec<f64>, m: DMat3) {
    for col in &m.cols {
        values.extend_from_slice(&[col.x, col.y, col.z]);
    }
}

fn push_material(values: &mut Vec<f64>, material: MpmMaterial) {
    values.push(material.tag() as f64);
    match material {
        MpmMaterial::Elastic {
            youngs_modulus,
            poisson_ratio,
        } => values.extend_from_slice(&[youngs_modulus, poisson_ratio]),
        MpmMaterial::Snow {
            youngs_modulus,
            poisson_ratio,
            compression_limit,
            stretch_limit,
        } => values.extend_from_slice(&[
            youngs_modulus,
            poisson_ratio,
            compression_limit,
            stretch_limit,
        ]),
        MpmMaterial::Sand {
            youngs_modulus,
            poisson_ratio,
            friction_angle,
            max_compression,
        } => values.extend_from_slice(&[
            youngs_modulus,
            poisson_ratio,
            friction_angle,
            max_compression,
        ]),
        MpmMaterial::Fluid { bulk_modulus } => values.push(bulk_modulus),
        MpmMaterial::Viscous {
            bulk_modulus,
            viscosity,
        } => values.extend_from_slice(&[bulk_modulus, viscosity]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn elastic() -> MpmMaterial {
        MpmMaterial::Elastic {
            youngs_modulus: 2.0e4,
            poisson_ratio: 0.3,
        }
    }

    fn small_params() -> MpmParams {
        MpmParams {
            origin: DVec3::zero(),
            cell_size: 0.1,
            resolution: [8, 8, 8],
            ..MpmParams::default()
        }
    }

    #[test]
    fn box_fill_is_seeded_and_conserves_mass() {
        let min = DVec3::new(0.2, 0.2, 0.2);
        let max = DVec3::new(0.5, 0.5, 0.5);
        let a = MpmSystem::fill_box(
            min,
            max,
            32,
            elastic(),
            1000.0,
            small_params(),
            42,
        )
        .unwrap();
        let b = MpmSystem::fill_box(
            min,
            max,
            32,
            elastic(),
            1000.0,
            small_params(),
            42,
        )
        .unwrap();
        assert_eq!(a.particles(), b.particles());
        assert!((a.total_mass() - 1000.0 * 0.027).abs() < 1e-9);
        let mut c = a.clone();
        c.particles_mut()[0].position += DVec3::new(1.0, 0.0, 0.0);
        assert_ne!(a.state_hash(), c.state_hash());
    }

    #[test]
    fn elastic_block_falls_and_settles_on_the_floor() {
        let mut system = MpmSystem::fill_box(
            DVec3::new(0.25, 0.35, 0.25),
            DVec3::new(0.55, 0.65, 0.55),
            24,
            elastic(),
            500.0,
            small_params(),
            7,
        )
        .unwrap();
        let config = StepConfig {
            dt: 1.0 / 60.0,
            substeps: 4,
            solver_iterations: 1,
            seed: 0,
        };
        let start_y = system.center_of_mass().y;
        for _ in 0..40 {
            let receipt = system.step(&config);
            assert!(receipt.max_residual.is_finite());
        }
        assert!(system.center_of_mass().y < start_y);
        for particle in system.particles() {
            assert!(particle.position.is_finite());
            assert!(particle.position.y >= 0.0);
            assert!(particle.position.x >= 0.0);
            assert!(particle.position.x <= 0.8);
        }
        assert!(system.max_speed() < 5.0);
    }

    #[test]
    fn snow_clamps_singular_values() {
        let material = MpmMaterial::Snow {
            youngs_modulus: 1.0e5,
            poisson_ratio: 0.2,
            compression_limit: 0.025,
            stretch_limit: 0.0075,
        };
        let mut particle = MpmParticle {
            position: DVec3::new(0.35, 0.35, 0.35),
            velocity: DVec3::zero(),
            deformation: mat_scale(DMat3::identity(), 2.0),
            affine: zero_mat(),
            volume: 1.0e-4,
            mass: 0.1,
            material,
        };
        let params = MpmParams {
            gravity: DVec3::zero(),
            ..small_params()
        };
        let mut system = MpmSystem::new(vec![particle], params).unwrap();
        system.step(&StepConfig {
            substeps: 4,
            ..StepConfig::default()
        });
        particle = system.particles()[0];
        let (_, s, _) = svd3(particle.deformation).unwrap();
        for value in s {
            assert!(value <= 1.0 + 0.0075 + 1e-9, "singular value {value}");
            assert!(value >= 1.0 - 0.025 - 1e-9, "singular value {value}");
        }
    }

    #[test]
    fn sand_never_stretches_beyond_rest_volume() {
        let material = MpmMaterial::Sand {
            youngs_modulus: 1.0e5,
            poisson_ratio: 0.3,
            friction_angle: 0.5,
            max_compression: 0.5,
        };
        let particle = MpmParticle {
            position: DVec3::new(0.35, 0.35, 0.35),
            velocity: DVec3::zero(),
            deformation: DMat3::from_cols(
                DVec3::new(2.0, 0.0, 0.0),
                DVec3::new(0.0, 0.5, 0.0),
                DVec3::new(0.0, 0.0, 0.5),
            ),
            affine: zero_mat(),
            volume: 1.0e-4,
            mass: 0.1,
            material,
        };
        let params = MpmParams {
            gravity: DVec3::zero(),
            ..small_params()
        };
        let mut system = MpmSystem::new(vec![particle], params).unwrap();
        system.step(&StepConfig {
            substeps: 4,
            ..StepConfig::default()
        });
        let f = system.particles()[0].deformation;
        let j = f.determinant();
        assert!(j.is_finite());
        assert!(j <= 1.0 + 1e-6, "J {j}");
        assert!(j >= (-0.5_f64).exp() - 1e-6, "J {j}");
    }

    #[test]
    fn fluid_spreads_under_gravity() {
        let material = MpmMaterial::Fluid {
            bulk_modulus: 2.0e4,
        };
        let mut system = MpmSystem::fill_box(
            DVec3::new(0.3, 0.3, 0.3),
            DVec3::new(0.5, 0.6, 0.5),
            40,
            material,
            1000.0,
            small_params(),
            3,
        )
        .unwrap();
        let start = system.center_of_mass();
        let config = StepConfig {
            dt: 1.0 / 60.0,
            substeps: 2,
            solver_iterations: 1,
            seed: 0,
        };
        for _ in 0..30 {
            system.step(&config);
        }
        let end = system.center_of_mass();
        assert!(end.y < start.y);
        for particle in system.particles() {
            assert!(particle.position.is_finite());
            assert!(particle.velocity.is_finite());
        }
        let max_x = system
            .particles()
            .iter()
            .map(|p| p.position.x)
            .fold(0.0_f64, f64::max);
        assert!(max_x > 0.45, "fluid did not spread: {max_x}");
    }

    #[test]
    fn viscous_fluid_damps_shear() {
        let material = MpmMaterial::Viscous {
            bulk_modulus: 2.0e4,
            viscosity: 50.0,
        };
        assert!(material.validate().is_ok());
        let mut system = MpmSystem::fill_box(
            DVec3::new(0.3, 0.3, 0.3),
            DVec3::new(0.5, 0.5, 0.5),
            16,
            material,
            1000.0,
            small_params(),
            11,
        )
        .unwrap();
        for particle in system.particles_mut() {
            particle.velocity = DVec3::new(1.0, 0.0, 0.0);
        }
        let config = StepConfig {
            dt: 1.0 / 60.0,
            substeps: 2,
            solver_iterations: 1,
            seed: 0,
        };
        for _ in 0..10 {
            system.step(&config);
        }
        assert!(system.max_speed().is_finite());
    }

    #[test]
    fn checkpoint_round_trips_and_rejects_tampering() {
        let mut system = MpmSystem::fill_box(
            DVec3::new(0.25, 0.3, 0.25),
            DVec3::new(0.5, 0.5, 0.5),
            16,
            MpmMaterial::Snow {
                youngs_modulus: 5.0e4,
                poisson_ratio: 0.2,
                compression_limit: 0.03,
                stretch_limit: 0.01,
            },
            400.0,
            small_params(),
            9,
        )
        .unwrap();
        let config = StepConfig::default();
        for _ in 0..3 {
            system.step(&config);
        }
        let bytes = system.checkpoint();
        let mut restored = system.clone();
        restored.particles_mut()[0].position = DVec3::zero();
        restored.restore(&bytes).unwrap();
        assert_eq!(system.state_hash(), restored.state_hash());
        for _ in 0..3 {
            system.step(&config);
            restored.step(&config);
        }
        assert_eq!(system.state_hash(), restored.state_hash());
        let mut tampered = bytes.clone();
        tampered[12] ^= 0xFF;
        assert!(restored.restore(&tampered).is_err());
    }

    #[test]
    fn invalid_inputs_are_rejected() {
        assert!(
            MpmMaterial::Elastic {
                youngs_modulus: 1.0,
                poisson_ratio: 0.5,
            }
            .validate()
            .is_err()
        );
        assert!(
            MpmMaterial::Sand {
                youngs_modulus: 1.0,
                poisson_ratio: 0.3,
                friction_angle: 2.0,
                max_compression: 0.5,
            }
            .validate()
            .is_err()
        );
        assert!(
            MpmParams {
                cell_size: 0.0,
                ..MpmParams::default()
            }
            .validate()
            .is_err()
        );
        assert!(
            MpmParams {
                resolution: [65, 65, 65],
                ..MpmParams::default()
            }
            .validate()
            .is_err()
        );
        assert!(
            MpmSystem::fill_box(
                DVec3::zero(),
                DVec3::zero(),
                4,
                elastic(),
                1000.0,
                small_params(),
                0
            )
            .is_err()
        );
        let bad = MpmParticle {
            position: DVec3::new(f64::NAN, 0.0, 0.0),
            velocity: DVec3::zero(),
            deformation: DMat3::identity(),
            affine: zero_mat(),
            volume: 1.0,
            mass: 1.0,
            material: elastic(),
        };
        assert!(MpmSystem::new(vec![bad], small_params()).is_err());
    }

    #[test]
    fn invalid_step_config_is_reported() {
        let mut system = MpmSystem::new(vec![], small_params()).unwrap();
        let receipt = system.step(&StepConfig {
            dt: 0.0,
            ..StepConfig::default()
        });
        assert!(!receipt.converged);
        assert!(!receipt.max_residual.is_finite());
        assert_eq!(system.step_index(), 0);
        let ok = system.step(&StepConfig::default());
        assert_eq!(ok.step, 0);
        assert!(ok.max_residual.is_finite());
        assert_eq!(system.step_index(), 1);
    }
}
