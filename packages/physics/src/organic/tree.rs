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

//! Deterministic pipe-model growth.
//!
//! [`Tree::generate`] grows a skeleton from a [`TreeParams`] block and a
//! seed. Every growth step extends each live tip by exactly one internode,
//! spawns laterals around the parent axis using phyllotaxis, and finally
//! recomputes radii from the tips upward so that the pipe-model relation
//! `r_parent^n = sum(r_child^n)` holds at every branch point.
//!
//! Determinism: the only randomness is a [`SplitMix64`] generator seeded
//! from the tree seed and drawn in a fixed order (tips ascending, laterals
//! by slot), so the same `(params, seed)` pair always yields a bit-identical
//! skeleton. Nothing here reads a clock, spawns a thread or iterates a hash
//! map.

use crate::{
    core::{fnv1a64, hash_f64s},
    organic::{OrganicError, species::TreeParams},
};
use montrs_math::{DVec3, SplitMix64};
use serde::{Deserialize, Serialize};
use std::f64::consts::{PI, TAU};

/// Hard cap on the number of nodes a single tree may hold.
pub const MAX_TREE_NODES: usize = 65_536;

/// Hard cap on the number of leaves attached to a single tip.
pub const MAX_LEAVES_PER_TIP: u32 = 8;

/// How strongly tropism bends a growing axis.
const TROPISM_GAIN: f64 = 0.35;

/// Angle between a leaf and the axis of the tip it grows on, in radians.
const LEAF_TILT: f64 = 1.1;

/// The role a node plays in the skeleton.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum BranchKind {
    /// The primary axis, from the root upward.
    Trunk,
    /// The continuation of a branch that already carries laterals.
    Leader,
    /// A side branch spawned from a parent axis.
    Lateral,
}

/// One node of a generated skeleton.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TreeNode {
    /// Rest position in metres, relative to the trunk base.
    pub position: DVec3,
    /// Unit growth direction at the node.
    pub direction: DVec3,
    /// Pipe-model radius in metres.
    pub radius: f64,
    /// Index of the parent node, or `None` for the root.
    pub parent: Option<u32>,
    /// Branch depth in internodes; the root is at depth zero.
    pub depth: u32,
    /// Role the node plays in the skeleton.
    pub kind: BranchKind,
    /// Remaining growth vigour, in `[0, 1]`.
    pub vigour: f64,
    /// Azimuth around the parent axis this node was attached at.
    pub azimuth: f64,
    /// Base azimuth this node uses when it spawns its own laterals.
    pub phase: f64,
}

/// One internode, from a parent node to one of its children.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Segment {
    /// Index of the parent node.
    pub parent: u32,
    /// Index of the child node.
    pub child: u32,
    /// Rest position of the parent end, in metres.
    pub start: DVec3,
    /// Rest position of the child end, in metres.
    pub end: DVec3,
    /// Length of the internode in metres.
    pub length: f64,
    /// Radius at the parent end, in metres.
    ///
    /// This is the parent's pipe radius, so branches collar into the axis
    /// they grow from.
    pub radius_start: f64,
    /// Radius at the child end, in metres.
    pub radius_end: f64,
    /// Depth of the child node.
    pub depth: u32,
    /// Role of the child node.
    pub kind: BranchKind,
}

/// One leaf attached to a tip.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Leaf {
    /// Index of the tip node the leaf grows on.
    pub node: u32,
    /// Attachment point in metres.
    pub position: DVec3,
    /// Unit direction the leaf faces.
    pub normal: DVec3,
    /// Leaf size in metres.
    pub size: f64,
}

/// A deterministic, fully grown tree skeleton.
#[derive(Clone, Debug, PartialEq)]
pub struct Tree {
    params: TreeParams,
    seed: u64,
    nodes: Vec<TreeNode>,
    children: Vec<Vec<u32>>,
    segments: Vec<Segment>,
    leaves: Vec<Leaf>,
}

impl Tree {
    /// Grow a tree from `params` and `seed`.
    ///
    /// Returns an error when the parameters fail validation or when growth
    /// produced degenerate geometry.
    pub fn generate(
        params: TreeParams,
        seed: u64,
    ) -> Result<Self, OrganicError> {
        params.validate()?;
        let mut rng = SplitMix64::new(seed);
        let mut nodes = vec![TreeNode {
            position: DVec3::zero(),
            direction: DVec3::new(0.0, 1.0, 0.0),
            radius: params.tip_radius,
            parent: None,
            depth: 0,
            kind: BranchKind::Trunk,
            vigour: 1.0,
            azimuth: 0.0,
            phase: rng.next_f64() * TAU,
        }];
        let mut tips = vec![true];

        for _ in 0..params.growth_steps {
            let mut fresh: Vec<TreeNode> = Vec::new();
            let mut fresh_tips: Vec<bool> = Vec::new();
            let mut budget = params.max_nodes.saturating_sub(nodes.len());
            for index in 0..nodes.len() {
                if budget == 0 {
                    break;
                }
                if !tips[index] {
                    continue;
                }
                let node = nodes[index];
                if node.depth >= params.max_depth {
                    continue;
                }
                let child_depth = node.depth + 1;
                let base = internode_length(&params, child_depth);

                let axis = steer(node.direction, &params, &mut rng);
                let length = base * length_jitter(&params, &mut rng);
                fresh.push(TreeNode {
                    position: node.position + axis * length,
                    direction: axis,
                    radius: params.tip_radius,
                    parent: Some(index as u32),
                    depth: child_depth,
                    kind: continuation_kind(node.kind),
                    vigour: node.vigour,
                    azimuth: node.azimuth,
                    phase: node.phase + params.phase_increment,
                });
                fresh_tips.push(true);
                tips[index] = false;
                budget -= 1;

                if budget == 0 || !branches_here(&params, node) {
                    continue;
                }
                let (u, v) = frame(node.direction);
                let vigour = node.vigour * (1.0 - params.apical_dominance);
                for slot in 0..params.children_per_node {
                    if budget == 0 {
                        break;
                    }
                    let azimuth =
                        node.phase + slot as f64 * params.divergence_angle;
                    let radial = u * azimuth.cos() + v * azimuth.sin();
                    let angle = (params.branching_angle
                        * angle_jitter(&params, &mut rng))
                    .clamp(1.0e-3, PI - 1.0e-3);
                    let tilted =
                        node.direction * angle.cos() + radial * angle.sin();
                    let direction = steer(tilted, &params, &mut rng);
                    let length = base * length_jitter(&params, &mut rng);
                    fresh.push(TreeNode {
                        position: node.position + direction * length,
                        direction,
                        radius: params.tip_radius,
                        parent: Some(index as u32),
                        depth: child_depth,
                        kind: BranchKind::Lateral,
                        vigour,
                        azimuth,
                        phase: azimuth,
                    });
                    fresh_tips.push(true);
                    budget -= 1;
                }
            }
            if fresh.is_empty() {
                break;
            }
            nodes.extend(fresh);
            tips.extend(fresh_tips);
        }

        Self::assemble(params, seed, nodes)
    }

    /// The parameters the tree was grown from.
    pub fn params(&self) -> &TreeParams {
        &self.params
    }

    /// The seed the tree was grown from.
    pub fn seed(&self) -> u64 {
        self.seed
    }

    /// Every node, in growth order; a parent always precedes its children.
    pub fn nodes(&self) -> &[TreeNode] {
        &self.nodes
    }

    /// Every internode, ordered by child index.
    pub fn segments(&self) -> &[Segment] {
        &self.segments
    }

    /// Every leaf, ordered by tip index then leaf slot.
    pub fn leaves(&self) -> &[Leaf] {
        &self.leaves
    }

    /// The node at `index`, or `None` when out of range.
    pub fn node(&self, index: u32) -> Option<&TreeNode> {
        self.nodes.get(index as usize)
    }

    /// Children of `index` in attachment order; empty when out of range.
    pub fn children(&self, index: u32) -> &[u32] {
        match self.children.get(index as usize) {
            Some(kids) => kids.as_slice(),
            None => &[],
        }
    }

    /// Number of nodes.
    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    /// `true` when the tree holds no nodes.
    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    /// The root node, or `None` for an empty tree.
    pub fn root(&self) -> Option<&TreeNode> {
        self.nodes.first()
    }

    /// Indices of the nodes without children, ascending.
    pub fn tips(&self) -> Vec<u32> {
        (0..self.nodes.len())
            .filter(|&index| self.children[index].is_empty())
            .map(|index| index as u32)
            .collect()
    }

    /// Height of the highest node above the trunk base, in metres.
    pub fn height(&self) -> f64 {
        let mut height = 0.0_f64;
        for node in &self.nodes {
            height = height.max(node.position.y);
        }
        height
    }

    /// Axis-aligned bounds of the rest pose as `(min, max)`.
    ///
    /// An empty tree reports two zero vectors.
    pub fn bounds(&self) -> (DVec3, DVec3) {
        let mut min = DVec3::splat(f64::INFINITY);
        let mut max = DVec3::splat(f64::NEG_INFINITY);
        for node in &self.nodes {
            min = min.min_components(node.position);
            max = max.max_components(node.position);
        }
        if !min.is_finite() || !max.is_finite() {
            return (DVec3::zero(), DVec3::zero());
        }
        (min, max)
    }

    /// Fingerprint of the rest geometry, used to reject foreign payloads.
    pub(crate) fn fingerprint(&self) -> u64 {
        let mut buffer = Vec::with_capacity(self.nodes.len() * 6 + 2);
        buffer.push(f64::from(self.params.species.to_bits()));
        buffer.push(f64::from(self.nodes.len() as u32));
        for node in &self.nodes {
            buffer.push(node.position.x);
            buffer.push(node.position.y);
            buffer.push(node.position.z);
            buffer.push(node.radius);
            buffer.push(f64::from(node.depth));
            buffer.push(node.phase);
        }
        let seed = fnv1a64(&self.seed.to_le_bytes());
        hash_f64s(&buffer) ^ seed.rotate_left(13)
    }

    /// Rebuild a tree from a node list.
    ///
    /// Parents must precede their children and there must be exactly one
    /// root. Radii, segments and leaves are recomputed from the nodes, so
    /// the pipe-model relation always holds for the result.
    pub(crate) fn assemble(
        params: TreeParams,
        seed: u64,
        mut nodes: Vec<TreeNode>,
    ) -> Result<Self, OrganicError> {
        params.validate()?;
        if nodes.is_empty() || nodes.len() > MAX_TREE_NODES {
            return Err(OrganicError::DegenerateGeometry);
        }

        let mut children: Vec<Vec<u32>> = vec![Vec::new(); nodes.len()];
        let mut roots = 0_usize;
        for (index, node) in nodes.iter().enumerate() {
            let node = *node;
            if !node.position.is_finite()
                || !node.direction.is_finite()
                || !node.radius.is_finite()
                || !node.vigour.is_finite()
                || !node.azimuth.is_finite()
                || !node.phase.is_finite()
            {
                return Err(OrganicError::DegenerateGeometry);
            }
            match node.parent {
                None => roots += 1,
                Some(parent) => {
                    let parent = parent as usize;
                    if parent >= index {
                        return Err(OrganicError::DegenerateGeometry);
                    }
                    children[parent].push(index as u32);
                }
            }
        }
        if roots != 1 {
            return Err(OrganicError::DegenerateGeometry);
        }

        let exponent = params.pipe_exponent;
        for index in (0..nodes.len()).rev() {
            let radius = if children[index].is_empty() {
                params.tip_radius
            } else {
                let mut sum = 0.0_f64;
                for &child in &children[index] {
                    sum += nodes[child as usize].radius.powf(exponent);
                }
                sum.powf(1.0 / exponent)
            };
            if !radius.is_finite() || radius <= 0.0 {
                return Err(OrganicError::DegenerateGeometry);
            }
            nodes[index].radius = radius;
        }

        let mut segments = Vec::with_capacity(nodes.len());
        for index in 0..nodes.len() {
            let Some(parent) = nodes[index].parent else {
                continue;
            };
            let parent = parent as usize;
            let start = nodes[parent].position;
            let end = nodes[index].position;
            segments.push(Segment {
                parent: parent as u32,
                child: index as u32,
                start,
                end,
                length: (end - start).length(),
                radius_start: nodes[parent].radius,
                radius_end: nodes[index].radius,
                depth: nodes[index].depth,
                kind: nodes[index].kind,
            });
        }

        let mut leaves = Vec::new();
        for index in 0..nodes.len() {
            if !children[index].is_empty() {
                continue;
            }
            let node = nodes[index];
            let (u, v) = frame(node.direction);
            for slot in 0..params.leaves_per_tip {
                let azimuth =
                    node.phase + slot as f64 * params.divergence_angle;
                let radial = u * azimuth.cos() + v * azimuth.sin();
                let normal = (node.direction * LEAF_TILT.cos()
                    + radial * LEAF_TILT.sin())
                .try_normalize()
                .unwrap_or(node.direction);
                leaves.push(Leaf {
                    node: index as u32,
                    position: node.position,
                    normal,
                    size: params.leaf_size * leaf_variation(index, slot),
                });
            }
        }

        Ok(Self {
            params,
            seed,
            nodes,
            children,
            segments,
            leaves,
        })
    }
}

/// Length of an internode at `depth`.
fn internode_length(params: &TreeParams, depth: u32) -> f64 {
    params.internode_length * params.internode_shrink.powi(depth as i32)
}

/// Whether a tip at `node` spawns laterals this step.
fn branches_here(params: &TreeParams, node: TreeNode) -> bool {
    node.depth >= 1
        && node.depth.is_multiple_of(params.branch_interval)
        && node.vigour >= params.branch_threshold
}

/// The kind a continuation of `kind` gets.
fn continuation_kind(kind: BranchKind) -> BranchKind {
    match kind {
        BranchKind::Trunk => BranchKind::Trunk,
        BranchKind::Leader | BranchKind::Lateral => BranchKind::Leader,
    }
}

/// Multiplier applied to an internode length.
fn length_jitter(params: &TreeParams, rng: &mut SplitMix64) -> f64 {
    1.0 + params.jitter * (rng.next_f64() - 0.5)
}

/// Multiplier applied to the branching angle.
fn angle_jitter(params: &TreeParams, rng: &mut SplitMix64) -> f64 {
    1.0 + params.jitter * (rng.next_f64() - 0.5)
}

/// Bend `direction` toward the tropisms and apply jitter.
fn steer(direction: DVec3, params: &TreeParams, rng: &mut SplitMix64) -> DVec3 {
    let up = DVec3::new(0.0, 1.0, 0.0);
    let light = params.light.try_normalize().unwrap_or(up);
    let jitter = DVec3::new(
        rng.next_f64() - 0.5,
        rng.next_f64() - 0.5,
        rng.next_f64() - 0.5,
    ) * params.jitter;
    let blended = direction
        + up * (params.gravitropism * TROPISM_GAIN)
        + light * (params.phototropism * TROPISM_GAIN)
        + jitter;
    blended.try_normalize().unwrap_or(direction)
}

/// An orthonormal frame `(u, v)` perpendicular to `axis`.
fn frame(axis: DVec3) -> (DVec3, DVec3) {
    let reference = if axis.y.abs() < 0.9 {
        DVec3::new(0.0, 1.0, 0.0)
    } else {
        DVec3::new(1.0, 0.0, 0.0)
    };
    let u = reference
        .cross(axis)
        .try_normalize()
        .unwrap_or(DVec3::new(1.0, 0.0, 0.0));
    let v = axis.cross(u);
    (u, v)
}

/// Deterministic per-leaf size variation in `[0.85, 1.15)`.
fn leaf_variation(index: usize, slot: u32) -> f64 {
    let key = index as f64 * 1.618_033_988_749_895
        + slot as f64 * 0.754_877_666_246_692_7;
    0.85 + 0.3 * (key - key.floor())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::organic::species::Species;

    fn oak() -> TreeParams {
        TreeParams {
            growth_steps: 4,
            ..Species::Oak.params()
        }
    }

    #[test]
    fn same_seed_gives_an_identical_tree() {
        let a = Tree::generate(oak(), 7).expect("valid");
        let b = Tree::generate(oak(), 7).expect("valid");
        assert_eq!(a, b);
        assert_eq!(a.fingerprint(), b.fingerprint());
    }

    #[test]
    fn different_seeds_give_different_trees() {
        let a = Tree::generate(oak(), 7).expect("valid");
        let b = Tree::generate(oak(), 8).expect("valid");
        assert_ne!(a, b);
        assert_ne!(a.fingerprint(), b.fingerprint());
    }

    #[test]
    fn every_species_generates_and_obeys_the_pipe_model() {
        for species in Species::ALL {
            let params = species.params();
            let tree = Tree::generate(params, 3).expect("valid");
            assert!(tree.len() > 1, "{} should branch", species.name());
            assert!(tree.len() <= params.max_nodes);
            let exponent = params.pipe_exponent;
            for index in 0..tree.len() as u32 {
                let kids = tree.children(index);
                if kids.is_empty() {
                    let node = tree.node(index).expect("node");
                    assert_eq!(node.radius, params.tip_radius);
                    continue;
                }
                let parent = tree.node(index).expect("node").radius;
                let mut sum = 0.0_f64;
                for &child in kids {
                    let radius = tree.node(child).expect("child").radius;
                    sum += radius.powf(exponent);
                }
                let expected = parent.powf(exponent);
                let tolerance = 1.0e-9 * expected.abs().max(1.0);
                assert!(
                    (sum - expected).abs() <= tolerance,
                    "{} broke the pipe model at node {index}",
                    species.name()
                );
            }
        }
    }

    #[test]
    fn laterals_follow_the_divergence_angle() {
        let params = oak();
        let tree = Tree::generate(params, 11).expect("valid");
        let mut checked = 0_usize;
        for index in 0..tree.len() as u32 {
            let azimuths: Vec<f64> = tree
                .children(index)
                .iter()
                .filter_map(|&child| tree.node(child))
                .filter(|node| node.kind == BranchKind::Lateral)
                .map(|node| node.azimuth)
                .collect();
            for pair in azimuths.windows(2) {
                let delta = (pair[1] - pair[0]).rem_euclid(TAU);
                let expected = params.divergence_angle.rem_euclid(TAU);
                assert!((delta - expected).abs() < 1.0e-9);
                checked += 1;
            }
        }
        assert!(checked > 0, "expected at least one pair of laterals");
    }

    #[test]
    fn branch_phase_advances_by_the_phase_increment() {
        let params = oak();
        let tree = Tree::generate(params, 5).expect("valid");
        let mut index = 0_u32;
        let mut checked = 0_usize;
        loop {
            let next = tree.children(index).iter().copied().find(|&child| {
                tree.node(child).expect("child").kind != BranchKind::Lateral
            });
            let Some(child) = next else {
                break;
            };
            let delta = tree.node(child).expect("child").phase
                - tree.node(index).expect("node").phase;
            assert!((delta - params.phase_increment).abs() < 1.0e-9);
            index = child;
            checked += 1;
        }
        assert!(checked > 0, "expected a leader chain");
    }

    #[test]
    fn parents_precede_children_and_root_is_first() {
        let tree = Tree::generate(oak(), 2).expect("valid");
        let root = tree.root().expect("root");
        assert_eq!(root.parent, None);
        assert_eq!(root.position, DVec3::zero());
        for index in 0..tree.len() as u32 {
            let node = tree.node(index).expect("node");
            if let Some(parent) = node.parent {
                assert!(parent < index);
                assert_eq!(
                    tree.node(parent).expect("parent").depth + 1,
                    node.depth
                );
            }
            assert!(node.position.is_finite());
            assert!(node.radius > 0.0);
        }
    }

    #[test]
    fn leaves_sit_on_tips() {
        let params = oak();
        let tree = Tree::generate(params, 9).expect("valid");
        let tips = tree.tips();
        assert_eq!(
            tree.leaves().len(),
            tips.len() * params.leaves_per_tip as usize
        );
        for leaf in tree.leaves() {
            assert!(tips.contains(&leaf.node));
            assert!(leaf.size > 0.0);
            assert!(leaf.normal.is_finite());
        }
    }

    #[test]
    fn height_and_bounds_are_finite() {
        let tree = Tree::generate(oak(), 4).expect("valid");
        let (min, max) = tree.bounds();
        assert!(min.is_finite() && max.is_finite());
        assert!(min.x <= max.x && min.y <= max.y && min.z <= max.z);
        assert!(tree.height() > 0.0);
        assert!(tree.height() <= max.y);
    }

    #[test]
    fn capacity_is_respected() {
        let params = TreeParams {
            max_nodes: 5,
            ..oak()
        };
        let tree = Tree::generate(params, 1).expect("valid");
        assert!(tree.len() <= 5);
        assert_eq!(tree.segments().len(), tree.len() - 1);
    }

    #[test]
    fn invalid_input_is_rejected() {
        let bad = TreeParams {
            internode_length: 0.0,
            ..oak()
        };
        assert_eq!(
            Tree::generate(bad, 1).unwrap_err(),
            OrganicError::InvalidInternodeLength
        );
        let bad = TreeParams {
            growth_steps: 0,
            ..oak()
        };
        assert_eq!(
            Tree::generate(bad, 1).unwrap_err(),
            OrganicError::InvalidSteps
        );
    }

    #[test]
    fn assemble_rejects_degenerate_node_lists() {
        let params = oak();
        assert_eq!(
            Tree::assemble(params, 1, Vec::new()).unwrap_err(),
            OrganicError::DegenerateGeometry
        );
        let root = TreeNode {
            position: DVec3::zero(),
            direction: DVec3::new(0.0, 1.0, 0.0),
            radius: params.tip_radius,
            parent: None,
            depth: 0,
            kind: BranchKind::Trunk,
            vigour: 1.0,
            azimuth: 0.0,
            phase: 0.0,
        };
        let mut child = root;
        child.parent = Some(1);
        child.position = DVec3::new(0.0, 1.0, 0.0);
        // A node that points at itself is not a valid topology.
        assert_eq!(
            Tree::assemble(params, 1, vec![root, child]).unwrap_err(),
            OrganicError::DegenerateGeometry
        );
        let mut orphan = root;
        orphan.parent = None;
        orphan.position = DVec3::new(1.0, 0.0, 0.0);
        assert_eq!(
            Tree::assemble(params, 1, vec![root, orphan]).unwrap_err(),
            OrganicError::DegenerateGeometry
        );
        let mut broken = root;
        broken.position = DVec3::new(f64::NAN, 0.0, 0.0);
        assert_eq!(
            Tree::assemble(params, 1, vec![broken]).unwrap_err(),
            OrganicError::DegenerateGeometry
        );
    }

    #[test]
    fn single_node_tree_is_valid() {
        let params = TreeParams {
            growth_steps: 1,
            max_depth: 1,
            max_nodes: 1,
            ..oak()
        };
        let tree = Tree::generate(params, 1).expect("valid");
        assert_eq!(tree.len(), 1);
        assert!(tree.segments().is_empty());
        assert_eq!(tree.leaves().len(), params.leaves_per_tip as usize);
        assert_eq!(tree.node(9), None);
        assert!(tree.children(9).is_empty());
    }
}
