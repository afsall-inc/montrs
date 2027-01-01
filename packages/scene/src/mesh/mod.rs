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

//! Mesh data: vertex attributes, index groups, bounds, validation and the
//! quantized `.mrsmesh` container.
//!
//! A [`Mesh`] is renderer-agnostic data: positions, normals, tangents, two
//! UV sets, vertex colours, optional skin weights, optional morph targets,
//! one shared index buffer and a list of [`PrimitiveGroup`]s that carve the
//! index buffer into drawable ranges.
//!
//! Vertex positions are `f32` (that is what asset containers store) while
//! graph-level transforms are `f64`; [`Mesh::transform`] converts.

pub mod container;
pub mod interop;
pub mod quantize;

use crate::{
    material::MaterialId,
    rig::{MorphTarget, SkinWeights},
};
pub use container::{
    MESH_CONTAINER_MAGIC, MESH_CONTAINER_VERSION, MeshContainerHeader,
    MeshContainerOptions, decode_mesh, encode_mesh, read_mesh_header,
};
use montrs_math::{DMat3, DTransform, DVec3, Rgba, Vec2, Vec3, Vec4};
use serde::{Deserialize, Serialize};

/// Identifier of a mesh inside a [`crate::scene::Scene`].
#[derive(
    Clone,
    Copy,
    Debug,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    Serialize,
    Deserialize,
)]
pub struct MeshId(pub u32);

/// How the indices of a primitive group are interpreted.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Topology {
    /// One index per point.
    Points,
    /// Index pairs.
    Lines,
    /// Index triples.
    Triangles,
}

impl Topology {
    /// Indices consumed per primitive (`0` for points).
    pub fn stride(self) -> u32 {
        match self {
            Topology::Points => 1,
            Topology::Lines => 2,
            Topology::Triangles => 3,
        }
    }

    /// Wire tag used by the `.mrsmesh` container.
    pub fn tag(self) -> u8 {
        match self {
            Topology::Points => 0,
            Topology::Lines => 1,
            Topology::Triangles => 2,
        }
    }

    /// Wire tag to topology; `None` for an unknown tag.
    pub fn from_tag(tag: u8) -> Option<Self> {
        match tag {
            0 => Some(Topology::Points),
            1 => Some(Topology::Lines),
            2 => Some(Topology::Triangles),
            _ => None,
        }
    }
}

/// A contiguous range of the index buffer with one topology and material.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PrimitiveGroup {
    /// How to interpret the indices.
    pub topology: Topology,
    /// First index of the group.
    pub first_index: u32,
    /// Number of indices in the group.
    pub index_count: u32,
    /// Material of the group; the node may override it.
    pub material: Option<MaterialId>,
}

/// Axis-aligned bounding box.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Bounds {
    /// Minimum corner.
    pub min: Vec3,
    /// Maximum corner.
    pub max: Vec3,
}

impl Bounds {
    /// Bounds of a position array; `None` when it is empty or contains a
    /// non-finite value.
    pub fn from_positions(positions: &[Vec3]) -> Option<Bounds> {
        let mut iter = positions.iter().copied();
        let first = iter.next()?;
        if !first.is_finite() {
            return None;
        }
        let mut bounds = Bounds {
            min: first,
            max: first,
        };
        for p in iter {
            if !p.is_finite() {
                return None;
            }
            bounds.min = bounds.min.min_components(p);
            bounds.max = bounds.max.max_components(p);
        }
        Some(bounds)
    }

    /// `true` when the box is finite and `min <= max` on every axis.
    pub fn is_valid(&self) -> bool {
        self.min.is_finite()
            && self.max.is_finite()
            && self.min.x <= self.max.x
            && self.min.y <= self.max.y
            && self.min.z <= self.max.z
    }

    /// Centre of the box.
    pub fn center(&self) -> Vec3 {
        (self.min + self.max) * 0.5
    }

    /// Size of the box on every axis.
    pub fn extents(&self) -> Vec3 {
        self.max - self.min
    }

    /// Smallest box containing both boxes.
    pub fn union(&self, other: &Bounds) -> Bounds {
        Bounds {
            min: self.min.min_components(other.min),
            max: self.max.max_components(other.max),
        }
    }

    /// `true` when `point` lies inside the box (inclusive).
    pub fn contains(&self, point: Vec3) -> bool {
        point.x >= self.min.x
            && point.y >= self.min.y
            && point.z >= self.min.z
            && point.x <= self.max.x
            && point.y <= self.max.y
            && point.z <= self.max.z
    }
}

/// Errors produced by the mesh module.
#[derive(Clone, Debug, PartialEq, thiserror::Error)]
pub enum MeshError {
    /// An optional attribute does not match the vertex count.
    #[error(
        "attribute `{attribute}` has {found} entries but the mesh has \
         {expected} vertices"
    )]
    AttributeLength {
        /// Attribute name.
        attribute: &'static str,
        /// Vertex count.
        expected: usize,
        /// Entry count found.
        found: usize,
    },
    /// An index points outside the vertex array.
    #[error(
        "index {index} at position {position} is out of range for \
         {vertex_count} vertices"
    )]
    IndexOutOfRange {
        /// Position in the index buffer.
        position: usize,
        /// The offending index.
        index: u32,
        /// Vertices available.
        vertex_count: usize,
    },
    /// A primitive group spans more indices than the buffer holds.
    #[error(
        "group {group} spans indices {first}..{end} but the mesh has \
         {index_count} indices"
    )]
    GroupOutOfRange {
        /// Group index.
        group: usize,
        /// First index.
        first: u32,
        /// Exclusive end index.
        end: u64,
        /// Indices available.
        index_count: usize,
    },
    /// A group's index count is not a multiple of the topology stride.
    #[error(
        "group {group} has {count} indices, not a multiple of {stride} for \
         {topology:?}"
    )]
    GroupSize {
        /// Group index.
        group: usize,
        /// Index count.
        count: u32,
        /// Required stride.
        stride: u32,
        /// Group topology.
        topology: Topology,
    },
    /// A vertex position is not finite.
    #[error("vertex {0} has a non-finite position")]
    NonFinitePosition(usize),
    /// A vertex normal is not finite.
    #[error("vertex {0} has a non-finite normal")]
    NonFiniteNormal(usize),
    /// A morph target does not match the vertex count.
    #[error(
        "morph target {target} has {found} entries but the mesh has \
         {expected} vertices"
    )]
    MorphTargetLength {
        /// Target index.
        target: usize,
        /// Vertex count.
        expected: usize,
        /// Entry count found.
        found: usize,
    },
    /// Skin weights do not match the vertex count.
    #[error("skin weights cover {found} vertices but the mesh has {expected}")]
    SkinLength {
        /// Vertex count.
        expected: usize,
        /// Entry count found.
        found: usize,
    },
    /// The transform cannot be applied to normals (singular scale).
    #[error("transform is singular, so normals cannot be transformed")]
    SingularTransform,
    /// Two meshes cannot be merged.
    #[error("cannot merge meshes: {0}")]
    Incompatible(String),
}

/// Renderer-agnostic mesh data.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Mesh {
    /// Human-readable name.
    pub name: String,
    /// Vertex positions.
    pub positions: Vec<Vec3>,
    /// Vertex normals (empty when absent).
    pub normals: Vec<Vec3>,
    /// Vertex tangents with handedness in `w` (empty when absent).
    pub tangents: Vec<Vec4>,
    /// First UV set (empty when absent).
    pub uvs: Vec<Vec2>,
    /// Second UV set (empty when absent).
    pub uv2: Vec<Vec2>,
    /// Vertex colours (empty when absent).
    pub colors: Vec<Rgba>,
    /// Skin weights (absent for a static mesh).
    pub skin: Option<SkinWeights>,
    /// Shared index buffer.
    pub indices: Vec<u32>,
    /// Primitive groups over the index buffer.
    pub groups: Vec<PrimitiveGroup>,
    /// Morph targets, in weight-slot order.
    pub morph_targets: Vec<MorphTarget>,
}

impl Mesh {
    /// An empty mesh.
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            ..Self::default()
        }
    }

    /// A mesh with one triangle group.
    pub fn triangles(
        name: impl Into<String>,
        positions: Vec<Vec3>,
        indices: Vec<u32>,
        material: Option<MaterialId>,
    ) -> Result<Self, MeshError> {
        let mut mesh = Self::new(name);
        mesh.positions = positions;
        mesh.add_group(Topology::Triangles, &indices, material)?;
        mesh.validate()?;
        Ok(mesh)
    }

    /// Number of vertices.
    pub fn vertex_count(&self) -> usize {
        self.positions.len()
    }

    /// Number of indices.
    pub fn index_count(&self) -> usize {
        self.indices.len()
    }

    /// `true` when the mesh has no vertices.
    pub fn is_empty(&self) -> bool {
        self.positions.is_empty()
    }

    /// Number of triangles across every triangle group.
    pub fn triangle_count(&self) -> usize {
        self.groups
            .iter()
            .filter(|g| g.topology == Topology::Triangles)
            .map(|g| (g.index_count / 3) as usize)
            .sum()
    }

    /// Primitive groups in declaration order.
    pub fn groups(&self) -> &[PrimitiveGroup] {
        &self.groups
    }

    /// Bounds of the positions; `None` for an empty or non-finite mesh.
    pub fn bounds(&self) -> Option<Bounds> {
        Bounds::from_positions(&self.positions)
    }

    /// Append indices and a primitive group covering them.
    ///
    /// Returns the index of the new group. Indices are checked against the
    /// vertex count and the group's size against the topology stride.
    pub fn add_group(
        &mut self,
        topology: Topology,
        indices: &[u32],
        material: Option<MaterialId>,
    ) -> Result<usize, MeshError> {
        let vertex_count = self.positions.len();
        for (offset, index) in indices.iter().enumerate() {
            if *index as usize >= vertex_count {
                return Err(MeshError::IndexOutOfRange {
                    position: self.indices.len() + offset,
                    index: *index,
                    vertex_count,
                });
            }
        }
        let first_index = u32::try_from(self.indices.len()).map_err(|_| {
            MeshError::GroupOutOfRange {
                group: self.groups.len(),
                first: u32::MAX,
                end: self.indices.len() as u64,
                index_count: self.indices.len(),
            }
        })?;
        let index_count = u32::try_from(indices.len()).map_err(|_| {
            MeshError::GroupOutOfRange {
                group: self.groups.len(),
                first: first_index,
                end: self.indices.len() as u64 + indices.len() as u64,
                index_count: self.indices.len(),
            }
        })?;
        self.indices.extend_from_slice(indices);
        self.groups.push(PrimitiveGroup {
            topology,
            first_index,
            index_count,
            material,
        });
        Ok(self.groups.len() - 1)
    }

    /// Check every structural invariant of the mesh.
    pub fn validate(&self) -> Result<(), MeshError> {
        let vertex_count = self.positions.len();
        for (vertex, position) in self.positions.iter().enumerate() {
            if !position.is_finite() {
                return Err(MeshError::NonFinitePosition(vertex));
            }
        }
        for (vertex, normal) in self.normals.iter().enumerate() {
            if !normal.is_finite() {
                return Err(MeshError::NonFiniteNormal(vertex));
            }
        }
        for (attribute, found) in [
            ("normals", self.normals.len()),
            ("tangents", self.tangents.len()),
            ("uvs", self.uvs.len()),
            ("uv2", self.uv2.len()),
            ("colors", self.colors.len()),
        ] {
            if found != 0 && found != vertex_count {
                return Err(MeshError::AttributeLength {
                    attribute,
                    expected: vertex_count,
                    found,
                });
            }
        }
        if let Some(skin) = &self.skin
            && skin.vertex_count() != vertex_count
        {
            return Err(MeshError::SkinLength {
                expected: vertex_count,
                found: skin.vertex_count(),
            });
        }
        for (position, index) in self.indices.iter().enumerate() {
            if *index as usize >= vertex_count {
                return Err(MeshError::IndexOutOfRange {
                    position,
                    index: *index,
                    vertex_count,
                });
            }
        }
        for (group, entry) in self.groups.iter().enumerate() {
            let end =
                u64::from(entry.first_index) + u64::from(entry.index_count);
            if end > self.indices.len() as u64 {
                return Err(MeshError::GroupOutOfRange {
                    group,
                    first: entry.first_index,
                    end,
                    index_count: self.indices.len(),
                });
            }
            let stride = entry.topology.stride();
            if entry.index_count % stride != 0 {
                return Err(MeshError::GroupSize {
                    group,
                    count: entry.index_count,
                    stride,
                    topology: entry.topology,
                });
            }
        }
        for (target, morph) in self.morph_targets.iter().enumerate() {
            for found in [
                morph.positions.len(),
                morph.normals.len(),
                morph.tangents.len(),
            ] {
                if found != 0 && found != vertex_count {
                    return Err(MeshError::MorphTargetLength {
                        target,
                        expected: vertex_count,
                        found,
                    });
                }
            }
        }
        Ok(())
    }

    /// Apply an affine transform to positions, normals and tangents.
    ///
    /// Normals use the inverse-transpose of the linear part, so non-uniform
    /// scale stays correct. Returns [`MeshError::SingularTransform`] when
    /// that matrix cannot be inverted.
    pub fn transform(
        &mut self,
        transform: &DTransform,
    ) -> Result<(), MeshError> {
        let matrix = transform.to_matrix4();
        let linear = DMat3::from_matrix4(&matrix);
        let normal_matrix = linear
            .try_inverse()
            .map(|inv| inv.transpose())
            .ok_or(MeshError::SingularTransform)?;
        for position in &mut self.positions {
            *position = to_f32(matrix.transform_point(to_f64(*position)));
        }
        for normal in &mut self.normals {
            *normal =
                to_f32(normal_matrix * to_f64(*normal)).normalize_or_zero();
        }
        for tangent in &mut self.tangents {
            let rotated =
                to_f32(linear * to_f64(tangent.xyz())).normalize_or_zero();
            *tangent = rotated.extend(tangent.w);
        }
        Ok(())
    }

    /// Area-weighted vertex normals computed from the triangle groups.
    ///
    /// Vertices that no triangle references keep a zero normal.
    pub fn compute_normals(&self) -> Vec<Vec3> {
        let mut out = vec![Vec3::zero(); self.positions.len()];
        for group in self
            .groups
            .iter()
            .filter(|g| g.topology == Topology::Triangles)
        {
            let start = group.first_index as usize;
            let end = start + group.index_count as usize;
            let Some(indices) = self.indices.get(start..end) else {
                continue;
            };
            for triangle in indices.chunks_exact(3) {
                let (a, b, c) = (
                    self.positions[triangle[0] as usize],
                    self.positions[triangle[1] as usize],
                    self.positions[triangle[2] as usize],
                );
                let face = (b - a).cross(c - a);
                for index in triangle {
                    out[*index as usize] += face;
                }
            }
        }
        out.into_iter().map(Vec3::normalize_or_zero).collect()
    }

    /// Replace the normal attribute with [`Mesh::compute_normals`].
    pub fn recompute_normals(&mut self) {
        self.normals = self.compute_normals();
    }

    /// Append another mesh, offsetting its indices.
    ///
    /// Attribute presence must match, and both meshes must declare the same
    /// number of morph targets.
    pub fn merge(&mut self, other: &Mesh) -> Result<(), MeshError> {
        let base = self.positions.len();
        let present = |mesh: &Mesh| {
            (
                !mesh.normals.is_empty(),
                !mesh.tangents.is_empty(),
                !mesh.uvs.is_empty(),
                !mesh.uv2.is_empty(),
                !mesh.colors.is_empty(),
            )
        };
        if present(self) != present(other) {
            return Err(MeshError::Incompatible(
                "attribute sets differ".to_string(),
            ));
        }
        if self.morph_targets.len() != other.morph_targets.len() {
            return Err(MeshError::Incompatible(
                "morph target counts differ".to_string(),
            ));
        }
        if self.skin.is_some() != other.skin.is_some() {
            return Err(MeshError::Incompatible(
                "one mesh is skinned and the other is not".to_string(),
            ));
        }
        if let (Some(a), Some(b)) = (&mut self.skin, &other.skin) {
            a.joints.extend_from_slice(&b.joints);
            a.weights.extend_from_slice(&b.weights);
        }
        for (slot, target) in
            self.morph_targets.iter_mut().zip(&other.morph_targets)
        {
            slot.positions.extend_from_slice(&target.positions);
            slot.normals.extend_from_slice(&target.normals);
            slot.tangents.extend_from_slice(&target.tangents);
        }
        self.positions.extend_from_slice(&other.positions);
        self.normals.extend_from_slice(&other.normals);
        self.tangents.extend_from_slice(&other.tangents);
        self.uvs.extend_from_slice(&other.uvs);
        self.uv2.extend_from_slice(&other.uv2);
        self.colors.extend_from_slice(&other.colors);
        let offset = u32::try_from(base).map_err(|_| {
            MeshError::Incompatible(
                "merged mesh exceeds u32 indices".to_string(),
            )
        })?;
        self.indices
            .extend(other.indices.iter().map(|i| i.saturating_add(offset)));
        let index_offset = u32::try_from(
            self.indices.len() - other.indices.len(),
        )
        .map_err(|_| {
            MeshError::Incompatible("index buffer overflow".to_string())
        })?;
        for group in &other.groups {
            self.groups.push(PrimitiveGroup {
                topology: group.topology,
                first_index: group.first_index + index_offset,
                index_count: group.index_count,
                material: group.material,
            });
        }
        Ok(())
    }
}

fn to_f64(v: Vec3) -> DVec3 {
    DVec3::new(f64::from(v.x), f64::from(v.y), f64::from(v.z))
}

fn to_f32(v: DVec3) -> Vec3 {
    Vec3::new(v.x as f32, v.y as f32, v.z as f32)
}

#[cfg(test)]
mod tests {
    use super::*;
    use montrs_math::DQuat;

    fn quad() -> Mesh {
        let positions = vec![
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(1.0, 0.0, 0.0),
            Vec3::new(1.0, 1.0, 0.0),
            Vec3::new(0.0, 1.0, 0.0),
        ];
        Mesh::triangles("quad", positions, vec![0, 1, 2, 0, 2, 3], None)
            .unwrap()
    }

    #[test]
    fn counts_and_bounds() {
        let mesh = quad();
        assert_eq!(mesh.vertex_count(), 4);
        assert_eq!(mesh.index_count(), 6);
        assert_eq!(mesh.triangle_count(), 2);
        let bounds = mesh.bounds().unwrap();
        assert_eq!(bounds.min, Vec3::new(0.0, 0.0, 0.0));
        assert_eq!(bounds.max, Vec3::new(1.0, 1.0, 0.0));
        assert_eq!(bounds.extents(), Vec3::new(1.0, 1.0, 0.0));
        assert_eq!(bounds.center(), Vec3::new(0.5, 0.5, 0.0));
        assert!(bounds.contains(Vec3::new(0.5, 0.5, 0.0)));
        assert!(Mesh::new("empty").bounds().is_none());
    }

    #[test]
    fn validation_catches_bad_meshes() {
        let mut mesh = quad();
        mesh.uvs.push(Vec2::new(0.0, 0.0));
        assert!(matches!(
            mesh.validate(),
            Err(MeshError::AttributeLength {
                attribute: "uvs",
                ..
            })
        ));

        let mut mesh = quad();
        mesh.positions[1] = Vec3::new(f32::NAN, 0.0, 0.0);
        assert_eq!(mesh.validate(), Err(MeshError::NonFinitePosition(1)));

        let mut mesh = quad();
        mesh.indices[2] = 9;
        assert!(matches!(
            mesh.validate(),
            Err(MeshError::IndexOutOfRange { index: 9, .. })
        ));

        let mut mesh = quad();
        mesh.groups[0].index_count = 5;
        assert!(matches!(
            mesh.validate(),
            Err(MeshError::GroupSize {
                count: 5,
                stride: 3,
                ..
            })
        ));

        let mut mesh = quad();
        mesh.groups[0].index_count = 60;
        assert!(matches!(
            mesh.validate(),
            Err(MeshError::GroupOutOfRange { .. })
        ));
    }

    #[test]
    fn add_group_rejects_out_of_range_indices() {
        let mut mesh = quad();
        assert!(matches!(
            mesh.add_group(Topology::Lines, &[0, 7], None),
            Err(MeshError::IndexOutOfRange { index: 7, .. })
        ));
        let group = mesh.add_group(Topology::Lines, &[0, 1], None).unwrap();
        assert_eq!(group, 1);
        assert_eq!(mesh.groups()[1].first_index, 6);
        assert_eq!(mesh.index_count(), 8);
    }

    #[test]
    fn transform_moves_positions_and_normals() {
        let mut mesh = quad();
        mesh.normals = vec![Vec3::new(0.0, 0.0, 1.0); 4];
        let transform = DTransform {
            translation: DVec3::new(0.0, 0.0, 3.0),
            rotation: DQuat::from_axis_angle(
                DVec3::new(0.0, 1.0, 0.0),
                std::f64::consts::FRAC_PI_2,
            ),
            scale: DVec3::new(2.0, 1.0, 1.0),
        };
        mesh.transform(&transform).unwrap();
        let p = mesh.positions[1];
        // Right-handed +90 degree rotation about +Y maps +X to -Z.
        assert!((p.x - 0.0).abs() < 1e-5, "{p:?}");
        assert!((p.z - 1.0).abs() < 1e-5, "{p:?}");
        let n = mesh.normals[0];
        assert!((n.x - 1.0).abs() < 1e-5, "{n:?}");
        let singular = DTransform {
            scale: DVec3::new(0.0, 1.0, 1.0),
            ..DTransform::identity()
        };
        assert_eq!(
            mesh.transform(&singular),
            Err(MeshError::SingularTransform)
        );
    }

    #[test]
    fn computed_normals_face_the_triangle_winding() {
        let mesh = quad();
        let normals = mesh.compute_normals();
        for normal in normals {
            assert!((normal.z - 1.0).abs() < 1e-6, "{normal:?}");
        }
    }

    #[test]
    fn merge_offsets_indices_and_groups() {
        let mut a = quad();
        let b = quad();
        a.merge(&b).unwrap();
        assert_eq!(a.vertex_count(), 8);
        assert_eq!(a.index_count(), 12);
        assert_eq!(a.groups.len(), 2);
        assert_eq!(a.groups[1].first_index, 6);
        assert_eq!(a.indices[6], 4);
        a.validate().unwrap();

        let mut skinned = quad();
        skinned.skin = Some(SkinWeights::zeroed(4));
        assert!(matches!(a.merge(&skinned), Err(MeshError::Incompatible(_))));
    }

    #[test]
    fn topology_tags_roundtrip() {
        for topology in [Topology::Points, Topology::Lines, Topology::Triangles]
        {
            assert_eq!(Topology::from_tag(topology.tag()), Some(topology));
        }
        assert_eq!(Topology::from_tag(9), None);
        assert_eq!(Topology::Triangles.stride(), 3);
    }

    #[test]
    fn bounds_union_and_validity() {
        let a = Bounds::from_positions(&[Vec3::new(0.0, 0.0, 0.0)]).unwrap();
        let b = Bounds::from_positions(&[Vec3::new(-1.0, 2.0, 0.0)]).unwrap();
        let union = a.union(&b);
        assert_eq!(union.min, Vec3::new(-1.0, 0.0, 0.0));
        assert_eq!(union.max, Vec3::new(0.0, 2.0, 0.0));
        assert!(union.is_valid());
        assert!(
            !Bounds {
                min: Vec3::new(1.0, 0.0, 0.0),
                max: Vec3::new(0.0, 0.0, 0.0)
            }
            .is_valid()
        );
        assert!(
            Bounds::from_positions(&[Vec3::new(f32::INFINITY, 0.0, 0.0)])
                .is_none()
        );
    }
}
