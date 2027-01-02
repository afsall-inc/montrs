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

//! Deterministic uniform-grid spatial hash shared by the particle-based
//! solvers (cloth self-contact, strand interaction, debris queries).
//!
//! The hash is a sorted bucket list rather than a hash map, so neighbour
//! enumeration is a pure function of the input positions: the same points
//! always produce the same candidate lists, in ascending index order, on
//! every platform.
//!
//! ```
//! use montrs_math::DVec3;
//! use montrs_physics::spatial::SpatialHash;
//!
//! let points = vec![DVec3::zero(), DVec3::new(0.05, 0.0, 0.0)];
//! let hash = SpatialHash::build(0.1, &points).expect("valid cell size");
//! let mut out = Vec::new();
//! hash.candidates(DVec3::zero(), 0.1, &mut out);
//! assert_eq!(out, vec![0, 1]);
//! ```

use montrs_math::DVec3;

/// Largest number of cells a single [`SpatialHash::candidates`] query may
/// scan. Queries with a wider footprint return no candidates rather than
/// stalling the simulation.
pub const MAX_QUERY_CELLS: i64 = 4096;

/// Sorted uniform-grid bucket list over a set of points.
#[derive(Clone, Debug, Default)]
pub struct SpatialHash {
    inv_cell: f64,
    entries: Vec<([i64; 3], u32)>,
}

impl SpatialHash {
    /// An empty hash with the given cell size.
    ///
    /// Returns `None` when `cell_size` is not finite and positive.
    pub fn new(cell_size: f64) -> Option<Self> {
        if !cell_size.is_finite() || cell_size <= 0.0 {
            return None;
        }
        Some(Self {
            inv_cell: 1.0 / cell_size,
            entries: Vec::new(),
        })
    }

    /// Build a hash over `positions`.
    ///
    /// Non-finite positions are skipped. Returns `None` when the cell size
    /// is invalid or the slice holds more than `u32::MAX` points.
    pub fn build(cell_size: f64, positions: &[DVec3]) -> Option<Self> {
        let mut hash = Self::new(cell_size)?;
        hash.entries.reserve(positions.len());
        for (index, position) in positions.iter().enumerate() {
            if !position.is_finite() {
                continue;
            }
            let slot = u32::try_from(index).ok()?;
            let key = hash.cell_of(*position);
            hash.entries.push((key, slot));
        }
        hash.entries.sort_unstable();
        Some(hash)
    }

    /// Cell size the hash was built with.
    pub fn cell_size(&self) -> f64 {
        1.0 / self.inv_cell
    }

    /// Number of indexed points.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// `true` when no point was indexed.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Integer cell coordinates of a point. Non-finite components saturate
    /// instead of panicking.
    pub fn cell_of(&self, position: DVec3) -> [i64; 3] {
        [
            (position.x * self.inv_cell).floor() as i64,
            (position.y * self.inv_cell).floor() as i64,
            (position.z * self.inv_cell).floor() as i64,
        ]
    }

    /// Collect every indexed point whose cell overlaps the sphere of
    /// `radius` around `position`.
    ///
    /// The output is cleared first and ends up in ascending index order, so
    /// callers can rely on a stable traversal. The result is a broadphase
    /// candidate list: callers must still test the exact distance.
    pub fn candidates(&self, position: DVec3, radius: f64, out: &mut Vec<u32>) {
        out.clear();
        if self.entries.is_empty()
            || !position.is_finite()
            || !radius.is_finite()
            || radius < 0.0
        {
            return;
        }
        let reach = DVec3::splat(radius);
        let lo = self.cell_of(position - reach);
        let hi = self.cell_of(position + reach);
        let span = hi[0]
            .saturating_sub(lo[0])
            .saturating_add(1)
            .saturating_mul(hi[1].saturating_sub(lo[1]).saturating_add(1))
            .saturating_mul(hi[2].saturating_sub(lo[2]).saturating_add(1));
        if span > MAX_QUERY_CELLS {
            return;
        }
        for i in lo[0]..=hi[0] {
            for j in lo[1]..=hi[1] {
                for k in lo[2]..=hi[2] {
                    let key = [i, j, k];
                    let start =
                        self.entries.partition_point(|entry| entry.0 < key);
                    let mut cursor = start;
                    while cursor < self.entries.len()
                        && self.entries[cursor].0 == key
                    {
                        out.push(self.entries[cursor].1);
                        cursor += 1;
                    }
                }
            }
        }
        out.sort_unstable();
    }

    /// Visit every pair `(i, j)` with `i < j` whose distance is at most
    /// `radius`, passing the squared distance.
    ///
    /// `positions` must be the array the hash was built from; indices that
    /// are out of range or non-finite are skipped. Pairs are visited in
    /// ascending `(i, j)` order.
    pub fn pairs(
        &self,
        positions: &[DVec3],
        radius: f64,
        mut visit: impl FnMut(u32, u32, f64),
    ) {
        if !radius.is_finite() || radius < 0.0 {
            return;
        }
        let limit = radius * radius;
        let mut scratch = Vec::new();
        for (index, position) in positions.iter().enumerate() {
            if !position.is_finite() {
                continue;
            }
            let Ok(i) = u32::try_from(index) else {
                break;
            };
            self.candidates(*position, radius, &mut scratch);
            for &j in &scratch {
                if j <= i {
                    continue;
                }
                let Some(other) = positions.get(j as usize) else {
                    continue;
                };
                let delta = *position - *other;
                let dist_sq = delta.length_squared();
                if dist_sq <= limit {
                    visit(i, j, dist_sq);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn points() -> Vec<DVec3> {
        vec![
            DVec3::new(0.0, 0.0, 0.0),
            DVec3::new(0.05, 0.0, 0.0),
            DVec3::new(5.0, 5.0, 5.0),
            DVec3::new(0.0, 0.05, 0.0),
        ]
    }

    #[test]
    fn rejects_degenerate_cell_size() {
        assert!(SpatialHash::new(0.0).is_none());
        assert!(SpatialHash::new(-1.0).is_none());
        assert!(SpatialHash::new(f64::NAN).is_none());
        assert!(SpatialHash::new(1.0).is_some());
    }

    #[test]
    fn candidates_are_sorted_and_deterministic() {
        let pts = points();
        let hash = SpatialHash::build(0.1, &pts).expect("valid");
        let mut a = Vec::new();
        let mut b = Vec::new();
        hash.candidates(DVec3::zero(), 0.1, &mut a);
        hash.candidates(DVec3::zero(), 0.1, &mut b);
        assert_eq!(a, b);
        assert_eq!(a, vec![0, 1, 3]);
        let mut far = Vec::new();
        hash.candidates(DVec3::new(5.0, 5.0, 5.0), 0.1, &mut far);
        assert_eq!(far, vec![2]);
    }

    #[test]
    fn pairs_visit_each_pair_once() {
        let pts = points();
        let hash = SpatialHash::build(0.1, &pts).expect("valid");
        let mut seen = Vec::new();
        hash.pairs(&pts, 0.1, |i, j, dist_sq| {
            assert!(i < j);
            assert!(dist_sq <= 0.01);
            seen.push((i, j));
        });
        assert_eq!(seen, vec![(0, 1), (0, 3), (1, 3)]);
    }

    #[test]
    fn non_finite_points_are_skipped() {
        let pts = vec![DVec3::new(f64::NAN, 0.0, 0.0), DVec3::zero()];
        let hash = SpatialHash::build(0.5, &pts).expect("valid");
        assert_eq!(hash.len(), 1);
        let mut out = Vec::new();
        hash.candidates(DVec3::zero(), 0.5, &mut out);
        assert_eq!(out, vec![1]);
    }

    #[test]
    fn oversized_queries_return_nothing() {
        let pts = points();
        let hash = SpatialHash::build(0.001, &pts).expect("valid");
        let mut out = Vec::new();
        hash.candidates(DVec3::zero(), 1.0e6, &mut out);
        assert!(out.is_empty());
    }

    #[test]
    fn empty_hash_is_harmless() {
        let hash = SpatialHash::build(1.0, &[]).expect("valid");
        assert!(hash.is_empty());
        let mut out = Vec::new();
        hash.candidates(DVec3::zero(), 1.0, &mut out);
        assert!(out.is_empty());
        hash.pairs(&[], 1.0, |_, _, _| panic!("no pairs expected"));
    }
}
