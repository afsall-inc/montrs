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

//! Planar audio buffers plus the shared decibel helpers.
//!
//! A buffer is a fixed sample rate plus one `f32` slice per channel, all of
//! equal length. Nothing here allocates per sample and nothing depends on
//! wall-clock time or unseeded randomness.

use crate::audio::error::AudioError;

/// Highest supported sample rate in hertz.
pub const MAX_SAMPLE_RATE: u32 = 384_000;

/// Highest supported channel count.
pub const MAX_CHANNELS: usize = 32;

/// Floor used when a linear value is converted to decibels.
///
/// Values at or below `1e-6` linear are reported as exactly this floor, so a
/// silent buffer always meters to the same number.
pub const SILENCE_DB: f64 = -120.0;

/// Convert a linear amplitude to dBFS, clamped to [`SILENCE_DB`].
pub fn linear_to_db(linear: f64) -> f64 {
    if linear <= 1e-6 {
        SILENCE_DB
    } else {
        20.0 * linear.log10()
    }
}

/// Convert a dBFS value to a linear amplitude.
///
/// Values at or below [`SILENCE_DB`] map to exact zero.
pub fn db_to_linear(db: f64) -> f64 {
    if db <= SILENCE_DB {
        0.0
    } else {
        10f64.powf(db / 20.0)
    }
}

fn validate_rate(sample_rate: u32) -> Result<(), AudioError> {
    if sample_rate == 0 || sample_rate > MAX_SAMPLE_RATE {
        return Err(AudioError::InvalidSampleRate(sample_rate));
    }
    Ok(())
}

/// A planar multi-channel audio buffer.
#[derive(Clone, Debug, PartialEq)]
pub struct AudioBuffer {
    sample_rate: u32,
    channels: Vec<Vec<f32>>,
}

impl AudioBuffer {
    /// Build a buffer from per-channel sample vectors.
    ///
    /// Every channel must have the same length and every sample must be
    /// finite.
    pub fn new(
        sample_rate: u32,
        channels: Vec<Vec<f32>>,
    ) -> Result<Self, AudioError> {
        validate_rate(sample_rate)?;
        if channels.is_empty() || channels.len() > MAX_CHANNELS {
            return Err(AudioError::InvalidChannelCount(channels.len()));
        }
        let frames = channels[0].len();
        for (index, channel) in channels.iter().enumerate() {
            if channel.len() != frames {
                return Err(AudioError::ShapeMismatch {
                    expected: format!("{frames} frames in every channel"),
                    got: format!(
                        "channel {index} has {} frames",
                        channel.len()
                    ),
                });
            }
        }
        if channels.iter().flatten().any(|v| !v.is_finite()) {
            return Err(AudioError::InvalidParameter(
                "buffer contains non-finite samples".to_string(),
            ));
        }
        Ok(Self {
            sample_rate,
            channels,
        })
    }

    /// Build a single channel buffer.
    pub fn mono(
        sample_rate: u32,
        samples: Vec<f32>,
    ) -> Result<Self, AudioError> {
        Self::new(sample_rate, vec![samples])
    }

    /// Build a two channel buffer.
    pub fn stereo(
        sample_rate: u32,
        left: Vec<f32>,
        right: Vec<f32>,
    ) -> Result<Self, AudioError> {
        Self::new(sample_rate, vec![left, right])
    }

    /// Allocate a silent buffer.
    pub fn silence(
        sample_rate: u32,
        channels: usize,
        frames: usize,
    ) -> Result<Self, AudioError> {
        validate_rate(sample_rate)?;
        if channels == 0 || channels > MAX_CHANNELS {
            return Err(AudioError::InvalidChannelCount(channels));
        }
        Ok(Self {
            sample_rate,
            channels: vec![vec![0.0; frames]; channels],
        })
    }

    /// Sample rate in hertz.
    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    /// Number of channels.
    pub fn channel_count(&self) -> usize {
        self.channels.len()
    }

    /// Number of frames (samples per channel).
    pub fn frames(&self) -> usize {
        self.channels.first().map_or(0, Vec::len)
    }

    /// Duration in seconds.
    pub fn duration_secs(&self) -> f64 {
        self.frames() as f64 / self.sample_rate as f64
    }

    /// All channels, in order.
    pub fn channels(&self) -> &[Vec<f32>] {
        &self.channels
    }

    /// One channel by index, or `None` when out of range.
    pub fn channel(&self, index: usize) -> Option<&[f32]> {
        self.channels.get(index).map(Vec::as_slice)
    }

    /// One channel by index for mutation, or `None` when out of range.
    pub fn channel_mut(&mut self, index: usize) -> Option<&mut [f32]> {
        self.channels.get_mut(index).map(Vec::as_mut)
    }

    /// Largest absolute sample value across every channel.
    pub fn peak(&self) -> f32 {
        self.channels
            .iter()
            .flatten()
            .fold(0.0_f32, |acc, v| acc.max(v.abs()))
    }

    /// Root mean square across every channel and frame.
    pub fn rms(&self) -> f32 {
        let total: usize = self.channels.iter().map(Vec::len).sum();
        if total == 0 {
            return 0.0;
        }
        let sum: f64 = self
            .channels
            .iter()
            .flatten()
            .map(|v| {
                let v = *v as f64;
                v * v
            })
            .sum();
        (sum / total as f64).sqrt() as f32
    }

    /// `true` when every sample is exactly zero.
    pub fn is_silent(&self) -> bool {
        self.channels.iter().flatten().all(|v| *v == 0.0)
    }

    /// Mean of all channels, frame by frame.
    pub fn mono_mixdown(&self) -> Vec<f32> {
        let frames = self.frames();
        let count = self.channels.len() as f32;
        let mut out = vec![0.0_f32; frames];
        for channel in &self.channels {
            for (slot, value) in out.iter_mut().zip(channel) {
                *slot += *value;
            }
        }
        if count > 0.0 {
            for slot in &mut out {
                *slot /= count;
            }
        }
        out
    }

    /// Interleave the channels into a single vector.
    pub fn to_interleaved(&self) -> Vec<f32> {
        let frames = self.frames();
        let count = self.channels.len();
        let mut out = Vec::with_capacity(frames * count);
        for frame in 0..frames {
            for channel in &self.channels {
                out.push(channel[frame]);
            }
        }
        out
    }

    /// Build a buffer from interleaved samples.
    pub fn from_interleaved(
        sample_rate: u32,
        channels: usize,
        data: &[f32],
    ) -> Result<Self, AudioError> {
        if channels == 0 || channels > MAX_CHANNELS {
            return Err(AudioError::InvalidChannelCount(channels));
        }
        if !data.len().is_multiple_of(channels) {
            return Err(AudioError::ShapeMismatch {
                expected: format!("a multiple of {channels} samples"),
                got: format!("{} samples", data.len()),
            });
        }
        let frames = data.len() / channels;
        let mut planes = vec![Vec::with_capacity(frames); channels];
        for (index, value) in data.iter().enumerate() {
            planes[index % channels].push(*value);
        }
        Self::new(sample_rate, planes)
    }

    /// Copy `frames` frames starting at `start`.
    pub fn slice(
        &self,
        start: usize,
        frames: usize,
    ) -> Result<Self, AudioError> {
        let end = start.checked_add(frames).ok_or_else(|| {
            AudioError::InvalidParameter("slice range overflow".to_string())
        })?;
        if end > self.frames() {
            return Err(AudioError::ShapeMismatch {
                expected: format!("slice end <= {}", self.frames()),
                got: format!("{end}"),
            });
        }
        let channels = self
            .channels
            .iter()
            .map(|c| c[start..end].to_vec())
            .collect();
        Self::new(self.sample_rate, channels)
    }

    /// Scale every sample by `gain`.
    pub fn apply_gain(&mut self, gain: f32) {
        for channel in &mut self.channels {
            for sample in channel.iter_mut() {
                *sample *= gain;
            }
        }
    }

    /// Add `other` (scaled by `gain`) into this buffer.
    ///
    /// The buffers must share a sample rate and channel count; only the
    /// overlapping frames are mixed, the rest of `other` is ignored.
    pub fn mix_from(
        &mut self,
        other: &AudioBuffer,
        gain: f32,
    ) -> Result<(), AudioError> {
        if other.sample_rate != self.sample_rate {
            return Err(AudioError::ShapeMismatch {
                expected: format!("{} Hz", self.sample_rate),
                got: format!("{} Hz", other.sample_rate),
            });
        }
        if other.channel_count() != self.channel_count() {
            return Err(AudioError::ShapeMismatch {
                expected: format!("{} channels", self.channel_count()),
                got: format!("{} channels", other.channel_count()),
            });
        }
        let frames = self.frames().min(other.frames());
        for (index, channel) in self.channels.iter_mut().enumerate() {
            if let Some(source) = other.channel(index) {
                for (slot, value) in channel.iter_mut().zip(source).take(frames)
                {
                    *slot += *value * gain;
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn db_helpers_round_trip() {
        assert_eq!(linear_to_db(0.0), SILENCE_DB);
        assert_eq!(db_to_linear(SILENCE_DB), 0.0);
        assert!((linear_to_db(1.0) - 0.0).abs() < 1e-12);
        let back = db_to_linear(-6.0);
        assert!((linear_to_db(back) + 6.0).abs() < 1e-9);
    }

    #[test]
    fn rejects_bad_shapes() {
        assert!(matches!(
            AudioBuffer::new(0, vec![vec![0.0]]),
            Err(AudioError::InvalidSampleRate(0))
        ));
        assert!(matches!(
            AudioBuffer::new(48_000, vec![]),
            Err(AudioError::InvalidChannelCount(0))
        ));
        assert!(matches!(
            AudioBuffer::new(48_000, vec![vec![0.0], vec![0.0, 1.0]]),
            Err(AudioError::ShapeMismatch { .. })
        ));
        assert!(AudioBuffer::mono(48_000, vec![f32::NAN]).is_err());
    }

    #[test]
    fn interleave_round_trip() {
        let buffer = AudioBuffer::stereo(
            48_000,
            vec![1.0, 2.0, 3.0],
            vec![-1.0, -2.0, -3.0],
        )
        .expect("valid");
        let interleaved = buffer.to_interleaved();
        assert_eq!(interleaved, vec![1.0, -1.0, 2.0, -2.0, 3.0, -3.0]);
        let back = AudioBuffer::from_interleaved(48_000, 2, &interleaved)
            .expect("valid");
        assert_eq!(back, buffer);
    }

    #[test]
    fn metrics_and_mixdown() {
        let buffer =
            AudioBuffer::stereo(8_000, vec![1.0, -1.0], vec![0.0, 0.0])
                .expect("valid");
        assert_eq!(buffer.peak(), 1.0);
        assert!((buffer.rms() - 0.707_106_77).abs() < 1e-6);
        assert_eq!(buffer.mono_mixdown(), vec![0.5, -0.5]);
        assert!(!buffer.is_silent());
        assert!(
            AudioBuffer::silence(8_000, 2, 4)
                .expect("valid")
                .is_silent()
        );
    }

    #[test]
    fn slice_and_mix() {
        let mut buffer =
            AudioBuffer::mono(8_000, vec![1.0, 2.0, 3.0, 4.0]).expect("valid");
        let part = buffer.slice(1, 2).expect("in range");
        assert_eq!(part.channel(0), Some(&[2.0, 3.0][..]));
        assert!(buffer.slice(3, 2).is_err());
        buffer.mix_from(&part, 2.0).expect("same shape");
        assert_eq!(buffer.channel(0), Some(&[5.0, 8.0, 3.0, 4.0][..]));
        let other = AudioBuffer::mono(16_000, vec![1.0]).expect("valid");
        assert!(buffer.mix_from(&other, 1.0).is_err());
    }
}
