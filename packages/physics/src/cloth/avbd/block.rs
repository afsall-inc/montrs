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

//! Small numeric building blocks of the AVBD cloth solver: per-vertex 3x3
//! block assembly, the block solve and the contact barrier.
//!
//! The block Hessian of one vertex is a symmetric 3x3 matrix assembled from
//! rank-one constraint terms. It is inverted directly, which keeps the whole
//! solve allocation-free and deterministic.

use montrs_math::{DMat3, DVec3};

/// Add two 3x3 matrices.
pub(crate) fn add(a: DMat3, b: DMat3) -> DMat3 {
    DMat3::from_cols(a.cols[0] + b.cols[0], a.cols[1] + b.cols[1], a.cols[2] + b.cols[2])
}

/// Multiply every entry of `m` by `s`.
pub(crate) fn scale(m: DMat3, s: f64) -> DMat3 {
    DMat3::from_cols(m.cols[0] * s, m.cols[1] * s, m.cols[2] * s)
}

/// `scale * g * g^T`, the rank-one Hessian term of a constraint whose
/// gradient is `g`.
pub(crate) fn outer(g: DVec3, scale: f64) -> DMat3 {
    DMat3::from_cols(g * (scale * g.x), g * (scale * g.y), g * (scale * g.z))
}

/// `scale * (I - n n^T)`, the Hessian of a tangential (friction) term.
pub(crate) fn tangent_projector(n: DVec3, scale_value: f64) -> DMat3 {
    let identity = DMat3::identity();
    let projection = DMat3::from_cols(
        DVec3::new(1.0, 0.0, 0.0) - n * n.x,
        DVec3::new(0.0, 1.0, 0.0) - n * n.y,
        DVec3::new(0.0, 0.0, 1.0) - n * n.z,
    );
    add(scale(identity, scale_value), scale(projection, -scale_value))
}

/// Solve `H * dx = -g` for a symmetric block Hessian.
///
/// `regularisation` is added to the diagonal first, which keeps the solve
/// well defined for rank-deficient blocks. Returns `None` when the block is
/// still singular or the result is not finite, in which case the caller
/// leaves the vertex untouched.
pub(crate) fn solve_block(
    hessian: DMat3,
    gradient: DVec3,
    regularisation: f64,
) -> Option<DVec3> {
    let padded = add(hessian, DMat3::identity() * regularisation);
    let inverse = padded.try_inverse()?;
    let step = inverse * (gradient * -1.0);
    if step.is_finite() { Some(step) } else { None }
}

/// Value, first and second derivative of the contact barrier
/// `b(d) = -kappa * (d - d_hat)^2 * ln(d / d_hat)`.
///
/// The barrier is zero for `d >= d_hat`, so contact is only ever felt
/// inside the margin. `None` is returned for a non-finite or non-positive
/// distance, which the caller treats as a penetration to roll back.
pub(crate) fn barrier(
    distance: f64,
    d_hat: f64,
    kappa: f64,
) -> Option<(f64, f64, f64)> {
    if !distance.is_finite()
        || !d_hat.is_finite()
        || !kappa.is_finite()
        || distance <= 0.0
        || d_hat <= 0.0
    {
        return None;
    }
    if distance >= d_hat {
        return Some((0.0, 0.0, 0.0));
    }
    let u = distance - d_hat;
    let log = (distance / d_hat).ln();
    let value = -kappa * u * u * log;
    let first = -kappa * (2.0 * u * log + u * u / distance);
    let second =
        -kappa * (2.0 * log + 4.0 * u / distance - u * u / (distance * distance));
    if value.is_finite() && first.is_finite() && second.is_finite() {
        Some((value, first, second.max(0.0)))
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn outer_is_symmetric_and_rank_one() {
        let g = DVec3::new(1.0, 2.0, 3.0);
        let m = outer(g, 2.0);
        for i in 0..3 {
            for j in 0..3 {
                let a = m.cols[i].to_array()[j];
                let b = m.cols[j].to_array()[i];
                assert!((a - b).abs() < 1.0e-12);
            }
        }
        let scaled = m * g;
        let expected = g * (2.0 * g.length_squared());
        assert!((scaled - expected).length() < 1.0e-12);
    }

    #[test]
    fn tangent_projector_removes_the_normal_part() {
        let n = DVec3::new(0.0, 0.0, 1.0);
        let p = tangent_projector(n, 1.0);
        let along = p * DVec3::new(0.0, 0.0, 5.0);
        assert!(along.length() < 1.0e-12);
        let across = p * DVec3::new(3.0, 0.0, 0.0);
        assert!((across - DVec3::new(3.0, 0.0, 0.0)).length() < 1.0e-12);
    }

    #[test]
    fn solve_block_inverts_the_system() {
        let h = DMat3::from_cols(
            DVec3::new(4.0, 1.0, 0.0),
            DVec3::new(1.0, 3.0, 0.0),
            DVec3::new(0.0, 0.0, 2.0),
        );
        let g = DVec3::new(1.0, -2.0, 0.5);
        let step = solve_block(h, g, 0.0).expect("invertible");
        let residual = h * step + g;
        assert!(residual.length() < 1.0e-12, "{residual:?}");
        assert!(solve_block(DMat3::identity() * 0.0, g, 0.0).is_none());
        assert!(solve_block(DMat3::identity() * 0.0, g, 1.0e-6).is_some());
    }

    #[test]
    fn barrier_vanishes_outside_the_margin() {
        assert_eq!(barrier(0.2, 0.1, 1.0), Some((0.0, 0.0, 0.0)));
        assert!(barrier(0.0, 0.1, 1.0).is_none());
        assert!(barrier(-0.1, 0.1, 1.0).is_none());
        assert!(barrier(f64::NAN, 0.1, 1.0).is_none());
        assert!(barrier(0.05, 0.0, 1.0).is_none());
    }

    #[test]
    fn barrier_is_repulsive_and_convex_inside_the_margin() {
        let d_hat = 0.1;
        let kappa = 5.0;
        let (value, first, second) = barrier(0.05, d_hat, kappa).expect("valid");
        assert!(value > 0.0, "barrier energy must be positive");
        assert!(first < 0.0, "energy must fall as the gap opens");
        assert!(second > 0.0, "barrier must be convex near contact");
        // Finite differences of the first derivative.
        let eps = 1.0e-6;
        let (_, first_up, _) = barrier(0.05 + eps, d_hat, kappa).expect("valid");
        let (_, first_down, _) = barrier(0.05 - eps, d_hat, kappa).expect("valid");
        let numeric = (first_up - first_down) / (2.0 * eps);
        assert!((numeric - second).abs() < 1.0e-4, "{numeric} vs {second}");
        // The barrier grows without bound as the gap closes.
        let (_, deep, _) = barrier(1.0e-6, d_hat, kappa).expect("valid");
        assert!(deep < first);
    }
}
