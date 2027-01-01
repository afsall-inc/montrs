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

//! Conversions between [`Mesh`] and the polyhedral B-rep mesh of
//! `montrs-modeling`.
//!
//! The two crates describe geometry at different levels: `montrs-modeling`
//! keeps a double-precision polyhedral B-rep with face lineage, while
//! [`Mesh`] is a renderer-ready triangle buffer with per-vertex attributes.
//! The conversions here are deliberately simple and documented:
//!
//! - [`mesh_from_poly_mesh`] fan-triangulates every face into a flat-shaded
//!   triangle soup, carrying per-corner UVs and colours when *every* face
//!   provides them.
//! - [`poly_mesh_from_mesh`] turns every triangle group back into triangles,
//!   dropping degenerate faces.

use super::{Mesh, MeshError, Topology};
use crate::material::MaterialId;
use montrs_math::{Rgba, Vec2, Vec3};
use montrs_modeling::{Face, PolyMesh, Vec3 as ModelVec3};

fn to_vec3(value: ModelVec3) -> Vec3 {
    Vec3::new(value.x as f32, value.y as f32, value.z as f32)
}

fn to_model_vec3(value: Vec3) -> ModelVec3 {
    ModelVec3::new(f64::from(value.x), f64::from(value.y), f64::from(value.z))
}

/// Convert a polyhedral mesh into a flat-shaded triangle [`Mesh`].
///
/// Faces with fewer than three vertices are skipped. Every triangle corner
/// gets its own vertex, so face normals stay sharp. Per-corner UVs and
/// colours are carried over only when every non-degenerate face supplies a
/// matching number of them; otherwise the attributes are omitted.
///
/// Returns [`MeshError::IndexOutOfRange`] when a face references a vertex
/// that does not exist.
pub fn mesh_from_poly_mesh(
    poly: &PolyMesh,
    material: Option<MaterialId>,
) -> Result<Mesh, MeshError> {
    let vertex_count = poly.verts.len();
    let usable: Vec<&Face> = poly
        .faces
        .iter()
        .filter(|face| face.verts.len() >= 3)
        .collect();
    let has_uvs = !usable.is_empty()
        && usable.iter().all(|face| face.uvs.len() == face.verts.len());
    let has_colors = !usable.is_empty()
        && usable
            .iter()
            .all(|face| face.colors.len() == face.verts.len());

    let mut mesh = Mesh::new("");
    let mut indices = Vec::new();
    for face in &usable {
        for corner in 1..face.verts.len() - 1 {
            let corner_indices =
                [face.verts[0], face.verts[corner], face.verts[corner + 1]];
            for (slot, vertex) in corner_indices.iter().enumerate() {
                let source = poly.verts.get(*vertex).ok_or(
                    MeshError::IndexOutOfRange {
                        position: mesh.positions.len(),
                        index: *vertex as u32,
                        vertex_count,
                    },
                )?;
                mesh.positions.push(to_vec3(*source));
                if has_uvs {
                    let uv = face.uvs[slot];
                    mesh.uvs.push(Vec2::new(uv[0], uv[1]));
                }
                if has_colors {
                    let color = face.colors[slot];
                    mesh.colors.push(Rgba::new(
                        color[0], color[1], color[2], color[3],
                    ));
                }
                indices.push(mesh.positions.len() as u32 - 1);
            }
        }
    }
    mesh.add_group(Topology::Triangles, &indices, material)?;
    mesh.normals = mesh.compute_normals();
    mesh.validate()?;
    Ok(mesh)
}

/// Convert a [`Mesh`] back into a polyhedral mesh.
///
/// Only triangle groups are converted; every other topology is skipped.
/// Triangles that reference the same vertex twice are dropped.
pub fn poly_mesh_from_mesh(mesh: &Mesh) -> PolyMesh {
    let verts: Vec<ModelVec3> =
        mesh.positions.iter().map(|p| to_model_vec3(*p)).collect();
    let mut faces = Vec::new();
    for group in &mesh.groups {
        if group.topology != Topology::Triangles {
            continue;
        }
        let start = group.first_index as usize;
        let end = start + group.index_count as usize;
        let Some(indices) = mesh.indices.get(start..end) else {
            continue;
        };
        for triangle in indices.chunks_exact(3) {
            let (a, b, c) = (triangle[0], triangle[1], triangle[2]);
            if a == b || b == c || a == c {
                continue;
            }
            faces.push(Face::new([a as usize, b as usize, c as usize]));
        }
    }
    PolyMesh::new(verts, faces)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cube() -> PolyMesh {
        let verts = vec![
            ModelVec3::new(0.0, 0.0, 0.0),
            ModelVec3::new(1.0, 0.0, 0.0),
            ModelVec3::new(1.0, 1.0, 0.0),
            ModelVec3::new(0.0, 1.0, 0.0),
        ];
        let faces =
            vec![Face::new([0usize, 1, 2, 3]), Face::new([3usize, 2, 1])];
        PolyMesh::new(verts, faces)
    }

    #[test]
    fn poly_mesh_becomes_a_flat_triangle_soup() {
        let poly = cube();
        let mesh = mesh_from_poly_mesh(&poly, Some(MaterialId(1))).unwrap();
        // The quad fans into two triangles (six corners) and the triangle
        // adds three more.
        assert_eq!(mesh.vertex_count(), 9);
        assert_eq!(mesh.index_count(), 9);
        assert_eq!(mesh.triangle_count(), 3);
        assert_eq!(mesh.groups[0].material, Some(MaterialId(1)));
        mesh.validate().unwrap();
        for normal in &mesh.normals {
            assert!((normal.length() - 1.0).abs() < 1e-5, "{normal:?}");
        }
    }

    #[test]
    fn corner_attributes_are_carried_when_complete() {
        let mut poly = cube();
        for face in &mut poly.faces {
            face.uvs = vec![[0.0, 0.0]; face.verts.len()];
            face.colors = vec![[1.0, 0.0, 0.0, 1.0]; face.verts.len()];
        }
        let mesh = mesh_from_poly_mesh(&poly, None).unwrap();
        assert_eq!(mesh.uvs.len(), mesh.vertex_count());
        assert_eq!(mesh.colors.len(), mesh.vertex_count());

        poly.faces[0].uvs.clear();
        let mesh = mesh_from_poly_mesh(&poly, None).unwrap();
        assert!(mesh.uvs.is_empty());
    }

    #[test]
    fn degenerate_faces_are_skipped() {
        let mut poly = cube();
        poly.faces.push(Face::new([0usize, 1]));
        let mesh = mesh_from_poly_mesh(&poly, None).unwrap();
        assert_eq!(mesh.triangle_count(), 3);
    }

    #[test]
    fn mesh_becomes_a_poly_mesh() {
        let poly = cube();
        let mesh = mesh_from_poly_mesh(&poly, None).unwrap();
        let back = poly_mesh_from_mesh(&mesh);
        assert_eq!(back.verts.len(), mesh.vertex_count());
        assert_eq!(back.faces.len(), 3);
        for face in &back.faces {
            assert_eq!(face.verts.len(), 3);
        }
    }

    #[test]
    fn non_triangle_groups_are_ignored() {
        let mut mesh = Mesh::new("lines");
        mesh.positions = vec![Vec3::zero(), Vec3::new(1.0, 0.0, 0.0)];
        mesh.add_group(Topology::Lines, &[0, 1], None).unwrap();
        let poly = poly_mesh_from_mesh(&mesh);
        assert!(poly.faces.is_empty());
        assert_eq!(poly.verts.len(), 2);
    }

    #[test]
    fn out_of_range_faces_are_reported() {
        let poly = PolyMesh::new(
            vec![ModelVec3::new(0.0, 0.0, 0.0)],
            vec![Face::new([0usize, 1, 2])],
        );
        assert!(matches!(
            mesh_from_poly_mesh(&poly, None),
            Err(MeshError::IndexOutOfRange { .. })
        ));
    }
}
