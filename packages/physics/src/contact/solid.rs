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

//! Convex solids: outward-oriented triangle soups, their mass properties and
//! plane cuts.
//!
//! A [`ConvexSolid`] is the shared geometric currency of the package. The
//! rigid shapes are built from it, fracture cuts it with planes, and the
//! contact kernel uses it for support mapping, ray casts and mass
//! integration.
//!
//! Every routine is total: degenerate input returns `None`, an explicit
//! error, or an empty result instead of panicking.

use crate::contact::{
    ContactError,
    geom::{Aabb, Plane},
    predicates::{Side, Tolerance},
};
use montrs_math::{DMat3, DQuat, DVec3};

/// Largest point count accepted by [`ConvexSolid::from_points`]. The hull
/// builder is a deterministic brute-force search whose cost is `O(n^4)`.
pub const MAX_HULL_POINTS: usize = 64;

/// A convex solid as an indexed triangle soup with outward winding.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ConvexSolid {
    /// Vertex positions.
    pub vertices: Vec<DVec3>,
    /// Triangles, counter-clockwise when seen from outside.
    pub triangles: Vec<[u32; 3]>,
}

impl ConvexSolid {
    /// Build a solid from an explicit triangle soup.
    ///
    /// The winding is normalized so that the enclosed volume is positive,
    /// which makes the solid usable for mass properties and ray casts.
    pub fn from_mesh(
        vertices: Vec<DVec3>,
        triangles: Vec<[u32; 3]>,
    ) -> Result<Self, ContactError> {
        if vertices.iter().any(|v| !v.is_finite()) {
            return Err(ContactError::NonFinite {
                what: "solid vertex",
            });
        }
        let count = vertices.len();
        for tri in &triangles {
            for index in tri {
                if (*index as usize) >= count {
                    return Err(ContactError::IndexOutOfRange {
                        index: *index,
                        count,
                    });
                }
            }
        }
        let mut solid = Self {
            vertices,
            triangles,
        };
        if solid.volume() < 0.0 {
            for tri in &mut solid.triangles {
                tri.swap(1, 2);
            }
        }
        Ok(solid)
    }

    /// Build the convex hull of a point set.
    ///
    /// The search is a deterministic enumeration of point triples: a triple
    /// becomes a support plane when every other point lies on one side of it
    /// within tolerance. Coplanar triples are grouped, and each plane is
    /// triangulated once as a fan, so a face is never covered twice.
    pub fn from_points(points: &[DVec3]) -> Result<Self, ContactError> {
        if points.len() < 4 {
            return Err(ContactError::TooFewPoints);
        }
        if points.len() > MAX_HULL_POINTS {
            return Err(ContactError::TooManyPoints);
        }
        if points.iter().any(|p| !p.is_finite()) {
            return Err(ContactError::NonFinite { what: "hull point" });
        }
        let tol = Tolerance::default();
        let n = points.len();
        let mut vertices: Vec<DVec3> = Vec::with_capacity(n);
        let mut remap: Vec<u32> = Vec::with_capacity(n);
        for point in points {
            match vertices.iter().position(|v| {
                (*v - *point).length_squared() <= tol.absolute.max(1e-18)
            }) {
                Some(index) => remap.push(index as u32),
                None => {
                    vertices.push(*point);
                    remap.push((vertices.len() - 1) as u32);
                }
            }
        }
        if vertices.len() < 4 {
            return Err(ContactError::TooFewPoints);
        }
        let mut triangles = Vec::new();
        // Candidate support planes, grouped so coplanar triples produce a
        // single triangulation of the face instead of every possible split.
        let mut groups: Vec<HullPlane> = Vec::new();
        for i in 0..n {
            for j in (i + 1)..n {
                for k in (j + 1)..n {
                    let (a, b, c) = (points[i], points[j], points[k]);
                    let cross = (b - a).cross(c - a);
                    let scale =
                        (b - a).length_squared().max((c - a).length_squared());
                    if tol.classify(cross.length_squared(), scale * scale)
                        == Side::Zero
                    {
                        continue;
                    }
                    let Some(normal) = cross.try_normalize() else {
                        continue;
                    };
                    let mut max = f64::NEG_INFINITY;
                    let mut min = f64::INFINITY;
                    let mut reach = 0.0_f64;
                    for point in points {
                        let d = normal.dot(*point - a);
                        max = max.max(d);
                        min = min.min(d);
                        reach = reach.max(d.abs());
                    }
                    let limit = tol.absolute + tol.relative * reach;
                    // Orient the plane so its normal points away from the hull.
                    let (outward, offset) = if max <= limit {
                        (normal, normal.dot(a))
                    } else if min >= -limit {
                        (-normal, -normal.dot(a))
                    } else {
                        continue;
                    };
                    let group = match groups.iter_mut().find(|g| {
                        g.normal.dot(outward) > 1.0 - 1e-9
                            && (g.offset - offset).abs() <= limit.max(1e-9)
                    }) {
                        Some(group) => group,
                        None => {
                            groups.push(HullPlane {
                                normal: outward,
                                offset,
                                points: Vec::new(),
                            });
                            groups.last_mut().expect("just pushed")
                        }
                    };
                    for index in [remap[i], remap[j], remap[k]] {
                        if !group.points.contains(&index) {
                            group.points.push(index);
                        }
                    }
                }
            }
        }
        for group in &groups {
            let fan =
                triangulate_planar(&group.points, &vertices, group.normal);
            if fan.is_empty() {
                continue;
            }
            triangles.extend(fan);
        }
        if triangles.is_empty() {
            return Err(ContactError::DegenerateHull);
        }
        let solid = Self {
            vertices,
            triangles,
        };
        let volume = solid.volume();
        if volume.is_nan() || volume <= 0.0 {
            return Err(ContactError::DegenerateHull);
        }
        Ok(solid)
    }

    /// Axis-aligned box centred on the origin.
    pub fn from_box(half_extents: DVec3) -> Result<Self, ContactError> {
        if !half_extents.is_finite()
            || half_extents.x <= 0.0
            || half_extents.y <= 0.0
            || half_extents.z <= 0.0
        {
            return Err(ContactError::NonPositiveExtent {
                what: "box half extents",
            });
        }
        let (x, y, z) = (half_extents.x, half_extents.y, half_extents.z);
        let vertices = vec![
            DVec3::new(-x, -y, -z),
            DVec3::new(x, -y, -z),
            DVec3::new(x, y, -z),
            DVec3::new(-x, y, -z),
            DVec3::new(-x, -y, z),
            DVec3::new(x, -y, z),
            DVec3::new(x, y, z),
            DVec3::new(-x, y, z),
        ];
        let triangles = vec![
            [0, 2, 1],
            [0, 3, 2],
            [4, 5, 6],
            [4, 6, 7],
            [0, 1, 5],
            [0, 5, 4],
            [3, 7, 6],
            [3, 6, 2],
            [1, 2, 6],
            [1, 6, 5],
            [0, 4, 7],
            [0, 7, 3],
        ];
        Self::from_mesh(vertices, triangles)
    }

    /// Bounds of the solid; empty when it has no vertices.
    pub fn bounds(&self) -> Aabb {
        Aabb::from_points(&self.vertices)
    }

    /// Support point in `dir`: the vertex with the largest projection.
    pub fn support(&self, dir: DVec3) -> DVec3 {
        let mut best = DVec3::zero();
        let mut best_dot = f64::NEG_INFINITY;
        for vertex in &self.vertices {
            let d = vertex.dot(dir);
            if d > best_dot {
                best_dot = d;
                best = *vertex;
            }
        }
        best
    }

    /// Copy of the solid rotated and translated.
    pub fn transformed(&self, rotation: DQuat, translation: DVec3) -> Self {
        Self {
            vertices: self
                .vertices
                .iter()
                .map(|v| rotation.rotate(*v) + translation)
                .collect(),
            triangles: self.triangles.clone(),
        }
    }

    /// Triangle `index` as corners, or `None` when out of range.
    pub fn triangle(&self, index: usize) -> Option<[DVec3; 3]> {
        let tri = self.triangles.get(index)?;
        Some([
            *self.vertices.get(tri[0] as usize)?,
            *self.vertices.get(tri[1] as usize)?,
            *self.vertices.get(tri[2] as usize)?,
        ])
    }

    /// Unique outward face normals, ordered deterministically.
    pub fn face_normals(&self) -> Vec<DVec3> {
        let tol = Tolerance::default();
        let mut out: Vec<DVec3> = Vec::new();
        for index in 0..self.triangles.len() {
            let Some(tri) = self.triangle(index) else {
                continue;
            };
            let cross = (tri[1] - tri[0]).cross(tri[2] - tri[0]);
            let Some(normal) = cross.try_normalize() else {
                continue;
            };
            if !out
                .iter()
                .any(|n| (*n - normal).length_squared() <= tol.absolute)
            {
                out.push(normal);
            }
        }
        out
    }

    /// Unique undirected edges as sorted index pairs, ordered
    /// deterministically.
    pub fn edges(&self) -> Vec<(u32, u32)> {
        let mut out: Vec<(u32, u32)> = Vec::new();
        for tri in &self.triangles {
            for corner in 0..3 {
                let a = tri[corner];
                let b = tri[(corner + 1) % 3];
                let edge = (a.min(b), a.max(b));
                if !out.contains(&edge) {
                    out.push(edge);
                }
            }
        }
        out.sort_unstable();
        out
    }

    /// Enclosed volume; zero for a degenerate solid.
    pub fn volume(&self) -> f64 {
        self.integrals().0
    }

    /// Volume-weighted centroid; the origin for a degenerate solid.
    pub fn centroid(&self) -> DVec3 {
        self.integrals().1
    }

    /// Mass properties for a uniform `density`.
    pub fn mass_properties(&self, density: f64) -> Option<MassProperties> {
        MassProperties::from_solid(self, density)
    }

    /// Split the solid by a plane.
    ///
    /// The negative side keeps `signed_distance <= 0`, the positive side the
    /// rest. Both halves are closed with a cap whose winding faces outward.
    /// A plane that misses the solid leaves one side equal to the input.
    pub fn cut(&self, plane: &Plane, tol: &Tolerance) -> Cut {
        let reach = self
            .vertices
            .iter()
            .map(|v| plane.signed_distance(*v).abs())
            .fold(0.0_f64, f64::max);
        let limit = tol.absolute + tol.relative * reach;

        let mut negative: Vec<DVec3> = Vec::new();
        let mut positive: Vec<DVec3> = Vec::new();
        let mut cap_points: Vec<DVec3> = Vec::new();

        for index in 0..self.triangles.len() {
            let Some(tri) = self.triangle(index) else {
                continue;
            };
            clip_triangle(
                tri,
                plane,
                limit,
                &mut negative,
                &mut positive,
                &mut cap_points,
            );
        }

        let negative_solid =
            build_half(&negative, &cap_points, plane, true, tol);
        let positive_solid =
            build_half(&positive, &cap_points, plane, false, tol);
        Cut {
            negative: negative_solid,
            positive: positive_solid,
        }
    }

    /// Ordered polygon of the face whose outward normal is most aligned with
    /// `normal`, in the solid's local frame.
    ///
    /// The polygon is counter-clockwise when seen from outside. Returns
    /// `None` when `normal` cannot be normalized or the solid has no
    /// non-degenerate triangle.
    pub fn face_polygon(
        &self,
        normal: DVec3,
        tol: &Tolerance,
    ) -> Option<Vec<DVec3>> {
        let normal = normal.try_normalize()?;
        // Pick the best aligned triangle normal; ties go to the first one.
        let mut best_dot = f64::NEG_INFINITY;
        let mut best_normal: Option<DVec3> = None;
        let mut best_offset = 0.0;
        for index in 0..self.triangles.len() {
            let tri = self.triangle(index)?;
            let cross = (tri[1] - tri[0]).cross(tri[2] - tri[0]);
            let Some(unit) = cross.try_normalize() else {
                continue;
            };
            let d = unit.dot(normal);
            if d > best_dot {
                best_dot = d;
                best_normal = Some(unit);
                best_offset = unit.dot(tri[0]);
            }
        }
        let face_normal = best_normal?;
        let limit = tol.absolute.max(1e-9) + tol.relative;
        let mut points: Vec<u32> = Vec::new();
        for (index, ids) in self.triangles.iter().enumerate() {
            let tri = self.triangle(index)?;
            let cross = (tri[1] - tri[0]).cross(tri[2] - tri[0]);
            let Some(unit) = cross.try_normalize() else {
                continue;
            };
            if unit.dot(face_normal) < 1.0 - 1e-9 {
                continue;
            }
            if (unit.dot(tri[0]) - best_offset).abs() > limit {
                continue;
            }
            for id in ids {
                if !points.contains(id) {
                    points.push(*id);
                }
            }
        }
        if points.len() < 3 {
            return None;
        }
        let ordered = order_planar(&points, &self.vertices, face_normal);
        if ordered.len() < 3 {
            return None;
        }
        Some(
            ordered
                .into_iter()
                .map(|id| self.vertices[id as usize])
                .collect(),
        )
    }

    /// Volume, centroid and the second-moment matrix about the origin.
    fn integrals(&self) -> (f64, DVec3, DMat3) {
        let mut volume = 0.0;
        let mut centroid = DVec3::zero();
        let mut second =
            DMat3::from_cols(DVec3::zero(), DVec3::zero(), DVec3::zero());
        for index in 0..self.triangles.len() {
            let Some([a, b, c]) = self.triangle(index) else {
                continue;
            };
            let v = a.dot(b.cross(c)) / 6.0;
            if !v.is_finite() {
                continue;
            }
            volume += v;
            centroid += (a + b + c) * (v / 4.0);
            let sum = a + b + c;
            second = add_outer(&second, a, a, v / 20.0);
            second = add_outer(&second, b, b, v / 20.0);
            second = add_outer(&second, c, c, v / 20.0);
            second = add_outer(&second, sum, sum, v / 20.0);
        }
        if volume.abs() <= f64::MIN_POSITIVE || !volume.is_finite() {
            return (0.0, DVec3::zero(), second);
        }
        (volume, centroid / volume, second)
    }
}

/// `matrix + scale * (a (x) b)`, with the outer product applied to columns.
fn add_outer(matrix: &DMat3, a: DVec3, b: DVec3, scale: f64) -> DMat3 {
    let cols = matrix.cols;
    DMat3::from_cols(
        cols[0] + a * (b.x * scale),
        cols[1] + a * (b.y * scale),
        cols[2] + a * (b.z * scale),
    )
}

/// One support plane of a hull under construction.
struct HullPlane {
    /// Outward unit normal.
    normal: DVec3,
    /// Plane offset along the normal.
    offset: f64,
    /// Vertex indices lying on the plane, in discovery order.
    points: Vec<u32>,
}

/// Order the distinct `points` of a planar convex polygon by angle around
/// their centroid, counter-clockwise seen from the side `normal` points to.
///
/// Returns an empty vector when fewer than three distinct points remain.
fn order_planar(points: &[u32], vertices: &[DVec3], normal: DVec3) -> Vec<u32> {
    let mut unique: Vec<u32> = Vec::with_capacity(points.len());
    for index in points {
        if !unique.contains(index) {
            unique.push(*index);
        }
    }
    if unique.len() < 3 {
        return Vec::new();
    }
    let centroid = unique
        .iter()
        .fold(DVec3::zero(), |acc, i| acc + vertices[*i as usize])
        / unique.len() as f64;
    let (t, b) = montrs_math::sampling::orthonormal_basis(normal);
    let mut ordered: Vec<(f64, u32)> = unique
        .iter()
        .map(|index| {
            let d = vertices[*index as usize] - centroid;
            (d.dot(b).atan2(d.dot(t)), *index)
        })
        .collect();
    ordered.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    ordered.into_iter().map(|entry| entry.1).collect()
}

/// Triangulate the planar convex polygon spanned by `points` as a fan.
///
/// The vertices are ordered by angle around their centroid in the plane basis
/// of `normal`, so the winding is counter-clockwise seen from outside. Returns
/// an empty vector when fewer than three distinct points remain.
fn triangulate_planar(
    points: &[u32],
    vertices: &[DVec3],
    normal: DVec3,
) -> Vec<[u32; 3]> {
    let ordered = order_planar(points, vertices, normal);
    if ordered.len() < 3 {
        return Vec::new();
    }

    let mut triangles = Vec::with_capacity(ordered.len() - 2);
    for i in 1..(ordered.len() - 1) {
        triangles.push([ordered[0], ordered[i], ordered[i + 1]]);
    }
    // Guard against a reversed basis: compare the accumulated area-weighted
    // normal of the whole fan against the requested outward direction. Using
    // the sum instead of one triangle keeps degenerate slivers from deciding
    // the orientation.
    let mut total = DVec3::zero();
    for tri in &triangles {
        let (a, b2, c) = (
            vertices[tri[0] as usize],
            vertices[tri[1] as usize],
            vertices[tri[2] as usize],
        );
        total += (b2 - a).cross(c - a);
    }
    if total.dot(normal) < 0.0 {
        for tri in &mut triangles {
            tri.swap(1, 2);
        }
    }
    triangles
}

/// Multiply every entry of a matrix by `scale`.
fn scale_matrix(matrix: &DMat3, scale: f64) -> DMat3 {
    DMat3::from_cols(
        matrix.cols[0] * scale,
        matrix.cols[1] * scale,
        matrix.cols[2] * scale,
    )
}

/// Result of [`ConvexSolid::cut`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cut {
    /// Part of the solid on the negative side of the plane.
    pub negative: Option<ConvexSolid>,
    /// Part of the solid on the positive side of the plane.
    pub positive: Option<ConvexSolid>,
}

/// Clip one triangle against a plane, appending the resulting polygons to
/// `negative` / `positive` and any on-plane point to `cap_points`.
fn clip_triangle(
    tri: [DVec3; 3],
    plane: &Plane,
    limit: f64,
    negative: &mut Vec<DVec3>,
    positive: &mut Vec<DVec3>,
    cap_points: &mut Vec<DVec3>,
) {
    let mut neg: Vec<DVec3> = Vec::with_capacity(4);
    let mut pos: Vec<DVec3> = Vec::with_capacity(4);
    for corner in 0..3 {
        let current = tri[corner];
        let next = tri[(corner + 1) % 3];
        let d_current = plane.signed_distance(current);
        let d_next = plane.signed_distance(next);
        let current_on = d_current.abs() <= limit;
        let next_on = d_next.abs() <= limit;
        if current_on {
            neg.push(current);
            pos.push(current);
            cap_points.push(current);
        } else if d_current < 0.0 {
            neg.push(current);
        } else {
            pos.push(current);
        }
        if !current_on && !next_on && (d_current < 0.0) != (d_next < 0.0) {
            let t = d_current / (d_current - d_next);
            let point = current + (next - current) * t;
            neg.push(point);
            pos.push(point);
            cap_points.push(point);
        }
    }
    if neg.len() >= 3 {
        for i in 1..(neg.len() - 1) {
            negative.extend_from_slice(&[neg[0], neg[i], neg[i + 1]]);
        }
    }
    if pos.len() >= 3 {
        for i in 1..(pos.len() - 1) {
            positive.extend_from_slice(&[pos[0], pos[i], pos[i + 1]]);
        }
    }
}

/// Weld points within `tol`, preserving first-occurrence order.
fn weld(points: &[DVec3], tol: f64) -> (Vec<DVec3>, Vec<u32>) {
    let mut unique: Vec<DVec3> = Vec::with_capacity(points.len());
    let mut map: Vec<u32> = Vec::with_capacity(points.len());
    for point in points {
        let found = unique
            .iter()
            .position(|u| (*u - *point).length_squared() <= tol * tol);
        match found {
            Some(index) => map.push(index as u32),
            None => {
                unique.push(*point);
                map.push((unique.len() - 1) as u32);
            }
        }
    }
    (unique, map)
}

/// Assemble one half of a cut: the clipped side triangles plus, when the
/// plane actually crosses the solid, a cap polygon facing outward.
fn build_half(
    points: &[DVec3],
    cap_points: &[DVec3],
    plane: &Plane,
    negative: bool,
    tol: &Tolerance,
) -> Option<ConvexSolid> {
    if points.len() < 3 {
        return None;
    }
    let weld_tol = tol.absolute.max(1e-9) + tol.relative;
    let (mut vertices, map) = weld(points, weld_tol);
    let mut triangles: Vec<[u32; 3]> = Vec::with_capacity(map.len() / 3);
    for chunk in map.chunks(3) {
        if chunk.len() == 3 {
            triangles.push([chunk[0], chunk[1], chunk[2]]);
        }
    }

    // The cap faces along +normal for the negative half and -normal for the
    // positive half, so both halves keep outward winding.
    let desired = if negative {
        plane.normal
    } else {
        -plane.normal
    };
    let on_plane: Vec<DVec3> = cap_points
        .iter()
        .copied()
        .filter(|p| plane.signed_distance(*p).abs() <= weld_tol)
        .collect();
    let (cap_vertices, _) = weld(&on_plane, weld_tol);
    let cap_indices: Vec<u32> = (0..cap_vertices.len() as u32).collect();
    let cap_triangles =
        triangulate_planar(&cap_indices, &cap_vertices, desired);
    if !cap_triangles.is_empty() {
        let offset = vertices.len() as u32;
        vertices.extend_from_slice(&cap_vertices);
        for tri in cap_triangles {
            triangles.push([tri[0] + offset, tri[1] + offset, tri[2] + offset]);
        }
    }

    let solid = ConvexSolid {
        vertices,
        triangles,
    };
    if solid.volume() <= 0.0 {
        return None;
    }
    Some(solid)
}

/// Mass, centre of mass and inertia tensor of a uniform body.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MassProperties {
    /// Total mass.
    pub mass: f64,
    /// Centre of mass in the body's local frame.
    pub center_of_mass: DVec3,
    /// Inertia tensor about the centre of mass, in the body's local frame.
    pub inertia: DMat3,
}

impl MassProperties {
    /// Integrate the mass properties of a solid with uniform `density`.
    ///
    /// Returns `None` when the solid is degenerate, the density is not
    /// positive, or the result is not finite.
    pub fn from_solid(solid: &ConvexSolid, density: f64) -> Option<Self> {
        if !(density.is_finite() && density > 0.0) {
            return None;
        }
        let (volume, centroid, second) = solid.integrals();
        if volume.is_nan() || volume <= 0.0 {
            return None;
        }
        let trace = second.cols[0].x + second.cols[1].y + second.cols[2].z;
        let origin_inertia = DMat3::from_cols(
            DVec3::new(trace, 0.0, 0.0) - second.cols[0],
            DVec3::new(0.0, trace, 0.0) - second.cols[1],
            DVec3::new(0.0, 0.0, trace) - second.cols[2],
        );
        let c = centroid;
        let c_sq = c.length_squared();
        let shift = DMat3::from_cols(
            DVec3::new(c_sq, 0.0, 0.0)
                - DVec3::new(c.x * c.x, c.y * c.x, c.z * c.x),
            DVec3::new(0.0, c_sq, 0.0)
                - DVec3::new(c.x * c.y, c.y * c.y, c.z * c.y),
            DVec3::new(0.0, 0.0, c_sq)
                - DVec3::new(c.x * c.z, c.y * c.z, c.z * c.z),
        );
        let mut inertia = DMat3::from_cols(
            origin_inertia.cols[0] - shift.cols[0] * volume,
            origin_inertia.cols[1] - shift.cols[1] * volume,
            origin_inertia.cols[2] - shift.cols[2] * volume,
        );
        inertia = scale_matrix(&inertia, density);
        let out = Self {
            mass: volume * density,
            center_of_mass: centroid,
            inertia,
        };
        if out.mass.is_finite()
            && out.inertia.cols.iter().all(|c| c.is_finite())
        {
            Some(out)
        } else {
            None
        }
    }

    /// Mass properties of a box with the given half extents.
    ///
    /// Returns `None` for non-finite or non-positive extents.
    pub fn from_box(half_extents: DVec3, density: f64) -> Option<Self> {
        if !(density.is_finite() && density > 0.0) {
            return None;
        }
        if !half_extents.is_finite()
            || half_extents.x <= 0.0
            || half_extents.y <= 0.0
            || half_extents.z <= 0.0
        {
            return None;
        }
        let e = half_extents * 2.0;
        let mass = e.x * e.y * e.z * density;
        let k = mass / 12.0;
        Some(Self {
            mass,
            center_of_mass: DVec3::zero(),
            inertia: DMat3::from_cols(
                DVec3::new(k * (e.y * e.y + e.z * e.z), 0.0, 0.0),
                DVec3::new(0.0, k * (e.x * e.x + e.z * e.z), 0.0),
                DVec3::new(0.0, 0.0, k * (e.x * e.x + e.y * e.y)),
            ),
        })
    }

    /// Mass properties of a solid sphere.
    pub fn from_sphere(radius: f64, density: f64) -> Option<Self> {
        if !(density.is_finite()
            && density > 0.0
            && radius.is_finite()
            && radius > 0.0)
        {
            return None;
        }
        let mass = 4.0 / 3.0 * std::f64::consts::PI * radius.powi(3) * density;
        let i = 0.4 * mass * radius * radius;
        Some(Self {
            mass,
            center_of_mass: DVec3::zero(),
            inertia: DMat3::from_cols(
                DVec3::new(i, 0.0, 0.0),
                DVec3::new(0.0, i, 0.0),
                DVec3::new(0.0, 0.0, i),
            ),
        })
    }

    /// Mass properties of a cylinder along the local `Y` axis.
    pub fn from_cylinder(
        half_height: f64,
        radius: f64,
        density: f64,
    ) -> Option<Self> {
        if !(density.is_finite()
            && density > 0.0
            && half_height.is_finite()
            && half_height > 0.0
            && radius.is_finite()
            && radius > 0.0)
        {
            return None;
        }
        let height = half_height * 2.0;
        let mass = std::f64::consts::PI * radius * radius * height * density;
        let side = mass * (3.0 * radius * radius + height * height) / 12.0;
        let axial = 0.5 * mass * radius * radius;
        Some(Self {
            mass,
            center_of_mass: DVec3::zero(),
            inertia: DMat3::from_cols(
                DVec3::new(side, 0.0, 0.0),
                DVec3::new(0.0, axial, 0.0),
                DVec3::new(0.0, 0.0, side),
            ),
        })
    }

    /// Mass properties of a capsule along the local `Y` axis.
    ///
    /// A capsule is the Minkowski sum of a cylinder and a sphere, so the
    /// inertia is the sum of the two centred tensors.
    pub fn from_capsule(
        half_height: f64,
        radius: f64,
        density: f64,
    ) -> Option<Self> {
        let cylinder = Self::from_cylinder(half_height, radius, density)?;
        let sphere = Self::from_sphere(radius, density)?;
        Some(Self {
            mass: cylinder.mass + sphere.mass,
            center_of_mass: DVec3::zero(),
            inertia: DMat3::from_cols(
                cylinder.inertia.cols[0] + sphere.inertia.cols[0],
                cylinder.inertia.cols[1] + sphere.inertia.cols[1],
                cylinder.inertia.cols[2] + sphere.inertia.cols[2],
            ),
        })
    }

    /// Rescale the properties so the total mass becomes `mass`.
    pub fn with_mass(mut self, mass: f64) -> Self {
        if self.mass > 0.0 && mass.is_finite() && mass > 0.0 {
            let scale = mass / self.mass;
            self.mass = mass;
            self.inertia = scale_matrix(&self.inertia, scale);
        }
        self
    }

    /// Inverse inertia tensor; `None` when the tensor is singular.
    pub fn inverse_inertia(&self) -> Option<DMat3> {
        self.inertia.try_inverse()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cube() -> ConvexSolid {
        ConvexSolid::from_box(DVec3::splat(1.0)).expect("box")
    }

    #[test]
    fn box_volume_and_centroid() {
        let solid = cube();
        assert!((solid.volume() - 8.0).abs() < 1e-12);
        assert!(solid.centroid().length() < 1e-12);
        assert_eq!(solid.face_normals().len(), 6);
        // Twelve box edges plus one diagonal per face.
        assert_eq!(solid.edges().len(), 18);
    }

    #[test]
    fn box_mass_properties_match_analytic() {
        let solid = cube();
        let props = solid.mass_properties(2.0).expect("props");
        assert!((props.mass - 16.0).abs() < 1e-9);
        // Cube of side 2: I = m/12 * (b^2 + c^2) = 16/12 * 8 = 10.666...
        let expected = 16.0 / 12.0 * 8.0;
        assert!((props.inertia.cols[0].x - expected).abs() < 1e-9);
        assert!((props.inertia.cols[1].y - expected).abs() < 1e-9);
        assert!(props.inertia.cols[0].y.abs() < 1e-9);
        assert!(props.inverse_inertia().is_some());
    }

    #[test]
    fn analytic_shapes_are_consistent() {
        let sphere = MassProperties::from_sphere(2.0, 1.0).unwrap();
        assert!((sphere.mass - 32.0 / 3.0 * std::f64::consts::PI).abs() < 1e-9);
        let cylinder = MassProperties::from_cylinder(1.0, 1.0, 1.0).unwrap();
        assert!((cylinder.mass - 2.0 * std::f64::consts::PI).abs() < 1e-9);
        let capsule = MassProperties::from_capsule(1.0, 1.0, 1.0).unwrap();
        assert!(capsule.mass > cylinder.mass);
        assert!(MassProperties::from_sphere(0.0, 1.0).is_none());
        assert!(MassProperties::from_box(DVec3::splat(-1.0), 1.0).is_none());
        assert!(MassProperties::from_solid(&cube(), 0.0).is_none());
    }

    #[test]
    fn hull_of_a_cube_matches_the_box() {
        let mut points = Vec::new();
        for x in [-1.0, 1.0] {
            for y in [-1.0, 1.0] {
                for z in [-1.0, 1.0] {
                    points.push(DVec3::new(x, y, z));
                }
            }
        }
        let hull = ConvexSolid::from_points(&points).expect("hull");
        assert!((hull.volume() - 8.0).abs() < 1e-9);
        assert!(hull.centroid().length() < 1e-9);
        // One fan per cube face.
        assert_eq!(hull.triangles.len(), 12);
        assert_eq!(hull.face_normals().len(), 6);
    }

    #[test]
    fn hull_rejects_degenerate_input() {
        assert!(matches!(
            ConvexSolid::from_points(&[
                DVec3::zero(),
                DVec3::new(1.0, 0.0, 0.0)
            ]),
            Err(ContactError::TooFewPoints)
        ));
        let coplanar = [
            DVec3::zero(),
            DVec3::new(1.0, 0.0, 0.0),
            DVec3::new(0.0, 1.0, 0.0),
            DVec3::new(1.0, 1.0, 0.0),
        ];
        assert!(matches!(
            ConvexSolid::from_points(&coplanar),
            Err(ContactError::DegenerateHull)
        ));
        assert!(ConvexSolid::from_box(DVec3::zero()).is_err());
        assert!(matches!(
            ConvexSolid::from_mesh(vec![DVec3::zero()], vec![[0, 1, 2]]),
            Err(ContactError::IndexOutOfRange { .. })
        ));
    }

    #[test]
    fn support_point_picks_the_extreme_vertex() {
        let solid = cube();
        let p = solid.support(DVec3::new(1.0, 0.0, 0.0));
        assert!((p.x - 1.0).abs() < 1e-12);
        let q = solid.support(DVec3::new(1.0, 1.0, 1.0));
        assert_eq!(q, DVec3::splat(1.0));
    }

    #[test]
    fn cutting_a_box_in_half_conserves_volume() {
        let solid = cube();
        let tol = Tolerance::default();
        let plane =
            Plane::from_point_normal(DVec3::zero(), DVec3::new(1.0, 0.0, 0.0))
                .unwrap();
        let cut = solid.cut(&plane, &tol);
        let negative = cut.negative.expect("negative half");
        let positive = cut.positive.expect("positive half");
        assert!((negative.volume() - 4.0).abs() < 1e-9);
        assert!((positive.volume() - 4.0).abs() < 1e-9);
        assert!((negative.centroid().x + 0.5).abs() < 1e-9);
        assert!((positive.centroid().x - 0.5).abs() < 1e-9);
        assert!(
            (negative.volume() + positive.volume() - solid.volume()).abs()
                < 1e-9
        );
    }

    #[test]
    fn cut_that_misses_keeps_the_whole_solid() {
        let solid = cube();
        let tol = Tolerance::default();
        // The whole cube lies on the negative side of this plane.
        let plane = Plane::from_point_normal(
            DVec3::new(10.0, 0.0, 0.0),
            DVec3::new(1.0, 0.0, 0.0),
        )
        .unwrap();
        let cut = solid.cut(&plane, &tol);
        assert!(cut.negative.is_some());
        assert!(cut.positive.is_none());
        let whole = cut.negative.expect("whole solid");
        assert!((whole.volume() - solid.volume()).abs() < 1e-9);
    }

    #[test]
    fn repeated_cuts_stay_closed() {
        let solid = cube();
        let tol = Tolerance::default();
        let plane_a =
            Plane::from_point_normal(DVec3::zero(), DVec3::new(0.3, 1.0, 0.2))
                .unwrap();
        let first = solid.cut(&plane_a, &tol);
        let mut pieces = Vec::new();
        for half in [first.negative, first.positive].into_iter().flatten() {
            let plane_b = Plane::from_point_normal(
                DVec3::zero(),
                DVec3::new(-1.0, 0.2, 0.5),
            )
            .unwrap();
            let second = half.cut(&plane_b, &tol);
            pieces.extend(
                [second.negative, second.positive].into_iter().flatten(),
            );
        }
        assert_eq!(pieces.len(), 4);
        let total: f64 = pieces.iter().map(|p| p.volume()).sum();
        assert!((total - solid.volume()).abs() < 1e-6);
        for piece in &pieces {
            assert!(piece.volume() > 0.0);
            assert!(piece.mass_properties(1.0).is_some());
        }
    }

    #[test]
    fn degenerate_solid_has_zero_volume() {
        let solid = ConvexSolid {
            vertices: vec![DVec3::zero(), DVec3::new(1.0, 0.0, 0.0)],
            triangles: vec![[0, 1, 0]],
        };
        assert_eq!(solid.volume(), 0.0);
        assert!(solid.mass_properties(1.0).is_none());
        assert!(solid.triangle(0).is_some());
        assert!(solid.triangle(5).is_none());
    }
}
