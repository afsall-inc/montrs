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

//! Particle/grid transfers of the APIC liquid solver.
//!
//! The transfers use the quadratic B-spline from [`crate::kernel`]. Because
//! its second moment is `h^2 / 4` per axis, the affine velocity matrix of a
//! particle is recovered by a single rescale — no per-particle moment matrix
//! has to be inverted, which keeps the pass deterministic and allocation
//! free.
//!
//! All loops visit particles in index order and lattice nodes in ascending
//! order, so the floating-point summation sequence is fixed.

use crate::{
    error::{FluidError, FluidResult},
    kernel::{QUADRATIC_SECOND_MOMENT, Stencil1},
    mac::MacGrid,
};
use montrs_math::DVec3;

/// Scratch buffers reused by [`particle_to_grid`].
#[derive(Clone, Debug, Default)]
pub struct TransferBuffers {
    /// Mass accumulated on x-faces.
    pub mass_u: Vec<f64>,
    /// Mass accumulated on y-faces.
    pub mass_v: Vec<f64>,
    /// Mass accumulated on z-faces.
    pub mass_w: Vec<f64>,
    /// x-momentum accumulated on x-faces.
    pub momentum_u: Vec<f64>,
    /// y-momentum accumulated on y-faces.
    pub momentum_v: Vec<f64>,
    /// z-momentum accumulated on z-faces.
    pub momentum_w: Vec<f64>,
    /// Particles per cell.
    pub cell_count: Vec<u32>,
    /// Thin-sheet particles per cell.
    pub cell_thin: Vec<u32>,
}

impl TransferBuffers {
    /// Allocate buffers sized for `grid`.
    pub fn new(grid: &MacGrid) -> Self {
        let mut buffers = Self::default();
        buffers.resize_for(grid);
        buffers
    }

    /// Zero every entry and resize to `grid`.
    pub fn resize_for(&mut self, grid: &MacGrid) {
        self.mass_u = vec![0.0; grid.u_len()];
        self.mass_v = vec![0.0; grid.v_len()];
        self.mass_w = vec![0.0; grid.w_len()];
        self.momentum_u = vec![0.0; grid.u_len()];
        self.momentum_v = vec![0.0; grid.v_len()];
        self.momentum_w = vec![0.0; grid.w_len()];
        self.cell_count = vec![0; grid.cell_count()];
        self.cell_thin = vec![0; grid.cell_count()];
    }
}

/// Cell a particle belongs to, clamped into the domain; `None` when the
/// position is not finite.
pub fn cell_of(grid: &MacGrid, p: DVec3) -> Option<usize> {
    if !p.is_finite() {
        return None;
    }
    let gx = ((p.x - grid.origin.x) / grid.h).floor();
    let gy = ((p.y - grid.origin.y) / grid.h).floor();
    let gz = ((p.z - grid.origin.z) / grid.h).floor();
    if !gx.is_finite() || !gy.is_finite() || !gz.is_finite() {
        return None;
    }
    let i = (gx.max(0.0) as usize).min(grid.nx - 1);
    let j = (gy.max(0.0) as usize).min(grid.ny - 1);
    let k = (gz.max(0.0) as usize).min(grid.nz - 1);
    grid.cell_index(i, j, k)
}

/// Apply the affine matrix `c` (row-major, 3x3) to `d`.
fn affine_apply(c: &[f64; 9], d: DVec3) -> DVec3 {
    DVec3::new(
        c[0] * d.x + c[1] * d.y + c[2] * d.z,
        c[3] * d.x + c[4] * d.y + c[5] * d.z,
        c[6] * d.x + c[7] * d.y + c[8] * d.z,
    )
}

fn node_in_range(node: i64, len: usize) -> Option<usize> {
    if node >= 0 && (node as usize) < len {
        Some(node as usize)
    } else {
        None
    }
}

/// Lattice description of one velocity component.
struct Lattice {
    dims: (usize, usize, usize),
    offset: (f64, f64, f64),
}

const U_LATTICE_OFFSET: (f64, f64, f64) = (0.0, 0.5, 0.5);
const V_LATTICE_OFFSET: (f64, f64, f64) = (0.5, 0.0, 0.5);
const W_LATTICE_OFFSET: (f64, f64, f64) = (0.5, 0.5, 0.0);

fn lattice_position(
    grid: &MacGrid,
    lattice: &Lattice,
    i: usize,
    j: usize,
    k: usize,
) -> DVec3 {
    DVec3::new(
        grid.origin.x + grid.h * (i as f64 + lattice.offset.0),
        grid.origin.y + grid.h * (j as f64 + lattice.offset.1),
        grid.origin.z + grid.h * (k as f64 + lattice.offset.2),
    )
}

#[allow(clippy::too_many_arguments)]
fn splat_component(
    grid: &MacGrid,
    lattice: &Lattice,
    p: DVec3,
    particle_velocity: DVec3,
    affine: &[f64; 9],
    component: usize,
    particle_mass: f64,
    mass: &mut [f64],
    momentum: &mut [f64],
) {
    let (nx, ny, nz) = lattice.dims;
    let coords = (
        (p.x - grid.origin.x) / grid.h - lattice.offset.0,
        (p.y - grid.origin.y) / grid.h - lattice.offset.1,
        (p.z - grid.origin.z) / grid.h - lattice.offset.2,
    );
    let sx = Stencil1::new(coords.0);
    let sy = Stencil1::new(coords.1);
    let sz = Stencil1::new(coords.2);
    for a in 0..3 {
        let Some(i) = node_in_range(sx.node(a), nx) else {
            continue;
        };
        for b in 0..3 {
            let Some(j) = node_in_range(sy.node(b), ny) else {
                continue;
            };
            for c in 0..3 {
                let Some(k) = node_in_range(sz.node(c), nz) else {
                    continue;
                };
                let weight = sx.weights[a] * sy.weights[b] * sz.weights[c];
                if weight == 0.0 {
                    continue;
                }
                let node = lattice_position(grid, lattice, i, j, k);
                let velocity =
                    particle_velocity + affine_apply(affine, node - p);
                let value = match component {
                    0 => velocity.x,
                    1 => velocity.y,
                    _ => velocity.z,
                };
                let idx = i + nx * (j + ny * k);
                mass[idx] += particle_mass * weight;
                momentum[idx] += particle_mass * weight * value;
            }
        }
    }
}

/// Transfer particle velocities onto the grid.
///
/// The grid velocity is replaced by the mass-weighted particle velocity; faces
/// that received no mass are set to zero. `buffers` is resized and zeroed.
#[allow(clippy::too_many_arguments)]
pub fn particle_to_grid(
    grid: &mut MacGrid,
    positions: &[DVec3],
    velocities: &[DVec3],
    affine: &[[f64; 9]],
    thin: &[bool],
    particle_mass: f64,
    buffers: &mut TransferBuffers,
) -> FluidResult<()> {
    if velocities.len() != positions.len()
        || affine.len() != positions.len()
        || thin.len() != positions.len()
    {
        return Err(FluidError::invalid(
            "particles",
            "position, velocity, affine and thin-sheet arrays must have the \
             same length",
        ));
    }
    if !particle_mass.is_finite() || particle_mass <= 0.0 {
        return Err(FluidError::invalid(
            "particle_mass",
            "particle mass must be finite and positive",
        ));
    }
    buffers.resize_for(grid);

    let u_lattice = Lattice {
        dims: (grid.nx + 1, grid.ny, grid.nz),
        offset: U_LATTICE_OFFSET,
    };
    let v_lattice = Lattice {
        dims: (grid.nx, grid.ny + 1, grid.nz),
        offset: V_LATTICE_OFFSET,
    };
    let w_lattice = Lattice {
        dims: (grid.nx, grid.ny, grid.nz + 1),
        offset: W_LATTICE_OFFSET,
    };

    for index in 0..positions.len() {
        let p = positions[index];
        if !p.is_finite() {
            continue;
        }
        let velocity = velocities[index];
        if !velocity.is_finite() {
            continue;
        }
        let matrix = &affine[index];
        splat_component(
            grid,
            &u_lattice,
            p,
            velocity,
            matrix,
            0,
            particle_mass,
            &mut buffers.mass_u,
            &mut buffers.momentum_u,
        );
        splat_component(
            grid,
            &v_lattice,
            p,
            velocity,
            matrix,
            1,
            particle_mass,
            &mut buffers.mass_v,
            &mut buffers.momentum_v,
        );
        splat_component(
            grid,
            &w_lattice,
            p,
            velocity,
            matrix,
            2,
            particle_mass,
            &mut buffers.mass_w,
            &mut buffers.momentum_w,
        );
        if let Some(cell) = cell_of(grid, p) {
            buffers.cell_count[cell] += 1;
            if thin[index] {
                buffers.cell_thin[cell] += 1;
            }
        }
    }

    divide_momentum(&mut grid.u, &buffers.momentum_u, &buffers.mass_u);
    divide_momentum(&mut grid.v, &buffers.momentum_v, &buffers.mass_v);
    divide_momentum(&mut grid.w, &buffers.momentum_w, &buffers.mass_w);
    Ok(())
}

fn divide_momentum(velocity: &mut [f64], momentum: &[f64], mass: &[f64]) {
    for ((v, m), p) in velocity.iter_mut().zip(mass.iter()).zip(momentum.iter())
    {
        *v = if *m > 0.0 && m.is_finite() {
            p / m
        } else {
            0.0
        };
    }
}

#[allow(clippy::too_many_arguments)]
fn gather_component(
    grid: &MacGrid,
    lattice: &Lattice,
    p: DVec3,
    values: &[f64],
    weight_sum: &mut f64,
    velocity_sum: &mut f64,
    gradient: &mut [f64; 3],
) {
    let (nx, ny, nz) = lattice.dims;
    let coords = (
        (p.x - grid.origin.x) / grid.h - lattice.offset.0,
        (p.y - grid.origin.y) / grid.h - lattice.offset.1,
        (p.z - grid.origin.z) / grid.h - lattice.offset.2,
    );
    let sx = Stencil1::new(coords.0);
    let sy = Stencil1::new(coords.1);
    let sz = Stencil1::new(coords.2);
    for a in 0..3 {
        let Some(i) = node_in_range(sx.node(a), nx) else {
            continue;
        };
        for b in 0..3 {
            let Some(j) = node_in_range(sy.node(b), ny) else {
                continue;
            };
            for c in 0..3 {
                let Some(k) = node_in_range(sz.node(c), nz) else {
                    continue;
                };
                let weight = sx.weights[a] * sy.weights[b] * sz.weights[c];
                if weight == 0.0 {
                    continue;
                }
                let node = lattice_position(grid, lattice, i, j, k);
                let d = node - p;
                let value = values[i + nx * (j + ny * k)];
                *weight_sum += weight;
                *velocity_sum += weight * value;
                gradient[0] += weight * value * d.x;
                gradient[1] += weight * value * d.y;
                gradient[2] += weight * value * d.z;
            }
        }
    }
}

/// Transfer the grid velocity back to the particles (APIC).
///
/// Each particle receives the interpolated velocity and the affine matrix
/// `C = (4 / h^2) * sum_i w_i * u_i * (x_i - x_p)^T`, which is the exact
/// least-squares fit for the quadratic B-spline.
pub fn grid_to_particle(
    grid: &MacGrid,
    positions: &[DVec3],
    velocities: &mut [DVec3],
    affine: &mut [[f64; 9]],
) -> FluidResult<()> {
    if velocities.len() != positions.len() || affine.len() != positions.len() {
        return Err(FluidError::invalid(
            "particles",
            "position, velocity and affine arrays must have the same length",
        ));
    }
    let u_lattice = Lattice {
        dims: (grid.nx + 1, grid.ny, grid.nz),
        offset: U_LATTICE_OFFSET,
    };
    let v_lattice = Lattice {
        dims: (grid.nx, grid.ny + 1, grid.nz),
        offset: V_LATTICE_OFFSET,
    };
    let w_lattice = Lattice {
        dims: (grid.nx, grid.ny, grid.nz + 1),
        offset: W_LATTICE_OFFSET,
    };
    let scale = 1.0 / (QUADRATIC_SECOND_MOMENT * grid.h * grid.h);

    for index in 0..positions.len() {
        let p = positions[index];
        if !p.is_finite() {
            continue;
        }
        let mut new_velocity = DVec3::zero();
        let mut new_affine = [0.0f64; 9];
        for (component, (lattice, values)) in [
            (&u_lattice, &grid.u),
            (&v_lattice, &grid.v),
            (&w_lattice, &grid.w),
        ]
        .into_iter()
        .enumerate()
        {
            let mut weight_sum = 0.0;
            let mut velocity_sum = 0.0;
            let mut gradient = [0.0f64; 3];
            gather_component(
                grid,
                lattice,
                p,
                values,
                &mut weight_sum,
                &mut velocity_sum,
                &mut gradient,
            );
            if weight_sum <= 0.0 {
                continue;
            }
            let value = velocity_sum / weight_sum;
            match component {
                0 => new_velocity.x = value,
                1 => new_velocity.y = value,
                _ => new_velocity.z = value,
            }
            let row = component * 3;
            new_affine[row] = gradient[0] * scale;
            new_affine[row + 1] = gradient[1] * scale;
            new_affine[row + 2] = gradient[2] * scale;
        }
        velocities[index] = new_velocity;
        affine[index] = new_affine;
    }
    Ok(())
}

/// Number of particles within `radius` of each particle, itself excluded.
///
/// Particles are bucketed by grid cell and visited in ascending index order,
/// so the result does not depend on any hash or sort.
pub fn neighbour_counts(
    grid: &MacGrid,
    positions: &[DVec3],
    radius: f64,
) -> FluidResult<Vec<u32>> {
    if !radius.is_finite() || radius <= 0.0 {
        return Err(FluidError::invalid(
            "radius",
            "neighbour radius must be finite and positive",
        ));
    }
    let n = positions.len();
    let cells = grid.cell_count();
    let mut head = vec![usize::MAX; cells];
    let mut next = vec![usize::MAX; n];
    for index in (0..n).rev() {
        let Some(cell) = cell_of(grid, positions[index]) else {
            continue;
        };
        next[index] = head[cell];
        head[cell] = index;
    }

    let radius_squared = radius * radius;
    let reach = (radius / grid.h).ceil().max(1.0) as i64;
    let mut counts = vec![0u32; n];
    for index in 0..n {
        let p = positions[index];
        if !p.is_finite() {
            continue;
        }
        let cx = ((p.x - grid.origin.x) / grid.h).floor() as i64;
        let cy = ((p.y - grid.origin.y) / grid.h).floor() as i64;
        let cz = ((p.z - grid.origin.z) / grid.h).floor() as i64;
        let mut count = 0u32;
        for dk in -reach..=reach {
            let k = cz + dk;
            if k < 0 || k >= grid.nz as i64 {
                continue;
            }
            for dj in -reach..=reach {
                let j = cy + dj;
                if j < 0 || j >= grid.ny as i64 {
                    continue;
                }
                for di in -reach..=reach {
                    let i = cx + di;
                    if i < 0 || i >= grid.nx as i64 {
                        continue;
                    }
                    let cell = i as usize
                        + grid.nx * (j as usize + grid.ny * k as usize);
                    let mut other = head[cell];
                    while other != usize::MAX {
                        if other != index {
                            let d = positions[other] - p;
                            if d.length_squared() <= radius_squared {
                                count += 1;
                            }
                        }
                        other = next[other];
                    }
                }
            }
        }
        counts[index] = count;
    }
    Ok(counts)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grid() -> MacGrid {
        MacGrid::new(6, 6, 6, 1.0, DVec3::zero()).unwrap()
    }

    #[test]
    fn uniform_velocity_transfers_exactly() {
        let mut g = grid();
        let positions =
            vec![DVec3::new(2.3, 2.4, 2.5), DVec3::new(3.1, 2.2, 2.7)];
        let velocities =
            vec![DVec3::new(1.0, -2.0, 0.5), DVec3::new(1.0, -2.0, 0.5)];
        let affine = vec![[0.0; 9]; 2];
        let thin = vec![false; 2];
        let mut buffers = TransferBuffers::new(&g);
        particle_to_grid(
            &mut g,
            &positions,
            &velocities,
            &affine,
            &thin,
            1.0,
            &mut buffers,
        )
        .unwrap();
        let idx = g.u_index(3, 2, 2).unwrap();
        assert!((g.u[idx] - 1.0).abs() < 1e-12);
        let idx_v = g.v_index(2, 3, 2).unwrap();
        assert!((g.v[idx_v] + 2.0).abs() < 1e-12);
        assert_eq!(buffers.cell_count.iter().sum::<u32>(), 2);
    }

    #[test]
    fn affine_velocity_field_is_reproduced() {
        let mut g = grid();
        let p = DVec3::new(2.5, 2.5, 2.5);
        // v(x) = (x - p) * 2 on the x component.
        let affine = [2.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0];
        let mut buffers = TransferBuffers::new(&g);
        particle_to_grid(
            &mut g,
            &[p],
            &[DVec3::zero()],
            &[affine],
            &[false],
            1.0,
            &mut buffers,
        )
        .unwrap();
        // The left node sits one cell away, so its velocity is -2.
        let left = g.u_index(2, 2, 2).unwrap();
        assert!(g.u[left] < 0.0);
        assert!(g.u[g.u_index(3, 2, 2).unwrap()] > 0.0);
    }

    #[test]
    fn grid_to_particle_recovers_linear_fields() {
        let mut g = grid();
        for k in 0..g.nz {
            for j in 0..g.ny {
                for i in 0..=g.nx {
                    let idx = g.u_index(i, j, k).unwrap();
                    g.u[idx] = 0.5 * i as f64;
                }
            }
        }
        let positions = vec![DVec3::new(2.4, 2.5, 2.5)];
        let mut velocities = vec![DVec3::zero()];
        let mut affine = vec![[0.0; 9]];
        grid_to_particle(&g, &positions, &mut velocities, &mut affine).unwrap();
        assert!((velocities[0].x - 1.2).abs() < 1e-9, "{}", velocities[0].x);
        assert!((affine[0][0] - 0.5).abs() < 1e-6, "{}", affine[0][0]);
    }

    #[test]
    fn transfers_reject_mismatched_input() {
        let mut g = grid();
        let mut buffers = TransferBuffers::new(&g);
        assert!(
            particle_to_grid(
                &mut g,
                &[DVec3::zero()],
                &[],
                &[],
                &[],
                1.0,
                &mut buffers
            )
            .is_err()
        );
        assert!(
            particle_to_grid(
                &mut g,
                &[DVec3::zero()],
                &[DVec3::zero()],
                &[[0.0; 9]],
                &[false],
                0.0,
                &mut buffers
            )
            .is_err()
        );
        assert!(
            grid_to_particle(&g, &[DVec3::zero()], &mut [], &mut []).is_err()
        );
        assert!(neighbour_counts(&g, &[], 0.0).is_err());
    }

    #[test]
    fn neighbour_counts_are_symmetric_and_exclude_self() {
        let g = grid();
        let positions = vec![
            DVec3::new(2.0, 2.0, 2.0),
            DVec3::new(2.5, 2.0, 2.0),
            DVec3::new(5.0, 5.0, 5.0),
        ];
        let counts = neighbour_counts(&g, &positions, 1.0).unwrap();
        assert_eq!(counts[0], 1);
        assert_eq!(counts[1], 1);
        assert_eq!(counts[2], 0);
    }

    #[test]
    fn empty_transfer_leaves_a_quiescent_grid() {
        let mut g = grid();
        let mut buffers = TransferBuffers::new(&g);
        particle_to_grid(&mut g, &[], &[], &[], &[], 1.0, &mut buffers)
            .unwrap();
        assert_eq!(g.max_abs_velocity(), 0.0);
    }
}
