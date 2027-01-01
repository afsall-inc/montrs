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

//! Spill: liquid running off a plate, plus the liquid skin and web that
//! connect nearby particles.
//!
//! [`SpillField`] is a shallow film on a 2D surface. Liquid above the plate
//! capacity flows to lower neighbours and leaves the domain across its border;
//! the volume that leaves is reported so a caller can hand it to another
//! solver.
//!
//! The skin is the set of particle pairs closer than a threshold; the web is
//! the mean stretch of those links, which is what a renderer uses to draw the
//! membrane between particles.

use crate::{
    core::{hash_combine, hash_f64s},
    error::{FluidError, FluidResult},
    field::ScalarField2,
};
use montrs_math::{DVec2, DVec3};

/// Tuning of a [`SpillField`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpillConfig {
    /// Depth a node holds before it starts to spill.
    pub capacity: f64,
    /// Fraction of the excess depth that flows out per second.
    pub flow_rate: f64,
}

impl Default for SpillConfig {
    fn default() -> Self {
        Self {
            capacity: 0.05,
            flow_rate: 2.0,
        }
    }
}

impl SpillConfig {
    /// Validate the configuration.
    pub fn validate(&self) -> FluidResult<()> {
        if !self.capacity.is_finite() || self.capacity < 0.0 {
            return Err(FluidError::invalid(
                "capacity",
                "capacity must be finite and non-negative",
            ));
        }
        if !self.flow_rate.is_finite() || self.flow_rate < 0.0 {
            return Err(FluidError::invalid(
                "flow_rate",
                "flow rate must be finite and non-negative",
            ));
        }
        Ok(())
    }
}

/// Result of one [`SpillField::step`].
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SpillStats {
    /// Volume that left the domain.
    pub spilled: f64,
    /// Deepest film after the step.
    pub max_depth: f64,
    /// Total volume still on the plate.
    pub retained: f64,
}

/// A film that spills across a plate.
#[derive(Clone, Debug, PartialEq)]
pub struct SpillField {
    surface: ScalarField2,
    depth: ScalarField2,
    config: SpillConfig,
}

impl SpillField {
    /// Build an empty spill field on `surface`.
    pub fn new(
        surface: ScalarField2,
        config: SpillConfig,
    ) -> FluidResult<Self> {
        config.validate()?;
        let depth = ScalarField2::new(
            surface.nx(),
            surface.ny(),
            surface.h(),
            surface.origin(),
        )?;
        Ok(Self {
            surface,
            depth,
            config,
        })
    }

    /// The plate surface.
    pub fn surface(&self) -> &ScalarField2 {
        &self.surface
    }

    /// The film depth.
    pub fn depth(&self) -> &ScalarField2 {
        &self.depth
    }

    /// Configuration.
    pub fn config(&self) -> SpillConfig {
        self.config
    }

    /// Add `volume` at the node nearest to `p`.
    pub fn add(&mut self, p: DVec2, volume: f64) -> FluidResult<usize> {
        if !volume.is_finite() || volume < 0.0 {
            return Err(FluidError::invalid(
                "volume",
                "added volume must be finite and non-negative",
            ));
        }
        if !p.is_finite() {
            return Err(FluidError::invalid("p", "position must be finite"));
        }
        let origin = self.depth.origin();
        let h = self.depth.h();
        let i = ((p.x - origin.x) / h)
            .round()
            .clamp(0.0, (self.depth.nx() - 1) as f64) as usize;
        let j = ((p.y - origin.y) / h)
            .round()
            .clamp(0.0, (self.depth.ny() - 1) as f64) as usize;
        let idx = self
            .depth
            .index(i, j)
            .ok_or(FluidError::Degenerate("spill field has no nodes"))?;
        self.depth.values_mut()[idx] += volume;
        Ok(idx)
    }

    /// Let the film flow for `dt` seconds.
    ///
    /// Nodes on the domain border spill outwards; every other node moves its
    /// excess to lower neighbours. The update is Jacobi (one snapshot), so the
    /// result does not depend on the traversal order.
    pub fn step(&mut self, dt: f64) -> FluidResult<SpillStats> {
        if !dt.is_finite() || dt < 0.0 {
            return Err(FluidError::invalid(
                "dt",
                "timestep must be finite and non-negative",
            ));
        }
        let (nx, ny) = (self.depth.nx(), self.depth.ny());
        let depth = self.depth.values().to_vec();
        let surface = self.surface.values();
        let mut delta = vec![0.0f64; nx * ny];
        let mut spilled = 0.0;

        for j in 0..ny {
            for i in 0..nx {
                let idx = i + nx * j;
                let available = depth[idx];
                if available <= 0.0 {
                    continue;
                }
                let excess = (available - self.config.capacity).max(0.0);
                let budget =
                    (self.config.flow_rate * dt * (available + excess))
                        .min(0.5 * available);
                if budget <= 0.0 {
                    continue;
                }
                let on_border = i == 0 || j == 0 || i + 1 == nx || j + 1 == ny;
                if on_border {
                    delta[idx] -= budget;
                    spilled += budget;
                    continue;
                }
                let head = surface[idx] + available;
                let mut slopes = [0.0f64; 4];
                let mut sum = 0.0;
                for (slot, (di, dj)) in [(1i64, 0i64), (-1, 0), (0, 1), (0, -1)]
                    .into_iter()
                    .enumerate()
                {
                    let a = (i as i64 + di) as usize;
                    let b = (j as i64 + dj) as usize;
                    let neighbour = a + nx * b;
                    let fall = head - (surface[neighbour] + depth[neighbour]);
                    if fall > 0.0 {
                        slopes[slot] = fall;
                        sum += fall;
                    }
                }
                if sum <= 0.0 {
                    continue;
                }
                delta[idx] -= budget;
                for (slot, (di, dj)) in [(1i64, 0i64), (-1, 0), (0, 1), (0, -1)]
                    .into_iter()
                    .enumerate()
                {
                    if slopes[slot] <= 0.0 {
                        continue;
                    }
                    let a = (i as i64 + di) as usize;
                    let b = (j as i64 + dj) as usize;
                    delta[a + nx * b] += budget * slopes[slot] / sum;
                }
            }
        }

        let mut stats = SpillStats {
            spilled,
            ..SpillStats::default()
        };
        for idx in 0..nx * ny {
            let mut value = depth[idx] + delta[idx];
            if !value.is_finite() {
                value = 0.0;
            }
            let value = value.max(0.0);
            self.depth.values_mut()[idx] = value;
            stats.max_depth = stats.max_depth.max(value);
            stats.retained += value;
        }
        Ok(stats)
    }

    /// Bit-exact hash of the film.
    pub fn state_hash(&self) -> u64 {
        hash_combine(
            hash_f64s(self.depth.values()),
            hash_f64s(self.surface.values()),
        )
    }
}

/// Every pair of particles closer than `max_distance`, as `[i, j]` with
/// `i < j`, in ascending order.
///
/// The search is a quadratic scan, which is the right trade for the small
/// particle counts a skin is built from; it also keeps the result free of any
/// ordering ambiguity.
pub fn liquid_skin_edges(
    positions: &[DVec3],
    max_distance: f64,
) -> FluidResult<Vec<[usize; 2]>> {
    if !max_distance.is_finite() || max_distance <= 0.0 {
        return Err(FluidError::invalid(
            "max_distance",
            "skin distance must be finite and positive",
        ));
    }
    let limit = max_distance * max_distance;
    let mut edges = Vec::new();
    for i in 0..positions.len() {
        for j in (i + 1)..positions.len() {
            let d = positions[j] - positions[i];
            if d.is_finite() && d.length_squared() <= limit {
                edges.push([i, j]);
            }
        }
    }
    Ok(edges)
}

/// Mean length of the skin edges; `0` when there are none.
pub fn mean_edge_length(positions: &[DVec3], edges: &[[usize; 2]]) -> f64 {
    let mut sum = 0.0;
    let mut count = 0usize;
    for edge in edges {
        let (Some(a), Some(b)) =
            (positions.get(edge[0]), positions.get(edge[1]))
        else {
            continue;
        };
        let length = (*b - *a).length();
        if length.is_finite() {
            sum += length;
            count += 1;
        }
    }
    if count == 0 { 0.0 } else { sum / count as f64 }
}

/// Mean stretch of the web relative to `rest_length`; `1` means relaxed.
///
/// Edges with an unknown endpoint or a non-positive rest length are ignored;
/// an empty edge set returns `1`.
pub fn web_stretch(
    positions: &[DVec3],
    edges: &[[usize; 2]],
    rest_length: f64,
) -> f64 {
    if !rest_length.is_finite() || rest_length <= 0.0 {
        return 1.0;
    }
    let mut sum = 0.0;
    let mut count = 0usize;
    for edge in edges {
        let (Some(a), Some(b)) =
            (positions.get(edge[0]), positions.get(edge[1]))
        else {
            continue;
        };
        let length = (*b - *a).length();
        if length.is_finite() {
            sum += length / rest_length;
            count += 1;
        }
    }
    if count == 0 { 1.0 } else { sum / count as f64 }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn field() -> SpillField {
        let mut surface = ScalarField2::new(6, 6, 1.0, DVec2::zero()).unwrap();
        for j in 0..6 {
            for i in 0..6 {
                surface.set(i, j, -0.05 * i as f64);
            }
        }
        SpillField::new(surface, SpillConfig::default()).unwrap()
    }

    #[test]
    fn configuration_is_validated() {
        let surface = ScalarField2::new(4, 4, 1.0, DVec2::zero()).unwrap();
        let mut config = SpillConfig::default();
        assert!(SpillField::new(surface.clone(), config).is_ok());
        config.capacity = -1.0;
        assert!(SpillField::new(surface, config).is_err());
    }

    #[test]
    fn adding_volume_is_validated() {
        let mut f = field();
        assert!(f.add(DVec2::new(2.0, 2.0), 1.0).is_ok());
        assert!(f.add(DVec2::new(2.0, 2.0), -1.0).is_err());
        assert!(f.add(DVec2::new(f64::NAN, 0.0), 1.0).is_err());
    }

    #[test]
    fn liquid_spills_off_the_border_and_flows_downhill() {
        let mut f = field();
        f.add(DVec2::new(1.0, 1.0), 2.0).unwrap();
        let before = f.depth().get(1, 1).unwrap();
        let stats = f.step(0.5).unwrap();
        assert!(f.depth().get(1, 1).unwrap() < before);
        assert!(stats.retained > 0.0);
        assert!(f.step(-1.0).is_err());
    }

    #[test]
    fn stepping_is_deterministic() {
        let mut a = field();
        let mut b = field();
        for f in [&mut a, &mut b] {
            f.add(DVec2::new(3.0, 3.0), 1.0).unwrap();
            f.step(0.25).unwrap();
        }
        assert_eq!(a.state_hash(), b.state_hash());
    }

    #[test]
    fn skin_edges_are_ordered_and_bounded() {
        let positions = vec![
            DVec3::new(0.0, 0.0, 0.0),
            DVec3::new(0.5, 0.0, 0.0),
            DVec3::new(5.0, 0.0, 0.0),
        ];
        let edges = liquid_skin_edges(&positions, 1.0).unwrap();
        assert_eq!(edges, vec![[0, 1]]);
        assert!(liquid_skin_edges(&positions, 0.0).is_err());
        assert!((mean_edge_length(&positions, &edges) - 0.5).abs() < 1e-12);
        assert_eq!(mean_edge_length(&positions, &[]), 0.0);
    }

    #[test]
    fn web_stretch_is_relative_to_the_rest_length() {
        let positions = vec![DVec3::zero(), DVec3::new(2.0, 0.0, 0.0)];
        let edges = vec![[0, 1]];
        assert!((web_stretch(&positions, &edges, 1.0) - 2.0).abs() < 1e-12);
        assert_eq!(web_stretch(&positions, &[], 1.0), 1.0);
        assert_eq!(web_stretch(&positions, &edges, 0.0), 1.0);
        assert_eq!(web_stretch(&positions, &[[0, 9]], 1.0), 1.0);
    }
}
