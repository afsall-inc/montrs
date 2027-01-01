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

//! Fracture: deterministic brittle and ductile fragmentation.
//!
//! Every family reuses the shared convex-solid clipping kernel in
//! [`util`] so each fragment is a closed, outward-wound convex solid and the
//! fragments of one fracture partition the input solid: the total fragment
//! volume equals the original volume to within clipping tolerance.
//!
//! | Family | Module | Behaviour |
//! |---|---|---|
//! | Voronoi | [`voronoi`] | Generic shattering into convex cells around seed points |
//! | Ceramic | [`ceramic`] | Radial shard pattern around an impact on a plate |
//! | Glass | [`glass`] | Radial cracks plus concentric rings around an impact |
//! | Spall | [`spall`] | A conical scab detaches from a surface, leaving a crater |
//! | Talus | [`talus`] | Fragments settle into a debris pile at the angle of repose |
//! | Splinter | [`splinter`] | Grain-aligned long splinters in wood |
//!
//! Randomness comes only from explicitly seeded [`montrs_math::SplitMix64`]
//! draws in a fixed order, so the same inputs always produce bit-identical
//! fragments.

pub mod ceramic;
pub mod error;
pub mod glass;
pub mod spall;
pub mod splinter;
pub mod talus;
pub mod util;
pub mod voronoi;

use crate::contact::ConvexSolid;
pub use ceramic::{CeramicParams, shatter_ceramic};
pub use error::FractureError;
pub use glass::{GlassParams, GlassShatter, shatter_glass};
use montrs_math::DVec3;
pub use spall::{SpallParams, SpallResult, spall};
pub use splinter::{SplinterParams, splinter_wood};
pub use talus::{TalusParams, TalusResult, settle_talus, talus_from_solid};
pub use util::{
    MAX_PIECES, MAX_SEEDS, clip_negative, clip_positive, clip_slab,
    equivalent_radius, prism_from_polygon,
};
pub use voronoi::{seed_points, voronoi_cells, voronoi_fracture};

/// One detached fragment of a fracture.
#[derive(Clone, Debug, PartialEq)]
pub struct Fragment {
    /// Closed convex geometry of the fragment.
    pub solid: ConvexSolid,
    /// Volume-weighted centroid in world space.
    pub centroid: DVec3,
    /// Volume in cubic metres.
    pub volume: f64,
    /// Density in kilograms per cubic metre.
    pub density: f64,
    /// Mass in kilograms.
    pub mass: f64,
    /// Linear velocity in metres per second.
    pub velocity: DVec3,
    /// Angular velocity in radians per second.
    pub angular_velocity: DVec3,
}

impl Fragment {
    /// Wrap a convex solid as a fragment with the given density.
    pub fn new(
        solid: ConvexSolid,
        density: f64,
    ) -> Result<Self, FractureError> {
        if !(density.is_finite() && density > 0.0) {
            return Err(FractureError::NonPositive { what: "density" });
        }
        let volume = solid.volume();
        if !(volume.is_finite() && volume > 0.0) {
            return Err(FractureError::DegenerateFragment);
        }
        let centroid = solid.centroid();
        if !centroid.is_finite() {
            return Err(FractureError::DegenerateFragment);
        }
        Ok(Self {
            solid,
            centroid,
            volume,
            density,
            mass: volume * density,
            velocity: DVec3::zero(),
            angular_velocity: DVec3::zero(),
        })
    }

    /// Radius of the sphere with the same volume.
    pub fn radius(&self) -> f64 {
        equivalent_radius(self.volume)
    }

    /// Translational kinetic energy in joules.
    pub fn kinetic_energy(&self) -> f64 {
        0.5 * self.mass * self.velocity.length_squared()
    }
}

/// Sum of the volumes of `fragments`.
pub fn total_volume(fragments: &[Fragment]) -> f64 {
    fragments.iter().map(|fragment| fragment.volume).sum()
}

/// Sum of the masses of `fragments`.
pub fn total_mass(fragments: &[Fragment]) -> f64 {
    fragments.iter().map(|fragment| fragment.mass).sum()
}

/// `true` when the fragments partition `original_volume` within `tolerance`
/// (relative) and every fragment encloses a positive volume.
pub fn conserves_volume(
    original_volume: f64,
    fragments: &[Fragment],
    tolerance: f64,
) -> bool {
    if !(original_volume.is_finite() && original_volume > 0.0) {
        return false;
    }
    if !(tolerance.is_finite() && tolerance >= 0.0) {
        return false;
    }
    if fragments.is_empty() {
        return false;
    }
    if fragments
        .iter()
        .any(|fragment| !(fragment.volume.is_finite() && fragment.volume > 0.0))
    {
        return false;
    }
    let total = total_volume(fragments);
    (total - original_volume).abs() <= tolerance * original_volume
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fragments_report_mass_energy_and_radius() {
        let solid = ConvexSolid::from_box(DVec3::splat(0.5)).unwrap();
        let mut fragment = Fragment::new(solid, 1000.0).unwrap();
        assert!((fragment.volume - 1.0).abs() < 1e-12);
        assert!((fragment.mass - 1000.0).abs() < 1e-9);
        assert!((fragment.radius() - equivalent_radius(1.0)).abs() < 1e-12);
        assert_eq!(fragment.kinetic_energy(), 0.0);
        fragment.velocity = DVec3::new(3.0, 4.0, 0.0);
        assert!((fragment.kinetic_energy() - 0.5 * 1000.0 * 25.0).abs() < 1e-9);
        assert!(Fragment::new(ConvexSolid::default(), 1000.0).is_err());
        let solid = ConvexSolid::from_box(DVec3::splat(0.5)).unwrap();
        assert!(Fragment::new(solid, 0.0).is_err());
        assert!(conserves_volume(1.0, &[fragment.clone()], 1e-9));
        assert!(!conserves_volume(2.0, &[fragment.clone()], 1e-9));
        assert!(!conserves_volume(1.0, &[], 1e-9));
        assert!(!conserves_volume(1.0, &[fragment], -1.0));
        assert!((total_mass(&[]) - 0.0).abs() < 1e-12);
    }
}
