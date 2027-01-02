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

//! Dense scalar fields on regular grids, shared by the surface, ocean, river
//! and drape modules.
//!
//! Both fields sample with clamped interpolation: a query outside the domain
//! returns the nearest boundary value instead of panicking.

use crate::{
    core::hash_f64s,
    error::{FluidError, FluidResult},
};
use montrs_math::{DVec2, DVec3};

/// A regular 2D scalar grid.
#[derive(Clone, Debug, PartialEq)]
pub struct ScalarField2 {
    nx: usize,
    ny: usize,
    h: f64,
    origin: DVec2,
    values: Vec<f64>,
}

impl ScalarField2 {
    /// Create a zero-filled field.
    ///
    /// Returns an error when a dimension is zero, the cell size is not
    /// finite and positive, or the origin is not finite.
    pub fn new(
        nx: usize,
        ny: usize,
        h: f64,
        origin: DVec2,
    ) -> FluidResult<Self> {
        if nx == 0 || ny == 0 {
            return Err(FluidError::Degenerate(
                "2D field has a zero dimension",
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
        let len = nx
            .checked_mul(ny)
            .ok_or(FluidError::Degenerate("2D field is too large"))?;
        Ok(Self {
            nx,
            ny,
            h,
            origin,
            values: vec![0.0; len],
        })
    }

    /// Cells along x.
    pub fn nx(&self) -> usize {
        self.nx
    }

    /// Cells along y.
    pub fn ny(&self) -> usize {
        self.ny
    }

    /// Cell size in world units.
    pub fn h(&self) -> f64 {
        self.h
    }

    /// World position of node `(0, 0)`.
    pub fn origin(&self) -> DVec2 {
        self.origin
    }

    /// Backing values in row-major (`x` fastest) order.
    pub fn values(&self) -> &[f64] {
        &self.values
    }

    /// Mutable backing values.
    pub fn values_mut(&mut self) -> &mut [f64] {
        &mut self.values
    }

    /// Linear index of node `(i, j)`, or `None` when out of range.
    pub fn index(&self, i: usize, j: usize) -> Option<usize> {
        if i < self.nx && j < self.ny {
            Some(i + self.nx * j)
        } else {
            None
        }
    }

    /// Value at node `(i, j)`; `None` when out of range.
    pub fn get(&self, i: usize, j: usize) -> Option<f64> {
        self.index(i, j).map(|idx| self.values[idx])
    }

    /// Overwrite node `(i, j)`; returns `false` when out of range.
    pub fn set(&mut self, i: usize, j: usize, value: f64) -> bool {
        match self.index(i, j) {
            Some(idx) => {
                self.values[idx] = value;
                true
            }
            None => false,
        }
    }

    /// Fill every node with `value`.
    pub fn fill(&mut self, value: f64) {
        self.values.fill(value);
    }

    /// Bilinear sample at a world position, clamped to the domain.
    pub fn sample(&self, p: DVec2) -> f64 {
        let gx = (p.x - self.origin.x) / self.h;
        let gy = (p.y - self.origin.y) / self.h;
        self.sample_grid(gx, gy)
    }

    /// Bilinear sample in node coordinates, clamped to the domain.
    pub fn sample_grid(&self, gx: f64, gy: f64) -> f64 {
        let cx = gx.clamp(0.0, (self.nx - 1) as f64);
        let cy = gy.clamp(0.0, (self.ny - 1) as f64);
        let i0 = cx.floor() as usize;
        let j0 = cy.floor() as usize;
        let i1 = (i0 + 1).min(self.nx - 1);
        let j1 = (j0 + 1).min(self.ny - 1);
        let fx = cx - i0 as f64;
        let fy = cy - j0 as f64;
        let v00 = self.values[i0 + self.nx * j0];
        let v10 = self.values[i1 + self.nx * j0];
        let v01 = self.values[i0 + self.nx * j1];
        let v11 = self.values[i1 + self.nx * j1];
        let a = v00 + (v10 - v00) * fx;
        let b = v01 + (v11 - v01) * fx;
        a + (b - a) * fy
    }

    /// Central-difference gradient at a world position, clamped to the domain.
    pub fn gradient(&self, p: DVec2) -> DVec2 {
        let e = self.h;
        let dx = self.sample(DVec2::new(p.x + e, p.y))
            - self.sample(DVec2::new(p.x - e, p.y));
        let dy = self.sample(DVec2::new(p.x, p.y + e))
            - self.sample(DVec2::new(p.x, p.y - e));
        DVec2::new(dx / (2.0 * e), dy / (2.0 * e))
    }

    /// Largest value in the field; `None` when the field is empty.
    pub fn max(&self) -> Option<f64> {
        self.values.iter().copied().reduce(f64::max)
    }

    /// Smallest value in the field; `None` when the field is empty.
    pub fn min(&self) -> Option<f64> {
        self.values.iter().copied().reduce(f64::min)
    }

    /// Bit-exact hash of the values.
    pub fn state_hash(&self) -> u64 {
        hash_f64s(&self.values)
    }
}

/// A regular 3D scalar grid.
#[derive(Clone, Debug, PartialEq)]
pub struct ScalarField3 {
    nx: usize,
    ny: usize,
    nz: usize,
    h: f64,
    origin: DVec3,
    values: Vec<f64>,
}

impl ScalarField3 {
    /// Create a zero-filled field.
    ///
    /// Returns an error when a dimension is zero, the cell size is not
    /// finite and positive, or the origin is not finite.
    pub fn new(
        nx: usize,
        ny: usize,
        nz: usize,
        h: f64,
        origin: DVec3,
    ) -> FluidResult<Self> {
        if nx == 0 || ny == 0 || nz == 0 {
            return Err(FluidError::Degenerate(
                "3D field has a zero dimension",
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
        let len = nx
            .checked_mul(ny)
            .and_then(|v| v.checked_mul(nz))
            .ok_or(FluidError::Degenerate("3D field is too large"))?;
        Ok(Self {
            nx,
            ny,
            nz,
            h,
            origin,
            values: vec![0.0; len],
        })
    }

    /// Cells along x.
    pub fn nx(&self) -> usize {
        self.nx
    }

    /// Cells along y.
    pub fn ny(&self) -> usize {
        self.ny
    }

    /// Cells along z.
    pub fn nz(&self) -> usize {
        self.nz
    }

    /// Cell size in world units.
    pub fn h(&self) -> f64 {
        self.h
    }

    /// World position of node `(0, 0, 0)`.
    pub fn origin(&self) -> DVec3 {
        self.origin
    }

    /// Backing values in `x`-fastest order.
    pub fn values(&self) -> &[f64] {
        &self.values
    }

    /// Mutable backing values.
    pub fn values_mut(&mut self) -> &mut [f64] {
        &mut self.values
    }

    /// Linear index of node `(i, j, k)`, or `None` when out of range.
    pub fn index(&self, i: usize, j: usize, k: usize) -> Option<usize> {
        if i < self.nx && j < self.ny && k < self.nz {
            Some(i + self.nx * (j + self.ny * k))
        } else {
            None
        }
    }

    /// Value at node `(i, j, k)`; `None` when out of range.
    pub fn get(&self, i: usize, j: usize, k: usize) -> Option<f64> {
        self.index(i, j, k).map(|idx| self.values[idx])
    }

    /// Overwrite node `(i, j, k)`; returns `false` when out of range.
    pub fn set(&mut self, i: usize, j: usize, k: usize, value: f64) -> bool {
        match self.index(i, j, k) {
            Some(idx) => {
                self.values[idx] = value;
                true
            }
            None => false,
        }
    }

    /// Fill every node with `value`.
    pub fn fill(&mut self, value: f64) {
        self.values.fill(value);
    }

    /// Trilinear sample at a world position, clamped to the domain.
    pub fn sample(&self, p: DVec3) -> f64 {
        let gx = (p.x - self.origin.x) / self.h;
        let gy = (p.y - self.origin.y) / self.h;
        let gz = (p.z - self.origin.z) / self.h;
        let cx = gx.clamp(0.0, (self.nx - 1) as f64);
        let cy = gy.clamp(0.0, (self.ny - 1) as f64);
        let cz = gz.clamp(0.0, (self.nz - 1) as f64);
        let i0 = cx.floor() as usize;
        let j0 = cy.floor() as usize;
        let k0 = cz.floor() as usize;
        let i1 = (i0 + 1).min(self.nx - 1);
        let j1 = (j0 + 1).min(self.ny - 1);
        let k1 = (k0 + 1).min(self.nz - 1);
        let fx = cx - i0 as f64;
        let fy = cy - j0 as f64;
        let fz = cz - k0 as f64;
        let mut acc = 0.0;
        for (i, wx) in [(i0, 1.0 - fx), (i1, fx)] {
            for (j, wy) in [(j0, 1.0 - fy), (j1, fy)] {
                for (k, wz) in [(k0, 1.0 - fz), (k1, fz)] {
                    acc += wx
                        * wy
                        * wz
                        * self.values[i + self.nx * (j + self.ny * k)];
                }
            }
        }
        acc
    }

    /// Central-difference gradient at a world position, clamped to the domain.
    pub fn gradient(&self, p: DVec3) -> DVec3 {
        let e = self.h;
        let dx = self.sample(DVec3::new(p.x + e, p.y, p.z))
            - self.sample(DVec3::new(p.x - e, p.y, p.z));
        let dy = self.sample(DVec3::new(p.x, p.y + e, p.z))
            - self.sample(DVec3::new(p.x, p.y - e, p.z));
        let dz = self.sample(DVec3::new(p.x, p.y, p.z + e))
            - self.sample(DVec3::new(p.x, p.y, p.z - e));
        DVec3::new(dx / (2.0 * e), dy / (2.0 * e), dz / (2.0 * e))
    }

    /// Largest value in the field; `None` when the field is empty.
    pub fn max(&self) -> Option<f64> {
        self.values.iter().copied().reduce(f64::max)
    }

    /// Smallest value in the field; `None` when the field is empty.
    pub fn min(&self) -> Option<f64> {
        self.values.iter().copied().reduce(f64::min)
    }

    /// Bit-exact hash of the values.
    pub fn state_hash(&self) -> u64 {
        hash_f64s(&self.values)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_degenerate_construction() {
        assert!(ScalarField2::new(0, 4, 1.0, DVec2::zero()).is_err());
        assert!(ScalarField2::new(4, 4, 0.0, DVec2::zero()).is_err());
        assert!(ScalarField2::new(4, 4, f64::NAN, DVec2::zero()).is_err());
        assert!(ScalarField3::new(2, 2, 0, 1.0, DVec3::zero()).is_err());
        assert!(ScalarField3::new(2, 2, 2, -1.0, DVec3::zero()).is_err());
    }

    #[test]
    fn bilinear_sample_reproduces_nodes() {
        let mut f = ScalarField2::new(4, 3, 0.5, DVec2::zero()).unwrap();
        for j in 0..3 {
            for i in 0..4 {
                f.set(i, j, (i * 10 + j) as f64);
            }
        }
        assert_eq!(f.sample(DVec2::new(0.0, 0.0)), 0.0);
        assert_eq!(f.sample(DVec2::new(0.5, 0.5)), 11.0);
        let mid = f.sample(DVec2::new(0.25, 0.0));
        assert!((mid - 5.0).abs() < 1e-12);
    }

    #[test]
    fn sampling_clamps_outside_the_domain() {
        let mut f = ScalarField2::new(3, 3, 1.0, DVec2::zero()).unwrap();
        f.fill(2.0);
        assert_eq!(f.sample(DVec2::new(-100.0, 500.0)), 2.0);
        let g = ScalarField3::new(2, 2, 2, 1.0, DVec3::zero()).unwrap();
        assert_eq!(g.sample(DVec3::new(-5.0, 9.0, 3.0)), 0.0);
    }

    #[test]
    fn trilinear_sample_interpolates() {
        let mut f = ScalarField3::new(2, 2, 2, 1.0, DVec3::zero()).unwrap();
        assert!(f.set(0, 0, 0, 0.0));
        assert!(f.set(1, 1, 1, 8.0));
        let mid = f.sample(DVec3::new(0.5, 0.5, 0.5));
        assert!((mid - 1.0).abs() < 1e-12);
    }

    #[test]
    fn gradient_of_a_linear_field_is_constant() {
        let mut f = ScalarField2::new(8, 8, 1.0, DVec2::zero()).unwrap();
        for j in 0..8 {
            for i in 0..8 {
                f.set(i, j, 3.0 * i as f64 - 2.0 * j as f64);
            }
        }
        let g = f.gradient(DVec2::new(3.5, 3.5));
        assert!((g.x - 3.0).abs() < 1e-9);
        assert!((g.y + 2.0).abs() < 1e-9);
    }

    #[test]
    fn out_of_range_access_is_reported() {
        let mut f = ScalarField2::new(2, 2, 1.0, DVec2::zero()).unwrap();
        assert!(f.get(5, 0).is_none());
        assert!(!f.set(0, 9, 1.0));
        assert_eq!(f.max(), Some(0.0));
    }
}
