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

//! Procedural trees: deterministic growth, wind response and grooming.
//!
//! A [`Tree`] is generated from a [`Species`] (or a hand-tuned
//! [`TreeParams`]) plus a seed. Generation is a pure function of those two
//! inputs: the only randomness comes from a [`montrs_math::SplitMix64`]
//! generator seeded from the tree seed and drawn in a fixed order, so the
//! same seed always produces a bit-identical skeleton.
//!
//! Growth follows the pipe model. Every step extends the current tips by
//! one internode, spawns laterals around the parent axis using phyllotaxis
//! (the golden angle, or a species-specific divergence angle) and finally
//! recomputes radii from the supported tip count, so that
//! `r_parent^n = sum(r_child^n)` holds at every branch point.
//!
//! [`TreeWind`] wraps a tree in the crate's [`crate::core::Solver`]
//! contract: a per-node damped-spring bending model driven by a wind vector
//! and deterministic gusts derived from the step index and `StepConfig::seed`.
//! The update is implicit, so it cannot blow up, and with no wind the tree
//! settles back to its rest pose.
//!
//! ```
//! use montrs_physics::{
//!     core::{Solver, StepConfig},
//!     organic::{Species, Tree, TreeWind, WindParams},
//! };
//!
//! let tree = Tree::generate(Species::Oak.params(), 7).unwrap();
//! let mut wind = TreeWind::new(tree, WindParams::default()).unwrap();
//! let receipt = wind.step(&StepConfig::default());
//! assert!(receipt.converged);
//! ```

mod groom;
mod render;
mod species;
mod tree;
mod wind;

pub use groom::{GroomParams, groom, groomed_height, tip_lean};
pub use render::{RenderLeaf, RenderNode, RenderSegment, RenderTree};
pub use species::{GOLDEN_ANGLE, Species, TreeParams};
pub use tree::{
    BranchKind, Leaf, MAX_LEAVES_PER_TIP, MAX_TREE_NODES, Segment, Tree,
    TreeNode,
};
pub use wind::{TreeWind, WindParams};

/// Everything that can go wrong while building, grooming or restoring a
/// procedural tree.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum OrganicError {
    /// `internode_length` was not finite and positive.
    #[error("internode length must be finite and positive")]
    InvalidInternodeLength,
    /// `internode_shrink` fell outside `(0, 1]`.
    #[error("internode shrink must be within (0, 1]")]
    InvalidInternodeShrink,
    /// `branching_angle` fell outside `(0, pi)`.
    #[error("branching angle must be within (0, pi)")]
    InvalidBranchingAngle,
    /// `apical_dominance` fell outside `[0, 1]`.
    #[error("apical dominance must be within [0, 1]")]
    InvalidApicalDominance,
    /// A tropism fell outside `[-1, 1]`.
    #[error("tropism must be within [-1, 1]")]
    InvalidTropism,
    /// The light direction was zero-length or non-finite.
    #[error("light direction must be finite and non-zero")]
    InvalidLight,
    /// `pipe_exponent` was not finite and positive.
    #[error("pipe exponent must be finite and positive")]
    InvalidPipeExponent,
    /// `max_depth` was zero.
    #[error("max depth must be at least 1")]
    InvalidDepth,
    /// `growth_steps` was zero.
    #[error("growth steps must be at least 1")]
    InvalidSteps,
    /// `children_per_node` was zero.
    #[error("children per node must be at least 1")]
    InvalidChildren,
    /// `branch_interval` was zero.
    #[error("branch interval must be at least 1")]
    InvalidBranchInterval,
    /// `divergence_angle` fell outside `[0, 2 pi)`.
    #[error("divergence angle must be within [0, 2 pi)")]
    InvalidDivergence,
    /// `phase_increment` was negative or non-finite.
    #[error("phase increment must be finite and non-negative")]
    InvalidPhaseIncrement,
    /// `branch_threshold` fell outside `[0, 1]`.
    #[error("branch threshold must be within [0, 1]")]
    InvalidBranchThreshold,
    /// `leaf_size` was negative or non-finite.
    #[error("leaf size must be finite and non-negative")]
    InvalidLeafSize,
    /// `leaves_per_tip` was zero or above [`MAX_LEAVES_PER_TIP`].
    #[error("leaves per tip must be between 1 and the supported maximum")]
    InvalidLeafCount,
    /// `tip_radius` was not finite and positive.
    #[error("tip radius must be finite and positive")]
    InvalidTipRadius,
    /// `jitter` fell outside `[0, 1]`.
    #[error("jitter must be within [0, 1]")]
    InvalidJitter,
    /// `max_nodes` was zero or above [`MAX_TREE_NODES`].
    #[error("max nodes must be between 1 and the supported maximum")]
    InvalidCapacity,
    /// A grooming argument was out of range.
    #[error("invalid grooming argument: {0}")]
    InvalidGroom(&'static str),
    /// A wind parameter was out of range.
    #[error("invalid wind parameter: {0}")]
    InvalidWind(&'static str),
    /// The generated or restored geometry was degenerate.
    #[error("tree geometry is degenerate")]
    DegenerateGeometry,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn errors_display_without_panicking() {
        let errors = [
            OrganicError::InvalidInternodeLength,
            OrganicError::InvalidGroom("min length"),
            OrganicError::InvalidWind("drag"),
            OrganicError::DegenerateGeometry,
        ];
        for error in errors {
            assert!(!error.to_string().is_empty());
        }
    }
}
