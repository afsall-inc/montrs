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

//! A staggered marker-and-cell (MAC) velocity grid with cut-cell face
//! apertures, shared by the liquid and pyro solvers.
//!
//! Velocities live on cell faces, one component per face lattice:
//!
//! - `u` at `origin + h * (i, j + 0.5, k + 0.5)` with `i in 0..=nx`
//! - `v` at `origin + h * (i + 0.5, j, k + 0.5)` with `j in 0..=ny`
//! - `w` at `origin + h * (i + 0.5, j + 0.5, k)` with `k in 0..=nz`
//!
//! Each face carries an aperture in `[0, 1]` that scales both the flux and
//! the pressure coupling. A zero aperture is a solid wall, a fractional
//! aperture is a cut cell, and the domain boundary is closed by construction.

use crate::{
    error::{FluidError, FluidResult},
    sparse::{SolveStats, SparseBuilder},
};
use montrs_math::DVec3;

/// Apertures below this value are treated as closed.
pub const APERTURE_EPSILON: f64 = 1e-9;

/// Staggered velocity grid.
#[derive(Clone, Debug, PartialEq)]
pub struct MacGrid {
    /// Cells along x.
    pub nx: usize,
    /// Cells along y.
    pub ny: usize,
    /// Cells along z.
    pub nz: usize,
    /// Cell size in world units.
    pub h: f64,
    /// World position of the domain corner.
    pub origin: DVec3,
    /// x-velocity on x-faces, indexed `i + (nx + 1) * (j + ny * k)`.
    pub u: Vec<f64>,
    /// y-velocity on y-faces, indexed `i + nx * (j + (ny + 1) * k)`.
    pub v: Vec<f64>,
    /// z-velocity on z-faces, indexed `i + nx * (j + ny * k)`.
    pub w: Vec<f64>,
    /// x-face apertures.
    pub au: Vec<f64>,
    /// y-face apertures.
    pub av: Vec<f64>,
    /// z-face apertures.
    pub aw: Vec<f64>,
}

impl MacGrid {
    /// Create a quiescent grid with every interior face open and the domain
    /// boundary closed.
    ///
    /// Errors when a dimension is below 2, the cell size is not finite and
    /// positive, or the origin is not finite.
    pub fn new(
        nx: usize,
        ny: usize,
        nz: usize,
        h: f64,
        origin: DVec3,
    ) -> FluidResult<Self> {
        if nx < 2 || ny < 2 || nz < 2 {
            return Err(FluidError::invalid(
                "dimensions",
                "each axis needs at least 2 cells",
            ));
        }
        if !h.is_finite() || h <= 0.0 {
            return Err(FluidError::invalid(
                "h",
                "cell size must be finite and positive",
            ));
        }
        if !origin.is_finite() {
            return Err(FluidError::invalid("origin", "origin must be finite"));
        }
        let u_len = (nx + 1) * ny * nz;
        let v_len = nx * (ny + 1) * nz;
        let w_len = nx * ny * (nz + 1);
        let mut grid = Self {
            nx,
            ny,
            nz,
            h,
            origin,
            u: vec![0.0; u_len],
            v: vec![0.0; v_len],
            w: vec![0.0; w_len],
            au: vec![0.0; u_len],
            av: vec![0.0; v_len],
            aw: vec![0.0; w_len],
        };
        grid.open_interior_apertures();
        Ok(grid)
    }

    /// Reset apertures: interior faces open, boundary faces closed.
    pub fn open_interior_apertures(&mut self) {
        for k in 0..self.nz {
            for j in 0..self.ny {
                for i in 0..=self.nx {
                    let idx = self.u_index_unchecked(i, j, k);
                    self.au[idx] =
                        if i == 0 || i == self.nx { 0.0 } else { 1.0 };
                }
            }
        }
        for k in 0..self.nz {
            for j in 0..=self.ny {
                for i in 0..self.nx {
                    let idx = self.v_index_unchecked(i, j, k);
                    self.av[idx] =
                        if j == 0 || j == self.ny { 0.0 } else { 1.0 };
                }
            }
        }
        for k in 0..=self.nz {
            for j in 0..self.ny {
                for i in 0..self.nx {
                    let idx = self.w_index_unchecked(i, j, k);
                    self.aw[idx] =
                        if k == 0 || k == self.nz { 0.0 } else { 1.0 };
                }
            }
        }
    }

    /// Number of cells.
    pub fn cell_count(&self) -> usize {
        self.nx * self.ny * self.nz
    }

    /// Number of x-faces.
    pub fn u_len(&self) -> usize {
        self.u.len()
    }

    /// Number of y-faces.
    pub fn v_len(&self) -> usize {
        self.v.len()
    }

    /// Number of z-faces.
    pub fn w_len(&self) -> usize {
        self.w.len()
    }

    /// Linear index of cell `(i, j, k)`; `None` when out of range.
    pub fn cell_index(&self, i: usize, j: usize, k: usize) -> Option<usize> {
        if i < self.nx && j < self.ny && k < self.nz {
            Some(i + self.nx * (j + self.ny * k))
        } else {
            None
        }
    }

    /// Linear index of x-face `(i, j, k)`; `None` when out of range.
    pub fn u_index(&self, i: usize, j: usize, k: usize) -> Option<usize> {
        if i <= self.nx && j < self.ny && k < self.nz {
            Some(self.u_index_unchecked(i, j, k))
        } else {
            None
        }
    }

    /// Linear index of y-face `(i, j, k)`; `None` when out of range.
    pub fn v_index(&self, i: usize, j: usize, k: usize) -> Option<usize> {
        if i < self.nx && j <= self.ny && k < self.nz {
            Some(self.v_index_unchecked(i, j, k))
        } else {
            None
        }
    }

    /// Linear index of z-face `(i, j, k)`; `None` when out of range.
    pub fn w_index(&self, i: usize, j: usize, k: usize) -> Option<usize> {
        if i < self.nx && j < self.ny && k <= self.nz {
            Some(self.w_index_unchecked(i, j, k))
        } else {
            None
        }
    }

    fn u_index_unchecked(&self, i: usize, j: usize, k: usize) -> usize {
        i + (self.nx + 1) * (j + self.ny * k)
    }

    fn v_index_unchecked(&self, i: usize, j: usize, k: usize) -> usize {
        i + self.nx * (j + (self.ny + 1) * k)
    }

    fn w_index_unchecked(&self, i: usize, j: usize, k: usize) -> usize {
        i + self.nx * (j + self.ny * k)
    }

    /// World position of the centre of cell `(i, j, k)`.
    pub fn cell_center(&self, i: usize, j: usize, k: usize) -> DVec3 {
        DVec3::new(
            self.origin.x + self.h * (i as f64 + 0.5),
            self.origin.y + self.h * (j as f64 + 0.5),
            self.origin.z + self.h * (k as f64 + 0.5),
        )
    }

    /// World position of x-face `(i, j, k)`.
    pub fn u_position(&self, i: usize, j: usize, k: usize) -> DVec3 {
        DVec3::new(
            self.origin.x + self.h * i as f64,
            self.origin.y + self.h * (j as f64 + 0.5),
            self.origin.z + self.h * (k as f64 + 0.5),
        )
    }

    /// World position of y-face `(i, j, k)`.
    pub fn v_position(&self, i: usize, j: usize, k: usize) -> DVec3 {
        DVec3::new(
            self.origin.x + self.h * (i as f64 + 0.5),
            self.origin.y + self.h * j as f64,
            self.origin.z + self.h * (k as f64 + 0.5),
        )
    }

    /// World position of z-face `(i, j, k)`.
    pub fn w_position(&self, i: usize, j: usize, k: usize) -> DVec3 {
        DVec3::new(
            self.origin.x + self.h * (i as f64 + 0.5),
            self.origin.y + self.h * (j as f64 + 0.5),
            self.origin.z + self.h * k as f64,
        )
    }

    /// Set every interior aperture from a signed distance function sampled at
    /// the face centre.
    ///
    /// The signed distance is negative inside the solid and positive in the
    /// fluid, so the aperture is the standard cut-cell estimate
    /// `clamp(0.5 + sdf / h, 0, 1)`: fully open well inside the fluid,
    /// fractional across the interface and closed inside the solid. Domain
    /// boundary faces stay closed.
    pub fn apertures_from_level_set(&mut self, sdf: &dyn Fn(DVec3) -> f64) {
        let h = self.h;
        let open = |d: f64| {
            if !d.is_finite() {
                0.0
            } else {
                (0.5 + d / h).clamp(0.0, 1.0)
            }
        };
        for k in 0..self.nz {
            for j in 0..self.ny {
                for i in 0..=self.nx {
                    if i == 0 || i == self.nx {
                        continue;
                    }
                    let idx = self.u_index_unchecked(i, j, k);
                    self.au[idx] = open(sdf(self.u_position(i, j, k)));
                }
            }
        }
        for k in 0..self.nz {
            for j in 0..=self.ny {
                for i in 0..self.nx {
                    if j == 0 || j == self.ny {
                        continue;
                    }
                    let idx = self.v_index_unchecked(i, j, k);
                    self.av[idx] = open(sdf(self.v_position(i, j, k)));
                }
            }
        }
        for k in 0..=self.nz {
            for j in 0..self.ny {
                for i in 0..self.nx {
                    if k == 0 || k == self.nz {
                        continue;
                    }
                    let idx = self.w_index_unchecked(i, j, k);
                    self.aw[idx] = open(sdf(self.w_position(i, j, k)));
                }
            }
        }
    }

    /// Zero the velocity on every closed face.
    pub fn zero_blocked_faces(&mut self) {
        for (value, aperture) in self.u.iter_mut().zip(self.au.iter()) {
            if *aperture <= APERTURE_EPSILON {
                *value = 0.0;
            }
        }
        for (value, aperture) in self.v.iter_mut().zip(self.av.iter()) {
            if *aperture <= APERTURE_EPSILON {
                *value = 0.0;
            }
        }
        for (value, aperture) in self.w.iter_mut().zip(self.aw.iter()) {
            if *aperture <= APERTURE_EPSILON {
                *value = 0.0;
            }
        }
    }

    /// Interpolated velocity at a world position, clamped to the domain.
    pub fn velocity_at(&self, p: DVec3) -> DVec3 {
        self.velocity_at_with(&self.u, &self.v, &self.w, p)
    }

    /// Interpolated x-velocity.
    pub fn sample_u(&self, p: DVec3) -> f64 {
        self.sample_component(
            &self.u,
            (self.nx + 1, self.ny, self.nz),
            (0.0, 0.5, 0.5),
            p,
        )
    }

    /// Interpolated y-velocity.
    pub fn sample_v(&self, p: DVec3) -> f64 {
        self.sample_component(
            &self.v,
            (self.nx, self.ny + 1, self.nz),
            (0.5, 0.0, 0.5),
            p,
        )
    }

    /// Interpolated z-velocity.
    pub fn sample_w(&self, p: DVec3) -> f64 {
        self.sample_component(
            &self.w,
            (self.nx, self.ny, self.nz + 1),
            (0.5, 0.5, 0.0),
            p,
        )
    }

    fn velocity_at_with(
        &self,
        u: &[f64],
        v: &[f64],
        w: &[f64],
        p: DVec3,
    ) -> DVec3 {
        DVec3::new(
            self.sample_component(
                u,
                (self.nx + 1, self.ny, self.nz),
                (0.0, 0.5, 0.5),
                p,
            ),
            self.sample_component(
                v,
                (self.nx, self.ny + 1, self.nz),
                (0.5, 0.0, 0.5),
                p,
            ),
            self.sample_component(
                w,
                (self.nx, self.ny, self.nz + 1),
                (0.5, 0.5, 0.0),
                p,
            ),
        )
    }

    fn sample_component(
        &self,
        values: &[f64],
        dims: (usize, usize, usize),
        offset: (f64, f64, f64),
        p: DVec3,
    ) -> f64 {
        let (ni, nj, nk) = dims;
        if values.is_empty() || ni == 0 || nj == 0 || nk == 0 {
            return 0.0;
        }
        let gi = ((p.x - self.origin.x) / self.h - offset.0)
            .clamp(0.0, (ni - 1) as f64);
        let gj = ((p.y - self.origin.y) / self.h - offset.1)
            .clamp(0.0, (nj - 1) as f64);
        let gk = ((p.z - self.origin.z) / self.h - offset.2)
            .clamp(0.0, (nk - 1) as f64);
        let i0 = gi.floor() as usize;
        let j0 = gj.floor() as usize;
        let k0 = gk.floor() as usize;
        let i1 = (i0 + 1).min(ni - 1);
        let j1 = (j0 + 1).min(nj - 1);
        let k1 = (k0 + 1).min(nk - 1);
        let fi = gi - i0 as f64;
        let fj = gj - j0 as f64;
        let fk = gk - k0 as f64;
        let at = |i: usize, j: usize, k: usize| values[i + ni * (j + nj * k)];
        let mut acc = 0.0;
        for (i, wi) in [(i0, 1.0 - fi), (i1, fi)] {
            for (j, wj) in [(j0, 1.0 - fj), (j1, fj)] {
                for (k, wk) in [(k0, 1.0 - fk), (k1, fk)] {
                    acc += wi * wj * wk * at(i, j, k);
                }
            }
        }
        acc
    }

    /// Semi-Lagrangian self-advection.
    ///
    /// Every face is traced back along the current velocity field and
    /// resampled; closed faces stay at zero. This is unconditionally stable
    /// and first-order accurate, which is the right trade for a deterministic
    /// reference solver.
    pub fn advect(&mut self, dt: f64) -> FluidResult<()> {
        if !dt.is_finite() {
            return Err(FluidError::invalid(
                "dt",
                "advection step must be finite",
            ));
        }
        let u_old = self.u.clone();
        let v_old = self.v.clone();
        let w_old = self.w.clone();
        for k in 0..self.nz {
            for j in 0..self.ny {
                for i in 0..=self.nx {
                    let idx = self.u_index_unchecked(i, j, k);
                    if self.au[idx] <= APERTURE_EPSILON {
                        self.u[idx] = 0.0;
                        continue;
                    }
                    let p = self.u_position(i, j, k);
                    let back = p - self
                        .velocity_at_with(&u_old, &v_old, &w_old, p)
                        * dt;
                    self.u[idx] = self.sample_component(
                        &u_old,
                        (self.nx + 1, self.ny, self.nz),
                        (0.0, 0.5, 0.5),
                        back,
                    );
                }
            }
        }
        for k in 0..self.nz {
            for j in 0..=self.ny {
                for i in 0..self.nx {
                    let idx = self.v_index_unchecked(i, j, k);
                    if self.av[idx] <= APERTURE_EPSILON {
                        self.v[idx] = 0.0;
                        continue;
                    }
                    let p = self.v_position(i, j, k);
                    let back = p - self
                        .velocity_at_with(&u_old, &v_old, &w_old, p)
                        * dt;
                    self.v[idx] = self.sample_component(
                        &v_old,
                        (self.nx, self.ny + 1, self.nz),
                        (0.5, 0.0, 0.5),
                        back,
                    );
                }
            }
        }
        for k in 0..=self.nz {
            for j in 0..self.ny {
                for i in 0..self.nx {
                    let idx = self.w_index_unchecked(i, j, k);
                    if self.aw[idx] <= APERTURE_EPSILON {
                        self.w[idx] = 0.0;
                        continue;
                    }
                    let p = self.w_position(i, j, k);
                    let back = p - self
                        .velocity_at_with(&u_old, &v_old, &w_old, p)
                        * dt;
                    self.w[idx] = self.sample_component(
                        &w_old,
                        (self.nx, self.ny, self.nz + 1),
                        (0.5, 0.5, 0.0),
                        back,
                    );
                }
            }
        }
        Ok(())
    }

    /// Aperture-weighted divergence of the velocity field, one value per cell.
    pub fn divergence(&self) -> Vec<f64> {
        let mut out = vec![0.0; self.cell_count()];
        let inv_h = 1.0 / self.h;
        for k in 0..self.nz {
            for j in 0..self.ny {
                for i in 0..self.nx {
                    let cell = i + self.nx * (j + self.ny * k);
                    let u0 = self.u_index_unchecked(i, j, k);
                    let u1 = self.u_index_unchecked(i + 1, j, k);
                    let v0 = self.v_index_unchecked(i, j, k);
                    let v1 = self.v_index_unchecked(i, j + 1, k);
                    let w0 = self.w_index_unchecked(i, j, k);
                    let w1 = self.w_index_unchecked(i, j, k + 1);
                    out[cell] = inv_h
                        * (self.au[u1] * self.u[u1] - self.au[u0] * self.u[u0]
                            + self.av[v1] * self.v[v1]
                            - self.av[v0] * self.v[v0]
                            + self.aw[w1] * self.w[w1]
                            - self.aw[w0] * self.w[w0]);
                }
            }
        }
        out
    }

    /// Project the velocity field onto the divergence-free subspace.
    ///
    /// `fluid` marks the cells that take part in the solve; every other cell
    /// carries a zero-pressure Dirichlet condition (free surface or air). Solid
    /// faces contribute nothing because their aperture is zero. The system is
    /// symmetric positive definite and is solved by Jacobi-preconditioned
    /// conjugate gradients in a fixed index order.
    pub fn project(
        &mut self,
        fluid: &[bool],
        max_iterations: u32,
        tol: f64,
    ) -> FluidResult<SolveStats> {
        if fluid.len() != self.cell_count() {
            return Err(FluidError::invalid(
                "fluid",
                "mask length does not match the cell count",
            ));
        }
        if !tol.is_finite() || tol <= 0.0 {
            return Err(FluidError::invalid(
                "tol",
                "tolerance must be finite and positive",
            ));
        }
        let div = self.divergence();
        let n = self.cell_count();
        let mut builder = SparseBuilder::new(n);
        let mut rhs = vec![0.0; n];
        let mut touched = vec![false; n];

        let couple = |builder: &mut SparseBuilder,
                      a: usize,
                      b: usize,
                      aperture: f64,
                      touched: &mut [bool]| {
            if aperture <= APERTURE_EPSILON {
                return;
            }
            match (fluid[a], fluid[b]) {
                (true, true) => {
                    builder.add_diagonal(a, aperture);
                    builder.add_diagonal(b, aperture);
                    builder.add_symmetric(a, b, -aperture);
                    touched[a] = true;
                    touched[b] = true;
                }
                (true, false) => {
                    builder.add_diagonal(a, aperture);
                    touched[a] = true;
                }
                (false, true) => {
                    builder.add_diagonal(b, aperture);
                    touched[b] = true;
                }
                (false, false) => {}
            }
        };

        for k in 0..self.nz {
            for j in 0..self.ny {
                for i in 0..self.nx {
                    let c = i + self.nx * (j + self.ny * k);
                    if i + 1 < self.nx {
                        let n = c + 1;
                        let ap = self.au[self.u_index_unchecked(i + 1, j, k)];
                        couple(&mut builder, c, n, ap, &mut touched);
                    }
                    if j + 1 < self.ny {
                        let n = c + self.nx;
                        let ap = self.av[self.v_index_unchecked(i, j + 1, k)];
                        couple(&mut builder, c, n, ap, &mut touched);
                    }
                    if k + 1 < self.nz {
                        let n = c + self.nx * self.ny;
                        let ap = self.aw[self.w_index_unchecked(i, j, k + 1)];
                        couple(&mut builder, c, n, ap, &mut touched);
                    }
                }
            }
        }

        for c in 0..n {
            if fluid[c] && touched[c] {
                rhs[c] = -self.h * self.h * div[c];
            } else {
                // Isolated or inactive cells are pinned to zero pressure; the
                // unit diagonal keeps the system positive definite.
                builder.add_diagonal(c, 1.0);
                rhs[c] = 0.0;
            }
        }

        let system = builder.build();
        let mut pressure = vec![0.0; n];
        let stats = system.solve_pcg(&rhs, &mut pressure, max_iterations, tol);

        let inv_h = 1.0 / self.h;
        for k in 0..self.nz {
            for j in 0..self.ny {
                for i in 1..self.nx {
                    let idx = self.u_index_unchecked(i, j, k);
                    let ap = self.au[idx];
                    if ap <= APERTURE_EPSILON {
                        continue;
                    }
                    let left = i - 1 + self.nx * (j + self.ny * k);
                    let right = i + self.nx * (j + self.ny * k);
                    self.u[idx] -= (pressure[right] - pressure[left]) * inv_h;
                }
            }
        }
        for k in 0..self.nz {
            for j in 1..self.ny {
                for i in 0..self.nx {
                    let idx = self.v_index_unchecked(i, j, k);
                    let ap = self.av[idx];
                    if ap <= APERTURE_EPSILON {
                        continue;
                    }
                    let low = i + self.nx * (j - 1 + self.ny * k);
                    let high = i + self.nx * (j + self.ny * k);
                    self.v[idx] -= (pressure[high] - pressure[low]) * inv_h;
                }
            }
        }
        for k in 1..self.nz {
            for j in 0..self.ny {
                for i in 0..self.nx {
                    let idx = self.w_index_unchecked(i, j, k);
                    let ap = self.aw[idx];
                    if ap <= APERTURE_EPSILON {
                        continue;
                    }
                    let low = i + self.nx * (j + self.ny * (k - 1));
                    let high = i + self.nx * (j + self.ny * k);
                    self.w[idx] -= (pressure[high] - pressure[low]) * inv_h;
                }
            }
        }
        self.zero_blocked_faces();
        Ok(stats)
    }

    /// Largest absolute face velocity in the grid.
    pub fn max_abs_velocity(&self) -> f64 {
        let mut acc: f64 = 0.0;
        for v in self.u.iter().chain(self.v.iter()).chain(self.w.iter()) {
            let m = v.abs();
            if m > acc {
                acc = m;
            }
        }
        acc
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_degenerate_construction() {
        assert!(MacGrid::new(1, 4, 4, 1.0, DVec3::zero()).is_err());
        assert!(MacGrid::new(4, 4, 4, 0.0, DVec3::zero()).is_err());
        assert!(MacGrid::new(4, 4, 4, f64::INFINITY, DVec3::zero()).is_err());
        assert!(
            MacGrid::new(4, 4, 4, 1.0, DVec3::new(f64::NAN, 0.0, 0.0)).is_err()
        );
    }

    #[test]
    fn boundary_is_closed_and_interior_open() {
        let g = MacGrid::new(4, 4, 4, 1.0, DVec3::zero()).unwrap();
        assert_eq!(g.au[g.u_index(0, 0, 0).unwrap()], 0.0);
        assert_eq!(g.au[g.u_index(4, 0, 0).unwrap()], 0.0);
        assert_eq!(g.au[g.u_index(2, 0, 0).unwrap()], 1.0);
        assert_eq!(g.v_len(), 4 * 5 * 4);
        assert_eq!(g.w_len(), 4 * 4 * 5);
        assert!(g.u_index(5, 0, 0).is_none());
        assert!(g.cell_index(4, 0, 0).is_none());
    }

    #[test]
    fn uniform_field_is_divergence_free() {
        let mut g = MacGrid::new(4, 4, 4, 0.5, DVec3::zero()).unwrap();
        for v in g.u.iter_mut() {
            *v = 1.0;
        }
        let div = g.divergence();
        // Interior cells see equal in/out flux; boundary faces are closed so
        // the outermost cells carry a non-zero divergence.
        let centre = g.cell_index(2, 2, 2).unwrap();
        assert!(div[centre].abs() < 1e-12);
    }

    #[test]
    fn projection_removes_divergence() {
        let mut g = MacGrid::new(6, 6, 6, 1.0, DVec3::zero()).unwrap();
        for k in 0..g.nz {
            for j in 0..g.ny {
                for i in 0..=g.nx {
                    let idx = g.u_index(i, j, k).unwrap();
                    g.u[idx] = (i as f64 * 0.4).sin();
                }
            }
        }
        let before: f64 = g.divergence().iter().map(|d| d.abs()).sum();
        assert!(before > 1e-6);
        let fluid = vec![true; g.cell_count()];
        let stats = g.project(&fluid, 200, 1e-10).unwrap();
        assert!(stats.converged, "residual {}", stats.residual);
        let after: f64 = g.divergence().iter().map(|d| d.abs()).sum();
        assert!(after < before * 1e-6, "before {before} after {after}");
    }

    #[test]
    fn projection_rejects_bad_masks_and_tolerances() {
        let mut g = MacGrid::new(3, 3, 3, 1.0, DVec3::zero()).unwrap();
        assert!(g.project(&[true], 4, 1e-6).is_err());
        let fluid = vec![true; g.cell_count()];
        assert!(g.project(&fluid, 4, 0.0).is_err());
        assert!(g.project(&fluid, 4, f64::NAN).is_err());
    }

    #[test]
    fn cut_cells_block_the_pressure_solve() {
        let mut g = MacGrid::new(6, 6, 6, 1.0, DVec3::zero()).unwrap();
        // Solid half-space for x >= 3.
        g.apertures_from_level_set(&|p| 3.0 - p.x);
        let blocked = g.u_index(4, 2, 2).unwrap();
        assert_eq!(g.au[blocked], 0.0);
        let cut = g.u_index(3, 2, 2).unwrap();
        assert!(g.au[cut] > 0.0 && g.au[cut] < 1.0);
        for v in g.u.iter_mut() {
            *v = 1.0;
        }
        let fluid = vec![true; g.cell_count()];
        let stats = g.project(&fluid, 100, 1e-10).unwrap();
        assert!(stats.residual.is_finite());
        assert_eq!(g.u[blocked], 0.0);
    }

    #[test]
    fn advection_of_a_uniform_field_is_identity() {
        let mut g = MacGrid::new(4, 4, 4, 1.0, DVec3::zero()).unwrap();
        for v in g.u.iter_mut() {
            *v = 0.25;
        }
        g.advect(0.1).unwrap();
        let interior = g.u[g.u_index(2, 2, 2).unwrap()];
        assert!((interior - 0.25).abs() < 1e-12);
        assert!(g.advect(f64::NAN).is_err());
    }

    #[test]
    fn sampling_is_clamped_and_symmetric() {
        let mut g = MacGrid::new(4, 4, 4, 1.0, DVec3::zero()).unwrap();
        for v in g.v.iter_mut() {
            *v = 2.0;
        }
        assert!(
            (g.velocity_at(DVec3::new(1.5, 2.0, 1.5)).y - 2.0).abs() < 1e-12
        );
        assert!((g.sample_v(DVec3::new(-50.0, 0.0, 90.0)) - 2.0).abs() < 1e-12);
        assert_eq!(g.max_abs_velocity(), 2.0);
    }
}
