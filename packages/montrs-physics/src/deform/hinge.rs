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

//! Dihedral hinge kinematics and the one-dimensional elasto-plastic return
//! mapping that turns elastic bending into permanent creases.
//!
//! A hinge is the pair of triangles that share the edge `p0 -> p1`, with `p2`
//! the apex on one side of the edge and `p3` the apex on the other side. The
//! signed bend angle is measured from the flat configuration, so a perfectly
//! flat sheet reports `0` and a sheet folded by a right angle reports
//! `+pi/2` or `-pi/2` depending on the fold direction.
//!
//! The measure is invariant under rigid motion of the four nodes, which is why
//! it is preferred here over a three-node apex angle with a fixed world
//! reference normal.
//!
//! Everything in this file is total: degenerate geometry (a collapsed edge, a
//! zero-area triangle, non-finite coordinates) yields `None` instead of `NaN`.

use montrs_math::DVec3;
use std::f64::consts::{PI, TAU};

/// Squared magnitude below which hinge geometry is treated as degenerate.
pub const HINGE_EPSILON: f64 = 1e-16;

/// Value and gradient of the signed dihedral bend angle of a hinge.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HingeEval {
    /// Signed bend angle in radians, in `(-pi, pi]`, zero for a flat hinge.
    pub angle: f64,
    /// Gradient of [`HingeEval::angle`] with respect to `p0..p3`.
    pub gradient: [DVec3; 4],
}

/// Wrap an angle into `(-pi, pi]`.
pub fn wrap_angle(angle: f64) -> f64 {
    if !angle.is_finite() {
        return 0.0;
    }
    let mut wrapped = angle % TAU;
    if wrapped > PI {
        wrapped -= TAU;
    } else if wrapped <= -PI {
        wrapped += TAU;
    }
    wrapped
}

/// Signed dihedral bend angle of the hinge `[p0, p1, p2, p3]` together with its
/// gradient with respect to each node.
///
/// Returns `None` when the shared edge `p0 -> p1` has (near) zero length, when
/// either triangle has (near) zero area, or when any coordinate is non-finite.
pub fn hinge_eval(p: [DVec3; 4]) -> Option<HingeEval> {
    let e = p[1] - p[0];
    let e_len_sq = e.length_squared();
    if !e_len_sq.is_finite() || e_len_sq <= HINGE_EPSILON {
        return None;
    }
    let e_len = e_len_sq.sqrt();
    let eh = e / e_len;

    // Triangle normals, oriented so that a flat hinge gives n_a || n_b.
    let na = e.cross(p[2] - p[0]);
    let nb = (p[3] - p[0]).cross(e);

    let x = na.dot(nb);
    let w = na.cross(nb);
    let y = w.dot(eh);
    let denom = x * x + y * y;
    if !denom.is_finite() || denom <= HINGE_EPSILON {
        return None;
    }

    let angle = y.atan2(x);

    // d(n_a)/d(p_i) is the skew matrix of da[i]; d(n_b)/d(p_i) that of db[i].
    let da = [p[2] - p[1], p[0] - p[2], e, DVec3::zero()];
    let db = [p[1] - p[3], p[3] - p[0], DVec3::zero(), -e];

    let eh_term = (w - eh * y) / e_len;

    let mut gradient = [DVec3::zero(); 4];
    for i in 0..4 {
        // d(angle) = (x * dY - y * dX) / (x^2 + y^2) with X = n_a . n_b and
        // Y = (n_a x n_b) . e_hat.
        let grad_x = nb.cross(da[i]) + na.cross(db[i]);
        let mut grad_y = eh * (nb.dot(da[i]) - na.dot(db[i]))
            - nb * (da[i].dot(eh))
            + na * (db[i].dot(eh));
        if i < 2 {
            // The edge direction only depends on p0 and p1.
            grad_y += eh_term;
        }
        gradient[i] = (grad_y * x - grad_x * y) / denom;
    }

    if !angle.is_finite() || gradient.iter().any(|g| !g.is_finite()) {
        return None;
    }
    Some(HingeEval { angle, gradient })
}

/// Result of one elasto-plastic return-mapping update.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlasticUpdate {
    /// Updated plastic rest angle in radians.
    pub rest_angle: f64,
    /// Updated accumulated plastic angle magnitude in radians.
    pub accum: f64,
    /// Plastic work dissipated by this update.
    pub work: f64,
}

/// One-dimensional return mapping for a hinge with linear hardening.
///
/// The elastic moment is `stiffness * (angle - rest_angle)`. While its
/// magnitude stays below the current yield moment `yield_moment + hardening *
/// accum` the hinge is purely elastic and nothing changes. Beyond it the
/// plastic rest angle slides so that the elastic moment is capped at the yield
/// surface, which is what leaves a permanent crease behind.
///
/// `max_angle` clamps the magnitude of the plastic rest angle so a hinge can
/// never wrap past a full fold.
pub fn return_map(
    angle: f64,
    rest_angle: f64,
    accum: f64,
    stiffness: f64,
    yield_moment: f64,
    hardening: f64,
    max_angle: f64,
) -> PlasticUpdate {
    if !angle.is_finite()
        || !rest_angle.is_finite()
        || !accum.is_finite()
        || stiffness <= 0.0
    {
        return PlasticUpdate {
            rest_angle,
            accum,
            work: 0.0,
        };
    }
    let elastic = wrap_angle(angle - rest_angle);
    let yield_now = yield_moment + hardening * accum.max(0.0);
    let moment = stiffness * elastic;

    let mut rest = rest_angle;
    let mut acc = accum.max(0.0);
    let mut work = 0.0;
    if moment.abs() > yield_now {
        let slip = (moment.abs() - yield_now) / stiffness;
        let signed = slip.copysign(moment);
        rest = wrap_angle(rest + signed);
        acc += slip;
        work = yield_now * slip + 0.5 * hardening * slip * slip;
    }
    let limit = max_angle.abs().min(PI);
    rest = rest.clamp(-limit, limit);

    PlasticUpdate {
        rest_angle: rest,
        accum: acc,
        work,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flat() -> [DVec3; 4] {
        [
            DVec3::new(0.0, 0.0, 0.0),
            DVec3::new(1.0, 0.0, 0.0),
            DVec3::new(0.0, 1.0, 0.0),
            DVec3::new(0.0, -1.0, 0.0),
        ]
    }

    #[test]
    fn flat_hinge_has_zero_angle() {
        let eval = hinge_eval(flat()).expect("non-degenerate");
        assert!(eval.angle.abs() < 1e-12, "angle = {}", eval.angle);
    }

    #[test]
    fn right_angle_fold_is_signed() {
        let mut p = flat();
        p[2] = DVec3::new(0.0, 1.0, 1.0);
        p[3] = DVec3::new(0.0, -1.0, 1.0);
        let up = hinge_eval(p).expect("non-degenerate");
        assert!((up.angle.abs() - std::f64::consts::FRAC_PI_2).abs() < 1e-12);

        // Mirroring the fold through the sheet plane flips the sign.
        let mut q = flat();
        q[2] = DVec3::new(0.0, 1.0, -1.0);
        q[3] = DVec3::new(0.0, -1.0, -1.0);
        let down = hinge_eval(q).expect("non-degenerate");
        assert!((down.angle + up.angle).abs() < 1e-12);
    }

    #[test]
    fn angle_is_rigid_motion_invariant() {
        let mut p = flat();
        p[2] = DVec3::new(0.2, 1.0, 0.7);
        p[3] = DVec3::new(-0.1, -1.0, 0.3);
        let base = hinge_eval(p).expect("non-degenerate").angle;

        let rotation = montrs_math::DQuat::from_axis_angle(
            DVec3::new(0.3, -0.7, 0.5).try_normalize().unwrap(),
            1.234,
        );
        let moved = [
            rotation.rotate(p[0]) + DVec3::new(4.0, -2.0, 9.0),
            rotation.rotate(p[1]) + DVec3::new(4.0, -2.0, 9.0),
            rotation.rotate(p[2]) + DVec3::new(4.0, -2.0, 9.0),
            rotation.rotate(p[3]) + DVec3::new(4.0, -2.0, 9.0),
        ];
        let rotated = hinge_eval(moved).expect("non-degenerate").angle;
        assert!((rotated - base).abs() < 1e-12, "{rotated} vs {base}");
    }

    #[test]
    fn gradient_matches_finite_differences() {
        let mut p = flat();
        p[2] = DVec3::new(0.2, 1.0, 0.7);
        p[3] = DVec3::new(-0.1, -1.0, 0.3);
        let eval = hinge_eval(p).expect("non-degenerate");

        let h = 1e-6;
        for i in 0..4 {
            let mut numeric = [0.0; 3];
            for axis in 0..3 {
                let mut plus = p;
                let mut minus = p;
                let mut array = [0.0; 3];
                array[axis] = h;
                let delta = DVec3::from_array(array);
                plus[i] += delta;
                minus[i] -= delta;
                let a = hinge_eval(plus).expect("non-degenerate").angle;
                let b = hinge_eval(minus).expect("non-degenerate").angle;
                numeric[axis] = (a - b) / (2.0 * h);
            }
            let analytic = eval.gradient[i].to_array();
            for axis in 0..3 {
                assert!(
                    (analytic[axis] - numeric[axis]).abs() < 1e-5,
                    "node {i} axis {axis}: {} vs {}",
                    analytic[axis],
                    numeric[axis]
                );
            }
        }
    }

    #[test]
    fn degenerate_hinges_return_none() {
        let mut collapsed_edge = flat();
        collapsed_edge[1] = collapsed_edge[0];
        assert!(hinge_eval(collapsed_edge).is_none());

        let mut collapsed_triangle = flat();
        collapsed_triangle[2] = collapsed_triangle[0];
        assert!(hinge_eval(collapsed_triangle).is_none());

        let nan = [
            DVec3::new(f64::NAN, 0.0, 0.0),
            DVec3::new(1.0, 0.0, 0.0),
            DVec3::new(0.0, 1.0, 0.0),
            DVec3::new(0.0, -1.0, 0.0),
        ];
        assert!(hinge_eval(nan).is_none());
    }

    #[test]
    fn wrap_angle_normalises() {
        assert!((wrap_angle(0.0)).abs() < 1e-15);
        assert!((wrap_angle(TAU + 0.5) - 0.5).abs() < 1e-12);
        assert!((wrap_angle(-TAU - 0.5) + 0.5).abs() < 1e-12);
        assert!((wrap_angle(f64::NAN)).abs() < 1e-15);
        assert!(wrap_angle(PI) <= PI + 1e-15);
    }

    #[test]
    fn return_map_is_elastic_below_yield() {
        let update = return_map(0.1, 0.0, 0.0, 10.0, 5.0, 1.0, 3.0);
        assert_eq!(update.rest_angle, 0.0);
        assert_eq!(update.accum, 0.0);
        assert_eq!(update.work, 0.0);
    }

    #[test]
    fn return_map_caps_moment_at_yield() {
        let stiffness = 10.0;
        let yield_moment = 5.0;
        let update =
            return_map(1.0, 0.0, 0.0, stiffness, yield_moment, 0.0, 3.0);
        assert!((update.rest_angle - 0.5).abs() < 1e-12);
        assert!((update.accum - 0.5).abs() < 1e-12);
        assert!((update.work - 2.5).abs() < 1e-12);
        // The remaining elastic moment is exactly the yield moment.
        let elastic = stiffness * (1.0 - update.rest_angle);
        assert!((elastic - yield_moment).abs() < 1e-12);
    }

    #[test]
    fn return_map_hardens_and_clamps() {
        let hardened = return_map(1.0, 0.0, 1.0, 30.0, 5.0, 10.0, 3.0);
        // Yield moment is now 15 while the elastic moment is 30, so 0.5 rad
        // of the 1.0 rad bend yields.
        assert!((hardened.rest_angle - 0.5).abs() < 1e-12);

        let clamped = return_map(3.0, 3.0, 0.0, 10.0, 0.0, 0.0, 1.0);
        assert!(clamped.rest_angle <= 1.0 + 1e-12);
    }

    #[test]
    fn return_map_ignores_degenerate_input() {
        let update = return_map(f64::NAN, 0.25, 0.5, 10.0, 1.0, 1.0, 3.0);
        assert_eq!(update.rest_angle, 0.25);
        assert_eq!(update.accum, 0.5);
        assert_eq!(update.work, 0.0);

        let zero_stiffness = return_map(1.0, 0.0, 0.0, 0.0, 1.0, 1.0, 3.0);
        assert_eq!(zero_stiffness.rest_angle, 0.0);
    }
}
