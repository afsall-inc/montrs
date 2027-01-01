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

//! Tree grooming: pruning, height scaling, tip shortening and leaf scaling.
//!
//! Grooming rewrites the skeleton through [`Tree::assemble`], so the result
//! obeys the same pipe-model and parent-first invariants as a grown tree. It
//! is a pure function of the input tree and parameters.

use super::{
    OrganicError,
    tree::{BranchKind, Tree, TreeNode},
};
use montrs_math::DVec3;

/// Grooming parameters.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GroomParams {
    /// Uniform vertical scale applied to every node position.
    pub height_scale: f64,
    /// Fraction of the tree height below which lateral branches are pruned;
    /// `0` keeps every branch.
    pub prune_below: f64,
    /// Fraction of a tip's internode removed when shortening the crown, in
    /// `[0, 1)`.
    pub shorten_tips: f64,
    /// Multiplier applied to the leaf size; `0` removes the leaves.
    pub leaf_scale: f64,
}

impl Default for GroomParams {
    fn default() -> Self {
        Self {
            height_scale: 1.0,
            prune_below: 0.0,
            shorten_tips: 0.0,
            leaf_scale: 1.0,
        }
    }
}

impl GroomParams {
    /// Validate every field.
    pub fn validate(&self) -> Result<(), OrganicError> {
        if !(self.height_scale.is_finite() && self.height_scale > 0.0) {
            return Err(OrganicError::InvalidGroom(
                "height scale must be finite and positive",
            ));
        }
        if !(self.prune_below.is_finite()
            && (0.0..=1.0).contains(&self.prune_below))
        {
            return Err(OrganicError::InvalidGroom(
                "prune fraction must be within [0, 1]",
            ));
        }
        if !(self.shorten_tips.is_finite()
            && (0.0..1.0).contains(&self.shorten_tips))
        {
            return Err(OrganicError::InvalidGroom(
                "tip shortening must be within [0, 1)",
            ));
        }
        if !(self.leaf_scale.is_finite() && self.leaf_scale >= 0.0) {
            return Err(OrganicError::InvalidGroom(
                "leaf scale must be finite and non-negative",
            ));
        }
        Ok(())
    }
}

/// Groom `tree` according to `params`.
///
/// Pruning removes lateral branches whose rest height lies below
/// `prune_below * height` together with everything hanging off them. The
/// remaining skeleton is then scaled vertically, tips are pulled toward their
/// parents by `shorten_tips`, and the leaf size is multiplied by `leaf_scale`.
/// Radii, segments and leaves are rebuilt from the surviving nodes.
pub fn groom(tree: &Tree, params: &GroomParams) -> Result<Tree, OrganicError> {
    params.validate()?;
    if tree.is_empty() {
        return Err(OrganicError::DegenerateGeometry);
    }
    let threshold = params.prune_below * tree.height();
    let mut keep = vec![false; tree.len()];
    for (index, node) in tree.nodes().iter().enumerate() {
        let parent_kept = match node.parent {
            Some(parent) => keep[parent as usize],
            None => true,
        };
        let pruned = node.parent.is_some()
            && node.kind == BranchKind::Lateral
            && node.position.y < threshold;
        keep[index] = parent_kept && !pruned;
    }
    let mut remap = vec![None; tree.len()];
    let mut nodes: Vec<TreeNode> = Vec::new();
    for (index, node) in tree.nodes().iter().enumerate() {
        if !keep[index] {
            continue;
        }
        let mut node = *node;
        node.parent = node.parent.and_then(|p| remap[p as usize]);
        remap[index] = Some(nodes.len() as u32);
        node.position.y *= params.height_scale;
        nodes.push(node);
    }
    // Shorten tips toward their parent. Do it after remapping so tip detection
    // sees the pruned skeleton.
    let mut has_children = vec![false; nodes.len()];
    for node in &nodes {
        if let Some(parent) = node.parent {
            has_children[parent as usize] = true;
        }
    }
    if params.shorten_tips > 0.0 {
        for index in 0..nodes.len() {
            if has_children[index] {
                continue;
            }
            let Some(parent) = nodes[index].parent else {
                continue;
            };
            let parent_position = nodes[parent as usize].position;
            let delta = nodes[index].position - parent_position;
            nodes[index].position =
                parent_position + delta * (1.0 - params.shorten_tips);
        }
    }
    let mut grown_params = *tree.params();
    grown_params.leaf_size *= params.leaf_scale;
    Tree::assemble(grown_params, tree.seed(), nodes)
}

/// Height of a tree after grooming with `params`, without building it.
pub fn groomed_height(tree: &Tree, params: &GroomParams) -> f64 {
    tree.height() * params.height_scale
}

/// Direction helper kept for callers that report the lean of a tip.
pub fn tip_lean(tree: &Tree, tip: u32) -> Option<DVec3> {
    let node = tree.node(tip)?;
    let parent = node.parent?;
    let start = tree.node(parent)?.position;
    (node.position - start).try_normalize()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::organic::{Species, TreeParams};

    fn oak() -> Tree {
        Tree::generate(
            TreeParams {
                growth_steps: 5,
                ..Species::Oak.params()
            },
            21,
        )
        .unwrap()
    }

    #[test]
    fn default_grooming_is_a_round_trip() {
        let tree = oak();
        let groomed = groom(&tree, &GroomParams::default()).unwrap();
        assert_eq!(groomed.len(), tree.len());
        assert_eq!(groomed.leaves().len(), tree.leaves().len());
        for (a, b) in groomed.nodes().iter().zip(tree.nodes()) {
            assert_eq!(a.position, b.position);
            assert_eq!(a.radius, b.radius);
        }
    }

    #[test]
    fn pruning_and_scaling_change_the_skeleton() {
        let tree = oak();
        let params = GroomParams {
            height_scale: 0.5,
            prune_below: 0.5,
            shorten_tips: 0.25,
            leaf_scale: 2.0,
        };
        let groomed = groom(&tree, &params).unwrap();
        assert!(groomed.len() < tree.len());
        // Shortening the tips lowers the crown below the scaled height.
        assert!(groomed.height() <= tree.height() * 0.5 + 1e-9);
        assert!(groomed.height() > tree.height() * 0.4);
        let scaled = groom(
            &tree,
            &GroomParams {
                shorten_tips: 0.0,
                ..params
            },
        )
        .unwrap();
        assert!((scaled.height() - tree.height() * 0.5).abs() < 1e-9);
        assert!(groomed.leaves().len() <= tree.leaves().len());
        // Pruning renumbers nodes, so compare leaf scaling on a groom that
        // only changes `leaf_scale`.
        let leaf_only = groom(
            &tree,
            &GroomParams {
                leaf_scale: 2.0,
                ..GroomParams::default()
            },
        )
        .unwrap();
        assert!(
            leaf_only
                .leaves()
                .iter()
                .zip(tree.leaves())
                .all(|(a, b)| (a.size - b.size * 2.0).abs() < 1e-9)
        );
        // Every surviving node still has a parent that precedes it.
        for (index, node) in groomed.nodes().iter().enumerate() {
            if let Some(parent) = node.parent {
                assert!((parent as usize) < index);
            }
            assert!(node.position.is_finite());
        }
        assert_eq!(groomed_height(&tree, &params), tree.height() * 0.5);
        // Tips lean along their internode.
        let tip = *groomed.tips().last().unwrap();
        assert!(tip_lean(&groomed, tip).is_some());
        assert!(tip_lean(&groomed, 0).is_none());
    }

    #[test]
    fn invalid_parameters_are_rejected() {
        let tree = oak();
        let cases = [
            GroomParams {
                height_scale: 0.0,
                ..GroomParams::default()
            },
            GroomParams {
                height_scale: f64::NAN,
                ..GroomParams::default()
            },
            GroomParams {
                prune_below: 1.5,
                ..GroomParams::default()
            },
            GroomParams {
                shorten_tips: 1.0,
                ..GroomParams::default()
            },
            GroomParams {
                leaf_scale: -1.0,
                ..GroomParams::default()
            },
        ];
        for params in cases {
            assert!(matches!(
                groom(&tree, &params),
                Err(OrganicError::InvalidGroom(_))
            ));
        }
    }
}
