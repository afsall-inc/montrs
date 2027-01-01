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

//! Sheet-metal crumpling through an elasto-plastic hinge network.
//!
//! A rectangular sheet is triangulated on a regular grid. Every interior edge
//! shared by two triangles becomes a hinge (see [`crate::deform::hinge`]).
//! Impulses displace nearby nodes; then the hinges relax: each hinge runs the
//! one-dimensional return mapping, so bending beyond the yield moment leaves a
//! permanent crease, and the elastic part of the bend pulls the nodes back
//! along the hinge gradient. The whole solve is deterministic: fixed sweep
//! count, fixed hinge order, no randomness.

use crate::{
    deform::hinge::{hinge_eval, return_map, wrap_angle},
    fracture::{
        FractureError,
        util::{
            require_direction, require_finite, require_in_range,
            require_positive,
        },
    },
};
use montrs_math::DVec3;
use std::f64::consts::PI;

/// Largest grid resolution accepted per axis.
pub const MAX_SHEET_CELLS: usize = 48;

/// Parameters of the sheet and its plastic hinge model.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CrumpleParams {
    /// Cells along the sheet width, in `2..=MAX_SHEET_CELLS`.
    pub columns: usize,
    /// Cells along the sheet height, in `2..=MAX_SHEET_CELLS`.
    pub rows: usize,
    /// Sheet width in metres.
    pub width: f64,
    /// Sheet height in metres.
    pub height: f64,
    /// Sheet thickness in metres.
    pub thickness: f64,
    /// Elastic hinge stiffness.
    pub stiffness: f64,
    /// Yield moment of a hinge.
    pub yield_moment: f64,
    /// Linear hardening modulus.
    pub hardening: f64,
    /// Relaxation sweeps.
    pub iterations: u32,
    /// Relaxation fraction per sweep, in `(0, 1]`.
    pub relax: f64,
    /// Material density in kilograms per cubic metre.
    pub density: f64,
}

impl Default for CrumpleParams {
    fn default() -> Self {
        Self {
            columns: 8,
            rows: 8,
            width: 1.0,
            height: 1.0,
            thickness: 0.001,
            stiffness: 1.0,
            yield_moment: 0.02,
            hardening: 0.2,
            iterations: 80,
            relax: 0.5,
            density: 7850.0,
        }
    }
}

impl CrumpleParams {
    /// Validate every field.
    pub fn validate(&self) -> Result<(), FractureError> {
        if !(2..=MAX_SHEET_CELLS).contains(&self.columns)
            || !(2..=MAX_SHEET_CELLS).contains(&self.rows)
        {
            return Err(FractureError::OutOfRange {
                what: "sheet cells",
                value: self.columns.max(self.rows) as f64,
                min: 2.0,
                max: MAX_SHEET_CELLS as f64,
            });
        }
        require_positive(self.width, "sheet width")?;
        require_positive(self.height, "sheet height")?;
        require_positive(self.thickness, "sheet thickness")?;
        require_positive(self.stiffness, "hinge stiffness")?;
        if !(self.yield_moment.is_finite() && self.yield_moment >= 0.0) {
            return Err(FractureError::NonPositive {
                what: "yield moment",
            });
        }
        if !(self.hardening.is_finite() && self.hardening >= 0.0) {
            return Err(FractureError::NonPositive { what: "hardening" });
        }
        if self.iterations == 0 {
            return Err(FractureError::NonPositive { what: "iterations" });
        }
        require_in_range(self.relax, "relax", 1e-6, 1.0)?;
        require_positive(self.density, "density")?;
        Ok(())
    }
}

/// A local impulse applied to the sheet before it relaxes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CrumpleImpulse {
    /// World-space centre of the impulse.
    pub point: DVec3,
    /// Push direction; normalised internally.
    pub direction: DVec3,
    /// Peak displacement in metres at the impulse centre.
    pub strength: f64,
    /// Gaussian falloff radius in metres.
    pub radius: f64,
}

impl CrumpleImpulse {
    /// Validate the impulse.
    pub fn validate(&self) -> Result<(), FractureError> {
        require_finite(self.point, "impulse point")?;
        require_direction(self.direction, "impulse direction")?;
        require_positive(self.strength, "impulse strength")?;
        require_positive(self.radius, "impulse radius")?;
        Ok(())
    }
}

/// State of one hinge after the solve.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HingeState {
    /// The four nodes `[p0, p1, p2, p3]` of the hinge.
    pub nodes: [u32; 4],
    /// Current signed bend angle in radians.
    pub angle: f64,
    /// Plastic rest angle in radians.
    pub rest_angle: f64,
    /// Accumulated plastic angle magnitude in radians.
    pub plastic: f64,
    /// Dissipated plastic work.
    pub work: f64,
}

/// A hinge that kept a permanent bend.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Crease {
    /// Index into [`CrumpledSheet::hinges`].
    pub hinge: usize,
    /// Midpoint of the hinge edge in world space.
    pub midpoint: DVec3,
    /// Final signed bend angle in radians.
    pub angle: f64,
    /// Plastic rest angle in radians.
    pub plastic_angle: f64,
}

/// Result of a crumple solve.
#[derive(Clone, Debug, PartialEq)]
pub struct CrumpledSheet {
    /// Node positions in the crumpled configuration.
    pub positions: Vec<DVec3>,
    /// Node positions in the flat rest configuration.
    pub rest_positions: Vec<DVec3>,
    /// Triangle indices.
    pub triangles: Vec<[u32; 3]>,
    /// Every hinge with its final state.
    pub hinges: Vec<HingeState>,
    /// Hinges that kept a permanent bend, in hinge order.
    pub creases: Vec<Crease>,
    /// Total mass of the sheet in kilograms.
    pub mass: f64,
    /// Total plastic work dissipated in joules.
    pub plastic_work: f64,
    /// Sweeps actually performed.
    pub iterations: u32,
}

impl CrumpledSheet {
    /// Largest node displacement from the flat configuration.
    pub fn max_displacement(&self) -> f64 {
        self.positions
            .iter()
            .zip(&self.rest_positions)
            .map(|(current, rest)| (*current - *rest).length())
            .fold(0.0_f64, f64::max)
    }

    /// Axis-aligned bounds of the crumpled sheet as `(min, max)`.
    pub fn bounds(&self) -> (DVec3, DVec3) {
        let mut min = DVec3::splat(f64::INFINITY);
        let mut max = DVec3::splat(f64::NEG_INFINITY);
        for position in &self.positions {
            min = min.min_components(*position);
            max = max.max_components(*position);
        }
        if !min.is_finite() || !max.is_finite() {
            return (DVec3::zero(), DVec3::zero());
        }
        (min, max)
    }
}

fn node_index(row: usize, column: usize, columns: usize) -> u32 {
    (row * (columns + 1) + column) as u32
}

/// Build the node grid, triangle list and hinge list for a sheet.
fn build_sheet(
    params: &CrumpleParams,
) -> (Vec<DVec3>, Vec<[u32; 3]>, Vec<[u32; 4]>) {
    let columns = params.columns;
    let rows = params.rows;
    let mut positions = Vec::with_capacity((rows + 1) * (columns + 1));
    for row in 0..=rows {
        for column in 0..=columns {
            let x = (column as f64 / columns as f64 - 0.5) * params.width;
            let y = (row as f64 / rows as f64 - 0.5) * params.height;
            positions.push(DVec3::new(x, y, 0.0));
        }
    }
    let mut triangles = Vec::with_capacity(rows * columns * 2);
    for row in 0..rows {
        for column in 0..columns {
            let a = node_index(row, column, columns);
            let b = node_index(row, column + 1, columns);
            let c = node_index(row + 1, column, columns);
            let d = node_index(row + 1, column + 1, columns);
            triangles.push([a, b, d]);
            triangles.push([a, d, c]);
        }
    }
    let mut hinges = Vec::new();
    // Vertical interior edges: (row, column) -> (row + 1, column).
    for row in 0..rows {
        for column in 1..columns {
            let p0 = node_index(row, column, columns);
            let p1 = node_index(row + 1, column, columns);
            let p2 = node_index(row + 1, column + 1, columns);
            let p3 = node_index(row, column - 1, columns);
            hinges.push([p0, p1, p2, p3]);
        }
    }
    // Horizontal interior edges: (row, column) -> (row, column + 1).
    for row in 1..rows {
        for column in 0..columns {
            let p0 = node_index(row, column, columns);
            let p1 = node_index(row, column + 1, columns);
            let p2 = node_index(row + 1, column + 1, columns);
            let p3 = node_index(row - 1, column, columns);
            hinges.push([p0, p1, p2, p3]);
        }
    }
    // Diagonal edges inside each cell.
    for row in 0..rows {
        for column in 0..columns {
            let p0 = node_index(row, column, columns);
            let p1 = node_index(row + 1, column + 1, columns);
            let p2 = node_index(row, column + 1, columns);
            let p3 = node_index(row + 1, column, columns);
            hinges.push([p0, p1, p2, p3]);
        }
    }
    (positions, triangles, hinges)
}

/// Crumple a rectangular sheet under `impulses`.
pub fn crumple_sheet(
    params: &CrumpleParams,
    impulses: &[CrumpleImpulse],
) -> Result<CrumpledSheet, FractureError> {
    params.validate()?;
    for impulse in impulses {
        impulse.validate()?;
    }
    let (rest_positions, triangles, hinge_nodes) = build_sheet(params);
    let mut positions = rest_positions.clone();
    for impulse in impulses {
        let Some(direction) = impulse.direction.try_normalize() else {
            continue;
        };
        for position in &mut positions {
            let distance = (*position - impulse.point).length();
            let falloff = (-(distance / impulse.radius).powi(2)).exp();
            if falloff > 1e-6 {
                *position += direction * (impulse.strength * falloff);
            }
        }
    }
    let mut states: Vec<(f64, f64, f64)> =
        hinge_nodes.iter().map(|_| (0.0, 0.0, 0.0)).collect();
    let mut iterations = 0u32;
    let max_angle = PI * 0.9;
    for sweep in 0..params.iterations {
        iterations = sweep + 1;
        let mut max_step = 0.0_f64;
        for (hinge_index, nodes) in hinge_nodes.iter().enumerate() {
            let points = [
                positions[nodes[0] as usize],
                positions[nodes[1] as usize],
                positions[nodes[2] as usize],
                positions[nodes[3] as usize],
            ];
            let Some(eval) = hinge_eval(points) else {
                continue;
            };
            let (rest_angle, accum, work) = states[hinge_index];
            let update = return_map(
                eval.angle,
                rest_angle,
                accum,
                params.stiffness,
                params.yield_moment,
                params.hardening,
                max_angle,
            );
            states[hinge_index] =
                (update.rest_angle, update.accum, work + update.work);
            let elastic = wrap_angle(eval.angle - update.rest_angle);
            if elastic.abs() < 1e-12 {
                continue;
            }
            // Gauss-Newton step on the bend angle: the smallest node
            // displacement that removes `relax * elastic` of the remaining
            // elastic bend. Dividing by the squared gradient norm keeps the
            // sweep stable on any sheet resolution.
            let mut denom = 0.0_f64;
            for gradient in &eval.gradient {
                if gradient.is_finite() {
                    denom += gradient.length_squared();
                }
            }
            if denom <= 1.0e-18 {
                continue;
            }
            let factor = params.relax * params.stiffness * elastic / denom;
            for (slot, node) in nodes.iter().enumerate() {
                let gradient = eval.gradient[slot];
                if !gradient.is_finite() {
                    continue;
                }
                let step = gradient * factor;
                positions[*node as usize] -= step;
                max_step = max_step.max(step.length());
            }
        }
        if max_step < 1e-12 {
            break;
        }
    }
    let mut hinges = Vec::with_capacity(hinge_nodes.len());
    let mut creases = Vec::new();
    let mut plastic_work = 0.0_f64;
    for (hinge_index, nodes) in hinge_nodes.iter().enumerate() {
        let points = [
            positions[nodes[0] as usize],
            positions[nodes[1] as usize],
            positions[nodes[2] as usize],
            positions[nodes[3] as usize],
        ];
        let angle = hinge_eval(points).map(|eval| eval.angle).unwrap_or(0.0);
        let (rest_angle, plastic, work) = states[hinge_index];
        plastic_work += work;
        hinges.push(HingeState {
            nodes: *nodes,
            angle,
            rest_angle,
            plastic,
            work,
        });
        if rest_angle.abs() > 1e-4 {
            let midpoint =
                (points[0] + points[1] + points[2] + points[3]) * 0.25;
            creases.push(Crease {
                hinge: hinge_index,
                midpoint,
                angle,
                plastic_angle: rest_angle,
            });
        }
    }
    let area = params.width * params.height;
    let mass = area * params.thickness * params.density;
    Ok(CrumpledSheet {
        positions,
        rest_positions,
        triangles,
        hinges,
        creases,
        mass,
        plastic_work,
        iterations,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn params() -> CrumpleParams {
        CrumpleParams {
            columns: 6,
            rows: 5,
            iterations: 40,
            ..CrumpleParams::default()
        }
    }

    #[test]
    fn sheet_topology_is_complete() {
        let params = params();
        let sheet = crumple_sheet(&params, &[]).unwrap();
        assert_eq!(sheet.positions.len(), (6 + 1) * (5 + 1));
        assert_eq!(sheet.triangles.len(), 6 * 5 * 2);
        let expected_hinges = (5 * 6) + (5 * 6) + (6 * 5) - 6 - 5; // (rows*cols) x 3 minus boundaries
        assert_eq!(sheet.hinges.len(), expected_hinges);
        assert!(sheet.creases.is_empty());
        assert_eq!(sheet.max_displacement(), 0.0);
        assert!((sheet.mass - 1.0 * 0.001 * 7850.0).abs() < 1e-9);
        for hinge in &sheet.hinges {
            assert_eq!(hinge.nodes.len(), 4);
            assert!(hinge.angle.abs() < 1e-9);
        }
    }

    #[test]
    fn impulse_leaves_creases_and_stays_finite() {
        let params = params();
        let impulse = CrumpleImpulse {
            point: DVec3::new(0.0, 0.0, 0.0),
            direction: DVec3::new(0.0, 0.0, 1.0),
            strength: 0.12,
            radius: 0.3,
        };
        let sheet = crumple_sheet(&params, &[impulse]).unwrap();
        assert!(sheet.max_displacement() > 0.01);
        assert!(!sheet.creases.is_empty(), "no creases formed");
        assert!(sheet.plastic_work > 0.0);
        assert!(sheet.iterations >= 1);
        assert!(sheet.positions.iter().all(|p| p.is_finite()));
        assert!(sheet.creases.iter().all(|c| c.midpoint.is_finite()));
        for crease in &sheet.creases {
            assert!(crease.plastic_angle.abs() > 1e-4);
            assert!(crease.hinge < sheet.hinges.len());
        }
        let (min, max) = sheet.bounds();
        assert!(max.z > min.z + 0.01);
        // Deterministic.
        let again = crumple_sheet(&params, &[impulse]).unwrap();
        assert_eq!(sheet, again);
        // A gentle impulse below yield stays elastic.
        let gentle = CrumpleImpulse {
            strength: 0.002,
            ..impulse
        };
        let elastic = crumple_sheet(&params, &[gentle]).unwrap();
        assert!(elastic.creases.is_empty());
    }

    #[test]
    fn validation_rejects_bad_parameters_and_impulses() {
        let good = params();
        let bad_params = [
            CrumpleParams { columns: 1, ..good },
            CrumpleParams {
                rows: MAX_SHEET_CELLS + 1,
                ..good
            },
            CrumpleParams { width: 0.0, ..good },
            CrumpleParams {
                height: f64::NAN,
                ..good
            },
            CrumpleParams {
                thickness: -1.0,
                ..good
            },
            CrumpleParams {
                stiffness: 0.0,
                ..good
            },
            CrumpleParams {
                yield_moment: -1.0,
                ..good
            },
            CrumpleParams {
                hardening: -1.0,
                ..good
            },
            CrumpleParams {
                iterations: 0,
                ..good
            },
            CrumpleParams { relax: 0.0, ..good },
            CrumpleParams { relax: 1.5, ..good },
            CrumpleParams {
                density: 0.0,
                ..good
            },
        ];
        for bad in bad_params {
            assert!(crumple_sheet(&bad, &[]).is_err());
        }
        let impulse = CrumpleImpulse {
            point: DVec3::zero(),
            direction: DVec3::new(0.0, 0.0, 1.0),
            strength: 0.1,
            radius: 0.2,
        };
        let bad_impulses = [
            CrumpleImpulse {
                point: DVec3::new(f64::NAN, 0.0, 0.0),
                ..impulse
            },
            CrumpleImpulse {
                direction: DVec3::zero(),
                ..impulse
            },
            CrumpleImpulse {
                strength: 0.0,
                ..impulse
            },
            CrumpleImpulse {
                radius: -1.0,
                ..impulse
            },
        ];
        for bad in bad_impulses {
            assert!(crumple_sheet(&good, &[bad]).is_err());
        }
    }
}
