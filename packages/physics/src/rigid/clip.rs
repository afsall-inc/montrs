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

//! Polyhedral narrowphase helpers: box/box SAT and reference-face clipping.
//!
//! Both routines work on world-space polygons obtained from the polyhedral
//! form of a shape (see [`Shape::to_solid`]), so they cover boxes, convex
//! hulls and the prism approximation of a cylinder.
//!
//! Conventions: the returned normal always points from body A towards body B,
//! and depths are positive when the shapes overlap.

use crate::{
    contact::{manifold::clip_polygon, predicates::Tolerance},
    rigid::{body::RigidBody, shape::Shape},
};
use montrs_math::DVec3;

/// Penetration below which an axis is considered separating.
pub const SAT_SLOP: f64 = 1e-9;

/// Separating-axis test for two boxes.
///
/// Returns the axis of minimum penetration (unit, pointing from A to B) and
/// the matching depth, or `None` when the boxes are separated.
pub fn sat_box_box(a: &RigidBody, b: &RigidBody) -> Option<(DVec3, f64)> {
    let (Shape::Box { half_extents: ha }, Shape::Box { half_extents: hb }) =
        (&a.shape, &b.shape)
    else {
        return None;
    };
    let ra = a.rotation_matrix();
    let rb = b.rotation_matrix();
    let axes_a = ra.cols;
    let axes_b = rb.cols;
    let t = b.world_com() - a.world_com();

    let mut best_axis = DVec3::zero();
    let mut best_depth = f64::INFINITY;

    let mut consider = |axis: DVec3, bias: f64| -> bool {
        let Some(axis) = axis.try_normalize() else {
            return true;
        };
        let mut extent_a = 0.0;
        for (index, axis_a) in axes_a.iter().enumerate() {
            extent_a += ha.to_array()[index] * axis_a.dot(axis).abs();
        }
        let mut extent_b = 0.0;
        for (index, axis_b) in axes_b.iter().enumerate() {
            extent_b += hb.to_array()[index] * axis_b.dot(axis).abs();
        }
        let distance = t.dot(axis);
        let depth = extent_a + extent_b - distance.abs();
        if depth < -SAT_SLOP {
            return false;
        }
        // Face axes are preferred over edge-edge axes so a resting box does
        // not pick a degenerate diagonal normal.
        if depth + bias < best_depth {
            best_depth = depth;
            best_axis = if distance >= 0.0 { axis } else { -axis };
        }
        true
    };

    for axis in axes_a {
        if !consider(axis, 0.0) {
            return None;
        }
    }
    for axis in axes_b {
        if !consider(axis, 0.0) {
            return None;
        }
    }
    for axis_a in axes_a {
        for axis_b in axes_b {
            let cross = axis_a.cross(axis_b);
            if cross.length_squared() <= 1e-12 {
                continue;
            }
            if !consider(cross, 1e-6) {
                return None;
            }
        }
    }

    let normal = best_axis.try_normalize()?;
    Some((normal, best_depth.max(0.0)))
}

/// Contact points obtained by clipping the incident face against the
/// reference face.
///
/// `ref_normal` is the outward normal of the reference face in world space
/// and `inc_normal` the outward normal of the incident face. The returned
/// pairs are `(position, depth)` with a positive depth meaning the incident
/// point lies below the reference face.
pub fn face_clip_points(
    reference: &RigidBody,
    ref_normal: DVec3,
    incident: &RigidBody,
    inc_normal: DVec3,
    tol: &Tolerance,
) -> Vec<(DVec3, f64)> {
    let Some(ref_solid) = reference.shape.to_solid() else {
        return Vec::new();
    };
    let Some(inc_solid) = incident.shape.to_solid() else {
        return Vec::new();
    };
    let inverse_ref = reference.rotation.conjugate();
    let inverse_inc = incident.rotation.conjugate();
    let Some(ref_polygon_local) =
        ref_solid.face_polygon(inverse_ref.rotate(ref_normal), tol)
    else {
        return Vec::new();
    };
    let Some(inc_polygon_local) =
        inc_solid.face_polygon(inverse_inc.rotate(inc_normal), tol)
    else {
        return Vec::new();
    };
    let ref_polygon: Vec<DVec3> = ref_polygon_local
        .into_iter()
        .map(|p| reference.position + reference.rotation.rotate(p))
        .collect();
    let mut polygon: Vec<DVec3> = inc_polygon_local
        .into_iter()
        .map(|p| incident.position + incident.rotation.rotate(p))
        .collect();
    if ref_polygon.len() < 3 || polygon.len() < 3 {
        return Vec::new();
    }

    let normal = match ref_normal.try_normalize() {
        Some(normal) => normal,
        None => return Vec::new(),
    };
    for index in 0..ref_polygon.len() {
        let start = ref_polygon[index];
        let end = ref_polygon[(index + 1) % ref_polygon.len()];
        let edge = end - start;
        let side = edge.cross(normal);
        polygon = clip_polygon(&polygon, start, side);
        if polygon.len() < 3 {
            return Vec::new();
        }
    }

    let plane_point = ref_polygon[0];
    let mut out = Vec::with_capacity(polygon.len());
    for point in polygon {
        let depth = normal.dot(plane_point - point);
        if depth >= -tol.absolute.max(1e-9) {
            out.push((point, depth.max(0.0)));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rigid::{body::BodyKind, shape::Shape};
    use montrs_math::DQuat;

    fn box_body(half: f64, position: DVec3, rotation: DQuat) -> RigidBody {
        RigidBody::new(
            Shape::box_shape(DVec3::splat(half)).unwrap(),
            BodyKind::Dynamic,
            1.0,
        )
        .unwrap()
        .with_pose(position, rotation)
    }

    #[test]
    fn sat_reports_separation_and_penetration() {
        let a = box_body(1.0, DVec3::zero(), DQuat::identity());
        let far = box_body(1.0, DVec3::new(0.0, 5.0, 0.0), DQuat::identity());
        assert!(sat_box_box(&a, &far).is_none());

        let near = box_body(1.0, DVec3::new(0.0, 1.5, 0.0), DQuat::identity());
        let (normal, depth) = sat_box_box(&a, &near).expect("overlap");
        assert!(normal.y > 0.99);
        assert!((depth - 0.5).abs() < 1e-9);
    }

    #[test]
    fn sat_prefers_face_axes() {
        let a = box_body(1.0, DVec3::zero(), DQuat::identity());
        let rotated = box_body(
            1.0,
            DVec3::new(0.0, 1.9, 0.0),
            DQuat::from_axis_angle(DVec3::new(1.0, 0.0, 0.0), 0.2),
        );
        let (normal, _) = sat_box_box(&a, &rotated).expect("overlap");
        // The world Y axis of box A must win over the tilted axes.
        assert!(normal.y.abs() > 0.99);
    }

    #[test]
    fn sat_rejects_non_box_shapes() {
        let sphere =
            RigidBody::new(Shape::sphere(1.0).unwrap(), BodyKind::Dynamic, 1.0)
                .unwrap();
        let a = box_body(1.0, DVec3::zero(), DQuat::identity());
        assert!(sat_box_box(&a, &sphere).is_none());
    }

    #[test]
    fn clipping_produces_a_face_manifold() {
        let tol = Tolerance::default();
        let a = box_body(1.0, DVec3::zero(), DQuat::identity());
        let b = box_body(1.0, DVec3::new(0.0, 1.9, 0.0), DQuat::identity());
        let points = face_clip_points(
            &a,
            DVec3::new(0.0, 1.0, 0.0),
            &b,
            DVec3::new(0.0, -1.0, 0.0),
            &tol,
        );
        assert_eq!(points.len(), 4, "{points:?}");
        for (position, depth) in &points {
            assert!((*depth - 0.1).abs() < 1e-9);
            assert!((position.y - 0.9).abs() < 1e-9);
        }
    }

    #[test]
    fn clipping_a_miss_returns_nothing() {
        let tol = Tolerance::default();
        let a = box_body(1.0, DVec3::zero(), DQuat::identity());
        let b = box_body(1.0, DVec3::new(10.0, 1.9, 0.0), DQuat::identity());
        assert!(
            face_clip_points(
                &a,
                DVec3::new(0.0, 1.0, 0.0),
                &b,
                DVec3::new(0.0, -1.0, 0.0),
                &tol
            )
            .is_empty()
        );
    }

    #[test]
    fn clipping_is_deterministic() {
        let tol = Tolerance::default();
        let a = box_body(1.0, DVec3::zero(), DQuat::identity());
        let b = box_body(1.0, DVec3::new(0.3, 1.8, -0.2), DQuat::identity());
        let first = face_clip_points(
            &a,
            DVec3::new(0.0, 1.0, 0.0),
            &b,
            DVec3::new(0.0, -1.0, 0.0),
            &tol,
        );
        let second = face_clip_points(
            &a,
            DVec3::new(0.0, 1.0, 0.0),
            &b,
            DVec3::new(0.0, -1.0, 0.0),
            &tol,
        );
        assert_eq!(first, second);
    }
}
