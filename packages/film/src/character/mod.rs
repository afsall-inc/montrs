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

//! Character rigs: a canonical 22-joint humanoid skeleton, forward kinematics,
//! BVH motion-capture import/export, retargeting, foot planting, visemes and a
//! monocular capture solve.
//!
//! Everything here is deterministic: poses are pure functions of the rig and
//! the clip, and no solver reads a clock or an unseeded random source.

pub mod bvh;
pub mod solve;
pub mod viseme;

pub use bvh::{BvhChannel, BvhClip, BvhError, BvhJoint, parse_bvh, write_bvh};
use montrs_math::{DQuat, DTransform, DVec3};
use serde::{Deserialize, Serialize};
pub use solve::{
    FootContactState, FootPlantConfig, FootPlantResult, Landmark,
    LandmarkFrame, MonocularCamera, MonocularConfig, MonocularResult,
    RetargetConfig, RetargetedMotion, TwoBoneSolution, foot_plant, retarget,
    solve_monocular, solve_two_bone,
};
pub use viseme::{
    Phoneme, Viseme, VisemeKey, VisemeTrack, VisemeWeights, phoneme_to_viseme,
    text_to_visemes,
};

/// Number of joints in the canonical humanoid rig.
pub const JOINT_COUNT: usize = 22;

/// Which side of the body a joint belongs to.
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
pub enum Side {
    /// The character's left side (positive X in the rest pose).
    Left,
    /// The character's right side (negative X in the rest pose).
    Right,
}

impl Side {
    /// Slot index used by per-side arrays (`0` = left, `1` = right).
    pub const fn index(self) -> usize {
        match self {
            Self::Left => 0,
            Self::Right => 1,
        }
    }
}

/// Canonical humanoid joints, ordered parents before children.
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
pub enum Joint {
    /// Ground-plane root; carries the root translation.
    Root,
    /// Pelvis, parent of the spine and both legs.
    Hips,
    /// Lower spine.
    Spine,
    /// Upper spine / rib cage.
    Chest,
    /// Neck base.
    Neck,
    /// Head base.
    Head,
    /// Left collar.
    LeftShoulder,
    /// Left shoulder joint.
    LeftUpperArm,
    /// Left elbow.
    LeftForearm,
    /// Left wrist.
    LeftHand,
    /// Right collar.
    RightShoulder,
    /// Right shoulder joint.
    RightUpperArm,
    /// Right elbow.
    RightForearm,
    /// Right wrist.
    RightHand,
    /// Left hip joint.
    LeftThigh,
    /// Left knee.
    LeftShin,
    /// Left ankle.
    LeftFoot,
    /// Left ball of the foot.
    LeftToe,
    /// Right hip joint.
    RightThigh,
    /// Right knee.
    RightShin,
    /// Right ankle.
    RightFoot,
    /// Right ball of the foot.
    RightToe,
}

impl Joint {
    /// Every joint in hierarchy order.
    pub const ALL: [Joint; JOINT_COUNT] = [
        Self::Root,
        Self::Hips,
        Self::Spine,
        Self::Chest,
        Self::Neck,
        Self::Head,
        Self::LeftShoulder,
        Self::LeftUpperArm,
        Self::LeftForearm,
        Self::LeftHand,
        Self::RightShoulder,
        Self::RightUpperArm,
        Self::RightForearm,
        Self::RightHand,
        Self::LeftThigh,
        Self::LeftShin,
        Self::LeftFoot,
        Self::LeftToe,
        Self::RightThigh,
        Self::RightShin,
        Self::RightFoot,
        Self::RightToe,
    ];

    /// Stable array index (`0..JOINT_COUNT`).
    pub const fn index(self) -> usize {
        self as usize
    }

    /// Canonical lowercase name.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Root => "root",
            Self::Hips => "hips",
            Self::Spine => "spine",
            Self::Chest => "chest",
            Self::Neck => "neck",
            Self::Head => "head",
            Self::LeftShoulder => "left_shoulder",
            Self::LeftUpperArm => "left_upper_arm",
            Self::LeftForearm => "left_forearm",
            Self::LeftHand => "left_hand",
            Self::RightShoulder => "right_shoulder",
            Self::RightUpperArm => "right_upper_arm",
            Self::RightForearm => "right_forearm",
            Self::RightHand => "right_hand",
            Self::LeftThigh => "left_thigh",
            Self::LeftShin => "left_shin",
            Self::LeftFoot => "left_foot",
            Self::LeftToe => "left_toe",
            Self::RightThigh => "right_thigh",
            Self::RightShin => "right_shin",
            Self::RightFoot => "right_foot",
            Self::RightToe => "right_toe",
        }
    }

    /// Parent joint, or `None` for the root.
    pub const fn parent(self) -> Option<Joint> {
        match self {
            Self::Root => None,
            Self::Hips => Some(Self::Root),
            Self::Spine => Some(Self::Hips),
            Self::Chest => Some(Self::Spine),
            Self::Neck => Some(Self::Chest),
            Self::Head => Some(Self::Neck),
            Self::LeftShoulder => Some(Self::Chest),
            Self::LeftUpperArm => Some(Self::LeftShoulder),
            Self::LeftForearm => Some(Self::LeftUpperArm),
            Self::LeftHand => Some(Self::LeftForearm),
            Self::RightShoulder => Some(Self::Chest),
            Self::RightUpperArm => Some(Self::RightShoulder),
            Self::RightForearm => Some(Self::RightUpperArm),
            Self::RightHand => Some(Self::RightForearm),
            Self::LeftThigh => Some(Self::Hips),
            Self::LeftShin => Some(Self::LeftThigh),
            Self::LeftFoot => Some(Self::LeftShin),
            Self::LeftToe => Some(Self::LeftFoot),
            Self::RightThigh => Some(Self::Hips),
            Self::RightShin => Some(Self::RightThigh),
            Self::RightFoot => Some(Self::RightShin),
            Self::RightToe => Some(Self::RightFoot),
        }
    }

    /// Body side, or `None` for central joints.
    pub const fn side(self) -> Option<Side> {
        match self {
            Self::LeftShoulder
            | Self::LeftUpperArm
            | Self::LeftForearm
            | Self::LeftHand
            | Self::LeftThigh
            | Self::LeftShin
            | Self::LeftFoot
            | Self::LeftToe => Some(Side::Left),
            Self::RightShoulder
            | Self::RightUpperArm
            | Self::RightForearm
            | Self::RightHand
            | Self::RightThigh
            | Self::RightShin
            | Self::RightFoot
            | Self::RightToe => Some(Side::Right),
            _ => None,
        }
    }

    /// Match a BVH or mocap joint name against the canonical rig.
    ///
    /// Handles common naming schemes (`Hips`, `mixamorig:LeftArm`,
    /// `upper_arm.L`, `UpperArm_L`, `l_thigh`, `Bip01 Pelvis`, ...). Returns
    /// `None` when the name is unknown or a side cannot be determined.
    pub fn from_name(name: &str) -> Option<Self> {
        let lower = name.to_ascii_lowercase();
        let tokens: Vec<&str> = lower
            .split(|c: char| !c.is_ascii_alphanumeric())
            .filter(|t| !t.is_empty())
            .collect();
        if tokens.is_empty() {
            return None;
        }
        let mut start = 0;
        while start < tokens.len() {
            let token = tokens[start];
            let is_prefix = matches!(
                token,
                "mixamorig"
                    | "armature"
                    | "rig"
                    | "bip"
                    | "bip01"
                    | "bip001"
                    | "def"
                    | "org"
                    | "mch"
                    | "character"
            ) || token.chars().all(|c| c.is_ascii_digit());
            if is_prefix {
                start += 1;
            } else {
                break;
            }
        }
        let tokens = &tokens[start..];
        if tokens.is_empty() {
            return None;
        }
        let mut side = None;
        let mut base = String::new();
        for token in tokens {
            match *token {
                "left" | "l" | "lft" | "lf" => side = Some(Side::Left),
                "right" | "r" | "rgt" | "rt" => side = Some(Side::Right),
                _ => base.push_str(token),
            }
        }
        if let Some(joint) = match_base(&base, side) {
            return Some(joint);
        }
        for (prefix, side) in [
            ("left", Side::Left),
            ("right", Side::Right),
            ("l", Side::Left),
            ("r", Side::Right),
        ] {
            if let Some(rest) = base.strip_prefix(prefix)
                && let Some(joint) = match_base(rest, Some(side))
            {
                return Some(joint);
            }
            if let Some(rest) = base.strip_suffix(prefix)
                && let Some(joint) = match_base(rest, Some(side))
            {
                return Some(joint);
            }
        }
        None
    }
}

fn match_base(base: &str, side: Option<Side>) -> Option<Joint> {
    match base {
        "root" | "origin" | "reference" => return Some(Joint::Root),
        "hips" | "hip" | "pelvis" => return Some(Joint::Hips),
        "spine" | "spine1" | "abdomen" | "waist" => return Some(Joint::Spine),
        "chest" | "spine2" | "spine3" | "upperchest" | "thorax" => {
            return Some(Joint::Chest);
        }
        "neck" | "neck1" => return Some(Joint::Neck),
        "head" | "skull" => return Some(Joint::Head),
        _ => {}
    }
    let side = side?;
    let base_kind = match base {
        "shoulder" | "clavicle" | "collar" => 0,
        "upperarm" | "arm" => 1,
        "forearm" | "lowerarm" | "elbow" => 2,
        "hand" | "wrist" => 3,
        "thigh" | "upleg" | "upperleg" | "leg" => 4,
        "shin" | "calf" | "lowerleg" => 5,
        "foot" | "ankle" => 6,
        "toe" | "toes" | "ball" | "toetip" | "toebase" | "toeend" => 7,
        _ => return None,
    };
    Some(match (side, base_kind) {
        (Side::Left, 0) => Joint::LeftShoulder,
        (Side::Left, 1) => Joint::LeftUpperArm,
        (Side::Left, 2) => Joint::LeftForearm,
        (Side::Left, 3) => Joint::LeftHand,
        (Side::Left, 4) => Joint::LeftThigh,
        (Side::Left, 5) => Joint::LeftShin,
        (Side::Left, 6) => Joint::LeftFoot,
        (Side::Left, 7) => Joint::LeftToe,
        (Side::Right, 0) => Joint::RightShoulder,
        (Side::Right, 1) => Joint::RightUpperArm,
        (Side::Right, 2) => Joint::RightForearm,
        (Side::Right, 3) => Joint::RightHand,
        (Side::Right, 4) => Joint::RightThigh,
        (Side::Right, 5) => Joint::RightShin,
        (Side::Right, 6) => Joint::RightFoot,
        (Side::Right, 7) => Joint::RightToe,
        _ => return None,
    })
}

/// Errors from building, validating or solving character data.
#[derive(Clone, Debug, PartialEq, thiserror::Error)]
pub enum CharacterError {
    /// A value was non-finite or otherwise out of range.
    #[error("invalid character value: {0}")]
    Invalid(String),
    /// A pose contained a non-finite value.
    #[error("pose contains a non-finite value at joint {0:?}")]
    NonFinite(Joint),
    /// A BVH document could not be parsed or written.
    #[error("BVH error: {0}")]
    Bvh(#[from] BvhError),
    /// A frame index was outside the clip.
    #[error("frame {frame} is out of range (clip has {count} frames)")]
    FrameOutOfRange {
        /// Requested frame.
        frame: usize,
        /// Number of frames in the clip.
        count: usize,
    },
    /// Not enough observations were supplied to solve a pose.
    #[error("insufficient observations: {0}")]
    InsufficientObservations(String),
}

/// A humanoid rig: per-joint local rest transforms in hierarchy order.
///
/// The rest rotations are all identity (a T-pose facing `+Z`, `+Y` up) and the
/// default rig is a 1.75 m adult.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CharacterRig {
    /// Local rest transform of each joint, indexed by [`Joint::index`].
    pub rest: [DTransform; JOINT_COUNT],
}

impl Default for CharacterRig {
    fn default() -> Self {
        Self::canonical()
    }
}

impl CharacterRig {
    /// The canonical 1.75 m rig.
    pub fn canonical() -> Self {
        Self::with_scale(1.0)
    }

    /// Build a rig uniformly scaled by `scale` (must be positive and finite).
    pub fn scaled(scale: f64) -> Result<Self, CharacterError> {
        if !(scale.is_finite() && scale > 0.0) {
            return Err(CharacterError::Invalid(format!(
                "rig scale must be positive and finite, got {scale}"
            )));
        }
        Ok(Self::with_scale(scale))
    }

    fn with_scale(scale: f64) -> Self {
        let mut rest = [DTransform::identity(); JOINT_COUNT];
        for joint in Joint::ALL {
            rest[joint.index()] = DTransform {
                translation: rest_offset(joint) * scale,
                rotation: DQuat::identity(),
                scale: DVec3::splat(1.0),
            };
        }
        Self { rest }
    }

    /// Validate that every rest transform is finite.
    pub fn validate(&self) -> Result<(), CharacterError> {
        for joint in Joint::ALL {
            let transform = self.rest[joint.index()];
            let finite = transform.translation.is_finite()
                && transform.scale.is_finite()
                && transform.rotation.x.is_finite()
                && transform.rotation.y.is_finite()
                && transform.rotation.z.is_finite()
                && transform.rotation.w.is_finite();
            if !finite {
                return Err(CharacterError::NonFinite(joint));
            }
        }
        Ok(())
    }

    /// Forward kinematics: compose local transforms into world transforms.
    pub fn forward_kinematics(
        &self,
        local: &[DTransform; JOINT_COUNT],
    ) -> [DTransform; JOINT_COUNT] {
        let mut world = [DTransform::identity(); JOINT_COUNT];
        for joint in Joint::ALL {
            let index = joint.index();
            world[index] = match joint.parent() {
                Some(parent) => world[parent.index()].then(local[index]),
                None => local[index],
            };
        }
        world
    }

    /// World transforms of the rest pose.
    pub fn rest_world(&self) -> [DTransform; JOINT_COUNT] {
        self.forward_kinematics(&self.rest)
    }

    /// Rest world position of each joint.
    pub fn rest_positions(&self) -> [DVec3; JOINT_COUNT] {
        let world = self.rest_world();
        core::array::from_fn(|i| world[i].translation)
    }

    /// Height of the hips above the root in the rest pose.
    pub fn hip_height(&self) -> f64 {
        self.rest_world()[Joint::Hips.index()].translation.y
    }

    /// Length of the bone from `joint`'s parent to `joint` in the rest pose.
    pub fn bone_length(&self, joint: Joint) -> f64 {
        let Some(parent) = joint.parent() else {
            return 0.0;
        };
        let rest = self.rest_positions();
        (rest[joint.index()] - rest[parent.index()]).length()
    }
}

fn rest_offset(joint: Joint) -> DVec3 {
    match joint {
        Joint::Root => DVec3::new(0.0, 0.0, 0.0),
        Joint::Hips => DVec3::new(0.0, 0.95, 0.0),
        Joint::Spine => DVec3::new(0.0, 0.12, 0.0),
        Joint::Chest => DVec3::new(0.0, 0.16, 0.0),
        Joint::Neck => DVec3::new(0.0, 0.20, 0.0),
        Joint::Head => DVec3::new(0.0, 0.08, 0.0),
        Joint::LeftShoulder => DVec3::new(0.07, 0.15, 0.0),
        Joint::LeftUpperArm => DVec3::new(0.12, 0.0, 0.0),
        Joint::LeftForearm => DVec3::new(0.28, 0.0, 0.0),
        Joint::LeftHand => DVec3::new(0.25, 0.0, 0.0),
        Joint::RightShoulder => DVec3::new(-0.07, 0.15, 0.0),
        Joint::RightUpperArm => DVec3::new(-0.12, 0.0, 0.0),
        Joint::RightForearm => DVec3::new(-0.28, 0.0, 0.0),
        Joint::RightHand => DVec3::new(-0.25, 0.0, 0.0),
        Joint::LeftThigh => DVec3::new(0.09, -0.04, 0.0),
        Joint::LeftShin => DVec3::new(0.0, -0.44, 0.0),
        Joint::LeftFoot => DVec3::new(0.0, -0.43, 0.0),
        Joint::LeftToe => DVec3::new(0.0, -0.06, 0.14),
        Joint::RightThigh => DVec3::new(-0.09, -0.04, 0.0),
        Joint::RightShin => DVec3::new(0.0, -0.44, 0.0),
        Joint::RightFoot => DVec3::new(0.0, -0.43, 0.0),
        Joint::RightToe => DVec3::new(0.0, -0.06, 0.14),
    }
}

/// A full-body pose: one local transform per joint.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CharacterPose {
    /// Local transform of each joint, indexed by [`Joint::index`].
    pub local: [DTransform; JOINT_COUNT],
}

impl CharacterPose {
    /// The rig's rest pose.
    pub fn rest(rig: &CharacterRig) -> Self {
        Self { local: rig.rest }
    }

    /// Validate that every joint is finite.
    pub fn validate(&self) -> Result<(), CharacterError> {
        for joint in Joint::ALL {
            let transform = self.local[joint.index()];
            let finite = transform.translation.is_finite()
                && transform.scale.is_finite()
                && transform.rotation.x.is_finite()
                && transform.rotation.y.is_finite()
                && transform.rotation.z.is_finite()
                && transform.rotation.w.is_finite();
            if !finite {
                return Err(CharacterError::NonFinite(joint));
            }
        }
        Ok(())
    }

    /// World transforms for this pose.
    pub fn world(&self, rig: &CharacterRig) -> [DTransform; JOINT_COUNT] {
        rig.forward_kinematics(&self.local)
    }

    /// World position of one joint.
    pub fn joint_position(&self, rig: &CharacterRig, joint: Joint) -> DVec3 {
        let world = self.world(rig);
        world[joint.index()].translation
    }

    /// Local transform of one joint.
    pub fn joint(&self, joint: Joint) -> DTransform {
        self.local[joint.index()]
    }

    /// Mutable local transform of one joint.
    pub fn joint_mut(&mut self, joint: Joint) -> &mut DTransform {
        &mut self.local[joint.index()]
    }

    /// Root translation.
    pub fn root_translation(&self) -> DVec3 {
        self.local[Joint::Root.index()].translation
    }

    /// Translate the whole character by `delta`.
    pub fn translate_root(&mut self, delta: DVec3) {
        self.local[Joint::Root.index()].translation += delta;
    }
}

/// A pose reduced to world joint positions.
pub type JointPositions = [DVec3; JOINT_COUNT];

/// World joint positions of a pose.
pub fn joint_positions(
    rig: &CharacterRig,
    pose: &CharacterPose,
) -> JointPositions {
    let world = pose.world(rig);
    core::array::from_fn(|i| world[i].translation)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canonical_rig_has_twenty_two_joints_parents_first() {
        assert_eq!(Joint::ALL.len(), JOINT_COUNT);
        for (index, joint) in Joint::ALL.iter().enumerate() {
            assert_eq!(joint.index(), index);
            if let Some(parent) = joint.parent() {
                assert!(parent.index() < index);
            }
            assert_eq!(Joint::from_name(joint.name()), Some(*joint));
        }
        assert_eq!(Joint::Root.parent(), None);
    }

    #[test]
    fn rest_pose_has_expected_proportions() {
        let rig = CharacterRig::canonical();
        rig.validate().unwrap();
        let rest = rig.rest_positions();
        assert!((rig.hip_height() - 0.95).abs() < 1e-12);
        assert!((rest[Joint::Head.index()].y - 1.51).abs() < 1e-12);
        assert!((rest[Joint::LeftFoot.index()].y - 0.04).abs() < 1e-12);
        assert!((rest[Joint::LeftHand.index()].x - 0.72).abs() < 1e-12);
        assert!((rest[Joint::RightHand.index()].x + 0.72).abs() < 1e-12);
        assert!((rig.bone_length(Joint::LeftShin) - 0.44).abs() < 1e-12);
        assert!((rig.bone_length(Joint::LeftFoot) - 0.43).abs() < 1e-12);
        assert!((rig.bone_length(Joint::LeftForearm) - 0.28).abs() < 1e-12);
        assert!((rig.bone_length(Joint::LeftHand) - 0.25).abs() < 1e-12);
    }

    #[test]
    fn scaling_preserves_shape_and_rejects_bad_values() {
        let rig = CharacterRig::scaled(2.0).unwrap();
        assert!((rig.hip_height() - 1.9).abs() < 1e-12);
        assert!((rig.bone_length(Joint::LeftShin) - 0.88).abs() < 1e-12);
        assert!(CharacterRig::scaled(0.0).is_err());
        assert!(CharacterRig::scaled(-1.0).is_err());
        assert!(CharacterRig::scaled(f64::NAN).is_err());
    }

    #[test]
    fn joint_name_matching_handles_common_conventions() {
        let cases = [
            ("Hips", Joint::Hips),
            ("mixamorig:Hips", Joint::Hips),
            ("Bip01 Pelvis", Joint::Hips),
            ("mixamorig:LeftArm", Joint::LeftUpperArm),
            ("LeftForeArm", Joint::LeftForearm),
            ("upper_arm.L", Joint::LeftUpperArm),
            ("RightUpLeg", Joint::RightThigh),
            ("l_thigh", Joint::LeftThigh),
            ("RightToeBase", Joint::RightToe),
            ("left_hand", Joint::LeftHand),
            ("Spine1", Joint::Spine),
            ("Spine2", Joint::Chest),
            ("LeftCollar", Joint::LeftShoulder),
            ("LeftShin", Joint::LeftShin),
            ("RightFoot", Joint::RightFoot),
        ];
        for (name, expected) in cases {
            assert_eq!(Joint::from_name(name), Some(expected), "name {name}");
        }
        assert_eq!(Joint::from_name("Arm"), None);
        assert_eq!(Joint::from_name("tail"), None);
        assert_eq!(Joint::from_name(""), None);
    }

    #[test]
    fn forward_kinematics_composes_parent_transforms() {
        let rig = CharacterRig::canonical();
        let mut pose = CharacterPose::rest(&rig);
        pose.joint_mut(Joint::LeftUpperArm).rotation = DQuat::from_axis_angle(
            DVec3::new(0.0, 0.0, 1.0),
            core::f64::consts::FRAC_PI_2,
        );
        pose.translate_root(DVec3::new(0.5, 0.0, -1.0));
        let world = pose.world(&rig);
        let shoulder = world[Joint::LeftUpperArm.index()].translation;
        let hand = world[Joint::LeftHand.index()].translation;
        assert!((hand.x - shoulder.x).abs() < 1e-9);
        assert!((hand.y - (shoulder.y + 0.53)).abs() < 1e-9);
        assert!((world[Joint::Hips.index()].translation.x - 0.5).abs() < 1e-12);
        assert!((world[Joint::Hips.index()].translation.z + 1.0).abs() < 1e-12);
    }

    #[test]
    fn non_finite_poses_are_rejected() {
        let rig = CharacterRig::canonical();
        let mut pose = CharacterPose::rest(&rig);
        pose.joint_mut(Joint::Head).translation.x = f64::NAN;
        assert_eq!(
            pose.validate(),
            Err(CharacterError::NonFinite(Joint::Head))
        );
        let mut rig_bad = rig.clone();
        rig_bad.rest[Joint::Neck.index()].translation.y = f64::INFINITY;
        assert_eq!(
            rig_bad.validate(),
            Err(CharacterError::NonFinite(Joint::Neck))
        );
    }
}
