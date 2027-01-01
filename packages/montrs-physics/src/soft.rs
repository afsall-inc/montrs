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

//! Soft bodies: Cartesian FCM hyperelastic solids.
//!
//! A [`SoftSystem`] is a regular Cartesian grid of trilinear hexahedral
//! finite elements with lumped nodal masses. Every cell carries a volume
//! fraction in `[0, 1]` — the finite-cell (FCM) occupancy — which scales both
//! its mass and its stiffness, so cut cells and void cells are represented
//! without remeshing.
//!
//! The material is a St. Venant-Kirchhoff hyperelastic solid integrated with
//! two-point Gauss quadrature per axis and explicit central dynamics. Nodes
//! can be pinned individually or by grid layer (a clamped face, a cantilever
//! root, ...). [`SoftSystem`] implements the crate [`Solver`] contract: fixed
//! steps, deterministic hashing and lossless checkpoints.

use crate::core::{
    CheckpointError, CheckpointReader, CheckpointWriter, Receipt, Solver,
    StepConfig, hash_f64s,
};
use montrs_math::{DMat3, DVec3};
use thiserror::Error;

/// Magic word stamped into soft-body checkpoints.
const SOFT_MAGIC: u32 = 0x534F_4654;

/// Largest supported number of cells.
pub const MAX_CELLS: usize = 32_768;

/// Everything that can go wrong while building or editing a soft body.
#[derive(Clone, Debug, PartialEq, Error)]
pub enum SoftError {
    /// A simulation parameter was outside its valid range.
    #[error("soft body parameters must be finite and within range")]
    InvalidParams,
    /// A cell index was out of range.
    #[error("soft body cell index out of range")]
    CellOutOfRange,
    /// A node index was out of range.
    #[error("soft body node index out of range")]
    NodeOutOfRange,
    /// A volume fraction was outside `[0, 1]`.
    #[error("soft body volume fraction must be within [0, 1]")]
    InvalidFraction,
    /// The grid would exceed [`MAX_CELLS`].
    #[error("soft body grid is too large")]
    GridTooLarge,
    /// A velocity cannot be assigned to a pinned node.
    #[error("cannot move a pinned soft body node")]
    PinnedNode,
}

/// Global parameters of a [`SoftSystem`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SoftParams {
    /// Cell counts along X, Y and Z.
    pub resolution: [usize; 3],
    /// Edge length of every (cubic) cell in metres.
    pub cell_size: f64,
    /// Solid density in kilograms per cubic metre.
    pub density: f64,
    /// Young's modulus in pascals.
    pub youngs_modulus: f64,
    /// Poisson's ratio in `(-1, 0.5)`.
    pub poisson_ratio: f64,
    /// World position of the grid's low corner (the rest position of node 0).
    pub origin: DVec3,
    /// Gravity acceleration in metres per second squared.
    pub gravity: DVec3,
    /// Linear velocity damping in reciprocal seconds.
    pub damping: f64,
    /// Upper bound on internal substeps per outer step.
    pub max_substeps: u32,
    /// Residual below which a step reports convergence.
    pub tolerance: f64,
}

impl Default for SoftParams {
    fn default() -> Self {
        Self {
            resolution: [4, 4, 4],
            cell_size: 0.1,
            density: 1000.0,
            youngs_modulus: 1.0e5,
            poisson_ratio: 0.3,
            origin: DVec3::zero(),
            gravity: DVec3::new(0.0, -9.81, 0.0),
            damping: 0.5,
            max_substeps: 64,
            tolerance: 1.0e-2,
        }
    }
}

impl SoftParams {
    /// Validate every field.
    pub fn validate(&self) -> Result<(), SoftError> {
        let finite = self.cell_size.is_finite()
            && self.density.is_finite()
            && self.youngs_modulus.is_finite()
            && self.poisson_ratio.is_finite()
            && self.origin.is_finite()
            && self.gravity.is_finite()
            && self.damping.is_finite()
            && self.tolerance.is_finite();
        let ranged = self.resolution.iter().all(|&n| n >= 1)
            && self.cell_size > 0.0
            && self.density > 0.0
            && self.youngs_modulus > 0.0
            && self.poisson_ratio > -1.0
            && self.poisson_ratio < 0.5
            && self.damping >= 0.0
            && self.max_substeps >= 1
            && self.tolerance >= 0.0;
        if !(finite && ranged) {
            return Err(SoftError::InvalidParams);
        }
        let cells = self
            .resolution
            .iter()
            .try_fold(1usize, |acc, &n| acc.checked_mul(n))
            .ok_or(SoftError::GridTooLarge)?;
        if cells > MAX_CELLS {
            return Err(SoftError::GridTooLarge);
        }
        Ok(())
    }

    /// Number of cells.
    pub fn cell_count(&self) -> usize {
        self.resolution[0] * self.resolution[1] * self.resolution[2]
    }

    /// Number of grid nodes per axis.
    pub fn node_resolution(&self) -> [usize; 3] {
        [
            self.resolution[0] + 1,
            self.resolution[1] + 1,
            self.resolution[2] + 1,
        ]
    }

    /// Total number of grid nodes.
    pub fn node_count(&self) -> usize {
        let [nx, ny, nz] = self.node_resolution();
        nx * ny * nz
    }

    /// Lamé parameters `(lambda, mu)`.
    pub fn lame(&self) -> (f64, f64) {
        let e = self.youngs_modulus;
        let nu = self.poisson_ratio;
        let mu = e / (2.0 * (1.0 + nu));
        let lambda = e * nu / ((1.0 + nu) * (1.0 - 2.0 * nu));
        (lambda, mu)
    }

    /// Longitudinal wave speed in metres per second.
    pub fn wave_speed(&self) -> f64 {
        let (lambda, mu) = self.lame();
        ((lambda + 2.0 * mu) / self.density).max(0.0).sqrt()
    }
}

/// A Cartesian finite-cell hyperelastic solid.
#[derive(Clone, Debug, PartialEq)]
pub struct SoftSystem {
    params: SoftParams,
    positions: Vec<DVec3>,
    velocities: Vec<DVec3>,
    rest_positions: Vec<DVec3>,
    mass: Vec<f64>,
    fixed: Vec<bool>,
    occupancy: Vec<f64>,
    step_index: u64,
}

impl SoftSystem {
    /// Build a grid with every cell fully occupied and every node free.
    pub fn new(params: SoftParams) -> Result<Self, SoftError> {
        params.validate()?;
        let cells = params.cell_count();
        let nodes = params.node_count();
        let occupancy = vec![1.0; cells];
        let rest_positions = rest_grid(&params);
        let mass = lumped_mass(&params, &occupancy);
        Ok(Self {
            params,
            positions: rest_positions.clone(),
            velocities: vec![DVec3::zero(); nodes],
            rest_positions,
            mass,
            fixed: vec![false; nodes],
            occupancy,
            step_index: 0,
        })
    }

    /// Current parameters.
    pub fn params(&self) -> &SoftParams {
        &self.params
    }

    /// Number of outer steps performed so far.
    pub fn step_index(&self) -> u64 {
        self.step_index
    }

    /// Volume fraction of every cell.
    pub fn occupancy(&self) -> &[f64] {
        &self.occupancy
    }

    /// Node positions.
    pub fn positions(&self) -> &[DVec3] {
        &self.positions
    }

    /// Node velocities.
    pub fn velocities(&self) -> &[DVec3] {
        &self.velocities
    }

    /// Lumped nodal masses.
    pub fn mass(&self) -> &[f64] {
        &self.mass
    }

    /// Whether a node is pinned.
    pub fn is_fixed(&self, node: usize) -> bool {
        self.fixed.get(node).copied().unwrap_or(false)
    }

    /// Node index from grid coordinates.
    pub fn node_index(&self, i: usize, j: usize, k: usize) -> usize {
        let [_, ny, nz] = self.params.node_resolution();
        (i * ny + j) * nz + k
    }

    /// Cell index from grid coordinates.
    pub fn cell_index(&self, i: usize, j: usize, k: usize) -> usize {
        let [_, ny, nz] = self.params.resolution;
        (i * ny + j) * nz + k
    }

    /// Rest position of a node.
    pub fn rest_position(&self, node: usize) -> Option<DVec3> {
        self.rest_positions.get(node).copied()
    }

    /// Current position of a node.
    pub fn node_position(&self, node: usize) -> Option<DVec3> {
        self.positions.get(node).copied()
    }

    /// Current velocity of a node.
    pub fn node_velocity(&self, node: usize) -> Option<DVec3> {
        self.velocities.get(node).copied()
    }

    /// Set a cell's volume fraction.
    pub fn set_occupancy(
        &mut self,
        cell: usize,
        fraction: f64,
    ) -> Result<(), SoftError> {
        if cell >= self.occupancy.len() {
            return Err(SoftError::CellOutOfRange);
        }
        if !fraction.is_finite() || !(0.0..=1.0).contains(&fraction) {
            return Err(SoftError::InvalidFraction);
        }
        self.occupancy[cell] = fraction;
        self.mass = lumped_mass(&self.params, &self.occupancy);
        Ok(())
    }

    /// Set the volume fraction of every cell in the half-open index box
    /// `[min, max)`.
    pub fn fill_cells(
        &mut self,
        min: [usize; 3],
        max: [usize; 3],
        fraction: f64,
    ) -> Result<(), SoftError> {
        if !fraction.is_finite() || !(0.0..=1.0).contains(&fraction) {
            return Err(SoftError::InvalidFraction);
        }
        let [nx, ny, nz] = self.params.resolution;
        if max[0] > nx || max[1] > ny || max[2] > nz {
            return Err(SoftError::CellOutOfRange);
        }
        for i in min[0]..max[0] {
            for j in min[1]..max[1] {
                for k in min[2]..max[2] {
                    let index = self.cell_index(i, j, k);
                    self.occupancy[index] = fraction;
                }
            }
        }
        self.mass = lumped_mass(&self.params, &self.occupancy);
        Ok(())
    }

    /// Pin or release a node.
    pub fn set_fixed(
        &mut self,
        node: usize,
        fixed: bool,
    ) -> Result<(), SoftError> {
        if node >= self.fixed.len() {
            return Err(SoftError::NodeOutOfRange);
        }
        self.fixed[node] = fixed;
        if fixed {
            self.velocities[node] = DVec3::zero();
        }
        Ok(())
    }

    /// Pin every node on the given grid layer (`axis` 0 = X, 1 = Y, 2 = Z).
    pub fn pin_layer(
        &mut self,
        axis: usize,
        layer: usize,
    ) -> Result<(), SoftError> {
        let [nx, ny, nz] = self.params.node_resolution();
        let layers = [nx, ny, nz];
        if axis >= 3 || layer >= layers[axis] {
            return Err(SoftError::NodeOutOfRange);
        }
        for i in 0..nx {
            for j in 0..ny {
                for k in 0..nz {
                    let on_layer = match axis {
                        0 => i == layer,
                        1 => j == layer,
                        _ => k == layer,
                    };
                    if on_layer {
                        let node = self.node_index(i, j, k);
                        self.fixed[node] = true;
                        self.velocities[node] = DVec3::zero();
                    }
                }
            }
        }
        Ok(())
    }

    /// Pin the lowest Y layer of nodes.
    pub fn pin_bottom(&mut self) -> Result<(), SoftError> {
        self.pin_layer(1, 0)
    }

    /// Pin the highest Y layer of nodes.
    pub fn pin_top(&mut self) -> Result<(), SoftError> {
        let [_, ny, _] = self.params.node_resolution();
        self.pin_layer(1, ny - 1)
    }

    /// Assign a velocity to a free node.
    pub fn set_node_velocity(
        &mut self,
        node: usize,
        velocity: DVec3,
    ) -> Result<(), SoftError> {
        if node >= self.velocities.len() {
            return Err(SoftError::NodeOutOfRange);
        }
        if !velocity.is_finite() {
            return Err(SoftError::InvalidParams);
        }
        if self.fixed[node] {
            return Err(SoftError::PinnedNode);
        }
        self.velocities[node] = velocity;
        Ok(())
    }

    /// Total mass in kilograms.
    pub fn total_mass(&self) -> f64 {
        self.mass.iter().sum()
    }

    /// Mass-weighted centre of mass.
    pub fn center_of_mass(&self) -> DVec3 {
        let total = self.total_mass();
        if total.is_nan() || total <= 0.0 {
            return DVec3::zero();
        }
        let sum = self
            .positions
            .iter()
            .zip(&self.mass)
            .fold(DVec3::zero(), |acc, (p, m)| acc + *p * *m);
        sum / total
    }

    /// Total kinetic energy in joules.
    pub fn kinetic_energy(&self) -> f64 {
        self.velocities
            .iter()
            .zip(&self.mass)
            .zip(&self.fixed)
            .map(|((v, m), fixed)| {
                if *fixed {
                    0.0
                } else {
                    0.5 * *m * v.length_squared()
                }
            })
            .sum()
    }

    /// Largest displacement from the rest configuration in metres.
    pub fn max_displacement(&self) -> f64 {
        self.positions
            .iter()
            .zip(&self.rest_positions)
            .map(|(p, r)| (*p - *r).length())
            .fold(0.0_f64, f64::max)
    }

    /// Displacement of one node from its rest position.
    pub fn displacement(&self, node: usize) -> Option<DVec3> {
        let position = *self.positions.get(node)?;
        let rest = *self.rest_positions.get(node)?;
        Some(position - rest)
    }

    fn inv_mass(&self, node: usize) -> f64 {
        if self.fixed[node] || self.mass[node] <= 0.0 {
            0.0
        } else {
            1.0 / self.mass[node]
        }
    }

    fn assemble_forces(&self, force: &mut [DVec3]) {
        let params = self.params;
        let h = params.cell_size;
        let (lambda, mu) = params.lame();
        let [nx, ny, nz] = params.resolution;
        let nry = ny + 1;
        let nrz = nz + 1;
        let cell_volume = h * h * h;
        let gp_weight = 0.125;
        let inv_sqrt3 = 1.0 / 3.0_f64.sqrt();
        let gp_coords = [0.5 - 0.5 * inv_sqrt3, 0.5 + 0.5 * inv_sqrt3];
        // Local node offsets of a hexahedron in (a, b, c) order.
        let offsets = [
            [0usize, 0usize, 0usize],
            [1, 0, 0],
            [0, 1, 0],
            [1, 1, 0],
            [0, 0, 1],
            [1, 0, 1],
            [0, 1, 1],
            [1, 1, 1],
        ];
        for i in 0..nx {
            for j in 0..ny {
                for k in 0..nz {
                    let cell = (i * ny + j) * nz + k;
                    let fraction = self.occupancy[cell];
                    if fraction <= 0.0 {
                        continue;
                    }
                    let v0 = cell_volume * fraction * gp_weight;
                    let mut nodes = [0usize; 8];
                    let mut disp = [DVec3::zero(); 8];
                    for (a, offset) in offsets.iter().enumerate() {
                        let node = ((i + offset[0]) * nry + (j + offset[1]))
                            * nrz
                            + (k + offset[2]);
                        nodes[a] = node;
                        disp[a] =
                            self.positions[node] - self.rest_positions[node];
                    }
                    for &xi in &gp_coords {
                        for &eta in &gp_coords {
                            for &zeta in &gp_coords {
                                let mut grads = [DVec3::zero(); 8];
                                for (a, offset) in offsets.iter().enumerate() {
                                    let (na, nb, nc) = (
                                        offset[0] as f64,
                                        offset[1] as f64,
                                        offset[2] as f64,
                                    );
                                    let nx_ =
                                        if na > 0.5 { xi } else { 1.0 - xi };
                                    let ny_ =
                                        if nb > 0.5 { eta } else { 1.0 - eta };
                                    let nz_ = if nc > 0.5 {
                                        zeta
                                    } else {
                                        1.0 - zeta
                                    };
                                    let dxi =
                                        (if na > 0.5 { 1.0 } else { -1.0 })
                                            * ny_
                                            * nz_;
                                    let deta =
                                        (if nb > 0.5 { 1.0 } else { -1.0 })
                                            * nx_
                                            * nz_;
                                    let dzeta =
                                        (if nc > 0.5 { 1.0 } else { -1.0 })
                                            * nx_
                                            * ny_;
                                    grads[a] = DVec3::new(dxi, deta, dzeta) / h;
                                }
                                // Deformation gradient F = I + sum u_a (x) grad N_a.
                                let mut f = DMat3::identity();
                                for a in 0..8 {
                                    let g = grads[a];
                                    let u = disp[a];
                                    f = mat_add(
                                        f,
                                        DMat3::from_cols(
                                            u * g.x,
                                            u * g.y,
                                            u * g.z,
                                        ),
                                    );
                                }
                                let j_det = f.determinant();
                                if !j_det.is_finite() || j_det <= 1.0e-6 {
                                    continue;
                                }
                                // St. Venant-Kirchhoff: S = lambda tr(E) I + 2 mu E.
                                let ft_f = f.transpose() * f;
                                let mut e = mat_scale(
                                    mat_sub(ft_f, DMat3::identity()),
                                    0.5,
                                );
                                let trace =
                                    e.cols[0].x + e.cols[1].y + e.cols[2].z;
                                let mut s_mat = mat_scale(e, 2.0 * mu);
                                s_mat = mat_add(
                                    s_mat,
                                    mat_scale(
                                        DMat3::identity(),
                                        lambda * trace,
                                    ),
                                );
                                e = s_mat;
                                let p = f * e;
                                for a in 0..8 {
                                    force[nodes[a]] -= p * grads[a] * v0;
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    fn substep(&mut self, dt: f64) -> f64 {
        let nodes = self.positions.len();
        let mut force = vec![DVec3::zero(); nodes];
        for ((force, fixed), mass) in
            force.iter_mut().zip(&self.fixed).zip(&self.mass)
        {
            if !*fixed && *mass > 0.0 {
                *force = self.params.gravity * *mass;
            }
        }
        self.assemble_forces(&mut force);
        let mut residual = 0.0_f64;
        let damping_factor = 1.0 / (1.0 + self.params.damping * dt);
        for (node, force_node) in force.iter().enumerate() {
            let inv = self.inv_mass(node);
            if inv <= 0.0 {
                self.velocities[node] = DVec3::zero();
                continue;
            }
            let acceleration = *force_node * inv;
            if !acceleration.is_finite() {
                return f64::INFINITY;
            }
            residual = residual.max(acceleration.length());
            let mut velocity = self.velocities[node] + acceleration * dt;
            velocity *= damping_factor;
            self.velocities[node] = velocity;
            self.positions[node] += velocity * dt;
            if !self.positions[node].is_finite() || !velocity.is_finite() {
                return f64::INFINITY;
            }
        }
        residual
    }

    fn substep_count(&self, dt: f64) -> u32 {
        let c = self.params.wave_speed();
        if c <= 0.0 {
            return 1;
        }
        let dt_max = 0.3 * self.params.cell_size / c;
        let needed = (dt / dt_max).ceil();
        if !needed.is_finite() || needed <= 1.0 {
            1
        } else {
            (needed as u32).min(self.params.max_substeps)
        }
    }
}

fn rest_grid(params: &SoftParams) -> Vec<DVec3> {
    let [nx, ny, nz] = params.node_resolution();
    let h = params.cell_size;
    let mut out = Vec::with_capacity(nx * ny * nz);
    for i in 0..nx {
        for j in 0..ny {
            for k in 0..nz {
                out.push(
                    params.origin
                        + DVec3::new(i as f64 * h, j as f64 * h, k as f64 * h),
                );
            }
        }
    }
    out
}

fn lumped_mass(params: &SoftParams, occupancy: &[f64]) -> Vec<f64> {
    let [nx, ny, nz] = params.resolution;
    let [nrx, nry, nrz] = params.node_resolution();
    let mut mass = vec![0.0_f64; nrx * nry * nrz];
    let cell_mass = params.density * params.cell_size.powi(3) / 8.0;
    for i in 0..nx {
        for j in 0..ny {
            for k in 0..nz {
                let cell = (i * ny + j) * nz + k;
                let fraction = occupancy[cell];
                if fraction <= 0.0 {
                    continue;
                }
                let share = cell_mass * fraction;
                for di in 0..=1 {
                    for dj in 0..=1 {
                        for dk in 0..=1 {
                            let node =
                                ((i + di) * nry + (j + dj)) * nrz + (k + dk);
                            mass[node] += share;
                        }
                    }
                }
            }
        }
    }
    mass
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

fn mat_scale(m: DMat3, s: f64) -> DMat3 {
    DMat3::from_cols(m.cols[0] * s, m.cols[1] * s, m.cols[2] * s)
}

impl Solver for SoftSystem {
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
        let substeps = self.substep_count(config.dt).max(config.substeps);
        let dt = config.dt / substeps as f64;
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
        writer.u32(SOFT_MAGIC);
        write_params(&mut writer, &self.params);
        writer.u64(self.step_index);
        writer.u32(self.positions.len() as u32);
        writer.u32(self.occupancy.len() as u32);
        for (position, velocity) in self.positions.iter().zip(&self.velocities)
        {
            write_vec3(&mut writer, *position);
            write_vec3(&mut writer, *velocity);
        }
        for node in 0..self.positions.len() {
            writer.u32(if self.fixed[node] { 1 } else { 0 });
            writer.f64(self.mass[node]);
        }
        for fraction in &self.occupancy {
            writer.f64(*fraction);
        }
        writer.finish()
    }

    fn restore(&mut self, bytes: &[u8]) -> Result<(), CheckpointError> {
        let mut reader = CheckpointReader::open(bytes)?;
        if reader.u32()? != SOFT_MAGIC {
            return Err(CheckpointError::Malformed(
                "not a soft-body checkpoint",
            ));
        }
        let params = read_params(&mut reader)?;
        params
            .validate()
            .map_err(|_| CheckpointError::Malformed("bad parameters"))?;
        let step_index = reader.u64()?;
        let nodes = reader.u32()? as usize;
        let cells = reader.u32()? as usize;
        if nodes != params.node_count() || cells != params.cell_count() {
            return Err(CheckpointError::Malformed("grid size mismatch"));
        }
        let mut positions = Vec::with_capacity(nodes);
        let mut velocities = Vec::with_capacity(nodes);
        for _ in 0..nodes {
            let position = read_vec3(&mut reader)?;
            let velocity = read_vec3(&mut reader)?;
            positions.push(position);
            velocities.push(velocity);
        }
        let mut fixed = Vec::with_capacity(nodes);
        let mut mass = Vec::with_capacity(nodes);
        for _ in 0..nodes {
            let flag = reader.u32()?;
            if flag > 1 {
                return Err(CheckpointError::Malformed("bad fixed flag"));
            }
            fixed.push(flag == 1);
            let m = reader.f64()?;
            if !m.is_finite() || m < 0.0 {
                return Err(CheckpointError::Malformed("bad node mass"));
            }
            mass.push(m);
        }
        let mut occupancy = Vec::with_capacity(cells);
        for _ in 0..cells {
            let fraction = reader.f64()?;
            if !fraction.is_finite() || !(0.0..=1.0).contains(&fraction) {
                return Err(CheckpointError::Malformed("bad occupancy"));
            }
            occupancy.push(fraction);
        }
        if !reader.is_empty() {
            return Err(CheckpointError::Malformed("trailing bytes"));
        }
        self.params = params;
        self.rest_positions = rest_grid(&params);
        self.positions = positions;
        self.velocities = velocities;
        self.mass = mass;
        self.fixed = fixed;
        self.occupancy = occupancy;
        self.step_index = step_index;
        Ok(())
    }

    fn state_hash(&self) -> u64 {
        let nodes = self.positions.len();
        let mut values =
            Vec::with_capacity(24 + nodes * 8 + self.occupancy.len());
        values.push(self.step_index as f64);
        values.extend_from_slice(&[
            self.params.resolution[0] as f64,
            self.params.resolution[1] as f64,
            self.params.resolution[2] as f64,
            self.params.cell_size,
            self.params.density,
            self.params.youngs_modulus,
            self.params.poisson_ratio,
            self.params.origin.x,
            self.params.origin.y,
            self.params.origin.z,
            self.params.gravity.x,
            self.params.gravity.y,
            self.params.gravity.z,
            self.params.damping,
            self.params.max_substeps as f64,
            self.params.tolerance,
        ]);
        for node in 0..nodes {
            let p = self.positions[node];
            let v = self.velocities[node];
            values.extend_from_slice(&[
                p.x,
                p.y,
                p.z,
                v.x,
                v.y,
                v.z,
                self.mass[node],
                if self.fixed[node] { 1.0 } else { 0.0 },
            ]);
        }
        values.extend_from_slice(&self.occupancy);
        hash_f64s(&values)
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

fn write_params(writer: &mut CheckpointWriter, params: &SoftParams) {
    writer
        .u32(params.resolution[0] as u32)
        .u32(params.resolution[1] as u32)
        .u32(params.resolution[2] as u32)
        .f64(params.cell_size)
        .f64(params.density)
        .f64(params.youngs_modulus)
        .f64(params.poisson_ratio);
    write_vec3(writer, params.origin);
    write_vec3(writer, params.gravity);
    writer
        .f64(params.damping)
        .u32(params.max_substeps)
        .f64(params.tolerance);
}

fn read_params(
    reader: &mut CheckpointReader<'_>,
) -> Result<SoftParams, CheckpointError> {
    Ok(SoftParams {
        resolution: [
            reader.u32()? as usize,
            reader.u32()? as usize,
            reader.u32()? as usize,
        ],
        cell_size: reader.f64()?,
        density: reader.f64()?,
        youngs_modulus: reader.f64()?,
        poisson_ratio: reader.f64()?,
        origin: read_vec3(reader)?,
        gravity: read_vec3(reader)?,
        damping: reader.f64()?,
        max_substeps: reader.u32()?,
        tolerance: reader.f64()?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn params() -> SoftParams {
        SoftParams {
            resolution: [2, 3, 2],
            cell_size: 0.1,
            density: 1000.0,
            youngs_modulus: 5.0e4,
            poisson_ratio: 0.3,
            damping: 0.5,
            ..SoftParams::default()
        }
    }

    #[test]
    fn invalid_params_and_indices_are_rejected() {
        assert!(
            SoftParams {
                resolution: [0, 2, 2],
                ..SoftParams::default()
            }
            .validate()
            .is_err()
        );
        assert!(
            SoftParams {
                poisson_ratio: 0.5,
                ..SoftParams::default()
            }
            .validate()
            .is_err()
        );
        assert!(
            SoftParams {
                resolution: [40, 40, 40],
                ..SoftParams::default()
            }
            .validate()
            .is_err()
        );
        let mut system = SoftSystem::new(params()).unwrap();
        assert!(system.set_occupancy(10_000, 0.5).is_err());
        assert!(system.set_occupancy(0, 1.5).is_err());
        assert!(system.set_fixed(10_000, true).is_err());
        assert!(system.fill_cells([0, 0, 0], [9, 9, 9], 0.5).is_err());
    }

    #[test]
    fn occupancy_scales_mass_and_volume() {
        let mut system = SoftSystem::new(params()).unwrap();
        let cells = params().cell_count() as f64;
        let full = system.total_mass();
        assert!((full - 1000.0 * 0.001 * cells).abs() < 1e-9);
        system.fill_cells([0, 0, 0], [1, 1, 1], 0.5).unwrap();
        let expected = full - 0.5 * 1000.0 * 0.001;
        assert!((system.total_mass() - expected).abs() < 1e-9);
        system.set_occupancy(0, 0.0).unwrap();
        assert!(
            (system.total_mass() - (expected - 0.5 * 1000.0 * 0.001)).abs()
                < 1e-9
        );
        let empty = SoftSystem::new(SoftParams {
            gravity: DVec3::zero(),
            ..params()
        })
        .unwrap();
        assert!(empty.kinetic_energy() == 0.0);
    }

    #[test]
    fn pinned_top_stretches_under_gravity() {
        let mut system = SoftSystem::new(SoftParams {
            gravity: DVec3::new(0.0, -9.81, 0.0),
            ..params()
        })
        .unwrap();
        system.pin_top().unwrap();
        let [_, ny, _] = params().node_resolution();
        let top = system.node_index(1, ny - 1, 1);
        let top_rest = system.node_position(top).unwrap();
        let bottom = system.node_index(1, 0, 1);
        let bottom_rest = system.node_position(bottom).unwrap();
        let config = StepConfig {
            dt: 1.0 / 60.0,
            substeps: 1,
            solver_iterations: 1,
            seed: 0,
        };
        for _ in 0..120 {
            let receipt = system.step(&config);
            assert!(receipt.max_residual.is_finite());
        }
        let top_now = system.node_position(top).unwrap();
        let bottom_now = system.node_position(bottom).unwrap();
        assert!((top_now - top_rest).length() < 1e-12);
        assert!(bottom_now.y < bottom_rest.y - 1e-6);
        assert!(system.max_displacement().is_finite());
        assert!(system.kinetic_energy().is_finite());
    }

    #[test]
    fn damping_dissipates_vibration_energy() {
        let mut system = SoftSystem::new(SoftParams {
            gravity: DVec3::zero(),
            damping: 2.0,
            ..params()
        })
        .unwrap();
        system.pin_bottom().unwrap();
        let [nrx, _, nrz] = params().node_resolution();
        for i in 0..nrx {
            for k in 0..nrz {
                let node = system.node_index(i, 1, k);
                system
                    .set_node_velocity(node, DVec3::new(0.5, 0.0, 0.0))
                    .unwrap();
            }
        }
        assert!(system.kinetic_energy() > 0.0);
        assert!(system.set_node_velocity(0, DVec3::zero()).is_err());
        let config = StepConfig::default();
        let initial = system.kinetic_energy();
        for _ in 0..120 {
            system.step(&config);
            assert!(system.kinetic_energy().is_finite());
        }
        let final_energy = system.kinetic_energy();
        assert!(
            final_energy < initial * 0.5,
            "energy {final_energy} initial {initial}"
        );
    }

    #[test]
    fn stepping_is_deterministic_and_checkpoint_round_trips() {
        let config = StepConfig::default();
        let mut a = SoftSystem::new(params()).unwrap();
        a.pin_bottom().unwrap();
        a.set_occupancy(3, 0.75).unwrap();
        let mut b = a.clone();
        for _ in 0..4 {
            a.step(&config);
        }
        let bytes = a.checkpoint();
        b.set_occupancy(0, 0.1).unwrap();
        b.restore(&bytes).unwrap();
        assert_eq!(a.state_hash(), b.state_hash());
        for _ in 0..4 {
            a.step(&config);
            b.step(&config);
        }
        assert_eq!(a.state_hash(), b.state_hash());
        let mut tampered = bytes.clone();
        tampered[16] ^= 0xFF;
        assert!(b.restore(&tampered).is_err());
    }

    #[test]
    fn invalid_step_config_is_reported() {
        let mut system = SoftSystem::new(params()).unwrap();
        let receipt = system.step(&StepConfig {
            dt: f64::NAN,
            ..StepConfig::default()
        });
        assert!(!receipt.converged);
        assert!(!receipt.max_residual.is_finite());
        assert_eq!(system.step_index(), 0);
        let ok = system.step(&StepConfig::default());
        assert!(ok.max_residual.is_finite());
        assert_eq!(system.step_index(), 1);
    }
}
