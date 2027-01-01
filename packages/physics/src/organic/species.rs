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

//! Species presets and the parameter block that drives procedural growth.
//!
//! [`TreeParams`] is the single knob bag for [`crate::organic::Tree`]
//! generation: every field is checked by [`TreeParams::validate`] and
//! [`Species::params`] supplies visibly different defaults for the four
//! supported species.

use crate::organic::{
    OrganicError,
    tree::{MAX_LEAVES_PER_TIP, MAX_TREE_NODES},
};
use montrs_math::DVec3;
use serde::{Deserialize, Serialize};
use std::f64::consts::{FRAC_PI_2, PI, TAU};

/// The golden angle in radians (about 137.5 degrees).
pub const GOLDEN_ANGLE: f64 = 2.399_963_229_728_653;

/// The procedural tree species.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Species {
    /// Broad, spreading crown with weak apical dominance.
    Oak,
    /// Rounded crown with opposite (decussate) branching.
    Maple,
    /// Strong apical dominance with whorled tiers of branches.
    Pine,
    /// Slender, with drooping tips.
    Birch,
}

impl Species {
    /// Every species, in a fixed order.
    pub const ALL: [Species; 4] =
        [Species::Oak, Species::Maple, Species::Pine, Species::Birch];

    /// Lower-case name of the species.
    pub fn name(self) -> &'static str {
        match self {
            Species::Oak => "oak",
            Species::Maple => "maple",
            Species::Pine => "pine",
            Species::Birch => "birch",
        }
    }

    pub(crate) fn to_bits(self) -> u32 {
        match self {
            Species::Oak => 0,
            Species::Maple => 1,
            Species::Pine => 2,
            Species::Birch => 3,
        }
    }

    /// Recover a species from the tag written into checkpoints.
    pub fn from_bits(bits: u32) -> Option<Self> {
        match bits {
            0 => Some(Species::Oak),
            1 => Some(Species::Maple),
            2 => Some(Species::Pine),
            3 => Some(Species::Birch),
            _ => None,
        }
    }

    /// The default parameter block for this species.
    pub fn params(self) -> TreeParams {
        let base = TreeParams {
            species: self,
            ..TreeParams::default()
        };
        match self {
            Species::Oak => base,
            Species::Maple => TreeParams {
                apical_dominance: 0.4,
                branching_angle: 0.85,
                internode_length: 0.4,
                internode_shrink: 0.82,
                gravitropism: 0.3,
                phototropism: 0.15,
                light: DVec3::new(0.0, 1.0, 0.0),
                pipe_exponent: 2.3,
                max_depth: 8,
                growth_steps: 6,
                divergence_angle: PI,
                phase_increment: FRAC_PI_2,
                branch_threshold: 0.35,
                leaf_size: 0.14,
                tip_radius: 0.005,
                jitter: 0.15,
                ..base
            },
            Species::Pine => TreeParams {
                apical_dominance: 0.9,
                branching_angle: 1.3,
                internode_length: 0.5,
                internode_shrink: 0.9,
                gravitropism: 0.05,
                phototropism: 0.0,
                light: DVec3::new(0.0, 1.0, 0.0),
                pipe_exponent: 2.6,
                max_depth: 8,
                growth_steps: 8,
                children_per_node: 5,
                branch_interval: 2,
                divergence_angle: TAU / 5.0,
                phase_increment: TAU / 5.0,
                branch_threshold: 0.5,
                leaf_size: 0.09,
                leaves_per_tip: 4,
                tip_radius: 0.005,
                jitter: 0.1,
                ..base
            },
            Species::Birch => TreeParams {
                apical_dominance: 0.6,
                branching_angle: 0.7,
                internode_length: 0.5,
                internode_shrink: 0.8,
                gravitropism: -0.55,
                phototropism: 0.2,
                light: DVec3::new(-0.2, 1.0, 0.1),
                pipe_exponent: 2.2,
                max_depth: 9,
                growth_steps: 7,
                branch_threshold: 0.35,
                leaf_size: 0.08,
                tip_radius: 0.004,
                jitter: 0.2,
                ..base
            },
        }
    }
}

/// Parameters describing how a [`crate::organic::Tree`] grows.
///
/// The defaults are those of [`Species::Oak`]; use [`Species::params`] for
/// the other species.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct TreeParams {
    /// Species tag the parameters belong to.
    pub species: Species,
    /// How strongly the leader suppresses laterals, in `[0, 1]`.
    pub apical_dominance: f64,
    /// Angle between a branch and its parent axis, in radians.
    pub branching_angle: f64,
    /// Length of an internode at depth zero, in metres.
    pub internode_length: f64,
    /// Per-depth multiplier of the internode length, in `(0, 1]`.
    pub internode_shrink: f64,
    /// Upward (`> 0`) or drooping (`< 0`) tendency, in `[-1, 1]`.
    pub gravitropism: f64,
    /// Tendency to bend toward [`TreeParams::light`], in `[-1, 1]`.
    pub phototropism: f64,
    /// Direction the crown grows toward; normalised internally.
    pub light: DVec3,
    /// Pipe-model exponent `n` in `r_parent^n = sum(r_child^n)`.
    pub pipe_exponent: f64,
    /// Maximum branch depth, in internodes.
    pub max_depth: u32,
    /// Number of growth steps, i.e. the age of the tree.
    pub growth_steps: u32,
    /// Laterals spawned at a branch point.
    pub children_per_node: u32,
    /// Only depths that are multiples of this value spawn laterals.
    pub branch_interval: u32,
    /// Rotation between successive attachments, in radians.
    pub divergence_angle: f64,
    /// Rotation between the base phase of successive nodes, in radians.
    pub phase_increment: f64,
    /// Minimum vigour a node needs before it branches, in `[0, 1]`.
    pub branch_threshold: f64,
    /// Leaf size in metres.
    pub leaf_size: f64,
    /// Leaves attached to every tip.
    pub leaves_per_tip: u32,
    /// Radius of a terminal tip, in metres.
    pub tip_radius: f64,
    /// Random variation applied to angles and lengths, in `[0, 1]`.
    pub jitter: f64,
    /// Hard cap on the number of generated nodes.
    pub max_nodes: usize,
}

impl Default for TreeParams {
    fn default() -> Self {
        Self {
            species: Species::Oak,
            apical_dominance: 0.25,
            branching_angle: 1.05,
            internode_length: 0.45,
            internode_shrink: 0.86,
            gravitropism: 0.15,
            phototropism: 0.1,
            light: DVec3::new(0.2, 1.0, 0.1),
            pipe_exponent: 2.4,
            max_depth: 9,
            growth_steps: 6,
            children_per_node: 2,
            branch_interval: 1,
            divergence_angle: GOLDEN_ANGLE,
            phase_increment: GOLDEN_ANGLE,
            branch_threshold: 0.3,
            leaf_size: 0.12,
            leaves_per_tip: 3,
            tip_radius: 0.006,
            jitter: 0.25,
            max_nodes: 2048,
        }
    }
}

impl TreeParams {
    /// Validate every field, rejecting degenerate values.
    pub fn validate(&self) -> Result<(), OrganicError> {
        if !finite_positive(self.internode_length) {
            return Err(OrganicError::InvalidInternodeLength);
        }
        if !finite_positive(self.internode_shrink)
            || self.internode_shrink > 1.0
        {
            return Err(OrganicError::InvalidInternodeShrink);
        }
        if !finite_positive(self.branching_angle) || self.branching_angle >= PI
        {
            return Err(OrganicError::InvalidBranchingAngle);
        }
        if !in_unit(self.apical_dominance) {
            return Err(OrganicError::InvalidApicalDominance);
        }
        if !in_symmetric_unit(self.gravitropism)
            || !in_symmetric_unit(self.phototropism)
        {
            return Err(OrganicError::InvalidTropism);
        }
        if !self.light.is_finite() || self.light.length_squared() <= 0.0 {
            return Err(OrganicError::InvalidLight);
        }
        if !finite_positive(self.pipe_exponent) {
            return Err(OrganicError::InvalidPipeExponent);
        }
        if self.max_depth == 0 {
            return Err(OrganicError::InvalidDepth);
        }
        if self.growth_steps == 0 {
            return Err(OrganicError::InvalidSteps);
        }
        if self.children_per_node == 0 {
            return Err(OrganicError::InvalidChildren);
        }
        if self.branch_interval == 0 {
            return Err(OrganicError::InvalidBranchInterval);
        }
        if !self.divergence_angle.is_finite()
            || self.divergence_angle < 0.0
            || self.divergence_angle >= TAU
        {
            return Err(OrganicError::InvalidDivergence);
        }
        if !self.phase_increment.is_finite() || self.phase_increment < 0.0 {
            return Err(OrganicError::InvalidPhaseIncrement);
        }
        if !in_unit(self.branch_threshold) {
            return Err(OrganicError::InvalidBranchThreshold);
        }
        if !self.leaf_size.is_finite() || self.leaf_size < 0.0 {
            return Err(OrganicError::InvalidLeafSize);
        }
        if self.leaves_per_tip == 0 || self.leaves_per_tip > MAX_LEAVES_PER_TIP
        {
            return Err(OrganicError::InvalidLeafCount);
        }
        if !finite_positive(self.tip_radius) {
            return Err(OrganicError::InvalidTipRadius);
        }
        if !in_unit(self.jitter) {
            return Err(OrganicError::InvalidJitter);
        }
        if self.max_nodes == 0 || self.max_nodes > MAX_TREE_NODES {
            return Err(OrganicError::InvalidCapacity);
        }
        Ok(())
    }
}

fn finite_positive(value: f64) -> bool {
    value.is_finite() && value > 0.0
}

fn in_unit(value: f64) -> bool {
    value.is_finite() && (0.0..=1.0).contains(&value)
}

fn in_symmetric_unit(value: f64) -> bool {
    value.is_finite() && (-1.0..=1.0).contains(&value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_species_default_validates() {
        for species in Species::ALL {
            let params = species.params();
            assert_eq!(params.species, species);
            assert_eq!(params.validate(), Ok(()));
        }
    }

    #[test]
    fn species_defaults_are_visibly_different() {
        let oak = Species::Oak.params();
        let maple = Species::Maple.params();
        let pine = Species::Pine.params();
        let birch = Species::Birch.params();
        assert_ne!(oak, maple);
        assert_ne!(oak, pine);
        assert_ne!(oak, birch);
        assert_ne!(maple, pine);
        assert_ne!(maple, birch);
        assert_ne!(pine, birch);
        // Pine has the strongest apical dominance and the most laterals.
        assert!(pine.apical_dominance > oak.apical_dominance);
        assert!(pine.children_per_node > oak.children_per_node);
        // Maple branches in opposite pairs, oak spirals by the golden angle.
        assert!((maple.divergence_angle - PI).abs() < 1e-12);
        assert!((oak.divergence_angle - GOLDEN_ANGLE).abs() < 1e-12);
        // Birch droops, oak lifts.
        assert!(birch.gravitropism < 0.0);
        assert!(oak.gravitropism > 0.0);
    }

    #[test]
    fn names_are_stable() {
        assert_eq!(Species::Oak.name(), "oak");
        assert_eq!(Species::Maple.name(), "maple");
        assert_eq!(Species::Pine.name(), "pine");
        assert_eq!(Species::Birch.name(), "birch");
    }

    #[test]
    fn bits_round_trip() {
        for species in Species::ALL {
            let bits = species.to_bits();
            assert_eq!(Species::from_bits(bits), Some(species));
        }
        assert_eq!(Species::from_bits(9), None);
    }

    #[test]
    fn validation_rejects_degenerate_values() {
        let base = TreeParams::default();
        assert_eq!(base.validate(), Ok(()));

        let bad = TreeParams {
            internode_length: 0.0,
            ..base
        };
        assert_eq!(bad.validate(), Err(OrganicError::InvalidInternodeLength));

        let bad = TreeParams {
            internode_length: f64::NAN,
            ..base
        };
        assert_eq!(bad.validate(), Err(OrganicError::InvalidInternodeLength));

        let bad = TreeParams {
            internode_shrink: 1.5,
            ..base
        };
        assert_eq!(bad.validate(), Err(OrganicError::InvalidInternodeShrink));

        let bad = TreeParams {
            branching_angle: 0.0,
            ..base
        };
        assert_eq!(bad.validate(), Err(OrganicError::InvalidBranchingAngle));

        let bad = TreeParams {
            apical_dominance: 2.0,
            ..base
        };
        assert_eq!(bad.validate(), Err(OrganicError::InvalidApicalDominance));

        let bad = TreeParams {
            gravitropism: -3.0,
            ..base
        };
        assert_eq!(bad.validate(), Err(OrganicError::InvalidTropism));

        let bad = TreeParams {
            light: DVec3::zero(),
            ..base
        };
        assert_eq!(bad.validate(), Err(OrganicError::InvalidLight));

        let bad = TreeParams {
            pipe_exponent: -1.0,
            ..base
        };
        assert_eq!(bad.validate(), Err(OrganicError::InvalidPipeExponent));

        let bad = TreeParams {
            max_depth: 0,
            ..base
        };
        assert_eq!(bad.validate(), Err(OrganicError::InvalidDepth));

        let bad = TreeParams {
            growth_steps: 0,
            ..base
        };
        assert_eq!(bad.validate(), Err(OrganicError::InvalidSteps));

        let bad = TreeParams {
            children_per_node: 0,
            ..base
        };
        assert_eq!(bad.validate(), Err(OrganicError::InvalidChildren));

        let bad = TreeParams {
            branch_interval: 0,
            ..base
        };
        assert_eq!(bad.validate(), Err(OrganicError::InvalidBranchInterval));

        let bad = TreeParams {
            divergence_angle: TAU,
            ..base
        };
        assert_eq!(bad.validate(), Err(OrganicError::InvalidDivergence));

        let bad = TreeParams {
            phase_increment: f64::INFINITY,
            ..base
        };
        assert_eq!(bad.validate(), Err(OrganicError::InvalidPhaseIncrement));

        let bad = TreeParams {
            branch_threshold: -0.1,
            ..base
        };
        assert_eq!(bad.validate(), Err(OrganicError::InvalidBranchThreshold));

        let bad = TreeParams {
            leaf_size: -1.0,
            ..base
        };
        assert_eq!(bad.validate(), Err(OrganicError::InvalidLeafSize));

        let bad = TreeParams {
            leaves_per_tip: 0,
            ..base
        };
        assert_eq!(bad.validate(), Err(OrganicError::InvalidLeafCount));

        let bad = TreeParams {
            leaves_per_tip: MAX_LEAVES_PER_TIP + 1,
            ..base
        };
        assert_eq!(bad.validate(), Err(OrganicError::InvalidLeafCount));

        let bad = TreeParams {
            tip_radius: 0.0,
            ..base
        };
        assert_eq!(bad.validate(), Err(OrganicError::InvalidTipRadius));

        let bad = TreeParams {
            jitter: 1.5,
            ..base
        };
        assert_eq!(bad.validate(), Err(OrganicError::InvalidJitter));

        let bad = TreeParams {
            max_nodes: 0,
            ..base
        };
        assert_eq!(bad.validate(), Err(OrganicError::InvalidCapacity));

        let bad = TreeParams {
            max_nodes: MAX_TREE_NODES + 1,
            ..base
        };
        assert_eq!(bad.validate(), Err(OrganicError::InvalidCapacity));
    }
}
