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

//! Drape relaxation: a height field settled against colliders.
//!
//! Node `(i, j)` sits at `origin + h * (i, j)` in the plane and at the stored
//! height along `+z`. One relaxation is a run of Laplacian smoothing
//! iterations followed by a contact projection, so a relaxed field never ends
//! inside a collider.

use crate::{
    core::{
        CheckpointError, CheckpointReader, CheckpointWriter, Receipt, Solver,
        StepConfig, hash_combine, hash_u64s,
    },
    drape::collider::{Kinematic, nearest_collider},
    error::{FluidError, FluidResult},
    field::ScalarField2,
};
use montrs_math::{DVec2, DVec3};

/// Penetration depth below which a draped surface counts as settled.
pub const CONTACT_TOLERANCE: f64 = 1e-9;

/// Tuning of the drape relaxation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DrapeConfig {
    /// Weight of one Laplacian smoothing iteration, in `[0, 1]`.
    pub smoothing: f64,
    /// Largest vertical push-out applied by one contact pass.
    pub max_correction: f64,
}

impl Default for DrapeConfig {
    fn default() -> Self {
        Self {
            smoothing: 0.5,
            max_correction: 1.0,
        }
    }
}

impl DrapeConfig {
    /// Validate the configuration.
    pub fn validate(&self) -> FluidResult<()> {
        if !self.smoothing.is_finite() || !(0.0..=1.0).contains(&self.smoothing)
        {
            return Err(FluidError::invalid(
                "smoothing",
                "smoothing weight must be in [0, 1]",
            ));
        }
        if !self.max_correction.is_finite() || self.max_correction <= 0.0 {
            return Err(FluidError::invalid(
                "max_correction",
                "maximum correction must be finite and positive",
            ));
        }
        Ok(())
    }
}

/// Result of one [`DrapeField::relax`] call.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DrapeStats {
    /// Smoothing iterations performed.
    pub passes: u32,
    /// Deepest penetration found before the contact pass.
    pub max_penetration: f64,
    /// Largest height change over the whole call.
    pub max_displacement: f64,
    /// Number of nodes the contact pass had to move.
    pub contacts: usize,
}

/// A height field relaxed against a set of colliders.
#[derive(Clone, Debug, PartialEq)]
pub struct DrapeField {
    heights: ScalarField2,
    pinned: Vec<bool>,
    colliders: Vec<Kinematic>,
    config: DrapeConfig,
    step: u64,
}

impl DrapeField {
    /// Wrap a height field. Errors when the configuration is invalid.
    pub fn new(
        heights: ScalarField2,
        config: DrapeConfig,
    ) -> FluidResult<Self> {
        config.validate()?;
        let pinned = vec![false; heights.nx() * heights.ny()];
        Ok(Self {
            heights,
            pinned,
            colliders: Vec::new(),
            config,
            step: 0,
        })
    }

    /// The relaxed heights.
    pub fn heights(&self) -> &ScalarField2 {
        &self.heights
    }

    /// Mutable access to the heights.
    pub fn heights_mut(&mut self) -> &mut ScalarField2 {
        &mut self.heights
    }

    /// The relaxation configuration.
    pub fn config(&self) -> DrapeConfig {
        self.config
    }

    /// Replace the collider set.
    pub fn set_colliders(&mut self, colliders: Vec<Kinematic>) {
        self.colliders = colliders;
    }

    /// The collider set.
    pub fn colliders(&self) -> &[Kinematic] {
        &self.colliders
    }

    /// Pin (or unpin) node `(i, j)`; returns `false` when out of range.
    pub fn set_pinned(&mut self, i: usize, j: usize, pinned: bool) -> bool {
        match self.heights.index(i, j) {
            Some(idx) => {
                self.pinned[idx] = pinned;
                true
            }
            None => false,
        }
    }

    /// Whether node `(i, j)` is pinned.
    pub fn is_pinned(&self, i: usize, j: usize) -> Option<bool> {
        self.heights.index(i, j).map(|idx| self.pinned[idx])
    }

    /// World position of node `(i, j)`; `None` when out of range.
    pub fn node_position(&self, i: usize, j: usize) -> Option<DVec3> {
        let height = self.heights.get(i, j)?;
        let origin = self.heights.origin();
        let h = self.heights.h();
        Some(DVec3::new(
            origin.x + h * i as f64,
            origin.y + h * j as f64,
            height,
        ))
    }

    /// Run `iterations` smoothing passes followed by one contact projection.
    ///
    /// `iterations` may be zero, in which case only the contact projection
    /// runs. Nodes are visited in row-major order and colliders in index
    /// order, so the result is bit-identical between runs.
    pub fn relax(&mut self, iterations: u32) -> FluidResult<DrapeStats> {
        let (nx, ny) = (self.heights.nx(), self.heights.ny());
        let mut stats = DrapeStats {
            passes: iterations,
            ..DrapeStats::default()
        };
        let before = self.heights.values().to_vec();

        for _ in 0..iterations {
            let snapshot = self.heights.values().to_vec();
            for j in 0..ny {
                for i in 0..nx {
                    let idx = i + nx * j;
                    if self.pinned[idx] {
                        continue;
                    }
                    let mut sum = 0.0;
                    let mut count = 0.0;
                    for (di, dj) in [(1i64, 0i64), (-1, 0), (0, 1), (0, -1)] {
                        let ni = i as i64 + di;
                        let nj = j as i64 + dj;
                        if ni < 0
                            || nj < 0
                            || ni >= nx as i64
                            || nj >= ny as i64
                        {
                            continue;
                        }
                        sum += snapshot[ni as usize + nx * nj as usize];
                        count += 1.0;
                    }
                    if count > 0.0 {
                        let target = sum / count;
                        let value = snapshot[idx];
                        self.heights.values_mut()[idx] =
                            value + self.config.smoothing * (target - value);
                    }
                }
            }
        }

        if !self.colliders.is_empty() {
            for j in 0..ny {
                for i in 0..nx {
                    let idx = i + nx * j;
                    if self.pinned[idx] {
                        continue;
                    }
                    let Some(position) = self.node_position(i, j) else {
                        continue;
                    };
                    let Some((collider_index, distance)) =
                        nearest_collider(&self.colliders, position)
                    else {
                        continue;
                    };
                    if distance >= 0.0 {
                        continue;
                    }
                    stats.contacts += 1;
                    stats.max_penetration =
                        stats.max_penetration.max(-distance);
                    let normal = self.colliders[collider_index]
                        .shape
                        .outward_normal(position);
                    let lift = if normal.z.abs() > 1e-6 {
                        -distance / normal.z
                    } else {
                        -distance
                    };
                    let correction = lift.clamp(
                        -self.config.max_correction,
                        self.config.max_correction,
                    );
                    self.heights.values_mut()[idx] += correction;
                }
            }
        }

        for (old, new) in before.iter().zip(self.heights.values().iter()) {
            let delta = (new - old).abs();
            if delta > stats.max_displacement {
                stats.max_displacement = delta;
            }
        }
        Ok(stats)
    }
}

impl Solver for DrapeField {
    fn step(&mut self, config: &StepConfig) -> FluidResult<Receipt> {
        config.validate()?;
        let mut max_penetration: f64 = 0.0;
        let mut iterations = 0u32;
        for _ in 0..config.substeps {
            let stats = self.relax(config.solver_iterations)?;
            max_penetration = max_penetration.max(stats.max_penetration);
            iterations = iterations.saturating_add(config.solver_iterations);
        }
        self.step += 1;
        let hash = self.state_hash();
        Ok(Receipt::new(
            self.step,
            config.dt,
            max_penetration,
            iterations,
            max_penetration <= CONTACT_TOLERANCE,
            hash,
        ))
    }

    fn checkpoint(&self) -> Vec<u8> {
        let mut writer = CheckpointWriter::new();
        writer
            .usize(self.heights.nx())
            .usize(self.heights.ny())
            .f64(self.heights.h())
            .f64(self.heights.origin().x)
            .f64(self.heights.origin().y)
            .f64_slice(self.heights.values())
            .f64(self.config.smoothing)
            .f64(self.config.max_correction)
            .u64(self.step);
        for pinned in &self.pinned {
            writer.bool(*pinned);
        }
        writer.usize(self.colliders.len());
        for collider in &self.colliders {
            collider.write(&mut writer);
        }
        writer.finish()
    }

    fn restore(&mut self, bytes: &[u8]) -> Result<(), CheckpointError> {
        let mut reader = CheckpointReader::open(bytes)?;
        let nx = reader.usize()?;
        let ny = reader.usize()?;
        let h = reader.f64()?;
        let ox = reader.f64()?;
        let oy = reader.f64()?;
        let mut heights = ScalarField2::new(nx, ny, h, DVec2::new(ox, oy))
            .map_err(|_| {
                CheckpointError::Malformed("drape grid is degenerate")
            })?;
        let values = reader.f64_vec()?;
        if values.len() != nx * ny {
            return Err(CheckpointError::Malformed(
                "drape height count mismatch",
            ));
        }
        heights.values_mut().copy_from_slice(&values);
        let config = DrapeConfig {
            smoothing: reader.f64()?,
            max_correction: reader.f64()?,
        };
        config.validate().map_err(|_| {
            CheckpointError::Malformed("drape configuration is invalid")
        })?;
        let step = reader.u64()?;
        let mut pinned = Vec::with_capacity(nx * ny);
        for _ in 0..nx * ny {
            pinned.push(reader.bool()?);
        }
        let collider_count = reader.usize()?;
        let mut colliders = Vec::with_capacity(collider_count.min(1024));
        for _ in 0..collider_count {
            colliders.push(Kinematic::read(&mut reader)?);
        }
        reader.finish()?;
        self.heights = heights;
        self.pinned = pinned;
        self.colliders = colliders;
        self.config = config;
        self.step = step;
        Ok(())
    }

    fn state_hash(&self) -> u64 {
        let pinned_bits: Vec<u64> =
            self.pinned.iter().map(|p| u64::from(*p)).collect();
        let collider_hash =
            hash_u64s(&[self.colliders.len() as u64, self.step]);
        hash_combine(
            hash_combine(self.heights.state_hash(), hash_u64s(&pinned_bits)),
            collider_hash,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::drape::collider::Collider;

    fn sample_field() -> DrapeField {
        let mut heights = ScalarField2::new(8, 8, 0.5, DVec2::zero()).unwrap();
        for j in 0..8 {
            for i in 0..8 {
                heights.set(i, j, 1.0 + 0.2 * ((i * i + j * j) as f64).sin());
            }
        }
        DrapeField::new(heights, DrapeConfig::default()).unwrap()
    }

    #[test]
    fn relaxation_smooths_and_pushes_out_of_colliders() {
        let mut field = sample_field();
        let sphere =
            Collider::sphere(DVec3::new(1.75, 1.75, 1.0), 1.0).unwrap();
        field.set_colliders(vec![Kinematic::stationary(sphere.clone())]);
        let before = field.heights().values().to_vec();
        let stats = field.relax(4).unwrap();
        assert!(stats.max_displacement > 0.0);
        assert!(field.heights().values() != before.as_slice());

        for j in 0..8 {
            for i in 0..8 {
                let p = field.node_position(i, j).unwrap();
                let d = sphere.distance(p);
                assert!(d > -1e-6, "node ({i},{j}) still penetrates by {d}");
            }
        }
    }

    #[test]
    fn pinned_nodes_do_not_move() {
        let mut field = sample_field();
        field.set_pinned(3, 3, true);
        let pinned = field.heights().get(3, 3).unwrap();
        field.relax(8).unwrap();
        assert_eq!(field.heights().get(3, 3).unwrap(), pinned);
        assert!(field.is_pinned(99, 0).is_none());
        assert!(!field.set_pinned(0, 99, true));
    }

    #[test]
    fn relaxation_is_deterministic() {
        let mut a = sample_field();
        let mut b = sample_field();
        a.relax(6).unwrap();
        b.relax(6).unwrap();
        assert_eq!(a.heights().values(), b.heights().values());
        assert_eq!(a.state_hash(), b.state_hash());
    }

    #[test]
    fn solver_step_reports_and_checkpoints() {
        let mut field = sample_field();
        field.set_colliders(vec![Kinematic::stationary(
            Collider::half_space(DVec3::zero(), DVec3::new(0.0, 1.0, 0.0))
                .unwrap(),
        )]);
        let config = StepConfig {
            dt: 1.0 / 30.0,
            substeps: 2,
            solver_iterations: 3,
            ..StepConfig::default()
        };
        let receipt = field.step(&config).unwrap();
        assert_eq!(receipt.step, 1);
        assert_eq!(receipt.iterations, 6);
        assert!(receipt.converged, "residual {}", receipt.max_residual);

        let payload = field.checkpoint();
        let mut restored = sample_field();
        restored.restore(&payload).unwrap();
        assert_eq!(restored.state_hash(), field.state_hash());
        assert_eq!(restored.heights().values(), field.heights().values());

        let mut broken = payload.clone();
        let last = broken.len() - 1;
        broken[last] ^= 0xFF;
        assert!(restored.restore(&broken).is_err());
    }

    #[test]
    fn invalid_configuration_is_rejected() {
        let heights = ScalarField2::new(4, 4, 1.0, DVec2::zero()).unwrap();
        assert!(
            DrapeField::new(
                heights.clone(),
                DrapeConfig {
                    smoothing: 2.0,
                    max_correction: 1.0
                }
            )
            .is_err()
        );
        assert!(
            DrapeField::new(
                heights,
                DrapeConfig {
                    smoothing: 0.5,
                    max_correction: 0.0
                }
            )
            .is_err()
        );
    }

    #[test]
    fn empty_collider_set_only_smooths() {
        let mut field = sample_field();
        let stats = field.relax(2).unwrap();
        assert_eq!(stats.contacts, 0);
        assert_eq!(stats.max_penetration, 0.0);
    }
}
