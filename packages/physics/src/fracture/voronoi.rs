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

//! Voronoi shattering: clip a convex solid into cells around seed points.
//!
//! Each cell is the intersection of the solid with the half-spaces closer to
//! its own seed than to any other seed. Clipping is `O(seeds^2)` plane cuts
//! with the shared [`ConvexSolid::cut`] kernel, so the result is exact for
//! convex inputs and every fragment is convex.

use crate::{
    contact::{geom::Plane, predicates::Tolerance, solid::ConvexSolid},
    fracture::{
        Fragment,
        error::FractureError,
        util::{
            MAX_PIECES, MAX_SEEDS, clip_negative, point_in_convex,
            require_finite, require_positive,
        },
    },
};
use montrs_math::{DVec3, SplitMix64};

/// Generate up to `count` well-spaced seed points inside the box centred at
/// `center` with half extents `half_extents`.
///
/// The generator draws from [`SplitMix64`] seeded with `seed` in a fixed
/// order and rejects points closer than a quarter of the smallest half extent
/// to an earlier point, which keeps the cells from collapsing. When the
/// rejection budget runs out it returns fewer than `count` points.
pub fn seed_points(
    center: DVec3,
    half_extents: DVec3,
    count: usize,
    seed: u64,
) -> Vec<DVec3> {
    let count = count.min(MAX_SEEDS);
    if count == 0 {
        return Vec::new();
    }
    let extents = half_extents.abs();
    let min_extent = extents.x.min(extents.y).min(extents.z).clamp(1e-6, 1.0);
    let min_distance = 0.25 * min_extent;
    let min_distance_sq = min_distance * min_distance;
    let mut rng = SplitMix64::new(seed ^ 0x9E37_79B9_7F4A_7C15);
    let mut points: Vec<DVec3> = Vec::with_capacity(count);
    let mut attempts = 0usize;
    let budget = count * 64;
    while points.len() < count && attempts < budget {
        attempts += 1;
        let candidate = center
            + DVec3::new(
                (rng.next_f64() * 2.0 - 1.0) * extents.x * 0.9,
                (rng.next_f64() * 2.0 - 1.0) * extents.y * 0.9,
                (rng.next_f64() * 2.0 - 1.0) * extents.z * 0.9,
            );
        if points.iter().all(|other| {
            (*other - candidate).length_squared() >= min_distance_sq
        }) {
            points.push(candidate);
        }
    }
    points
}

/// Clip `solid` into Voronoi cells around `seeds`.
///
/// Coincident seeds are tolerated (the zero-length bisector is skipped); cells
/// that end up empty are dropped. Returns [`FractureError::NoFragments`] when
/// no seed produces a cell.
pub fn voronoi_cells(
    solid: &ConvexSolid,
    seeds: &[DVec3],
    tol: &Tolerance,
) -> Result<Vec<ConvexSolid>, FractureError> {
    if seeds.is_empty() {
        return Err(FractureError::Empty { what: "seeds" });
    }
    if seeds.len() > MAX_SEEDS {
        return Err(FractureError::TooManyPieces {
            what: "seeds",
            requested: seeds.len(),
            limit: MAX_SEEDS,
        });
    }
    let volume = solid.volume();
    if !(volume.is_finite() && volume > 0.0) {
        return Err(FractureError::DegenerateSolid);
    }
    for seed in seeds {
        require_finite(*seed, "seed point")?;
    }
    // Drop coincident seeds, keeping the first of each group, so duplicate
    // seeds cannot produce a cell twice.
    let mut unique: Vec<DVec3> = Vec::with_capacity(seeds.len());
    for seed in seeds {
        if unique
            .iter()
            .all(|other| (*other - *seed).length_squared() > 1e-24)
        {
            unique.push(*seed);
        }
    }
    let seeds = unique.as_slice();
    let mut cells = Vec::with_capacity(seeds.len());
    for (index, seed) in seeds.iter().enumerate() {
        let mut cell = Some(solid.clone());
        for (other_index, other) in seeds.iter().enumerate() {
            if index == other_index {
                continue;
            }
            let Some(current) = cell.as_ref() else {
                break;
            };
            let delta = *other - *seed;
            let Some(normal) = delta.try_normalize() else {
                continue;
            };
            let midpoint = (*seed + *other) * 0.5;
            let Some(plane) = Plane::from_point_normal(midpoint, normal) else {
                continue;
            };
            // `normal` points from `seed` toward `other`, so the seed lies on
            // the negative side of the bisector.
            cell = clip_negative(current, &plane, tol);
        }
        if let Some(cell) = cell
            && cell.volume() > 1e-12
        {
            cells.push(cell);
        }
    }
    if cells.is_empty() {
        return Err(FractureError::NoFragments);
    }
    if cells.len() > MAX_PIECES {
        return Err(FractureError::TooManyPieces {
            what: "fragments",
            requested: cells.len(),
            limit: MAX_PIECES,
        });
    }
    Ok(cells)
}

/// Shatter `solid` into up to `pieces` Voronoi fragments.
///
/// Seed points are drawn inside the solid's bounds and filtered so they lie
/// inside the solid; `pieces == 1` returns the untouched solid as one
/// fragment. The same `seed` always yields the same fragments.
pub fn voronoi_fracture(
    solid: &ConvexSolid,
    pieces: usize,
    density: f64,
    seed: u64,
) -> Result<Vec<Fragment>, FractureError> {
    require_positive(density, "density")?;
    if pieces == 0 {
        return Err(FractureError::TooManyPieces {
            what: "pieces",
            requested: 0,
            limit: MAX_SEEDS,
        });
    }
    if pieces > MAX_SEEDS {
        return Err(FractureError::TooManyPieces {
            what: "pieces",
            requested: pieces,
            limit: MAX_SEEDS,
        });
    }
    let volume = solid.volume();
    if !(volume.is_finite() && volume > 0.0) {
        return Err(FractureError::DegenerateSolid);
    }
    if pieces == 1 {
        return Ok(vec![Fragment::new(solid.clone(), density)?]);
    }
    let tol = Tolerance::default();
    let bounds = solid.bounds();
    let center = bounds.center();
    let extents = bounds.half_extents();
    let mut candidates = seed_points(center, extents, pieces, seed);
    candidates.retain(|point| point_in_convex(solid, *point, &tol));
    if candidates.is_empty() {
        candidates.push(center);
    }
    let cells = voronoi_cells(solid, &candidates, &tol)?;
    let mut fragments = Vec::with_capacity(cells.len());
    for cell in cells {
        fragments.push(Fragment::new(cell, density)?);
    }
    Ok(fragments)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fracture::{conserves_volume, total_volume};

    fn cube() -> ConvexSolid {
        ConvexSolid::from_box(DVec3::splat(1.0)).unwrap()
    }

    #[test]
    fn seeds_are_deterministic_and_well_spaced() {
        let center = DVec3::new(1.0, 2.0, 3.0);
        let extents = DVec3::splat(0.5);
        let a = seed_points(center, extents, 8, 42);
        let b = seed_points(center, extents, 8, 42);
        assert_eq!(a, b);
        assert_eq!(a.len(), 8);
        assert_ne!(a, seed_points(center, extents, 8, 43));
        for point in &a {
            assert!((point.x - center.x).abs() <= 0.45);
            assert!((point.y - center.y).abs() <= 0.45);
            assert!((point.z - center.z).abs() <= 0.45);
        }
        for i in 0..a.len() {
            for j in (i + 1)..a.len() {
                assert!((a[i] - a[j]).length() > 0.05);
            }
        }
        assert!(seed_points(center, extents, 0, 1).is_empty());
    }

    #[test]
    fn cells_partition_the_cube() {
        let solid = cube();
        let seeds = vec![
            DVec3::new(-0.5, -0.5, -0.5),
            DVec3::new(0.5, -0.5, 0.5),
            DVec3::new(0.0, 0.5, 0.0),
            DVec3::new(0.5, 0.5, -0.5),
        ];
        let cells =
            voronoi_cells(&solid, &seeds, &Tolerance::default()).unwrap();
        assert_eq!(cells.len(), 4);
        let total: f64 = cells.iter().map(|cell| cell.volume()).sum();
        assert!((total - 8.0).abs() < 1e-9, "total volume {total}");
        for cell in &cells {
            assert!(cell.volume() > 0.0);
            assert!(cell.centroid().is_finite());
        }
        // Coincident seeds do not panic or produce degenerate cells.
        let duplicate = vec![DVec3::zero(), DVec3::zero()];
        let cells =
            voronoi_cells(&solid, &duplicate, &Tolerance::default()).unwrap();
        assert_eq!(cells.len(), 1);
        assert!((cells[0].volume() - 8.0).abs() < 1e-9);
    }

    #[test]
    fn voronoi_fracture_conserves_volume_and_is_deterministic() {
        let solid = cube();
        let a = voronoi_fracture(&solid, 10, 2500.0, 7).unwrap();
        let b = voronoi_fracture(&solid, 10, 2500.0, 7).unwrap();
        assert_eq!(a.len(), b.len());
        for (x, y) in a.iter().zip(&b) {
            assert_eq!(x.centroid, y.centroid);
            assert_eq!(x.volume.to_bits(), y.volume.to_bits());
        }
        assert!(a.len() > 1);
        assert!(conserves_volume(8.0, &a, 1e-6));
        assert!((total_volume(&a) - 8.0).abs() < 1e-6);
        for fragment in &a {
            assert!(fragment.volume > 0.0);
            assert!(fragment.mass > 0.0);
            assert!(fragment.radius() > 0.0);
        }
        // One piece keeps the solid whole.
        let single = voronoi_fracture(&solid, 1, 2500.0, 7).unwrap();
        assert_eq!(single.len(), 1);
        assert!((single[0].volume - 8.0).abs() < 1e-9);
        // Different seeds give a different partition.
        let c = voronoi_fracture(&solid, 10, 2500.0, 8).unwrap();
        assert_ne!(
            a.iter().map(|f| f.centroid).collect::<Vec<_>>(),
            c.iter().map(|f| f.centroid).collect::<Vec<_>>()
        );
        // Invalid inputs.
        assert!(voronoi_fracture(&solid, 0, 2500.0, 1).is_err());
        assert!(voronoi_fracture(&solid, 1, 0.0, 1).is_err());
        assert!(voronoi_fracture(&solid, MAX_SEEDS + 1, 1.0, 1).is_err());
        assert!(voronoi_cells(&solid, &[], &Tolerance::default()).is_err());
        assert!(
            voronoi_cells(
                &solid,
                &[DVec3::new(f64::NAN, 0.0, 0.0)],
                &Tolerance::default()
            )
            .is_err()
        );
        assert!(matches!(
            voronoi_cells(
                &ConvexSolid::default(),
                &[DVec3::zero()],
                &Tolerance::default()
            ),
            Err(FractureError::DegenerateSolid)
        ));
    }
}
