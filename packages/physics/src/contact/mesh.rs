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

//! Indexed triangle meshes and their bounding volume hierarchies.

use crate::contact::{
    ContactError,
    bvh::{Bvh, BvhPrim},
    geom::Aabb,
};
use montrs_math::DVec3;
use std::sync::OnceLock;

/// An indexed triangle soup. Indices are validated by [`TriMesh::new`], so
/// every accessor that takes an index returns `Option` only for the (never
/// produced) case of a hand-mutated mesh.
///
/// The bounding volume hierarchy is built lazily on first use and cached, so
/// repeated queries against a static mesh do not rebuild it. The cache never
/// changes a query result.
#[derive(Clone, Debug, Default)]
pub struct TriMesh {
    positions: Vec<DVec3>,
    indices: Vec<[u32; 3]>,
    bvh: OnceLock<Bvh>,
}

impl PartialEq for TriMesh {
    fn eq(&self, other: &Self) -> bool {
        self.positions == other.positions && self.indices == other.indices
    }
}

impl TriMesh {
    /// Build a mesh, validating that every index is in range and that no
    /// vertex coordinate is non-finite.
    pub fn new(
        positions: Vec<DVec3>,
        indices: Vec<[u32; 3]>,
    ) -> Result<Self, ContactError> {
        if positions.iter().any(|p| !p.is_finite()) {
            return Err(ContactError::NonFinite {
                what: "mesh vertex",
            });
        }
        let count = positions.len();
        for tri in &indices {
            for index in tri {
                if (*index as usize) >= count {
                    return Err(ContactError::IndexOutOfRange {
                        index: *index,
                        count,
                    });
                }
            }
        }
        Ok(Self {
            positions,
            indices,
            bvh: OnceLock::new(),
        })
    }

    /// Vertex positions.
    pub fn positions(&self) -> &[DVec3] {
        &self.positions
    }

    /// Triangle indices.
    pub fn indices(&self) -> &[[u32; 3]] {
        &self.indices
    }

    /// Number of triangles.
    pub fn triangle_count(&self) -> usize {
        self.indices.len()
    }

    /// Triangle `index` as world-space corners, or `None` when out of range.
    pub fn triangle(&self, index: usize) -> Option<[DVec3; 3]> {
        let tri = self.indices.get(index)?;
        Some([
            *self.positions.get(tri[0] as usize)?,
            *self.positions.get(tri[1] as usize)?,
            *self.positions.get(tri[2] as usize)?,
        ])
    }

    /// Bounds of every vertex; empty for an empty mesh.
    pub fn bounds(&self) -> Aabb {
        Aabb::from_points(&self.positions)
    }

    /// Primitives for [`Bvh::build`], in triangle order.
    pub fn to_primitives(&self) -> Vec<BvhPrim> {
        self.indices
            .iter()
            .filter_map(|tri| self.triangle_from_indices(*tri))
            .map(BvhPrim::triangle)
            .collect()
    }

    /// Bounding volume hierarchy over the triangles, built on first use and
    /// cached.
    pub fn bvh(&self) -> &Bvh {
        self.bvh.get_or_init(|| Bvh::build(self.to_primitives()))
    }

    fn triangle_from_indices(&self, tri: [u32; 3]) -> Option<[DVec3; 3]> {
        Some([
            *self.positions.get(tri[0] as usize)?,
            *self.positions.get(tri[1] as usize)?,
            *self.positions.get(tri[2] as usize)?,
        ])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn quad() -> TriMesh {
        TriMesh::new(
            vec![
                DVec3::new(0.0, 0.0, 0.0),
                DVec3::new(1.0, 0.0, 0.0),
                DVec3::new(1.0, 1.0, 0.0),
                DVec3::new(0.0, 1.0, 0.0),
            ],
            vec![[0, 1, 2], [0, 2, 3]],
        )
        .expect("valid mesh")
    }

    #[test]
    fn rejects_bad_indices_and_non_finite() {
        assert!(matches!(
            TriMesh::new(vec![DVec3::zero()], vec![[0, 1, 2]]),
            Err(ContactError::IndexOutOfRange { index: 1, count: 1 })
        ));
        assert!(matches!(
            TriMesh::new(vec![DVec3::new(f64::NAN, 0.0, 0.0)], vec![]),
            Err(ContactError::NonFinite { .. })
        ));
    }

    #[test]
    fn accessors_and_bounds() {
        let mesh = quad();
        assert_eq!(mesh.triangle_count(), 2);
        assert_eq!(mesh.triangle(0).unwrap()[2], DVec3::new(1.0, 1.0, 0.0));
        assert!(mesh.triangle(9).is_none());
        let bounds = mesh.bounds();
        assert_eq!(bounds.max, DVec3::new(1.0, 1.0, 0.0));
        assert_eq!(mesh.to_primitives().len(), 2);
    }

    #[test]
    fn empty_mesh_is_empty() {
        let mesh = TriMesh::default();
        assert!(mesh.bounds().is_empty());
        assert!(mesh.bvh().is_empty());
    }
}
