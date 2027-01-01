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

//! GJK distance queries and EPA penetration depth on generic support
//! mappings.
//!
//! Both algorithms work on the Minkowski difference `A - B`, evaluated through
//! the [`Support`] trait, so the same code serves spheres, capsules, boxes,
//! cylinders, convex solids and degenerate shapes such as a single point.
//!
//! Everything is deterministic: fixed iteration caps, no randomness, no
//! threads, and ties broken by iteration order. Degenerate configurations
//! (coincident shapes, flat simplices) return `None` instead of panicking.

use crate::rigid::shape::Shape;
use montrs_math::{DQuat, DVec3};

/// Maximum GJK iterations.
pub const GJK_ITERATIONS: usize = 48;
/// Maximum EPA iterations.
pub const EPA_ITERATIONS: usize = 64;
/// Distance below which two shapes are treated as touching.
pub const GJK_EPSILON: f64 = 1e-10;

/// A shape that can be queried for its support point in world space.
pub trait Support {
    /// Point of the shape furthest along `dir`.
    fn support(&self, dir: DVec3) -> DVec3;
}

/// A single point, used for sphere queries.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PointSupport(pub DVec3);

impl Support for PointSupport {
    fn support(&self, _dir: DVec3) -> DVec3 {
        self.0
    }
}

/// A segment, used for capsule queries.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SegmentSupport {
    /// First endpoint.
    pub a: DVec3,
    /// Second endpoint.
    pub b: DVec3,
}

impl Support for SegmentSupport {
    fn support(&self, dir: DVec3) -> DVec3 {
        if (self.b - self.a).dot(dir) >= 0.0 {
            self.b
        } else {
            self.a
        }
    }
}

/// A posed collision shape.
#[derive(Clone, Copy, Debug)]
pub struct ShapeSupport<'a> {
    /// The shape.
    pub shape: &'a Shape,
    /// World orientation.
    pub rotation: DQuat,
    /// World position of the body origin.
    pub translation: DVec3,
}

impl Support for ShapeSupport<'_> {
    fn support(&self, dir: DVec3) -> DVec3 {
        self.shape.support(self.rotation, self.translation, dir)
    }
}

/// One vertex of a Minkowski-difference simplex.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vert {
    /// Point of `A - B`.
    pub w: DVec3,
    /// Corresponding point of `A`.
    pub a: DVec3,
    /// Corresponding point of `B`.
    pub b: DVec3,
}

impl Vert {
    fn new(a: DVec3, b: DVec3) -> Self {
        Self { w: a - b, a, b }
    }
}

/// Result of a GJK distance query.
#[derive(Clone, Debug, PartialEq)]
pub struct GjkResult {
    /// Separation distance; zero when the shapes overlap.
    pub distance: f64,
    /// Closest point on `A`.
    pub point_a: DVec3,
    /// Closest point on `B`.
    pub point_b: DVec3,
    /// Unit normal pointing from `A` to `B`; zero when the shapes overlap.
    pub normal: DVec3,
    /// `true` when the shapes overlap.
    pub overlapping: bool,
    /// Simplex to hand to [`epa_penetration`] when `overlapping` is set.
    pub simplex: Vec<Vert>,
}

/// Result of an EPA penetration query.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EpaResult {
    /// Unit normal pointing from `A` to `B`.
    pub normal: DVec3,
    /// Penetration depth along the normal.
    pub depth: f64,
    /// Deepest point of `A` along the normal.
    pub point_a: DVec3,
    /// Deepest point of `B` along the normal.
    pub point_b: DVec3,
}

fn support_pair(a: &dyn Support, b: &dyn Support, dir: DVec3) -> Vert {
    let pa = a.support(dir);
    let pb = b.support(-dir);
    Vert::new(pa, pb)
}

/// Closest point to the origin on the simplex, with barycentric weights.
///
/// Returns the reduced simplex (the vertices that actually support the
/// closest point), the closest point and the matching weights.
fn closest_on_simplex(simplex: &[Vert]) -> (Vec<Vert>, DVec3, Vec<f64>) {
    match simplex.len() {
        0 => (Vec::new(), DVec3::zero(), Vec::new()),
        1 => (vec![simplex[0]], simplex[0].w, vec![1.0]),
        2 => {
            let (point, t) = crate::contact::geom::closest_point_on_segment(
                DVec3::zero(),
                simplex[0].w,
                simplex[1].w,
            );
            if t <= 0.0 {
                (vec![simplex[0]], simplex[0].w, vec![1.0])
            } else if t >= 1.0 {
                (vec![simplex[1]], simplex[1].w, vec![1.0])
            } else {
                (vec![simplex[0], simplex[1]], point, vec![1.0 - t, t])
            }
        }
        3 => {
            let tri = [simplex[0].w, simplex[1].w, simplex[2].w];
            let closest = crate::contact::geom::closest_point_on_triangle(
                DVec3::zero(),
                tri,
            );
            let mut kept = Vec::with_capacity(3);
            let mut weights = Vec::with_capacity(3);
            for (point, weight) in
                simplex.iter().zip(closest.barycentric.iter())
            {
                if *weight > 0.0 {
                    kept.push(*point);
                    weights.push(*weight);
                }
            }
            if kept.is_empty() {
                kept.push(simplex[0]);
                weights.push(1.0);
            }
            (kept, closest.point, weights)
        }
        _ => {
            // Tetrahedron: if the origin is inside, the shapes overlap.
            let v = [simplex[0].w, simplex[1].w, simplex[2].w, simplex[3].w];
            if origin_inside_tetrahedron(v) {
                return (
                    simplex.to_vec(),
                    DVec3::zero(),
                    vec![0.25, 0.25, 0.25, 0.25],
                );
            }
            let faces = [[0, 1, 2], [0, 1, 3], [0, 2, 3], [1, 2, 3]];
            let mut best: Option<(DVec3, [f64; 3], [usize; 3], f64)> = None;
            for face in faces {
                let tri = [v[face[0]], v[face[1]], v[face[2]]];
                let closest = crate::contact::geom::closest_point_on_triangle(
                    DVec3::zero(),
                    tri,
                );
                let d = closest.point.length_squared();
                if best.is_none_or(|current| d < current.3) {
                    best = Some((closest.point, closest.barycentric, face, d));
                }
            }
            let Some((point, barycentric, face, _)) = best else {
                return (vec![simplex[0]], simplex[0].w, vec![1.0]);
            };
            let mut kept = Vec::with_capacity(3);
            let mut weights = Vec::with_capacity(3);
            for index in 0..3 {
                if barycentric[index] > 0.0 {
                    kept.push(simplex[face[index]]);
                    weights.push(barycentric[index]);
                }
            }
            if kept.is_empty() {
                kept.push(simplex[face[0]]);
                weights.push(1.0);
            }
            (kept, point, weights)
        }
    }
}

fn origin_inside_tetrahedron(v: [DVec3; 4]) -> bool {
    let faces = [[0, 1, 2, 3], [0, 1, 3, 2], [0, 2, 3, 1], [1, 2, 3, 0]];
    let mut sign = 0.0_f64;
    for face in faces {
        let (a, b, c, opposite) =
            (v[face[0]], v[face[1]], v[face[2]], v[face[3]]);
        let normal = (b - a).cross(c - a);
        let d_origin = -normal.dot(a);
        let d_opposite = normal.dot(opposite - a);
        if d_origin == 0.0 || d_opposite == 0.0 {
            return false;
        }
        let current = d_origin * d_opposite;
        if sign == 0.0 {
            sign = current;
        } else if (current > 0.0) != (sign > 0.0) {
            return false;
        }
    }
    true
}

/// Distance between two support-mapped shapes.
///
/// The result also carries the simplex needed by [`epa_penetration`] when the
/// shapes overlap.
pub fn gjk_distance(a: &dyn Support, b: &dyn Support) -> GjkResult {
    let mut simplex: Vec<Vert> =
        vec![support_pair(a, b, DVec3::new(1.0, 0.0, 0.0))];
    let mut best = simplex[0].w;
    let mut weights: Vec<f64> = vec![1.0];
    let mut overlapping = best.length() <= GJK_EPSILON;

    if !overlapping {
        for _ in 0..GJK_ITERATIONS {
            let dir = -best;
            let w = support_pair(a, b, dir);
            let best_sq = best.dot(best);
            // No progress: the support point cannot get any closer.
            if best_sq - best.dot(w.w) <= GJK_EPSILON * best_sq {
                break;
            }
            if simplex.iter().any(|v| {
                (v.w - w.w).length_squared() <= GJK_EPSILON * GJK_EPSILON
            }) {
                break;
            }
            simplex.push(w);
            let (kept, point, kept_weights) = closest_on_simplex(&simplex);
            simplex = kept;
            best = point;
            weights = kept_weights;
            if best.length() <= GJK_EPSILON {
                overlapping = true;
                break;
            }
            if simplex.len() >= 4 {
                break;
            }
        }
    }

    if overlapping {
        // Grow the simplex into a tetrahedron so EPA has a polytope to expand.
        simplex = expand_to_tetrahedron(simplex, a, b);
        if simplex.len() < 4 {
            return GjkResult {
                distance: 0.0,
                point_a: simplex.first().map_or(DVec3::zero(), |v| v.a),
                point_b: simplex.first().map_or(DVec3::zero(), |v| v.b),
                normal: DVec3::zero(),
                overlapping: true,
                simplex,
            };
        }
    }

    let distance = if overlapping { 0.0 } else { best.length() };
    let mut point_a = DVec3::zero();
    let mut point_b = DVec3::zero();
    for (vert, weight) in simplex.iter().zip(weights.iter()) {
        point_a += vert.a * *weight;
        point_b += vert.b * *weight;
    }
    if weights.is_empty() {
        point_a = simplex.first().map_or(DVec3::zero(), |v| v.a);
        point_b = simplex.first().map_or(DVec3::zero(), |v| v.b);
    }
    let normal = if distance > GJK_EPSILON {
        (-best).try_normalize().unwrap_or_else(DVec3::zero)
    } else {
        DVec3::zero()
    };
    GjkResult {
        distance,
        point_a,
        point_b,
        normal,
        overlapping,
        simplex,
    }
}

/// Grow a degenerate simplex into a tetrahedron.
fn expand_to_tetrahedron(
    simplex: Vec<Vert>,
    a: &dyn Support,
    b: &dyn Support,
) -> Vec<Vert> {
    let mut verts: Vec<Vert> = Vec::with_capacity(4);
    for vert in simplex {
        if verts.iter().all(|v| {
            (v.w - vert.w).length_squared() > GJK_EPSILON * GJK_EPSILON
        }) {
            verts.push(vert);
        }
    }
    let mut attempts = 0;
    while verts.len() < 4 && attempts < 16 {
        attempts += 1;
        // Search direction perpendicular to the affine hull of the current
        // simplex, so the origin (already in the hull) stays in the hull.
        let dir = match verts.len() {
            0 => return verts,
            1 => {
                let w = verts[0].w;
                let axis = if w.x.abs() < 0.5 {
                    DVec3::new(1.0, 0.0, 0.0)
                } else if w.y.abs() < 0.5 {
                    DVec3::new(0.0, 1.0, 0.0)
                } else {
                    DVec3::new(0.0, 0.0, 1.0)
                };
                let denom = w.length_squared().max(1.0e-300);
                axis - w * (axis.dot(w) / denom)
            }
            2 => {
                let edge = verts[1].w - verts[0].w;
                let axis = if edge.x.abs() < 0.5 {
                    DVec3::new(1.0, 0.0, 0.0)
                } else if edge.y.abs() < 0.5 {
                    DVec3::new(0.0, 1.0, 0.0)
                } else {
                    DVec3::new(0.0, 0.0, 1.0)
                };
                edge.cross(axis)
            }
            _ => (verts[1].w - verts[0].w).cross(verts[2].w - verts[0].w),
        };
        let Some(dir) = dir.try_normalize() else {
            continue;
        };
        let candidate = support_pair(a, b, dir);
        if verts.iter().any(|v| {
            (v.w - candidate.w).length_squared() <= GJK_EPSILON * GJK_EPSILON
        }) {
            // Try the opposite direction before giving up.
            let flipped = support_pair(a, b, -dir);
            if verts.iter().any(|v| {
                (v.w - flipped.w).length_squared() <= GJK_EPSILON * GJK_EPSILON
            }) {
                break;
            }
            verts.push(flipped);
        } else {
            verts.push(candidate);
        }
    }
    verts
}

#[derive(Clone, Copy, Debug)]
struct Face {
    indices: [usize; 3],
    normal: DVec3,
    distance: f64,
}

fn make_face(verts: &[Vert], indices: [usize; 3]) -> Option<Face> {
    let (a, b, c) = (
        verts[indices[0]].w,
        verts[indices[1]].w,
        verts[indices[2]].w,
    );
    let normal = (b - a).cross(c - a);
    let normal = normal.try_normalize()?;
    let distance = normal.dot(a);
    Some(Face {
        indices,
        normal,
        distance,
    })
}

/// Penetration depth and normal of two overlapping support-mapped shapes.
///
/// `simplex` must be the simplex returned by [`gjk_distance`] for the same
/// pair. Returns `None` when the polytope is degenerate.
pub fn epa_penetration(
    a: &dyn Support,
    b: &dyn Support,
    simplex: &[Vert],
) -> Option<EpaResult> {
    if simplex.len() < 4 {
        return None;
    }
    let mut verts: Vec<Vert> = simplex.to_vec();
    let mut faces: Vec<Face> = Vec::new();
    // Any interior point works to orient faces; the centroid of the seed
    // tetrahedron stays inside the polytope as it expands. Using the origin
    // fails when the origin lies on a face (shallow contact).
    let interior = verts.iter().fold(DVec3::zero(), |acc, v| acc + v.w)
        / verts.len() as f64;
    let seed = [[0, 1, 2], [0, 1, 3], [0, 2, 3], [1, 2, 3]];
    for indices in seed {
        let mut face = make_face(&verts, indices)?;
        let vertex = verts[face.indices[0]].w;
        if face.normal.dot(vertex - interior) < 0.0 {
            face.normal = -face.normal;
            face.distance = -face.distance;
            face.indices = [indices[0], indices[2], indices[1]];
        }
        faces.push(face);
    }

    let mut result: Option<EpaResult> = None;
    for _ in 0..EPA_ITERATIONS {
        let mut best_index = 0usize;
        for (index, face) in faces.iter().enumerate() {
            if face.distance < faces[best_index].distance {
                best_index = index;
            }
        }
        let best = faces[best_index];
        let candidate = support_pair(a, b, best.normal);
        let support_distance = candidate.w.dot(best.normal);
        if support_distance - best.distance <= 1e-9 || verts.len() > 96 {
            result = Some(finish_epa(&verts, &best));
            break;
        }

        // Remove every face the new point can see and rebuild the horizon.
        let mut horizon: Vec<(usize, usize)> = Vec::new();
        let mut kept: Vec<Face> = Vec::with_capacity(faces.len());
        for face in &faces {
            let visible =
                face.normal.dot(candidate.w - verts[face.indices[0]].w) > 0.0;
            if visible {
                for edge in [
                    (face.indices[0], face.indices[1]),
                    (face.indices[1], face.indices[2]),
                    (face.indices[2], face.indices[0]),
                ] {
                    let reversed = (edge.1, edge.0);
                    if let Some(position) =
                        horizon.iter().position(|e| *e == reversed)
                    {
                        horizon.swap_remove(position);
                    } else {
                        horizon.push(edge);
                    }
                }
            } else {
                kept.push(*face);
            }
        }
        if horizon.is_empty() {
            result = Some(finish_epa(&verts, &best));
            break;
        }
        verts.push(candidate);
        let new_index = verts.len() - 1;
        for (start, end) in horizon {
            let indices = [start, end, new_index];
            if let Some(mut face) = make_face(&verts, indices) {
                // Keep the face pointing away from the interior.
                let vertex = verts[face.indices[0]].w;
                if face.normal.dot(vertex - interior) < 0.0 {
                    face.normal = -face.normal;
                    face.distance = -face.distance;
                    face.indices = [indices[0], indices[2], indices[1]];
                }
                kept.push(face);
            }
        }
        faces = kept;
        if faces.is_empty() {
            break;
        }
    }

    if result.is_none() {
        let mut best_index = 0usize;
        for (index, face) in faces.iter().enumerate() {
            if face.distance < faces[best_index].distance {
                best_index = index;
            }
        }
        if !faces.is_empty() {
            result = Some(finish_epa(&verts, &faces[best_index]));
        }
    }
    result
}

fn finish_epa(verts: &[Vert], face: &Face) -> EpaResult {
    let tri = [
        verts[face.indices[0]].w,
        verts[face.indices[1]].w,
        verts[face.indices[2]].w,
    ];
    let closest =
        crate::contact::geom::closest_point_on_triangle(DVec3::zero(), tri);
    let mut point_a = DVec3::zero();
    let mut point_b = DVec3::zero();
    for index in 0..3 {
        let weight = closest.barycentric[index];
        point_a += verts[face.indices[index]].a * weight;
        point_b += verts[face.indices[index]].b * weight;
    }
    // The polytope is the Minkowski difference `A - B`, so the direction from
    // A towards B is the outward normal of the closest face.
    let normal = face.normal.try_normalize().unwrap_or_else(DVec3::zero);
    EpaResult {
        normal,
        depth: face.distance.max(0.0),
        point_a,
        point_b,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rigid::shape::Shape;

    fn shape_support(shape: &Shape, translation: DVec3) -> ShapeSupport<'_> {
        ShapeSupport {
            shape,
            rotation: DQuat::identity(),
            translation,
        }
    }

    #[test]
    fn distance_between_separated_spheres() {
        let a = Shape::sphere(1.0).unwrap();
        let b = Shape::sphere(1.0).unwrap();
        let sa = shape_support(&a, DVec3::zero());
        let sb = shape_support(&b, DVec3::new(5.0, 0.0, 0.0));
        let result = gjk_distance(&sa, &sb);
        assert!(!result.overlapping);
        assert!((result.distance - 3.0).abs() < 1e-6, "{}", result.distance);
        assert!(result.normal.x > 0.99);
        assert!((result.point_a.x - 1.0).abs() < 1e-6);
        assert!((result.point_b.x - 4.0).abs() < 1e-6);
    }

    #[test]
    fn distance_between_boxes() {
        let a = Shape::box_shape(DVec3::splat(1.0)).unwrap();
        let b = Shape::box_shape(DVec3::splat(1.0)).unwrap();
        let sa = shape_support(&a, DVec3::zero());
        let sb = shape_support(&b, DVec3::new(0.0, 3.0, 0.0));
        let result = gjk_distance(&sa, &sb);
        assert!(!result.overlapping);
        assert!((result.distance - 1.0).abs() < 1e-9);
        assert!(result.normal.y > 0.99);
    }

    #[test]
    fn point_against_box_distance() {
        let shape = Shape::box_shape(DVec3::splat(1.0)).unwrap();
        let support = shape_support(&shape, DVec3::zero());
        let point = PointSupport(DVec3::new(3.0, 0.0, 0.0));
        let result = gjk_distance(&point, &support);
        assert!((result.distance - 2.0).abs() < 1e-9);
        // Normal points from A (the point at x = 3) towards B (the box).
        assert!(result.normal.x < -0.99, "normal {:?}", result.normal);
    }

    #[test]
    fn segment_against_box_distance() {
        let shape = Shape::box_shape(DVec3::splat(1.0)).unwrap();
        let support = shape_support(&shape, DVec3::zero());
        let segment = SegmentSupport {
            a: DVec3::new(3.0, -1.0, 0.0),
            b: DVec3::new(3.0, 1.0, 0.0),
        };
        let result = gjk_distance(&segment, &support);
        assert!((result.distance - 2.0).abs() < 1e-9);
    }

    #[test]
    fn overlapping_spheres_report_penetration() {
        let a = Shape::sphere(1.0).unwrap();
        let b = Shape::sphere(1.0).unwrap();
        let sa = shape_support(&a, DVec3::zero());
        let sb = shape_support(&b, DVec3::new(1.5, 0.0, 0.0));
        let result = gjk_distance(&sa, &sb);
        assert!(result.overlapping);
        assert_eq!(result.distance, 0.0);
        let epa = epa_penetration(&sa, &sb, &result.simplex).expect("epa");
        assert!((epa.depth - 0.5).abs() < 1e-3, "depth {}", epa.depth);
        assert!(epa.normal.x > 0.99);
    }

    #[test]
    fn overlapping_boxes_report_penetration() {
        let a = Shape::box_shape(DVec3::splat(1.0)).unwrap();
        let b = Shape::box_shape(DVec3::splat(1.0)).unwrap();
        let sa = shape_support(&a, DVec3::zero());
        let sb = shape_support(&b, DVec3::new(0.0, 1.5, 0.0));
        let result = gjk_distance(&sa, &sb);
        assert!(result.overlapping);
        let epa = epa_penetration(&sa, &sb, &result.simplex).expect("epa");
        assert!((epa.depth - 0.5).abs() < 1e-6, "depth {}", epa.depth);
        assert!(epa.normal.y > 0.99);
    }

    #[test]
    fn identical_shapes_are_degenerate_but_safe() {
        let a = Shape::sphere(1.0).unwrap();
        let sa = shape_support(&a, DVec3::zero());
        let sb = shape_support(&a, DVec3::zero());
        let result = gjk_distance(&sa, &sb);
        assert!(result.overlapping);
        // EPA may or may not resolve a fully coincident pair; it must not panic.
        let _ = epa_penetration(&sa, &sb, &result.simplex);
    }

    #[test]
    fn epa_rejects_a_degenerate_simplex() {
        let a = Shape::sphere(1.0).unwrap();
        let sa = shape_support(&a, DVec3::zero());
        assert!(epa_penetration(&sa, &sa, &[]).is_none());
        assert!(
            epa_penetration(
                &sa,
                &sa,
                &[Vert::new(DVec3::zero(), DVec3::zero())]
            )
            .is_none()
        );
    }

    #[test]
    fn queries_are_deterministic() {
        let a = Shape::box_shape(DVec3::new(1.0, 2.0, 3.0)).unwrap();
        let b = Shape::cylinder(1.0, 0.5).unwrap();
        let sa = ShapeSupport {
            shape: &a,
            rotation: DQuat::from_axis_angle(DVec3::new(0.3, 1.0, 0.2), 0.7),
            translation: DVec3::new(0.1, 0.2, 0.3),
        };
        let sb = ShapeSupport {
            shape: &b,
            rotation: DQuat::from_axis_angle(DVec3::new(1.0, 0.2, 0.4), 1.1),
            translation: DVec3::new(1.5, 0.5, 0.2),
        };
        let first = gjk_distance(&sa, &sb);
        let second = gjk_distance(&sa, &sb);
        assert_eq!(first.distance, second.distance);
        assert_eq!(first.point_a, second.point_a);
        assert_eq!(first.normal, second.normal);
    }
}
