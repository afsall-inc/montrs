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

//! Small geometric helpers shared by the fracture families.
//!
//! Everything here is a pure function of its inputs: no clocks, no
//! randomness, no hash maps. Degenerate input yields `None` or an empty
//! result instead of panicking.

use super::error::FractureError;
use crate::contact::{geom::Plane, predicates::Tolerance, solid::ConvexSolid};
use montrs_math::DVec3;

/// Largest number of pieces any routine in this module will build.
///
/// The budget keeps the cost of a single call bounded and predictable; every
/// routine that could exceed it returns [`FractureError::TooManyPieces`]
/// instead of silently truncating.
pub const MAX_PIECES: usize = 512;

/// Largest number of seeds the Voronoi families accept.
///
/// Voronoi clipping is `O(seeds^2)` plane cuts, so the seed count is bounded.
pub const MAX_SEEDS: usize = 48;

/// Validate that `value` is finite and strictly positive.
pub fn require_positive(
    value: f64,
    what: &'static str,
) -> Result<f64, FractureError> {
    if !value.is_finite() {
        return Err(FractureError::NonFinite { what });
    }
    if value <= 0.0 {
        return Err(FractureError::NonPositive { what });
    }
    Ok(value)
}

/// Validate that `value` is finite and non-negative.
pub fn require_non_negative(
    value: f64,
    what: &'static str,
) -> Result<f64, FractureError> {
    if !value.is_finite() {
        return Err(FractureError::NonFinite { what });
    }
    if value < 0.0 {
        return Err(FractureError::OutOfRange {
            what,
            value,
            min: 0.0,
            max: f64::INFINITY,
        });
    }
    Ok(value)
}

/// Validate that `value` is finite and inside `[min, max]`.
pub fn require_in_range(
    value: f64,
    what: &'static str,
    min: f64,
    max: f64,
) -> Result<f64, FractureError> {
    if !value.is_finite() {
        return Err(FractureError::NonFinite { what });
    }
    if value < min || value > max {
        return Err(FractureError::OutOfRange {
            what,
            value,
            min,
            max,
        });
    }
    Ok(value)
}

/// Validate that every component of `value` is finite.
pub fn require_finite(
    value: DVec3,
    what: &'static str,
) -> Result<DVec3, FractureError> {
    if !value.is_finite() {
        return Err(FractureError::NonFinite { what });
    }
    Ok(value)
}

/// Normalize `dir`, reporting a zero-length or non-finite direction.
pub fn require_direction(
    dir: DVec3,
    what: &'static str,
) -> Result<DVec3, FractureError> {
    if !dir.is_finite() {
        return Err(FractureError::NonFinite { what });
    }
    dir.try_normalize()
        .ok_or(FractureError::ZeroDirection { what })
}

/// Keep the part of `solid` on the negative side of `plane`
/// (`signed_distance <= 0`).
pub fn clip_negative(
    solid: &ConvexSolid,
    plane: &Plane,
    tol: &Tolerance,
) -> Option<ConvexSolid> {
    solid.cut(plane, tol).negative
}

/// Keep the part of `solid` on the positive side of `plane`
/// (`signed_distance > 0`).
pub fn clip_positive(
    solid: &ConvexSolid,
    plane: &Plane,
    tol: &Tolerance,
) -> Option<ConvexSolid> {
    solid.cut(plane, tol).positive
}

/// Keep the part of `solid` between two parallel planes.
///
/// `low` and `high` must have the same (or opposite) normal; the slab is the
/// intersection of the negative side of `high` with the positive side of
/// `low`.
pub fn clip_slab(
    solid: &ConvexSolid,
    low: &Plane,
    high: &Plane,
    tol: &Tolerance,
) -> Option<ConvexSolid> {
    let above = clip_positive(solid, low, tol)?;
    clip_negative(&above, high, tol)
}

/// Clip a convex polygon against a plane, keeping the side where the signed
/// distance is not positive.
///
/// The polygon is treated as a closed loop; the result keeps the input order
/// and drops repeated vertices. Returns an empty vector when nothing survives.
pub fn clip_polygon(polygon: &[DVec3], plane: &Plane) -> Vec<DVec3> {
    let mut out: Vec<DVec3> = Vec::with_capacity(polygon.len() + 1);
    let count = polygon.len();
    for index in 0..count {
        let current = polygon[index];
        let next = polygon[(index + 1) % count];
        let d_current = plane.signed_distance(current);
        let d_next = plane.signed_distance(next);
        if d_current <= 0.0 {
            out.push(current);
        }
        if (d_current < 0.0 && d_next > 0.0)
            || (d_current > 0.0 && d_next < 0.0)
        {
            let t = d_current / (d_current - d_next);
            out.push(current + (next - current) * t);
        }
    }
    dedup_points(&mut out);
    out
}

/// Drop consecutive duplicates (including the wrap-around pair) from `points`.
fn dedup_points(points: &mut Vec<DVec3>) {
    let mut index = 0;
    while index < points.len() {
        let next = (index + 1) % points.len();
        if (points[index] - points[next]).length_squared() <= 1e-24 {
            points.remove(next);
            if points.is_empty() {
                return;
            }
            if index >= points.len() {
                index = 0;
            }
            continue;
        }
        index += 1;
    }
}

/// Area of a planar convex polygon, together with its right-hand-rule normal.
///
/// Returns `(0.0, DVec3::zero())` for fewer than three points or a
/// degenerate polygon.
pub fn polygon_area(polygon: &[DVec3]) -> (f64, DVec3) {
    if polygon.len() < 3 {
        return (0.0, DVec3::zero());
    }
    let origin = polygon[0];
    let mut sum = DVec3::zero();
    for index in 1..(polygon.len() - 1) {
        sum += (polygon[index] - origin).cross(polygon[index + 1] - origin);
    }
    let area = 0.5 * sum.length();
    if !area.is_finite() {
        return (0.0, DVec3::zero());
    }
    let normal = sum.try_normalize().unwrap_or_else(DVec3::zero);
    (area, normal)
}

/// Extrude a planar convex polygon into a closed prism solid.
///
/// The prism spans `polygon - normal * half_thickness` to
/// `polygon + normal * half_thickness`. `normal` must be a unit vector; the
/// polygon is re-ordered when needed so every face winds outward. Returns
/// `None` for a degenerate polygon, a non-finite thickness, or a prism that
/// encloses no volume.
pub fn prism_from_polygon(
    polygon: &[DVec3],
    normal: DVec3,
    half_thickness: f64,
) -> Option<ConvexSolid> {
    if polygon.len() < 3 || !half_thickness.is_finite() || half_thickness <= 0.0
    {
        return None;
    }
    if !normal.is_finite() {
        return None;
    }
    let normal = normal.try_normalize()?;
    let (area, polygon_normal) = polygon_area(polygon);
    if area.is_nan() || area <= 0.0 {
        return None;
    }
    // Order the loop counter-clockwise when seen from +normal so that the
    // side quads below face outward.
    let ordered: Vec<DVec3> = if polygon_normal.dot(normal) < 0.0 {
        polygon.iter().rev().copied().collect()
    } else {
        polygon.to_vec()
    };
    let offset = normal * half_thickness;
    let count = ordered.len();
    let mut vertices: Vec<DVec3> = Vec::with_capacity(count * 2);
    for point in &ordered {
        vertices.push(*point - offset);
    }
    for point in &ordered {
        vertices.push(*point + offset);
    }
    let top = count as u32;
    let mut triangles: Vec<[u32; 3]> = Vec::with_capacity(count * 4);
    // Bottom face (outward = -normal) and top face (outward = +normal).
    for index in 1..(count - 1) {
        triangles.push([0, (index + 1) as u32, index as u32]);
        triangles.push([top, top + index as u32, top + (index + 1) as u32]);
    }
    // Side quads: for a counter-clockwise loop the outward normal of an edge
    // `e` is `e x normal`.
    for index in 0..count {
        let a = index as u32;
        let b = ((index + 1) % count) as u32;
        triangles.push([a, b, top + b]);
        triangles.push([a, top + b, top + a]);
    }
    let solid = ConvexSolid::from_mesh(vertices, triangles).ok()?;
    let volume = solid.volume();
    if volume.is_nan() || volume <= 0.0 {
        return None;
    }
    Some(solid)
}

/// `true` when `point` lies inside or on the boundary of the convex `solid`.
///
/// A triangle whose normal is degenerate within `tol` is skipped. The test is
/// conservative: a point within `limit` of a face counts as inside.
pub fn point_in_convex(
    solid: &ConvexSolid,
    point: DVec3,
    tol: &Tolerance,
) -> bool {
    if !point.is_finite() {
        return false;
    }
    let reach = solid
        .vertices
        .iter()
        .map(|v| (*v - point).length_squared())
        .fold(0.0_f64, f64::max)
        .sqrt();
    let limit = tol.absolute + tol.relative * reach;
    for index in 0..solid.triangles.len() {
        let Some(tri) = solid.triangle(index) else {
            continue;
        };
        let cross = (tri[1] - tri[0]).cross(tri[2] - tri[0]);
        let Some(normal) = cross.try_normalize() else {
            continue;
        };
        if normal.dot(point - tri[0]) > limit {
            return false;
        }
    }
    true
}

/// Smallest and largest projection of the solid's vertices on `axis`.
///
/// Returns `None` when the solid has no vertices or `axis` is not finite.
pub fn projection_range(
    solid: &ConvexSolid,
    axis: DVec3,
) -> Option<(f64, f64)> {
    if !axis.is_finite() || solid.vertices.is_empty() {
        return None;
    }
    let mut low = f64::INFINITY;
    let mut high = f64::NEG_INFINITY;
    for vertex in &solid.vertices {
        let d = vertex.dot(axis);
        low = low.min(d);
        high = high.max(d);
    }
    if !low.is_finite() || !high.is_finite() {
        return None;
    }
    Some((low, high))
}

/// Radius of the sphere with the same volume as `volume`.
///
/// Returns `0.0` for a non-positive or non-finite volume.
pub fn equivalent_radius(volume: f64) -> f64 {
    if !(volume.is_finite() && volume > 0.0) {
        return 0.0;
    }
    (3.0 * volume / (4.0 * std::f64::consts::PI)).cbrt()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cube() -> ConvexSolid {
        ConvexSolid::from_box(DVec3::splat(1.0)).expect("box")
    }

    #[test]
    fn validators_reject_degenerate_values() {
        assert!(require_positive(1.0, "x").is_ok());
        assert!(matches!(
            require_positive(0.0, "x"),
            Err(FractureError::NonPositive { .. })
        ));
        assert!(matches!(
            require_positive(f64::NAN, "x"),
            Err(FractureError::NonFinite { .. })
        ));
        assert!(require_non_negative(0.0, "x").is_ok());
        assert!(require_non_negative(-1.0, "x").is_err());
        assert!(require_in_range(0.5, "x", 0.0, 1.0).is_ok());
        assert!(require_in_range(1.5, "x", 0.0, 1.0).is_err());
        assert!(require_finite(DVec3::zero(), "x").is_ok());
        assert!(require_finite(DVec3::new(f64::NAN, 0.0, 0.0), "x").is_err());
        assert!(require_direction(DVec3::new(0.0, 2.0, 0.0), "d").is_ok());
        assert!(matches!(
            require_direction(DVec3::zero(), "d"),
            Err(FractureError::ZeroDirection { .. })
        ));
    }

    #[test]
    fn clipping_helpers_partition_the_cube() {
        let tol = Tolerance::default();
        let solid = cube();
        let plane =
            Plane::from_point_normal(DVec3::zero(), DVec3::new(1.0, 0.0, 0.0))
                .unwrap();
        let negative = clip_negative(&solid, &plane, &tol).expect("negative");
        let positive = clip_positive(&solid, &plane, &tol).expect("positive");
        assert!((negative.volume() + positive.volume() - 8.0).abs() < 1e-9);
        // The slab between x = -0.5 and x = 0.5 has volume 4.
        let low = Plane::from_point_normal(
            DVec3::new(-0.5, 0.0, 0.0),
            DVec3::new(1.0, 0.0, 0.0),
        )
        .unwrap();
        let high = Plane::from_point_normal(
            DVec3::new(0.5, 0.0, 0.0),
            DVec3::new(1.0, 0.0, 0.0),
        )
        .unwrap();
        let slab = clip_slab(&solid, &low, &high, &tol).expect("slab");
        assert!((slab.volume() - 4.0).abs() < 1e-9);
    }

    #[test]
    fn polygon_clipping_keeps_the_negative_side() {
        let square = vec![
            DVec3::new(-1.0, -1.0, 0.0),
            DVec3::new(1.0, -1.0, 0.0),
            DVec3::new(1.0, 1.0, 0.0),
            DVec3::new(-1.0, 1.0, 0.0),
        ];
        let plane =
            Plane::from_point_normal(DVec3::zero(), DVec3::new(1.0, 0.0, 0.0))
                .unwrap();
        let half = clip_polygon(&square, &plane);
        assert_eq!(half.len(), 4);
        let (area, normal) = polygon_area(&half);
        assert!((area - 2.0).abs() < 1e-12);
        assert!((normal.z.abs() - 1.0).abs() < 1e-12);
        // A plane that misses keeps the whole polygon.
        let far = Plane::from_point_normal(
            DVec3::new(5.0, 0.0, 0.0),
            DVec3::new(1.0, 0.0, 0.0),
        )
        .unwrap();
        assert_eq!(clip_polygon(&square, &far).len(), 4);
        // A plane that removes everything leaves nothing.
        let behind = Plane::from_point_normal(
            DVec3::new(-5.0, 0.0, 0.0),
            DVec3::new(1.0, 0.0, 0.0),
        )
        .unwrap();
        assert!(clip_polygon(&square, &behind).is_empty());
    }

    #[test]
    fn polygon_area_handles_degenerate_input() {
        assert_eq!(polygon_area(&[]).0, 0.0);
        assert_eq!(polygon_area(&[DVec3::zero(), DVec3::zero()]).0, 0.0);
        let collinear = [
            DVec3::zero(),
            DVec3::new(1.0, 0.0, 0.0),
            DVec3::new(2.0, 0.0, 0.0),
        ];
        assert_eq!(polygon_area(&collinear).0, 0.0);
    }

    #[test]
    fn prism_winds_outward_and_matches_the_expected_volume() {
        let square = vec![
            DVec3::new(-1.0, -1.0, 0.0),
            DVec3::new(1.0, -1.0, 0.0),
            DVec3::new(1.0, 1.0, 0.0),
            DVec3::new(-1.0, 1.0, 0.0),
        ];
        let up = DVec3::new(0.0, 0.0, 1.0);
        let prism = prism_from_polygon(&square, up, 0.5).expect("prism");
        assert!((prism.volume() - 4.0).abs() < 1e-9);
        assert!(prism.mass_properties(1.0).is_some());
        // Reversed input order and a reversed normal both still wind outward.
        let reversed: Vec<DVec3> = square.iter().rev().copied().collect();
        let flipped = prism_from_polygon(&reversed, -up, 0.5).expect("prism");
        assert!((flipped.volume() - 4.0).abs() < 1e-9);
        // Degenerate input.
        assert!(prism_from_polygon(&square, up, 0.0).is_none());
        assert!(prism_from_polygon(&[], up, 0.5).is_none());
        assert!(prism_from_polygon(&square, DVec3::zero(), 0.5).is_none());
    }

    #[test]
    fn point_in_convex_classifies_the_cube() {
        let tol = Tolerance::default();
        let solid = cube();
        assert!(point_in_convex(&solid, DVec3::zero(), &tol));
        assert!(point_in_convex(&solid, DVec3::splat(0.99), &tol));
        assert!(!point_in_convex(&solid, DVec3::new(1.5, 0.0, 0.0), &tol));
        assert!(!point_in_convex(
            &solid,
            DVec3::new(f64::NAN, 0.0, 0.0),
            &tol
        ));
    }

    #[test]
    fn projection_and_equivalent_radius() {
        let solid = cube();
        let (low, high) =
            projection_range(&solid, DVec3::new(1.0, 0.0, 0.0)).unwrap();
        assert_eq!((low, high), (-1.0, 1.0));
        assert!(
            projection_range(
                &ConvexSolid::default(),
                DVec3::new(1.0, 0.0, 0.0)
            )
            .is_none()
        );
        let r = equivalent_radius(4.0 / 3.0 * std::f64::consts::PI);
        assert!((r - 1.0).abs() < 1e-12);
        assert_eq!(equivalent_radius(0.0), 0.0);
        assert_eq!(equivalent_radius(f64::NAN), 0.0);
    }
}
