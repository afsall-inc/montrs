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

//! Ceramic shattering: radial shards around an impact on a plate.
//!
//! The seeds sit on concentric rings around the impact point in the plate
//! plane (the axis of the solid's smallest extent), with a seed at the impact
//! itself. Feeding those seeds to the Voronoi clipper yields small chips at
//! the centre and progressively larger shards toward the rim, which is the
//! characteristic brittle plate pattern.

use crate::{
    contact::{geom::Plane, predicates::Tolerance, solid::ConvexSolid},
    fracture::{
        Fragment,
        error::FractureError,
        util::{
            MAX_SEEDS, point_in_convex, require_finite, require_in_range,
            require_positive,
        },
        voronoi::voronoi_cells,
    },
};
use montrs_math::{DVec3, SplitMix64};
use std::f64::consts::TAU;

/// Parameters of a ceramic plate shatter.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CeramicParams {
    /// Number of shards around the impact; the total piece count is close to
    /// this value.
    pub shards: usize,
    /// Number of concentric seed rings.
    pub rings: usize,
    /// Relative jitter applied to ring radii and angles, in `[0, 1]`.
    pub jitter: f64,
    /// Material density in kilograms per cubic metre.
    pub density: f64,
    /// Seed for the deterministic jitter.
    pub seed: u64,
}

impl Default for CeramicParams {
    fn default() -> Self {
        Self {
            shards: 14,
            rings: 3,
            jitter: 0.25,
            density: 2300.0,
            seed: 1,
        }
    }
}

impl CeramicParams {
    /// Validate every field.
    pub fn validate(&self) -> Result<(), FractureError> {
        if self.shards == 0 || self.shards > MAX_SEEDS {
            return Err(FractureError::TooManyPieces {
                what: "shards",
                requested: self.shards,
                limit: MAX_SEEDS,
            });
        }
        if self.rings == 0 || self.rings > 8 {
            return Err(FractureError::TooManyPieces {
                what: "rings",
                requested: self.rings,
                limit: 8,
            });
        }
        require_in_range(self.jitter, "jitter", 0.0, 1.0)?;
        require_positive(self.density, "density")?;
        Ok(())
    }
}

/// Axis of the solid's smallest extent; the plate normal for a flat plate.
pub(crate) fn plate_normal(solid: &ConvexSolid) -> DVec3 {
    let extents = solid.bounds().half_extents();
    if extents.x <= extents.y && extents.x <= extents.z {
        DVec3::new(1.0, 0.0, 0.0)
    } else if extents.y <= extents.z {
        DVec3::new(0.0, 1.0, 0.0)
    } else {
        DVec3::new(0.0, 0.0, 1.0)
    }
}

/// Orthonormal basis `(u, v)` spanning the plane with normal `normal`.
pub(crate) fn plane_basis(normal: DVec3) -> (DVec3, DVec3) {
    let reference = if normal.x.abs() < 0.9 {
        DVec3::new(1.0, 0.0, 0.0)
    } else {
        DVec3::new(0.0, 1.0, 0.0)
    };
    let u = normal
        .cross(reference)
        .try_normalize()
        .unwrap_or(DVec3::new(1.0, 0.0, 0.0));
    let v = normal.cross(u);
    (u, v)
}

/// Shatter a plate-like solid around `impact`.
///
/// `impact` must be finite and lie inside (or on) the solid. Returns at least
/// one fragment and never more than [`MAX_SEEDS`] + 1; the fragments partition
/// the solid.
pub fn shatter_ceramic(
    solid: &ConvexSolid,
    impact: DVec3,
    params: &CeramicParams,
) -> Result<Vec<Fragment>, FractureError> {
    params.validate()?;
    require_finite(impact, "impact point")?;
    let volume = solid.volume();
    if !(volume.is_finite() && volume > 0.0) {
        return Err(FractureError::DegenerateSolid);
    }
    let tol = Tolerance::default();
    if !point_in_convex(solid, impact, &tol) {
        return Err(FractureError::ImpactOutside);
    }
    let bounds = solid.bounds();
    let center = bounds.center();
    let half = bounds.half_extents();
    let normal = plate_normal(solid);
    let (u, v) = plane_basis(normal);
    let planar_extent = {
        let along_u =
            (half.x * u.x).abs() + (half.y * u.y).abs() + (half.z * u.z).abs();
        let along_v =
            (half.x * v.x).abs() + (half.y * v.y).abs() + (half.z * v.z).abs();
        along_u.min(along_v).max(1e-6)
    };
    let reach = planar_extent * 1.6;
    let mut rng = SplitMix64::new(params.seed ^ 0xCE_4A_4D_49_43);
    let mut seeds: Vec<DVec3> = vec![impact];
    let rings = params.rings.max(1);
    for ring in 1..=rings {
        let fraction = ring as f64 / rings as f64;
        let ring_radius = reach * fraction.powf(0.8);
        let count =
            ((params.shards as f64) * fraction).ceil().max(3.0) as usize;
        let phase = rng.next_f64() * TAU;
        for slot in 0..count {
            let angle = phase
                + TAU * slot as f64 / count as f64
                + (rng.next_f64() - 0.5) * params.jitter * TAU / count as f64;
            let radius = ring_radius
                * (1.0 + (rng.next_f64() - 0.5) * params.jitter * 0.5);
            let point = impact
                + (u * angle.cos() + v * angle.sin()) * radius
                + normal * (rng.next_f64() - 0.5) * half.dot(normal) * 0.2;
            if point_in_convex(solid, point, &tol) && seeds.len() < MAX_SEEDS {
                seeds.push(point);
            }
        }
    }
    if seeds.len() == 1 {
        // A tiny impact still yields the seed cell: fall back to the centroid
        // projected on the plate so the clipper has something to cut with.
        let fallback = impact + (center - impact) * 0.5;
        if fallback.is_finite() && (fallback - impact).length() > 1e-9 {
            seeds.push(fallback);
        }
    }
    let cells = voronoi_cells(solid, &seeds, &tol)?;
    let mut fragments = Vec::with_capacity(cells.len());
    for cell in cells {
        fragments.push(Fragment::new(cell, params.density)?);
    }
    Ok(fragments)
}

/// Plane helper exposed for tests and callers that want the plate normal.
pub fn plate_plane(solid: &ConvexSolid) -> Option<Plane> {
    let center = solid.bounds().center();
    Plane::from_point_normal(center, plate_normal(solid))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fracture::conserves_volume;

    fn plate() -> ConvexSolid {
        ConvexSolid::from_box(DVec3::new(0.5, 0.01, 0.35)).unwrap()
    }

    #[test]
    fn ceramic_impact_produces_radial_shards() {
        let solid = plate();
        let params = CeramicParams::default();
        let fragments =
            shatter_ceramic(&solid, DVec3::new(0.05, 0.0, 0.02), &params)
                .unwrap();
        assert!(fragments.len() >= 3, "only {} fragments", fragments.len());
        assert!(fragments.len() <= MAX_SEEDS);
        assert!(conserves_volume(solid.volume(), &fragments, 1e-6));
        // Every fragment is finite, has positive mass and lies inside bounds.
        let bounds = solid.bounds();
        for fragment in &fragments {
            assert!(fragment.volume > 0.0);
            assert!(fragment.mass > 0.0);
            assert!(fragment.centroid.is_finite());
            assert!(bounds.expanded(1e-6).contains_point(fragment.centroid));
        }
        // Deterministic.
        let again =
            shatter_ceramic(&solid, DVec3::new(0.05, 0.0, 0.02), &params)
                .unwrap();
        assert_eq!(fragments.len(), again.len());
        for (a, b) in fragments.iter().zip(&again) {
            assert_eq!(a.volume.to_bits(), b.volume.to_bits());
        }
        // A different seed changes the pattern.
        let other = shatter_ceramic(
            &solid,
            DVec3::new(0.05, 0.0, 0.02),
            &CeramicParams { seed: 9, ..params },
        )
        .unwrap();
        assert_ne!(fragments.len(), 0);
        assert!(other.iter().any(|f| {
            !fragments
                .iter()
                .any(|g| (g.centroid - f.centroid).length() < 1e-12)
        }));
    }

    #[test]
    fn ceramic_rejects_bad_inputs() {
        let solid = plate();
        let params = CeramicParams::default();
        assert!(matches!(
            shatter_ceramic(&solid, DVec3::new(5.0, 0.0, 0.0), &params),
            Err(FractureError::ImpactOutside)
        ));
        assert!(matches!(
            shatter_ceramic(&solid, DVec3::new(f64::NAN, 0.0, 0.0), &params),
            Err(FractureError::NonFinite { .. })
        ));
        assert!(
            shatter_ceramic(
                &solid,
                DVec3::zero(),
                &CeramicParams {
                    shards: 0,
                    ..params
                }
            )
            .is_err()
        );
        assert!(
            shatter_ceramic(
                &solid,
                DVec3::zero(),
                &CeramicParams { rings: 0, ..params }
            )
            .is_err()
        );
        assert!(
            shatter_ceramic(
                &solid,
                DVec3::zero(),
                &CeramicParams {
                    jitter: 2.0,
                    ..params
                }
            )
            .is_err()
        );
        assert!(
            shatter_ceramic(
                &solid,
                DVec3::zero(),
                &CeramicParams {
                    density: -1.0,
                    ..params
                }
            )
            .is_err()
        );
        assert!(plate_plane(&solid).is_some());
        assert!(plate_plane(&ConvexSolid::default()).is_some());
    }
}
