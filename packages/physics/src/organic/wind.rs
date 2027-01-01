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

//! Wind response for procedural trees.
//!
//! [`TreeWind`] wraps a [`Tree`] in the crate's [`crate::core::Solver`]
//! contract. Each node carries a displacement and a velocity relative to its
//! rest position; a node is pulled toward its parent's displacement by an
//! implicit damped spring (so thick branches bend less than twigs) and pushed
//! by a deterministic gusting wind field. The implicit update cannot blow up
//! for any stiffness, and with no wind every node settles back to rest.

use crate::{
    core::{
        CheckpointError, CheckpointReader, CheckpointWriter, Receipt, Solver,
        StepConfig, fnv1a64, hash_f64s,
    },
    organic::{OrganicError, Tree},
};
use montrs_math::DVec3;

/// Magic tag stamped into checkpoints of this solver.
const WIND_MAGIC: u32 = 0x5749_4E44;

/// Parameters of the wind field and branch springs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WindParams {
    /// Mean wind velocity in metres per second.
    pub base_wind: DVec3,
    /// Fraction of the wind velocity a node follows per second.
    pub drag: f64,
    /// Spring stiffness of a twig, in `1/s^2`.
    pub stiffness: f64,
    /// Velocity damping, in `1/s`.
    pub damping: f64,
    /// Relative gust amplitude; `0` gives a steady wind.
    pub gust_strength: f64,
    /// Gust angular frequency in radians per second.
    pub gust_frequency: f64,
    /// Residual tolerance reported in receipts.
    pub tolerance: f64,
}

impl Default for WindParams {
    fn default() -> Self {
        Self {
            base_wind: DVec3::new(1.5, 0.0, 0.0),
            drag: 1.2,
            stiffness: 12.0,
            damping: 2.0,
            gust_strength: 0.35,
            gust_frequency: 1.7,
            tolerance: 1e-6,
        }
    }
}

impl WindParams {
    /// Validate every field.
    pub fn validate(&self) -> Result<(), OrganicError> {
        if !self.base_wind.is_finite() {
            return Err(OrganicError::InvalidWind("base wind must be finite"));
        }
        if !(self.drag.is_finite() && self.drag >= 0.0) {
            return Err(OrganicError::InvalidWind(
                "drag must be finite and non-negative",
            ));
        }
        if !(self.stiffness.is_finite() && self.stiffness > 0.0) {
            return Err(OrganicError::InvalidWind(
                "stiffness must be finite and positive",
            ));
        }
        if !(self.damping.is_finite() && self.damping >= 0.0) {
            return Err(OrganicError::InvalidWind(
                "damping must be finite and non-negative",
            ));
        }
        if !(self.gust_strength.is_finite() && self.gust_strength >= 0.0) {
            return Err(OrganicError::InvalidWind(
                "gust strength must be finite and non-negative",
            ));
        }
        if !(self.gust_frequency.is_finite() && self.gust_frequency >= 0.0) {
            return Err(OrganicError::InvalidWind(
                "gust frequency must be finite and non-negative",
            ));
        }
        if !(self.tolerance.is_finite() && self.tolerance > 0.0) {
            return Err(OrganicError::InvalidWind(
                "tolerance must be finite and positive",
            ));
        }
        Ok(())
    }
}

/// A tree driven by wind, with per-node bending displacements.
#[derive(Clone, Debug, PartialEq)]
pub struct TreeWind {
    tree: Tree,
    params: WindParams,
    offsets: Vec<DVec3>,
    velocities: Vec<DVec3>,
    step_index: u64,
    time: f64,
}

impl TreeWind {
    /// Wrap `tree` in a wind solver.
    pub fn new(tree: Tree, params: WindParams) -> Result<Self, OrganicError> {
        params.validate()?;
        if tree.is_empty() {
            return Err(OrganicError::DegenerateGeometry);
        }
        let count = tree.len();
        Ok(Self {
            tree,
            params,
            offsets: vec![DVec3::zero(); count],
            velocities: vec![DVec3::zero(); count],
            step_index: 0,
            time: 0.0,
        })
    }

    /// The wrapped tree.
    pub fn tree(&self) -> &Tree {
        &self.tree
    }

    /// Wind parameters.
    pub fn params(&self) -> &WindParams {
        &self.params
    }

    /// Simulated time in seconds.
    pub fn time(&self) -> f64 {
        self.time
    }

    /// Number of steps taken.
    pub fn step_index(&self) -> u64 {
        self.step_index
    }

    /// Displacement of node `index` from its rest position.
    pub fn offset(&self, index: u32) -> Option<DVec3> {
        self.offsets.get(index as usize).copied()
    }

    /// Displaced world position of node `index`.
    pub fn position(&self, index: u32) -> Option<DVec3> {
        let node = self.tree.node(index)?;
        let offset = self.offset(index)?;
        Some(node.position + offset)
    }

    /// Velocity of node `index`.
    pub fn velocity(&self, index: u32) -> Option<DVec3> {
        self.velocities.get(index as usize).copied()
    }

    /// Largest displacement magnitude across all nodes.
    pub fn max_displacement(&self) -> f64 {
        self.offsets
            .iter()
            .map(|offset| offset.length())
            .fold(0.0_f64, f64::max)
    }

    /// Reset every node to rest.
    pub fn reset(&mut self) {
        for offset in &mut self.offsets {
            *offset = DVec3::zero();
        }
        for velocity in &mut self.velocities {
            *velocity = DVec3::zero();
        }
        self.time = 0.0;
    }

    /// Wind velocity at a node at the current simulated time.
    fn local_wind(&self, index: usize, seed: u64) -> DVec3 {
        let node = &self.tree.nodes()[index];
        let phase = node.phase
            + node.azimuth * 0.25
            + self.time * self.params.gust_frequency
            + (seed % 1024) as f64 * 1e-3;
        let swell = 0.5 + 0.5 * (phase * 0.618 + node.depth as f64).sin();
        let gust = 1.0 + self.params.gust_strength * phase.sin() * swell;
        self.params.base_wind * gust
    }

    /// One substep; returns the largest node speed afterwards.
    fn substep(&mut self, dt: f64, seed: u64) -> f64 {
        let tip_radius = self.tree.params().tip_radius.max(1e-6);
        let max_bend = self.tree.height().max(1.0);
        let count = self.tree.len();
        let mut max_speed = 0.0_f64;
        for index in 0..count {
            let node = self.tree.nodes()[index];
            let parent_offset = match node.parent {
                Some(parent) => self.offsets[parent as usize],
                None => DVec3::zero(),
            };
            let rel_offset = self.offsets[index] - parent_offset;
            let stiffness = self.params.stiffness
                * (node.radius / tip_radius).powi(2).min(64.0);
            let damping = self.params.damping;
            let wind = self.local_wind(index, seed);
            let drive = wind * self.params.drag;
            // Implicit Euler for the damped spring:
            //   v' = (v + dt * (drive - k * rel_offset)) / (1 + dt*d + dt^2*k)
            let denominator = 1.0 + dt * damping + dt * dt * stiffness;
            let mut velocity = (self.velocities[index]
                + (drive - rel_offset * stiffness) * dt)
                / denominator;
            let mut offset = self.offsets[index] + velocity * dt;
            let relative = offset - parent_offset;
            if relative.length() > max_bend {
                offset =
                    parent_offset + relative * (max_bend / relative.length());
                velocity = DVec3::zero();
            }
            if !offset.is_finite() || !velocity.is_finite() {
                offset = DVec3::zero();
                velocity = DVec3::zero();
            }
            self.offsets[index] = offset;
            self.velocities[index] = velocity;
            max_speed = max_speed.max(velocity.length());
        }
        max_speed
    }
}

impl Solver for TreeWind {
    fn step(&mut self, config: &StepConfig) -> Receipt {
        let step = self.step_index;
        if config.validate().is_err() {
            return Receipt::new(
                step,
                config.dt,
                f64::INFINITY,
                0,
                false,
                self.state_hash(),
            );
        }
        let substeps = config.substeps.max(1);
        let dt = config.substep_dt();
        let mut residual = 0.0_f64;
        for _ in 0..substeps {
            residual = residual.max(self.substep(dt, config.seed));
        }
        self.time += config.dt;
        self.step_index = step + 1;
        let converged = residual.is_finite();
        Receipt::new(
            step,
            config.dt,
            residual,
            substeps,
            converged,
            self.state_hash(),
        )
    }

    fn checkpoint(&self) -> Vec<u8> {
        let mut writer = CheckpointWriter::new();
        writer.u32(WIND_MAGIC);
        writer.u64(self.tree.fingerprint());
        writer.u64(self.step_index);
        writer.f64(self.time);
        write_params(&mut writer, &self.params);
        writer.u32(self.offsets.len() as u32);
        for (offset, velocity) in self.offsets.iter().zip(&self.velocities) {
            write_vec3(&mut writer, *offset);
            write_vec3(&mut writer, *velocity);
        }
        writer.finish()
    }

    fn restore(&mut self, bytes: &[u8]) -> Result<(), CheckpointError> {
        let mut reader = CheckpointReader::open(bytes)?;
        if reader.u32()? != WIND_MAGIC {
            return Err(CheckpointError::Malformed("wind magic"));
        }
        let fingerprint = reader.u64()?;
        if fingerprint != self.tree.fingerprint() {
            return Err(CheckpointError::Malformed("tree fingerprint"));
        }
        let step_index = reader.u64()?;
        let time = reader.f64()?;
        if !time.is_finite() {
            return Err(CheckpointError::Malformed("time"));
        }
        let params = read_params(&mut reader)?;
        params
            .validate()
            .map_err(|_| CheckpointError::Malformed("wind params"))?;
        let count = reader.u32()? as usize;
        if count != self.tree.len() {
            return Err(CheckpointError::Malformed("node count"));
        }
        let mut offsets = Vec::with_capacity(count);
        let mut velocities = Vec::with_capacity(count);
        for _ in 0..count {
            let offset = read_vec3(&mut reader)?;
            let velocity = read_vec3(&mut reader)?;
            if !offset.is_finite() || !velocity.is_finite() {
                return Err(CheckpointError::Malformed("node state"));
            }
            offsets.push(offset);
            velocities.push(velocity);
        }
        if !reader.is_empty() {
            return Err(CheckpointError::Malformed("trailing bytes"));
        }
        self.params = params;
        self.step_index = step_index;
        self.time = time;
        self.offsets = offsets;
        self.velocities = velocities;
        Ok(())
    }

    fn state_hash(&self) -> u64 {
        let mut values = Vec::with_capacity(self.offsets.len() * 6 + 2);
        values.push(self.time);
        values.push(self.step_index as f64);
        for (offset, velocity) in self.offsets.iter().zip(&self.velocities) {
            values.extend_from_slice(&[
                offset.x, offset.y, offset.z, velocity.x, velocity.y,
                velocity.z,
            ]);
        }
        hash_f64s(&values) ^ fnv1a64(&self.tree.fingerprint().to_le_bytes())
    }
}

fn write_vec3(writer: &mut CheckpointWriter, v: DVec3) {
    writer.f64(v.x).f64(v.y).f64(v.z);
}

fn read_vec3(
    reader: &mut CheckpointReader<'_>,
) -> Result<DVec3, CheckpointError> {
    Ok(DVec3::new(reader.f64()?, reader.f64()?, reader.f64()?))
}

fn write_params(writer: &mut CheckpointWriter, params: &WindParams) {
    write_vec3(writer, params.base_wind);
    writer
        .f64(params.drag)
        .f64(params.stiffness)
        .f64(params.damping)
        .f64(params.gust_strength)
        .f64(params.gust_frequency)
        .f64(params.tolerance);
}

fn read_params(
    reader: &mut CheckpointReader<'_>,
) -> Result<WindParams, CheckpointError> {
    Ok(WindParams {
        base_wind: read_vec3(reader)?,
        drag: reader.f64()?,
        stiffness: reader.f64()?,
        damping: reader.f64()?,
        gust_strength: reader.f64()?,
        gust_frequency: reader.f64()?,
        tolerance: reader.f64()?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::organic::Species;

    fn tree() -> Tree {
        let params = crate::organic::TreeParams {
            growth_steps: 4,
            ..Species::Oak.params()
        };
        Tree::generate(params, 11).unwrap()
    }

    fn config() -> StepConfig {
        StepConfig {
            dt: 1.0 / 60.0,
            substeps: 2,
            solver_iterations: 1,
            seed: 3,
        }
    }

    #[test]
    fn validation_rejects_bad_parameters() {
        let good = WindParams::default();
        assert!(good.validate().is_ok());
        let bad = WindParams {
            base_wind: DVec3::new(f64::NAN, 0.0, 0.0),
            ..good
        };
        assert!(bad.validate().is_err());
        let bad = WindParams {
            stiffness: 0.0,
            ..good
        };
        assert!(bad.validate().is_err());
        let bad = WindParams {
            damping: -1.0,
            ..good
        };
        assert!(bad.validate().is_err());
        let bad = WindParams {
            tolerance: 0.0,
            ..good
        };
        assert!(bad.validate().is_err());
    }

    #[test]
    fn wind_pushes_the_crown_downwind_and_converges() {
        let tree = tree();
        let mut wind =
            TreeWind::new(tree.clone(), WindParams::default()).unwrap();
        let receipt = wind.step(&config());
        assert!(receipt.converged);
        assert_eq!(receipt.step, 0);
        for _ in 0..60 {
            wind.step(&config());
        }
        assert!(wind.max_displacement() > 1e-4);
        let tips = tree.tips();
        let tip = *tips.last().unwrap();
        let offset = wind.offset(tip).unwrap();
        assert!(offset.x > 0.0, "crown moved downwind: {offset:?}");
        assert!(wind.max_displacement().is_finite());
        let tip_position = wind.position(tip).unwrap();
        let rest = tree.node(tip).unwrap().position;
        assert!((tip_position - rest - offset).length() < 1e-12);
        // No wind: the tree relaxes to rest.
        let mut calm = TreeWind::new(
            tree,
            WindParams {
                base_wind: DVec3::zero(),
                gust_strength: 0.0,
                ..WindParams::default()
            },
        )
        .unwrap();
        calm.offsets[1] = DVec3::new(0.1, 0.0, 0.0);
        for _ in 0..240 {
            calm.step(&config());
        }
        assert!(calm.max_displacement() < 1e-3);
    }

    #[test]
    fn checkpoints_are_lossless_and_reject_foreign_payloads() {
        let mut a = TreeWind::new(tree(), WindParams::default()).unwrap();
        let mut b = TreeWind::new(tree(), WindParams::default()).unwrap();
        for _ in 0..5 {
            a.step(&config());
            b.step(&config());
        }
        assert_eq!(a.state_hash(), b.state_hash());
        let checkpoint = a.checkpoint();
        let mut restored =
            TreeWind::new(tree(), WindParams::default()).unwrap();
        restored.restore(&checkpoint).unwrap();
        assert_eq!(restored.state_hash(), a.state_hash());
        assert_eq!(restored.time(), a.time());
        assert_eq!(restored.step_index(), a.step_index());
        let mut corrupted = checkpoint.clone();
        let last = corrupted.len() - 9;
        corrupted[last] ^= 0xFF;
        assert!(restored.restore(&corrupted).is_err());
        let other = Tree::generate(
            crate::organic::TreeParams {
                growth_steps: 3,
                ..Species::Oak.params()
            },
            11,
        )
        .unwrap();
        let mut foreign = TreeWind::new(other, WindParams::default()).unwrap();
        assert!(matches!(
            foreign.restore(&checkpoint),
            Err(CheckpointError::Malformed(_))
        ));
    }

    #[test]
    fn invalid_step_config_does_not_advance() {
        let mut wind = TreeWind::new(tree(), WindParams::default()).unwrap();
        let before = wind.state_hash();
        let receipt = wind.step(&StepConfig {
            dt: 0.0,
            ..StepConfig::default()
        });
        assert!(!receipt.converged);
        assert_eq!(wind.state_hash(), before);
    }
}
