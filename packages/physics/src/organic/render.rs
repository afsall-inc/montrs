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

//! Flattening a [`Tree`] into render-friendly geometry.
//!
//! The renderer does not need growth metadata; it needs a flat list of nodes,
//! tapered segments and leaf quads, optionally with the wind displacement
//! applied. [`RenderTree`] is a pure snapshot of those lists, so the same tree
//! and wind state always produce the same buffers.

use super::{
    tree::{BranchKind, Tree},
    wind::TreeWind,
};
use montrs_math::DVec3;

/// One node of a render tree.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RenderNode {
    /// Node index in the source tree.
    pub index: u32,
    /// World position, with wind displacement applied when present.
    pub position: DVec3,
    /// Unit axis at the node.
    pub direction: DVec3,
    /// Pipe-model radius in metres.
    pub radius: f64,
    /// Branch depth, zero for the root.
    pub depth: u32,
    /// Branch role.
    pub kind: BranchKind,
    /// Whether the node carries children.
    pub has_children: bool,
}

/// One tapered internode of a render tree.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RenderSegment {
    /// Parent node index.
    pub parent: u32,
    /// Child node index.
    pub child: u32,
    /// Start position at the parent.
    pub start: DVec3,
    /// End position at the child.
    pub end: DVec3,
    /// Radius at the parent end.
    pub radius_start: f64,
    /// Radius at the child end.
    pub radius_end: f64,
    /// Depth of the child node.
    pub depth: u32,
    /// Role of the child node.
    pub kind: BranchKind,
}

/// One leaf quad of a render tree.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RenderLeaf {
    /// Tip node the leaf is attached to.
    pub node: u32,
    /// Attachment position.
    pub position: DVec3,
    /// Unit facing direction.
    pub normal: DVec3,
    /// Leaf size in metres.
    pub size: f64,
}

/// A flattened, render-ready snapshot of a tree.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RenderTree {
    nodes: Vec<RenderNode>,
    segments: Vec<RenderSegment>,
    leaves: Vec<RenderLeaf>,
}

impl RenderTree {
    /// Flatten the rest pose of `tree`.
    pub fn from_tree(tree: &Tree) -> Self {
        Self::build(tree, None)
    }

    /// Flatten `tree` with the wind solver's current displacements.
    pub fn from_wind(tree: &Tree, wind: &TreeWind) -> Self {
        Self::build(tree, Some(wind))
    }

    fn build(tree: &Tree, wind: Option<&TreeWind>) -> Self {
        let offset_of = |index: usize| -> DVec3 {
            wind.and_then(|wind| wind.offset(index as u32))
                .unwrap_or_else(DVec3::zero)
        };
        let position_of = |index: usize| -> DVec3 {
            tree.nodes()[index].position + offset_of(index)
        };
        let mut nodes = Vec::with_capacity(tree.len());
        for (index, node) in tree.nodes().iter().enumerate() {
            let position = position_of(index);
            let direction = match node.parent {
                Some(parent) => (position - position_of(parent as usize))
                    .try_normalize()
                    .unwrap_or(node.direction),
                None => node.direction,
            };
            nodes.push(RenderNode {
                index: index as u32,
                position,
                direction,
                radius: node.radius,
                depth: node.depth,
                kind: node.kind,
                has_children: !tree.children(index as u32).is_empty(),
            });
        }
        let mut segments = Vec::with_capacity(tree.segments().len());
        for segment in tree.segments() {
            segments.push(RenderSegment {
                parent: segment.parent,
                child: segment.child,
                start: position_of(segment.parent as usize),
                end: position_of(segment.child as usize),
                radius_start: segment.radius_start,
                radius_end: segment.radius_end,
                depth: segment.depth,
                kind: segment.kind,
            });
        }
        let mut leaves = Vec::with_capacity(tree.leaves().len());
        for leaf in tree.leaves() {
            leaves.push(RenderLeaf {
                node: leaf.node,
                position: position_of(leaf.node as usize),
                normal: leaf.normal,
                size: leaf.size,
            });
        }
        Self {
            nodes,
            segments,
            leaves,
        }
    }

    /// Render nodes.
    pub fn nodes(&self) -> &[RenderNode] {
        &self.nodes
    }

    /// Tapered internodes.
    pub fn segments(&self) -> &[RenderSegment] {
        &self.segments
    }

    /// Leaf quads.
    pub fn leaves(&self) -> &[RenderLeaf] {
        &self.leaves
    }

    /// `true` when the tree has no nodes.
    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    /// Axis-aligned bounds of node positions as `(min, max)`.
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

    /// Height of the highest node above the trunk base.
    pub fn height(&self) -> f64 {
        self.nodes
            .iter()
            .map(|node| node.position.y)
            .fold(0.0_f64, f64::max)
    }

    /// Rough triangle count of a typical branch-and-leaf mesh built from this
    /// snapshot: eight sides per segment plus two triangles per leaf.
    pub fn triangle_budget(&self) -> usize {
        self.segments.len() * 16 + self.leaves.len() * 2
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        core::{Solver, StepConfig},
        organic::{Species, TreeParams},
    };

    fn tree() -> Tree {
        Tree::generate(
            TreeParams {
                growth_steps: 3,
                ..Species::Oak.params()
            },
            5,
        )
        .unwrap()
    }

    #[test]
    fn rest_snapshot_matches_the_tree() {
        let tree = tree();
        let render = RenderTree::from_tree(&tree);
        assert_eq!(render.nodes().len(), tree.len());
        assert_eq!(render.segments().len(), tree.segments().len());
        assert_eq!(render.leaves().len(), tree.leaves().len());
        assert!(!render.is_empty());
        assert!(render.height() > 0.0);
        assert!(render.triangle_budget() > 0);
        let (min, max) = render.bounds();
        let (tree_min, tree_max) = tree.bounds();
        assert_eq!(min, tree_min);
        assert_eq!(max, tree_max);
        for (node, source) in render.nodes().iter().zip(tree.nodes()) {
            assert_eq!(node.position, source.position);
            assert_eq!(node.radius, source.radius);
        }
        let root = &render.nodes()[0];
        assert_eq!(root.index, 0);
        assert_eq!(root.has_children, !tree.children(0).is_empty());
        assert_eq!(root.depth, 0);
    }

    #[test]
    fn wind_snapshot_tracks_displacements() {
        let tree = tree();
        let mut wind =
            TreeWind::new(tree.clone(), crate::organic::WindParams::default())
                .unwrap();
        for _ in 0..20 {
            wind.step(&StepConfig::default());
        }
        let render = RenderTree::from_wind(&tree, &wind);
        let mut moved = false;
        for (node, source) in render.nodes().iter().zip(tree.nodes()) {
            let offset = wind.offset(node.index).unwrap();
            assert!(
                (node.position - source.position - offset).length() < 1e-12
            );
            if offset.length() > 1e-6 {
                moved = true;
            }
        }
        assert!(moved);
        let empty = RenderTree::default();
        assert!(empty.is_empty());
        assert_eq!(empty.bounds(), (DVec3::zero(), DVec3::zero()));
        assert_eq!(empty.height(), 0.0);
    }
}
