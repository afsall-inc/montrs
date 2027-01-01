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

//! Wood splintering: grain-aligned long shards.
//!
//! Seeds are laid out on a grid perpendicular to the grain with a random
//! offset along the grain, so Voronoi cells stretch along the fibres and break
//! into long splinters rather than blocky chunks.

use crate::{
    contact::{predicates::Tolerance, solid::ConvexSolid},
    fracture::{
        Fragment,
        ceramic::plane_basis,
        error::FractureError,
        util::{
            MAX_SEEDS, point_in_convex, require_direction, require_in_range,
            require_positive,
        },
        voronoi::voronoi_cells,
    },
};
use montrs_math::{DVec3, SplitMix64};

/// Parameters of a wood splinter.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SplinterParams {
    /// Requested number of splinters, in `1..=MAX_SEEDS`.
    pub splinters: usize,
    /// Material density in kilograms per cubic metre.
    pub density: f64,
    /// Relative jitter of seed positions, in `[0, 1]`.
    pub jitter: f64,
    /// Seed for the deterministic jitter.
    pub seed: u64,
}

impl Default for SplinterParams {
    fn default() -> Self {
        Self {
            splinters: 8,
            density: 650.0,
            jitter: 0.3,
            seed: 5,
        }
    }
}

impl SplinterParams {
    /// Validate every field.
    pub fn validate(&self) -> Result<(), FractureError> {
        if self.splinters == 0 || self.splinters > MAX_SEEDS {
            return Err(FractureError::TooManyPieces {
                what: "splinters",
                requested: self.splinters,
                limit: MAX_SEEDS,
            });
        }
        require_positive(self.density, "density")?;
        require_in_range(self.jitter, "jitter", 0.0, 1.0)?;
        Ok(())
    }
}

/// Split `solid` into grain-aligned splinters along `grain`.
///
/// `grain` is normalised. The fragments partition the solid; the same inputs
/// always produce the same splinters.
pub fn splinter_wood(
    solid: &ConvexSolid,
    grain: DVec3,
    params: &SplinterParams,
) -> Result<Vec<Fragment>, FractureError> {
    params.validate()?;
    let grain = require_direction(grain, "grain")?;
    let volume = solid.volume();
    if !(volume.is_finite() && volume > 0.0) {
        return Err(FractureError::DegenerateSolid);
    }
    if params.splinters == 1 {
        return Ok(vec![Fragment::new(solid.clone(), params.density)?]);
    }
    let bounds = solid.bounds();
    let center = bounds.center();
    let half = bounds.half_extents();
    let (u, v) = plane_basis(grain);
    let extent_u =
        (half.x * u.x).abs() + (half.y * u.y).abs() + (half.z * u.z).abs();
    let extent_v =
        (half.x * v.x).abs() + (half.y * v.y).abs() + (half.z * v.z).abs();
    let extent_g = (half.x * grain.x).abs()
        + (half.y * grain.y).abs()
        + (half.z * grain.z).abs();
    let count = params.splinters;
    let nx = (count as f64).sqrt().ceil().max(1.0) as usize;
    let ny = count.div_ceil(nx).max(1);
    let mut rng = SplitMix64::new(params.seed ^ 0x5350_4C49_4E54);
    let tol = Tolerance::default();
    let mut seeds = Vec::with_capacity(count);
    for slot in 0..count {
        let ix = slot % nx;
        let iy = slot / nx;
        let fx = ((ix as f64 + 0.5) / nx as f64) * 2.0 - 1.0;
        let fy = ((iy as f64 + 0.5) / ny as f64) * 2.0 - 1.0;
        let jitter_u =
            (rng.next_f64() - 0.5) * params.jitter * (extent_u / nx as f64);
        let jitter_v =
            (rng.next_f64() - 0.5) * params.jitter * (extent_v / ny as f64);
        let jitter_g = (rng.next_f64() - 0.5) * params.jitter * extent_g * 0.02;
        let point = center
            + u * (fx * extent_u + jitter_u)
            + v * (fy * extent_v + jitter_v)
            + grain * jitter_g;
        if point_in_convex(solid, point, &tol) {
            seeds.push(point);
        }
    }
    if seeds.is_empty() {
        seeds.push(center);
    }
    if seeds.len() == 1 {
        return Ok(vec![Fragment::new(solid.clone(), params.density)?]);
    }
    let cells = voronoi_cells(solid, &seeds, &tol)?;
    let mut fragments = Vec::with_capacity(cells.len());
    for cell in cells {
        fragments.push(Fragment::new(cell, params.density)?);
    }
    Ok(fragments)
}

/// Length of a fragment along `grain` (its extent projected on the axis).
pub fn splinter_length(fragment: &Fragment, grain: DVec3) -> f64 {
    let Some(grain) = grain.try_normalize() else {
        return 0.0;
    };
    let bounds = fragment.solid.bounds();
    let half = bounds.half_extents();
    (half.x * grain.x).abs()
        + (half.y * grain.y).abs()
        + (half.z * grain.z).abs()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fracture::conserves_volume;

    fn beam() -> ConvexSolid {
        ConvexSolid::from_box(DVec3::new(0.5, 0.05, 0.05)).unwrap()
    }

    #[test]
    fn splinters_stretch_along_the_grain() {
        let solid = beam();
        let params = SplinterParams::default();
        let grain = DVec3::new(1.0, 0.0, 0.0);
        let fragments = splinter_wood(&solid, grain, &params).unwrap();
        assert!(fragments.len() >= 4, "only {} fragments", fragments.len());
        assert!(conserves_volume(solid.volume(), &fragments, 1e-6));
        for fragment in &fragments {
            assert!(fragment.volume > 0.0);
            assert!(fragment.centroid.is_finite());
            let length = splinter_length(fragment, grain);
            assert!(length > 0.3, "splinter length {length}");
        }
        // Deterministic.
        let again = splinter_wood(&solid, grain, &params).unwrap();
        assert_eq!(fragments.len(), again.len());
        for (a, b) in fragments.iter().zip(&again) {
            assert_eq!(a.volume.to_bits(), b.volume.to_bits());
        }
        // The grain can be arbitrary; a diagonal grain still works.
        let diagonal = DVec3::new(1.0, 1.0, 1.0);
        let fragments = splinter_wood(&solid, diagonal, &params).unwrap();
        assert!(conserves_volume(solid.volume(), &fragments, 1e-6));
        assert_eq!(splinter_length(&fragments[0], DVec3::zero()), 0.0);
        assert!(splinter_length(&fragments[0], diagonal) > 0.0);
    }

    #[test]
    fn splinter_validation() {
        let solid = beam();
        let params = SplinterParams::default();
        assert!(splinter_wood(&solid, DVec3::zero(), &params).is_err());
        assert!(
            splinter_wood(&solid, DVec3::new(1.0, 0.0, 0.0), &params.clone())
                .is_ok()
        );
        assert!(
            splinter_wood(
                &solid,
                DVec3::new(1.0, 0.0, 0.0),
                &SplinterParams {
                    splinters: 0,
                    ..params
                }
            )
            .is_err()
        );
        assert!(
            splinter_wood(
                &solid,
                DVec3::new(1.0, 0.0, 0.0),
                &SplinterParams {
                    splinters: MAX_SEEDS + 1,
                    ..params
                }
            )
            .is_err()
        );
        assert!(
            splinter_wood(
                &solid,
                DVec3::new(1.0, 0.0, 0.0),
                &SplinterParams {
                    density: 0.0,
                    ..params
                }
            )
            .is_err()
        );
        assert!(
            splinter_wood(
                &solid,
                DVec3::new(1.0, 0.0, 0.0),
                &SplinterParams {
                    jitter: 2.0,
                    ..params
                }
            )
            .is_err()
        );
        let single = splinter_wood(
            &solid,
            DVec3::new(1.0, 0.0, 0.0),
            &SplinterParams {
                splinters: 1,
                ..params
            },
        )
        .unwrap();
        assert_eq!(single.len(), 1);
        assert!((single[0].volume - solid.volume()).abs() < 1e-12);
    }
}
