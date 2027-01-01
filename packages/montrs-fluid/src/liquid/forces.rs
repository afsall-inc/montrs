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

//! Body forces, viscosity and surface tension on the staggered grid.
//!
//! Every routine is a fixed-order sweep over the lattice, so the update
//! sequence — and therefore the floating-point result — is identical between
//! runs.

use crate::{
    error::{FluidError, FluidResult},
    liquid::transfer::TransferBuffers,
    mac::{APERTURE_EPSILON, MacGrid},
};
use montrs_math::DVec3;

/// Largest explicit diffusion coefficient that stays stable in 3D.
pub const MAX_VISCOSITY_COEFFICIENT: f64 = 0.25;

const NEIGHBOURS: [(i64, i64, i64); 6] = [
    (1, 0, 0),
    (-1, 0, 0),
    (0, 1, 0),
    (0, -1, 0),
    (0, 0, 1),
    (0, 0, -1),
];

fn diffuse_component(
    values: &mut [f64],
    apertures: &[f64],
    dims: (usize, usize, usize),
    coefficient: f64,
) {
    let (ni, nj, nk) = dims;
    let snapshot = values.to_vec();
    for k in 0..nk {
        for j in 0..nj {
            for i in 0..ni {
                let idx = i + ni * (j + nj * k);
                if apertures[idx] <= APERTURE_EPSILON {
                    values[idx] = 0.0;
                    continue;
                }
                let mut sum = 0.0;
                let mut count = 0.0;
                for (di, dj, dk) in NEIGHBOURS {
                    let a = i as i64 + di;
                    let b = j as i64 + dj;
                    let c = k as i64 + dk;
                    if a < 0 || b < 0 || c < 0 {
                        continue;
                    }
                    let (a, b, c) = (a as usize, b as usize, c as usize);
                    if a >= ni || b >= nj || c >= nk {
                        continue;
                    }
                    let neighbour = a + ni * (b + nj * c);
                    if apertures[neighbour] <= APERTURE_EPSILON {
                        continue;
                    }
                    sum += snapshot[neighbour];
                    count += 1.0;
                }
                if count > 0.0 {
                    let value = snapshot[idx];
                    values[idx] = value + coefficient * (sum / count - value);
                }
            }
        }
    }
}

/// Apply explicit viscosity diffusion to every open face.
///
/// `coefficient` is `nu * dt / h^2`; it is clamped to
/// [`MAX_VISCOSITY_COEFFICIENT`] so an aggressive timestep degrades to a
/// stronger smoothing instead of blowing up. Closed faces stay at zero.
pub fn apply_viscosity(
    grid: &mut MacGrid,
    coefficient: f64,
) -> FluidResult<()> {
    if !coefficient.is_finite() || coefficient < 0.0 {
        return Err(FluidError::invalid(
            "coefficient",
            "viscosity coefficient must be finite and non-negative",
        ));
    }
    let c = coefficient.min(MAX_VISCOSITY_COEFFICIENT);
    diffuse_component(
        &mut grid.u,
        &grid.au,
        (grid.nx + 1, grid.ny, grid.nz),
        c,
    );
    diffuse_component(
        &mut grid.v,
        &grid.av,
        (grid.nx, grid.ny + 1, grid.nz),
        c,
    );
    diffuse_component(
        &mut grid.w,
        &grid.aw,
        (grid.nx, grid.ny, grid.nz + 1),
        c,
    );
    Ok(())
}

/// Add a constant acceleration to every face that carries mass.
pub fn apply_body_force(
    grid: &mut MacGrid,
    buffers: &TransferBuffers,
    acceleration: DVec3,
    dt: f64,
) -> FluidResult<()> {
    if !acceleration.is_finite() || !dt.is_finite() {
        return Err(FluidError::invalid(
            "acceleration",
            "body acceleration and timestep must be finite",
        ));
    }
    for (value, mass) in grid.u.iter_mut().zip(buffers.mass_u.iter()) {
        if *mass > 0.0 {
            *value += dt * acceleration.x;
        }
    }
    for (value, mass) in grid.v.iter_mut().zip(buffers.mass_v.iter()) {
        if *mass > 0.0 {
            *value += dt * acceleration.y;
        }
    }
    for (value, mass) in grid.w.iter_mut().zip(buffers.mass_w.iter()) {
        if *mass > 0.0 {
            *value += dt * acceleration.z;
        }
    }
    Ok(())
}

/// Per-cell surface-tension acceleration from a particle density field.
///
/// The density is smoothed, re-centred into a pseudo level set
/// `phi = density - max / 2`, and the force is `strength * curvature * n`
/// where `n` is the outward normal of `phi` and the curvature is the
/// divergence of that normal. The curvature is clamped to `1 / h`, the largest
/// value a grid can represent. Cells flagged in `thin_cell` receive no
/// surface-tension force, which is what keeps thin sheets from being pulled
/// into beads.
pub fn surface_tension_acceleration(
    grid: &MacGrid,
    cell_density: &[f64],
    thin_cell: &[bool],
    strength: f64,
    smoothing_iterations: u32,
) -> FluidResult<Vec<DVec3>> {
    let cells = grid.cell_count();
    if cell_density.len() != cells || thin_cell.len() != cells {
        return Err(FluidError::invalid(
            "cell_density",
            "density and thin-cell masks must match the cell count",
        ));
    }
    if !strength.is_finite() || strength < 0.0 {
        return Err(FluidError::invalid(
            "strength",
            "surface tension strength must be finite and non-negative",
        ));
    }
    let mut out = vec![DVec3::zero(); cells];
    let mut density = cell_density.to_vec();
    for value in density.iter_mut() {
        if !value.is_finite() {
            *value = 0.0;
        }
    }
    for _ in 0..smoothing_iterations {
        density = smooth_cells(grid, &density);
    }
    let peak = density.iter().copied().fold(0.0_f64, f64::max);
    if peak <= 0.0 {
        return Ok(out);
    }
    let phi: Vec<f64> = density.iter().map(|d| d - 0.5 * peak).collect();

    let normals: Vec<DVec3> = (0..cells)
        .map(|cell| {
            let (i, j, k) = cell_coordinates(grid, cell);
            let gx = cell_value(grid, &phi, i + 1, j, k)
                - cell_value(grid, &phi, i - 1, j, k);
            let gy = cell_value(grid, &phi, i, j + 1, k)
                - cell_value(grid, &phi, i, j - 1, k);
            let gz = cell_value(grid, &phi, i, j, k + 1)
                - cell_value(grid, &phi, i, j, k - 1);
            let gradient = DVec3::new(gx, gy, gz) / (2.0 * grid.h);
            let length = gradient.length();
            if length <= 1e-12 {
                DVec3::zero()
            } else {
                -gradient / length
            }
        })
        .collect();

    let max_curvature = 1.0 / grid.h;
    for cell in 0..cells {
        if thin_cell[cell] {
            continue;
        }
        let normal = normals[cell];
        if normal.length_squared() <= 0.0 {
            continue;
        }
        let (i, j, k) = cell_coordinates(grid, cell);
        let divergence = (normals_at(grid, &normals, i + 1, j, k).x
            - normals_at(grid, &normals, i - 1, j, k).x
            + normals_at(grid, &normals, i, j + 1, k).y
            - normals_at(grid, &normals, i, j - 1, k).y
            + normals_at(grid, &normals, i, j, k + 1).z
            - normals_at(grid, &normals, i, j, k - 1).z)
            / (2.0 * grid.h);
        if !divergence.is_finite() {
            continue;
        }
        let curvature = divergence.clamp(-max_curvature, max_curvature);
        out[cell] = normal * (strength * curvature);
    }
    Ok(out)
}

fn cell_coordinates(grid: &MacGrid, cell: usize) -> (i64, i64, i64) {
    let i = cell % grid.nx;
    let j = (cell / grid.nx) % grid.ny;
    let k = cell / (grid.nx * grid.ny);
    (i as i64, j as i64, k as i64)
}

fn clamp_index(value: i64, len: usize) -> usize {
    if value < 0 {
        0
    } else if value as usize >= len {
        len - 1
    } else {
        value as usize
    }
}

fn cell_value(grid: &MacGrid, values: &[f64], i: i64, j: i64, k: i64) -> f64 {
    let i = clamp_index(i, grid.nx);
    let j = clamp_index(j, grid.ny);
    let k = clamp_index(k, grid.nz);
    values[i + grid.nx * (j + grid.ny * k)]
}

fn normals_at(
    grid: &MacGrid,
    normals: &[DVec3],
    i: i64,
    j: i64,
    k: i64,
) -> DVec3 {
    let i = clamp_index(i, grid.nx);
    let j = clamp_index(j, grid.ny);
    let k = clamp_index(k, grid.nz);
    normals[i + grid.nx * (j + grid.ny * k)]
}

fn smooth_cells(grid: &MacGrid, values: &[f64]) -> Vec<f64> {
    let mut out = vec![0.0; values.len()];
    for cell in 0..values.len() {
        let (i, j, k) = cell_coordinates(grid, cell);
        let mut sum = 0.0;
        let mut count = 0.0;
        for (di, dj, dk) in NEIGHBOURS {
            let a = i + di;
            let b = j + dj;
            let c = k + dk;
            if a < 0 || b < 0 || c < 0 {
                continue;
            }
            if a as usize >= grid.nx
                || b as usize >= grid.ny
                || c as usize >= grid.nz
            {
                continue;
            }
            sum += values
                [a as usize + grid.nx * (b as usize + grid.ny * c as usize)];
            count += 1.0;
        }
        out[cell] = if count > 0.0 {
            0.5 * values[cell] + 0.5 * sum / count
        } else {
            values[cell]
        };
    }
    out
}

/// Add a per-cell acceleration to the faces around it.
///
/// A face receives the mean of the two cells it separates; faces outside the
/// domain or with a closed aperture are skipped.
pub fn apply_cell_acceleration(
    grid: &mut MacGrid,
    acceleration: &[DVec3],
    dt: f64,
) -> FluidResult<()> {
    if acceleration.len() != grid.cell_count() {
        return Err(FluidError::invalid(
            "acceleration",
            "acceleration length does not match the cell count",
        ));
    }
    if !dt.is_finite() {
        return Err(FluidError::invalid("dt", "timestep must be finite"));
    }
    for k in 0..grid.nz {
        for j in 0..grid.ny {
            for i in 1..grid.nx {
                let idx = grid.u_index(i, j, k).unwrap_or(0);
                if grid.au[idx] <= APERTURE_EPSILON {
                    continue;
                }
                let left = (i - 1) + grid.nx * (j + grid.ny * k);
                let right = i + grid.nx * (j + grid.ny * k);
                grid.u[idx] +=
                    dt * 0.5 * (acceleration[left].x + acceleration[right].x);
            }
        }
    }
    for k in 0..grid.nz {
        for j in 1..grid.ny {
            for i in 0..grid.nx {
                let idx = grid.v_index(i, j, k).unwrap_or(0);
                if grid.av[idx] <= APERTURE_EPSILON {
                    continue;
                }
                let low = i + grid.nx * ((j - 1) + grid.ny * k);
                let high = i + grid.nx * (j + grid.ny * k);
                grid.v[idx] +=
                    dt * 0.5 * (acceleration[low].y + acceleration[high].y);
            }
        }
    }
    for k in 1..grid.nz {
        for j in 0..grid.ny {
            for i in 0..grid.nx {
                let idx = grid.w_index(i, j, k).unwrap_or(0);
                if grid.aw[idx] <= APERTURE_EPSILON {
                    continue;
                }
                let low = i + grid.nx * (j + grid.ny * (k - 1));
                let high = i + grid.nx * (j + grid.ny * k);
                grid.w[idx] +=
                    dt * 0.5 * (acceleration[low].z + acceleration[high].z);
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grid() -> MacGrid {
        let mut g = MacGrid::new(5, 5, 5, 1.0, DVec3::zero()).unwrap();
        for v in g.u.iter_mut() {
            *v = 1.0;
        }
        g
    }

    #[test]
    fn viscosity_smooths_a_bump() {
        let mut g = grid();
        let idx = g.u_index(2, 2, 2).unwrap();
        g.u[idx] = 5.0;
        apply_viscosity(&mut g, 0.2).unwrap();
        assert!(g.u[idx] < 5.0);
        assert!(g.u[idx] > 1.0);
        assert!(apply_viscosity(&mut g, -1.0).is_err());
        assert!(apply_viscosity(&mut g, f64::NAN).is_err());
    }

    #[test]
    fn viscosity_is_clamped_and_deterministic() {
        let mut a = grid();
        let mut b = grid();
        apply_viscosity(&mut a, 10.0).unwrap();
        apply_viscosity(&mut b, MAX_VISCOSITY_COEFFICIENT).unwrap();
        assert_eq!(a.u, b.u);
    }

    #[test]
    fn body_force_only_touches_faces_with_mass() {
        let mut g = grid();
        let mut buffers = TransferBuffers::new(&g);
        buffers.mass_u[g.u_index(2, 2, 2).unwrap()] = 1.0;
        let before = g.u[g.u_index(1, 1, 1).unwrap()];
        apply_body_force(&mut g, &buffers, DVec3::new(0.0, -9.8, 0.0), 0.1)
            .unwrap();
        assert_eq!(g.u[g.u_index(1, 1, 1).unwrap()], before);
        // u is the x component, so a y acceleration leaves it untouched.
        assert_eq!(g.u[g.u_index(2, 2, 2).unwrap()], 1.0);
        assert!(
            apply_body_force(
                &mut g,
                &buffers,
                DVec3::new(f64::NAN, 0.0, 0.0),
                0.1
            )
            .is_err()
        );
    }

    #[test]
    fn surface_tension_is_zero_for_uniform_density() {
        let g = MacGrid::new(5, 5, 5, 1.0, DVec3::zero()).unwrap();
        let density = vec![1.0; g.cell_count()];
        let thin = vec![false; g.cell_count()];
        let accel =
            surface_tension_acceleration(&g, &density, &thin, 1.0, 2).unwrap();
        assert!(accel.iter().all(|a| a.length() == 0.0));
    }

    #[test]
    fn surface_tension_pushes_a_blob_inwards() {
        let g = MacGrid::new(7, 7, 7, 1.0, DVec3::zero()).unwrap();
        let mut density = vec![0.0; g.cell_count()];
        let centre = g.cell_index(3, 3, 3).unwrap();
        density[centre] = 1.0;
        let thin = vec![false; g.cell_count()];
        let accel =
            surface_tension_acceleration(&g, &density, &thin, 1.0, 1).unwrap();
        assert!(accel.iter().any(|a| a.length() > 0.0));
        let mut total = DVec3::zero();
        for a in &accel {
            total += *a;
        }
        assert!(total.length() < 1e-9, "net force {total:?}");
    }

    #[test]
    fn thin_cells_are_skipped() {
        let g = MacGrid::new(7, 7, 7, 1.0, DVec3::zero()).unwrap();
        let mut density = vec![0.0; g.cell_count()];
        density[g.cell_index(3, 3, 3).unwrap()] = 1.0;
        let thin = vec![true; g.cell_count()];
        let accel =
            surface_tension_acceleration(&g, &density, &thin, 1.0, 1).unwrap();
        assert!(accel.iter().all(|a| a.length() == 0.0));
    }

    #[test]
    fn degenerate_inputs_are_rejected() {
        let g = MacGrid::new(4, 4, 4, 1.0, DVec3::zero()).unwrap();
        assert!(surface_tension_acceleration(&g, &[], &[], 1.0, 1).is_err());
        let density = vec![0.0; g.cell_count()];
        let thin = vec![false; g.cell_count()];
        assert!(
            surface_tension_acceleration(&g, &density, &thin, -1.0, 1).is_err()
        );
        assert!(
            apply_cell_acceleration(
                &mut MacGrid::new(4, 4, 4, 1.0, DVec3::zero()).unwrap(),
                &[],
                0.1
            )
            .is_err()
        );
    }

    #[test]
    fn cell_acceleration_reaches_the_faces() {
        let mut g = MacGrid::new(4, 4, 4, 1.0, DVec3::zero()).unwrap();
        let mut accel = vec![DVec3::zero(); g.cell_count()];
        for a in accel.iter_mut() {
            *a = DVec3::new(1.0, 0.0, 0.0);
        }
        apply_cell_acceleration(&mut g, &accel, 0.5).unwrap();
        assert!((g.u[g.u_index(2, 2, 2).unwrap()] - 0.5).abs() < 1e-12);
    }
}
