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

//! Biovision (BVH) motion-capture import and export.
//!
//! The parser accepts the standard ASCII hierarchy/motion layout, including
//! `End Site` blocks, position and rotation channels in any order, and both
//! `Frames:`/`Frame Time:` spellings. Rotations are stored in degrees in the
//! file and composed left to right in the order the channels are declared
//! (`Zrotation Xrotation Yrotation` means `Rz * Rx * Ry`).
//!
//! Position channels add to the joint's `OFFSET`, which matches the common
//! case where a root has `OFFSET 0 0 0` and absolute position channels.

use super::{CharacterPose, CharacterRig, JOINT_COUNT, Joint};
use montrs_math::{DQuat, DTransform, DVec3};
use serde::{Deserialize, Serialize};

/// One animated channel of a BVH joint.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum BvhChannel {
    /// Translation along X.
    XPosition,
    /// Translation along Y.
    YPosition,
    /// Translation along Z.
    ZPosition,
    /// Rotation about X, in degrees.
    XRotation,
    /// Rotation about Y, in degrees.
    YRotation,
    /// Rotation about Z, in degrees.
    ZRotation,
}

impl BvhChannel {
    /// Parse a channel name.
    pub fn parse(text: &str) -> Option<Self> {
        match text.to_ascii_lowercase().as_str() {
            "xposition" => Some(Self::XPosition),
            "yposition" => Some(Self::YPosition),
            "zposition" => Some(Self::ZPosition),
            "xrotation" => Some(Self::XRotation),
            "yrotation" => Some(Self::YRotation),
            "zrotation" => Some(Self::ZRotation),
            _ => None,
        }
    }

    /// Canonical channel name.
    pub const fn name(self) -> &'static str {
        match self {
            Self::XPosition => "Xposition",
            Self::YPosition => "Yposition",
            Self::ZPosition => "Zposition",
            Self::XRotation => "Xrotation",
            Self::YRotation => "Yrotation",
            Self::ZRotation => "Zrotation",
        }
    }
}

/// Errors from parsing or writing BVH data.
#[derive(Clone, Debug, PartialEq, thiserror::Error)]
pub enum BvhError {
    /// The input ended before a complete document was read.
    #[error("unexpected end of BVH input at line {0}")]
    UnexpectedEof(usize),
    /// A line could not be understood.
    #[error("line {line}: {message}")]
    Syntax {
        /// One-based line number.
        line: usize,
        /// What went wrong.
        message: String,
    },
    /// A required section was missing.
    #[error("missing {0} section")]
    MissingSection(&'static str),
    /// The hierarchy is not a single rooted tree in parent-first order.
    #[error("invalid BVH hierarchy: {0}")]
    InvalidHierarchy(String),
    /// A frame did not contain the expected number of values.
    #[error("frame {frame} has {found} values, expected {expected}")]
    FrameWidth {
        /// Frame index.
        frame: usize,
        /// Values found.
        found: usize,
        /// Values expected.
        expected: usize,
    },
    /// The frame time was not positive and finite.
    #[error("invalid frame time {0}")]
    InvalidFrameTime(f64),
    /// A sample time was not finite.
    #[error("invalid sample time {0}")]
    InvalidTime(f64),
    /// The clip contains no frames.
    #[error("clip has no frames")]
    NoFrames,
    /// A frame index was outside the clip.
    #[error("frame {frame} is out of range (clip has {count} frames)")]
    FrameOutOfRange {
        /// Requested frame.
        frame: usize,
        /// Number of frames in the clip.
        count: usize,
    },
    /// A value in the clip was non-finite.
    #[error("non-finite value at frame {frame}, channel {channel}")]
    NonFinite {
        /// Frame index.
        frame: usize,
        /// Channel index.
        channel: usize,
    },
}

/// One joint in a BVH hierarchy.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BvhJoint {
    /// Joint name as written in the file.
    pub name: String,
    /// Parent joint index, `None` for the root.
    pub parent: Option<usize>,
    /// Rest translation from the parent.
    pub offset: DVec3,
    /// Animated channels in declaration order.
    pub channels: Vec<BvhChannel>,
    /// `End Site` offsets terminating this joint.
    pub end_sites: Vec<DVec3>,
}

/// A parsed BVH clip: hierarchy, frame rate and raw channel values.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BvhClip {
    /// Joints in parent-first order.
    pub joints: Vec<BvhJoint>,
    /// Seconds per frame.
    pub frame_time: f64,
    /// One row per frame, values in channel order across joints.
    pub frames: Vec<Vec<f64>>,
    /// Total number of channels per frame.
    pub channel_count: usize,
}

impl BvhClip {
    /// Validate hierarchy, channels and frame widths.
    pub fn validate(&self) -> Result<(), BvhError> {
        if self.joints.is_empty() {
            return Err(BvhError::InvalidHierarchy("no joints".into()));
        }
        let mut roots = 0;
        let mut channels = 0;
        for (index, joint) in self.joints.iter().enumerate() {
            if !joint.offset.is_finite() {
                return Err(BvhError::InvalidHierarchy(format!(
                    "joint {} has a non-finite offset",
                    joint.name
                )));
            }
            for site in &joint.end_sites {
                if !site.is_finite() {
                    return Err(BvhError::InvalidHierarchy(format!(
                        "joint {} has a non-finite end site",
                        joint.name
                    )));
                }
            }
            match joint.parent {
                None => roots += 1,
                Some(parent) if parent < index => {}
                Some(parent) => {
                    return Err(BvhError::InvalidHierarchy(format!(
                        "joint {} references parent {parent} after itself",
                        joint.name
                    )));
                }
            }
            channels += joint.channels.len();
        }
        if roots != 1 {
            return Err(BvhError::InvalidHierarchy(format!(
                "expected exactly one root, found {roots}"
            )));
        }
        if channels != self.channel_count {
            return Err(BvhError::InvalidHierarchy(format!(
                "declared {channels} channels but channel_count is {}",
                self.channel_count
            )));
        }
        if !(self.frame_time.is_finite() && self.frame_time > 0.0) {
            return Err(BvhError::InvalidFrameTime(self.frame_time));
        }
        if self.frames.is_empty() {
            return Err(BvhError::NoFrames);
        }
        for (frame, row) in self.frames.iter().enumerate() {
            if row.len() != self.channel_count {
                return Err(BvhError::FrameWidth {
                    frame,
                    found: row.len(),
                    expected: self.channel_count,
                });
            }
            for (channel, value) in row.iter().enumerate() {
                if !value.is_finite() {
                    return Err(BvhError::NonFinite { frame, channel });
                }
            }
        }
        Ok(())
    }

    /// Number of frames in the clip.
    pub fn frame_count(&self) -> usize {
        self.frames.len()
    }

    /// Clip duration in seconds (`(frames - 1) * frame_time`).
    pub fn duration_seconds(&self) -> f64 {
        self.frames.len().saturating_sub(1) as f64 * self.frame_time
    }

    /// Index of the joint with the given name (exact or case-insensitive).
    pub fn joint_index(&self, name: &str) -> Option<usize> {
        self.joints
            .iter()
            .position(|joint| joint.name == name)
            .or_else(|| {
                self.joints
                    .iter()
                    .position(|joint| joint.name.eq_ignore_ascii_case(name))
            })
    }

    /// Build local transforms from one flat channel row.
    pub fn local_from_channels(&self, values: &[f64]) -> Vec<DTransform> {
        let mut locals = Vec::with_capacity(self.joints.len());
        let mut cursor = 0;
        for joint in &self.joints {
            let end = (cursor + joint.channels.len()).min(values.len());
            let slice = &values[cursor..end];
            cursor = end;
            let mut translation = joint.offset;
            let mut rotation = DQuat::identity();
            for (channel, value) in joint.channels.iter().zip(slice) {
                match channel {
                    BvhChannel::XPosition => translation.x += value,
                    BvhChannel::YPosition => translation.y += value,
                    BvhChannel::ZPosition => translation.z += value,
                    BvhChannel::XRotation => {
                        rotation = rotation.mul_quat(DQuat::from_axis_angle(
                            DVec3::new(1.0, 0.0, 0.0),
                            value.to_radians(),
                        ));
                    }
                    BvhChannel::YRotation => {
                        rotation = rotation.mul_quat(DQuat::from_axis_angle(
                            DVec3::new(0.0, 1.0, 0.0),
                            value.to_radians(),
                        ));
                    }
                    BvhChannel::ZRotation => {
                        rotation = rotation.mul_quat(DQuat::from_axis_angle(
                            DVec3::new(0.0, 0.0, 1.0),
                            value.to_radians(),
                        ));
                    }
                }
            }
            locals.push(DTransform {
                translation,
                rotation: rotation
                    .try_normalize()
                    .unwrap_or_else(DQuat::identity),
                scale: DVec3::splat(1.0),
            });
        }
        locals
    }

    /// Local transforms at an integer frame.
    pub fn local_pose(
        &self,
        frame: usize,
    ) -> Result<Vec<DTransform>, BvhError> {
        let row = self.frames.get(frame).ok_or(BvhError::FrameOutOfRange {
            frame,
            count: self.frames.len(),
        })?;
        Ok(self.local_from_channels(row))
    }

    /// Local transforms at a time in seconds, interpolating channels linearly
    /// and clamping to the clip range.
    pub fn sample_time(
        &self,
        seconds: f64,
    ) -> Result<Vec<DTransform>, BvhError> {
        if !seconds.is_finite() {
            return Err(BvhError::InvalidTime(seconds));
        }
        if self.frames.is_empty() {
            return Err(BvhError::NoFrames);
        }
        let clamped = seconds.clamp(0.0, self.duration_seconds());
        let position = clamped / self.frame_time;
        let base = position.floor() as usize;
        if base >= self.frames.len() - 1 {
            return self.local_pose(self.frames.len() - 1);
        }
        let alpha = position - base as f64;
        let a = &self.frames[base];
        let b = &self.frames[base + 1];
        let blended: Vec<f64> = a
            .iter()
            .zip(b.iter())
            .map(|(x, y)| x + (y - x) * alpha)
            .collect();
        Ok(self.local_from_channels(&blended))
    }

    /// Rest world positions implied by the offsets (parent-first accumulation).
    pub fn rest_world_positions(&self) -> Vec<DVec3> {
        let mut world = vec![DVec3::zero(); self.joints.len()];
        for (index, joint) in self.joints.iter().enumerate() {
            world[index] = match joint.parent {
                Some(parent) => world[parent] + joint.offset,
                None => joint.offset,
            };
        }
        world
    }

    /// Export a canonical rig animation as a BVH clip.
    pub fn from_rig(
        rig: &CharacterRig,
        poses: &[CharacterPose],
        frame_time: f64,
    ) -> Result<Self, BvhError> {
        if poses.is_empty() {
            return Err(BvhError::NoFrames);
        }
        if !(frame_time.is_finite() && frame_time > 0.0) {
            return Err(BvhError::InvalidFrameTime(frame_time));
        }
        let scale = rig.hip_height() / 0.95;
        let mut joints = Vec::with_capacity(JOINT_COUNT);
        for joint in Joint::ALL {
            let channels = if joint == Joint::Root {
                vec![
                    BvhChannel::XPosition,
                    BvhChannel::YPosition,
                    BvhChannel::ZPosition,
                    BvhChannel::ZRotation,
                    BvhChannel::XRotation,
                    BvhChannel::YRotation,
                ]
            } else {
                vec![
                    BvhChannel::ZRotation,
                    BvhChannel::XRotation,
                    BvhChannel::YRotation,
                ]
            };
            let end_sites = match joint {
                Joint::Head => vec![DVec3::new(0.0, 0.24 * scale, 0.0)],
                Joint::LeftHand => vec![DVec3::new(0.08 * scale, 0.0, 0.0)],
                Joint::RightHand => vec![DVec3::new(-0.08 * scale, 0.0, 0.0)],
                Joint::LeftToe | Joint::RightToe => {
                    vec![DVec3::new(0.0, 0.0, 0.06 * scale)]
                }
                _ => Vec::new(),
            };
            joints.push(BvhJoint {
                name: joint.name().to_string(),
                parent: joint.parent().map(Joint::index),
                offset: rig.rest[joint.index()].translation,
                channels,
                end_sites,
            });
        }
        let channel_count = joints.iter().map(|j| j.channels.len()).sum();
        let mut frames = Vec::with_capacity(poses.len());
        for pose in poses {
            let mut row = Vec::with_capacity(channel_count);
            for joint in Joint::ALL {
                let local = pose.local[joint.index()];
                if joint == Joint::Root {
                    row.push(local.translation.x);
                    row.push(local.translation.y);
                    row.push(local.translation.z);
                }
                let (z, x, y) = euler_zxy_degrees(local.rotation);
                row.push(z);
                row.push(x);
                row.push(y);
            }
            frames.push(row);
        }
        Ok(Self {
            joints,
            frame_time,
            frames,
            channel_count,
        })
    }
}

/// Extract `(z, x, y)` Euler angles in degrees for the `Rz * Rx * Ry`
/// convention used by the writer.
fn euler_zxy_degrees(rotation: DQuat) -> (f64, f64, f64) {
    let matrix = rotation.to_matrix3();
    let element = |row: usize, col: usize| matrix.cols[col].to_array()[row];
    let sx = element(2, 1).clamp(-1.0, 1.0);
    let x = sx.asin();
    if sx.abs() < 1.0 - 1e-9 {
        let y = (-element(2, 0)).atan2(element(2, 2));
        let z = (-element(0, 1)).atan2(element(1, 1));
        (z.to_degrees(), x.to_degrees(), y.to_degrees())
    } else {
        let z = element(1, 0).atan2(element(0, 0));
        (z.to_degrees(), x.to_degrees(), 0.0)
    }
}

struct Parser {
    tokens: Vec<(String, usize)>,
    position: usize,
}

impl Parser {
    fn new(input: &str) -> Self {
        let mut tokens = Vec::new();
        for (index, line) in input.lines().enumerate() {
            let line_number = index + 1;
            for raw in line.split_whitespace() {
                let mut current = String::new();
                for ch in raw.chars() {
                    if ch == '{' || ch == '}' {
                        if !current.is_empty() {
                            tokens.push((
                                core::mem::take(&mut current),
                                line_number,
                            ));
                        }
                        tokens.push((ch.to_string(), line_number));
                    } else {
                        current.push(ch);
                    }
                }
                if !current.is_empty() {
                    tokens.push((current, line_number));
                }
            }
        }
        Self {
            tokens,
            position: 0,
        }
    }

    fn next(&mut self) -> Result<(String, usize), BvhError> {
        match self.tokens.get(self.position) {
            Some(token) => {
                self.position += 1;
                Ok(token.clone())
            }
            None => {
                let line = self.tokens.last().map(|t| t.1).unwrap_or(1);
                Err(BvhError::UnexpectedEof(line))
            }
        }
    }

    fn peek(&self) -> Option<&str> {
        self.tokens.get(self.position).map(|t| t.0.as_str())
    }

    fn expect(&mut self, word: &str) -> Result<(), BvhError> {
        let (token, line) = self.next()?;
        if token.eq_ignore_ascii_case(word) {
            Ok(())
        } else {
            Err(BvhError::Syntax {
                line,
                message: format!("expected `{word}`, found `{token}`"),
            })
        }
    }

    fn number(&mut self) -> Result<f64, BvhError> {
        let (token, line) = self.next()?;
        match token.parse::<f64>() {
            Ok(value) if value.is_finite() => Ok(value),
            _ => Err(BvhError::Syntax {
                line,
                message: format!("expected a finite number, found `{token}`"),
            }),
        }
    }

    fn integer(&mut self) -> Result<usize, BvhError> {
        let (token, line) = self.next()?;
        token.parse::<usize>().map_err(|_| BvhError::Syntax {
            line,
            message: format!(
                "expected a non-negative integer, found `{token}`"
            ),
        })
    }

    fn offset(&mut self) -> Result<DVec3, BvhError> {
        let x = self.number()?;
        let y = self.number()?;
        let z = self.number()?;
        Ok(DVec3::new(x, y, z))
    }
}

fn parse_joint(
    parser: &mut Parser,
    joints: &mut Vec<BvhJoint>,
    parent: Option<usize>,
) -> Result<usize, BvhError> {
    let (name, _) = parser.next()?;
    parser.expect("{")?;
    let index = joints.len();
    joints.push(BvhJoint {
        name,
        parent,
        offset: DVec3::zero(),
        channels: Vec::new(),
        end_sites: Vec::new(),
    });
    loop {
        let (token, line) = parser.next()?;
        match token.as_str() {
            "OFFSET" => {
                let offset = parser.offset()?;
                joints[index].offset = offset;
            }
            "CHANNELS" => {
                let count = parser.integer()?;
                let mut channels = Vec::with_capacity(count);
                for _ in 0..count {
                    let (name, channel_line) = parser.next()?;
                    let channel =
                        BvhChannel::parse(&name).ok_or_else(|| {
                            BvhError::Syntax {
                                line: channel_line,
                                message: format!("unknown channel `{name}`"),
                            }
                        })?;
                    channels.push(channel);
                }
                joints[index].channels = channels;
            }
            "JOINT" => {
                parse_joint(parser, joints, Some(index))?;
            }
            "End" => {
                parser.expect("Site")?;
                parser.expect("{")?;
                parser.expect("OFFSET")?;
                let offset = parser.offset()?;
                parser.expect("}")?;
                joints[index].end_sites.push(offset);
            }
            "}" => break,
            other => {
                return Err(BvhError::Syntax {
                    line,
                    message: format!("unexpected token `{other}`"),
                });
            }
        }
    }
    Ok(index)
}

/// Parse a BVH document.
pub fn parse_bvh(input: &str) -> Result<BvhClip, BvhError> {
    let mut parser = Parser::new(input);
    if parser.peek().is_none() {
        return Err(BvhError::MissingSection("HIERARCHY"));
    }
    let first = parser.peek().map(str::to_string).unwrap_or_default();
    if !first.eq_ignore_ascii_case("HIERARCHY") {
        return Err(BvhError::MissingSection("HIERARCHY"));
    }
    parser.expect("HIERARCHY")?;
    parser.expect("ROOT")?;
    let mut joints = Vec::new();
    parse_joint(&mut parser, &mut joints, None)?;
    if let Some(next) = parser.peek()
        && next.eq_ignore_ascii_case("ROOT")
    {
        return Err(BvhError::InvalidHierarchy(
            "multiple ROOT joints are not supported".into(),
        ));
    }
    if parser.peek().is_none() {
        return Err(BvhError::MissingSection("MOTION"));
    }
    parser.expect("MOTION")?;

    let mut frames_count: Option<usize> = None;
    let mut frame_time: Option<f64> = None;
    while let Some(peek) = parser.peek().map(str::to_string) {
        if peek.eq_ignore_ascii_case("Frames:") {
            parser.next()?;
            frames_count = Some(parser.integer()?);
        } else if peek.eq_ignore_ascii_case("Frame") {
            parser.next()?;
            let (token, line) = parser.next()?;
            if token.eq_ignore_ascii_case("Time") {
                if parser.peek() == Some(":") {
                    parser.next()?;
                }
            } else if !token.eq_ignore_ascii_case("Time:") {
                return Err(BvhError::Syntax {
                    line,
                    message: format!("expected `Time:`, found `{token}`"),
                });
            }
            frame_time = Some(parser.number()?);
        } else {
            break;
        }
    }
    let frames_count =
        frames_count.ok_or(BvhError::MissingSection("Frames"))?;
    let frame_time =
        frame_time.ok_or(BvhError::MissingSection("Frame Time"))?;
    if !(frame_time.is_finite() && frame_time > 0.0) {
        return Err(BvhError::InvalidFrameTime(frame_time));
    }
    if frames_count == 0 {
        return Err(BvhError::NoFrames);
    }
    let channel_count: usize = joints.iter().map(|j| j.channels.len()).sum();
    let mut values = Vec::new();
    while parser.peek().is_some() {
        values.push(parser.number()?);
    }
    let expected = frames_count.saturating_mul(channel_count);
    if values.len() != expected {
        return Err(BvhError::FrameWidth {
            frame: values.len() / channel_count.max(1),
            found: values.len(),
            expected,
        });
    }
    let mut frames = Vec::with_capacity(frames_count);
    for frame in 0..frames_count {
        let start = frame * channel_count;
        frames.push(values[start..start + channel_count].to_vec());
    }
    let clip = BvhClip {
        joints,
        frame_time,
        frames,
        channel_count,
    };
    clip.validate()?;
    Ok(clip)
}

/// Write a clip as a BVH document.
pub fn write_bvh(clip: &BvhClip) -> Result<String, BvhError> {
    clip.validate()?;
    let mut children = vec![Vec::new(); clip.joints.len()];
    let mut root = None;
    for (index, joint) in clip.joints.iter().enumerate() {
        match joint.parent {
            Some(parent) => children[parent].push(index),
            None => root = Some(index),
        }
    }
    let root =
        root.ok_or_else(|| BvhError::InvalidHierarchy("no root".into()))?;
    let mut out = String::from("HIERARCHY\n");
    write_joint(&mut out, clip, &children, root, 0, true);
    out.push_str("MOTION\n");
    out.push_str(&format!("Frames: {}\n", clip.frames.len()));
    out.push_str(&format!("Frame Time: {:.6}\n", clip.frame_time));
    for frame in &clip.frames {
        for (index, value) in frame.iter().enumerate() {
            if index > 0 {
                out.push(' ');
            }
            out.push_str(&format!("{value:.6}"));
        }
        out.push('\n');
    }
    Ok(out)
}

fn write_joint(
    out: &mut String,
    clip: &BvhClip,
    children: &[Vec<usize>],
    index: usize,
    depth: usize,
    is_root: bool,
) {
    let indent = "  ".repeat(depth);
    let joint = &clip.joints[index];
    let keyword = if is_root { "ROOT" } else { "JOINT" };
    out.push_str(&format!("{indent}{keyword} {}\n{indent}{{\n", joint.name));
    out.push_str(&format!(
        "{indent}  OFFSET {:.6} {:.6} {:.6}\n",
        joint.offset.x, joint.offset.y, joint.offset.z
    ));
    if !joint.channels.is_empty() {
        out.push_str(&format!("{indent}  CHANNELS {}", joint.channels.len()));
        for channel in &joint.channels {
            out.push(' ');
            out.push_str(channel.name());
        }
        out.push('\n');
    }
    for &child in &children[index] {
        write_joint(out, clip, children, child, depth + 1, false);
    }
    for site in &joint.end_sites {
        out.push_str(&format!(
            "{indent}  End Site\n{indent}  {{\n{indent}    OFFSET {:.6} {:.6} \
             {:.6}\n{indent}  }}\n",
            site.x, site.y, site.z
        ));
    }
    out.push_str(&format!("{indent}}}\n"));
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "\
HIERARCHY
ROOT Hips
{
  OFFSET 0.0 0.0 0.0
  CHANNELS 6 Xposition Yposition Zposition Zrotation Xrotation Yrotation
  JOINT Spine
  {
    OFFSET 0.0 0.10 0.0
    CHANNELS 3 Zrotation Xrotation Yrotation
    End Site
    {
      OFFSET 0.0 0.10 0.0
    }
  }
}
MOTION
Frames: 2
Frame Time: 0.033333
0.0 1.0 0.0 0.0 0.0 0.0 0.0 0.0 0.0
0.0 1.0 0.5 90.0 0.0 0.0 10.0 20.0 30.0
";

    #[test]
    fn parses_hierarchy_channels_and_frames() {
        let clip = parse_bvh(SAMPLE).unwrap();
        assert_eq!(clip.joints.len(), 2);
        assert_eq!(clip.joints[0].name, "Hips");
        assert_eq!(clip.joints[1].name, "Spine");
        assert_eq!(clip.joints[1].parent, Some(0));
        assert_eq!(clip.joints[1].end_sites, vec![DVec3::new(0.0, 0.10, 0.0)]);
        assert_eq!(clip.channel_count, 9);
        assert_eq!(clip.frame_count(), 2);
        assert!((clip.frame_time - 0.033333).abs() < 1e-12);
        let locals = clip.local_pose(1).unwrap();
        assert_eq!(locals[0].translation, DVec3::new(0.0, 1.0, 0.5));
        let rotated = locals[0].rotation.rotate(DVec3::new(1.0, 0.0, 0.0));
        assert!((rotated.y - 1.0).abs() < 1e-9);
        assert_eq!(locals[1].translation, DVec3::new(0.0, 0.10, 0.0));
        assert!(clip.local_pose(2).is_err());
    }

    #[test]
    fn writer_round_trips_through_parser() {
        let clip = parse_bvh(SAMPLE).unwrap();
        let text = write_bvh(&clip).unwrap();
        let reparsed = parse_bvh(&text).unwrap();
        assert_eq!(reparsed.joints.len(), clip.joints.len());
        for (a, b) in reparsed.joints.iter().zip(clip.joints.iter()) {
            assert_eq!(a.name, b.name);
            assert_eq!(a.parent, b.parent);
            assert_eq!(a.channels, b.channels);
            assert!((a.offset - b.offset).length() < 1e-6);
            assert_eq!(a.end_sites.len(), b.end_sites.len());
        }
        assert_eq!(reparsed.frames.len(), clip.frames.len());
        for (a, b) in reparsed.frames.iter().zip(clip.frames.iter()) {
            for (x, y) in a.iter().zip(b.iter()) {
                assert!((x - y).abs() < 1e-5);
            }
        }
    }

    #[test]
    fn sample_time_interpolates_and_clamps() {
        let clip = parse_bvh(SAMPLE).unwrap();
        let mid = clip.sample_time(clip.frame_time / 2.0).unwrap();
        assert!((mid[0].translation.z - 0.25).abs() < 1e-9);
        let before = clip.sample_time(-1.0).unwrap();
        assert_eq!(before[0].translation.z, 0.0);
        let after = clip.sample_time(10.0).unwrap();
        assert_eq!(after[0].translation.z, 0.5);
        assert!(clip.sample_time(f64::NAN).is_err());
    }

    #[test]
    fn parser_reports_malformed_inputs() {
        assert!(matches!(
            parse_bvh(""),
            Err(BvhError::MissingSection("HIERARCHY"))
        ));
        assert!(matches!(
            parse_bvh(
                "HIERARCHY\nROOT Hips\n{\n OFFSET 0 0 0\n CHANNELS 3 \
                 Xrotation Yrotation Zrotation\n}\n"
            ),
            Err(BvhError::MissingSection("MOTION"))
        ));
        let bad_frame_time =
            SAMPLE.replace("Frame Time: 0.033333", "Frame Time: 0.0");
        assert!(matches!(
            parse_bvh(&bad_frame_time),
            Err(BvhError::InvalidFrameTime(_))
        ));
        let bad_width = SAMPLE
            .replace("0.0 1.0 0.5 90.0 0.0 0.0 10.0 20.0 30.0", "0.0 1.0 0.5");
        assert!(matches!(
            parse_bvh(&bad_width),
            Err(BvhError::FrameWidth { .. })
        ));
        let no_frames = SAMPLE.replace("Frames: 2", "Frames: 0");
        assert!(matches!(parse_bvh(&no_frames), Err(BvhError::NoFrames)));
    }

    #[test]
    fn rig_animation_exports_and_reimports() {
        let rig = CharacterRig::canonical();
        let mut pose = CharacterPose::rest(&rig);
        pose.joint_mut(Joint::LeftUpperArm).rotation =
            DQuat::from_axis_angle(DVec3::new(0.0, 0.0, 1.0), 0.5);
        pose.joint_mut(Joint::Spine).rotation =
            DQuat::from_axis_angle(DVec3::new(1.0, 0.0, 0.0), 0.2);
        pose.translate_root(DVec3::new(0.25, 0.0, -0.5));
        let clip =
            BvhClip::from_rig(&rig, &[pose.clone()], 1.0 / 30.0).unwrap();
        assert_eq!(clip.joints.len(), JOINT_COUNT);
        assert_eq!(clip.frame_count(), 1);
        let text = write_bvh(&clip).unwrap();
        let reparsed = parse_bvh(&text).unwrap();
        let locals = reparsed.local_pose(0).unwrap();
        let original_world = pose.world(&rig);
        let mut reparsed_pose = CharacterPose::rest(&rig);
        for joint in Joint::ALL {
            let local = locals[joint.index()];
            reparsed_pose.local[joint.index()].rotation = local.rotation;
            if joint == Joint::Root {
                reparsed_pose.local[joint.index()].translation =
                    local.translation;
            }
        }
        let world = reparsed_pose.world(&rig);
        for joint in Joint::ALL {
            let a = original_world[joint.index()].translation;
            let b = world[joint.index()].translation;
            assert!(
                (a - b).length() < 1e-4,
                "joint {:?} moved: {a:?} vs {b:?}",
                joint
            );
        }
    }
}
