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

//! Colliders and continuous collision detection shared by the cloth solvers.
//!
//! Analytic primitives ([`Collider`]) give exact signed distances; the
//! triangle-mesh collider adds a broadphase and conservative-advancement
//! time-of-impact queries ([`point_triangle_toi`]).

use crate::{cloth::mesh::ClothError, spatial::SpatialHash};
use montrs_math::DVec3;

/// Analytic collider primitive.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Collider {
    /// Half-space bounded by a plane; `normal` points out of the solid.
    Plane {
        /// Any point on the plane.
        point: DVec3,
        /// Outward unit normal.
        normal: DVec3,
    },
    /// Solid sphere.
    Sphere {
        /// Centre of the sphere.
        center: DVec3,
        /// Radius of the sphere.
        radius: f64,
    },
}

impl Collider {
    /// Check that the collider is finite and non-degenerate.
    pub fn validate(&self) -> Result<(), ClothError> {
        match self {
            Collider::Plane { point, normal } => {
                if !point.is_finite()
                    || !normal.is_finite()
                    || normal.length_squared() <= 0.0
                {
                    return Err(ClothError::InvalidCollider);
                }
            }
            Collider::Sphere { center, radius } => {
                if !center.is_finite() || !radius.is_finite() || *radius <= 0.0
                {
                    return Err(ClothError::InvalidCollider);
                }
            }
        }
        Ok(())
    }

    /// Signed distance to the surface and the outward normal at `position`.
    ///
    /// Returns `None` for a degenerate collider or a non-finite query point.
    pub fn signed_distance(&self, position: DVec3) -> Option<(f64, DVec3)> {
        if !position.is_finite() {
            return None;
        }
        match self {
            Collider::Plane { point, normal } => {
                let n = normal.try_normalize()?;
                Some(((position - *point).dot(n), n))
            }
            Collider::Sphere { center, radius } => {
                if !radius.is_finite() || *radius <= 0.0 {
                    return None;
                }
                let delta = position - *center;
                let len = delta.length();
                let n =
                    delta.try_normalize().unwrap_or(DVec3::new(0.0, 1.0, 0.0));
                Some((len - *radius, n))
            }
        }
    }

    /// Push `position` out of the collider so that it ends up at least
    /// `thickness` away from the surface.
    ///
    /// Returns `None` when the collider is degenerate or the point is
    /// already clear of the surface.
    pub fn project(&self, position: DVec3, thickness: f64) -> Option<DVec3> {
        let (distance, normal) = self.signed_distance(position)?;
        if !thickness.is_finite() || distance >= thickness {
            return None;
        }
        Some(position + normal * (thickness - distance))
    }
}

/// Result of a point query against a [`TriangleMeshCollider`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TriangleContact {
    /// Signed distance from the query point to the closest triangle.
    pub distance: f64,
    /// Outward normal at the contact.
    pub normal: DVec3,
    /// Index of the closest triangle.
    pub triangle: u32,
}

/// Closest point to `p` on the triangle `a`, `b`, `c`.
///
/// Degenerate (zero-area) triangles collapse to their first vertex instead
/// of producing NaNs.
pub fn closest_point_on_triangle(
    p: DVec3,
    a: DVec3,
    b: DVec3,
    c: DVec3,
) -> DVec3 {
    let ab = b - a;
    let ac = c - a;
    let ap = p - a;
    let d1 = ab.dot(ap);
    let d2 = ac.dot(ap);
    if d1 <= 0.0 && d2 <= 0.0 {
        return a;
    }
    let bp = p - b;
    let d3 = ab.dot(bp);
    let d4 = ac.dot(bp);
    if d3 >= 0.0 && d4 <= d3 {
        return b;
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        let denom = d1 - d3;
        if denom.abs() < 1e-300 {
            return a;
        }
        return a + ab * (d1 / denom);
    }
    let cp = p - c;
    let d5 = ab.dot(cp);
    let d6 = ac.dot(cp);
    if d6 >= 0.0 && d5 <= d6 {
        return c;
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        let denom = d2 - d6;
        if denom.abs() < 1e-300 {
            return a;
        }
        return a + ac * (d2 / denom);
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        let denom = (d4 - d3) + (d5 - d6);
        if denom.abs() < 1e-300 {
            return b;
        }
        return b + (c - b) * ((d4 - d3) / denom);
    }
    let sum = va + vb + vc;
    if sum.abs() < 1e-300 {
        return a;
    }
    let denom = 1.0 / sum;
    a + ab * (vb * denom) + ac * (vc * denom)
}

/// Earliest time in `[0, 1]` at which a linearly moving point comes within
/// `thickness` of a linearly moving triangle.
///
/// Uses conservative advancement: the distance function is advanced by
/// `distance / max_relative_speed`, which can never skip a contact. The
/// result is therefore safe to clamp motion with, but may be earlier than
/// the true impact. `None` means no contact occurs in the interval.
///
/// `max_iterations` bounds the advancement; when it runs out the current
/// (safe) bound is returned.
#[allow(clippy::too_many_arguments)]
pub fn point_triangle_toi(
    p0: DVec3,
    p1: DVec3,
    a0: DVec3,
    a1: DVec3,
    b0: DVec3,
    b1: DVec3,
    c0: DVec3,
    c1: DVec3,
    thickness: f64,
    max_iterations: u32,
) -> Option<f64> {
    if !thickness.is_finite() {
        return None;
    }
    let max_relative = (p1 - p0).length()
        + (a1 - a0)
            .length()
            .max((b1 - b0).length())
            .max((c1 - c0).length());
    if !max_relative.is_finite() {
        return None;
    }
    let mut t = 0.0_f64;
    for _ in 0..max_iterations.max(1) {
        let p = p0.lerp(p1, t);
        let a = a0.lerp(a1, t);
        let b = b0.lerp(b1, t);
        let c = c0.lerp(c1, t);
        let q = closest_point_on_triangle(p, a, b, c);
        let distance = (p - q).length() - thickness;
        if !distance.is_finite() {
            return None;
        }
        if distance <= 0.0 {
            return Some(t);
        }
        if max_relative <= 0.0 {
            return None;
        }
        t += distance / max_relative;
        if t >= 1.0 {
            return None;
        }
    }
    Some(t)
}

/// A static triangle mesh collider with a broadphase.
#[derive(Clone, Debug)]
pub struct TriangleMeshCollider {
    positions: Vec<DVec3>,
    triangles: Vec<[u32; 3]>,
    normals: Vec<DVec3>,
    hash: SpatialHash,
    max_extent: f64,
}

impl TriangleMeshCollider {
    /// Build a collider from vertices and triangles, validating indices.
    pub fn new(
        positions: Vec<DVec3>,
        triangles: Vec<[u32; 3]>,
    ) -> Result<Self, ClothError> {
        if positions.is_empty() || triangles.is_empty() {
            return Err(ClothError::InvalidCollider);
        }
        if positions.iter().any(|p| !p.is_finite()) {
            return Err(ClothError::InvalidCollider);
        }
        let count = positions.len() as u32;
        let mut normals = Vec::with_capacity(triangles.len());
        let mut centroids = Vec::with_capacity(triangles.len());
        let mut max_extent = 0.0_f64;
        for tri in &triangles {
            if tri.iter().any(|&v| v >= count) {
                return Err(ClothError::InvalidCollider);
            }
            let a = positions[tri[0] as usize];
            let b = positions[tri[1] as usize];
            let c = positions[tri[2] as usize];
            let normal = (b - a).cross(c - a);
            let area2 = normal.length();
            normals.push(normal.try_normalize().unwrap_or(DVec3::zero()));
            centroids.push((a + b + c) / 3.0);
            max_extent = max_extent
                .max((b - a).length())
                .max((c - b).length())
                .max((a - c).length())
                .max(area2);
        }
        if !max_extent.is_finite() || max_extent <= 0.0 {
            return Err(ClothError::InvalidCollider);
        }
        let hash = SpatialHash::build(max_extent, &centroids)
            .ok_or(ClothError::InvalidCollider)?;
        Ok(Self {
            positions,
            triangles,
            normals,
            hash,
            max_extent,
        })
    }

    /// Collider vertices.
    pub fn positions(&self) -> &[DVec3] {
        &self.positions
    }

    /// Collider triangles.
    pub fn triangles(&self) -> &[[u32; 3]] {
        &self.triangles
    }

    /// Unit normal of a triangle, or `None` when out of range.
    pub fn normal(&self, triangle: u32) -> Option<DVec3> {
        self.normals.get(triangle as usize).copied()
    }

    /// Longest triangle edge, used to bound broadphase queries.
    pub fn max_extent(&self) -> f64 {
        self.max_extent
    }

    /// Closest triangle to `position` within `search_radius`.
    ///
    /// The sign of the distance follows the closest triangle's normal, which
    /// is exact for face contacts and approximate near edges and vertices.
    pub fn closest(
        &self,
        position: DVec3,
        search_radius: f64,
    ) -> Option<TriangleContact> {
        if !position.is_finite()
            || !search_radius.is_finite()
            || search_radius < 0.0
        {
            return None;
        }
        let mut candidates = Vec::new();
        self.hash.candidates(
            position,
            search_radius + self.max_extent,
            &mut candidates,
        );
        let mut best: Option<TriangleContact> = None;
        for &triangle in &candidates {
            let tri = *self.triangles.get(triangle as usize)?;
            let a = self.positions[tri[0] as usize];
            let b = self.positions[tri[1] as usize];
            let c = self.positions[tri[2] as usize];
            let q = closest_point_on_triangle(position, a, b, c);
            let delta = position - q;
            let distance = delta.length();
            let face_normal = self.normals[triangle as usize];
            let sign = if delta.dot(face_normal) < 0.0 {
                -1.0
            } else {
                1.0
            };
            let normal = delta
                .try_normalize()
                .filter(|_| distance > 1e-12)
                .unwrap_or(face_normal);
            let contact = TriangleContact {
                distance: sign * distance,
                normal,
                triangle,
            };
            let better = match best {
                None => true,
                Some(current) => distance < current.distance.abs(),
            };
            if better {
                best = Some(contact);
            }
        }
        best
    }

    /// Earliest time in `[0, 1]` at which a point moving from `from` to `to`
    /// touches the mesh, as `(toi, triangle)`.
    pub fn swept_point_toi(
        &self,
        from: DVec3,
        to: DVec3,
        thickness: f64,
        max_iterations: u32,
    ) -> Option<(f64, u32)> {
        if !from.is_finite() || !to.is_finite() {
            return None;
        }
        let travel = (to - from).length();
        let mut candidates = Vec::new();
        self.hash.candidates(
            from,
            travel + thickness + self.max_extent,
            &mut candidates,
        );
        let mut best: Option<(f64, u32)> = None;
        for &triangle in &candidates {
            let tri = *self.triangles.get(triangle as usize)?;
            let a = self.positions[tri[0] as usize];
            let b = self.positions[tri[1] as usize];
            let c = self.positions[tri[2] as usize];
            let toi = point_triangle_toi(
                from,
                to,
                a,
                a,
                b,
                b,
                c,
                c,
                thickness,
                max_iterations,
            )?;
            if best.is_none_or(|(current, _)| toi < current) {
                best = Some((toi, triangle));
            }
        }
        best
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn triangle() -> (DVec3, DVec3, DVec3) {
        (
            DVec3::new(0.0, 0.0, 0.0),
            DVec3::new(1.0, 0.0, 0.0),
            DVec3::new(0.0, 1.0, 0.0),
        )
    }

    #[test]
    fn plane_and_sphere_distances() {
        let plane = Collider::Plane {
            point: DVec3::zero(),
            normal: DVec3::new(0.0, 2.0, 0.0),
        };
        let (d, n) = plane.signed_distance(DVec3::new(0.0, -1.0, 0.0)).unwrap();
        assert!((d + 1.0).abs() < 1e-12);
        assert!((n - DVec3::new(0.0, 1.0, 0.0)).length() < 1e-12);

        let sphere = Collider::Sphere {
            center: DVec3::zero(),
            radius: 0.5,
        };
        let (d, _) = sphere.signed_distance(DVec3::new(0.0, 1.0, 0.0)).unwrap();
        assert!((d - 0.5).abs() < 1e-12);
        assert!(sphere.project(DVec3::new(0.0, 1.0, 0.0), 0.1).is_none());
        let pushed = sphere.project(DVec3::new(0.0, 0.1, 0.0), 0.0).unwrap();
        assert!((pushed.length() - 0.5).abs() < 1e-12);
    }

    #[test]
    fn degenerate_colliders_are_rejected() {
        let plane = Collider::Plane {
            point: DVec3::zero(),
            normal: DVec3::zero(),
        };
        assert!(plane.validate().is_err());
        assert!(plane.signed_distance(DVec3::zero()).is_none());
        let sphere = Collider::Sphere {
            center: DVec3::zero(),
            radius: 0.0,
        };
        assert!(sphere.validate().is_err());
    }

    #[test]
    fn closest_point_covers_all_regions() {
        let (a, b, c) = triangle();
        assert_eq!(
            closest_point_on_triangle(DVec3::new(-1.0, -1.0, 0.0), a, b, c),
            a
        );
        assert_eq!(
            closest_point_on_triangle(DVec3::new(2.0, 0.0, 0.0), a, b, c),
            b
        );
        assert_eq!(
            closest_point_on_triangle(DVec3::new(0.0, 2.0, 0.0), a, b, c),
            c
        );
        let face =
            closest_point_on_triangle(DVec3::new(0.2, 0.2, 1.0), a, b, c);
        assert!(
            (face - DVec3::new(0.2, 0.2, 0.0)).length() < 1e-12,
            "face projection: {face:?}"
        );
        let edge =
            closest_point_on_triangle(DVec3::new(0.5, -1.0, 0.0), a, b, c);
        assert!((edge.x - 0.5).abs() < 1e-12 && edge.y.abs() < 1e-12);
        // Degenerate triangle collapses without NaN.
        let degenerate =
            closest_point_on_triangle(DVec3::new(1.0, 1.0, 1.0), a, a, a);
        assert!(degenerate.is_finite());
    }

    #[test]
    fn toi_detects_a_crossing_and_ignores_a_miss() {
        let (a, b, c) = triangle();
        let hit = point_triangle_toi(
            DVec3::new(0.2, 0.2, 1.0),
            DVec3::new(0.2, 0.2, -1.0),
            a,
            a,
            b,
            b,
            c,
            c,
            0.0,
            64,
        );
        let toi = hit.expect("the point crosses the triangle");
        assert!((0.4..=0.6).contains(&toi), "toi {toi}");

        let miss = point_triangle_toi(
            DVec3::new(2.0, 2.0, 1.0),
            DVec3::new(2.0, 2.0, -1.0),
            a,
            a,
            b,
            b,
            c,
            c,
            0.0,
            64,
        );
        assert!(miss.is_none());
    }

    #[test]
    fn toi_is_conservative_with_thickness() {
        let (a, b, c) = triangle();
        let toi = point_triangle_toi(
            DVec3::new(0.2, 0.2, 1.0),
            DVec3::new(0.2, 0.2, 0.0),
            a,
            a,
            b,
            b,
            c,
            c,
            0.25,
            64,
        )
        .expect("thick contact");
        // The surface is 1 unit away; a 0.25 margin must stop well before.
        assert!(toi <= 0.76, "toi {toi}");
    }

    #[test]
    fn mesh_collider_queries() {
        let (a, b, c) = triangle();
        let collider =
            TriangleMeshCollider::new(vec![a, b, c], vec![[0, 1, 2]])
                .expect("valid");
        let contact = collider.closest(DVec3::new(0.2, 0.2, 0.5), 1.0).unwrap();
        assert!((contact.distance - 0.5).abs() < 1e-12);
        assert!((contact.normal.z - 1.0).abs() < 1e-12);
        assert_eq!(contact.triangle, 0);

        let inside = collider.closest(DVec3::new(0.2, 0.2, -0.5), 1.0).unwrap();
        assert!(inside.distance < 0.0);

        let swept = collider
            .swept_point_toi(
                DVec3::new(0.2, 0.2, 1.0),
                DVec3::new(0.2, 0.2, -1.0),
                0.0,
                64,
            )
            .expect("crossing");
        assert!(swept.0 <= 0.6);
        assert_eq!(swept.1, 0);
    }

    #[test]
    fn mesh_collider_rejects_bad_input() {
        assert!(
            TriangleMeshCollider::new(Vec::new(), vec![[0, 1, 2]]).is_err()
        );
        assert!(
            TriangleMeshCollider::new(vec![DVec3::zero()], vec![[0, 1, 2]])
                .is_err()
        );
        let degenerate = TriangleMeshCollider::new(
            vec![DVec3::zero(), DVec3::zero(), DVec3::zero()],
            vec![[0, 1, 2]],
        );
        assert!(degenerate.is_err());
    }
}
