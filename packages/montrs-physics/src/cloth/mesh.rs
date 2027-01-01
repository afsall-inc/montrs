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

//! Rest-state cloth mesh: vertices, triangles, inverse masses and the
//! derived edge and bending topology both cloth solvers build constraints
//! from.

use montrs_math::DVec3;

/// Everything that can go wrong while building or editing a cloth mesh.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ClothError {
    /// The mesh has no vertices.
    #[error("cloth mesh needs at least one vertex")]
    EmptyMesh,
    /// The mesh has no triangles.
    #[error("cloth mesh needs at least one triangle")]
    NoTriangles,
    /// `inv_mass` did not have one entry per vertex.
    #[error("inverse-mass array must have one entry per vertex")]
    MismatchedLengths,
    /// A vertex position was not finite.
    #[error("vertex positions must be finite")]
    NonFinitePosition,
    /// An inverse mass was negative or not finite.
    #[error("inverse masses must be finite and non-negative")]
    InvalidMass,
    /// A triangle referenced a vertex that does not exist.
    #[error(
        "triangle {triangle} references vertex {vertex}, which is out of range"
    )]
    BadTriangleIndex {
        /// Index of the offending triangle.
        triangle: usize,
        /// The out-of-range vertex index.
        vertex: u32,
    },
    /// A triangle repeated a vertex.
    #[error("triangle {0} repeats a vertex")]
    DegenerateTriangle(usize),
    /// A grid needs at least two vertices per side.
    #[error("a cloth grid needs at least 2 x 2 vertices")]
    GridTooSmall,
    /// Grid spacing was not finite and positive.
    #[error("grid spacing must be finite and positive")]
    InvalidSpacing,
    /// A mass or radius was not finite and positive.
    #[error("mass and radius must be finite and positive")]
    InvalidMassValue,
    /// The requested icosphere subdivision was too large.
    #[error("icosphere subdivisions must be at most 4")]
    TooManySubdivisions,
    /// A vertex index was out of range.
    #[error("vertex {0} is out of range")]
    BadVertex(u32),
    /// A cloth parameter was out of range.
    #[error("cloth parameters must be finite and within range")]
    InvalidParams,
    /// A collider was degenerate.
    #[error("collider geometry must be finite and non-degenerate")]
    InvalidCollider,
    /// A seam referenced a vertex that does not exist.
    #[error("seam endpoints must be distinct existing vertices")]
    InvalidSeam,
    /// A chamber referenced no triangles.
    #[error("a chamber needs at least one triangle")]
    EmptyChamber,
    /// A chamber referenced a vertex that does not exist.
    #[error("chamber triangle {0} references an unknown vertex")]
    BadChamberTriangle(usize),
    /// A checkpoint payload was not produced by this solver.
    #[error("checkpoint payload is not a cloth checkpoint")]
    BadCheckpoint,
    /// A checkpoint referenced more data than it carried.
    #[error("checkpoint payload is truncated or over-long")]
    BadCheckpointLength,
}

/// An interior edge together with the two vertices opposite to it.
///
/// `a`/`b` are the shared edge (with `a < b`); `c` belongs to the triangle on
/// one side and `d` to the triangle on the other.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EdgeOpposite {
    /// First edge vertex.
    pub a: u32,
    /// Second edge vertex.
    pub b: u32,
    /// Opposite vertex of the first adjacent triangle.
    pub c: u32,
    /// Opposite vertex of the second adjacent triangle.
    pub d: u32,
}

/// Immutable rest-state description of a piece of cloth.
#[derive(Clone, Debug, PartialEq)]
pub struct ClothMesh {
    positions: Vec<DVec3>,
    triangles: Vec<[u32; 3]>,
    inv_mass: Vec<f64>,
}

impl ClothMesh {
    /// Build a mesh from raw parts, validating every field.
    pub fn from_parts(
        positions: Vec<DVec3>,
        triangles: Vec<[u32; 3]>,
        inv_mass: Vec<f64>,
    ) -> Result<Self, ClothError> {
        if positions.is_empty() {
            return Err(ClothError::EmptyMesh);
        }
        if triangles.is_empty() {
            return Err(ClothError::NoTriangles);
        }
        if inv_mass.len() != positions.len() {
            return Err(ClothError::MismatchedLengths);
        }
        if positions.iter().any(|p| !p.is_finite()) {
            return Err(ClothError::NonFinitePosition);
        }
        if inv_mass.iter().any(|m| !m.is_finite() || *m < 0.0) {
            return Err(ClothError::InvalidMass);
        }
        let count = positions.len() as u32;
        for (index, tri) in triangles.iter().enumerate() {
            for &vertex in tri {
                if vertex >= count {
                    return Err(ClothError::BadTriangleIndex {
                        triangle: index,
                        vertex,
                    });
                }
            }
            if tri[0] == tri[1] || tri[1] == tri[2] || tri[0] == tri[2] {
                return Err(ClothError::DegenerateTriangle(index));
            }
        }
        Ok(Self {
            positions,
            triangles,
            inv_mass,
        })
    }

    /// A regular `nx` by `ny` grid of quads in the `XY` plane.
    ///
    /// Vertex `(i, j)` sits at `(i * spacing, -j * spacing, 0)`, so pinning
    /// row `j = 0` hangs the sheet downwards. Every vertex carries `mass`.
    pub fn grid(
        nx: usize,
        ny: usize,
        spacing: f64,
        mass: f64,
    ) -> Result<Self, ClothError> {
        if nx < 2 || ny < 2 {
            return Err(ClothError::GridTooSmall);
        }
        if !spacing.is_finite() || spacing <= 0.0 {
            return Err(ClothError::InvalidSpacing);
        }
        if !mass.is_finite() || mass <= 0.0 {
            return Err(ClothError::InvalidMassValue);
        }
        let mut positions = Vec::with_capacity(nx * ny);
        for j in 0..ny {
            for i in 0..nx {
                positions.push(DVec3::new(
                    i as f64 * spacing,
                    -(j as f64) * spacing,
                    0.0,
                ));
            }
        }
        let mut triangles = Vec::with_capacity((nx - 1) * (ny - 1) * 2);
        for j in 0..(ny - 1) {
            for i in 0..(nx - 1) {
                let v00 = (j * nx + i) as u32;
                let v10 = (j * nx + i + 1) as u32;
                let v01 = ((j + 1) * nx + i) as u32;
                let v11 = ((j + 1) * nx + i + 1) as u32;
                triangles.push([v00, v01, v10]);
                triangles.push([v10, v01, v11]);
            }
        }
        let inv_mass = vec![1.0 / mass; positions.len()];
        Self::from_parts(positions, triangles, inv_mass)
    }

    /// A closed icosphere, used for inflatable chambers and pressure tests.
    ///
    /// `subdivisions` must be at most 4. Every vertex carries `mass`.
    pub fn icosphere(
        radius: f64,
        subdivisions: u32,
        mass: f64,
    ) -> Result<Self, ClothError> {
        if !radius.is_finite() || radius <= 0.0 {
            return Err(ClothError::InvalidMassValue);
        }
        if !mass.is_finite() || mass <= 0.0 {
            return Err(ClothError::InvalidMassValue);
        }
        if subdivisions > 4 {
            return Err(ClothError::TooManySubdivisions);
        }
        let t = (1.0 + 5.0_f64.sqrt()) / 2.0;
        let raw = [
            (-1.0, t, 0.0),
            (1.0, t, 0.0),
            (-1.0, -t, 0.0),
            (1.0, -t, 0.0),
            (0.0, -1.0, t),
            (0.0, 1.0, t),
            (0.0, -1.0, -t),
            (0.0, 1.0, -t),
            (t, 0.0, -1.0),
            (t, 0.0, 1.0),
            (-t, 0.0, -1.0),
            (-t, 0.0, 1.0),
        ];
        let mut positions: Vec<DVec3> = raw
            .iter()
            .map(|&(x, y, z)| DVec3::new(x, y, z).normalize_or_zero() * radius)
            .collect();
        let mut triangles: Vec<[u32; 3]> = vec![
            [0, 11, 5],
            [0, 5, 1],
            [0, 1, 7],
            [0, 7, 10],
            [0, 10, 11],
            [1, 5, 9],
            [5, 11, 4],
            [11, 10, 2],
            [10, 7, 6],
            [7, 1, 8],
            [3, 9, 4],
            [3, 4, 2],
            [3, 2, 6],
            [3, 6, 8],
            [3, 8, 9],
            [4, 9, 5],
            [2, 4, 11],
            [6, 2, 10],
            [8, 6, 7],
            [9, 8, 1],
        ];
        for _ in 0..subdivisions {
            let mut cache: Vec<([u32; 2], u32)> = Vec::new();
            let mut next = Vec::with_capacity(triangles.len() * 4);
            for tri in &triangles {
                let mut mid = |a: u32,
                               b: u32,
                               cache: &mut Vec<([u32; 2], u32)>|
                 -> u32 {
                    let key = if a < b { [a, b] } else { [b, a] };
                    match cache.binary_search_by(|entry| entry.0.cmp(&key)) {
                        Ok(found) => cache[found].1,
                        Err(slot) => {
                            let index = positions.len() as u32;
                            let pa = positions[a as usize];
                            let pb = positions[b as usize];
                            positions.push(
                                ((pa + pb) * 0.5).normalize_or_zero() * radius,
                            );
                            cache.insert(slot, (key, index));
                            index
                        }
                    }
                };
                let ab = mid(tri[0], tri[1], &mut cache);
                let bc = mid(tri[1], tri[2], &mut cache);
                let ca = mid(tri[2], tri[0], &mut cache);
                next.push([tri[0], ab, ca]);
                next.push([tri[1], bc, ab]);
                next.push([tri[2], ca, bc]);
                next.push([ab, bc, ca]);
            }
            triangles = next;
        }
        let inv_mass = vec![1.0 / mass; positions.len()];
        Self::from_parts(positions, triangles, inv_mass)
    }

    /// Number of vertices.
    pub fn vertex_count(&self) -> usize {
        self.positions.len()
    }

    /// Number of triangles.
    pub fn triangle_count(&self) -> usize {
        self.triangles.len()
    }

    /// Rest positions.
    pub fn positions(&self) -> &[DVec3] {
        &self.positions
    }

    /// Triangle index triples.
    pub fn triangles(&self) -> &[[u32; 3]] {
        &self.triangles
    }

    /// Per-vertex inverse masses; `0` marks a pinned vertex.
    pub fn inv_mass(&self) -> &[f64] {
        &self.inv_mass
    }

    /// Rest position of a vertex, or `None` when out of range.
    pub fn rest_position(&self, index: u32) -> Option<DVec3> {
        self.positions.get(index as usize).copied()
    }

    /// Inverse mass of a vertex, or `None` when out of range.
    pub fn inv_mass_of(&self, index: u32) -> Option<f64> {
        self.inv_mass.get(index as usize).copied()
    }

    /// Pin or unpin a vertex by setting its inverse mass to `0` or to
    /// `1 / mass`.
    pub fn set_pinned(
        &mut self,
        index: u32,
        pinned: bool,
        mass: f64,
    ) -> Result<(), ClothError> {
        let slot = self
            .inv_mass
            .get_mut(index as usize)
            .ok_or(ClothError::BadVertex(index))?;
        if pinned {
            *slot = 0.0;
        } else {
            if !mass.is_finite() || mass <= 0.0 {
                return Err(ClothError::InvalidMassValue);
            }
            *slot = 1.0 / mass;
        }
        Ok(())
    }

    /// Unique undirected edges, sorted, with `a < b`.
    pub fn edges(&self) -> Vec<[u32; 2]> {
        let mut edges = Vec::with_capacity(self.triangles.len() * 3);
        for tri in &self.triangles {
            edges.push(ordered(tri[0], tri[1]));
            edges.push(ordered(tri[1], tri[2]));
            edges.push(ordered(tri[2], tri[0]));
        }
        edges.sort_unstable();
        edges.dedup();
        edges
    }

    /// Interior edges with their two opposite vertices, sorted by edge.
    ///
    /// Boundary edges (only one adjacent triangle) are skipped.
    pub fn edge_opposites(&self) -> Vec<EdgeOpposite> {
        let mut records: Vec<([u32; 2], u32)> =
            Vec::with_capacity(self.triangles.len() * 3);
        for tri in &self.triangles {
            records.push((ordered(tri[0], tri[1]), tri[2]));
            records.push((ordered(tri[1], tri[2]), tri[0]));
            records.push((ordered(tri[2], tri[0]), tri[1]));
        }
        records.sort_unstable();
        let mut out = Vec::new();
        let mut cursor = 0usize;
        while cursor < records.len() {
            let edge = records[cursor].0;
            let mut opposite: Vec<u32> = Vec::with_capacity(2);
            while cursor < records.len() && records[cursor].0 == edge {
                let candidate = records[cursor].1;
                if !opposite.contains(&candidate) {
                    opposite.push(candidate);
                }
                cursor += 1;
            }
            if opposite.len() == 2 {
                out.push(EdgeOpposite {
                    a: edge[0],
                    b: edge[1],
                    c: opposite[0],
                    d: opposite[1],
                });
            }
        }
        out
    }

    /// Signed volume enclosed by the mesh, from the divergence theorem.
    ///
    /// Only meaningful for closed, consistently wound meshes.
    pub fn rest_volume(&self) -> f64 {
        let mut volume = 0.0;
        for tri in &self.triangles {
            let a = self.positions[tri[0] as usize];
            let b = self.positions[tri[1] as usize];
            let c = self.positions[tri[2] as usize];
            volume += a.dot(b.cross(c)) / 6.0;
        }
        volume
    }
}

fn ordered(a: u32, b: u32) -> [u32; 2] {
    if a < b { [a, b] } else { [b, a] }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grid_topology_is_consistent() {
        let mesh = ClothMesh::grid(4, 3, 0.1, 0.01).expect("valid grid");
        assert_eq!(mesh.vertex_count(), 12);
        assert_eq!(mesh.triangle_count(), 12);
        // A 4x3 grid has 3x2 quads: 6 diagonals, 3 interior horizontal and
        // 4 interior vertical edges are shared by two triangles.
        assert_eq!(mesh.edge_opposites().len(), 13);
        // 9 horizontal + 8 vertical + 6 diagonal edges.
        assert_eq!(mesh.edges().len(), 23);
        assert!((mesh.rest_volume()).abs() < 1e-12, "flat sheet");
    }

    #[test]
    fn grid_rejects_degenerate_sizes() {
        assert_eq!(
            ClothMesh::grid(1, 4, 0.1, 0.01).unwrap_err(),
            ClothError::GridTooSmall
        );
        assert_eq!(
            ClothMesh::grid(4, 4, 0.0, 0.01).unwrap_err(),
            ClothError::InvalidSpacing
        );
        assert_eq!(
            ClothMesh::grid(4, 4, 0.1, -1.0).unwrap_err(),
            ClothError::InvalidMassValue
        );
    }

    #[test]
    fn from_parts_validates() {
        let p = vec![DVec3::zero(), DVec3::new(1.0, 0.0, 0.0)];
        assert_eq!(
            ClothMesh::from_parts(Vec::new(), vec![[0, 1, 2]], vec![1.0])
                .unwrap_err(),
            ClothError::EmptyMesh
        );
        assert_eq!(
            ClothMesh::from_parts(p.clone(), Vec::new(), vec![1.0, 1.0])
                .unwrap_err(),
            ClothError::NoTriangles
        );
        assert_eq!(
            ClothMesh::from_parts(p.clone(), vec![[0, 1, 2]], vec![1.0, 1.0])
                .unwrap_err(),
            ClothError::BadTriangleIndex {
                triangle: 0,
                vertex: 2
            }
        );
        assert_eq!(
            ClothMesh::from_parts(p.clone(), vec![[0, 1, 1]], vec![1.0, 1.0])
                .unwrap_err(),
            ClothError::DegenerateTriangle(0)
        );
        assert_eq!(
            ClothMesh::from_parts(p.clone(), vec![[0, 1, 0]], vec![1.0, -1.0])
                .unwrap_err(),
            ClothError::InvalidMass
        );
        assert!(
            ClothMesh::from_parts(p, vec![[0, 1, 0]], vec![1.0, 1.0]).is_err()
        );
    }

    #[test]
    fn icosphere_volume_matches_sphere() {
        let mesh = ClothMesh::icosphere(1.0, 2, 0.01).expect("valid");
        let expected = 4.0 / 3.0 * std::f64::consts::PI;
        let volume = mesh.rest_volume();
        assert!(
            (volume - expected).abs() < 0.05 * expected,
            "volume {volume} vs {expected}"
        );
        // Every edge of a closed mesh is interior.
        assert_eq!(mesh.edge_opposites().len(), mesh.edges().len());
    }

    #[test]
    fn icosphere_rejects_too_many_subdivisions() {
        assert_eq!(
            ClothMesh::icosphere(1.0, 5, 0.01).unwrap_err(),
            ClothError::TooManySubdivisions
        );
    }

    #[test]
    fn pinning_updates_inverse_mass() {
        let mut mesh = ClothMesh::grid(2, 2, 0.1, 0.5).expect("valid");
        mesh.set_pinned(0, true, 0.5).expect("in range");
        assert_eq!(mesh.inv_mass_of(0), Some(0.0));
        mesh.set_pinned(0, false, 0.5).expect("in range");
        assert_eq!(mesh.inv_mass_of(0), Some(2.0));
        assert_eq!(
            mesh.set_pinned(9, true, 0.5).unwrap_err(),
            ClothError::BadVertex(9)
        );
        assert!(mesh.set_pinned(0, false, 0.0).is_err());
    }
}
