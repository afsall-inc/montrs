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

//! Hair: Cosserat rods with Van Wyk volume preservation and grooming.
//!
//! A [`CosseratRod`] is an inextensible chain of nodes carrying a material
//! frame per node. Stretch and bend are solved as XPBD distance constraints
//! (bend uses the two-segment chord), twist relaxes the frame toward parallel
//! transport along the tangent, and a bundle of rods is kept from collapsing
//! by the Van Wyk volume constraint, which enforces a minimum spacing between
//! neighbouring strands. [`HairSystem`] implements the crate [`Solver`]
//! contract: fixed steps, deterministic hashing and lossless checkpoints.
//!
//! Grooming edits the rest pose: shortening, helical curl, clumping toward a
//! guide strand and seeded frizz. The root of every strand stays pinned.

use crate::core::{
    CheckpointError, CheckpointReader, CheckpointWriter, Receipt, Solver,
    StepConfig, hash_f64s,
};
use montrs_math::{DQuat, DVec3, SplitMix64};
use thiserror::Error;

/// Magic word stamped into hair checkpoints.
const HAIR_MAGIC: u32 = 0x4841_4952;

/// Largest supported number of strands in one system.
pub const MAX_STRANDS: usize = 4096;
/// Largest supported node count per strand.
pub const MAX_NODES_PER_STRAND: usize = 64;

/// Everything that can go wrong while building or grooming hair.
#[derive(Clone, Debug, PartialEq, Error)]
pub enum HairError {
    /// A strand had non-finite or degenerate geometry.
    #[error("strand geometry must be finite and non-degenerate")]
    InvalidStrand,
    /// A parameter fell outside its valid range.
    #[error("hair parameters must be finite and within range")]
    InvalidParams,
    /// A grooming parameter fell outside its valid range.
    #[error("groom parameters must be finite and within range")]
    InvalidGroom,
    /// The system would exceed [`MAX_STRANDS`].
    #[error("too many hair strands")]
    TooManyStrands,
    /// A strand would exceed [`MAX_NODES_PER_STRAND`].
    #[error("too many nodes in a hair strand")]
    TooManyNodes,
    /// A rod index was out of range.
    #[error("hair strand index out of range")]
    StrandOutOfRange,
}

/// Global simulation parameters of a [`HairSystem`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HairParams {
    /// Gravity acceleration in metres per second squared.
    pub gravity: DVec3,
    /// Linear air drag in reciprocal seconds.
    pub drag: f64,
    /// XPBD compliance of segment stretch.
    pub stretch_compliance: f64,
    /// XPBD compliance of the two-segment bend chord.
    pub bend_compliance: f64,
    /// Rest chord factor for bending: `1.0` keeps straight rest rods straight.
    pub bend_rest_factor: f64,
    /// Fraction of the parallel-transport frame applied per iteration, in
    /// `(0, 1]`.
    pub twist_stiffness: f64,
    /// Fraction of the Van Wyk spacing violation removed per iteration, in
    /// `(0, 1]`.
    pub volume_stiffness: f64,
    /// Minimum spacing between neighbouring strands in metres.
    pub volume_radius: f64,
    /// Linear velocity damping in reciprocal seconds.
    pub damping: f64,
    /// Hard speed clamp in metres per second.
    pub max_speed: f64,
    /// Residual below which a step reports convergence.
    pub tolerance: f64,
}

impl Default for HairParams {
    fn default() -> Self {
        Self {
            gravity: DVec3::new(0.0, -9.81, 0.0),
            drag: 0.5,
            stretch_compliance: 0.0,
            bend_compliance: 1.0e-3,
            bend_rest_factor: 1.0,
            twist_stiffness: 0.25,
            volume_stiffness: 0.5,
            volume_radius: 0.01,
            damping: 0.1,
            max_speed: 50.0,
            tolerance: 1.0e-4,
        }
    }
}

impl HairParams {
    /// Validate every field.
    pub fn validate(&self) -> Result<(), HairError> {
        let finite = self.gravity.is_finite()
            && self.drag.is_finite()
            && self.stretch_compliance.is_finite()
            && self.bend_compliance.is_finite()
            && self.bend_rest_factor.is_finite()
            && self.twist_stiffness.is_finite()
            && self.volume_stiffness.is_finite()
            && self.volume_radius.is_finite()
            && self.damping.is_finite()
            && self.max_speed.is_finite()
            && self.tolerance.is_finite();
        let ranged = self.drag >= 0.0
            && self.stretch_compliance >= 0.0
            && self.bend_compliance >= 0.0
            && self.bend_rest_factor > 0.0
            && self.twist_stiffness > 0.0
            && self.twist_stiffness <= 1.0
            && self.volume_stiffness > 0.0
            && self.volume_stiffness <= 1.0
            && self.volume_radius >= 0.0
            && self.damping >= 0.0
            && self.max_speed > 0.0
            && self.tolerance >= 0.0;
        if finite && ranged {
            Ok(())
        } else {
            Err(HairError::InvalidParams)
        }
    }
}

/// Grooming edits applied to the rest pose of every strand.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GroomParams {
    /// Fraction of the strand length removed from the tip, in `[0, 0.95]`.
    pub shorten: f64,
    /// Helix radius of the curl in metres; `0` disables curling.
    pub curl_radius: f64,
    /// Number of helical turns along the full strand.
    pub curl_turns: f64,
    /// Fraction of each node pulled toward the guide strand, in `[0, 1]`.
    pub clump: f64,
    /// Frizz amplitude in metres; `0` disables frizz.
    pub frizz: f64,
    /// Seed for the deterministic frizz generator.
    pub seed: u64,
}

impl Default for GroomParams {
    fn default() -> Self {
        Self {
            shorten: 0.0,
            curl_radius: 0.0,
            curl_turns: 0.0,
            clump: 0.0,
            frizz: 0.0,
            seed: 0,
        }
    }
}

impl GroomParams {
    /// Validate every field.
    pub fn validate(&self) -> Result<(), HairError> {
        let finite = self.shorten.is_finite()
            && self.curl_radius.is_finite()
            && self.curl_turns.is_finite()
            && self.clump.is_finite()
            && self.frizz.is_finite();
        let ranged = (0.0..=0.95).contains(&self.shorten)
            && self.curl_radius >= 0.0
            && self.curl_turns >= 0.0
            && (0.0..=1.0).contains(&self.clump)
            && self.frizz >= 0.0;
        if finite && ranged {
            Ok(())
        } else {
            Err(HairError::InvalidGroom)
        }
    }
}

/// One hair strand: a Cosserat rod with pinned root.
#[derive(Clone, Debug, PartialEq)]
pub struct CosseratRod {
    positions: Vec<DVec3>,
    velocities: Vec<DVec3>,
    frames: Vec<DQuat>,
    rest_positions: Vec<DVec3>,
    rest_frames: Vec<DQuat>,
    rest_lengths: Vec<f64>,
    inv_mass: Vec<f64>,
    radius: Vec<f64>,
}

impl CosseratRod {
    /// Build a straight rod from `root` along `direction`.
    ///
    /// `segments` is the number of segments (so `segments + 1` nodes). The
    /// root is pinned and the remaining nodes share `mass` uniformly. The
    /// radius tapers linearly from `root_radius` to `tip_radius`.
    pub fn straight(
        root: DVec3,
        direction: DVec3,
        segment_length: f64,
        segments: usize,
        root_radius: f64,
        tip_radius: f64,
        mass: f64,
    ) -> Result<Self, HairError> {
        if !root.is_finite()
            || !direction.is_finite()
            || !segment_length.is_finite()
            || segment_length <= 0.0
            || segments == 0
            || segments + 1 > MAX_NODES_PER_STRAND
            || !root_radius.is_finite()
            || root_radius < 0.0
            || !tip_radius.is_finite()
            || tip_radius < 0.0
            || !mass.is_finite()
            || mass <= 0.0
        {
            return Err(HairError::InvalidStrand);
        }
        if segments >= MAX_NODES_PER_STRAND {
            return Err(HairError::TooManyNodes);
        }
        let Some(dir) = direction.try_normalize() else {
            return Err(HairError::InvalidStrand);
        };
        let count = segments + 1;
        let mut positions = Vec::with_capacity(count);
        for i in 0..count {
            positions.push(root + dir * (segment_length * i as f64));
        }
        let rest_lengths = vec![segment_length; segments];
        let base_frame =
            DQuat::from_rotation_arc(DVec3::new(0.0, 1.0, 0.0), dir);
        let frames = vec![base_frame; count];
        let inv_mass: Vec<f64> = (0..count)
            .map(|i| if i == 0 { 0.0 } else { 1.0 / mass })
            .collect();
        let radius: Vec<f64> = (0..count)
            .map(|i| {
                let t = i as f64 / segments as f64;
                root_radius + (tip_radius - root_radius) * t
            })
            .collect();
        Ok(Self {
            positions: positions.clone(),
            velocities: vec![DVec3::zero(); count],
            frames: frames.clone(),
            rest_positions: positions,
            rest_frames: frames,
            rest_lengths,
            inv_mass,
            radius,
        })
    }

    /// Current node positions, root first.
    pub fn positions(&self) -> &[DVec3] {
        &self.positions
    }

    /// Current node velocities.
    pub fn velocities(&self) -> &[DVec3] {
        &self.velocities
    }

    /// Material frame of every node; `frame.rotate(+Y)` is the tangent.
    pub fn frames(&self) -> &[DQuat] {
        &self.frames
    }

    /// Rest-pose node positions.
    pub fn rest_positions(&self) -> &[DVec3] {
        &self.rest_positions
    }

    /// Rest length of every segment.
    pub fn rest_lengths(&self) -> &[f64] {
        &self.rest_lengths
    }

    /// Node radii, root first.
    pub fn radius(&self) -> &[f64] {
        &self.radius
    }

    /// Inverse mass of every node; the pinned root is `0`.
    pub fn inv_mass(&self) -> &[f64] {
        &self.inv_mass
    }

    /// Number of nodes.
    pub fn node_count(&self) -> usize {
        self.positions.len()
    }

    /// Root position.
    pub fn root(&self) -> DVec3 {
        self.positions[0]
    }

    /// Tip position.
    pub fn tip(&self) -> DVec3 {
        *self
            .positions
            .last()
            .expect("a strand always has at least one node")
    }

    /// Total rest length of the strand.
    pub fn length(&self) -> f64 {
        self.rest_lengths.iter().sum()
    }

    /// Current polyline length.
    pub fn current_length(&self) -> f64 {
        self.positions
            .windows(2)
            .map(|pair| (pair[1] - pair[0]).length())
            .sum()
    }

    /// Rest-pose tip position.
    pub fn rest_tip(&self) -> DVec3 {
        *self
            .rest_positions
            .last()
            .expect("a strand always has at least one node")
    }

    /// Largest segment stretch relative to the rest length.
    pub fn max_stretch(&self) -> f64 {
        self.positions
            .windows(2)
            .zip(&self.rest_lengths)
            .map(|(pair, rest)| ((pair[1] - pair[0]).length() - rest).abs())
            .fold(0.0_f64, f64::max)
    }

    /// Groom the rest pose of this rod. `guide` is the rest polyline of the
    /// clumping guide, if any.
    pub fn groom(
        &mut self,
        params: &GroomParams,
        guide: Option<&[DVec3]>,
        rod_index: usize,
    ) -> Result<(), HairError> {
        params.validate()?;
        let count = self.rest_positions.len();
        let root = self.rest_positions[0];
        let rest_lengths: Vec<f64> = self
            .rest_positions
            .windows(2)
            .map(|pair| (pair[1] - pair[0]).length())
            .collect();
        let total: f64 = rest_lengths.iter().sum();
        if total.is_nan() || total <= 0.0 {
            return Err(HairError::InvalidStrand);
        }

        // 1. Shorten by resampling the polyline at arc lengths scaled by
        //    `1 - shorten`.
        let keep = 1.0 - params.shorten;
        let mut points = Vec::with_capacity(count);
        let mut original_s = 0.0_f64;
        for index in 0..count {
            let target_s = original_s * keep;
            let mut cursor = 0usize;
            let mut segment_start = 0.0_f64;
            while cursor + 1 < rest_lengths.len()
                && segment_start + rest_lengths[cursor] < target_s
            {
                segment_start += rest_lengths[cursor];
                cursor += 1;
            }
            let local = if cursor < rest_lengths.len() {
                (target_s - segment_start).clamp(0.0, rest_lengths[cursor])
            } else {
                rest_lengths[rest_lengths.len() - 1]
            };
            let a = self.rest_positions[cursor];
            let b = self.rest_positions[cursor + 1];
            let dir =
                (b - a).try_normalize().unwrap_or(DVec3::new(0.0, 1.0, 0.0));
            points.push(a + dir * local);
            if index < rest_lengths.len() {
                original_s += rest_lengths[index];
            }
        }
        // Root is always exact.
        points[0] = root;

        // 2. Curl around the straight root direction.
        if params.curl_radius > 0.0 && params.curl_turns > 0.0 {
            let axis = (self.rest_positions[1] - root)
                .try_normalize()
                .unwrap_or(DVec3::new(0.0, 1.0, 0.0));
            let reference = if axis.x.abs() < 0.8 {
                DVec3::new(1.0, 0.0, 0.0)
            } else {
                DVec3::new(0.0, 0.0, 1.0)
            };
            let Some(u) =
                (reference - axis * reference.dot(axis)).try_normalize()
            else {
                return Err(HairError::InvalidStrand);
            };
            let v = axis.cross(u);
            let total_kept = total * keep;
            for (index, point) in points.iter_mut().enumerate() {
                let s = if count > 1 {
                    total_kept * index as f64 / (count - 1) as f64
                } else {
                    0.0
                };
                let theta = std::f64::consts::TAU
                    * params.curl_turns
                    * (s / total_kept);
                let offset = u * (params.curl_radius * (theta.cos() - 1.0))
                    + v * (params.curl_radius * theta.sin());
                *point += offset;
            }
        }

        // 3. Clump toward the guide polyline.
        if params.clump > 0.0
            && let Some(guide) = guide
            && guide.len() >= 2
        {
            for (index, point) in points.iter_mut().enumerate().skip(1) {
                let t = index as f64 / (count - 1) as f64;
                let guide_index = t * (guide.len() - 1) as f64;
                let low = (guide_index.floor() as usize).min(guide.len() - 2);
                let frac = guide_index - low as f64;
                let target = guide[low] + (guide[low + 1] - guide[low]) * frac;
                *point += (target - *point) * params.clump;
            }
        }

        // 4. Deterministic frizz perpendicular to the local tangent.
        if params.frizz > 0.0 {
            let mut rng = SplitMix64::new(
                params.seed
                    ^ (rod_index as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15),
            );
            for index in 1..count {
                let tangent = (points[index] - points[index - 1])
                    .try_normalize()
                    .unwrap_or(DVec3::new(0.0, 1.0, 0.0));
                let mut rnd = DVec3::new(
                    rng.next_f64() * 2.0 - 1.0,
                    rng.next_f64() * 2.0 - 1.0,
                    rng.next_f64() * 2.0 - 1.0,
                );
                rnd -= tangent * rnd.dot(tangent);
                let t = index as f64 / (count - 1) as f64;
                points[index] += rnd * (params.frizz * t);
            }
        }

        if points.iter().any(|p| !p.is_finite()) {
            return Err(HairError::InvalidStrand);
        }
        let mut rest_lengths = Vec::with_capacity(points.len() - 1);
        for pair in points.windows(2) {
            let len = (pair[1] - pair[0]).length();
            if len.is_nan() || len <= 0.0 {
                return Err(HairError::InvalidStrand);
            }
            rest_lengths.push(len);
        }
        let base = (points[1] - points[0])
            .try_normalize()
            .unwrap_or(DVec3::new(0.0, 1.0, 0.0));
        let frame = DQuat::from_rotation_arc(DVec3::new(0.0, 1.0, 0.0), base);
        self.rest_frames = vec![frame; points.len()];
        self.rest_positions = points.clone();
        self.rest_lengths = rest_lengths;
        self.positions = points;
        self.velocities = vec![DVec3::zero(); count];
        self.frames = self.rest_frames.clone();
        Ok(())
    }
}

/// A deterministic bundle of Cosserat rods.
#[derive(Clone, Debug, PartialEq)]
pub struct HairSystem {
    rods: Vec<CosseratRod>,
    params: HairParams,
    step_index: u64,
}

impl HairSystem {
    /// Build a system from rods and parameters.
    pub fn new(
        rods: Vec<CosseratRod>,
        params: HairParams,
    ) -> Result<Self, HairError> {
        params.validate()?;
        if rods.len() > MAX_STRANDS {
            return Err(HairError::TooManyStrands);
        }
        for rod in &rods {
            if rod.positions.len() < 2
                || rod.positions.len() != rod.velocities.len()
                || rod.positions.len() != rod.frames.len()
                || rod.positions.len() != rod.rest_positions.len()
                || rod.positions.len() != rod.rest_frames.len()
                || rod.positions.len() != rod.rest_lengths.len() + 1
                || rod.positions.len() != rod.inv_mass.len()
                || rod.positions.len() != rod.radius.len()
                || rod.positions.len() > MAX_NODES_PER_STRAND
            {
                return Err(HairError::InvalidStrand);
            }
            if rod
                .positions
                .iter()
                .chain(&rod.rest_positions)
                .any(|p| !p.is_finite())
                || rod.velocities.iter().any(|v| !v.is_finite())
                || rod
                    .rest_lengths
                    .iter()
                    .any(|l| !(l.is_finite() && *l > 0.0))
            {
                return Err(HairError::InvalidStrand);
            }
        }
        Ok(Self {
            rods,
            params,
            step_index: 0,
        })
    }

    /// The rods, root first.
    pub fn rods(&self) -> &[CosseratRod] {
        &self.rods
    }

    /// Mutable access to one rod.
    pub fn rod_mut(
        &mut self,
        index: usize,
    ) -> Result<&mut CosseratRod, HairError> {
        self.rods.get_mut(index).ok_or(HairError::StrandOutOfRange)
    }

    /// Current parameters.
    pub fn params(&self) -> &HairParams {
        &self.params
    }

    /// Replace parameters after validation.
    pub fn set_params(&mut self, params: HairParams) -> Result<(), HairError> {
        params.validate()?;
        self.params = params;
        Ok(())
    }

    /// Number of outer steps performed so far.
    pub fn step_index(&self) -> u64 {
        self.step_index
    }

    /// Total number of nodes across every rod.
    pub fn total_nodes(&self) -> usize {
        self.rods.iter().map(|r| r.node_count()).sum()
    }

    /// Groom every rod with `params`; rod 0 is the clumping guide.
    pub fn groom(&mut self, params: &GroomParams) -> Result<(), HairError> {
        params.validate()?;
        for index in 0..self.rods.len() {
            let guide = if index == 0 {
                None
            } else {
                Some(self.rods[0].rest_positions().to_vec())
            };
            self.rods[index].groom(params, guide.as_deref(), index)?;
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn solve_segment(
        positions: &mut [DVec3],
        inv_mass: &[f64],
        a: usize,
        b: usize,
        rest: f64,
        compliance: f64,
        inv_dt_sq: f64,
        lambda: &mut f64,
    ) {
        let (wa, wb) = (inv_mass[a], inv_mass[b]);
        let w = wa + wb;
        if w <= 0.0 {
            return;
        }
        let delta = positions[a] - positions[b];
        let len = delta.length();
        if !len.is_finite() || len <= 1.0e-12 {
            return;
        }
        let dir = delta / len;
        let violation = len - rest;
        let alpha = compliance * inv_dt_sq;
        let dlambda = (-violation - alpha * *lambda) / (w + alpha);
        *lambda += dlambda;
        positions[a] += dir * (wa * dlambda);
        positions[b] -= dir * (wb * dlambda);
    }

    fn substep(&mut self, dt: f64, iterations: u32) -> f64 {
        let params = self.params;
        let mut residual = 0.0_f64;
        let previous: Vec<Vec<DVec3>> =
            self.rods.iter().map(|rod| rod.positions.clone()).collect();
        for rod in &mut self.rods {
            for index in 0..rod.positions.len() {
                if rod.inv_mass[index] <= 0.0 {
                    continue;
                }
                let mut velocity = rod.velocities[index];
                velocity += params.gravity * dt;
                velocity *= 1.0 / (1.0 + params.drag * dt);
                rod.velocities[index] = velocity;
                rod.positions[index] += velocity * dt;
            }
        }
        let inv_dt_sq = 1.0 / (dt * dt);
        let mut stretch_lambdas: Vec<Vec<f64>> = self
            .rods
            .iter()
            .map(|rod| vec![0.0; rod.rest_lengths.len()])
            .collect();
        let mut bend_lambdas: Vec<Vec<f64>> = self
            .rods
            .iter()
            .map(|rod| vec![0.0; rod.rest_lengths.len().saturating_sub(1)])
            .collect();
        for _ in 0..iterations.max(1) {
            // Stretch and bend chords.
            for (rod_index, rod) in self.rods.iter_mut().enumerate() {
                let count = rod.positions.len();
                for (segment, lambda) in
                    stretch_lambdas[rod_index].iter_mut().enumerate()
                {
                    Self::solve_segment(
                        &mut rod.positions,
                        &rod.inv_mass,
                        segment,
                        segment + 1,
                        rod.rest_lengths[segment],
                        params.stretch_compliance,
                        inv_dt_sq,
                        lambda,
                    );
                }
                for middle in 1..count.saturating_sub(1) {
                    let a = middle - 1;
                    let b = middle + 1;
                    let rest = (rod.rest_positions[a] - rod.rest_positions[b])
                        .length()
                        * params.bend_rest_factor;
                    Self::solve_segment(
                        &mut rod.positions,
                        &rod.inv_mass,
                        a,
                        b,
                        rest,
                        params.bend_compliance,
                        inv_dt_sq,
                        &mut bend_lambdas[rod_index][middle - 1],
                    );
                }
            }
            // Van Wyk volume preservation between neighbouring strands.
            if params.volume_radius > 0.0 {
                for pair in 0..self.rods.len().saturating_sub(1) {
                    let (left, right) = self.rods.split_at_mut(pair + 1);
                    let rod_a = &mut left[pair];
                    let rod_b = &mut right[0];
                    let shared = rod_a.node_count().min(rod_b.node_count());
                    for node in 1..shared {
                        let (wa, wb) =
                            (rod_a.inv_mass[node], rod_b.inv_mass[node]);
                        let w = wa + wb;
                        if w <= 0.0 {
                            continue;
                        }
                        let delta =
                            rod_b.positions[node] - rod_a.positions[node];
                        let len = delta.length();
                        if len >= params.volume_radius {
                            continue;
                        }
                        let dir = delta
                            .try_normalize()
                            .unwrap_or_else(|| DVec3::new(1.0, 0.0, 0.0));
                        let push = (params.volume_radius - len)
                            * params.volume_stiffness;
                        rod_a.positions[node] -= dir * (push * wa / w);
                        rod_b.positions[node] += dir * (push * wb / w);
                    }
                }
            }
            // Twist: relax each frame toward parallel transport.
            for rod in &mut self.rods {
                let count = rod.positions.len();
                if count < 2 {
                    continue;
                }
                let first = (rod.positions[1] - rod.positions[0])
                    .try_normalize()
                    .unwrap_or(DVec3::new(0.0, 1.0, 0.0));
                let align =
                    DQuat::from_rotation_arc(DVec3::new(0.0, 1.0, 0.0), first);
                rod.frames[0] =
                    rod.frames[0].slerp(align, params.twist_stiffness);
                for index in 1..count {
                    let prev_tangent = (rod.positions[index]
                        - rod.positions[index - 1])
                        .try_normalize()
                        .unwrap_or(DVec3::new(0.0, 1.0, 0.0));
                    let tangent = if index + 1 < count {
                        (rod.positions[index + 1] - rod.positions[index])
                            .try_normalize()
                            .unwrap_or(prev_tangent)
                    } else {
                        prev_tangent
                    };
                    let q = DQuat::from_rotation_arc(prev_tangent, tangent);
                    let desired = q.mul_quat(rod.frames[index - 1]);
                    rod.frames[index] = rod.frames[index]
                        .slerp(desired, params.twist_stiffness);
                }
            }
        }
        // Velocities from positions, with damping and speed clamp.
        for (rod_index, rod) in self.rods.iter_mut().enumerate() {
            for (index, prev) in previous[rod_index].iter().enumerate() {
                if rod.inv_mass[index] <= 0.0 {
                    rod.velocities[index] = DVec3::zero();
                    continue;
                }
                let mut velocity = (rod.positions[index] - *prev) / dt;
                velocity *= 1.0 / (1.0 + params.damping * dt);
                let speed = velocity.length();
                if speed > params.max_speed {
                    velocity *= params.max_speed / speed;
                }
                rod.velocities[index] = velocity;
            }
            residual = residual.max(rod.max_stretch());
            for (pair, rest) in rod.positions.windows(2).zip(&rod.rest_lengths)
            {
                let len = (pair[1] - pair[0]).length();
                if !len.is_finite() {
                    return f64::INFINITY;
                }
                residual = residual.max((len - rest).abs());
            }
            for index in 1..rod.positions.len().saturating_sub(1) {
                let rest = (rod.rest_positions[index - 1]
                    - rod.rest_positions[index + 1])
                    .length()
                    * params.bend_rest_factor;
                let len = (rod.positions[index - 1] - rod.positions[index + 1])
                    .length();
                residual = residual.max((len - rest).abs());
            }
            if rod.positions.iter().any(|p| !p.is_finite())
                || rod.velocities.iter().any(|v| !v.is_finite())
            {
                return f64::INFINITY;
            }
        }
        if params.volume_radius > 0.0 {
            for pair in 0..self.rods.len().saturating_sub(1) {
                let (left, right) = self.rods.split_at(pair + 1);
                let rod_a = &left[pair];
                let rod_b = &right[0];
                let shared = rod_a.node_count().min(rod_b.node_count());
                for node in 1..shared {
                    let len = (rod_b.positions[node] - rod_a.positions[node])
                        .length();
                    residual =
                        residual.max((params.volume_radius - len).max(0.0));
                }
            }
        }
        residual
    }
}

impl Solver for HairSystem {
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
            residual = residual.max(self.substep(dt, config.solver_iterations));
        }
        self.step_index = step + 1;
        Receipt::new(
            step,
            config.dt,
            residual,
            config.solver_iterations,
            residual.is_finite() && residual <= self.params.tolerance,
            self.state_hash(),
        )
    }

    fn checkpoint(&self) -> Vec<u8> {
        let mut writer = CheckpointWriter::new();
        writer.u32(HAIR_MAGIC);
        write_params(&mut writer, &self.params);
        writer.u64(self.step_index);
        writer.u32(self.rods.len() as u32);
        for rod in &self.rods {
            writer.u32(rod.positions.len() as u32);
            for value in [&rod.positions, &rod.velocities, &rod.rest_positions]
            {
                for point in value {
                    writer.f64(point.x).f64(point.y).f64(point.z);
                }
            }
            for frame in &rod.frames {
                writer.f64(frame.x).f64(frame.y).f64(frame.z).f64(frame.w);
            }
            for frame in &rod.rest_frames {
                writer.f64(frame.x).f64(frame.y).f64(frame.z).f64(frame.w);
            }
            for length in &rod.rest_lengths {
                writer.f64(*length);
            }
            for inv in &rod.inv_mass {
                writer.f64(*inv);
            }
            for radius in &rod.radius {
                writer.f64(*radius);
            }
        }
        writer.finish()
    }

    fn restore(&mut self, bytes: &[u8]) -> Result<(), CheckpointError> {
        let mut reader = CheckpointReader::open(bytes)?;
        if reader.u32()? != HAIR_MAGIC {
            return Err(CheckpointError::Malformed("not a hair checkpoint"));
        }
        let params = read_params(&mut reader)?;
        let step_index = reader.u64()?;
        let rod_count = reader.u32()? as usize;
        if rod_count > MAX_STRANDS {
            return Err(CheckpointError::Malformed("too many rods"));
        }
        let mut rods = Vec::with_capacity(rod_count);
        for _ in 0..rod_count {
            let count = reader.u32()? as usize;
            if !(2..=MAX_NODES_PER_STRAND).contains(&count) {
                return Err(CheckpointError::Malformed("bad node count"));
            }
            let read_points = |reader: &mut CheckpointReader<'_>| {
                let mut points = Vec::with_capacity(count);
                for _ in 0..count {
                    let point =
                        DVec3::new(reader.f64()?, reader.f64()?, reader.f64()?);
                    if !point.is_finite() {
                        return Err(CheckpointError::Malformed(
                            "non-finite position",
                        ));
                    }
                    points.push(point);
                }
                Ok::<Vec<DVec3>, CheckpointError>(points)
            };
            let positions = read_points(&mut reader)?;
            let velocities = read_points(&mut reader)?;
            let rest_positions = read_points(&mut reader)?;
            let read_frames = |reader: &mut CheckpointReader<'_>| {
                let mut frames = Vec::with_capacity(count);
                for _ in 0..count {
                    let q = DQuat::from_xyzw(
                        reader.f64()?,
                        reader.f64()?,
                        reader.f64()?,
                        reader.f64()?,
                    );
                    let finite = q.x.is_finite()
                        && q.y.is_finite()
                        && q.z.is_finite()
                        && q.w.is_finite();
                    if !finite || q.length() <= 1.0e-9 {
                        return Err(CheckpointError::Malformed("bad frame"));
                    }
                    frames.push(q);
                }
                Ok::<Vec<DQuat>, CheckpointError>(frames)
            };
            let frames = read_frames(&mut reader)?;
            let rest_frames = read_frames(&mut reader)?;
            let mut rest_lengths = Vec::with_capacity(count - 1);
            for _ in 0..count - 1 {
                let length = reader.f64()?;
                if !(length.is_finite() && length > 0.0) {
                    return Err(CheckpointError::Malformed("bad rest length"));
                }
                rest_lengths.push(length);
            }
            let mut inv_mass = Vec::with_capacity(count);
            for _ in 0..count {
                let inv = reader.f64()?;
                if !(inv.is_finite() && inv >= 0.0) {
                    return Err(CheckpointError::Malformed("bad inverse mass"));
                }
                inv_mass.push(inv);
            }
            let mut radius = Vec::with_capacity(count);
            for _ in 0..count {
                let r = reader.f64()?;
                if !(r.is_finite() && r >= 0.0) {
                    return Err(CheckpointError::Malformed("bad radius"));
                }
                radius.push(r);
            }
            rods.push(CosseratRod {
                positions,
                velocities,
                frames,
                rest_positions,
                rest_frames,
                rest_lengths,
                inv_mass,
                radius,
            });
        }
        if !reader.is_empty() {
            return Err(CheckpointError::Malformed("trailing bytes"));
        }
        params
            .validate()
            .map_err(|_| CheckpointError::Malformed("bad parameters"))?;
        self.params = params;
        self.rods = rods;
        self.step_index = step_index;
        Ok(())
    }

    fn state_hash(&self) -> u64 {
        let mut values = Vec::with_capacity(
            16 + self.rods.iter().map(|r| r.node_count() * 14).sum::<usize>(),
        );
        values.push(self.step_index as f64);
        values.extend_from_slice(&[
            self.params.gravity.x,
            self.params.gravity.y,
            self.params.gravity.z,
            self.params.drag,
            self.params.stretch_compliance,
            self.params.bend_compliance,
            self.params.bend_rest_factor,
            self.params.twist_stiffness,
            self.params.volume_stiffness,
            self.params.volume_radius,
            self.params.damping,
            self.params.max_speed,
            self.params.tolerance,
        ]);
        for rod in &self.rods {
            for point in &rod.positions {
                values.extend_from_slice(&[point.x, point.y, point.z]);
            }
            for velocity in &rod.velocities {
                values.extend_from_slice(&[velocity.x, velocity.y, velocity.z]);
            }
            for frame in &rod.frames {
                values.extend_from_slice(&[frame.x, frame.y, frame.z, frame.w]);
            }
            for point in &rod.rest_positions {
                values.extend_from_slice(&[point.x, point.y, point.z]);
            }
            for length in &rod.rest_lengths {
                values.push(*length);
            }
            for inv in &rod.inv_mass {
                values.push(*inv);
            }
            for r in &rod.radius {
                values.push(*r);
            }
        }
        hash_f64s(&values)
    }
}

fn write_params(writer: &mut CheckpointWriter, params: &HairParams) {
    writer
        .f64(params.gravity.x)
        .f64(params.gravity.y)
        .f64(params.gravity.z)
        .f64(params.drag)
        .f64(params.stretch_compliance)
        .f64(params.bend_compliance)
        .f64(params.bend_rest_factor)
        .f64(params.twist_stiffness)
        .f64(params.volume_stiffness)
        .f64(params.volume_radius)
        .f64(params.damping)
        .f64(params.max_speed)
        .f64(params.tolerance);
}

fn read_params(
    reader: &mut CheckpointReader<'_>,
) -> Result<HairParams, CheckpointError> {
    Ok(HairParams {
        gravity: DVec3::new(reader.f64()?, reader.f64()?, reader.f64()?),
        drag: reader.f64()?,
        stretch_compliance: reader.f64()?,
        bend_compliance: reader.f64()?,
        bend_rest_factor: reader.f64()?,
        twist_stiffness: reader.f64()?,
        volume_stiffness: reader.f64()?,
        volume_radius: reader.f64()?,
        damping: reader.f64()?,
        max_speed: reader.f64()?,
        tolerance: reader.f64()?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rod(root: DVec3, segments: usize) -> CosseratRod {
        CosseratRod::straight(
            root,
            DVec3::new(0.0, 1.0, 0.0),
            0.05,
            segments,
            0.001,
            0.0005,
            0.01,
        )
        .expect("valid rod")
    }

    #[test]
    fn straight_rod_has_expected_geometry() {
        let r = rod(DVec3::zero(), 4);
        assert_eq!(r.node_count(), 5);
        assert!((r.length() - 0.2).abs() < 1e-12);
        assert_eq!(r.inv_mass()[0], 0.0);
        assert!((r.tip().y - 0.2).abs() < 1e-12);
    }

    #[test]
    fn gravity_bends_rod_and_root_stays_pinned() {
        let mut system =
            HairSystem::new(vec![rod(DVec3::zero(), 8)], HairParams::default())
                .unwrap();
        let config = StepConfig {
            dt: 1.0 / 60.0,
            substeps: 2,
            solver_iterations: 8,
            seed: 0,
        };
        for _ in 0..20 {
            system.step(&config);
        }
        let r = &system.rods()[0];
        assert_eq!(r.root(), DVec3::zero());
        assert!(r.tip().y < 0.4);
        assert!(r.max_stretch() < 0.02, "stretch {}", r.max_stretch());
        for p in r.positions() {
            assert!(p.is_finite());
        }
    }

    #[test]
    fn stepping_is_deterministic_and_checkpoint_round_trips() {
        let params = HairParams::default();
        let mut a = HairSystem::new(
            vec![rod(DVec3::zero(), 6), rod(DVec3::new(0.005, 0.0, 0.0), 6)],
            params,
        )
        .unwrap();
        let mut b = a.clone();
        let config = StepConfig::default();
        for _ in 0..5 {
            a.step(&config);
        }
        let bytes = a.checkpoint();
        b.restore(&bytes).unwrap();
        assert_eq!(a.state_hash(), b.state_hash());
        for _ in 0..5 {
            a.step(&config);
            b.step(&config);
        }
        assert_eq!(a.state_hash(), b.state_hash());
        let mut tampered = bytes.clone();
        tampered[10] ^= 0xFF;
        assert!(b.restore(&tampered).is_err());
    }

    #[test]
    fn groom_shortens_and_curls() {
        let r = rod(DVec3::zero(), 8);
        let mut shortened = r.clone();
        shortened
            .groom(
                &GroomParams {
                    shorten: 0.5,
                    ..GroomParams::default()
                },
                None,
                0,
            )
            .unwrap();
        assert!(
            (shortened.length() - 0.2).abs() > 1e-3
                || (shortened.rest_tip().y - r.rest_tip().y).abs() > 1e-3
        );

        let mut curled = r.clone();
        curled
            .groom(
                &GroomParams {
                    curl_radius: 0.02,
                    curl_turns: 2.0,
                    ..GroomParams::default()
                },
                None,
                0,
            )
            .unwrap();
        let max_x = curled
            .rest_positions()
            .iter()
            .map(|p| p.x.abs())
            .fold(0.0_f64, f64::max);
        assert!(max_x > 0.005);
    }

    #[test]
    fn groom_clumps_toward_guide_and_frizz_is_seeded() {
        let guide = rod(DVec3::zero(), 4);
        let mut follower = rod(DVec3::new(0.05, 0.0, 0.0), 4);
        follower
            .groom(
                &GroomParams {
                    clump: 0.8,
                    ..GroomParams::default()
                },
                Some(guide.rest_positions()),
                1,
            )
            .unwrap();
        let tip = follower.rest_tip();
        assert!(tip.x < 0.03, "tip {:?}", tip);

        let params = GroomParams {
            frizz: 0.005,
            seed: 7,
            ..GroomParams::default()
        };
        let mut a = rod(DVec3::zero(), 5);
        let mut b = rod(DVec3::zero(), 5);
        a.groom(&params, None, 2).unwrap();
        b.groom(&params, None, 2).unwrap();
        assert_eq!(a.rest_positions(), b.rest_positions());
    }

    #[test]
    fn volume_keeps_neighbouring_strands_apart() {
        let mut system = HairSystem::new(
            vec![rod(DVec3::zero(), 6), rod(DVec3::new(0.001, 0.0, 0.0), 6)],
            HairParams {
                volume_radius: 0.01,
                volume_stiffness: 1.0,
                ..HairParams::default()
            },
        )
        .unwrap();
        system.step(&StepConfig::default());
        let rods = system.rods();
        for node in 1..rods[0].node_count() {
            let d = (rods[1].positions()[node] - rods[0].positions()[node])
                .length();
            assert!(d > 0.008, "node {node} distance {d}");
        }
    }

    #[test]
    fn invalid_inputs_are_rejected() {
        assert!(
            HairParams {
                twist_stiffness: 2.0,
                ..HairParams::default()
            }
            .validate()
            .is_err()
        );
        assert!(
            GroomParams {
                shorten: 1.5,
                ..GroomParams::default()
            }
            .validate()
            .is_err()
        );
        assert!(
            CosseratRod::straight(
                DVec3::zero(),
                DVec3::zero(),
                0.1,
                3,
                0.001,
                0.001,
                0.1
            )
            .is_err()
        );
    }
}
