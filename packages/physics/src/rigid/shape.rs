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

//! Collision shapes: support mapping, bounds, mass properties and ray casts.
//!
//! A [`Shape`] is a pure value object. Every query takes the body pose
//! explicitly, so shapes never cache world-space data and never need to be
//! rebuilt when a body moves.
//!
//! Conventions: the capsule and the cylinder are aligned with the local `Y`
//! axis; `half_height` is half the length of the cylindrical part.
//!
//! Degenerate input (non-finite or non-positive extents) is rejected by the
//! constructors, and every query returns `Option`/`Result` instead of
//! panicking.

use crate::{
    contact::{
        ContactError, TriMesh,
        geom::Aabb,
        predicates::{Tolerance, ray_triangle},
        solid::{ConvexSolid, MassProperties},
    },
    core::{CheckpointError, CheckpointReader, CheckpointWriter},
    rigid::RigidError,
};
use montrs_math::{DQuat, DVec3};

/// Number of segments used when a cylinder is turned into a polytope.
pub const CYLINDER_SEGMENTS: usize = 16;

/// A ray hit against a shape, in world space.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShapeHit {
    /// Parameter along the ray direction.
    pub t: f64,
    /// Hit position in world space.
    pub point: DVec3,
    /// Outward surface normal in world space.
    pub normal: DVec3,
}

/// A collision shape.
#[derive(Clone, Debug, PartialEq)]
pub enum Shape {
    /// Axis-aligned box in the body frame, given by its half extents.
    Box {
        /// Half extents; every component must be positive.
        half_extents: DVec3,
    },
    /// Sphere centred on the body origin.
    Sphere {
        /// Radius; must be positive.
        radius: f64,
    },
    /// Capsule along the local `Y` axis.
    Capsule {
        /// Half length of the cylindrical part.
        half_height: f64,
        /// Radius of the caps.
        radius: f64,
    },
    /// Cylinder along the local `Y` axis.
    Cylinder {
        /// Half height along `Y`.
        half_height: f64,
        /// Radius.
        radius: f64,
    },
    /// Arbitrary convex solid with outward winding.
    Convex(ConvexSolid),
    /// Triangle mesh; treated as a triangle soup by the narrowphase.
    Mesh(TriMesh),
}

fn positive(value: f64, what: &'static str) -> Result<f64, RigidError> {
    if value.is_finite() && value > 0.0 {
        Ok(value)
    } else {
        Err(RigidError::InvalidShape { what })
    }
}

impl Shape {
    /// Box with the given half extents.
    pub fn box_shape(half_extents: DVec3) -> Result<Self, RigidError> {
        if !half_extents.is_finite()
            || half_extents.x <= 0.0
            || half_extents.y <= 0.0
            || half_extents.z <= 0.0
        {
            return Err(RigidError::InvalidShape {
                what: "box half extents",
            });
        }
        Ok(Self::Box { half_extents })
    }

    /// Sphere of the given radius.
    pub fn sphere(radius: f64) -> Result<Self, RigidError> {
        Ok(Self::Sphere {
            radius: positive(radius, "sphere radius")?,
        })
    }

    /// Capsule along local `Y`.
    pub fn capsule(half_height: f64, radius: f64) -> Result<Self, RigidError> {
        Ok(Self::Capsule {
            half_height: positive(half_height, "capsule half height")?,
            radius: positive(radius, "capsule radius")?,
        })
    }

    /// Cylinder along local `Y`.
    pub fn cylinder(half_height: f64, radius: f64) -> Result<Self, RigidError> {
        Ok(Self::Cylinder {
            half_height: positive(half_height, "cylinder half height")?,
            radius: positive(radius, "cylinder radius")?,
        })
    }

    /// Convex solid.
    pub fn convex(solid: ConvexSolid) -> Result<Self, RigidError> {
        let volume = solid.volume();
        if volume.is_nan() || volume <= 0.0 {
            return Err(RigidError::InvalidShape {
                what: "convex solid volume",
            });
        }
        Ok(Self::Convex(solid))
    }

    /// Triangle mesh.
    pub fn mesh(mesh: TriMesh) -> Result<Self, RigidError> {
        if mesh.triangle_count() == 0 {
            return Err(RigidError::InvalidShape {
                what: "empty triangle mesh",
            });
        }
        Ok(Self::Mesh(mesh))
    }

    /// `true` when the shape is convex, so support mapping applies.
    pub fn is_convex(&self) -> bool {
        !matches!(self, Shape::Mesh(_))
    }

    /// `true` when the shape has planar faces the narrowphase can clip.
    pub fn is_polyhedral(&self) -> bool {
        matches!(
            self,
            Shape::Box { .. } | Shape::Cylinder { .. } | Shape::Convex(_)
        )
    }

    /// Support point in the body frame: the surface point furthest along
    /// `dir`.
    pub fn support_local(&self, dir: DVec3) -> DVec3 {
        match self {
            Shape::Box { half_extents } => DVec3::new(
                if dir.x >= 0.0 {
                    half_extents.x
                } else {
                    -half_extents.x
                },
                if dir.y >= 0.0 {
                    half_extents.y
                } else {
                    -half_extents.y
                },
                if dir.z >= 0.0 {
                    half_extents.z
                } else {
                    -half_extents.z
                },
            ),
            Shape::Sphere { radius } => {
                dir.try_normalize().unwrap_or_else(DVec3::zero) * *radius
            }
            Shape::Capsule {
                half_height,
                radius,
            } => {
                let axis = if dir.y >= 0.0 {
                    *half_height
                } else {
                    -*half_height
                };
                DVec3::new(0.0, axis, 0.0)
                    + dir.try_normalize().unwrap_or_else(DVec3::zero) * *radius
            }
            Shape::Cylinder {
                half_height,
                radius,
            } => {
                let radial = DVec3::new(dir.x, 0.0, dir.z)
                    .try_normalize()
                    .unwrap_or_else(|| DVec3::new(*radius, 0.0, 0.0));
                // A zero vertical component selects the mid-height rim so
                // the support point is continuous across the equator.
                let y = if dir.y > 0.0 {
                    *half_height
                } else if dir.y < 0.0 {
                    -*half_height
                } else {
                    0.0
                };
                DVec3::new(radial.x * *radius, y, radial.z * *radius)
            }
            Shape::Convex(solid) => solid.support(dir),
            Shape::Mesh(mesh) => {
                let mut best = DVec3::zero();
                let mut best_dot = f64::NEG_INFINITY;
                for vertex in mesh.positions() {
                    let d = vertex.dot(dir);
                    if d > best_dot {
                        best_dot = d;
                        best = *vertex;
                    }
                }
                best
            }
        }
    }

    /// Support point in world space.
    pub fn support(
        &self,
        rotation: DQuat,
        translation: DVec3,
        dir_world: DVec3,
    ) -> DVec3 {
        let local = rotation.conjugate().rotate(dir_world);
        translation + rotation.rotate(self.support_local(local))
    }

    /// World-space bounds of the posed shape.
    ///
    /// The bounds are exact for convex shapes (six support queries) and for
    /// meshes (extreme vertices).
    pub fn aabb(&self, rotation: DQuat, translation: DVec3) -> Aabb {
        let mut bounds = Aabb::empty();
        for axis in 0..3 {
            let mut dir = DVec3::zero();
            let mut opposite = DVec3::zero();
            match axis {
                0 => {
                    dir.x = 1.0;
                    opposite.x = -1.0;
                }
                1 => {
                    dir.y = 1.0;
                    opposite.y = -1.0;
                }
                _ => {
                    dir.z = 1.0;
                    opposite.z = -1.0;
                }
            }
            let hi = self.support(rotation, translation, dir);
            let lo = self.support(rotation, translation, opposite);
            bounds = bounds.union(&Aabb::from_point(hi));
            bounds = bounds.union(&Aabb::from_point(lo));
        }
        bounds
    }

    /// Radius of the smallest sphere centred on the body origin that contains
    /// the shape. Used by the broadphase margins and by CCD.
    pub fn bounding_radius(&self) -> f64 {
        match self {
            Shape::Box { half_extents } => half_extents.length(),
            Shape::Sphere { radius } => *radius,
            Shape::Capsule {
                half_height,
                radius,
            } => half_height + radius,
            Shape::Cylinder {
                half_height,
                radius,
            } => (half_height * half_height + radius * radius).sqrt(),
            Shape::Convex(solid) => solid
                .vertices
                .iter()
                .fold(0.0_f64, |acc, v| acc.max(v.length())),
            Shape::Mesh(mesh) => mesh
                .positions()
                .iter()
                .fold(0.0_f64, |acc, v| acc.max(v.length())),
        }
    }

    /// Mass properties for a uniform `density`; `None` when the shape is
    /// degenerate or the density is not positive.
    pub fn mass_properties(&self, density: f64) -> Option<MassProperties> {
        match self {
            Shape::Box { half_extents } => {
                MassProperties::from_box(*half_extents, density)
            }
            Shape::Sphere { radius } => {
                MassProperties::from_sphere(*radius, density)
            }
            Shape::Capsule {
                half_height,
                radius,
            } => MassProperties::from_capsule(*half_height, *radius, density),
            Shape::Cylinder {
                half_height,
                radius,
            } => MassProperties::from_cylinder(*half_height, *radius, density),
            Shape::Convex(solid) => solid.mass_properties(density),
            Shape::Mesh(mesh) => {
                let solid = ConvexSolid {
                    vertices: mesh.positions().to_vec(),
                    triangles: mesh.indices().to_vec(),
                };
                // An open mesh has no volume; fall back to a bounding sphere
                // so the body stays usable.
                match solid.mass_properties(density) {
                    Some(props) if props.mass > 0.0 => Some(props),
                    _ => {
                        let radius = self.bounding_radius();
                        MassProperties::from_sphere(radius.max(1e-6), density)
                    }
                }
            }
        }
    }

    /// Polyhedral form of the shape, used by the face-clipping narrowphase.
    ///
    /// Returns `None` for shapes without planar faces (sphere, capsule) and
    /// for meshes. A cylinder is approximated by a regular prism with
    /// [`CYLINDER_SEGMENTS`] sides.
    pub fn to_solid(&self) -> Option<ConvexSolid> {
        match self {
            Shape::Box { half_extents } => {
                ConvexSolid::from_box(*half_extents).ok()
            }
            Shape::Convex(solid) => Some(solid.clone()),
            Shape::Cylinder {
                half_height,
                radius,
            } => cylinder_solid(*half_height, *radius).ok(),
            _ => None,
        }
    }

    /// Ray cast against the posed shape.
    ///
    /// `dir` need not be normalized and `t` is measured in units of `dir`.
    pub fn ray_cast(
        &self,
        rotation: DQuat,
        translation: DVec3,
        origin: DVec3,
        dir: DVec3,
        max_t: f64,
    ) -> Option<ShapeHit> {
        let inverse = rotation.conjugate();
        let local_origin = inverse.rotate(origin - translation);
        let local_dir = inverse.rotate(dir);
        let hit = self.ray_cast_local(local_origin, local_dir, max_t)?;
        Some(ShapeHit {
            t: hit.t,
            point: origin + dir * hit.t,
            normal: rotation.rotate(hit.normal),
        })
    }

    /// Ray cast in the body frame.
    pub fn ray_cast_local(
        &self,
        origin: DVec3,
        dir: DVec3,
        max_t: f64,
    ) -> Option<ShapeHit> {
        let tol = Tolerance::default();
        match self {
            Shape::Sphere { radius } => {
                let oc = origin;
                let a = dir.length_squared();
                if a == 0.0 || !a.is_finite() {
                    return None;
                }
                let half_b = oc.dot(dir);
                let c = oc.length_squared() - radius * radius;
                let disc = half_b * half_b - a * c;
                if !disc.is_finite() || disc < 0.0 {
                    return None;
                }
                let root = disc.sqrt();
                let mut t = (-half_b - root) / a;
                if t < 0.0 {
                    t = (-half_b + root) / a;
                }
                if !t.is_finite() || t < 0.0 || t > max_t {
                    return None;
                }
                let point = origin + dir * t;
                Some(ShapeHit {
                    t,
                    point,
                    normal: point.try_normalize().unwrap_or_else(DVec3::zero),
                })
            }
            Shape::Box { half_extents } => {
                let bounds = Aabb {
                    min: -*half_extents,
                    max: *half_extents,
                };
                let t = bounds.ray_entry(origin, dir, max_t)?;
                let point = origin + dir * t;
                let mut normal = DVec3::zero();
                let lo = (-*half_extents).to_array();
                let hi = half_extents.to_array();
                let p = point.to_array();
                for axis in 0..3 {
                    if (p[axis] - hi[axis]).abs() <= 1e-9 {
                        normal = axis_vector(axis);
                        break;
                    }
                    if (p[axis] - lo[axis]).abs() <= 1e-9 {
                        normal = -axis_vector(axis);
                        break;
                    }
                }
                Some(ShapeHit { t, point, normal })
            }
            Shape::Capsule {
                half_height,
                radius,
            } => ray_capsule(origin, dir, max_t, *half_height, *radius),
            Shape::Cylinder {
                half_height,
                radius,
            } => ray_cylinder(origin, dir, max_t, *half_height, *radius),
            Shape::Convex(solid) => {
                let mut best: Option<ShapeHit> = None;
                for index in 0..solid.triangles.len() {
                    let tri = solid.triangle(index)?;
                    let Some(hit) = ray_triangle(origin, dir, tri, &tol) else {
                        continue;
                    };
                    if hit.t > max_t {
                        continue;
                    }
                    let better = best.is_none_or(|current| hit.t < current.t);
                    if better {
                        best = Some(ShapeHit {
                            t: hit.t,
                            point: origin + dir * hit.t,
                            normal: hit.normal,
                        });
                    }
                }
                best
            }
            Shape::Mesh(mesh) => {
                let hit = mesh.bvh().ray_cast(origin, dir, max_t)?;
                Some(ShapeHit {
                    t: hit.t,
                    point: hit.point,
                    normal: hit.normal,
                })
            }
        }
    }

    /// Append the shape to a checkpoint.
    pub fn write(&self, writer: &mut CheckpointWriter) {
        match self {
            Shape::Box { half_extents } => {
                writer.u32(0);
                write_vec(writer, *half_extents);
            }
            Shape::Sphere { radius } => {
                writer.u32(1);
                writer.f64(*radius);
            }
            Shape::Capsule {
                half_height,
                radius,
            } => {
                writer.u32(2);
                writer.f64(*half_height).f64(*radius);
            }
            Shape::Cylinder {
                half_height,
                radius,
            } => {
                writer.u32(3);
                writer.f64(*half_height).f64(*radius);
            }
            Shape::Convex(solid) => {
                writer.u32(4);
                write_solid(writer, solid);
            }
            Shape::Mesh(mesh) => {
                writer.u32(5);
                writer.u32(mesh.positions().len() as u32);
                for vertex in mesh.positions() {
                    write_vec(writer, *vertex);
                }
                writer.u32(mesh.indices().len() as u32);
                for tri in mesh.indices() {
                    writer.u32(tri[0]).u32(tri[1]).u32(tri[2]);
                }
            }
        }
    }

    /// Read a shape written by [`Shape::write`].
    pub fn read(
        reader: &mut CheckpointReader<'_>,
    ) -> Result<Self, CheckpointError> {
        let tag = reader.u32()?;
        let shape = match tag {
            0 => Shape::Box {
                half_extents: read_vec(reader)?,
            },
            1 => Shape::Sphere {
                radius: reader.f64()?,
            },
            2 => Shape::Capsule {
                half_height: reader.f64()?,
                radius: reader.f64()?,
            },
            3 => Shape::Cylinder {
                half_height: reader.f64()?,
                radius: reader.f64()?,
            },
            4 => Shape::Convex(read_solid(reader)?),
            5 => {
                let count = reader.u32()? as usize;
                let mut positions = Vec::with_capacity(count.min(4096));
                for _ in 0..count {
                    positions.push(read_vec(reader)?);
                }
                let triangles = reader.u32()? as usize;
                let mut indices = Vec::with_capacity(triangles.min(4096));
                for _ in 0..triangles {
                    indices.push([reader.u32()?, reader.u32()?, reader.u32()?]);
                }
                let mesh = TriMesh::new(positions, indices)
                    .map_err(|_| CheckpointError::Malformed("triangle mesh"))?;
                Shape::Mesh(mesh)
            }
            _ => return Err(CheckpointError::Malformed("shape tag")),
        };
        Ok(shape)
    }
}

fn axis_vector(axis: usize) -> DVec3 {
    match axis {
        0 => DVec3::new(1.0, 0.0, 0.0),
        1 => DVec3::new(0.0, 1.0, 0.0),
        _ => DVec3::new(0.0, 0.0, 1.0),
    }
}

fn write_vec(writer: &mut CheckpointWriter, v: DVec3) {
    writer.f64(v.x).f64(v.y).f64(v.z);
}

fn read_vec(
    reader: &mut CheckpointReader<'_>,
) -> Result<DVec3, CheckpointError> {
    Ok(DVec3::new(reader.f64()?, reader.f64()?, reader.f64()?))
}

fn write_solid(writer: &mut CheckpointWriter, solid: &ConvexSolid) {
    writer.u32(solid.vertices.len() as u32);
    for vertex in &solid.vertices {
        write_vec(writer, *vertex);
    }
    writer.u32(solid.triangles.len() as u32);
    for tri in &solid.triangles {
        writer.u32(tri[0]).u32(tri[1]).u32(tri[2]);
    }
}

fn read_solid(
    reader: &mut CheckpointReader<'_>,
) -> Result<ConvexSolid, CheckpointError> {
    let count = reader.u32()? as usize;
    let mut vertices = Vec::with_capacity(count.min(4096));
    for _ in 0..count {
        vertices.push(read_vec(reader)?);
    }
    let triangles = reader.u32()? as usize;
    let mut indices = Vec::with_capacity(triangles.min(4096));
    for _ in 0..triangles {
        indices.push([reader.u32()?, reader.u32()?, reader.u32()?]);
    }
    let solid = ConvexSolid::from_mesh(vertices, indices).map_err(
        |_: ContactError| CheckpointError::Malformed("convex solid"),
    )?;
    Ok(solid)
}

/// Regular prism approximation of a cylinder along local `Y`.
fn cylinder_solid(
    half_height: f64,
    radius: f64,
) -> Result<ConvexSolid, ContactError> {
    let segments = CYLINDER_SEGMENTS.max(3);
    let mut vertices = Vec::with_capacity(segments * 2);
    for ring in 0..2 {
        let y = if ring == 0 { -half_height } else { half_height };
        for index in 0..segments {
            let angle = std::f64::consts::TAU * index as f64 / segments as f64;
            vertices.push(DVec3::new(
                radius * angle.cos(),
                y,
                radius * angle.sin(),
            ));
        }
    }
    let mut triangles = Vec::with_capacity(segments * 4);
    for index in 0..segments {
        let next = (index + 1) % segments;
        let bottom = index as u32;
        let bottom_next = next as u32;
        let top = (index + segments) as u32;
        let top_next = (next + segments) as u32;
        triangles.push([bottom, top, bottom_next]);
        triangles.push([bottom_next, top, top_next]);
    }
    // Caps as fans around the first vertex of each ring.
    for index in 1..(segments - 1) {
        // Bottom cap faces -Y, top cap faces +Y.
        triangles.push([0, index as u32, index as u32 + 1]);
        let base = segments as u32;
        triangles.push([base, base + index as u32 + 1, base + index as u32]);
    }
    ConvexSolid::from_mesh(vertices, triangles)
}

/// Ray against a capsule along local `Y`.
fn ray_capsule(
    origin: DVec3,
    dir: DVec3,
    max_t: f64,
    half_height: f64,
    radius: f64,
) -> Option<ShapeHit> {
    let mut best: Option<ShapeHit> = None;
    let mut consider = |t: f64, point: DVec3| {
        if !t.is_finite() || t < 0.0 || t > max_t {
            return;
        }
        if best.is_none_or(|current| t < current.t) {
            let clamped_y = point.y.clamp(-half_height, half_height);
            let axis_point = DVec3::new(0.0, clamped_y, 0.0);
            let normal = (point - axis_point)
                .try_normalize()
                .unwrap_or_else(DVec3::zero);
            best = Some(ShapeHit { t, point, normal });
        }
    };

    // End caps.
    for sign in [-1.0_f64, 1.0_f64] {
        let centre = DVec3::new(0.0, sign * half_height, 0.0);
        let oc = origin - centre;
        let a = dir.length_squared();
        if a == 0.0 || !a.is_finite() {
            continue;
        }
        let half_b = oc.dot(dir);
        let c = oc.length_squared() - radius * radius;
        let disc = half_b * half_b - a * c;
        if !disc.is_finite() || disc < 0.0 {
            continue;
        }
        let root = disc.sqrt();
        for t in [(-half_b - root) / a, (-half_b + root) / a] {
            let point = origin + dir * t;
            // Only the outer half of each cap sphere belongs to the capsule.
            if point.y * sign >= half_height - 1e-12 {
                consider(t, point);
            }
        }
    }

    // Cylindrical part.
    let a = dir.x * dir.x + dir.z * dir.z;
    if a > 0.0 && a.is_finite() {
        let half_b = origin.x * dir.x + origin.z * dir.z;
        let c = origin.x * origin.x + origin.z * origin.z - radius * radius;
        let disc = half_b * half_b - a * c;
        if disc.is_finite() && disc >= 0.0 {
            let root = disc.sqrt();
            for t in [(-half_b - root) / a, (-half_b + root) / a] {
                let point = origin + dir * t;
                if point.y.abs() <= half_height + 1e-12 {
                    consider(t, point);
                }
            }
        }
    }
    best
}

/// Ray against a cylinder along local `Y`.
fn ray_cylinder(
    origin: DVec3,
    dir: DVec3,
    max_t: f64,
    half_height: f64,
    radius: f64,
) -> Option<ShapeHit> {
    let mut best: Option<ShapeHit> = None;
    let mut consider = |t: f64, point: DVec3, normal: DVec3| {
        if !t.is_finite() || t < 0.0 || t > max_t {
            return;
        }
        if best.is_none_or(|current| t < current.t) {
            best = Some(ShapeHit { t, point, normal });
        }
    };

    // Side wall.
    let a = dir.x * dir.x + dir.z * dir.z;
    if a > 0.0 && a.is_finite() {
        let half_b = origin.x * dir.x + origin.z * dir.z;
        let c = origin.x * origin.x + origin.z * origin.z - radius * radius;
        let disc = half_b * half_b - a * c;
        if disc.is_finite() && disc >= 0.0 {
            let root = disc.sqrt();
            for t in [(-half_b - root) / a, (-half_b + root) / a] {
                let point = origin + dir * t;
                if point.y.abs() <= half_height + 1e-12 {
                    let normal = DVec3::new(point.x, 0.0, point.z)
                        .try_normalize()
                        .unwrap_or_else(DVec3::zero);
                    consider(t, point, normal);
                }
            }
        }
    }

    // Caps.
    if dir.y != 0.0 {
        for sign in [-1.0_f64, 1.0_f64] {
            let plane_y = sign * half_height;
            let t = (plane_y - origin.y) / dir.y;
            let point = origin + dir * t;
            if point.x * point.x + point.z * point.z <= radius * radius + 1e-12
            {
                consider(t, point, DVec3::new(0.0, sign, 0.0));
            }
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rot() -> DQuat {
        DQuat::from_axis_angle(DVec3::new(0.0, 0.0, 1.0), 0.4)
    }

    #[test]
    fn constructors_reject_degenerate_input() {
        assert!(Shape::box_shape(DVec3::zero()).is_err());
        assert!(Shape::box_shape(DVec3::new(f64::NAN, 1.0, 1.0)).is_err());
        assert!(Shape::sphere(0.0).is_err());
        assert!(Shape::sphere(-1.0).is_err());
        assert!(Shape::capsule(0.0, 1.0).is_err());
        assert!(Shape::cylinder(1.0, f64::INFINITY).is_err());
        assert!(Shape::mesh(TriMesh::default()).is_err());
        assert!(Shape::convex(ConvexSolid::default()).is_err());
        assert!(Shape::sphere(1.0).is_ok());
    }

    #[test]
    fn support_mapping_matches_the_shape() {
        let box_shape = Shape::box_shape(DVec3::new(1.0, 2.0, 3.0)).unwrap();
        assert_eq!(
            box_shape.support_local(DVec3::new(1.0, -1.0, 1.0)),
            DVec3::new(1.0, -2.0, 3.0)
        );
        let sphere = Shape::sphere(2.0).unwrap();
        let p = sphere.support_local(DVec3::new(0.0, 3.0, 0.0));
        assert!((p.y - 2.0).abs() < 1e-12);
        let capsule = Shape::capsule(1.0, 0.5).unwrap();
        let p = capsule.support_local(DVec3::new(0.0, -1.0, 0.0));
        assert!((p.y + 1.5).abs() < 1e-12);
        let cylinder = Shape::cylinder(1.0, 0.5).unwrap();
        let p = cylinder.support_local(DVec3::new(1.0, 0.0, 0.0));
        assert!((p.x - 0.5).abs() < 1e-12);
        assert!(p.y.abs() < 1e-12);
    }

    #[test]
    fn bounds_contain_the_posed_shape() {
        let shape = Shape::box_shape(DVec3::splat(1.0)).unwrap();
        let bounds = shape.aabb(rot(), DVec3::new(1.0, 2.0, 3.0));
        assert!(bounds.contains_point(DVec3::new(1.0, 2.0, 3.0)));
        // A rotated unit cube has a half extent of at least 1 on every axis.
        for axis in 0..3 {
            let half = bounds.half_extents().to_array()[axis];
            assert!(
                (1.0 - 1e-12..=1.75).contains(&half),
                "axis {axis}: {half}"
            );
        }
        assert!(shape.bounding_radius() > 1.7);
    }

    #[test]
    fn mass_properties_are_analytic() {
        let shape = Shape::box_shape(DVec3::splat(1.0)).unwrap();
        let props = shape.mass_properties(1.0).unwrap();
        assert!((props.mass - 8.0).abs() < 1e-12);
        assert!(shape.mass_properties(0.0).is_none());
        let mesh = Shape::mesh(
            TriMesh::new(
                vec![
                    DVec3::new(-1.0, -1.0, -1.0),
                    DVec3::new(1.0, -1.0, -1.0),
                    DVec3::new(1.0, 1.0, -1.0),
                    DVec3::new(-1.0, 1.0, -1.0),
                    DVec3::new(-1.0, -1.0, 1.0),
                    DVec3::new(1.0, -1.0, 1.0),
                    DVec3::new(1.0, 1.0, 1.0),
                    DVec3::new(-1.0, 1.0, 1.0),
                ],
                vec![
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
                ],
            )
            .unwrap(),
        )
        .unwrap();
        let props = mesh.mass_properties(1.0).unwrap();
        assert!((props.mass - 8.0).abs() < 1e-9);
    }

    #[test]
    fn ray_casts_hit_every_shape() {
        let origin = DVec3::new(0.0, 0.0, 10.0);
        let dir = DVec3::new(0.0, 0.0, -1.0);
        let shapes = [
            Shape::sphere(1.0).unwrap(),
            Shape::box_shape(DVec3::splat(1.0)).unwrap(),
            Shape::capsule(1.0, 0.5).unwrap(),
            Shape::cylinder(1.0, 0.5).unwrap(),
        ];
        for shape in &shapes {
            let hit = shape
                .ray_cast(DQuat::identity(), DVec3::zero(), origin, dir, 100.0)
                .unwrap_or_else(|| panic!("ray should hit {shape:?}"));
            assert!(hit.t > 8.0 && hit.t < 10.0, "t = {}", hit.t);
            assert!(hit.normal.z > 0.9);
        }
        // A miss returns nothing.
        assert!(
            Shape::sphere(1.0)
                .unwrap()
                .ray_cast(
                    DQuat::identity(),
                    DVec3::zero(),
                    DVec3::new(5.0, 0.0, 10.0),
                    dir,
                    100.0
                )
                .is_none()
        );
        // A degenerate direction returns nothing.
        assert!(
            Shape::sphere(1.0)
                .unwrap()
                .ray_cast(
                    DQuat::identity(),
                    DVec3::zero(),
                    origin,
                    DVec3::zero(),
                    100.0
                )
                .is_none()
        );
    }

    #[test]
    fn cylinder_polytope_is_closed_and_matches_volume() {
        let shape = Shape::cylinder(1.0, 1.0).unwrap();
        let solid = shape.to_solid().expect("polytope");
        assert!(solid.volume() > 0.0);
        // Radius 1, half height 1: volume is 2*pi for the ideal cylinder.
        let expected = 2.0 * std::f64::consts::PI;
        assert!((solid.volume() - expected).abs() < 0.2);
        assert!(Shape::sphere(1.0).unwrap().to_solid().is_none());
    }

    #[test]
    fn checkpoint_roundtrip() {
        let shapes = vec![
            Shape::box_shape(DVec3::new(1.0, 2.0, 3.0)).unwrap(),
            Shape::sphere(0.5).unwrap(),
            Shape::capsule(1.0, 0.25).unwrap(),
            Shape::cylinder(2.0, 0.75).unwrap(),
            Shape::convex(ConvexSolid::from_box(DVec3::splat(1.0)).unwrap())
                .unwrap(),
        ];
        for shape in &shapes {
            let mut writer = CheckpointWriter::new();
            shape.write(&mut writer);
            let payload = writer.finish();
            let mut reader = CheckpointReader::open(&payload).unwrap();
            let restored = Shape::read(&mut reader).unwrap();
            assert_eq!(&restored, shape);
            assert!(reader.is_empty());
        }
    }
}
