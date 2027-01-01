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

//! Rigs: skeletons (skins), skinning weights, morph targets and animation
//! clips with deterministic sampling at an exact time.
//!
//! A [`Skin`] binds scene nodes to inverse bind matrices; a mesh carries
//! [`SkinWeights`] with at most four influences per vertex. [`MorphTarget`]
//! stores vertex deltas. An [`AnimationClip`] is a set of [`Track`]s keyed
//! by exact [`Nanos`] timestamps, sampled with integer time arithmetic so a
//! given timestamp always produces the same pose.

use crate::node::{NodeArena, NodeId};
use montrs_math::{DMat4, DQuat, DTransform, DVec3, Nanos, Vec3};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Identifier of a skin inside a [`crate::scene::Scene`].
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
pub struct SkinId(pub u32);

/// Identifier of an animation clip inside a [`crate::scene::Scene`].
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
pub struct ClipId(pub u32);

/// Errors produced by the rig module.
#[derive(Clone, Debug, PartialEq, thiserror::Error)]
pub enum RigError {
    /// A joint references a node that is not in the arena.
    #[error("skin joint {joint} references unknown node {node:?}")]
    UnknownJointNode {
        /// Index of the joint.
        joint: usize,
        /// The missing node.
        node: NodeId,
    },
    /// A joint has a non-finite inverse bind matrix.
    #[error("skin joint {0} has a non-finite inverse bind matrix")]
    NonFiniteBind(usize),
    /// Joint and weight arrays have different lengths.
    #[error(
        "skin weights have {joints} joint entries and {weights} weight entries"
    )]
    WeightLength {
        /// Joint entry count.
        joints: usize,
        /// Weight entry count.
        weights: usize,
    },
    /// A joint index points outside the skin.
    #[error(
        "vertex {vertex} references joint {index}, but the skin has \
         {joint_count} joints"
    )]
    JointOutOfRange {
        /// Offending vertex.
        vertex: usize,
        /// Offending joint index.
        index: u16,
        /// Joints available.
        joint_count: usize,
    },
    /// A vertex has a non-finite weight.
    #[error("vertex {0} has a non-finite skin weight")]
    NonFiniteWeight(usize),
    /// A vertex has no influence at all.
    #[error("vertex {0} has no skin influence")]
    NoInfluence(usize),
    /// A morph target does not match the vertex count.
    #[error("morph target {target} has {found} entries, expected {expected}")]
    MorphLength {
        /// Index of the morph target.
        target: usize,
        /// Expected entry count.
        expected: usize,
        /// Entry count found.
        found: usize,
    },
    /// A track has no keys.
    #[error("track {path:?} of node {node:?} has no keys")]
    EmptyTrack {
        /// The node the track animates.
        node: NodeId,
        /// The animated property.
        path: TrackPath,
    },
    /// Keys are not sorted by ascending time.
    #[error(
        "keys of track {path:?} of node {node:?} are not sorted at index \
         {index}"
    )]
    UnsortedKeys {
        /// The node the track animates.
        node: NodeId,
        /// The animated property.
        path: TrackPath,
        /// First out-of-order key.
        index: usize,
    },
    /// A cubic spline key is missing a tangent.
    #[error(
        "cubic spline key {index} of track {path:?} of node {node:?} lacks a \
         tangent"
    )]
    MissingTangent {
        /// The node the track animates.
        node: NodeId,
        /// The animated property.
        path: TrackPath,
        /// Offending key.
        index: usize,
    },
    /// A key value has the wrong shape for its track path.
    #[error(
        "key {index} of track {path:?} of node {node:?} has the wrong value \
         shape"
    )]
    ValueShape {
        /// The node the track animates.
        node: NodeId,
        /// The animated property.
        path: TrackPath,
        /// Offending key.
        index: usize,
    },
    /// A joint node has no world matrix in the supplied map.
    #[error("joint node {0:?} has no world matrix")]
    MissingWorld(NodeId),
}

/// One joint of a skin.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Joint {
    /// Scene node driven by the joint.
    pub node: NodeId,
    /// Inverse of the joint's bind-pose world matrix.
    pub inverse_bind: DMat4,
}

/// A skeleton: joints bound to scene nodes plus their inverse bind
/// matrices.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Skin {
    /// Human-readable name.
    pub name: String,
    /// Joints in skin index order (this is the order weights refer to).
    pub joints: Vec<Joint>,
    /// Optional skeleton root node.
    pub skeleton_root: Option<NodeId>,
}

impl Skin {
    /// An empty skin.
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            joints: Vec::new(),
            skeleton_root: None,
        }
    }

    /// Number of joints.
    pub fn joint_count(&self) -> usize {
        self.joints.len()
    }

    /// Check that every joint references a live node and that the bind
    /// matrices are finite.
    pub fn validate(&self, arena: &NodeArena) -> Result<(), RigError> {
        for (joint, entry) in self.joints.iter().enumerate() {
            if !arena.contains(entry.node) {
                return Err(RigError::UnknownJointNode {
                    joint,
                    node: entry.node,
                });
            }
            if !entry.inverse_bind.cols.iter().all(|c| c.is_finite()) {
                return Err(RigError::NonFiniteBind(joint));
            }
        }
        Ok(())
    }

    /// Skinning matrices (`joint world * inverse bind`) for a pose.
    ///
    /// Returns [`RigError::MissingWorld`] when a joint node has no world
    /// matrix in `world`.
    pub fn joint_matrices(
        &self,
        world: &BTreeMap<NodeId, DMat4>,
    ) -> Result<Vec<DMat4>, RigError> {
        self.joints
            .iter()
            .map(|joint| {
                world
                    .get(&joint.node)
                    .map(|w| *w * joint.inverse_bind)
                    .ok_or(RigError::MissingWorld(joint.node))
            })
            .collect()
    }
}

/// Maximum number of joint influences per vertex.
pub const MAX_INFLUENCES: usize = 4;

/// Per-vertex skinning weights, at most [`MAX_INFLUENCES`] per vertex.
///
/// Unused slots hold joint `0` and weight `0`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SkinWeights {
    /// Joint indices per vertex.
    pub joints: Vec<[u16; 4]>,
    /// Weights per vertex, normalised to sum to one.
    pub weights: Vec<[f32; 4]>,
}

impl SkinWeights {
    /// Empty weights.
    pub fn new() -> Self {
        Self::default()
    }

    /// `count` vertices with no influence (joint `0`, weight `0`).
    pub fn zeroed(count: usize) -> Self {
        Self {
            joints: vec![[0; 4]; count],
            weights: vec![[0.0; 4]; count],
        }
    }

    /// Number of vertices.
    pub fn vertex_count(&self) -> usize {
        self.joints.len()
    }

    /// Build weights from arbitrary influence lists.
    ///
    /// Each vertex keeps its [`MAX_INFLUENCES`] largest influences (ties
    /// broken by ascending joint index, so the result is deterministic) and
    /// the kept weights are renormalised to sum to one. Vertices without
    /// any influence get four zero weights.
    pub fn from_influences(influences: &[Vec<(u16, f32)>]) -> Self {
        let mut out = Self::zeroed(influences.len());
        for (vertex, list) in influences.iter().enumerate() {
            let mut sorted: Vec<(u16, f32)> = list
                .iter()
                .copied()
                .filter(|(_, w)| w.is_finite() && *w > 0.0)
                .collect();
            sorted.sort_by(|a, b| {
                b.1.partial_cmp(&a.1)
                    .unwrap_or(core::cmp::Ordering::Equal)
                    .then(a.0.cmp(&b.0))
            });
            sorted.truncate(MAX_INFLUENCES);
            let sum: f32 = sorted.iter().map(|(_, w)| *w).sum();
            if sum <= 0.0 {
                continue;
            }
            for (slot, (joint, weight)) in sorted.into_iter().enumerate() {
                out.joints[vertex][slot] = joint;
                out.weights[vertex][slot] = weight / sum;
            }
        }
        out
    }

    /// Renormalise every vertex so its weights sum to one.
    ///
    /// Vertices whose weights are all zero are left untouched.
    pub fn normalize(&mut self) {
        for weights in &mut self.weights {
            let sum: f32 = weights.iter().sum();
            if sum > 0.0 && sum.is_finite() {
                for w in weights.iter_mut() {
                    *w /= sum;
                }
            }
        }
    }

    /// Check lengths, joint ranges, finiteness and that every vertex has at
    /// least one influence.
    pub fn validate(&self, joint_count: usize) -> Result<(), RigError> {
        if self.joints.len() != self.weights.len() {
            return Err(RigError::WeightLength {
                joints: self.joints.len(),
                weights: self.weights.len(),
            });
        }
        for (vertex, (joints, weights)) in
            self.joints.iter().zip(&self.weights).enumerate()
        {
            let mut total = 0.0f32;
            for (joint, weight) in joints.iter().zip(weights) {
                if !weight.is_finite() {
                    return Err(RigError::NonFiniteWeight(vertex));
                }
                if *weight > 0.0 && usize::from(*joint) >= joint_count {
                    return Err(RigError::JointOutOfRange {
                        vertex,
                        index: *joint,
                        joint_count,
                    });
                }
                total += weight;
            }
            if total <= 0.0 {
                return Err(RigError::NoInfluence(vertex));
            }
        }
        Ok(())
    }
}

/// A morph target: per-vertex deltas added to the base mesh.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct MorphTarget {
    /// Human-readable name.
    pub name: String,
    /// Position deltas (empty when the target only moves normals).
    pub positions: Vec<Vec3>,
    /// Normal deltas (empty when absent).
    pub normals: Vec<Vec3>,
    /// Tangent deltas (empty when absent).
    pub tangents: Vec<Vec3>,
    /// Weight applied when no animation overrides it.
    pub default_weight: f32,
}

impl MorphTarget {
    /// A target that only displaces positions.
    pub fn positions_only(
        name: impl Into<String>,
        positions: Vec<Vec3>,
    ) -> Self {
        Self {
            name: name.into(),
            positions,
            normals: Vec::new(),
            tangents: Vec::new(),
            default_weight: 0.0,
        }
    }

    /// `true` when the target carries no data at all.
    pub fn is_empty(&self) -> bool {
        self.positions.is_empty()
            && self.normals.is_empty()
            && self.tangents.is_empty()
    }
}

/// Apply morph targets to a base position array.
///
/// Returns `None` when a target does not match the base vertex count or a
/// weight is not finite.
pub fn blend_positions(
    base: &[Vec3],
    targets: &[MorphTarget],
    weights: &[f32],
) -> Option<Vec<Vec3>> {
    let mut out = base.to_vec();
    for (target, weight) in targets.iter().zip(weights) {
        if !weight.is_finite() {
            return None;
        }
        if target.positions.is_empty() {
            continue;
        }
        if target.positions.len() != base.len() {
            return None;
        }
        for (slot, delta) in out.iter_mut().zip(&target.positions) {
            *slot += *delta * *weight;
        }
    }
    Some(out)
}

/// Apply morph targets to a base normal array.
///
/// Returns `None` when a target does not match the base vertex count or a
/// weight is not finite.
pub fn blend_normals(
    base: &[Vec3],
    targets: &[MorphTarget],
    weights: &[f32],
) -> Option<Vec<Vec3>> {
    let mut out = base.to_vec();
    for (target, weight) in targets.iter().zip(weights) {
        if !weight.is_finite() {
            return None;
        }
        if target.normals.is_empty() {
            continue;
        }
        if target.normals.len() != base.len() {
            return None;
        }
        for (slot, delta) in out.iter_mut().zip(&target.normals) {
            *slot = (*slot + *delta * *weight).normalize_or_zero();
        }
    }
    Some(out)
}

/// Which property of a node a track animates.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TrackPath {
    /// Local translation.
    Translation,
    /// Local rotation.
    Rotation,
    /// Local scale.
    Scale,
    /// Morph target weights.
    Weights,
}

/// How a track interpolates between its keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Interpolation {
    /// Linear interpolation (slerp for rotations).
    Linear,
    /// Hold the previous key until the next one.
    Step,
    /// Cubic Hermite spline using per-key in/out tangents.
    CubicSpline,
}

/// A value carried by an animation key.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum TrackValue {
    /// Three-component vector (translation, scale).
    Vector(DVec3),
    /// Unit quaternion (rotation).
    Rotation(DQuat),
    /// Morph target weights.
    Weights(Vec<f32>),
}

impl TrackValue {
    /// `true` when both values have the same shape and length.
    pub fn same_shape(&self, other: &Self) -> bool {
        match (self, other) {
            (TrackValue::Vector(_), TrackValue::Vector(_)) => true,
            (TrackValue::Rotation(_), TrackValue::Rotation(_)) => true,
            (TrackValue::Weights(a), TrackValue::Weights(b)) => {
                a.len() == b.len()
            }
            _ => false,
        }
    }

    fn matches_path(&self, path: TrackPath) -> bool {
        matches!(
            (path, self),
            (TrackPath::Translation, TrackValue::Vector(_))
                | (TrackPath::Scale, TrackValue::Vector(_))
                | (TrackPath::Rotation, TrackValue::Rotation(_))
                | (TrackPath::Weights, TrackValue::Weights(_))
        )
    }
}

/// One key of an animation track.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Keyframe {
    /// Exact key time.
    pub time: Nanos,
    /// Key value.
    pub value: TrackValue,
    /// Incoming tangent (cubic spline only).
    pub in_tangent: Option<TrackValue>,
    /// Outgoing tangent (cubic spline only).
    pub out_tangent: Option<TrackValue>,
}

impl Keyframe {
    /// A key without tangents.
    pub fn new(time: Nanos, value: TrackValue) -> Self {
        Self {
            time,
            value,
            in_tangent: None,
            out_tangent: None,
        }
    }
}

/// A single animated property of a single node.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Track {
    /// Animated node.
    pub node: NodeId,
    /// Animated property.
    pub path: TrackPath,
    /// Interpolation between keys.
    pub interpolation: Interpolation,
    /// Keys in ascending time order.
    pub keys: Vec<Keyframe>,
}

impl Track {
    /// A linear track from the given keys.
    pub fn linear(node: NodeId, path: TrackPath, keys: Vec<Keyframe>) -> Self {
        Self {
            node,
            path,
            interpolation: Interpolation::Linear,
            keys,
        }
    }

    /// Time of the last key, or zero for an empty track.
    pub fn duration(&self) -> Nanos {
        self.keys.last().map(|k| k.time).unwrap_or(Nanos::ZERO)
    }

    /// Check ordering, tangents and value shapes.
    pub fn validate(&self) -> Result<(), RigError> {
        if self.keys.is_empty() {
            return Err(RigError::EmptyTrack {
                node: self.node,
                path: self.path,
            });
        }
        for (index, key) in self.keys.iter().enumerate() {
            if index > 0 && self.keys[index - 1].time > key.time {
                return Err(RigError::UnsortedKeys {
                    node: self.node,
                    path: self.path,
                    index,
                });
            }
            if !key.value.matches_path(self.path) {
                return Err(RigError::ValueShape {
                    node: self.node,
                    path: self.path,
                    index,
                });
            }
            if self.interpolation == Interpolation::CubicSpline {
                match (&key.in_tangent, &key.out_tangent) {
                    (Some(a), Some(b))
                        if a.same_shape(&key.value)
                            && b.same_shape(&key.value) => {}
                    _ => {
                        return Err(RigError::MissingTangent {
                            node: self.node,
                            path: self.path,
                            index,
                        });
                    }
                }
            }
        }
        Ok(())
    }

    /// Sample the track at an exact time.
    ///
    /// Times before the first key or after the last key clamp to the
    /// nearest key. Returns `None` for an empty track or mismatched values.
    pub fn sample(&self, time: Nanos) -> Option<TrackValue> {
        let first = self.keys.first()?;
        let last = self.keys.last()?;
        if time <= first.time {
            return Some(first.value.clone());
        }
        if time >= last.time {
            return Some(last.value.clone());
        }
        let index = self
            .keys
            .partition_point(|k| k.time <= time)
            .saturating_sub(1);
        let a = &self.keys[index];
        let b = self.keys.get(index + 1)?;
        if self.interpolation == Interpolation::Step {
            return Some(a.value.clone());
        }
        let span = b.time.0.saturating_sub(a.time.0);
        if span == 0 {
            return Some(a.value.clone());
        }
        let t = (time.0 - a.time.0) as f64 / span as f64;
        match self.interpolation {
            Interpolation::Step => Some(a.value.clone()),
            Interpolation::Linear => lerp_value(&a.value, &b.value, t),
            Interpolation::CubicSpline => {
                let m0 = a.out_tangent.as_ref()?;
                let m1 = b.in_tangent.as_ref()?;
                let dt = span as f64 * 1e-9;
                spline_value(&a.value, m0, &b.value, m1, t, dt)
            }
        }
    }
}

fn lerp_value(a: &TrackValue, b: &TrackValue, t: f64) -> Option<TrackValue> {
    match (a, b) {
        (TrackValue::Vector(x), TrackValue::Vector(y)) => {
            Some(TrackValue::Vector(x.lerp(*y, t)))
        }
        (TrackValue::Rotation(x), TrackValue::Rotation(y)) => {
            Some(TrackValue::Rotation(x.slerp(*y, t)))
        }
        (TrackValue::Weights(x), TrackValue::Weights(y))
            if x.len() == y.len() =>
        {
            Some(TrackValue::Weights(
                x.iter()
                    .zip(y)
                    .map(|(p, q)| {
                        (f64::from(*p) + (f64::from(*q) - f64::from(*p)) * t)
                            as f32
                    })
                    .collect(),
            ))
        }
        _ => None,
    }
}

fn spline_value(
    p0: &TrackValue,
    m0: &TrackValue,
    p1: &TrackValue,
    m1: &TrackValue,
    t: f64,
    dt: f64,
) -> Option<TrackValue> {
    let t2 = t * t;
    let t3 = t2 * t;
    let h00 = 2.0 * t3 - 3.0 * t2 + 1.0;
    let h10 = t3 - 2.0 * t2 + t;
    let h01 = -2.0 * t3 + 3.0 * t2;
    let h11 = t3 - t2;
    match (p0, m0, p1, m1) {
        (
            TrackValue::Vector(a),
            TrackValue::Vector(ma),
            TrackValue::Vector(b),
            TrackValue::Vector(mb),
        ) => Some(TrackValue::Vector(
            *a * h00 + *ma * (h10 * dt) + *b * h01 + *mb * (h11 * dt),
        )),
        (
            TrackValue::Rotation(a),
            TrackValue::Rotation(ma),
            TrackValue::Rotation(b),
            TrackValue::Rotation(mb),
        ) => {
            let q = DQuat::from_xyzw(
                a.x * h00 + ma.x * h10 * dt + b.x * h01 + mb.x * h11 * dt,
                a.y * h00 + ma.y * h10 * dt + b.y * h01 + mb.y * h11 * dt,
                a.z * h00 + ma.z * h10 * dt + b.z * h01 + mb.z * h11 * dt,
                a.w * h00 + ma.w * h10 * dt + b.w * h01 + mb.w * h11 * dt,
            );
            Some(TrackValue::Rotation(q.try_normalize().unwrap_or(*a)))
        }
        (
            TrackValue::Weights(a),
            TrackValue::Weights(ma),
            TrackValue::Weights(b),
            TrackValue::Weights(mb),
        ) if a.len() == b.len()
            && a.len() == ma.len()
            && a.len() == mb.len() =>
        {
            Some(TrackValue::Weights(
                (0..a.len())
                    .map(|i| {
                        let p0 = f64::from(a[i]);
                        let p1 = f64::from(b[i]);
                        let t0 = f64::from(ma[i]) * h10 * dt;
                        let t1 = f64::from(mb[i]) * h11 * dt;
                        (p0 * h00 + t0 + p1 * h01 + t1) as f32
                    })
                    .collect(),
            ))
        }
        _ => None,
    }
}

/// Animated overrides for one node.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct NodePose {
    /// Translation override.
    pub translation: Option<DVec3>,
    /// Rotation override.
    pub rotation: Option<DQuat>,
    /// Scale override.
    pub scale: Option<DVec3>,
    /// Morph weight override.
    pub weights: Option<Vec<f32>>,
}

/// The result of sampling an [`AnimationClip`].
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Pose {
    /// Per-node overrides, keyed by node id (ascending).
    pub nodes: BTreeMap<NodeId, NodePose>,
}

impl Pose {
    /// An empty pose.
    pub fn new() -> Self {
        Self::default()
    }

    /// `true` when the pose animates nothing.
    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    /// Overrides for `id`.
    pub fn get(&self, id: NodeId) -> Option<&NodePose> {
        self.nodes.get(&id)
    }

    /// Apply the overrides to a rest transform.
    pub fn apply(&self, id: NodeId, rest: DTransform) -> DTransform {
        let Some(node) = self.nodes.get(&id) else {
            return rest;
        };
        DTransform {
            translation: node.translation.unwrap_or(rest.translation),
            rotation: node.rotation.unwrap_or(rest.rotation),
            scale: node.scale.unwrap_or(rest.scale),
        }
    }
}

/// A named set of animation tracks.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AnimationClip {
    /// Human-readable name.
    pub name: String,
    /// Tracks in declaration order.
    pub tracks: Vec<Track>,
}

impl AnimationClip {
    /// An empty clip.
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            tracks: Vec::new(),
        }
    }

    /// Time of the last key of any track.
    pub fn duration(&self) -> Nanos {
        self.tracks
            .iter()
            .map(Track::duration)
            .max_by_key(|t| t.0)
            .unwrap_or(Nanos::ZERO)
    }

    /// Validate every track.
    pub fn validate(&self) -> Result<(), RigError> {
        self.tracks.iter().try_for_each(Track::validate)
    }

    /// Sample every track at an exact time.
    ///
    /// The result is deterministic: identical inputs always produce an
    /// identical [`Pose`].
    pub fn sample(&self, time: Nanos) -> Pose {
        let mut pose = Pose::new();
        for track in &self.tracks {
            let Some(value) = track.sample(time) else {
                continue;
            };
            let entry = pose.nodes.entry(track.node).or_default();
            match value {
                TrackValue::Vector(v) => match track.path {
                    TrackPath::Translation => entry.translation = Some(v),
                    TrackPath::Scale => entry.scale = Some(v),
                    _ => {}
                },
                TrackValue::Rotation(q) => entry.rotation = Some(q),
                TrackValue::Weights(w) => entry.weights = Some(w),
            }
        }
        pose
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(time: u64, value: TrackValue) -> Keyframe {
        Keyframe::new(Nanos(time), value)
    }

    #[test]
    fn influences_are_truncated_to_four_and_normalised() {
        let weights = SkinWeights::from_influences(&[
            vec![(0, 1.0), (1, 1.0), (2, 1.0), (3, 1.0), (4, 1.0), (5, 1.0)],
            vec![(2, 2.0), (1, 1.0)],
            vec![],
        ]);
        assert_eq!(weights.vertex_count(), 3);
        assert_eq!(weights.joints[0], [0, 1, 2, 3]);
        let sum: f32 = weights.weights[0].iter().sum();
        assert!((sum - 1.0).abs() < 1e-6);
        assert_eq!(weights.joints[1], [2, 1, 0, 0]);
        assert!((weights.weights[1][0] - 2.0 / 3.0).abs() < 1e-6);
        assert_eq!(weights.weights[2], [0.0; 4]);
    }

    #[test]
    fn weight_validation_catches_bad_input() {
        let mut weights = SkinWeights::from_influences(&[vec![(0, 1.0)]]);
        weights.validate(1).unwrap();
        weights.joints[0][1] = 7;
        weights.weights[0][1] = 0.5;
        assert!(matches!(
            weights.validate(2),
            Err(RigError::JointOutOfRange { .. })
        ));
        let empty = SkinWeights::zeroed(1);
        assert_eq!(empty.validate(1), Err(RigError::NoInfluence(0)));
        let mut mismatched = SkinWeights::zeroed(2);
        mismatched.weights.pop();
        assert!(matches!(
            mismatched.validate(1),
            Err(RigError::WeightLength { .. })
        ));
    }

    #[test]
    fn morph_blending_matches_manual_sum() {
        let base = vec![Vec3::new(0.0, 0.0, 0.0), Vec3::new(1.0, 0.0, 0.0)];
        let target =
            MorphTarget::positions_only("t", vec![Vec3::new(0.0, 2.0, 0.0); 2]);
        let blended =
            blend_positions(&base, std::slice::from_ref(&target), &[0.5])
                .unwrap();
        assert_eq!(blended[0], Vec3::new(0.0, 1.0, 0.0));
        assert_eq!(blended[1], Vec3::new(1.0, 1.0, 0.0));
        assert!(
            blend_positions(&base, std::slice::from_ref(&target), &[f32::NAN])
                .is_none()
        );
        let wrong = MorphTarget::positions_only("t", vec![Vec3::zero()]);
        assert!(blend_positions(&base, &[wrong], &[1.0]).is_none());
    }

    #[test]
    fn linear_track_samples_exactly() {
        let track = Track::linear(
            NodeId(1),
            TrackPath::Translation,
            vec![
                key(0, TrackValue::Vector(DVec3::new(0.0, 0.0, 0.0))),
                key(
                    Nanos::SECOND.0,
                    TrackValue::Vector(DVec3::new(2.0, 0.0, 0.0)),
                ),
            ],
        );
        track.validate().unwrap();
        let mid = track.sample(Nanos(Nanos::SECOND.0 / 2)).unwrap();
        assert_eq!(mid, TrackValue::Vector(DVec3::new(1.0, 0.0, 0.0)));
        assert_eq!(
            track.sample(Nanos::ZERO).unwrap(),
            TrackValue::Vector(DVec3::new(0.0, 0.0, 0.0))
        );
        assert_eq!(
            track.sample(Nanos(Nanos::SECOND.0 * 4)).unwrap(),
            TrackValue::Vector(DVec3::new(2.0, 0.0, 0.0))
        );
        assert!(
            Track::linear(NodeId(1), TrackPath::Translation, vec![])
                .sample(Nanos::ZERO)
                .is_none()
        );
    }

    #[test]
    fn step_track_holds_previous_key() {
        let mut track = Track::linear(
            NodeId(0),
            TrackPath::Scale,
            vec![
                key(0, TrackValue::Vector(DVec3::new(1.0, 1.0, 1.0))),
                key(10, TrackValue::Vector(DVec3::new(3.0, 3.0, 3.0))),
            ],
        );
        track.interpolation = Interpolation::Step;
        assert_eq!(
            track.sample(Nanos(9)).unwrap(),
            TrackValue::Vector(DVec3::new(1.0, 1.0, 1.0))
        );
        assert_eq!(
            track.sample(Nanos(10)).unwrap(),
            TrackValue::Vector(DVec3::new(3.0, 3.0, 3.0))
        );
    }

    #[test]
    fn cubic_spline_hits_its_keys() {
        let mut a = key(0, TrackValue::Vector(DVec3::new(0.0, 0.0, 0.0)));
        a.out_tangent = Some(TrackValue::Vector(DVec3::new(1.0, 0.0, 0.0)));
        a.in_tangent = Some(TrackValue::Vector(DVec3::zero()));
        let mut b = key(
            Nanos::SECOND.0,
            TrackValue::Vector(DVec3::new(1.0, 0.0, 0.0)),
        );
        b.in_tangent = Some(TrackValue::Vector(DVec3::new(1.0, 0.0, 0.0)));
        b.out_tangent = Some(TrackValue::Vector(DVec3::zero()));
        let track = Track {
            node: NodeId(0),
            path: TrackPath::Translation,
            interpolation: Interpolation::CubicSpline,
            keys: vec![a, b],
        };
        track.validate().unwrap();
        let mid = track.sample(Nanos(Nanos::SECOND.0 / 2)).unwrap();
        match mid {
            TrackValue::Vector(v) => assert!((v.x - 0.5).abs() < 1e-9),
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn track_validation_reports_problems() {
        let unsorted = Track::linear(
            NodeId(0),
            TrackPath::Translation,
            vec![
                key(10, TrackValue::Vector(DVec3::zero())),
                key(0, TrackValue::Vector(DVec3::zero())),
            ],
        );
        assert!(matches!(
            unsorted.validate(),
            Err(RigError::UnsortedKeys { index: 1, .. })
        ));
        let wrong_shape = Track::linear(
            NodeId(0),
            TrackPath::Rotation,
            vec![key(0, TrackValue::Vector(DVec3::zero()))],
        );
        assert!(matches!(
            wrong_shape.validate(),
            Err(RigError::ValueShape { .. })
        ));
        let mut missing = Track::linear(
            NodeId(0),
            TrackPath::Translation,
            vec![key(0, TrackValue::Vector(DVec3::zero()))],
        );
        missing.interpolation = Interpolation::CubicSpline;
        assert!(matches!(
            missing.validate(),
            Err(RigError::MissingTangent { .. })
        ));
        assert!(matches!(
            Track::linear(NodeId(0), TrackPath::Scale, vec![]).validate(),
            Err(RigError::EmptyTrack { .. })
        ));
    }

    #[test]
    fn clip_sampling_builds_a_pose() {
        let mut clip = AnimationClip::new("walk");
        clip.tracks.push(Track::linear(
            NodeId(2),
            TrackPath::Translation,
            vec![
                key(0, TrackValue::Vector(DVec3::new(0.0, 0.0, 0.0))),
                key(100, TrackValue::Vector(DVec3::new(0.0, 4.0, 0.0))),
            ],
        ));
        clip.tracks.push(Track::linear(
            NodeId(2),
            TrackPath::Weights,
            vec![
                key(0, TrackValue::Weights(vec![0.0, 1.0])),
                key(100, TrackValue::Weights(vec![1.0, 0.0])),
            ],
        ));
        clip.validate().unwrap();
        assert_eq!(clip.duration(), Nanos(100));
        let pose = clip.sample(Nanos(50));
        let node = pose.get(NodeId(2)).unwrap();
        assert_eq!(node.translation, Some(DVec3::new(0.0, 2.0, 0.0)));
        assert_eq!(node.weights, Some(vec![0.5, 0.5]));
        assert!(pose.get(NodeId(9)).is_none());
        let rest = DTransform::identity();
        let applied = pose.apply(NodeId(2), rest);
        assert_eq!(applied.translation, DVec3::new(0.0, 2.0, 0.0));
        assert_eq!(pose.apply(NodeId(9), rest), rest);
    }

    #[test]
    fn skin_matrices_and_validation() {
        let mut arena = NodeArena::new();
        let a = arena.insert_default("a").unwrap();
        let b = arena.insert_default("b").unwrap();
        let mut skin = Skin::new("rig");
        skin.joints.push(Joint {
            node: a,
            inverse_bind: DMat4::identity(),
        });
        skin.joints.push(Joint {
            node: b,
            inverse_bind: DMat4::identity(),
        });
        skin.validate(&arena).unwrap();
        let world = arena.world_matrices().unwrap();
        assert_eq!(skin.joint_matrices(&world).unwrap().len(), 2);
        let mut broken = skin.clone();
        broken.joints[1].node = NodeId(99);
        assert!(matches!(
            broken.validate(&arena),
            Err(RigError::UnknownJointNode { joint: 1, .. })
        ));
        assert_eq!(
            skin.joint_matrices(&BTreeMap::new()),
            Err(RigError::MissingWorld(a))
        );
    }
}
