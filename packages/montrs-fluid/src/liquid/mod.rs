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

//! APIC liquid: particles carrying an affine velocity matrix, transferred to a
//! staggered grid with cut-cell solid boundaries and an SPD pressure solve.
//!
//! One substep is:
//!
//! 1. apertures from the collider level set (cut cells, closed domain walls);
//! 2. thin-sheet classification from particle neighbour counts;
//! 3. particle-to-grid transfer ([`transfer::particle_to_grid`]);
//! 4. body force, viscosity and surface tension ([`forces`]);
//! 5. pressure projection ([`crate::mac::MacGrid::project`]);
//! 6. grid-to-particle transfer ([`transfer::grid_to_particle`]);
//! 7. RK2 particle advection and collider contact.
//!
//! # Thin sheets
//!
//! A particle with fewer than [`LiquidParams::thin_sheet_neighbours`]
//! neighbours is flagged as thin. A cell whose particles are all thin is kept
//! in the pressure solve — so a sheet cannot collapse into a string of
//! isolated cells — but receives no surface-tension force, which is what stops
//! a sheet from beading up.
//!
//! # Determinism
//!
//! Particles, cells and faces are always visited in index order, and the
//! pressure solve is a Jacobi-preconditioned conjugate gradient in a fixed row
//! order. No pass reads a clock or an unseeded random number.

pub mod forces;
pub mod transfer;

use crate::{
    core::{
        CheckpointError, CheckpointReader, CheckpointWriter, Receipt, Solver,
        StepConfig, hash_combine, hash_f64s, hash_u64s,
    },
    drape::{Kinematic, combined_signed_distance},
    error::{FluidError, FluidResult},
    mac::MacGrid,
    sparse::SolveStats,
};
pub use forces::{
    MAX_VISCOSITY_COEFFICIENT, apply_body_force, apply_cell_acceleration,
    apply_viscosity, surface_tension_acceleration,
};
use montrs_math::DVec3;
pub use transfer::{
    TransferBuffers, cell_of, grid_to_particle, neighbour_counts,
    particle_to_grid,
};

/// Physical and numerical parameters of a [`LiquidWorld`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LiquidParams {
    /// Body acceleration in world units per second squared.
    pub gravity: DVec3,
    /// Fluid density; scales the surface-tension acceleration.
    pub density: f64,
    /// Mass of one particle.
    pub particle_mass: f64,
    /// Particle radius used for contact and neighbour search.
    pub particle_radius: f64,
    /// Kinematic viscosity.
    pub kinematic_viscosity: f64,
    /// Surface-tension strength.
    pub surface_tension: f64,
    /// Neighbour count below which a particle counts as a thin sheet.
    pub thin_sheet_neighbours: u32,
    /// Cells with fewer particles than this are treated as air.
    pub min_particles_per_cell: u32,
    /// Residual tolerance of the pressure solve.
    pub pressure_tolerance: f64,
    /// Fraction of velocity removed per substep, in `[0, 1]`.
    pub velocity_damping: f64,
    /// Normal restitution of particle contacts, in `[0, 1]`.
    pub restitution: f64,
    /// Tangential friction of particle contacts, in `[0, 1]`.
    pub friction: f64,
}

impl Default for LiquidParams {
    fn default() -> Self {
        Self {
            gravity: DVec3::new(0.0, -9.81, 0.0),
            density: 1000.0,
            particle_mass: 1.0,
            particle_radius: 0.25,
            kinematic_viscosity: 0.0,
            surface_tension: 0.0,
            thin_sheet_neighbours: 4,
            min_particles_per_cell: 1,
            pressure_tolerance: 1e-8,
            velocity_damping: 0.0,
            restitution: 0.0,
            friction: 0.0,
        }
    }
}

impl LiquidParams {
    /// Validate every parameter.
    pub fn validate(&self) -> FluidResult<()> {
        if !self.gravity.is_finite() {
            return Err(FluidError::invalid(
                "gravity",
                "gravity must be finite",
            ));
        }
        if !self.density.is_finite() || self.density <= 0.0 {
            return Err(FluidError::invalid(
                "density",
                "density must be finite and positive",
            ));
        }
        if !self.particle_mass.is_finite() || self.particle_mass <= 0.0 {
            return Err(FluidError::invalid(
                "particle_mass",
                "particle mass must be finite and positive",
            ));
        }
        if !self.particle_radius.is_finite() || self.particle_radius <= 0.0 {
            return Err(FluidError::invalid(
                "particle_radius",
                "particle radius must be finite and positive",
            ));
        }
        if !self.kinematic_viscosity.is_finite()
            || self.kinematic_viscosity < 0.0
        {
            return Err(FluidError::invalid(
                "kinematic_viscosity",
                "viscosity must be finite and non-negative",
            ));
        }
        if !self.surface_tension.is_finite() || self.surface_tension < 0.0 {
            return Err(FluidError::invalid(
                "surface_tension",
                "surface tension must be finite and non-negative",
            ));
        }
        if !self.pressure_tolerance.is_finite()
            || self.pressure_tolerance <= 0.0
        {
            return Err(FluidError::invalid(
                "pressure_tolerance",
                "pressure tolerance must be finite and positive",
            ));
        }
        for (name, value) in [
            ("velocity_damping", self.velocity_damping),
            ("restitution", self.restitution),
            ("friction", self.friction),
        ] {
            if !value.is_finite() || !(0.0..=1.0).contains(&value) {
                return Err(FluidError::invalid(
                    name,
                    "value must be in [0, 1]",
                ));
            }
        }
        if self.min_particles_per_cell == 0 {
            return Err(FluidError::invalid(
                "min_particles_per_cell",
                "at least one particle per cell is required",
            ));
        }
        Ok(())
    }

    /// Radius of the thin-sheet neighbour search.
    pub fn neighbour_radius(&self) -> f64 {
        2.5 * self.particle_radius
    }
}

/// A particle/grid liquid simulation.
#[derive(Clone, Debug)]
pub struct LiquidWorld {
    grid: MacGrid,
    positions: Vec<DVec3>,
    velocities: Vec<DVec3>,
    affine: Vec<[f64; 9]>,
    thin: Vec<bool>,
    params: LiquidParams,
    colliders: Vec<Kinematic>,
    buffers: TransferBuffers,
    step: u64,
    last_stats: SolveStats,
}

impl LiquidWorld {
    /// Create an empty world on an `nx * ny * nz` grid.
    pub fn new(
        nx: usize,
        ny: usize,
        nz: usize,
        h: f64,
        origin: DVec3,
        params: LiquidParams,
    ) -> FluidResult<Self> {
        params.validate()?;
        let grid = MacGrid::new(nx, ny, nz, h, origin)?;
        let buffers = TransferBuffers::new(&grid);
        Ok(Self {
            grid,
            positions: Vec::new(),
            velocities: Vec::new(),
            affine: Vec::new(),
            thin: Vec::new(),
            params,
            colliders: Vec::new(),
            buffers,
            step: 0,
            last_stats: SolveStats {
                iterations: 0,
                residual: 0.0,
                converged: true,
            },
        })
    }

    /// Number of particles.
    pub fn particle_count(&self) -> usize {
        self.positions.len()
    }

    /// Particle positions, in index order.
    pub fn positions(&self) -> &[DVec3] {
        &self.positions
    }

    /// Particle velocities, in index order.
    pub fn velocities(&self) -> &[DVec3] {
        &self.velocities
    }

    /// Mutable particle velocities, in index order.
    ///
    /// Used by the two-way coupling in [`crate::impact`], which exchanges
    /// momentum with rigid bodies between liquid steps.
    pub fn velocities_mut(&mut self) -> &mut [DVec3] {
        &mut self.velocities
    }

    /// Per-particle affine velocity matrices (row-major 3x3).
    pub fn affine(&self) -> &[[f64; 9]] {
        &self.affine
    }

    /// Thin-sheet flags of the last substep.
    pub fn thin_sheet(&self) -> &[bool] {
        &self.thin
    }

    /// The staggered grid.
    pub fn grid(&self) -> &MacGrid {
        &self.grid
    }

    /// Solver parameters.
    pub fn params(&self) -> LiquidParams {
        self.params
    }

    /// Replace the solid collider set.
    pub fn set_colliders(&mut self, colliders: Vec<Kinematic>) {
        self.colliders = colliders;
    }

    /// The solid collider set.
    pub fn colliders(&self) -> &[Kinematic] {
        &self.colliders
    }

    /// Convergence report of the last pressure solve.
    pub fn last_solve_stats(&self) -> SolveStats {
        self.last_stats
    }

    /// Number of particles the last transfer placed in each cell.
    pub fn cell_particle_counts(&self) -> &[u32] {
        &self.buffers.cell_count
    }

    /// Add one particle; returns its index.
    ///
    /// Errors when the position or velocity is not finite.
    pub fn add_particle(
        &mut self,
        position: DVec3,
        velocity: DVec3,
    ) -> FluidResult<usize> {
        if !position.is_finite() || !velocity.is_finite() {
            return Err(FluidError::invalid(
                "particle",
                "position and velocity must be finite",
            ));
        }
        self.positions.push(position);
        self.velocities.push(velocity);
        self.affine.push([0.0; 9]);
        self.thin.push(false);
        Ok(self.positions.len() - 1)
    }

    /// Fill an axis-aligned block with a regular lattice of particles.
    ///
    /// Returns the number of particles added; zero when the block is empty or
    /// lies entirely outside the domain.
    pub fn add_block(
        &mut self,
        min: DVec3,
        max: DVec3,
        spacing: f64,
    ) -> FluidResult<usize> {
        if !min.is_finite() || !max.is_finite() {
            return Err(FluidError::invalid(
                "block",
                "block corners must be finite",
            ));
        }
        if !spacing.is_finite() || spacing <= 0.0 {
            return Err(FluidError::invalid(
                "spacing",
                "particle spacing must be finite and positive",
            ));
        }
        let lo = min.min_components(max);
        let hi = min.max_components(max);
        let mut added = 0usize;
        let nx = ((hi.x - lo.x) / spacing).floor().max(0.0) as usize;
        let ny = ((hi.y - lo.y) / spacing).floor().max(0.0) as usize;
        let nz = ((hi.z - lo.z) / spacing).floor().max(0.0) as usize;
        for k in 0..nz {
            for j in 0..ny {
                for i in 0..nx {
                    let p = DVec3::new(
                        lo.x + spacing * (i as f64 + 0.5),
                        lo.y + spacing * (j as f64 + 0.5),
                        lo.z + spacing * (k as f64 + 0.5),
                    );
                    self.add_particle(p, DVec3::zero())?;
                    added += 1;
                }
            }
        }
        Ok(added)
    }

    /// Cells that take part in the pressure solve.
    ///
    /// A cell is fluid when it holds enough particles, or when it holds at
    /// least one thin-sheet particle. Empty cells surrounded by fluid are
    /// filled in afterwards so an interior air pocket cannot survive.
    fn fluid_mask(&self) -> Vec<bool> {
        let cells = self.grid.cell_count();
        let mut mask = vec![false; cells];
        for (cell, slot) in mask.iter_mut().enumerate() {
            let count = self.buffers.cell_count[cell];
            *slot = count >= self.params.min_particles_per_cell.max(1)
                || self.buffers.cell_thin[cell] > 0;
        }
        let snapshot = mask.clone();
        let (nx, ny, nz) = (self.grid.nx, self.grid.ny, self.grid.nz);
        for k in 0..nz {
            for j in 0..ny {
                for i in 0..nx {
                    let cell = i + nx * (j + ny * k);
                    if snapshot[cell] {
                        continue;
                    }
                    let mut neighbours = 0;
                    for (di, dj, dk) in [
                        (1i64, 0i64, 0i64),
                        (-1, 0, 0),
                        (0, 1, 0),
                        (0, -1, 0),
                        (0, 0, 1),
                        (0, 0, -1),
                    ] {
                        let a = i as i64 + di;
                        let b = j as i64 + dj;
                        let c = k as i64 + dk;
                        if a < 0 || b < 0 || c < 0 {
                            continue;
                        }
                        if a as usize >= nx
                            || b as usize >= ny
                            || c as usize >= nz
                        {
                            continue;
                        }
                        if snapshot
                            [a as usize + nx * (b as usize + ny * c as usize)]
                        {
                            neighbours += 1;
                        }
                    }
                    if neighbours >= 5 {
                        mask[cell] = true;
                    }
                }
            }
        }
        mask
    }

    fn clamp_axis(value: f64, lo: f64, hi: f64) -> f64 {
        if lo > hi {
            0.5 * (lo + hi)
        } else {
            value.clamp(lo, hi)
        }
    }

    fn substep(
        &mut self,
        dt: f64,
        solver_iterations: u32,
    ) -> FluidResult<SolveStats> {
        {
            let LiquidWorld {
                grid, colliders, ..
            } = self;
            if colliders.is_empty() {
                grid.open_interior_apertures();
            } else {
                grid.apertures_from_level_set(&|p| {
                    combined_signed_distance(colliders, p)
                });
            }
        }

        let counts = neighbour_counts(
            &self.grid,
            &self.positions,
            self.params.neighbour_radius().max(self.grid.h),
        )?;
        for (flag, count) in self.thin.iter_mut().zip(counts.iter()) {
            *flag = *count < self.params.thin_sheet_neighbours;
        }

        particle_to_grid(
            &mut self.grid,
            &self.positions,
            &self.velocities,
            &self.affine,
            &self.thin,
            self.params.particle_mass,
            &mut self.buffers,
        )?;

        let fluid = self.fluid_mask();
        apply_body_force(
            &mut self.grid,
            &self.buffers,
            self.params.gravity,
            dt,
        )?;

        if self.params.kinematic_viscosity > 0.0 {
            let coefficient = self.params.kinematic_viscosity * dt
                / (self.grid.h * self.grid.h);
            apply_viscosity(&mut self.grid, coefficient)?;
        }

        if self.params.surface_tension > 0.0 {
            let cells = self.grid.cell_count();
            let density: Vec<f64> = self
                .buffers
                .cell_count
                .iter()
                .map(|c| f64::from(*c) * self.params.particle_mass)
                .collect();
            let thin_cell: Vec<bool> = (0..cells)
                .map(|cell| {
                    self.buffers.cell_count[cell] > 0
                        && self.buffers.cell_thin[cell]
                            == self.buffers.cell_count[cell]
                })
                .collect();
            let acceleration = surface_tension_acceleration(
                &self.grid,
                &density,
                &thin_cell,
                self.params.surface_tension / self.params.density,
                1,
            )?;
            apply_cell_acceleration(&mut self.grid, &acceleration, dt)?;
        }

        let stats = self.grid.project(
            &fluid,
            solver_iterations,
            self.params.pressure_tolerance,
        )?;

        grid_to_particle(
            &self.grid,
            &self.positions,
            &mut self.velocities,
            &mut self.affine,
        )?;

        self.advect_and_collide(dt);
        Ok(stats)
    }

    fn advect_and_collide(&mut self, dt: f64) {
        let radius = self.params.particle_radius;
        let damping = (1.0 - self.params.velocity_damping).clamp(0.0, 1.0);
        let lo = self.grid.origin;
        let hi = DVec3::new(
            self.grid.origin.x + self.grid.h * self.grid.nx as f64,
            self.grid.origin.y + self.grid.h * self.grid.ny as f64,
            self.grid.origin.z + self.grid.h * self.grid.nz as f64,
        );
        for index in 0..self.positions.len() {
            let p = self.positions[index];
            let v1 = self.grid.velocity_at(p);
            let mid = p + v1 * (0.5 * dt);
            let v2 = self.grid.velocity_at(mid);
            let mut q = p + v2 * dt;
            let mut v = self.velocities[index] * damping;
            if !q.is_finite() || !v.is_finite() {
                continue;
            }
            for collider in &self.colliders {
                let distance = collider.shape.distance(q);
                if distance >= radius {
                    continue;
                }
                let normal = collider.shape.outward_normal(q);
                if normal.length_squared() <= 0.0 {
                    continue;
                }
                q += normal * (radius - distance);
                let solid = collider.velocity_at(q);
                let relative = v - solid;
                let vn = relative.dot(normal);
                if vn < 0.0 {
                    let tangent = relative - normal * vn;
                    v = solid + tangent * (1.0 - self.params.friction)
                        - normal * (vn * self.params.restitution);
                }
            }
            q = DVec3::new(
                Self::clamp_axis(q.x, lo.x + radius, hi.x - radius),
                Self::clamp_axis(q.y, lo.y + radius, hi.y - radius),
                Self::clamp_axis(q.z, lo.z + radius, hi.z - radius),
            );
            self.positions[index] = q;
            self.velocities[index] = v;
        }
    }
}

impl Solver for LiquidWorld {
    fn step(&mut self, config: &StepConfig) -> FluidResult<Receipt> {
        let dt = config.checked_substep_dt()?;
        let mut total_iterations = 0u32;
        let mut max_residual: f64 = 0.0;
        let mut converged = true;
        for _ in 0..config.substeps {
            let stats = self.substep(dt, config.solver_iterations)?;
            total_iterations =
                total_iterations.saturating_add(stats.iterations);
            max_residual = max_residual.max(stats.residual);
            converged = converged && stats.converged;
            self.last_stats = stats;
        }
        self.step += 1;
        let hash = self.state_hash();
        Ok(Receipt::new(
            self.step,
            config.dt,
            max_residual,
            total_iterations,
            converged,
            hash,
        ))
    }

    fn checkpoint(&self) -> Vec<u8> {
        let mut writer = CheckpointWriter::new();
        writer
            .usize(self.grid.nx)
            .usize(self.grid.ny)
            .usize(self.grid.nz)
            .f64(self.grid.h)
            .f64(self.grid.origin.x)
            .f64(self.grid.origin.y)
            .f64(self.grid.origin.z)
            .f64_slice(&self.grid.u)
            .f64_slice(&self.grid.v)
            .f64_slice(&self.grid.w);
        let p = &self.params;
        writer
            .f64(p.gravity.x)
            .f64(p.gravity.y)
            .f64(p.gravity.z)
            .f64(p.density)
            .f64(p.particle_mass)
            .f64(p.particle_radius)
            .f64(p.kinematic_viscosity)
            .f64(p.surface_tension)
            .u32(p.thin_sheet_neighbours)
            .u32(p.min_particles_per_cell)
            .f64(p.pressure_tolerance)
            .f64(p.velocity_damping)
            .f64(p.restitution)
            .f64(p.friction)
            .u64(self.step)
            .usize(self.positions.len());
        for index in 0..self.positions.len() {
            let p = self.positions[index];
            let v = self.velocities[index];
            writer.f64(p.x).f64(p.y).f64(p.z).f64(v.x).f64(v.y).f64(v.z);
            for value in self.affine[index] {
                writer.f64(value);
            }
            writer.bool(self.thin[index]);
        }
        writer.usize(self.colliders.len());
        for collider in &self.colliders {
            collider.write(&mut writer);
        }
        writer.finish()
    }

    fn restore(&mut self, bytes: &[u8]) -> Result<(), CheckpointError> {
        let mut reader = CheckpointReader::open(bytes)?;
        let nx = reader.usize()?;
        let ny = reader.usize()?;
        let nz = reader.usize()?;
        let h = reader.f64()?;
        let origin = DVec3::new(reader.f64()?, reader.f64()?, reader.f64()?);
        let mut grid = MacGrid::new(nx, ny, nz, h, origin).map_err(|_| {
            CheckpointError::Malformed("liquid grid is degenerate")
        })?;
        let u = reader.f64_vec()?;
        let v = reader.f64_vec()?;
        let w = reader.f64_vec()?;
        if u.len() != grid.u_len()
            || v.len() != grid.v_len()
            || w.len() != grid.w_len()
        {
            return Err(CheckpointError::Malformed(
                "liquid grid size mismatch",
            ));
        }
        grid.u = u;
        grid.v = v;
        grid.w = w;

        let params = LiquidParams {
            gravity: DVec3::new(reader.f64()?, reader.f64()?, reader.f64()?),
            density: reader.f64()?,
            particle_mass: reader.f64()?,
            particle_radius: reader.f64()?,
            kinematic_viscosity: reader.f64()?,
            surface_tension: reader.f64()?,
            thin_sheet_neighbours: reader.u32()?,
            min_particles_per_cell: reader.u32()?,
            pressure_tolerance: reader.f64()?,
            velocity_damping: reader.f64()?,
            restitution: reader.f64()?,
            friction: reader.f64()?,
        };
        params.validate().map_err(|_| {
            CheckpointError::Malformed("liquid parameters are invalid")
        })?;
        let step = reader.u64()?;
        let count = reader.usize()?;
        if count > reader.remaining() / 8 {
            return Err(CheckpointError::Truncated);
        }
        let mut positions = Vec::with_capacity(count);
        let mut velocities = Vec::with_capacity(count);
        let mut affine = Vec::with_capacity(count);
        let mut thin = Vec::with_capacity(count);
        for _ in 0..count {
            positions.push(DVec3::new(
                reader.f64()?,
                reader.f64()?,
                reader.f64()?,
            ));
            velocities.push(DVec3::new(
                reader.f64()?,
                reader.f64()?,
                reader.f64()?,
            ));
            let mut matrix = [0.0f64; 9];
            for slot in matrix.iter_mut() {
                *slot = reader.f64()?;
            }
            affine.push(matrix);
            thin.push(reader.bool()?);
        }
        let collider_count = reader.usize()?;
        let mut colliders = Vec::with_capacity(collider_count.min(1024));
        for _ in 0..collider_count {
            colliders.push(Kinematic::read(&mut reader)?);
        }
        reader.finish()?;

        let buffers = TransferBuffers::new(&grid);
        self.grid = grid;
        self.positions = positions;
        self.velocities = velocities;
        self.affine = affine;
        self.thin = thin;
        self.params = params;
        self.colliders = colliders;
        self.buffers = buffers;
        self.step = step;
        self.last_stats = SolveStats {
            iterations: 0,
            residual: 0.0,
            converged: true,
        };
        Ok(())
    }

    fn state_hash(&self) -> u64 {
        let mut positions = Vec::with_capacity(self.positions.len() * 3);
        for p in &self.positions {
            positions.extend_from_slice(&[p.x, p.y, p.z]);
        }
        let mut velocities = Vec::with_capacity(self.velocities.len() * 3);
        for v in &self.velocities {
            velocities.extend_from_slice(&[v.x, v.y, v.z]);
        }
        let mut affine = Vec::with_capacity(self.affine.len() * 9);
        for matrix in &self.affine {
            affine.extend_from_slice(matrix);
        }
        let thin_bits: Vec<u64> =
            self.thin.iter().map(|t| u64::from(*t)).collect();
        let mut hash =
            hash_combine(hash_f64s(&positions), hash_f64s(&velocities));
        hash = hash_combine(hash, hash_f64s(&affine));
        hash = hash_combine(hash, hash_u64s(&thin_bits));
        hash = hash_combine(hash, hash_f64s(&self.grid.u));
        hash = hash_combine(hash, hash_f64s(&self.grid.v));
        hash = hash_combine(hash, hash_f64s(&self.grid.w));
        hash_combine(hash, hash_u64s(&[self.step, self.colliders.len() as u64]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::drape::Collider;

    fn world() -> LiquidWorld {
        LiquidWorld::new(6, 6, 6, 1.0, DVec3::zero(), LiquidParams::default())
            .unwrap()
    }

    #[test]
    fn construction_validates_parameters() {
        assert!(
            LiquidWorld::new(
                1,
                4,
                4,
                1.0,
                DVec3::zero(),
                LiquidParams::default()
            )
            .is_err()
        );
        let params = LiquidParams {
            density: 0.0,
            ..LiquidParams::default()
        };
        assert!(LiquidWorld::new(4, 4, 4, 1.0, DVec3::zero(), params).is_err());
        let params = LiquidParams {
            restitution: 2.0,
            ..LiquidParams::default()
        };
        assert!(LiquidWorld::new(4, 4, 4, 1.0, DVec3::zero(), params).is_err());
        let params = LiquidParams {
            min_particles_per_cell: 0,
            ..LiquidParams::default()
        };
        assert!(LiquidWorld::new(4, 4, 4, 1.0, DVec3::zero(), params).is_err());
    }

    #[test]
    fn particles_reject_non_finite_input() {
        let mut w = world();
        assert!(
            w.add_particle(DVec3::new(f64::NAN, 0.0, 0.0), DVec3::zero())
                .is_err()
        );
        assert!(
            w.add_particle(DVec3::zero(), DVec3::new(f64::INFINITY, 0.0, 0.0))
                .is_err()
        );
        assert_eq!(
            w.add_particle(DVec3::new(1.0, 1.0, 1.0), DVec3::zero())
                .unwrap(),
            0
        );
        assert!(w.add_block(DVec3::zero(), DVec3::splat(1.0), 0.0).is_err());
    }

    #[test]
    fn block_seeding_is_deterministic() {
        let mut a = world();
        let mut b = world();
        let count = a
            .add_block(
                DVec3::new(1.0, 1.0, 1.0),
                DVec3::new(3.0, 3.0, 3.0),
                0.5,
            )
            .unwrap();
        b.add_block(DVec3::new(1.0, 1.0, 1.0), DVec3::new(3.0, 3.0, 3.0), 0.5)
            .unwrap();
        assert_eq!(count, 64);
        assert_eq!(a.positions(), b.positions());
    }

    #[test]
    fn step_is_deterministic_and_reports_a_receipt() {
        let mut a = world();
        let mut b = world();
        for w in [&mut a, &mut b] {
            w.add_block(
                DVec3::new(1.0, 2.0, 1.0),
                DVec3::new(4.0, 4.0, 4.0),
                0.5,
            )
            .unwrap();
        }
        let config = StepConfig {
            dt: 1.0 / 60.0,
            substeps: 1,
            solver_iterations: 20,
            ..StepConfig::default()
        };
        let ra = a.step(&config).unwrap();
        let rb = b.step(&config).unwrap();
        assert_eq!(ra.state_hash, rb.state_hash);
        assert_eq!(ra.iterations, rb.iterations);
        assert_eq!(a.state_hash(), b.state_hash());
    }

    #[test]
    fn liquid_falls_under_gravity_and_stays_in_the_domain() {
        let mut w = world();
        w.add_block(DVec3::new(2.0, 3.0, 2.0), DVec3::new(3.0, 4.0, 3.0), 0.5)
            .unwrap();
        let before: Vec<DVec3> = w.positions().to_vec();
        let config = StepConfig {
            dt: 1.0 / 30.0,
            substeps: 2,
            solver_iterations: 12,
            ..StepConfig::default()
        };
        for _ in 0..4 {
            w.step(&config).unwrap();
        }
        let moved = w
            .positions()
            .iter()
            .zip(before.iter())
            .any(|(p, q)| (p.y - q.y).abs() > 1e-6);
        assert!(moved, "liquid did not move");
        for p in w.positions() {
            assert!(p.y >= 0.0 && p.y <= 6.0);
            assert!(p.x >= 0.0 && p.x <= 6.0);
        }
    }

    #[test]
    fn colliders_keep_particles_out_of_the_solid() {
        let mut w = world();
        w.set_colliders(vec![Kinematic::stationary(
            Collider::sphere(DVec3::new(3.0, 1.0, 3.0), 1.0).unwrap(),
        )]);
        w.add_block(DVec3::new(2.5, 2.5, 2.5), DVec3::new(3.5, 3.5, 3.5), 0.5)
            .unwrap();
        let config = StepConfig {
            dt: 1.0 / 30.0,
            substeps: 1,
            solver_iterations: 10,
            ..StepConfig::default()
        };
        for _ in 0..6 {
            w.step(&config).unwrap();
        }
        for p in w.positions() {
            let d = Collider::sphere(DVec3::new(3.0, 1.0, 3.0), 1.0)
                .unwrap()
                .distance(*p);
            assert!(d > -1e-6, "particle penetrated the sphere by {d}");
        }
    }

    #[test]
    fn thin_sheet_particles_are_flagged() {
        let mut w = world();
        w.add_particle(DVec3::new(2.0, 2.0, 2.0), DVec3::zero())
            .unwrap();
        let config = StepConfig::default();
        w.step(&config).unwrap();
        assert!(w.thin_sheet()[0]);
    }

    #[test]
    fn checkpoint_roundtrip_preserves_the_state() {
        let mut w = world();
        w.set_colliders(vec![Kinematic::stationary(
            Collider::axis_box(DVec3::new(3.0, 0.5, 3.0), DVec3::splat(0.5))
                .unwrap(),
        )]);
        w.add_block(DVec3::new(2.0, 3.0, 2.0), DVec3::new(4.0, 4.0, 4.0), 0.5)
            .unwrap();
        let config = StepConfig {
            solver_iterations: 8,
            ..StepConfig::default()
        };
        w.step(&config).unwrap();
        let payload = w.checkpoint();
        let mut restored = world();
        restored.restore(&payload).unwrap();
        assert_eq!(restored.state_hash(), w.state_hash());
        assert_eq!(restored.particle_count(), w.particle_count());

        let next = restored.step(&config).unwrap();
        let expected = w.step(&config).unwrap();
        assert_eq!(next.state_hash, expected.state_hash);

        let mut broken = payload.clone();
        let last = broken.len() - 1;
        broken[last] ^= 0xFF;
        assert!(world().restore(&broken).is_err());
    }

    #[test]
    fn empty_world_steps_without_panicking() {
        let mut w = world();
        let receipt = w.step(&StepConfig::default()).unwrap();
        assert_eq!(receipt.step, 1);
        assert_eq!(w.particle_count(), 0);
    }

    #[test]
    fn surface_tension_and_viscosity_run() {
        let params = LiquidParams {
            surface_tension: 0.05,
            kinematic_viscosity: 0.01,
            ..LiquidParams::default()
        };
        let mut w =
            LiquidWorld::new(6, 6, 6, 1.0, DVec3::zero(), params).unwrap();
        w.add_block(DVec3::new(2.0, 2.0, 2.0), DVec3::new(4.0, 4.0, 4.0), 0.5)
            .unwrap();
        let receipt = w.step(&StepConfig::default()).unwrap();
        assert!(receipt.max_residual.is_finite());
    }
}
