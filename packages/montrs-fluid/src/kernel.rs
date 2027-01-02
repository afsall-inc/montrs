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

//! Interpolation kernels shared by the particle/grid transfers.
//!
//! The APIC transfers use the quadratic B-spline, whose second moment is
//! exactly `h^2 / 4` per axis. That identity is what makes the affine
//! velocity matrix recoverable without inverting a per-particle moment matrix.

/// One axis of a quadratic B-spline stencil.
///
/// The three nodes are `base - 1`, `base` and `base + 1`; `weights[i]` belongs
/// to node `base - 1 + i`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stencil1 {
    /// Index of the central node.
    pub base: i64,
    /// Weights of the three supported nodes, summing to one.
    pub weights: [f64; 3],
}

impl Stencil1 {
    /// Build the stencil for a coordinate expressed in node units
    /// (world position divided by the cell size, minus any lattice offset).
    pub fn new(coordinate: f64) -> Self {
        let base = (coordinate + 0.5).floor();
        let d = coordinate - base;
        let w0 = 0.5 * (0.5 - d) * (0.5 - d);
        let w1 = 0.75 - d * d;
        let w2 = 0.5 * (0.5 + d) * (0.5 + d);
        Self {
            base: base as i64,
            weights: [w0, w1, w2],
        }
    }

    /// Index of supported node `slot` (`0..3`).
    pub fn node(&self, slot: usize) -> i64 {
        self.base - 1 + slot as i64
    }
}

/// The second moment of the quadratic B-spline in node units.
///
/// Constant for every particle position; used to rescale the APIC affine
/// matrix.
pub const QUADRATIC_SECOND_MOMENT: f64 = 0.25;

/// Trilinear interpolation weights for a point inside one cell.
///
/// `fx`, `fy` and `fz` are the fractional offsets inside the cell and must be
/// in `[0, 1]`; callers clamp before calling.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TrilinearWeights {
    /// Fractional offset along x.
    pub fx: f64,
    /// Fractional offset along y.
    pub fy: f64,
    /// Fractional offset along z.
    pub fz: f64,
}

impl TrilinearWeights {
    /// Build clamped weights from fractional offsets.
    pub fn new(fx: f64, fy: f64, fz: f64) -> Self {
        Self {
            fx: fx.clamp(0.0, 1.0),
            fy: fy.clamp(0.0, 1.0),
            fz: fz.clamp(0.0, 1.0),
        }
    }

    /// Weight of corner `(dx, dy, dz)` with each component 0 or 1.
    pub fn corner(&self, dx: usize, dy: usize, dz: usize) -> f64 {
        let wx = if dx == 0 { 1.0 - self.fx } else { self.fx };
        let wy = if dy == 0 { 1.0 - self.fy } else { self.fy };
        let wz = if dz == 0 { 1.0 - self.fz } else { self.fz };
        wx * wy * wz
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stencil_weights_form_a_partition_of_unity() {
        for i in -40..40 {
            let c = i as f64 * 0.137;
            let s = Stencil1::new(c);
            let sum: f64 = s.weights.iter().sum();
            assert!((sum - 1.0).abs() < 1e-12, "sum {sum} at {c}");
            assert!(s.weights.iter().all(|w| *w >= -1e-12));
        }
    }

    #[test]
    fn stencil_reproduces_linear_functions() {
        let c = 0.37;
        let s = Stencil1::new(c);
        let mut first = 0.0;
        for slot in 0..3 {
            first += s.weights[slot] * s.node(slot) as f64;
        }
        assert!((first - c).abs() < 1e-12);
    }

    #[test]
    fn stencil_second_moment_is_constant() {
        for i in -20..20 {
            let c = i as f64 * 0.21 + 0.03;
            let s = Stencil1::new(c);
            let mut second = 0.0;
            for slot in 0..3 {
                let offset = s.node(slot) as f64 - c;
                second += s.weights[slot] * offset * offset;
            }
            assert!(
                (second - QUADRATIC_SECOND_MOMENT).abs() < 1e-12,
                "second moment {second} at {c}"
            );
        }
    }

    #[test]
    fn trilinear_weights_sum_to_one_and_clamp() {
        let w = TrilinearWeights::new(-3.0, 0.5, 9.0);
        let mut sum = 0.0;
        for dx in 0..2 {
            for dy in 0..2 {
                for dz in 0..2 {
                    sum += w.corner(dx, dy, dz);
                }
            }
        }
        assert!((sum - 1.0).abs() < 1e-12);
        assert_eq!(w.fx, 0.0);
        assert_eq!(w.fz, 1.0);
    }
}
