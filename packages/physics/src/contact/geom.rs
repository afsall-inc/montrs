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

//! Geometry primitives shared by the contact kernel: axis-aligned boxes,
//! rays, planes and closest-point queries.
//!
//! Every routine here is deterministic and total. Degenerate input (zero-area
//! triangles, zero-length directions, inverted boxes) yields `None` or a
//! documented fallback instead of panicking or producing `NaN`.

use crate::contact::predicates::{Side, Tolerance};
use montrs_math::DVec3;

/// Axis-aligned bounding box in `f64`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Aabb {
    /// Minimum corner.
    pub min: DVec3,
    /// Maximum corner.
    pub max: DVec3,
}

impl Aabb {
    /// The empty box: inverted bounds that absorb any point in [`Aabb::union`].
    pub fn empty() -> Self {
        Self {
            min: DVec3::splat(f64::INFINITY),
            max: DVec3::splat(f64::NEG_INFINITY),
        }
    }

    /// Box containing a single point.
    pub fn from_point(point: DVec3) -> Self {
        Self {
            min: point,
            max: point,
        }
    }

    /// Smallest box containing every point; empty when `points` is empty.
    pub fn from_points(points: &[DVec3]) -> Self {
        let mut out = Self::empty();
        for point in points {
            out = out.union(&Self::from_point(*point));
        }
        out
    }

    /// `true` when the box has no extent, or has non-finite bounds.
    pub fn is_empty(&self) -> bool {
        !(self.min.x <= self.max.x
            && self.min.y <= self.max.y
            && self.min.z <= self.max.z)
    }

    /// Smallest box containing both boxes.
    pub fn union(&self, other: &Self) -> Self {
        Self {
            min: self.min.min_components(other.min),
            max: self.max.max_components(other.max),
        }
    }

    /// Box grown by `margin` on every side (shrunk when `margin` is negative).
    pub fn expanded(&self, margin: f64) -> Self {
        let m = DVec3::splat(margin);
        Self {
            min: self.min - m,
            max: self.max + m,
        }
    }

    /// Box bounding this one translated by `t * delta` for `t` in `[0, 1]`.
    pub fn swept(&self, delta: DVec3) -> Self {
        let moved = Self {
            min: self.min + delta,
            max: self.max + delta,
        };
        self.union(&moved)
    }

    /// Centre of the box.
    pub fn center(&self) -> DVec3 {
        (self.min + self.max) * 0.5
    }

    /// Half extents; all zero for an empty box.
    pub fn half_extents(&self) -> DVec3 {
        if self.is_empty() {
            return DVec3::zero();
        }
        (self.max - self.min) * 0.5
    }

    /// Surface area; zero for an empty box.
    pub fn surface_area(&self) -> f64 {
        if self.is_empty() {
            return 0.0;
        }
        let e = self.max - self.min;
        2.0 * (e.x * e.y + e.y * e.z + e.z * e.x)
    }

    /// `true` when `point` lies inside or on the boundary.
    pub fn contains_point(&self, point: DVec3) -> bool {
        point.x >= self.min.x
            && point.x <= self.max.x
            && point.y >= self.min.y
            && point.y <= self.max.y
            && point.z >= self.min.z
            && point.z <= self.max.z
    }

    /// `true` when the boxes share at least one point.
    pub fn overlaps(&self, other: &Self) -> bool {
        !self.is_empty()
            && !other.is_empty()
            && self.min.x <= other.max.x
            && other.min.x <= self.max.x
            && self.min.y <= other.max.y
            && other.min.y <= self.max.y
            && self.min.z <= other.max.z
            && other.min.z <= self.max.z
    }

    /// Squared distance from `point` to the box; zero inside.
    pub fn distance_squared(&self, point: DVec3) -> f64 {
        if self.is_empty() {
            return f64::INFINITY;
        }
        let dx = (self.min.x - point.x).max(point.x - self.max.x).max(0.0);
        let dy = (self.min.y - point.y).max(point.y - self.max.y).max(0.0);
        let dz = (self.min.z - point.z).max(point.z - self.max.z).max(0.0);
        dx * dx + dy * dy + dz * dz
    }

    /// Entry parameter of a ray into the box, or `None` when it misses within
    /// `max_t`. A ray starting inside returns `0.0`.
    pub fn ray_entry(
        &self,
        origin: DVec3,
        dir: DVec3,
        max_t: f64,
    ) -> Option<f64> {
        if self.is_empty() {
            return None;
        }
        let o = origin.to_array();
        let d = dir.to_array();
        let lo = self.min.to_array();
        let hi = self.max.to_array();
        let mut t_min = 0.0_f64;
        let mut t_max = max_t;
        for axis in 0..3 {
            if d[axis] == 0.0 {
                if o[axis] < lo[axis] || o[axis] > hi[axis] {
                    return None;
                }
                continue;
            }
            let inv = 1.0 / d[axis];
            let mut t0 = (lo[axis] - o[axis]) * inv;
            let mut t1 = (hi[axis] - o[axis]) * inv;
            if t0 > t1 {
                std::mem::swap(&mut t0, &mut t1);
            }
            t_min = t_min.max(t0);
            t_max = t_max.min(t1);
            if t_min > t_max {
                return None;
            }
        }
        Some(t_min)
    }
}

/// A ray: an origin plus a direction that need not be normalized.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ray {
    /// Origin of the ray.
    pub origin: DVec3,
    /// Direction of the ray; `t` in [`Aabb::ray_entry`] is measured in units
    /// of this vector.
    pub dir: DVec3,
}

/// An oriented plane `normal . x = offset` with a unit normal.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Plane {
    /// Unit normal.
    pub normal: DVec3,
    /// Signed distance of the origin from the plane.
    pub offset: f64,
}

impl Plane {
    /// Build a plane from a normal and an offset. Returns `None` when the
    /// normal is zero-length or any component is non-finite.
    pub fn new(normal: DVec3, offset: f64) -> Option<Self> {
        if !normal.is_finite() || !offset.is_finite() {
            return None;
        }
        let length = normal.length();
        if length == 0.0 || !length.is_finite() {
            return None;
        }
        Some(Self {
            normal: normal / length,
            offset: offset / length,
        })
    }

    /// Build a plane through `point` with the given normal.
    pub fn from_point_normal(point: DVec3, normal: DVec3) -> Option<Self> {
        let plane = Self::new(normal, 0.0)?;
        Some(Self {
            normal: plane.normal,
            offset: plane.normal.dot(point),
        })
    }

    /// Build the plane through three points, with the normal following the
    /// right-hand rule of `(a, b, c)`. Returns `None` for a degenerate
    /// triangle (within `tol`).
    pub fn from_points(
        a: DVec3,
        b: DVec3,
        c: DVec3,
        tol: &Tolerance,
    ) -> Option<Self> {
        let ab = b - a;
        let ac = c - a;
        let cross = ab.cross(ac);
        let scale = ab.length_squared().max(ac.length_squared());
        if tol.classify(cross.length_squared(), scale * scale) == Side::Zero {
            return None;
        }
        Self::from_point_normal(a, cross)
    }

    /// Signed distance from `point` to the plane (positive in front).
    pub fn signed_distance(&self, point: DVec3) -> f64 {
        self.normal.dot(point) - self.offset
    }

    /// Project a point onto the plane.
    pub fn project(&self, point: DVec3) -> DVec3 {
        point - self.normal * self.signed_distance(point)
    }
}

/// Result of a closest-point query on a triangle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TrianglePoint {
    /// Closest point.
    pub point: DVec3,
    /// Barycentric coordinates of `point` with respect to the triangle.
    pub barycentric: [f64; 3],
}

/// Closest point on a segment, with the parameter `t` in `[0, 1]`.
pub fn closest_point_on_segment(
    point: DVec3,
    a: DVec3,
    b: DVec3,
) -> (DVec3, f64) {
    let ab = b - a;
    let denom = ab.length_squared();
    if denom <= 0.0 || !denom.is_finite() {
        return (a, 0.0);
    }
    let t = ((point - a).dot(ab) / denom).clamp(0.0, 1.0);
    (a + ab * t, t)
}

/// Closest point on a triangle, including the Voronoi regions of its edges
/// and vertices. A degenerate triangle falls back to its longest edge.
pub fn closest_point_on_triangle(
    point: DVec3,
    tri: [DVec3; 3],
) -> TrianglePoint {
    let (a, b, c) = (tri[0], tri[1], tri[2]);
    let ab = b - a;
    let ac = c - a;
    let ap = point - a;
    let d1 = ab.dot(ap);
    let d2 = ac.dot(ap);
    if d1 <= 0.0 && d2 <= 0.0 {
        return TrianglePoint {
            point: a,
            barycentric: [1.0, 0.0, 0.0],
        };
    }
    let bp = point - b;
    let d3 = ab.dot(bp);
    let d4 = ac.dot(bp);
    if d3 >= 0.0 && d4 <= d3 {
        return TrianglePoint {
            point: b,
            barycentric: [0.0, 1.0, 0.0],
        };
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        let denom = d1 - d3;
        if denom > 0.0 {
            let v = d1 / denom;
            return TrianglePoint {
                point: a + ab * v,
                barycentric: [1.0 - v, v, 0.0],
            };
        }
    }
    let cp = point - c;
    let d5 = ab.dot(cp);
    let d6 = ac.dot(cp);
    if d6 >= 0.0 && d5 <= d6 {
        return TrianglePoint {
            point: c,
            barycentric: [0.0, 0.0, 1.0],
        };
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        let denom = d2 - d6;
        if denom > 0.0 {
            let w = d2 / denom;
            return TrianglePoint {
                point: a + ac * w,
                barycentric: [1.0 - w, 0.0, w],
            };
        }
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        let denom = (d4 - d3) + (d5 - d6);
        if denom > 0.0 {
            let w = (d4 - d3) / denom;
            return TrianglePoint {
                point: b + (c - b) * w,
                barycentric: [0.0, 1.0 - w, w],
            };
        }
    }
    let sum = va + vb + vc;
    if sum > 0.0 && sum.is_finite() {
        let denom = 1.0 / sum;
        let v = vb * denom;
        let w = vc * denom;
        return TrianglePoint {
            point: a + ab * v + ac * w,
            barycentric: [1.0 - v - w, v, w],
        };
    }
    // Degenerate triangle: fall back to the closest of the three edges.
    let mut best_edge = 0usize;
    let mut best = closest_point_on_segment(point, a, b);
    let mut best_d = (best.0 - point).length_squared();
    for (index, (p, q)) in [(b, c), (c, a)].into_iter().enumerate() {
        let candidate = closest_point_on_segment(point, p, q);
        let d = (candidate.0 - point).length_squared();
        if d < best_d {
            best = candidate;
            best_d = d;
            best_edge = index + 1;
        }
    }
    let t = best.1;
    let mut barycentric = [0.0; 3];
    barycentric[best_edge] = 1.0 - t;
    barycentric[(best_edge + 1) % 3] = t;
    TrianglePoint {
        point: best.0,
        barycentric,
    }
}

/// Unit normal of a triangle following the right-hand rule; `None` when the
/// triangle is degenerate within `tol`.
pub fn triangle_normal(tri: [DVec3; 3], tol: &Tolerance) -> Option<DVec3> {
    let cross = (tri[1] - tri[0]).cross(tri[2] - tri[0]);
    let scale = (tri[1] - tri[0])
        .length_squared()
        .max((tri[2] - tri[0]).length_squared());
    if tol.classify(cross.length_squared(), scale * scale) == Side::Zero {
        return None;
    }
    cross.try_normalize()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_box_absorbs_points() {
        let empty = Aabb::empty();
        assert!(empty.is_empty());
        assert_eq!(empty.surface_area(), 0.0);
        let one = Aabb::from_point(DVec3::new(1.0, 2.0, 3.0));
        let union = empty.union(&one);
        assert_eq!(union, one);
        assert!(Aabb::from_points(&[]).is_empty());
    }

    #[test]
    fn box_overlap_and_containment() {
        let a = Aabb {
            min: DVec3::zero(),
            max: DVec3::splat(1.0),
        };
        let b = a.expanded(0.5);
        assert!(a.overlaps(&b));
        assert!(!a.overlaps(&Aabb::from_point(DVec3::splat(3.0))));
        assert!(a.contains_point(DVec3::splat(0.5)));
        assert!(!a.contains_point(DVec3::splat(1.5)));
        assert_eq!(a.surface_area(), 6.0);
        assert_eq!(a.distance_squared(DVec3::splat(2.0)), 3.0);
    }

    #[test]
    fn swept_box_covers_motion() {
        let a = Aabb {
            min: DVec3::zero(),
            max: DVec3::splat(1.0),
        };
        let swept = a.swept(DVec3::new(2.0, 0.0, 0.0));
        assert_eq!(swept.max.x, 3.0);
        assert_eq!(swept.min.x, 0.0);
    }

    #[test]
    fn ray_entry_reports_hit_and_miss() {
        let a = Aabb {
            min: DVec3::splat(-1.0),
            max: DVec3::splat(1.0),
        };
        let t = a
            .ray_entry(
                DVec3::new(-5.0, 0.0, 0.0),
                DVec3::new(1.0, 0.0, 0.0),
                10.0,
            )
            .unwrap();
        assert!((t - 4.0).abs() < 1e-12);
        assert_eq!(
            a.ray_entry(
                DVec3::new(-5.0, 5.0, 0.0),
                DVec3::new(1.0, 0.0, 0.0),
                10.0
            ),
            None
        );
        // Starting inside returns zero.
        assert_eq!(
            a.ray_entry(DVec3::zero(), DVec3::new(1.0, 0.0, 0.0), 10.0),
            Some(0.0)
        );
        // A zero direction inside the box still hits at t = 0.
        assert_eq!(a.ray_entry(DVec3::zero(), DVec3::zero(), 10.0), Some(0.0));
    }

    #[test]
    fn plane_construction_and_distance() {
        let tol = Tolerance::default();
        let plane = Plane::from_point_normal(
            DVec3::new(0.0, 1.0, 0.0),
            DVec3::new(0.0, 2.0, 0.0),
        )
        .unwrap();
        assert!(
            (plane.signed_distance(DVec3::new(0.0, 3.0, 0.0)) - 2.0).abs()
                < 1e-12
        );
        assert!(
            Plane::from_point_normal(DVec3::zero(), DVec3::zero()).is_none()
        );
        assert!(
            Plane::from_points(
                DVec3::zero(),
                DVec3::new(1.0, 0.0, 0.0),
                DVec3::new(2.0, 0.0, 0.0),
                &tol
            )
            .is_none()
        );
        let tri = [
            DVec3::zero(),
            DVec3::new(1.0, 0.0, 0.0),
            DVec3::new(0.0, 1.0, 0.0),
        ];
        let p = Plane::from_points(tri[0], tri[1], tri[2], &tol).unwrap();
        assert!((p.normal.z - 1.0).abs() < 1e-12);
    }

    #[test]
    fn closest_point_regions() {
        let tri = [
            DVec3::zero(),
            DVec3::new(1.0, 0.0, 0.0),
            DVec3::new(0.0, 1.0, 0.0),
        ];
        // Vertex region.
        let v = closest_point_on_triangle(DVec3::new(-1.0, -1.0, 0.0), tri);
        assert_eq!(v.point, tri[0]);
        // Edge region.
        let e = closest_point_on_triangle(DVec3::new(0.5, -1.0, 0.0), tri);
        assert!((e.point - DVec3::new(0.5, 0.0, 0.0)).length() < 1e-12);
        // Interior.
        let i = closest_point_on_triangle(DVec3::new(0.25, 0.25, 3.0), tri);
        assert!((i.point - DVec3::new(0.25, 0.25, 0.0)).length() < 1e-12);
        assert!((i.barycentric[0] - 0.5).abs() < 1e-12);
        // Degenerate triangle stays finite.
        let degenerate =
            [DVec3::zero(), DVec3::new(1.0, 0.0, 0.0), DVec3::splat(2.0)];
        let d =
            closest_point_on_triangle(DVec3::new(0.5, 1.0, 0.0), degenerate);
        assert!(d.point.is_finite());
    }

    #[test]
    fn triangle_normal_rejects_degenerate() {
        let tol = Tolerance::default();
        let degenerate = [
            DVec3::zero(),
            DVec3::new(1.0, 0.0, 0.0),
            DVec3::new(2.0, 0.0, 0.0),
        ];
        assert!(triangle_normal(degenerate, &tol).is_none());
        let tri = [
            DVec3::zero(),
            DVec3::new(1.0, 0.0, 0.0),
            DVec3::new(0.0, 1.0, 0.0),
        ];
        assert!(triangle_normal(tri, &tol).is_some());
    }
}
