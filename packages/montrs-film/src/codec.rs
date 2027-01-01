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

//! Pure-Rust codecs and containers: an uncompressed frame-sequence container
//! (`.mrsseq`), SMPTE timecode (drop-frame and non-drop-frame), colour-space
//! tags and deterministic frame hashing.
//!
//! No external codec crates are used and no video compression is performed:
//! frames are stored as raw RGBA8 or RGBA16 in little-endian byte order with
//! a per-frame hash and a trailing file checksum, so every operation is a
//! pure function of its input bytes.

use crate::timeline::{Frame, Frame8};
use montrs_math::FrameRate;
use serde::{Deserialize, Serialize};
use std::fmt;

/// Magic bytes at the start of an `.mrsseq` container.
pub const MRSSEQ_MAGIC: [u8; 4] = *b"MRSQ";
/// Current container version.
pub const MRSSEQ_VERSION: u16 = 1;

/// Errors from container encoding/decoding and timecode conversion.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum CodecError {
    /// The input did not start with the container magic.
    #[error("bad container magic")]
    BadMagic,
    /// The container version is not supported.
    #[error("unsupported container version {0}")]
    UnsupportedVersion(u16),
    /// The input ended before the declared structure was complete.
    #[error("truncated container at byte {offset}, needed {needed} more")]
    Truncated {
        /// Byte offset where reading stopped.
        offset: usize,
        /// Additional bytes that were required.
        needed: usize,
    },
    /// A trailing byte or checksum mismatch was detected.
    #[error("checksum mismatch at byte {offset}")]
    ChecksumMismatch {
        /// Byte offset of the failed checksum.
        offset: usize,
    },
    /// A dimension was zero.
    #[error("invalid frame dimensions {width}x{height}")]
    InvalidDimensions {
        /// Width in pixels.
        width: u32,
        /// Height in pixels.
        height: u32,
    },
    /// A frame did not match the header dimensions.
    #[error(
        "frame {index} is {width}x{height}, expected \
         {expected_width}x{expected_height}"
    )]
    DimensionMismatch {
        /// Frame index.
        index: usize,
        /// Actual width.
        width: u32,
        /// Actual height.
        height: u32,
        /// Expected width.
        expected_width: u32,
        /// Expected height.
        expected_height: u32,
    },
    /// The declared frame count did not match the supplied frames.
    #[error("declared {declared} frames but got {actual}")]
    FrameCountMismatch {
        /// Declared count.
        declared: u64,
        /// Actual count.
        actual: usize,
    },
    /// A colour-space tag byte was unknown.
    #[error("unknown colour-space tag {0}")]
    UnknownColorSpace(u8),
    /// A bit depth was not supported by the raw container (only 8 or 16).
    #[error("unsupported bit depth {0}")]
    UnsupportedBitDepth(u8),
    /// A pixel component was NaN or infinite.
    #[error("non-finite pixel at frame {frame}, component {component}")]
    NonFinitePixel {
        /// Frame index, or `u64::MAX` when not frame-specific.
        frame: u64,
        /// Component index inside the RGBA quad.
        component: usize,
    },
    /// A frame rate was zero or could not be represented.
    #[error("unsupported frame rate, nominal fps out of range")]
    UnsupportedRate,
    /// A timecode field was out of range or used a dropped frame number.
    #[error(
        "invalid timecode {hours:02}:{minutes:02}:{seconds:02}:{frames:02}"
    )]
    InvalidTimecode {
        /// Hours field.
        hours: u32,
        /// Minutes field.
        minutes: u32,
        /// Seconds field.
        seconds: u32,
        /// Frames field.
        frames: u32,
    },
    /// Extra trailing bytes followed the declared frames.
    #[error("unexpected trailing data at byte {0}")]
    TrailingData(usize),
}

/// Colour-space tag carried by a stream or frame metadata.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ColorSpace {
    /// Linear-light Rec.709 primaries, scene-referred.
    LinearRec709,
    /// sRGB with the sRGB transfer function.
    Srgb,
    /// Display-referred Rec.709 / BT.709.
    Rec709,
    /// Display-referred Rec.2020 / BT.2020.
    Rec2020,
    /// Display P3 primaries with the sRGB transfer function.
    DisplayP3,
    /// ACEScg (AP1 primaries, linear).
    AcesCg,
}

impl ColorSpace {
    /// Every colour space, in stable tag order.
    pub const ALL: [ColorSpace; 6] = [
        ColorSpace::LinearRec709,
        ColorSpace::Srgb,
        ColorSpace::Rec709,
        ColorSpace::Rec2020,
        ColorSpace::DisplayP3,
        ColorSpace::AcesCg,
    ];

    /// Stable wire tag.
    pub fn tag(self) -> u8 {
        match self {
            ColorSpace::LinearRec709 => 0,
            ColorSpace::Srgb => 1,
            ColorSpace::Rec709 => 2,
            ColorSpace::Rec2020 => 3,
            ColorSpace::DisplayP3 => 4,
            ColorSpace::AcesCg => 5,
        }
    }

    /// Parse a wire tag.
    pub fn from_tag(tag: u8) -> Option<Self> {
        match tag {
            0 => Some(ColorSpace::LinearRec709),
            1 => Some(ColorSpace::Srgb),
            2 => Some(ColorSpace::Rec709),
            3 => Some(ColorSpace::Rec2020),
            4 => Some(ColorSpace::DisplayP3),
            5 => Some(ColorSpace::AcesCg),
            _ => None,
        }
    }

    /// Human-readable name.
    pub fn name(self) -> &'static str {
        match self {
            ColorSpace::LinearRec709 => "linear-rec709",
            ColorSpace::Srgb => "srgb",
            ColorSpace::Rec709 => "rec709",
            ColorSpace::Rec2020 => "rec2020",
            ColorSpace::DisplayP3 => "display-p3",
            ColorSpace::AcesCg => "acescg",
        }
    }

    /// `true` for high-dynamic-range / wide-gamut targets.
    pub fn is_wide_gamut(self) -> bool {
        matches!(
            self,
            ColorSpace::Rec2020 | ColorSpace::DisplayP3 | ColorSpace::AcesCg
        )
    }
}

/// Supported raw component bit depth.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum BitDepth {
    /// 8 bits per component, unsigned normalized.
    Eight,
    /// 16 bits per component, unsigned little-endian normalized.
    Sixteen,
}

impl BitDepth {
    /// Bits per component.
    pub fn bits(self) -> u8 {
        match self {
            BitDepth::Eight => 8,
            BitDepth::Sixteen => 16,
        }
    }

    /// Parse a bit depth; only 8 and 16 are supported.
    pub fn from_bits(bits: u8) -> Option<Self> {
        match bits {
            8 => Some(BitDepth::Eight),
            16 => Some(BitDepth::Sixteen),
            _ => None,
        }
    }

    /// Bytes per component.
    pub fn bytes(self) -> usize {
        match self {
            BitDepth::Eight => 1,
            BitDepth::Sixteen => 2,
        }
    }
}

/// Header of a raw `.mrsseq` frame sequence.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct SequenceHeader {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// Colour-space tag.
    pub color_space: ColorSpace,
    /// Component bit depth.
    pub bit_depth: BitDepth,
    /// Playback frame rate.
    pub frame_rate: FrameRate,
    /// Number of frames.
    pub frame_count: u64,
}

impl SequenceHeader {
    /// Re-check the invariants.
    pub fn validate(&self) -> Result<(), CodecError> {
        if self.width == 0 || self.height == 0 {
            return Err(CodecError::InvalidDimensions {
                width: self.width,
                height: self.height,
            });
        }
        if self.frame_rate.rate.num() == 0 {
            return Err(CodecError::UnsupportedRate);
        }
        Ok(())
    }

    /// Bytes stored per frame.
    pub fn frame_bytes(&self) -> Option<usize> {
        let pixels = u64::from(self.width)
            .checked_mul(u64::from(self.height))?
            .checked_mul(4)?;
        let bytes = pixels.checked_mul(self.bit_depth.bytes() as u64)?;
        usize::try_from(bytes).ok()
    }
}

/// A decoded sequence: header, frames and per-frame hashes.
#[derive(Clone, Debug, PartialEq)]
pub struct DecodedSequence {
    /// Container header.
    pub header: SequenceHeader,
    /// Decoded frames in playback order.
    pub frames: Vec<Frame>,
    /// Hash of every decoded frame's canonical contents.
    pub frame_hashes: Vec<u64>,
}

fn fnv1a64(bytes: &[u8]) -> u64 {
    const OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
    const PRIME: u64 = 0x0000_0100_0000_01b3;
    let mut hash = OFFSET;
    for &byte in bytes {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(PRIME);
    }
    hash
}

fn canonical_f32_bits(value: f32) -> u32 {
    if value.is_nan() {
        0x7FC0_0000
    } else if value == 0.0 {
        0
    } else {
        value.to_bits()
    }
}

/// Deterministic FNV-1a hash of a floating-point frame's dimensions and pixels.
pub fn hash_frame(frame: &Frame) -> u64 {
    let mut bytes = Vec::with_capacity(8 + frame.data().len() * 4);
    bytes.extend_from_slice(&frame.width().to_le_bytes());
    bytes.extend_from_slice(&frame.height().to_le_bytes());
    for &value in frame.data() {
        bytes.extend_from_slice(&canonical_f32_bits(value).to_le_bytes());
    }
    fnv1a64(&bytes)
}

/// Deterministic FNV-1a hash of an 8-bit frame's dimensions and pixels.
pub fn hash_frame8(frame: &Frame8) -> u64 {
    let mut bytes = Vec::with_capacity(8 + frame.data().len());
    bytes.extend_from_slice(&frame.width().to_le_bytes());
    bytes.extend_from_slice(&frame.height().to_le_bytes());
    bytes.extend_from_slice(frame.data());
    fnv1a64(&bytes)
}

fn quantize8(value: f32) -> u8 {
    (value.clamp(0.0, 1.0) * 255.0).round() as u8
}

fn quantize16(value: f32) -> u16 {
    (value.clamp(0.0, 1.0) * 65_535.0).round() as u16
}

/// Encode frames into an uncompressed `.mrsseq` container.
///
/// Every frame is validated for finite components, matching dimensions and
/// quantization range. The output is a pure function of the inputs.
pub fn encode_sequence(
    header: &SequenceHeader,
    frames: &[Frame],
) -> Result<Vec<u8>, CodecError> {
    header.validate()?;
    if frames.len() as u64 != header.frame_count {
        return Err(CodecError::FrameCountMismatch {
            declared: header.frame_count,
            actual: frames.len(),
        });
    }
    let mut out = Vec::new();
    out.extend_from_slice(&MRSSEQ_MAGIC);
    out.extend_from_slice(&MRSSEQ_VERSION.to_le_bytes());
    out.extend_from_slice(&header.width.to_le_bytes());
    out.extend_from_slice(&header.height.to_le_bytes());
    out.push(header.color_space.tag());
    out.push(header.bit_depth.bits());
    let num = u32::try_from(header.frame_rate.rate.num())
        .map_err(|_| CodecError::UnsupportedRate)?;
    let den = u32::try_from(header.frame_rate.rate.den())
        .map_err(|_| CodecError::UnsupportedRate)?;
    out.extend_from_slice(&num.to_le_bytes());
    out.extend_from_slice(&den.to_le_bytes());
    out.extend_from_slice(&header.frame_count.to_le_bytes());

    for (index, frame) in frames.iter().enumerate() {
        if frame.width() != header.width || frame.height() != header.height {
            return Err(CodecError::DimensionMismatch {
                index,
                width: frame.width(),
                height: frame.height(),
                expected_width: header.width,
                expected_height: header.height,
            });
        }
        let mut payload = Vec::with_capacity(header.frame_bytes().unwrap_or(0));
        for (component, &value) in frame.data().iter().enumerate() {
            if !value.is_finite() {
                return Err(CodecError::NonFinitePixel {
                    frame: index as u64,
                    component: component % 4,
                });
            }
            match header.bit_depth {
                BitDepth::Eight => payload.push(quantize8(value)),
                BitDepth::Sixteen => {
                    payload.extend_from_slice(&quantize16(value).to_le_bytes())
                }
            }
        }
        let hash = fnv1a64(&payload);
        out.extend_from_slice(&hash.to_le_bytes());
        out.extend_from_slice(&(payload.len() as u64).to_le_bytes());
        out.extend_from_slice(&payload);
    }
    let checksum = fnv1a64(&out);
    out.extend_from_slice(&checksum.to_le_bytes());
    Ok(out)
}

struct Reader<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, count: usize) -> Result<&'a [u8], CodecError> {
        let end = self.pos.checked_add(count).ok_or(CodecError::Truncated {
            offset: self.pos,
            needed: count,
        })?;
        if end > self.bytes.len() {
            return Err(CodecError::Truncated {
                offset: self.pos,
                needed: count.saturating_sub(self.bytes.len() - self.pos),
            });
        }
        let slice = &self.bytes[self.pos..end];
        self.pos = end;
        Ok(slice)
    }

    fn u8(&mut self) -> Result<u8, CodecError> {
        Ok(self.take(1)?[0])
    }

    fn u16(&mut self) -> Result<u16, CodecError> {
        let b = self.take(2)?;
        Ok(u16::from_le_bytes([b[0], b[1]]))
    }

    fn u32(&mut self) -> Result<u32, CodecError> {
        let b = self.take(4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    fn u64(&mut self) -> Result<u64, CodecError> {
        let b = self.take(8)?;
        Ok(u64::from_le_bytes([
            b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7],
        ]))
    }
}

/// Decode an `.mrsseq` container, verifying the footer checksum, per-frame
/// hashes, dimensions and component ranges.
pub fn decode_sequence(bytes: &[u8]) -> Result<DecodedSequence, CodecError> {
    if bytes.len() < 8 {
        return Err(CodecError::Truncated {
            offset: 0,
            needed: 8usize.saturating_sub(bytes.len()),
        });
    }
    let body_len = bytes.len() - 8;
    let stored_checksum =
        u64::from_le_bytes(bytes[body_len..].try_into().unwrap_or([0; 8]));
    let computed_checksum = fnv1a64(&bytes[..body_len]);
    if stored_checksum != computed_checksum {
        return Err(CodecError::ChecksumMismatch { offset: body_len });
    }

    let mut reader = Reader {
        bytes: &bytes[..body_len],
        pos: 0,
    };
    let magic = reader.take(4)?;
    if magic != MRSSEQ_MAGIC {
        return Err(CodecError::BadMagic);
    }
    let version = reader.u16()?;
    if version != MRSSEQ_VERSION {
        return Err(CodecError::UnsupportedVersion(version));
    }
    let width = reader.u32()?;
    let height = reader.u32()?;
    let cs_tag = reader.u8()?;
    let color_space = ColorSpace::from_tag(cs_tag)
        .ok_or(CodecError::UnknownColorSpace(cs_tag))?;
    let bits = reader.u8()?;
    let bit_depth = BitDepth::from_bits(bits)
        .ok_or(CodecError::UnsupportedBitDepth(bits))?;
    let rate_num = reader.u32()?;
    let rate_den = reader.u32()?;
    let frame_rate = FrameRate::new(u64::from(rate_num), u64::from(rate_den))
        .ok_or(CodecError::UnsupportedRate)?;
    let frame_count = reader.u64()?;
    let header = SequenceHeader {
        width,
        height,
        color_space,
        bit_depth,
        frame_rate,
        frame_count,
    };
    header.validate()?;

    let mut frames = Vec::new();
    let mut frame_hashes = Vec::new();
    for _ in 0..frame_count {
        let stored_hash = reader.u64()?;
        let len = reader.u64()?;
        let len = usize::try_from(len).map_err(|_| CodecError::Truncated {
            offset: reader.pos,
            needed: usize::MAX,
        })?;
        let payload = reader.take(len)?;
        let expected_len = header
            .frame_bytes()
            .ok_or(CodecError::InvalidDimensions { width, height })?;
        if len != expected_len {
            return Err(CodecError::Truncated {
                offset: reader.pos,
                needed: expected_len.saturating_sub(len),
            });
        }
        let actual_hash = fnv1a64(payload);
        if actual_hash != stored_hash {
            return Err(CodecError::ChecksumMismatch {
                offset: reader.pos.saturating_sub(len),
            });
        }
        let component_bytes = bit_depth.bytes();
        let pixel_count = (width as usize) * (height as usize);
        let mut data = Vec::with_capacity(pixel_count * 4);
        for pixel in 0..pixel_count * 4 {
            let at = pixel * component_bytes;
            let value = match bit_depth {
                BitDepth::Eight => f32::from(payload[at]) / 255.0,
                BitDepth::Sixteen => {
                    let raw =
                        u16::from_le_bytes([payload[at], payload[at + 1]]);
                    f32::from(raw) / 65_535.0
                }
            };
            data.push(value);
        }
        let frame = Frame::from_vec(width, height, data)
            .map_err(|_| CodecError::InvalidDimensions { width, height })?;
        frames.push(frame);
        frame_hashes.push(actual_hash);
    }
    if reader.pos != reader.bytes.len() {
        return Err(CodecError::TrailingData(reader.pos));
    }
    Ok(DecodedSequence {
        header,
        frames,
        frame_hashes,
    })
}

/// SMPTE timecode: hours, minutes, seconds and frame number inside the second.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Timecode {
    /// Hours (`0..`).
    pub hours: u32,
    /// Minutes (`0..60`).
    pub minutes: u32,
    /// Seconds (`0..60`).
    pub seconds: u32,
    /// Frame number inside the second.
    pub frames: u32,
}

fn nominal_fps(rate: FrameRate) -> Result<u32, CodecError> {
    let num = rate.rate.num() as u128;
    let den = rate.rate.den() as u128;
    let fps = (num + den / 2) / den;
    if fps == 0 || fps > 1000 {
        return Err(CodecError::UnsupportedRate);
    }
    Ok(fps as u32)
}

fn drop_count(rate: FrameRate) -> u32 {
    let num = rate.rate.num();
    let den = rate.rate.den();
    if den == 1001 {
        if num == 30_000 {
            return 2;
        }
        if num == 60_000 {
            return 4;
        }
    }
    0
}

impl Timecode {
    /// Build a timecode after range-checking every field against `rate`.
    pub fn new(
        hours: u32,
        minutes: u32,
        seconds: u32,
        frames: u32,
        rate: FrameRate,
    ) -> Result<Self, CodecError> {
        let tc = Self {
            hours,
            minutes,
            seconds,
            frames,
        };
        tc.validate(rate)?;
        Ok(tc)
    }

    /// Re-check the fields for `rate`.
    pub fn validate(&self, rate: FrameRate) -> Result<(), CodecError> {
        let nominal = nominal_fps(rate)?;
        let drop = drop_count(rate);
        if self.minutes >= 60 || self.seconds >= 60 || self.frames >= nominal {
            return Err(CodecError::InvalidTimecode {
                hours: self.hours,
                minutes: self.minutes,
                seconds: self.seconds,
                frames: self.frames,
            });
        }
        if drop > 0
            && self.seconds == 0
            && !self.minutes.is_multiple_of(10)
            && self.frames < drop
        {
            return Err(CodecError::InvalidTimecode {
                hours: self.hours,
                minutes: self.minutes,
                seconds: self.seconds,
                frames: self.frames,
            });
        }
        Ok(())
    }

    /// Convert an absolute frame index to timecode at `rate`, applying
    /// SMPTE drop-frame numbering for 29.97 and 59.94 fps.
    pub fn from_frame(frame: u64, rate: FrameRate) -> Result<Self, CodecError> {
        let nominal = u64::from(nominal_fps(rate)?);
        let drop = u64::from(drop_count(rate));
        let adjusted = if drop > 0 {
            let frames_per_minute = nominal * 60 - drop;
            let frames_per_ten_minutes = nominal * 600 - drop * 9;
            let tens = frame / frames_per_ten_minutes;
            let within = frame % frames_per_ten_minutes;
            let base = frame
                .checked_add(drop * 9 * tens)
                .ok_or(CodecError::UnsupportedRate)?;
            if within > drop {
                base.checked_add(drop * ((within - drop) / frames_per_minute))
                    .ok_or(CodecError::UnsupportedRate)?
            } else {
                base
            }
        } else {
            frame
        };
        let frames = (adjusted % nominal) as u32;
        let total_seconds = adjusted / nominal;
        let seconds = (total_seconds % 60) as u32;
        let total_minutes = total_seconds / 60;
        let minutes = (total_minutes % 60) as u32;
        let hours = u32::try_from(total_minutes / 60)
            .map_err(|_| CodecError::UnsupportedRate)?;
        Ok(Self {
            hours,
            minutes,
            seconds,
            frames,
        })
    }

    /// Convert this timecode back to an absolute frame index at `rate`.
    pub fn to_frame(self, rate: FrameRate) -> Result<u64, CodecError> {
        self.validate(rate)?;
        let nominal = u64::from(nominal_fps(rate)?);
        let drop = u64::from(drop_count(rate));
        let base = u64::from(self.hours)
            .checked_mul(3600)
            .and_then(|v| v.checked_mul(nominal))
            .and_then(|v| v.checked_add(u64::from(self.minutes) * 60 * nominal))
            .and_then(|v| v.checked_add(u64::from(self.seconds) * nominal))
            .and_then(|v| v.checked_add(u64::from(self.frames)))
            .ok_or(CodecError::UnsupportedRate)?;
        if drop > 0 {
            let total_minutes =
                u64::from(self.hours) * 60 + u64::from(self.minutes);
            let dropped = drop * (total_minutes - total_minutes / 10);
            base.checked_sub(dropped)
                .ok_or(CodecError::InvalidTimecode {
                    hours: self.hours,
                    minutes: self.minutes,
                    seconds: self.seconds,
                    frames: self.frames,
                })
        } else {
            Ok(base)
        }
    }

    /// `true` when `rate` uses drop-frame numbering.
    pub fn is_drop_frame(rate: FrameRate) -> bool {
        drop_count(rate) > 0
    }

    /// Format with `:` separators, or `;` before the frame field for
    /// drop-frame rates.
    pub fn format_for(self, rate: FrameRate) -> String {
        let sep = if Self::is_drop_frame(rate) { ';' } else { ':' };
        format!(
            "{:02}:{:02}:{:02}{}{:02}",
            self.hours, self.minutes, self.seconds, sep, self.frames
        )
    }
}

impl fmt::Display for Timecode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{:02}:{:02}:{:02}:{:02}",
            self.hours, self.minutes, self.seconds, self.frames
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use montrs_math::Rgba;

    fn small_frame(width: u32, height: u32, value: f32) -> Frame {
        Frame::new(width, height, Rgba::new(value, value * 0.5, 0.25, 1.0))
            .unwrap()
    }

    #[test]
    fn sequence_roundtrip_is_exact_for_8bit() {
        let mut frame = small_frame(2, 2, 0.0);
        frame.set(0, 0, Rgba::new(1.0, 0.0, 0.5, 1.0)).unwrap();
        let header = SequenceHeader {
            width: 2,
            height: 2,
            color_space: ColorSpace::Srgb,
            bit_depth: BitDepth::Eight,
            frame_rate: FrameRate::film(),
            frame_count: 1,
        };
        let bytes = encode_sequence(&header, &[frame.clone()]).unwrap();
        let decoded = decode_sequence(&bytes).unwrap();
        assert_eq!(decoded.header, header);
        assert_eq!(decoded.frames.len(), 1);
        assert_eq!(decoded.frames[0].width(), 2);
        let top_left = decoded.frames[0].get(0, 0).unwrap();
        assert!((top_left.r - 1.0).abs() < 1e-6);
        assert!((top_left.g - 0.0).abs() < 1e-6);
        assert!((top_left.b - 0.5).abs() < 0.005);
        assert_eq!(decoded.frame_hashes.len(), 1);
        assert_eq!(
            decoded.frame_hashes[0],
            fnv1a64(
                &decoded.frames[0]
                    .data()
                    .iter()
                    .map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8)
                    .collect::<Vec<_>>()
            )
        );
    }

    #[test]
    fn sequence_roundtrip_16bit_preserves_precision() {
        let frame = small_frame(1, 1, 0.123_456);
        let header = SequenceHeader {
            width: 1,
            height: 1,
            color_space: ColorSpace::LinearRec709,
            bit_depth: BitDepth::Sixteen,
            frame_rate: FrameRate::ntsc(),
            frame_count: 1,
        };
        let decoded = decode_sequence(
            &encode_sequence(&header, std::slice::from_ref(&frame)).unwrap(),
        )
        .expect("decode");
        let pixel = decoded.frames[0].get(0, 0).unwrap();
        assert!((pixel.b - 0.25).abs() < 1e-4);
        assert!(
            (decoded.frames[0].get(0, 0).unwrap().r
                - frame.get(0, 0).unwrap().r)
                .abs()
                < 1e-4
        );
    }

    #[test]
    fn malformed_sequences_are_rejected() {
        let frame = small_frame(1, 1, 0.5);
        let header = SequenceHeader {
            width: 1,
            height: 1,
            color_space: ColorSpace::Srgb,
            bit_depth: BitDepth::Eight,
            frame_rate: FrameRate::film(),
            frame_count: 1,
        };
        let bytes = encode_sequence(&header, &[frame]).unwrap();
        let mut bad_magic = bytes.clone();
        bad_magic[0] = b'X';
        // Footer checksum check fires first because magic is inside the body.
        assert!(matches!(
            decode_sequence(&bad_magic),
            Err(CodecError::ChecksumMismatch { .. })
        ));
        let mut bad_body = bytes.clone();
        let last = bad_body.len() - 10;
        bad_body[last] ^= 0xFF;
        assert!(matches!(
            decode_sequence(&bad_body),
            Err(CodecError::ChecksumMismatch { .. })
        ));
        assert!(matches!(
            decode_sequence(&bytes[..bytes.len() - 3]),
            Err(CodecError::ChecksumMismatch { .. })
        ));
        let mut truncated = bytes.clone();
        truncated.truncate(bytes.len() - 12);
        assert!(decode_sequence(&truncated).is_err());
        assert!(matches!(
            decode_sequence(&[]),
            Err(CodecError::Truncated { .. })
        ));
        // Re-checksum a corrupted body so the structural validation is reached.
        let mut tampered = bytes.clone();
        tampered[4] = 9;
        let body_len = tampered.len() - 8;
        let fix = fnv1a64(&tampered[..body_len]);
        tampered[body_len..].copy_from_slice(&fix.to_le_bytes());
        assert_eq!(
            decode_sequence(&tampered),
            Err(CodecError::UnsupportedVersion(9))
        );
        let mut no_magic = bytes.clone();
        no_magic[0] = b'X';
        let fix = fnv1a64(&no_magic[..body_len]);
        no_magic[body_len..].copy_from_slice(&fix.to_le_bytes());
        assert_eq!(decode_sequence(&no_magic), Err(CodecError::BadMagic));
    }

    #[test]
    fn encoder_rejects_bad_inputs() {
        let frame = small_frame(2, 2, 0.5);
        let header = SequenceHeader {
            width: 2,
            height: 2,
            color_space: ColorSpace::Srgb,
            bit_depth: BitDepth::Eight,
            frame_rate: FrameRate::film(),
            frame_count: 2,
        };
        assert_eq!(
            encode_sequence(&header, std::slice::from_ref(&frame)),
            Err(CodecError::FrameCountMismatch {
                declared: 2,
                actual: 1
            })
        );
        let wrong = SequenceHeader {
            width: 3,
            frame_count: 1,
            ..header
        };
        assert!(matches!(
            encode_sequence(&wrong, std::slice::from_ref(&frame)),
            Err(CodecError::DimensionMismatch { index: 0, .. })
        ));
        let mut nan_frame = small_frame(2, 2, 0.5);
        nan_frame
            .set(0, 0, Rgba::new(f32::NAN, 0.0, 0.0, 1.0))
            .unwrap();
        let single = SequenceHeader {
            frame_count: 1,
            ..header
        };
        assert!(matches!(
            encode_sequence(&single, &[nan_frame]),
            Err(CodecError::NonFinitePixel { frame: 0, .. })
        ));
    }

    #[test]
    fn frame_hashes_are_deterministic_and_sensitive() {
        let a = small_frame(2, 2, 0.25);
        let b = small_frame(2, 2, 0.25);
        let c = small_frame(2, 2, 0.5);
        assert_eq!(hash_frame(&a), hash_frame(&b));
        assert_ne!(hash_frame(&a), hash_frame(&c));
        let mut neg_zero = small_frame(1, 1, 0.0);
        neg_zero.set(0, 0, Rgba::new(-0.0, 0.0, 0.0, 0.0)).unwrap();
        let mut pos_zero = small_frame(1, 1, 0.0);
        pos_zero.set(0, 0, Rgba::new(0.0, 0.0, 0.0, 0.0)).unwrap();
        assert_eq!(hash_frame(&neg_zero), hash_frame(&pos_zero));
        let f8 = Frame8::new(2, 2, [0, 1, 2, 255]).unwrap();
        assert_eq!(hash_frame8(&f8), hash_frame8(&f8.clone()));
    }

    #[test]
    fn color_space_tags_roundtrip() {
        for (index, space) in ColorSpace::ALL.iter().enumerate() {
            assert_eq!(space.tag(), index as u8);
            assert_eq!(ColorSpace::from_tag(space.tag()), Some(*space));
            assert!(!space.name().is_empty());
        }
        assert_eq!(ColorSpace::from_tag(99), None);
        assert!(ColorSpace::Rec2020.is_wide_gamut());
        assert!(!ColorSpace::Srgb.is_wide_gamut());
        assert_eq!(BitDepth::from_bits(8), Some(BitDepth::Eight));
        assert_eq!(BitDepth::from_bits(16), Some(BitDepth::Sixteen));
        assert_eq!(BitDepth::from_bits(10), None);
    }

    #[test]
    fn timecode_non_drop_roundtrip() {
        let rate = FrameRate::film();
        for frame in [0u64, 1, 23, 24, 25, 1000, 86_400] {
            let tc = Timecode::from_frame(frame, rate).unwrap();
            assert_eq!(tc.to_frame(rate).unwrap(), frame);
        }
        let tc = Timecode::from_frame(24 * 3600 + 24 * 5 + 7, rate).unwrap();
        assert_eq!((tc.hours, tc.minutes, tc.seconds, tc.frames), (1, 0, 5, 7));
        assert_eq!(tc.to_string(), "01:00:05:07");
        assert_eq!(tc.format_for(rate), "01:00:05:07");
        assert!(Timecode::new(0, 0, 0, 24, rate).is_err());
        assert!(Timecode::new(0, 60, 0, 0, rate).is_err());
    }

    #[test]
    fn timecode_drop_frame_boundaries() {
        let rate = FrameRate::ntsc();
        assert!(Timecode::is_drop_frame(rate));
        // The first minute boundary skips frames 00 and 01.
        let tc = Timecode::from_frame(1800, rate).unwrap();
        assert_eq!((tc.hours, tc.minutes, tc.seconds, tc.frames), (0, 1, 0, 2));
        assert_eq!(tc.to_frame(rate).unwrap(), 1800);
        assert_eq!(tc.format_for(rate), "00:01:00;02");
        // The tenth minute does not skip.
        let ten_min = Timecode::from_frame(17_982, rate).unwrap();
        assert_eq!(
            (
                ten_min.hours,
                ten_min.minutes,
                ten_min.seconds,
                ten_min.frames
            ),
            (0, 10, 0, 0)
        );
        assert_eq!(ten_min.to_frame(rate).unwrap(), 17_982);
        // One hour of 29.97 drop-frame is the canonical 107892 frames.
        let hour = Timecode::new(1, 0, 0, 0, rate).unwrap();
        assert_eq!(hour.to_frame(rate).unwrap(), 107_892);
        assert_eq!(Timecode::from_frame(107_892, rate).unwrap(), hour);
        // Dropped frame numbers are rejected on the way back.
        assert!(matches!(
            Timecode::new(0, 1, 0, 1, rate),
            Err(CodecError::InvalidTimecode { .. })
        ));
        // Every frame in a window round-trips.
        for frame in 0..4000u64 {
            let tc = Timecode::from_frame(frame, rate).unwrap();
            assert_eq!(tc.to_frame(rate).unwrap(), frame, "frame {frame}");
        }
        let rate60 = FrameRate::new(60_000, 1_001).unwrap();
        for frame in [0u64, 3600, 3601, 35_964, 215_784] {
            let tc = Timecode::from_frame(frame, rate60).unwrap();
            assert_eq!(tc.to_frame(rate60).unwrap(), frame);
        }
    }
}
