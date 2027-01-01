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

//! Character solving: two-bone IK, BVH retargeting, foot planting and a
//! monocular landmark solve.
//!
//! All solvers are pure functions of their inputs. Iterative parts use a
//! fixed iteration count or a closed-form solution so the same inputs always
//! produce the same pose.

use super::{
    CharacterError, CharacterPose, CharacterRig, JOINT_COUNT, Joint, Side,
    bvh::BvhClip,
};
use montrs_math::{DQuat, DTransform, DVec3};
use serde::{Deserialize, Serialize};

/// Result of a two-bone IK solve.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct TwoBoneSolution {
    /// Root joint position (hip or shoulder).
    pub root: DVec3,
    /// Solved middle joint position (knee or elbow).
    pub mid: DVec3,
    /// Solved end joint position (ankle or wrist); equals the target when the
    /// target is within reach.
    pub end: DVec3,
    /// `false` when the target had to be clamped to the reachable shell.
    pub reachable: bool,
}

/// Solve a two-bone chain so `end` reaches `target`, bending toward `pole`.
///
/// `pole` is a point the middle joint should bend toward (usually the
/// animated knee or elbow position). The end joint is clamped to the shell
/// `|upper - lower| ..= upper + lower`.
pub fn solve_two_bone(
    root: DVec3,
    target: DVec3,
    pole: DVec3,
    upper: f64,
    lower: f64,
) -> Result<TwoBoneSolution, CharacterError> {
    if !(upper.is_finite() && lower.is_finite() && upper > 0.0 && lower > 0.0) {
        return Err(CharacterError::Invalid(format!(
            "bone lengths must be positive and finite, got {upper} and {lower}"
        )));
    }
    if !root.is_finite() || !target.is_finite() || !pole.is_finite() {
        return Err(CharacterError::Invalid(
            "two-bone IK inputs must be finite".into(),
        ));
    }
    let to_target = target - root;
    let distance = to_target.length();
    let min_reach = (upper - lower).abs().max(1e-9);
    let max_reach = upper + lower;
    let clamped = distance.clamp(min_reach, max_reach);
    let direction = if distance > 1e-12 {
        to_target / distance
    } else {
        DVec3::new(0.0, -1.0, 0.0)
    };
    let end = root + direction * clamped;
    let reachable = (distance - clamped).abs() <= 1e-9;
    let along =
        (upper * upper - lower * lower + clamped * clamped) / (2.0 * clamped);
    let height = (upper * upper - along * along).max(0.0).sqrt();
    let mut bend = pole - root;
    bend -= direction * bend.dot(direction);
    let bend = bend
        .try_normalize()
        .unwrap_or_else(|| perpendicular(direction));
    let mid = root + direction * along + bend * height;
    Ok(TwoBoneSolution {
        root,
        mid,
        end,
        reachable,
    })
}

fn perpendicular(direction: DVec3) -> DVec3 {
    let reference = if direction.x.abs() < 0.9 {
        DVec3::new(1.0, 0.0, 0.0)
    } else {
        DVec3::new(0.0, 1.0, 0.0)
    };
    direction
        .cross(reference)
        .try_normalize()
        .unwrap_or(DVec3::new(0.0, 1.0, 0.0))
}

/// Retargeting settings.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RetargetConfig {
    /// Uniform scale applied to root motion. `None` derives the scale from the
    /// hip-height ratio between the clip and the target rig.
    pub scale: Option<f64>,
    /// Copy root translation from the clip; `false` keeps the target in place.
    pub root_motion: bool,
}

impl Default for RetargetConfig {
    fn default() -> Self {
        Self {
            scale: None,
            root_motion: true,
        }
    }
}

/// A retargeted animation clip.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RetargetedMotion {
    /// Seconds per frame.
    pub frame_time: f64,
    /// One pose per source frame.
    pub poses: Vec<CharacterPose>,
    /// Scale applied to root translation.
    pub scale: f64,
}

/// Retarget a BVH clip onto the canonical rig.
///
/// Joints are matched by name (see [`Joint::from_name`]); rotations copy
/// directly, translations use the rig's rest offsets, and the clip root
/// translation is scaled and applied to the rig root.
pub fn retarget(
    clip: &BvhClip,
    rig: &CharacterRig,
    config: &RetargetConfig,
) -> Result<RetargetedMotion, CharacterError> {
    clip.validate()?;
    rig.validate()?;
    let root_index = clip
        .joints
        .iter()
        .position(|joint| joint.parent.is_none())
        .ok_or_else(|| {
            CharacterError::InsufficientObservations(
                "clip has no root joint".into(),
            )
        })?;
    let root_joint = Joint::from_name(&clip.joints[root_index].name);
    let mut mapping: [Option<usize>; JOINT_COUNT] = [None; JOINT_COUNT];
    for (index, joint) in clip.joints.iter().enumerate() {
        if let Some(canonical) = Joint::from_name(&joint.name)
            && mapping[canonical.index()].is_none()
        {
            mapping[canonical.index()] = Some(index);
        }
    }
    let scale = match config.scale {
        Some(scale) => {
            if !(scale.is_finite() && scale > 0.0) {
                return Err(CharacterError::Invalid(format!(
                    "retarget scale must be positive and finite, got {scale}"
                )));
            }
            scale
        }
        None => {
            let source_hip_height = source_hip_height(clip, &mapping);
            if source_hip_height > 1e-6 {
                rig.hip_height() / source_hip_height
            } else {
                1.0
            }
        }
    };
    let root_rest = clip.joints[root_index].offset;
    let mut poses = Vec::with_capacity(clip.frames.len());
    for frame in 0..clip.frames.len() {
        let locals = clip.local_pose(frame)?;
        let mut pose = CharacterPose::rest(rig);
        for joint in Joint::ALL {
            let index = joint.index();
            pose.local[index].translation = rig.rest[index].translation;
            pose.local[index].scale = DVec3::splat(1.0);
            pose.local[index].rotation = match mapping[index] {
                Some(source) => locals[source].rotation,
                None => DQuat::identity(),
            };
        }
        if config.root_motion {
            let root_local = locals[root_index].translation;
            let translation = match root_joint {
                Some(Joint::Hips) => {
                    root_local * scale
                        - rig.rest[Joint::Hips.index()].translation
                }
                _ => {
                    (root_local - root_rest) * scale
                        + rig.rest[Joint::Root.index()].translation
                }
            };
            pose.local[Joint::Root.index()].translation = translation;
        }
        pose.validate()?;
        poses.push(pose);
    }
    Ok(RetargetedMotion {
        frame_time: clip.frame_time,
        poses,
        scale,
    })
}

fn source_hip_height(
    clip: &BvhClip,
    mapping: &[Option<usize>; JOINT_COUNT],
) -> f64 {
    if let Some(mut index) = mapping[Joint::Hips.index()] {
        let mut height = 0.0;
        loop {
            let joint = &clip.joints[index];
            height += joint.offset.y;
            match joint.parent {
                Some(parent) => index = parent,
                None => break,
            }
        }
        if height > 1e-6 {
            return height;
        }
    }
    if let Some(root) = clip.joints.iter().position(|j| j.parent.is_none())
        && let Some(row) = clip.frames.first()
    {
        let mut cursor = 0;
        for joint in clip.joints.iter().take(root) {
            cursor += joint.channels.len();
        }
        for (channel, value) in
            clip.joints[root].channels.iter().zip(&row[cursor..])
        {
            if matches!(channel, super::BvhChannel::YPosition) && *value > 1e-6
            {
                return *value;
            }
        }
    }
    0.0
}

/// Foot-planting settings.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FootPlantConfig {
    /// World height of the ground plane.
    pub ground_height: f64,
    /// Maximum foot height above the ground for a contact to start.
    pub contact_height: f64,
    /// Extra height above `contact_height` at which a contact releases.
    pub release_height: f64,
    /// Maximum horizontal speed (m/s) for a contact to start.
    pub contact_speed: f64,
}

impl Default for FootPlantConfig {
    fn default() -> Self {
        Self {
            ground_height: 0.0,
            contact_height: 0.06,
            release_height: 0.03,
            contact_speed: 1.5,
        }
    }
}

/// Per-frame contact state of one foot.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct FootContactState {
    /// `true` while the foot is planted.
    pub planted: bool,
    /// World position the foot is planted at (zero when not planted).
    pub position: DVec3,
}

/// Output of [`foot_plant`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FootPlantResult {
    /// Corrected poses, one per input frame.
    pub poses: Vec<CharacterPose>,
    /// Contact state per frame, indexed `[left, right]`.
    pub contacts: Vec<[FootContactState; 2]>,
}

/// Remove foot sliding by planting feet while they are in ground contact.
///
/// A foot enters contact when the animated foot is within `contact_height`
/// of the ground and moving slower than `contact_speed`; it releases when it
/// rises above `contact_height + release_height`. During contact the leg is
/// solved with two-bone IK to hold the contact position, keeping the foot's
/// world orientation.
pub fn foot_plant(
    rig: &CharacterRig,
    poses: &[CharacterPose],
    frame_time: f64,
    config: &FootPlantConfig,
) -> Result<FootPlantResult, CharacterError> {
    rig.validate()?;
    if !(frame_time.is_finite() && frame_time > 0.0) {
        return Err(CharacterError::Invalid(format!(
            "frame time must be positive and finite, got {frame_time}"
        )));
    }
    if !(config.ground_height.is_finite()
        && config.contact_height.is_finite()
        && config.release_height.is_finite()
        && config.contact_speed.is_finite())
    {
        return Err(CharacterError::Invalid(
            "foot plant configuration must be finite".into(),
        ));
    }
    if poses.is_empty() {
        return Ok(FootPlantResult {
            poses: Vec::new(),
            contacts: Vec::new(),
        });
    }
    for pose in poses {
        pose.validate()?;
    }
    let feet = [Joint::LeftFoot, Joint::RightFoot];
    let mut animated: Vec<[DVec3; 2]> = Vec::with_capacity(poses.len());
    for pose in poses {
        let world = pose.world(rig);
        animated.push([
            world[feet[0].index()].translation,
            world[feet[1].index()].translation,
        ]);
    }
    let mut planted: [Option<DVec3>; 2] = [None, None];
    let mut targets: Vec<[Option<DVec3>; 2]> = Vec::with_capacity(poses.len());
    for (frame, positions) in animated.iter().enumerate() {
        for (slot, position) in positions.iter().enumerate() {
            let lifted = position.y
                > config.ground_height
                    + config.contact_height
                    + config.release_height;
            match planted[slot] {
                None => {
                    let previous = if frame == 0 {
                        *position
                    } else {
                        animated[frame - 1][slot]
                    };
                    let speed = (*position - previous).length() / frame_time;
                    let low = position.y
                        <= config.ground_height + config.contact_height;
                    if low && speed <= config.contact_speed {
                        planted[slot] = Some(*position);
                    }
                }
                Some(_) => {
                    if lifted {
                        planted[slot] = None;
                    }
                }
            }
        }
        targets.push(planted);
    }
    let mut out_poses = Vec::with_capacity(poses.len());
    let mut contacts = Vec::with_capacity(poses.len());
    for (frame, pose) in poses.iter().enumerate() {
        let mut local = pose.local;
        let mut state = [FootContactState {
            planted: false,
            position: DVec3::zero(),
        }; 2];
        for (slot, side) in [Side::Left, Side::Right].into_iter().enumerate() {
            if let Some(target) = targets[frame][slot] {
                correct_foot(rig, &mut local, side, target)?;
                state[slot] = FootContactState {
                    planted: true,
                    position: target,
                };
            }
        }
        let corrected = CharacterPose { local };
        corrected.validate()?;
        out_poses.push(corrected);
        contacts.push(state);
    }
    Ok(FootPlantResult {
        poses: out_poses,
        contacts,
    })
}

fn correct_foot(
    rig: &CharacterRig,
    local: &mut [DTransform; JOINT_COUNT],
    side: Side,
    target: DVec3,
) -> Result<(), CharacterError> {
    let (thigh, shin, foot) = match side {
        Side::Left => (Joint::LeftThigh, Joint::LeftShin, Joint::LeftFoot),
        Side::Right => (Joint::RightThigh, Joint::RightShin, Joint::RightFoot),
    };
    let world = rig.forward_kinematics(local);
    let original_foot_rotation = world[foot.index()].rotation;
    let hip = world[thigh.index()].translation;
    let knee = world[shin.index()].translation;
    let upper = rig.bone_length(shin);
    let lower = rig.bone_length(foot);
    let solved = solve_two_bone(hip, target, knee, upper, lower)?;

    let current_upper = (knee - hip).try_normalize().ok_or_else(|| {
        CharacterError::Invalid("degenerate thigh segment".into())
    })?;
    let desired_upper =
        (solved.mid - hip).try_normalize().ok_or_else(|| {
            CharacterError::Invalid("degenerate IK upper segment".into())
        })?;
    let upper_delta = DQuat::from_rotation_arc(current_upper, desired_upper);
    let thigh_parent = world
        .get(thigh.index())
        .and_then(|_| thigh.parent())
        .map(|parent| world[parent.index()].rotation)
        .unwrap_or_else(DQuat::identity);
    let new_thigh_world = upper_delta
        .mul_quat(world[thigh.index()].rotation)
        .try_normalize()
        .unwrap_or_else(DQuat::identity);
    local[thigh.index()].rotation = thigh_parent
        .conjugate()
        .mul_quat(new_thigh_world)
        .try_normalize()
        .unwrap_or_else(DQuat::identity);

    let world = rig.forward_kinematics(local);
    let knee = world[shin.index()].translation;
    let ankle = world[foot.index()].translation;
    let current_lower = (ankle - knee).try_normalize().ok_or_else(|| {
        CharacterError::Invalid("degenerate shin segment".into())
    })?;
    let desired_lower =
        (solved.end - solved.mid).try_normalize().ok_or_else(|| {
            CharacterError::Invalid("degenerate IK lower segment".into())
        })?;
    let lower_delta = DQuat::from_rotation_arc(current_lower, desired_lower);
    let shin_parent = world[thigh.index()].rotation;
    let new_shin_world = lower_delta
        .mul_quat(world[shin.index()].rotation)
        .try_normalize()
        .unwrap_or_else(DQuat::identity);
    local[shin.index()].rotation = shin_parent
        .conjugate()
        .mul_quat(new_shin_world)
        .try_normalize()
        .unwrap_or_else(DQuat::identity);

    let world = rig.forward_kinematics(local);
    local[foot.index()].rotation = world[shin.index()]
        .rotation
        .conjugate()
        .mul_quat(original_foot_rotation)
        .try_normalize()
        .unwrap_or_else(DQuat::identity);
    Ok(())
}

/// Pinhole camera used by the monocular solve.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct MonocularCamera {
    /// Image width in pixels.
    pub width: u32,
    /// Image height in pixels.
    pub height: u32,
    /// Vertical field of view in degrees.
    pub fov_y_degrees: f64,
}

impl MonocularCamera {
    /// Focal length in pixels.
    pub fn focal_px(&self) -> Option<f64> {
        if self.width == 0
            || self.height == 0
            || !(self.fov_y_degrees.is_finite()
                && self.fov_y_degrees > 0.0
                && self.fov_y_degrees < 180.0)
        {
            return None;
        }
        let half = (self.fov_y_degrees * 0.5).to_radians();
        Some((self.height as f64 * 0.5) / half.tan())
    }

    /// Unit camera-space ray through normalised image coordinates `(u, v)`
    /// with `u` left to right and `v` top to bottom. The camera looks along
    /// `+Z` with `+Y` up.
    pub fn ray(&self, u: f64, v: f64) -> Option<DVec3> {
        if !u.is_finite() || !v.is_finite() {
            return None;
        }
        let focal = self.focal_px()?;
        let x = (u - 0.5) * self.width as f64 / focal;
        let y = (0.5 - v) * self.height as f64 / focal;
        DVec3::new(x, y, 1.0).try_normalize()
    }
}

/// One 2D landmark observation in normalised image coordinates.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Landmark {
    /// Joint this observation belongs to.
    pub joint: Joint,
    /// Horizontal position in `[0, 1]`, left to right.
    pub x: f64,
    /// Vertical position in `[0, 1]`, top to bottom.
    pub y: f64,
    /// Detector confidence in `[0, 1]`.
    pub confidence: f64,
}

/// Landmarks observed in one video frame.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct LandmarkFrame {
    /// Observations in this frame.
    pub landmarks: Vec<Landmark>,
}

/// Monocular capture-solve settings.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MonocularConfig {
    /// Assumed camera-space depth of the hips, in metres.
    pub root_depth: f64,
    /// Minimum confidence for an observation to be used.
    pub min_confidence: f64,
    /// Exponential smoothing factor in `[0, 1)` applied between frames;
    /// `0` disables smoothing.
    pub smoothing: f64,
}

impl Default for MonocularConfig {
    fn default() -> Self {
        Self {
            root_depth: 3.0,
            min_confidence: 0.3,
            smoothing: 0.0,
        }
    }
}

/// Output of [`solve_monocular`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MonocularResult {
    /// Solved poses, one per frame.
    pub poses: Vec<CharacterPose>,
    /// Camera-space depth assigned to the hips in each frame.
    pub root_depths: Vec<f64>,
}

/// Solve a monocular 2D landmark sequence into 3D poses.
///
/// The hips are placed at `config.root_depth` along their ray and every other
/// joint's depth is recovered by intersecting its ray with the sphere of
/// radius equal to its bone length around its already-placed parent. Joints
/// without a confident observation fall back to their rest offset from the
/// parent. Rotations are then derived by aligning each joint's rest child
/// direction with the solved bone direction.
pub fn solve_monocular(
    rig: &CharacterRig,
    camera: &MonocularCamera,
    frames: &[LandmarkFrame],
    config: &MonocularConfig,
) -> Result<MonocularResult, CharacterError> {
    rig.validate()?;
    if camera.focal_px().is_none() {
        return Err(CharacterError::Invalid("invalid monocular camera".into()));
    }
    if !(config.root_depth.is_finite() && config.root_depth > 0.0) {
        return Err(CharacterError::Invalid(format!(
            "root depth must be positive and finite, got {}",
            config.root_depth
        )));
    }
    if !(config.min_confidence.is_finite()
        && (0.0..=1.0).contains(&config.min_confidence))
    {
        return Err(CharacterError::Invalid(
            "min confidence must be in [0, 1]".into(),
        ));
    }
    if !(config.smoothing.is_finite() && (0.0..1.0).contains(&config.smoothing))
    {
        return Err(CharacterError::Invalid(
            "smoothing must be in [0, 1)".into(),
        ));
    }
    let rest = rig.rest_positions();
    let hip_height = rig.hip_height();
    let mut poses = Vec::with_capacity(frames.len());
    let mut root_depths = Vec::with_capacity(frames.len());
    let mut previous: Option<CharacterPose> = None;
    for (frame_index, frame) in frames.iter().enumerate() {
        let mut rays: [Option<DVec3>; JOINT_COUNT] = [None; JOINT_COUNT];
        for landmark in &frame.landmarks {
            if !(landmark.confidence.is_finite()
                && landmark.confidence >= config.min_confidence)
            {
                continue;
            }
            let ray = camera.ray(landmark.x, landmark.y).ok_or_else(|| {
                CharacterError::Invalid(format!(
                    "frame {frame_index}: non-finite landmark for {:?}",
                    landmark.joint
                ))
            })?;
            if rays[landmark.joint.index()].is_none() {
                rays[landmark.joint.index()] = Some(ray);
            }
        }
        let mut positions: [Option<DVec3>; JOINT_COUNT] = [None; JOINT_COUNT];
        let hips_index = Joint::Hips.index();
        let root_index = Joint::Root.index();
        let root_depth = if let Some(ray) = rays[hips_index] {
            positions[hips_index] = Some(ray * (config.root_depth / ray.z));
            config.root_depth
        } else if let Some(ray) = rays[root_index] {
            let root = ray * (config.root_depth / ray.z);
            positions[root_index] = Some(root);
            positions[hips_index] =
                Some(root + DVec3::new(0.0, hip_height, 0.0));
            config.root_depth
        } else {
            return Err(CharacterError::InsufficientObservations(format!(
                "frame {frame_index}: no hips or root landmark"
            )));
        };
        if positions[root_index].is_none() {
            let hips = positions[hips_index].unwrap_or(DVec3::zero());
            positions[root_index] =
                Some(hips - DVec3::new(0.0, hip_height, 0.0));
        }
        let mut local = rig.rest;
        let mut world_rotations = [DQuat::identity(); JOINT_COUNT];
        for joint in Joint::ALL {
            let index = joint.index();
            let parent = joint.parent();
            let parent_position = parent
                .and_then(|p| positions[p.index()])
                .unwrap_or_else(DVec3::zero);
            let parent_rotation = parent
                .map(|p| world_rotations[p.index()])
                .unwrap_or_else(DQuat::identity);
            let rest_delta = parent
                .map(|p| rest[index] - rest[p.index()])
                .unwrap_or_else(|| rest[index]);
            let bone = rest_delta.length();
            let rest_dir = rest_delta
                .try_normalize()
                .unwrap_or_else(|| DVec3::new(0.0, 1.0, 0.0));
            let predicted_dir = parent_rotation.rotate(rest_dir);
            let predicted_position = parent_position + predicted_dir * bone;
            let position = if let Some(existing) = positions[index] {
                existing
            } else if let Some(ray) = rays[index] {
                choose_on_ray(parent_position, predicted_dir, bone, ray)
                    .unwrap_or(predicted_position)
            } else {
                predicted_position
            };
            positions[index] = Some(position);
            let delta = position - parent_position;
            let actual_dir = delta.try_normalize().unwrap_or(predicted_dir);
            let world_rotation = if parent.is_none() || bone <= 1e-9 {
                parent_rotation
            } else {
                DQuat::from_rotation_arc(predicted_dir, actual_dir)
                    .mul_quat(parent_rotation)
                    .try_normalize()
                    .unwrap_or(parent_rotation)
            };
            world_rotations[index] = world_rotation;
            local[index].translation = if parent.is_none() {
                position
            } else if bone > 1e-9 {
                parent_rotation.conjugate().rotate(actual_dir * bone)
            } else {
                rest_delta
            };
            local[index].scale = DVec3::splat(1.0);
            local[index].rotation = parent_rotation
                .conjugate()
                .mul_quat(world_rotation)
                .try_normalize()
                .unwrap_or_else(DQuat::identity);
        }
        let mut pose = CharacterPose { local };
        if let Some(previous_pose) = &previous
            && config.smoothing > 0.0
        {
            let alpha = 1.0 - config.smoothing;
            for joint in Joint::ALL {
                let index = joint.index();
                let old = previous_pose.local[index];
                let new = pose.local[index];
                pose.local[index].translation =
                    old.translation.lerp(new.translation, alpha);
                pose.local[index].rotation = old
                    .rotation
                    .slerp(new.rotation, alpha)
                    .try_normalize()
                    .unwrap_or(new.rotation);
            }
        }
        pose.validate()?;
        previous = Some(pose.clone());
        poses.push(pose);
        root_depths.push(root_depth);
    }
    Ok(MonocularResult { poses, root_depths })
}

fn choose_on_ray(
    parent: DVec3,
    predicted_dir: DVec3,
    bone: f64,
    ray: DVec3,
) -> Option<DVec3> {
    let b = parent.dot(ray);
    let c = parent.length_squared() - bone * bone;
    let discriminant = b * b - c;
    if discriminant < 0.0 {
        let closest = ray * b.max(1e-6);
        let dir = (closest - parent).try_normalize().unwrap_or(predicted_dir);
        return Some(parent + dir * bone);
    }
    let root = discriminant.sqrt();
    let mut best: Option<(f64, DVec3)> = None;
    for t in [b - root, b + root] {
        if t <= 1e-6 {
            continue;
        }
        let point = ray * t;
        let dir = (point - parent).try_normalize().unwrap_or(predicted_dir);
        let alignment = dir.dot(predicted_dir);
        let replace = match &best {
            None => true,
            Some((score, _)) => alignment > *score,
        };
        if replace {
            best = Some((alignment, point));
        }
    }
    best.map(|(_, point)| point)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::character::bvh::BvhClip;

    fn assert_close(a: DVec3, b: DVec3, tolerance: f64, what: &str) {
        assert!(
            (a - b).length() < tolerance,
            "{what}: {a:?} vs {b:?} (distance {})",
            (a - b).length()
        );
    }

    #[test]
    fn two_bone_ik_reaches_and_clamps() {
        let root = DVec3::new(0.0, 1.0, 0.0);
        let target = DVec3::new(0.3, 0.3, 0.2);
        let pole = DVec3::new(0.0, 0.5, 0.5);
        let solution = solve_two_bone(root, target, pole, 0.44, 0.43).unwrap();
        assert!(solution.reachable);
        assert_close(solution.end, target, 1e-12, "end at target");
        assert!((solution.mid - root).length() - 0.44 < 1e-9);
        assert!((solution.end - solution.mid).length() - 0.43 < 1e-9);
        // Target beyond reach is clamped to the shell.
        let far = DVec3::new(0.0, 0.0, 10.0);
        let clamped = solve_two_bone(root, far, pole, 0.44, 0.43).unwrap();
        assert!(!clamped.reachable);
        assert!((clamped.end - root).length() - 0.87 < 1e-9);
        assert!(solve_two_bone(root, target, pole, 0.0, 0.43).is_err());
        assert!(
            solve_two_bone(
                root,
                DVec3::new(f64::NAN, 0.0, 0.0),
                pole,
                0.4,
                0.4
            )
            .is_err()
        );
    }

    #[test]
    fn retarget_preserves_rig_and_scales_root_motion() {
        let source_rig = CharacterRig::canonical();
        let mut pose = CharacterPose::rest(&source_rig);
        pose.translate_root(DVec3::new(0.1, 0.05, 0.0));
        pose.joint_mut(Joint::LeftUpperArm).rotation = DQuat::from_axis_angle(
            DVec3::new(0.0, 0.0, 1.0),
            core::f64::consts::FRAC_PI_2,
        );
        let clip = BvhClip::from_rig(
            &source_rig,
            &[pose.clone(), pose.clone()],
            1.0 / 30.0,
        )
        .unwrap();
        let target = CharacterRig::scaled(1.5).unwrap();
        let motion =
            retarget(&clip, &target, &RetargetConfig::default()).unwrap();
        assert_eq!(motion.poses.len(), 2);
        assert!((motion.scale - 1.5).abs() < 1e-9);
        let world = motion.poses[0].world(&target);
        let hips = world[Joint::Hips.index()].translation;
        // Root delta 0.1 m scaled by 1.5 sits on top of the 1.5x hip height.
        assert!((hips.x - 0.15).abs() < 1e-6);
        assert!((hips.y - (0.05 * 1.5 + 1.425)).abs() < 1e-6);
        let hand = world[Joint::LeftHand.index()].translation;
        let shoulder = world[Joint::LeftUpperArm.index()].translation;
        assert!((hand.x - shoulder.x).abs() < 1e-5);
        assert!(hand.y > shoulder.y);
        // Without root motion the character stays over the origin.
        let config = RetargetConfig {
            root_motion: false,
            ..RetargetConfig::default()
        };
        let still = retarget(&clip, &target, &config).unwrap();
        let hips =
            still.poses[0].world(&target)[Joint::Hips.index()].translation;
        assert_close(hips, DVec3::new(0.0, 1.425, 0.0), 1e-9, "static hips");
        // Explicit scale is validated.
        let bad = RetargetConfig {
            scale: Some(-1.0),
            ..RetargetConfig::default()
        };
        assert!(retarget(&clip, &target, &bad).is_err());
    }

    #[test]
    fn retarget_handles_hips_as_bvh_root() {
        let clip = BvhClip {
            joints: vec![
                crate::character::BvhJoint {
                    name: "Hips".into(),
                    parent: None,
                    offset: DVec3::zero(),
                    channels: vec![
                        crate::character::BvhChannel::XPosition,
                        crate::character::BvhChannel::YPosition,
                        crate::character::BvhChannel::ZPosition,
                        crate::character::BvhChannel::ZRotation,
                        crate::character::BvhChannel::XRotation,
                        crate::character::BvhChannel::YRotation,
                    ],
                    end_sites: Vec::new(),
                },
                crate::character::BvhJoint {
                    name: "Spine".into(),
                    parent: Some(0),
                    offset: DVec3::new(0.0, 12.0, 0.0),
                    channels: vec![
                        crate::character::BvhChannel::ZRotation,
                        crate::character::BvhChannel::XRotation,
                        crate::character::BvhChannel::YRotation,
                    ],
                    end_sites: Vec::new(),
                },
            ],
            frame_time: 1.0 / 30.0,
            frames: vec![
                vec![0.0, 95.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
                vec![0.0, 120.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
            ],
            channel_count: 9,
        };
        let rig = CharacterRig::canonical();
        let motion = retarget(&clip, &rig, &RetargetConfig::default()).unwrap();
        // 95 cm source hips vs 0.95 m rig -> scale 0.01.
        assert!((motion.scale - 0.01).abs() < 1e-9);
        let rest_hips =
            motion.poses[0].world(&rig)[Joint::Hips.index()].translation;
        assert_close(rest_hips, DVec3::new(0.0, 0.95, 0.0), 1e-9, "rest hips");
        let jump_hips =
            motion.poses[1].world(&rig)[Joint::Hips.index()].translation;
        assert_close(jump_hips, DVec3::new(0.0, 1.2, 0.0), 1e-9, "jump hips");
    }

    fn planted_test_pose(rig: &CharacterRig, slide: f64) -> CharacterPose {
        // Bend the left knee so the leg has slack, then slide the root
        // sideways while keeping the left foot low; foot planting should pin
        // the ankle.
        let mut pose = CharacterPose::rest(rig);
        pose.translate_root(DVec3::new(slide, -0.05, 0.0));
        pose.joint_mut(Joint::LeftThigh).rotation =
            DQuat::from_axis_angle(DVec3::new(1.0, 0.0, 0.0), 0.3);
        pose.joint_mut(Joint::LeftShin).rotation =
            DQuat::from_axis_angle(DVec3::new(1.0, 0.0, 0.0), -0.6);
        pose
    }

    #[test]
    fn foot_planting_pins_contact_and_releases_lifted_feet() {
        let rig = CharacterRig::canonical();
        let frames = 4;
        let dt = 1.0 / 30.0;
        let mut poses = Vec::new();
        for frame in 0..frames {
            let slide = frame as f64 * 0.01;
            let mut pose = planted_test_pose(&rig, slide);
            // Left foot stays on the ground; right foot lifts on frame 2.
            if frame >= 2 {
                pose.joint_mut(Joint::RightThigh).rotation =
                    DQuat::from_axis_angle(DVec3::new(1.0, 0.0, 0.0), 0.6);
            }
            poses.push(pose);
        }
        let result =
            foot_plant(&rig, &poses, dt, &FootPlantConfig::default()).unwrap();
        assert_eq!(result.poses.len(), frames);
        let first_left =
            result.poses[0].world(&rig)[Joint::LeftFoot.index()].translation;
        assert!(result.contacts[0][0].planted);
        for frame in 0..frames {
            assert!(result.contacts[frame][0].planted);
            let left = result.poses[frame].world(&rig)[Joint::LeftFoot.index()]
                .translation;
            assert_close(left, first_left, 1e-6, "left foot stays planted");
        }
        // Right foot is low and slow at the start, then lifts and releases.
        assert!(result.contacts[0][1].planted);
        assert!(!result.contacts[3][1].planted);
        // Rest pose with no motion keeps both feet planted where they started.
        let rest = vec![CharacterPose::rest(&rig); 2];
        let result =
            foot_plant(&rig, &rest, dt, &FootPlantConfig::default()).unwrap();
        for frame in 0..2 {
            assert!(result.contacts[frame][0].planted);
            assert!(result.contacts[frame][1].planted);
        }
        let ankle =
            result.poses[0].world(&rig)[Joint::LeftFoot.index()].translation;
        assert!((ankle.y - 0.04).abs() < 1e-9);
        // Invalid configuration is rejected.
        let bad = FootPlantConfig {
            ground_height: f64::NAN,
            ..FootPlantConfig::default()
        };
        assert!(foot_plant(&rig, &rest, dt, &bad).is_err());
        assert!(
            foot_plant(&rig, &rest, 0.0, &FootPlantConfig::default()).is_err()
        );
    }

    fn project(camera: &MonocularCamera, point: DVec3) -> (f64, f64) {
        let focal = camera.focal_px().unwrap();
        let u = 0.5 + point.x / point.z * focal / camera.width as f64;
        let v = 0.5 - point.y / point.z * focal / camera.height as f64;
        (u, v)
    }

    #[test]
    fn monocular_solve_recovers_observed_joints() {
        let rig = CharacterRig::canonical();
        let camera = MonocularCamera {
            width: 1280,
            height: 720,
            fov_y_degrees: 50.0,
        };
        // Build a walking-like pose and project every joint into the camera.
        let mut pose = CharacterPose::rest(&rig);
        pose.joint_mut(Joint::LeftUpperArm).rotation =
            DQuat::from_axis_angle(DVec3::new(0.0, 0.0, 1.0), -0.8);
        pose.joint_mut(Joint::RightUpperArm).rotation =
            DQuat::from_axis_angle(DVec3::new(0.0, 0.0, 1.0), 0.8);
        pose.joint_mut(Joint::LeftThigh).rotation =
            DQuat::from_axis_angle(DVec3::new(1.0, 0.0, 0.0), 0.4);
        pose.joint_mut(Joint::RightThigh).rotation =
            DQuat::from_axis_angle(DVec3::new(1.0, 0.0, 0.0), -0.3);
        pose.joint_mut(Joint::Spine).rotation =
            DQuat::from_axis_angle(DVec3::new(0.0, 1.0, 0.0), 0.2);
        pose.translate_root(DVec3::new(0.0, 0.0, 3.0));
        let world = pose.world(&rig);
        let mut landmarks = Vec::new();
        for joint in Joint::ALL {
            let position = world[joint.index()].translation;
            let (u, v) = project(&camera, position);
            landmarks.push(Landmark {
                joint,
                x: u,
                y: v,
                confidence: 0.95,
            });
        }
        let frame = LandmarkFrame { landmarks };
        let config = MonocularConfig {
            root_depth: 3.0,
            ..MonocularConfig::default()
        };
        let result = solve_monocular(
            &rig,
            &camera,
            std::slice::from_ref(&frame),
            &config,
        )
        .unwrap();
        assert_eq!(result.poses.len(), 1);
        assert!((result.root_depths[0] - 3.0).abs() < 1e-12);
        let solved = result.poses[0].world(&rig);
        // Depth along a single ray is ambiguous, so the solver cannot promise
        // the exact original 3D pose; it must reproject onto the landmarks
        // and preserve every bone length.
        let mut max_reprojection: f64 = 0.0;
        for joint in Joint::ALL {
            let recovered = solved[joint.index()].translation;
            assert!(recovered.z > 0.0, "{} behind camera", joint.name());
            let (u, v) = project(&camera, recovered);
            let observed =
                frame.landmarks.iter().find(|l| l.joint == joint).unwrap();
            max_reprojection = max_reprojection
                .max((u - observed.x).abs())
                .max((v - observed.y).abs());
            if let Some(parent) = joint.parent() {
                let length =
                    (recovered - solved[parent.index()].translation).length();
                assert!(
                    (length - rig.bone_length(joint)).abs() < 1e-6,
                    "bone length for {}: {length}",
                    joint.name()
                );
            }
        }
        assert!(
            max_reprojection < 0.01,
            "max reprojection error {max_reprojection}"
        );
        let hips = solved[Joint::Hips.index()].translation;
        assert!((hips.z - 3.0).abs() < 1e-9);
        assert_close(
            hips,
            world[Joint::Hips.index()].translation,
            1e-9,
            "hips",
        );
        // Low-confidence observations are ignored; the rest offset fills in.
        let mut sparse = frame.clone();
        for landmark in &mut sparse.landmarks {
            if landmark.joint == Joint::Head {
                landmark.confidence = 0.01;
            }
        }
        let solved_sparse =
            solve_monocular(&rig, &camera, &[sparse], &config).unwrap();
        assert!(solved_sparse.poses[0].validate().is_ok());
        // No hips/root observation is an error.
        let empty = LandmarkFrame {
            landmarks: vec![Landmark {
                joint: Joint::Head,
                x: 0.5,
                y: 0.5,
                confidence: 1.0,
            }],
        };
        assert!(matches!(
            solve_monocular(&rig, &camera, &[empty], &config),
            Err(CharacterError::InsufficientObservations(_))
        ));
        // Smoothing keeps frames finite and deterministic.
        let smooth = MonocularConfig {
            smoothing: 0.5,
            ..config.clone()
        };
        let a = solve_monocular(
            &rig,
            &camera,
            &[frame.clone(), frame.clone()],
            &smooth,
        )
        .unwrap();
        let b =
            solve_monocular(&rig, &camera, &[frame.clone(), frame], &smooth)
                .unwrap();
        assert_eq!(a, b);
        // Invalid camera/config are rejected.
        let bad_camera = MonocularCamera { width: 0, ..camera };
        assert!(solve_monocular(&rig, &bad_camera, &[], &config).is_err());
        assert!(
            solve_monocular(
                &rig,
                &camera,
                &[],
                &MonocularConfig {
                    smoothing: 1.0,
                    ..config
                }
            )
            .is_err()
        );
    }
}
