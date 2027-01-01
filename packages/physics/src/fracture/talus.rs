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

//! Talus: settling fragments into a debris pile at the angle of repose.
//!
//! Fragments are approximated as spheres of equal volume and relaxed onto a
//! horizontal ground plane. Pair overlap is resolved by pushing the spheres
//! apart, and a particle resting on another slides sideways whenever the slope
//! between them exceeds the angle of repose. The relaxation is a fixed number
//! of deterministic sweeps in input order, so the same fragments always settle
//! to the same pile.

use crate::{
    contact::ConvexSolid,
    fracture::{
        Fragment,
        error::FractureError,
        util::{equivalent_radius, require_in_range, require_positive},
        voronoi::voronoi_fracture,
    },
};
use montrs_math::DVec3;

/// Parameters of a debris pile settle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TalusParams {
    /// World height of the ground plane.
    pub ground_height: f64,
    /// Angle of repose in degrees, in `(0, 89]`.
    pub angle_of_repose_degrees: f64,
    /// Maximum relaxation sweeps.
    pub iterations: u32,
    /// Fraction of each overlap removed per sweep, in `(0, 1]`.
    pub relaxation: f64,
    /// Convergence tolerance on the largest per-sweep displacement.
    pub tolerance: f64,
    /// Horizontal spawn radius scale.
    pub spawn_radius: f64,
    /// Ground point the pile grows around (only `x` and `z` are used).
    pub spawn: DVec3,
}

impl Default for TalusParams {
    fn default() -> Self {
        Self {
            ground_height: 0.0,
            angle_of_repose_degrees: 33.0,
            iterations: 400,
            relaxation: 0.8,
            tolerance: 1e-4,
            spawn_radius: 0.6,
            spawn: DVec3::zero(),
        }
    }
}

impl TalusParams {
    /// Validate every field.
    pub fn validate(&self) -> Result<(), FractureError> {
        if !self.ground_height.is_finite() {
            return Err(FractureError::NonFinite {
                what: "ground height",
            });
        }
        require_in_range(
            self.angle_of_repose_degrees,
            "angle of repose",
            1e-3,
            89.0,
        )?;
        if self.iterations == 0 {
            return Err(FractureError::NonPositive { what: "iterations" });
        }
        require_in_range(self.relaxation, "relaxation", 1e-6, 1.0)?;
        require_positive(self.tolerance, "tolerance")?;
        require_positive(self.spawn_radius, "spawn radius")?;
        if !self.spawn.is_finite() {
            return Err(FractureError::NonFinite { what: "spawn" });
        }
        Ok(())
    }
}

/// Result of settling a debris pile.
#[derive(Clone, Debug, PartialEq)]
pub struct TalusResult {
    /// Settled centre of each fragment, in input order.
    pub positions: Vec<DVec3>,
    /// Equivalent sphere radius of each fragment.
    pub radii: Vec<f64>,
    /// Height of the top of the pile above the ground plane.
    pub pile_height: f64,
    /// Sweeps actually performed.
    pub iterations: u32,
    /// `true` when the last sweep moved nothing beyond the tolerance.
    pub converged: bool,
}

/// Settle `fragments` into a pile on the ground plane.
pub fn settle_talus(
    fragments: &[Fragment],
    params: &TalusParams,
) -> Result<TalusResult, FractureError> {
    params.validate()?;
    if fragments.is_empty() {
        return Err(FractureError::Empty { what: "fragments" });
    }
    let radii: Vec<f64> = fragments
        .iter()
        .map(|fragment| fragment.radius().max(1e-6))
        .collect();
    let tan_repose = (params.angle_of_repose_degrees.to_radians()).tan();
    let ground = params.ground_height;
    let max_radius = radii.iter().copied().fold(0.0_f64, f64::max);
    let mut positions: Vec<DVec3> = Vec::with_capacity(fragments.len());
    for (index, radius) in radii.iter().enumerate() {
        // Golden-angle spiral above the spawn point, stacked high enough that
        // no two spheres start in contact.
        let angle = index as f64 * 2.399_963_229_728_653;
        let ring =
            params.spawn_radius * (*radius) * (index as f64 + 1.0).sqrt();
        positions.push(DVec3::new(
            params.spawn.x + ring * angle.cos(),
            ground + max_radius * 4.0 + index as f64 * max_radius * 2.1,
            params.spawn.z + ring * angle.sin(),
        ));
    }
    let mut iterations = 0u32;
    let mut converged = false;
    let count = positions.len();
    for sweep in 0..params.iterations {
        iterations = sweep + 1;
        let before = positions.clone();
        // Quasi-static gravity: drop every particle straight down onto the
        // floor or the highest sphere underneath it. Earlier indices are
        // already placed, so a particle can come to rest on any of them. The
        // projection never leaves two spheres overlapping vertically.
        for i in 0..count {
            let radius = radii[i];
            let current_y = positions[i].y;
            let mut target = ground + radius;
            for j in 0..count {
                if i == j || positions[j].y > current_y + 1e-12 {
                    continue;
                }
                let dx = positions[i].x - positions[j].x;
                let dz = positions[i].z - positions[j].z;
                let sum = radius + radii[j];
                let horizontal_sq = dx * dx + dz * dz;
                if horizontal_sq < sum * sum {
                    let dy = (sum * sum - horizontal_sq).sqrt();
                    let support = positions[j].y + dy;
                    if support > target {
                        target = support;
                    }
                }
            }
            positions[i].y = target;
        }
        // Angle of repose: an upper sphere resting on a lower one slides
        // sideways when the slope is steeper than the material can hold.
        for i in 0..count {
            for j in (i + 1)..count {
                let dy_signed = positions[j].y - positions[i].y;
                let (lower, upper) =
                    if dy_signed >= 0.0 { (i, j) } else { (j, i) };
                let dy = (positions[upper].y - positions[lower].y).abs();
                if dy <= 1e-9 {
                    continue;
                }
                let horizontal = DVec3::new(
                    positions[upper].x - positions[lower].x,
                    0.0,
                    positions[upper].z - positions[lower].z,
                );
                let h = horizontal.length();
                let sum = radii[i] + radii[j];
                if h * h + dy * dy >= sum * sum {
                    continue;
                }
                let target = tan_repose * dy;
                if h < target {
                    let direction = if h > 1e-9 {
                        horizontal / h
                    } else {
                        let angle = (i as f64 * 1.618_033_988_749_895
                            + j as f64 * 0.754_877_666_246_692_7)
                            * core::f64::consts::TAU;
                        DVec3::new(angle.cos(), 0.0, angle.sin())
                    };
                    let slide = (target - h) * params.relaxation;
                    positions[upper] += direction * slide;
                }
            }
        }
        let mut max_move = 0.0_f64;
        for (position, previous) in positions.iter().zip(&before) {
            max_move = max_move.max((*position - *previous).length());
        }
        if max_move < params.tolerance {
            converged = true;
            break;
        }
    }
    let pile_height = positions
        .iter()
        .zip(&radii)
        .map(|(position, radius)| position.y + radius - ground)
        .fold(0.0_f64, f64::max);
    Ok(TalusResult {
        positions,
        radii,
        pile_height,
        iterations,
        converged,
    })
}

/// Shatter `solid` into Voronoi fragments and settle them into a pile.
pub fn talus_from_solid(
    solid: &ConvexSolid,
    pieces: usize,
    density: f64,
    seed: u64,
    params: &TalusParams,
) -> Result<TalusResult, FractureError> {
    let fragments = voronoi_fracture(solid, pieces, density, seed)?;
    settle_talus(&fragments, params)
}

/// `true` when every sphere sits on or above the ground plane and no pair
/// overlaps by more than `tolerance`.
pub fn talus_is_valid(
    result: &TalusResult,
    ground_height: f64,
    tolerance: f64,
) -> bool {
    if result.positions.len() != result.radii.len() {
        return false;
    }
    for (position, radius) in result.positions.iter().zip(&result.radii) {
        if !position.is_finite() || !radius.is_finite() {
            return false;
        }
        if position.y + tolerance < ground_height + radius {
            return false;
        }
    }
    for i in 0..result.positions.len() {
        for j in (i + 1)..result.positions.len() {
            let minimum = result.radii[i] + result.radii[j];
            if (result.positions[j] - result.positions[i]).length() + tolerance
                < minimum
            {
                return false;
            }
        }
    }
    true
}

/// Equivalent sphere radius helper for callers that size their own spawns.
pub fn fragment_radius(fragment: &Fragment) -> f64 {
    equivalent_radius(fragment.volume)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fracture::voronoi_fracture;

    fn fragments() -> Vec<Fragment> {
        let solid = ConvexSolid::from_box(DVec3::splat(0.25)).unwrap();
        voronoi_fracture(&solid, 8, 2500.0, 13).unwrap()
    }

    #[test]
    fn talus_settles_into_a_valid_pile() {
        let fragments = fragments();
        let params = TalusParams::default();
        let result = settle_talus(&fragments, &params).unwrap();
        assert_eq!(result.positions.len(), fragments.len());
        assert_eq!(result.radii.len(), fragments.len());
        assert!(result.pile_height > 0.0);
        assert!(result.iterations >= 1);
        assert!(talus_is_valid(&result, params.ground_height, 5e-3));
        assert!(result.pile_height < 2.0);
        // Deterministic.
        let again = settle_talus(&fragments, &params).unwrap();
        assert_eq!(result, again);
        // Larger repose angle gives a flatter pile.
        let flat = settle_talus(
            &fragments,
            &TalusParams {
                angle_of_repose_degrees: 60.0,
                ..params
            },
        )
        .unwrap();
        let steep = settle_talus(
            &fragments,
            &TalusParams {
                angle_of_repose_degrees: 15.0,
                ..params
            },
        )
        .unwrap();
        assert!(flat.pile_height <= steep.pile_height + 1e-9);
        for radius in &result.radii {
            assert!(*radius > 0.0);
            assert!(
                (*radius
                    - equivalent_radius(
                        fragments[result
                            .radii
                            .iter()
                            .position(|r| r == radius)
                            .unwrap()]
                        .volume
                    ))
                .abs()
                    < 1e-12
            );
        }
    }

    #[test]
    fn talus_from_solid_and_validation() {
        let solid = ConvexSolid::from_box(DVec3::splat(0.2)).unwrap();
        let result =
            talus_from_solid(&solid, 6, 2500.0, 4, &TalusParams::default())
                .unwrap();
        assert_eq!(result.positions.len(), 6);
        assert!(talus_is_valid(&result, 0.0, 5e-3));
        let empty: Vec<Fragment> = Vec::new();
        assert!(matches!(
            settle_talus(&empty, &TalusParams::default()),
            Err(FractureError::Empty { .. })
        ));
        let params = TalusParams::default();
        let bad_cases = [
            TalusParams {
                ground_height: f64::NAN,
                ..params
            },
            TalusParams {
                angle_of_repose_degrees: 0.0,
                ..params
            },
            TalusParams {
                angle_of_repose_degrees: 90.0,
                ..params
            },
            TalusParams {
                iterations: 0,
                ..params
            },
            TalusParams {
                relaxation: 0.0,
                ..params
            },
            TalusParams {
                tolerance: 0.0,
                ..params
            },
            TalusParams {
                spawn_radius: -1.0,
                ..params
            },
            TalusParams {
                spawn: DVec3::new(0.0, f64::INFINITY, 0.0),
                ..params
            },
        ];
        for bad in bad_cases {
            assert!(settle_talus(&fragments(), &bad).is_err());
        }
        assert!(fragment_radius(&fragments()[0]) > 0.0);
    }
}
