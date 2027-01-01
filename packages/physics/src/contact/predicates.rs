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

//! Exact-ish geometric predicates with an explicit tolerance policy.
//!
//! # Tolerance policy
//!
//! 1. Predicates are evaluated in `f64` with plain determinant formulas. No
//!    fused multiply-add contraction, extended precision or platform
//!    intrinsics are used, so a given input produces the same bits on every
//!    IEEE-754 target.
//! 2. A determinant whose magnitude is at most `absolute + relative * scale`
//!    is reported as [`Side::Zero`], where `scale` is the largest squared
//!    (2-D) or cubed (3-D) edge length of the configuration. `Zero` means
//!    "degenerate": callers must handle it explicitly and must never assume
//!    an orientation.
//! 3. Degenerate input (coincident points, collinear segments, zero-area
//!    triangles) never panics and never produces `NaN`; it produces `Zero`
//!    or `None`.
//! 4. Coplanar segment/triangle overlap is *not* reported by
//!    [`segment_triangle`]: a segment lying in the triangle plane returns
//!    `None`. Callers that care must test for coplanarity themselves.

use crate::contact::geom::Plane;
use montrs_math::{DVec2, DVec3};

/// Sign of an oriented predicate, with an explicit degenerate case.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    /// Strictly negative.
    Negative,
    /// Within tolerance of zero: the configuration is degenerate.
    Zero,
    /// Strictly positive.
    Positive,
}

/// Tolerance policy used by every predicate in this module.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tolerance {
    /// Absolute threshold on the determinant, in squared or cubed length
    /// units depending on the predicate.
    pub absolute: f64,
    /// Threshold relative to the size of the configuration.
    pub relative: f64,
}

impl Default for Tolerance {
    fn default() -> Self {
        Self {
            absolute: 1e-12,
            relative: 1e-13,
        }
    }
}

impl Tolerance {
    /// `true` when both thresholds are finite and non-negative.
    pub fn is_valid(&self) -> bool {
        self.absolute.is_finite()
            && self.relative.is_finite()
            && self.absolute >= 0.0
            && self.relative >= 0.0
    }

    /// Classify `value` for a configuration of size `scale`. Non-finite
    /// inputs are reported as [`Side::Zero`].
    pub fn classify(&self, value: f64, scale: f64) -> Side {
        let limit = self.absolute + self.relative * scale.abs();
        if !value.is_finite() || !limit.is_finite() {
            return Side::Zero;
        }
        if value > limit {
            Side::Positive
        } else if value < -limit {
            Side::Negative
        } else {
            Side::Zero
        }
    }
}

/// Largest squared edge length of a 3-D configuration.
fn scale_squared(points: &[DVec3]) -> f64 {
    let mut scale = 0.0_f64;
    for i in 0..points.len() {
        for j in (i + 1)..points.len() {
            scale = scale.max((points[i] - points[j]).length_squared());
        }
    }
    scale
}

/// Orientation of the triangle `(a, b, c)` in the plane: positive when `c`
/// lies to the left of `a -> b`.
pub fn orient2d(a: DVec2, b: DVec2, c: DVec2, tol: &Tolerance) -> Side {
    let value = (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x);
    let scale = (b.x - a.x)
        .powi(2)
        .max((b.y - a.y).powi(2))
        .max((c.x - a.x).powi(2))
        .max((c.y - a.y).powi(2));
    tol.classify(value, scale)
}

/// Orientation of the tetrahedron `(a, b, c, d)`: positive when `d` lies
/// below the plane through `a`, `b`, `c` (right-hand rule).
pub fn orient3d(
    a: DVec3,
    b: DVec3,
    c: DVec3,
    d: DVec3,
    tol: &Tolerance,
) -> Side {
    let value = (b - a).dot((c - a).cross(d - a));
    let scale = scale_squared(&[a, b, c, d]);
    tol.classify(value, scale * scale.sqrt())
}

/// `true` when the two points are within tolerance of each other.
pub fn points_coincident(a: DVec3, b: DVec3, tol: &Tolerance) -> bool {
    let d = (a - b).length_squared();
    let scale = a.length_squared().max(b.length_squared());
    tol.classify(d, scale) == Side::Zero
}

/// Intersection of a segment with a triangle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SegmentTriangle {
    /// Parameter along the segment, in `[0, 1]`.
    pub t: f64,
    /// Intersection point.
    pub point: DVec3,
    /// Barycentric coordinates of `point` on the triangle.
    pub barycentric: [f64; 3],
    /// Unit normal of the triangle plane.
    pub normal: DVec3,
}

/// Barycentric coordinates of `point` on the plane of `tri`; `None` when the
/// triangle is degenerate.
pub fn triangle_barycentric(
    point: DVec3,
    tri: [DVec3; 3],
    tol: &Tolerance,
) -> Option<[f64; 3]> {
    let (a, b, c) = (tri[0], tri[1], tri[2]);
    let v0 = b - a;
    let v1 = c - a;
    let v2 = point - a;
    let d00 = v0.dot(v0);
    let d01 = v0.dot(v1);
    let d11 = v1.dot(v1);
    let d20 = v2.dot(v0);
    let d21 = v2.dot(v1);
    let denom = d00 * d11 - d01 * d01;
    if tol.classify(denom, d00 * d11) == Side::Zero {
        return None;
    }
    let v = (d11 * d20 - d01 * d21) / denom;
    let w = (d00 * d21 - d01 * d20) / denom;
    if !v.is_finite() || !w.is_finite() {
        return None;
    }
    Some([1.0 - v - w, v, w])
}

/// Intersect the segment `p0 -> p1` with the triangle `tri`.
///
/// Returns `None` when the segment misses, when the segment is coplanar with
/// the triangle (see the module tolerance policy), or when the triangle is
/// degenerate.
pub fn segment_triangle(
    p0: DVec3,
    p1: DVec3,
    tri: [DVec3; 3],
    tol: &Tolerance,
) -> Option<SegmentTriangle> {
    let plane = Plane::from_points(tri[0], tri[1], tri[2], tol)?;
    let d0 = plane.signed_distance(p0);
    let d1 = plane.signed_distance(p1);
    let scale = scale_squared(&[p0, p1, tri[0], tri[1], tri[2]]);
    let s0 = tol.classify(d0, scale.sqrt());
    let s1 = tol.classify(d1, scale.sqrt());
    if s0 == Side::Zero && s1 == Side::Zero {
        return None;
    }
    if (s0 == s1) && s0 != Side::Zero {
        return None;
    }
    let denom = d0 - d1;
    if denom == 0.0 || !denom.is_finite() {
        return None;
    }
    let t = (d0 / denom).clamp(0.0, 1.0);
    let point = p0 + (p1 - p0) * t;
    let barycentric = triangle_barycentric(point, tri, tol)?;
    let inside = barycentric.iter().all(|w| *w >= -tol.absolute.max(1e-12));
    if !inside {
        return None;
    }
    Some(SegmentTriangle {
        t,
        point,
        barycentric,
        normal: plane.normal,
    })
}

/// Ray/triangle intersection (double sided) using the Moller-Trumbore test
/// with an explicit determinant tolerance.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RayTriangle {
    /// Parameter along the ray direction.
    pub t: f64,
    /// Barycentric coordinates of the hit.
    pub barycentric: [f64; 3],
    /// Unit normal of the triangle (right-hand rule, not flipped towards the
    /// ray).
    pub normal: DVec3,
}

/// Intersect a ray with a triangle. `dir` need not be normalized; `t` is
/// measured in units of `dir`. Returns `None` for a miss or a degenerate
/// triangle.
pub fn ray_triangle(
    origin: DVec3,
    dir: DVec3,
    tri: [DVec3; 3],
    tol: &Tolerance,
) -> Option<RayTriangle> {
    let normal = crate::contact::geom::triangle_normal(tri, tol)?;
    let e1 = tri[1] - tri[0];
    let e2 = tri[2] - tri[0];
    let pvec = dir.cross(e2);
    let det = e1.dot(pvec);
    let scale = e1.length_squared() * dir.length_squared();
    if tol.classify(det, scale) == Side::Zero {
        return None;
    }
    let inv_det = 1.0 / det;
    let tvec = origin - tri[0];
    let u = tvec.dot(pvec) * inv_det;
    let qvec = tvec.cross(e1);
    let v = dir.dot(qvec) * inv_det;
    let t = e2.dot(qvec) * inv_det;
    let edge_tol = tol.absolute.max(1e-12);
    if u < -edge_tol || v < -edge_tol || u + v > 1.0 + edge_tol {
        return None;
    }
    if !t.is_finite() || t < -edge_tol {
        return None;
    }
    Some(RayTriangle {
        t: t.max(0.0),
        barycentric: [1.0 - u - v, u, v],
        normal,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tolerance_classification() {
        let tol = Tolerance::default();
        assert!(tol.is_valid());
        assert_eq!(tol.classify(1.0, 1.0), Side::Positive);
        assert_eq!(tol.classify(-1.0, 1.0), Side::Negative);
        assert_eq!(tol.classify(0.0, 1.0), Side::Zero);
        assert_eq!(tol.classify(f64::NAN, 1.0), Side::Zero);
        assert_eq!(tol.classify(1.0, f64::INFINITY), Side::Zero);
        let bad = Tolerance {
            absolute: -1.0,
            relative: 0.0,
        };
        assert!(!bad.is_valid());
    }

    #[test]
    fn orientation_signs() {
        let tol = Tolerance::default();
        let a = DVec2::new(0.0, 0.0);
        let b = DVec2::new(1.0, 0.0);
        assert_eq!(orient2d(a, b, DVec2::new(0.0, 1.0), &tol), Side::Positive);
        assert_eq!(orient2d(a, b, DVec2::new(0.0, -1.0), &tol), Side::Negative);
        assert_eq!(orient2d(a, b, DVec2::new(2.0, 0.0), &tol), Side::Zero);

        let o = DVec3::zero();
        let x = DVec3::new(1.0, 0.0, 0.0);
        let y = DVec3::new(0.0, 1.0, 0.0);
        assert_eq!(
            orient3d(o, x, y, DVec3::new(0.0, 0.0, 1.0), &tol),
            Side::Positive
        );
        assert_eq!(
            orient3d(o, x, y, DVec3::new(0.0, 0.0, -1.0), &tol),
            Side::Negative
        );
        assert_eq!(
            orient3d(o, x, y, DVec3::new(0.5, 0.5, 0.0), &tol),
            Side::Zero
        );
    }

    #[test]
    fn coincidence_uses_scale() {
        let tol = Tolerance::default();
        assert!(points_coincident(
            DVec3::zero(),
            DVec3::new(1e-15, 0.0, 0.0),
            &tol
        ));
        assert!(!points_coincident(
            DVec3::zero(),
            DVec3::new(1e-3, 0.0, 0.0),
            &tol
        ));
    }

    #[test]
    fn segment_triangle_hits_and_misses() {
        let tol = Tolerance::default();
        let tri = [
            DVec3::zero(),
            DVec3::new(1.0, 0.0, 0.0),
            DVec3::new(0.0, 1.0, 0.0),
        ];
        let hit = segment_triangle(
            DVec3::new(0.25, 0.25, 1.0),
            DVec3::new(0.25, 0.25, -1.0),
            tri,
            &tol,
        )
        .expect("hit");
        assert!((hit.t - 0.5).abs() < 1e-12);
        assert!((hit.normal.z - 1.0).abs() < 1e-12);
        assert!((hit.barycentric[0] - 0.5).abs() < 1e-12);

        // Misses the triangle plane outside the triangle.
        assert!(
            segment_triangle(
                DVec3::new(2.0, 2.0, 1.0),
                DVec3::new(2.0, 2.0, -1.0),
                tri,
                &tol
            )
            .is_none()
        );
        // Both endpoints on the same side.
        assert!(
            segment_triangle(
                DVec3::new(0.25, 0.25, 1.0),
                DVec3::new(0.25, 0.25, 2.0),
                tri,
                &tol
            )
            .is_none()
        );
        // Coplanar segments are ignored by policy.
        assert!(
            segment_triangle(
                DVec3::new(0.25, 0.25, 0.0),
                DVec3::new(0.75, 0.25, 0.0),
                tri,
                &tol
            )
            .is_none()
        );
        // Degenerate triangle.
        let degenerate = [
            DVec3::zero(),
            DVec3::new(1.0, 0.0, 0.0),
            DVec3::new(2.0, 0.0, 0.0),
        ];
        assert!(
            segment_triangle(
                DVec3::new(0.5, 0.0, 1.0),
                DVec3::new(0.5, 0.0, -1.0),
                degenerate,
                &tol
            )
            .is_none()
        );
    }

    #[test]
    fn barycentric_rejects_degenerate() {
        let tol = Tolerance::default();
        let degenerate = [
            DVec3::zero(),
            DVec3::new(1.0, 0.0, 0.0),
            DVec3::new(2.0, 0.0, 0.0),
        ];
        assert!(
            triangle_barycentric(DVec3::zero(), degenerate, &tol).is_none()
        );
        let tri = [
            DVec3::zero(),
            DVec3::new(1.0, 0.0, 0.0),
            DVec3::new(0.0, 1.0, 0.0),
        ];
        let b = triangle_barycentric(DVec3::new(0.25, 0.25, 0.0), tri, &tol)
            .unwrap();
        assert!((b[1] - 0.25).abs() < 1e-12);
        assert!((b[2] - 0.25).abs() < 1e-12);
    }

    #[test]
    fn ray_triangle_hits_and_misses() {
        let tol = Tolerance::default();
        let tri = [
            DVec3::zero(),
            DVec3::new(1.0, 0.0, 0.0),
            DVec3::new(0.0, 1.0, 0.0),
        ];
        let hit = ray_triangle(
            DVec3::new(0.25, 0.25, -2.0),
            DVec3::new(0.0, 0.0, 1.0),
            tri,
            &tol,
        )
        .expect("hit");
        assert!((hit.t - 2.0).abs() < 1e-12);
        assert!(
            ray_triangle(
                DVec3::new(2.0, 2.0, -2.0),
                DVec3::new(0.0, 0.0, 1.0),
                tri,
                &tol
            )
            .is_none()
        );
        assert!(
            ray_triangle(
                DVec3::new(0.25, 0.25, -2.0),
                DVec3::new(0.0, 1.0, 0.0),
                tri,
                &tol
            )
            .is_none()
        );
        let degenerate = [
            DVec3::zero(),
            DVec3::new(1.0, 0.0, 0.0),
            DVec3::new(2.0, 0.0, 0.0),
        ];
        assert!(
            ray_triangle(
                DVec3::new(0.5, 0.0, -1.0),
                DVec3::new(0.0, 0.0, 1.0),
                degenerate,
                &tol
            )
            .is_none()
        );
    }
}
