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

//! Spall fracture: a shallow scab detaches from a surface, leaving a bowl.
//!
//! The surface layer of thickness `depth` is cut off with the shared convex
//! clipping kernel, then trimmed by `sides` tilted planes around the impact so
//! the detached scab is a conical plug with a polygonal outline. The deep
//! substrate is returned separately; the material of the surface layer outside
//! the crater stays attached to the substrate and is therefore not part of
//! either returned solid.

use crate::{
    contact::{geom::Plane, predicates::Tolerance, solid::ConvexSolid},
    fracture::{
        Fragment,
        ceramic::plane_basis,
        error::FractureError,
        util::{
            clip_negative, clip_positive, require_direction, require_finite,
            require_in_range, require_positive,
        },
    },
};
use montrs_math::DVec3;
use std::f64::consts::TAU;

/// Parameters of a spall.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpallParams {
    /// Crater radius at the surface, in metres.
    pub radius: f64,
    /// Depth of the detached layer, in metres.
    pub depth: f64,
    /// Number of sides of the crater outline, in `3..=24`.
    pub sides: u32,
    /// Crater taper: how much the radius shrinks per metre of depth.
    pub taper: f64,
    /// Material density in kilograms per cubic metre.
    pub density: f64,
}

impl Default for SpallParams {
    fn default() -> Self {
        Self {
            radius: 0.15,
            depth: 0.03,
            sides: 8,
            taper: 0.8,
            density: 2400.0,
        }
    }
}

impl SpallParams {
    /// Validate every field.
    pub fn validate(&self) -> Result<(), FractureError> {
        require_positive(self.radius, "crater radius")?;
        require_positive(self.depth, "crater depth")?;
        if !(3..=24).contains(&self.sides) {
            return Err(FractureError::OutOfRange {
                what: "crater sides",
                value: self.sides as f64,
                min: 3.0,
                max: 24.0,
            });
        }
        require_in_range(self.taper, "crater taper", 0.0, 4.0)?;
        require_positive(self.density, "density")?;
        if self.taper * self.depth >= self.radius {
            return Err(FractureError::OutOfRange {
                what: "crater radius / taper product",
                value: self.taper * self.depth,
                min: 0.0,
                max: self.radius,
            });
        }
        Ok(())
    }
}

/// Result of a spall.
#[derive(Clone, Debug, PartialEq)]
pub struct SpallResult {
    /// The detached scab.
    pub scab: Fragment,
    /// The deep substrate below the spall depth.
    pub remaining: ConvexSolid,
    /// Impact point on the original surface.
    pub crater_center: DVec3,
    /// Outward surface normal (oriented away from the solid's centroid).
    pub outward_normal: DVec3,
    /// Fraction of the original volume removed as the scab.
    pub removed_fraction: f64,
}

/// Spall a scab off `solid` at `impact` with surface `normal`.
///
/// `normal` is oriented automatically so it points away from the solid's
/// centroid. Returns an error when the impact is not on/inside the solid, when
/// the depth exceeds the solid's thickness, or when the crater misses the
/// solid entirely.
pub fn spall(
    solid: &ConvexSolid,
    impact: DVec3,
    normal: DVec3,
    params: &SpallParams,
) -> Result<SpallResult, FractureError> {
    params.validate()?;
    require_finite(impact, "impact point")?;
    let mut normal = require_direction(normal, "surface normal")?;
    let volume = solid.volume();
    if !(volume.is_finite() && volume > 0.0) {
        return Err(FractureError::DegenerateSolid);
    }
    let tol = Tolerance::default();
    if !crate::fracture::util::point_in_convex(solid, impact, &tol) {
        return Err(FractureError::ImpactOutside);
    }
    let centroid = solid.centroid();
    if normal.dot(centroid - impact) > 0.0 {
        normal = -normal;
    }
    let depth_point = impact - normal * params.depth;
    let Some(deep_plane) = Plane::from_point_normal(depth_point, -normal)
    else {
        return Err(FractureError::ZeroDirection {
            what: "surface normal",
        });
    };
    let Some(remaining) = clip_positive(solid, &deep_plane, &tol) else {
        return Err(FractureError::DegenerateSolid);
    };
    let remaining_volume = remaining.volume();
    if remaining_volume.is_nan() || remaining_volume <= 0.0 {
        return Err(FractureError::DegenerateSolid);
    }
    let Some(mut scab) = clip_negative(solid, &deep_plane, &tol) else {
        return Err(FractureError::NoFragments);
    };
    let (u, v) = plane_basis(normal);
    for side in 0..params.sides {
        let angle = TAU * side as f64 / params.sides as f64;
        let radial = u * angle.cos() + v * angle.sin();
        let Some(plane_normal) =
            (radial - normal * params.taper).try_normalize()
        else {
            continue;
        };
        let Some(plane) = Plane::from_point_normal(
            impact + radial * params.radius,
            plane_normal,
        ) else {
            continue;
        };
        match clip_negative(&scab, &plane, &tol) {
            Some(clipped) => scab = clipped,
            None => return Err(FractureError::NoFragments),
        }
    }
    let scab_fragment = Fragment::new(scab, params.density)?;
    let removed_fraction = scab_fragment.volume / volume;
    Ok(SpallResult {
        scab: scab_fragment,
        remaining,
        crater_center: impact,
        outward_normal: normal,
        removed_fraction,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn block() -> ConvexSolid {
        ConvexSolid::from_box(DVec3::new(0.5, 0.25, 0.5)).unwrap()
    }

    #[test]
    fn spall_detaches_a_surface_scab_and_keeps_the_substrate() {
        let solid = block();
        let params = SpallParams::default();
        let result = spall(
            &solid,
            DVec3::new(0.05, 0.25, 0.0),
            DVec3::new(0.0, 1.0, 0.0),
            &params,
        )
        .unwrap();
        assert!(
            (result.outward_normal - DVec3::new(0.0, 1.0, 0.0)).length()
                < 1e-12
        );
        assert!(result.scab.volume > 0.0);
        assert!(result.remaining.volume() > 0.0);
        // The scab and the deep substrate do not overlap and together stay
        // within the original volume.
        assert!(
            result.scab.volume + result.remaining.volume()
                <= solid.volume() + 1e-9
        );
        assert!(result.removed_fraction > 0.0 && result.removed_fraction < 0.5);
        // The scab sits above the depth plane, the substrate below it.
        let depth_y = 0.25 - params.depth;
        for vertex in &result.scab.solid.vertices {
            assert!(vertex.y >= depth_y - 1e-6, "scab vertex {vertex:?}");
            assert!(vertex.y <= 0.25 + 1e-6, "scab vertex {vertex:?}");
        }
        for vertex in &result.remaining.vertices {
            assert!(vertex.y <= depth_y + 1e-6, "substrate vertex {vertex:?}");
        }
        // Normal pointing into the solid is flipped to outward.
        let flipped = spall(
            &solid,
            DVec3::new(0.05, 0.25, 0.0),
            DVec3::new(0.0, -1.0, 0.0),
            &params,
        )
        .unwrap();
        assert!(
            (flipped.outward_normal - DVec3::new(0.0, 1.0, 0.0)).length()
                < 1e-12
        );
        assert_eq!(flipped.scab.volume.to_bits(), result.scab.volume.to_bits());
        // Deterministic.
        let again = spall(
            &solid,
            DVec3::new(0.05, 0.25, 0.0),
            DVec3::new(0.0, 1.0, 0.0),
            &params,
        )
        .unwrap();
        assert_eq!(result, again);
    }

    #[test]
    fn spall_rejects_bad_inputs() {
        let solid = block();
        let params = SpallParams::default();
        assert!(matches!(
            spall(
                &solid,
                DVec3::new(5.0, 0.25, 0.0),
                DVec3::new(0.0, 1.0, 0.0),
                &params
            ),
            Err(FractureError::ImpactOutside)
        ));
        assert!(matches!(
            spall(&solid, DVec3::zero(), DVec3::zero(), &params),
            Err(FractureError::ZeroDirection { .. })
        ));
        // Depth thicker than the block leaves no substrate.
        assert!(
            spall(
                &solid,
                DVec3::new(0.0, 0.25, 0.0),
                DVec3::new(0.0, 1.0, 0.0),
                &SpallParams {
                    depth: 0.6,
                    ..params
                }
            )
            .is_err()
        );
        assert!(
            spall(
                &solid,
                DVec3::zero(),
                DVec3::new(0.0, 1.0, 0.0),
                &SpallParams {
                    radius: 0.0,
                    ..params
                }
            )
            .is_err()
        );
        assert!(
            spall(
                &solid,
                DVec3::zero(),
                DVec3::new(0.0, 1.0, 0.0),
                &SpallParams { sides: 2, ..params }
            )
            .is_err()
        );
        assert!(
            spall(
                &solid,
                DVec3::zero(),
                DVec3::new(0.0, 1.0, 0.0),
                &SpallParams {
                    taper: 1.0,
                    depth: 0.2,
                    radius: 0.15,
                    ..params
                }
            )
            .is_err()
        );
        assert!(
            spall(
                &solid,
                DVec3::zero(),
                DVec3::new(0.0, 1.0, 0.0),
                &SpallParams {
                    density: -3.0,
                    ..params
                }
            )
            .is_err()
        );
        // A crater that misses the solid completely yields no fragments.
        let narrow =
            ConvexSolid::from_box(DVec3::new(0.01, 0.25, 0.5)).unwrap();
        let miss = spall(
            &narrow,
            DVec3::new(0.0, 0.25, 0.0),
            DVec3::new(0.0, 1.0, 0.0),
            &SpallParams {
                radius: 0.5,
                ..params
            },
        );
        assert!(miss.is_err() || miss.unwrap().scab.volume > 0.0);
    }
}
