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

//! Glass shattering: radial cracks plus concentric rings around an impact.
//!
//! Glass panes crack into wedges radiating from the impact, subdivided by
//! concentric ring cracks. The pattern is represented by the seed layout (one
//! seed per radial/ring intersection plus the impact itself) fed to the
//! Voronoi clipper, and exposed as the radial crack directions and ring radii
//! so renderers can draw the crack lines.

use crate::{
    contact::{predicates::Tolerance, solid::ConvexSolid},
    fracture::{
        Fragment,
        ceramic::{plane_basis, plate_normal},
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

/// Parameters of a glass pane shatter.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GlassParams {
    /// Number of radial cracks, in `3..=24`.
    pub radial_cracks: usize,
    /// Number of concentric ring cracks, in `1..=8`.
    pub ring_cracks: usize,
    /// Relative jitter applied to angles and radii, in `[0, 1]`.
    pub jitter: f64,
    /// Material density in kilograms per cubic metre.
    pub density: f64,
    /// Seed for the deterministic jitter.
    pub seed: u64,
}

impl Default for GlassParams {
    fn default() -> Self {
        Self {
            radial_cracks: 9,
            ring_cracks: 3,
            jitter: 0.2,
            density: 2500.0,
            seed: 3,
        }
    }
}

impl GlassParams {
    /// Validate every field.
    pub fn validate(&self) -> Result<(), FractureError> {
        if !(3..=24).contains(&self.radial_cracks) {
            return Err(FractureError::OutOfRange {
                what: "radial cracks",
                value: self.radial_cracks as f64,
                min: 3.0,
                max: 24.0,
            });
        }
        if !(1..=8).contains(&self.ring_cracks) {
            return Err(FractureError::OutOfRange {
                what: "ring cracks",
                value: self.ring_cracks as f64,
                min: 1.0,
                max: 8.0,
            });
        }
        require_in_range(self.jitter, "jitter", 0.0, 1.0)?;
        require_positive(self.density, "density")?;
        Ok(())
    }
}

/// Result of a glass shatter: fragments plus the crack descriptors.
#[derive(Clone, Debug, PartialEq)]
pub struct GlassShatter {
    /// Shards partitioning the pane.
    pub fragments: Vec<Fragment>,
    /// Unit directions of the radial cracks in the plate plane.
    pub radial_directions: Vec<DVec3>,
    /// Radii of the concentric ring cracks in metres.
    pub ring_radii: Vec<f64>,
}

/// Shatter a glass pane around `impact`.
///
/// `impact` must lie inside the pane. The pane plane is the axis of smallest
/// extent. The fragments partition the solid; the radial and ring descriptors
/// are deterministic functions of the parameters.
pub fn shatter_glass(
    solid: &ConvexSolid,
    impact: DVec3,
    params: &GlassParams,
) -> Result<GlassShatter, FractureError> {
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
    let half = bounds.half_extents();
    let normal = plate_normal(solid);
    let (u, v) = plane_basis(normal);
    let along_u =
        (half.x * u.x).abs() + (half.y * u.y).abs() + (half.z * u.z).abs();
    let along_v =
        (half.x * v.x).abs() + (half.y * v.y).abs() + (half.z * v.z).abs();
    let max_radius = along_u.min(along_v).max(1e-6) * 1.8;
    let mut rng = SplitMix64::new(params.seed ^ 0x0047_4C41_5353);
    let radial = params.radial_cracks;
    let rings = params.ring_cracks;
    let base_phase = rng.next_f64() * TAU;
    let mut radial_directions = Vec::with_capacity(radial);
    for slot in 0..radial {
        let angle = base_phase
            + TAU * slot as f64 / radial as f64
            + (rng.next_f64() - 0.5) * params.jitter * TAU / radial as f64
                * 0.5;
        radial_directions.push(u * angle.cos() + v * angle.sin());
    }
    let mut ring_radii = Vec::with_capacity(rings);
    let mut seeds: Vec<DVec3> = vec![impact];
    for ring in 1..=rings {
        let fraction = ring as f64 / rings as f64;
        let base_radius = max_radius * fraction.powf(1.15);
        let ring_radius =
            base_radius * (1.0 + (rng.next_f64() - 0.5) * params.jitter * 0.3);
        ring_radii.push(ring_radius);
        for (slot, direction) in radial_directions.iter().enumerate() {
            let _ = slot;
            let radius = ring_radius
                * (1.0 + (rng.next_f64() - 0.5) * params.jitter * 0.2);
            let point = impact
                + *direction * radius
                + normal * (rng.next_f64() - 0.5) * half.dot(normal) * 0.1;
            if point_in_convex(solid, point, &tol) && seeds.len() < MAX_SEEDS {
                seeds.push(point);
            }
        }
    }
    if seeds.len() < 2 {
        // Very small pane: add an offset seed so at least two shards form.
        let offset = radial_directions[0] * max_radius * 0.25;
        let point = impact + offset;
        if point_in_convex(solid, point, &tol) {
            seeds.push(point);
        }
    }
    let cells = voronoi_cells(solid, &seeds, &tol)?;
    let mut fragments = Vec::with_capacity(cells.len());
    for cell in cells {
        fragments.push(Fragment::new(cell, params.density)?);
    }
    Ok(GlassShatter {
        fragments,
        radial_directions,
        ring_radii,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fracture::conserves_volume;

    fn pane() -> ConvexSolid {
        ConvexSolid::from_box(DVec3::new(0.6, 0.005, 0.4)).unwrap()
    }

    #[test]
    fn glass_shatter_has_radial_and_ring_structure() {
        let solid = pane();
        let params = GlassParams::default();
        let shatter =
            shatter_glass(&solid, DVec3::new(-0.1, 0.0, 0.05), &params)
                .unwrap();
        assert_eq!(shatter.radial_directions.len(), params.radial_cracks);
        assert_eq!(shatter.ring_radii.len(), params.ring_cracks);
        assert!(shatter.ring_radii.windows(2).all(|w| w[0] < w[1]));
        for direction in &shatter.radial_directions {
            assert!((direction.length() - 1.0).abs() < 1e-12);
            assert!(direction.y.abs() < 1e-12);
        }
        assert!(shatter.fragments.len() >= 4);
        assert!(conserves_volume(solid.volume(), &shatter.fragments, 1e-6));
        for fragment in &shatter.fragments {
            assert!(fragment.volume > 0.0);
            assert!(fragment.centroid.is_finite());
        }
        let again = shatter_glass(&solid, DVec3::new(-0.1, 0.0, 0.05), &params)
            .unwrap();
        assert_eq!(shatter, again);
    }

    #[test]
    fn glass_rejects_bad_inputs() {
        let solid = pane();
        let params = GlassParams::default();
        assert!(matches!(
            shatter_glass(&solid, DVec3::new(9.0, 0.0, 0.0), &params),
            Err(FractureError::ImpactOutside)
        ));
        assert!(
            shatter_glass(
                &solid,
                DVec3::zero(),
                &GlassParams {
                    radial_cracks: 2,
                    ..params
                }
            )
            .is_err()
        );
        assert!(
            shatter_glass(
                &solid,
                DVec3::zero(),
                &GlassParams {
                    ring_cracks: 0,
                    ..params
                }
            )
            .is_err()
        );
        assert!(
            shatter_glass(
                &solid,
                DVec3::zero(),
                &GlassParams {
                    jitter: 1.5,
                    ..params
                }
            )
            .is_err()
        );
        assert!(
            shatter_glass(
                &solid,
                DVec3::zero(),
                &GlassParams {
                    density: 0.0,
                    ..params
                }
            )
            .is_err()
        );
        // A tiny radial count still works when jitter is zero.
        let minimal = shatter_glass(
            &solid,
            DVec3::zero(),
            &GlassParams {
                radial_cracks: 3,
                ring_cracks: 1,
                jitter: 0.0,
                ..params
            },
        )
        .unwrap();
        assert!(!minimal.fragments.is_empty());
    }
}
