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

//! Scene graph: stable node identifiers, hierarchy, local and world
//! transforms, deterministic traversal and dirty tracking.
//!
//! A [`NodeArena`] owns every node of a scene. Identifiers are assigned
//! monotonically and never reused, so a [`NodeId`] stays valid for the
//! lifetime of the arena even when earlier nodes are removed. Traversal is
//! deterministic: roots are visited in ascending id order and children in
//! the order they were attached.

use crate::{
    camera::CameraId, light::LightId, material::MaterialId, mesh::MeshId,
    rig::SkinId,
};
use montrs_math::{DMat4, DTransform};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Stable identifier of a node inside a [`NodeArena`].
///
/// Ids are assigned monotonically and never reused.
#[derive(
    Clone,
    Copy,
    Debug,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    Serialize,
    Deserialize,
)]
pub struct NodeId(pub u32);

impl NodeId {
    /// The identifier as an index into arena storage.
    pub fn index(self) -> usize {
        self.0 as usize
    }
}

/// What a node contributes to the scene.
///
/// A node may carry several attachments at once (a skinned mesh, a camera
/// and a light are all legal on the same node); every field is optional.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NodeAttachments {
    /// Mesh drawn at this node.
    pub mesh: Option<MeshId>,
    /// Material override applied to every primitive of the mesh.
    pub material: Option<MaterialId>,
    /// Skin that deforms the mesh.
    pub skin: Option<SkinId>,
    /// Camera looking down the node's local `-Z` axis.
    pub camera: Option<CameraId>,
    /// Light emitted from the node's local origin.
    pub light: Option<LightId>,
}

impl NodeAttachments {
    /// `true` when the node carries nothing.
    pub fn is_empty(&self) -> bool {
        self.mesh.is_none()
            && self.material.is_none()
            && self.skin.is_none()
            && self.camera.is_none()
            && self.light.is_none()
    }
}

/// A single node of the scene graph.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Node {
    /// Human-readable name; may be empty.
    pub name: String,
    /// Transform relative to the parent (or to the world for a root).
    pub local: DTransform,
    /// Parent node, when this node is not a root.
    pub parent: Option<NodeId>,
    /// Children in attachment order.
    pub children: Vec<NodeId>,
    /// What the node contributes to the scene.
    pub attachments: NodeAttachments,
    /// Whether the node (and its subtree) is drawn.
    pub visible: bool,
}

impl Default for Node {
    fn default() -> Self {
        Self {
            name: String::new(),
            local: DTransform::identity(),
            parent: None,
            children: Vec::new(),
            attachments: NodeAttachments::default(),
            visible: true,
        }
    }
}

impl Node {
    /// A visible, unparented node with an identity transform.
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            ..Self::default()
        }
    }
}

/// One entry of a flattened hierarchy.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FlattenedNode {
    /// The node.
    pub id: NodeId,
    /// Parent, or `None` for a root.
    pub parent: Option<NodeId>,
    /// Depth below the root (`0` for roots).
    pub depth: u32,
    /// Local transform.
    pub local: DTransform,
    /// World transform (`parent world * local`).
    pub world: DMat4,
}

/// Errors produced by the scene graph.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum NodeError {
    /// The id does not refer to a live node.
    #[error("node {0:?} does not exist")]
    UnknownNode(NodeId),
    /// A node cannot be its own parent.
    #[error("node {0:?} cannot be its own parent")]
    SelfParent(NodeId),
    /// The requested re-parenting would close a cycle.
    #[error("attaching {child:?} under {parent:?} would create a cycle")]
    Cycle {
        /// The node being moved.
        child: NodeId,
        /// The requested new parent.
        parent: NodeId,
    },
    /// The node still has children; remove the subtree or re-parent them.
    #[error("node {0:?} still has children")]
    HasChildren(NodeId),
    /// The hierarchy contains a cycle.
    #[error("hierarchy contains a cycle involving {0:?}")]
    HierarchyCycle(NodeId),
    /// The arena ran out of identifiers.
    #[error("node identifier space is exhausted")]
    IdSpaceExhausted,
}

/// Storage for the nodes of one scene.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct NodeArena {
    nodes: Vec<Option<Node>>,
    next_id: u32,
    dirty: Vec<bool>,
}

impl NodeArena {
    /// An empty arena.
    pub fn new() -> Self {
        Self::default()
    }

    /// Number of live nodes.
    pub fn len(&self) -> usize {
        self.nodes.iter().filter(|n| n.is_some()).count()
    }

    /// `true` when the arena holds no live node.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Highest identifier ever handed out, plus one.
    pub fn next_id(&self) -> u32 {
        self.next_id
    }

    /// `true` when `id` refers to a live node.
    pub fn contains(&self, id: NodeId) -> bool {
        self.nodes.get(id.index()).is_some_and(Option::is_some)
    }

    /// The node behind `id`, if it is live.
    pub fn get(&self, id: NodeId) -> Option<&Node> {
        self.nodes.get(id.index()).and_then(Option::as_ref)
    }

    /// Mutable access to the node behind `id`, if it is live.
    ///
    /// Mutating a node through this reference does not update dirty flags;
    /// use [`NodeArena::set_local`] for transforms.
    pub fn get_mut(&mut self, id: NodeId) -> Option<&mut Node> {
        self.nodes.get_mut(id.index()).and_then(Option::as_mut)
    }

    /// The node behind `id`, or [`NodeError::UnknownNode`].
    pub fn node(&self, id: NodeId) -> Result<&Node, NodeError> {
        self.get(id).ok_or(NodeError::UnknownNode(id))
    }

    /// Live nodes in ascending id order.
    pub fn iter(&self) -> impl Iterator<Item = (NodeId, &Node)> {
        self.nodes.iter().enumerate().filter_map(|(i, slot)| {
            slot.as_ref().map(|n| (NodeId(i as u32), n))
        })
    }

    /// Insert a node and return its id.
    pub fn insert(
        &mut self,
        name: impl Into<String>,
        local: DTransform,
    ) -> Result<NodeId, NodeError> {
        let id = self.allocate_id()?;
        let mut node = Node::new(name);
        node.local = local;
        self.nodes[id.index()] = Some(node);
        self.dirty[id.index()] = true;
        Ok(id)
    }

    /// Insert a node with an identity transform.
    pub fn insert_default(
        &mut self,
        name: impl Into<String>,
    ) -> Result<NodeId, NodeError> {
        self.insert(name, DTransform::identity())
    }

    fn allocate_id(&mut self) -> Result<NodeId, NodeError> {
        if self.next_id == u32::MAX {
            return Err(NodeError::IdSpaceExhausted);
        }
        let id = NodeId(self.next_id);
        self.next_id += 1;
        if self.nodes.len() <= id.index() {
            self.nodes.resize(id.index() + 1, None);
            self.dirty.resize(id.index() + 1, false);
        }
        Ok(id)
    }

    /// Remove a childless node and return it.
    pub fn remove(&mut self, id: NodeId) -> Result<Node, NodeError> {
        let node = self.node(id)?;
        if !node.children.is_empty() {
            return Err(NodeError::HasChildren(id));
        }
        let parent = node.parent;
        if let Some(parent) = parent
            && let Some(slot) =
                self.nodes.get_mut(parent.index()).and_then(Option::as_mut)
        {
            slot.children.retain(|c| *c != id);
        }
        self.dirty[id.index()] = false;
        Ok(self.nodes[id.index()].take().unwrap_or_default())
    }

    /// Remove `id` together with its whole subtree.
    ///
    /// Returns the removed ids in pre-order (the subtree root first).
    pub fn remove_subtree(
        &mut self,
        id: NodeId,
    ) -> Result<Vec<NodeId>, NodeError> {
        let order = self.subtree(id)?;
        let parent = self.node(id)?.parent;
        if let Some(parent) = parent
            && let Some(slot) =
                self.nodes.get_mut(parent.index()).and_then(Option::as_mut)
        {
            slot.children.retain(|c| *c != id);
        }
        for removed in &order {
            self.nodes[removed.index()] = None;
            self.dirty[removed.index()] = false;
        }
        Ok(order)
    }

    /// Children of `id` in attachment order.
    pub fn children(&self, id: NodeId) -> Result<&[NodeId], NodeError> {
        Ok(&self.node(id)?.children)
    }

    /// Parent of `id`.
    pub fn parent(&self, id: NodeId) -> Result<Option<NodeId>, NodeError> {
        Ok(self.node(id)?.parent)
    }

    /// Roots (nodes without a parent) in ascending id order.
    pub fn roots(&self) -> Vec<NodeId> {
        self.iter()
            .filter(|(_, node)| node.parent.is_none())
            .map(|(id, _)| id)
            .collect()
    }

    /// Ancestors of `id`, root first.
    pub fn ancestors(&self, id: NodeId) -> Result<Vec<NodeId>, NodeError> {
        let mut out = Vec::new();
        let mut current = self.node(id)?.parent;
        let mut guard = 0usize;
        while let Some(parent) = current {
            guard += 1;
            if guard > self.nodes.len() {
                return Err(NodeError::HierarchyCycle(id));
            }
            out.push(parent);
            current = self.node(parent)?.parent;
        }
        out.reverse();
        Ok(out)
    }

    /// Proper descendants of `id` in pre-order.
    pub fn descendants(&self, id: NodeId) -> Result<Vec<NodeId>, NodeError> {
        let mut out = Vec::new();
        let mut stack: Vec<NodeId> =
            self.node(id)?.children.iter().rev().copied().collect();
        let mut guard = 0usize;
        while let Some(current) = stack.pop() {
            guard += 1;
            if guard > self.nodes.len() {
                return Err(NodeError::HierarchyCycle(id));
            }
            let node = self.node(current)?;
            out.push(current);
            stack.extend(node.children.iter().rev().copied());
        }
        Ok(out)
    }

    /// `id` followed by its descendants, in pre-order.
    pub fn subtree(&self, id: NodeId) -> Result<Vec<NodeId>, NodeError> {
        let mut out = vec![id];
        out.extend(self.descendants(id)?);
        Ok(out)
    }

    /// `true` when `candidate` is `id` or one of its descendants.
    pub fn is_in_subtree(
        &self,
        id: NodeId,
        candidate: NodeId,
    ) -> Result<bool, NodeError> {
        if id == candidate {
            return Ok(true);
        }
        Ok(self.descendants(id)?.contains(&candidate))
    }

    /// Attach `child` under `parent` (or detach it when `parent` is `None`).
    ///
    /// Re-parenting a node to one of its own descendants is refused with
    /// [`NodeError::Cycle`].
    pub fn set_parent(
        &mut self,
        child: NodeId,
        parent: Option<NodeId>,
    ) -> Result<(), NodeError> {
        let current = self.node(child)?.parent;
        if current == parent {
            return Ok(());
        }
        if let Some(parent) = parent {
            self.node(parent)?;
            if parent == child {
                return Err(NodeError::SelfParent(child));
            }
            if self.ancestors(parent)?.contains(&child) {
                return Err(NodeError::Cycle { child, parent });
            }
        }
        if let Some(old) = current
            && let Some(slot) =
                self.nodes.get_mut(old.index()).and_then(Option::as_mut)
        {
            slot.children.retain(|c| *c != child);
        }
        if let Some(parent) = parent
            && let Some(slot) =
                self.nodes.get_mut(parent.index()).and_then(Option::as_mut)
        {
            slot.children.push(child);
        }
        if let Some(slot) =
            self.nodes.get_mut(child.index()).and_then(Option::as_mut)
        {
            slot.parent = parent;
        }
        self.mark_dirty_subtree(child)
    }

    /// Replace the local transform of `id` and mark its subtree dirty.
    pub fn set_local(
        &mut self,
        id: NodeId,
        local: DTransform,
    ) -> Result<(), NodeError> {
        self.node(id)?;
        if let Some(slot) =
            self.nodes.get_mut(id.index()).and_then(Option::as_mut)
        {
            slot.local = local;
        }
        self.mark_dirty_subtree(id)
    }

    /// World matrix of `id` (`parent world * local`, accumulated to a root).
    pub fn world_matrix(&self, id: NodeId) -> Result<DMat4, NodeError> {
        let node = self.node(id)?;
        let mut world = node.local.to_matrix4();
        let mut current = node.parent;
        let mut guard = 0usize;
        while let Some(parent) = current {
            guard += 1;
            if guard > self.nodes.len() {
                return Err(NodeError::HierarchyCycle(id));
            }
            let node = self.node(parent)?;
            world = node.local.to_matrix4() * world;
            current = node.parent;
        }
        Ok(world)
    }

    /// Every node in pre-order with its depth and world matrix.
    ///
    /// Roots are visited in ascending id order, children in attachment
    /// order. Returns [`NodeError::HierarchyCycle`] when a cycle makes some
    /// node unreachable from the roots.
    pub fn flatten(&self) -> Result<Vec<FlattenedNode>, NodeError> {
        let mut out = Vec::with_capacity(self.len());
        let mut stack: Vec<(NodeId, u32, DMat4, Option<NodeId>)> = self
            .roots()
            .into_iter()
            .rev()
            .map(|id| (id, 0u32, DMat4::identity(), None))
            .collect();
        let mut guard = 0usize;
        while let Some((id, depth, parent_world, expected_parent)) = stack.pop()
        {
            guard += 1;
            if guard > self.nodes.len() {
                return Err(NodeError::HierarchyCycle(id));
            }
            let node = self.node(id)?;
            if node.parent != expected_parent {
                return Err(NodeError::HierarchyCycle(id));
            }
            let world = parent_world * node.local.to_matrix4();
            out.push(FlattenedNode {
                id,
                parent: node.parent,
                depth,
                local: node.local,
                world,
            });
            for child in node.children.iter().rev() {
                stack.push((*child, depth + 1, world, Some(id)));
            }
        }
        if out.len() != self.len() {
            let unreachable = self
                .iter()
                .map(|(id, _)| id)
                .find(|id| !out.iter().any(|f| f.id == *id));
            return Err(NodeError::HierarchyCycle(
                unreachable.unwrap_or(NodeId(0)),
            ));
        }
        Ok(out)
    }

    /// Every node in pre-order.
    pub fn traverse(&self) -> Result<Vec<NodeId>, NodeError> {
        Ok(self.flatten()?.into_iter().map(|f| f.id).collect())
    }

    /// World matrices of every node, keyed by id.
    pub fn world_matrices(&self) -> Result<BTreeMap<NodeId, DMat4>, NodeError> {
        Ok(self
            .flatten()?
            .into_iter()
            .map(|f| (f.id, f.world))
            .collect())
    }

    /// Mark `id` dirty without touching its descendants.
    pub fn mark_dirty(&mut self, id: NodeId) -> Result<(), NodeError> {
        self.node(id)?;
        self.dirty[id.index()] = true;
        Ok(())
    }

    /// Mark `id` and every descendant dirty.
    pub fn mark_dirty_subtree(&mut self, id: NodeId) -> Result<(), NodeError> {
        for node in self.subtree(id)? {
            self.dirty[node.index()] = true;
        }
        Ok(())
    }

    /// `true` when `id` is marked dirty.
    pub fn is_dirty(&self, id: NodeId) -> bool {
        self.dirty.get(id.index()).copied().unwrap_or(false)
    }

    /// Dirty nodes in ascending id order.
    pub fn dirty_nodes(&self) -> Vec<NodeId> {
        self.dirty
            .iter()
            .enumerate()
            .filter(|(_, dirty)| **dirty)
            .map(|(i, _)| NodeId(i as u32))
            .filter(|id| self.contains(*id))
            .collect()
    }

    /// Clear every dirty flag.
    pub fn clear_dirty(&mut self) {
        self.dirty.iter_mut().for_each(|d| *d = false);
    }

    /// Check the structural invariants of the arena.
    ///
    /// Verifies that parent and child links agree, that every referenced
    /// node exists, and that the hierarchy is acyclic.
    pub fn validate(&self) -> Result<(), NodeError> {
        for (id, node) in self.iter() {
            if let Some(parent) = node.parent {
                let parent_node = self.node(parent)?;
                if !parent_node.children.contains(&id) {
                    return Err(NodeError::HierarchyCycle(id));
                }
            }
            for child in &node.children {
                if self.node(*child)?.parent != Some(id) {
                    return Err(NodeError::HierarchyCycle(*child));
                }
            }
        }
        self.flatten()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use montrs_math::{DQuat, DVec3};

    fn tree() -> (NodeArena, NodeId, NodeId, NodeId) {
        let mut arena = NodeArena::new();
        let root = arena.insert_default("root").unwrap();
        let a = arena.insert_default("a").unwrap();
        let b = arena.insert_default("b").unwrap();
        arena.set_parent(a, Some(root)).unwrap();
        arena.set_parent(b, Some(root)).unwrap();
        (arena, root, a, b)
    }

    #[test]
    fn ids_are_monotonic_and_never_reused() {
        let mut arena = NodeArena::new();
        let first = arena.insert_default("a").unwrap();
        let second = arena.insert_default("b").unwrap();
        assert!(second.0 > first.0);
        arena.remove(first).unwrap();
        let third = arena.insert_default("c").unwrap();
        assert!(third.0 > second.0);
        assert!(!arena.contains(first));
        assert_eq!(arena.next_id(), 3);
    }

    #[test]
    fn traversal_is_deterministic_preorder() {
        let (mut arena, root, a, b) = tree();
        let leaf = arena.insert_default("leaf").unwrap();
        arena.set_parent(leaf, Some(a)).unwrap();
        assert_eq!(arena.traverse().unwrap(), vec![root, a, leaf, b]);
        assert_eq!(arena.roots(), vec![root]);
        assert_eq!(arena.descendants(root).unwrap(), vec![a, leaf, b]);
        assert_eq!(arena.ancestors(leaf).unwrap(), vec![root, a]);
        assert_eq!(arena.subtree(a).unwrap(), vec![a, leaf]);
    }

    #[test]
    fn world_matrix_composes_the_hierarchy() {
        let (mut arena, root, a, _) = tree();
        let t_root = DTransform {
            translation: DVec3::new(1.0, 0.0, 0.0),
            ..DTransform::identity()
        };
        let t_child = DTransform {
            translation: DVec3::new(0.0, 2.0, 0.0),
            rotation: DQuat::from_axis_angle(DVec3::new(0.0, 0.0, 1.0), 0.0),
            scale: DVec3::new(2.0, 2.0, 2.0),
        };
        arena.set_local(root, t_root).unwrap();
        arena.set_local(a, t_child).unwrap();
        let world = arena.world_matrix(a).unwrap();
        let expected = t_root.to_matrix4() * t_child.to_matrix4();
        assert_eq!(world, expected);
        let point = world.transform_point(DVec3::new(1.0, 0.0, 0.0));
        assert!((point.x - 3.0).abs() < 1e-12);
        assert!((point.y - 2.0).abs() < 1e-12);
    }

    #[test]
    fn reparenting_into_own_subtree_is_refused() {
        let (mut arena, root, a, _) = tree();
        let leaf = arena.insert_default("leaf").unwrap();
        arena.set_parent(leaf, Some(a)).unwrap();
        assert_eq!(
            arena.set_parent(root, Some(leaf)),
            Err(NodeError::Cycle {
                child: root,
                parent: leaf
            })
        );
        assert_eq!(
            arena.set_parent(root, Some(root)),
            Err(NodeError::SelfParent(root))
        );
        assert!(arena.validate().is_ok());
    }

    #[test]
    fn detach_and_reattach_keeps_children_order() {
        let (mut arena, root, a, b) = tree();
        arena.set_parent(a, None).unwrap();
        assert_eq!(arena.children(root).unwrap(), &[b]);
        assert_eq!(arena.roots(), vec![root, a]);
        arena.set_parent(b, Some(a)).unwrap();
        assert_eq!(arena.children(a).unwrap(), &[b]);
        assert_eq!(arena.roots(), vec![root, a]);
    }

    #[test]
    fn removal_requires_childless_nodes() {
        let (mut arena, root, a, b) = tree();
        assert_eq!(arena.remove(root), Err(NodeError::HasChildren(root)));
        assert_eq!(arena.remove_subtree(root).unwrap(), vec![root, a, b]);
        assert!(arena.is_empty());
        assert_eq!(arena.remove(a), Err(NodeError::UnknownNode(a)));
    }

    #[test]
    fn dirty_flags_follow_the_subtree() {
        let (mut arena, root, a, b) = tree();
        arena.clear_dirty();
        assert!(arena.dirty_nodes().is_empty());
        arena.set_local(a, DTransform::identity()).unwrap();
        assert_eq!(arena.dirty_nodes(), vec![a]);
        arena.mark_dirty_subtree(root).unwrap();
        assert_eq!(arena.dirty_nodes(), vec![root, a, b]);
        arena.clear_dirty();
        assert!(!arena.is_dirty(b));
    }

    #[test]
    fn flatten_reports_depth_and_world() {
        let (mut arena, root, a, b) = tree();
        arena
            .set_local(
                a,
                DTransform {
                    translation: DVec3::new(0.0, 0.0, 5.0),
                    ..DTransform::identity()
                },
            )
            .unwrap();
        let flat = arena.flatten().unwrap();
        assert_eq!(flat.len(), 3);
        assert_eq!(flat[0].id, root);
        assert_eq!(flat[0].depth, 0);
        assert_eq!(flat[1].depth, 1);
        let world_a = flat[1].world.transform_point(DVec3::zero());
        assert!((world_a.z - 5.0).abs() < 1e-12);
        assert_eq!(flat[2].id, b);
    }

    #[test]
    fn cycle_in_storage_is_detected() {
        let (mut arena, _root, a, _) = tree();
        // Corrupt the arena behind the public API.
        arena.get_mut(a).unwrap().parent = Some(a);
        assert!(arena.validate().is_err());
        assert!(arena.flatten().is_err());
    }

    #[test]
    fn unknown_nodes_are_reported() {
        let arena = NodeArena::new();
        assert_eq!(
            arena.node(NodeId(3)),
            Err(NodeError::UnknownNode(NodeId(3)))
        );
        assert!(arena.is_empty());
        assert!(arena.roots().is_empty());
    }
}
