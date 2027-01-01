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

//! Deterministic timeline: exact timebase, canvas, tracks, keyframes, easing,
//! beat grids, content-addressed takes and the reel that assembles them.
//!
//! Nothing in this module reads a wall clock or an unseeded random source.
//! Every value is a pure function of an exact [`Nanos`] timestamp and an
//! immutable document, so the same project resolves to the same frames on
//! every machine and in every process.
//!
//! The exact arithmetic comes from `montrs-math`: [`Nanos`] for time,
//! [`Rational`] and [`FrameRate`] for rates, [`Ease`] for curves.

pub mod beat;
pub mod frame;
pub mod keyframe;
pub mod reel;
pub mod take;

pub use beat::{BeatGrid, BeatGridError};
pub use frame::{Frame, Frame8, FrameError, MAX_FRAME_PIXELS};
pub use keyframe::{Keyframe, Spatial, Track, TrackError, Value};
use montrs_math::{FrameRate, Nanos, Rational};
pub use reel::{Reel, ReelError, ReelSegment, ReelSlot};
use serde::{Deserialize, Serialize};
pub use take::{
    Checkpoint, ContentHash, ContentHasher, Payload, PayloadError, Resumable,
    SolveError, SolveReport, Solver, Take, TakeError, TakeId, TakeKind,
};

/// Largest canvas edge, in pixels.
pub const MAX_CANVAS_EDGE: u32 = 16_384;

/// Errors from building or validating a canvas or timebase.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum CanvasError {
    /// A canvas dimension was zero.
    #[error("canvas dimensions must be non-zero, got {width}x{height}")]
    ZeroSize {
        /// Width in pixels.
        width: u32,
        /// Height in pixels.
        height: u32,
    },
    /// A canvas edge exceeded [`MAX_CANVAS_EDGE`].
    #[error("canvas {width}x{height} exceeds the {max} pixel edge limit")]
    TooLarge {
        /// Width in pixels.
        width: u32,
        /// Height in pixels.
        height: u32,
        /// The limit that was exceeded.
        max: u32,
    },
    /// The frame rate numerator was zero.
    #[error("frame rate must be greater than zero")]
    ZeroRate,
    /// The pixel aspect ratio numerator was zero.
    #[error("pixel aspect ratio must be greater than zero")]
    ZeroPixelAspect,
    /// The duration was zero.
    #[error("duration must be greater than zero")]
    ZeroDuration,
}

/// An exact frame timebase: a rational rate plus a total duration.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Timebase {
    /// Frames per second.
    pub rate: FrameRate,
    /// Total duration.
    pub duration: Nanos,
}

impl Timebase {
    /// Build and validate a timebase.
    pub fn new(rate: FrameRate, duration: Nanos) -> Result<Self, CanvasError> {
        let timebase = Self { rate, duration };
        timebase.validate()?;
        Ok(timebase)
    }

    /// Re-check the invariants.
    pub fn validate(&self) -> Result<(), CanvasError> {
        if self.rate.rate.num() == 0 {
            return Err(CanvasError::ZeroRate);
        }
        if self.duration.0 == 0 {
            return Err(CanvasError::ZeroDuration);
        }
        Ok(())
    }

    /// Number of whole frames inside the duration.
    pub fn frame_count(&self) -> u64 {
        self.rate.frame_index(self.duration)
    }

    /// Start time of a frame index.
    pub fn frame_time(&self, index: u64) -> Nanos {
        self.rate.frame_time(index)
    }

    /// Index of the frame containing `time`.
    pub fn frame_index(&self, time: Nanos) -> u64 {
        self.rate.frame_index(time)
    }

    /// Start time of frame `index` offset by a fraction of a frame.
    ///
    /// `sub` is clamped to `[0, 1)`; a non-finite `sub` is treated as zero.
    pub fn subframe_time(&self, index: u64, sub: f64) -> Nanos {
        let start = self.frame_time(index);
        let next = self.frame_time(index + 1);
        let span = next.0.saturating_sub(start.0) as f64;
        let frac = if sub.is_finite() {
            sub.clamp(0.0, 0.999_999)
        } else {
            0.0
        };
        Nanos(start.0.saturating_add((span * frac) as u64))
    }

    /// Nearest frame start to `time`; ties resolve to the earlier frame.
    pub fn snap(&self, time: Nanos) -> Nanos {
        let index = self.frame_index(time);
        let start = self.frame_time(index);
        let next = self.frame_time(index + 1);
        let span = next.0.saturating_sub(start.0);
        let within = time.0.saturating_sub(start.0);
        if within * 2 >= span { next } else { start }
    }

    /// `true` when `time` lies inside the timebase.
    pub fn contains(&self, time: Nanos) -> bool {
        time < self.duration
    }

    /// `(start, end)` of a run of frames, or `None` when it leaves the
    /// timebase.
    pub fn span(&self, first: u64, count: u64) -> Option<(Nanos, Nanos)> {
        if count == 0 {
            return None;
        }
        let end_index = first.checked_add(count)?;
        if end_index > self.frame_count() {
            return None;
        }
        Some((self.frame_time(first), self.frame_time(end_index)))
    }
}

/// The output format of a project: resolution, pixel aspect, rate and length.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct CanvasSpec {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// Pixel aspect ratio (width / height of one pixel).
    pub pixel_aspect: Rational,
    /// Frames per second.
    pub frame_rate: FrameRate,
    /// Total duration.
    pub duration: Nanos,
}

impl CanvasSpec {
    /// Build and validate a canvas.
    pub fn new(
        width: u32,
        height: u32,
        pixel_aspect: Rational,
        frame_rate: FrameRate,
        duration: Nanos,
    ) -> Result<Self, CanvasError> {
        let canvas = Self {
            width,
            height,
            pixel_aspect,
            frame_rate,
            duration,
        };
        canvas.validate()?;
        Ok(canvas)
    }

    /// A square-pixel canvas with the given size, rate and duration.
    pub fn square(
        width: u32,
        height: u32,
        frame_rate: FrameRate,
        duration: Nanos,
    ) -> Result<Self, CanvasError> {
        let pixel_aspect =
            Rational::new(1, 1).ok_or(CanvasError::ZeroPixelAspect)?;
        Self::new(width, height, pixel_aspect, frame_rate, duration)
    }

    /// Re-check the invariants.
    pub fn validate(&self) -> Result<(), CanvasError> {
        if self.width == 0 || self.height == 0 {
            return Err(CanvasError::ZeroSize {
                width: self.width,
                height: self.height,
            });
        }
        if self.width > MAX_CANVAS_EDGE || self.height > MAX_CANVAS_EDGE {
            return Err(CanvasError::TooLarge {
                width: self.width,
                height: self.height,
                max: MAX_CANVAS_EDGE,
            });
        }
        if self.pixel_aspect.num() == 0 {
            return Err(CanvasError::ZeroPixelAspect);
        }
        self.timebase().validate()
    }

    /// The exact timebase of this canvas.
    pub fn timebase(&self) -> Timebase {
        Timebase {
            rate: self.frame_rate,
            duration: self.duration,
        }
    }

    /// Number of whole frames in the canvas.
    pub fn frame_count(&self) -> u64 {
        self.timebase().frame_count()
    }

    /// Start time of a frame index.
    pub fn frame_time(&self, index: u64) -> Nanos {
        self.frame_rate.frame_time(index)
    }

    /// Index of the frame containing `time`.
    pub fn frame_index(&self, time: Nanos) -> u64 {
        self.frame_rate.frame_index(time)
    }

    /// Display aspect ratio (width / height) as `f64`.
    pub fn display_aspect(&self) -> f64 {
        self.width as f64 * self.pixel_aspect.num() as f64
            / (self.height as f64 * self.pixel_aspect.den() as f64)
    }

    /// `true` when pixels are square.
    pub fn is_square_pixel(&self) -> bool {
        self.pixel_aspect.num() == self.pixel_aspect.den()
    }

    /// Storage size in bytes of one 8-bit RGBA frame.
    pub fn frame_bytes(&self) -> u64 {
        u64::from(self.width) * u64::from(self.height) * 4
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn film() -> FrameRate {
        FrameRate::film()
    }

    #[test]
    fn canvas_validates_every_field() {
        let pa = Rational::new(1, 1).unwrap();
        let ok = CanvasSpec::new(1920, 1080, pa, film(), Nanos::from_secs(2));
        assert!(ok.is_ok());
        assert!(matches!(
            CanvasSpec::new(0, 1080, pa, film(), Nanos::from_secs(1)),
            Err(CanvasError::ZeroSize { .. })
        ));
        assert!(matches!(
            CanvasSpec::new(20_000, 10, pa, film(), Nanos::from_secs(1)),
            Err(CanvasError::TooLarge { .. })
        ));
        assert!(matches!(
            CanvasSpec::new(10, 10, pa, film(), Nanos::ZERO),
            Err(CanvasError::ZeroDuration)
        ));
        let zero_rate = FrameRate::new(0, 1).unwrap();
        assert!(matches!(
            CanvasSpec::new(10, 10, pa, zero_rate, Nanos::from_secs(1)),
            Err(CanvasError::ZeroRate)
        ));
        let zero_aspect = Rational::new(0, 1).unwrap();
        assert!(matches!(
            CanvasSpec::new(10, 10, zero_aspect, film(), Nanos::from_secs(1)),
            Err(CanvasError::ZeroPixelAspect)
        ));
    }

    #[test]
    fn frame_math_matches_the_rate() {
        let canvas =
            CanvasSpec::square(16, 16, film(), Nanos::from_secs(2)).unwrap();
        assert_eq!(canvas.frame_count(), 48);
        assert_eq!(canvas.frame_time(24), Nanos::from_secs(1));
        assert_eq!(canvas.frame_index(Nanos::from_secs(1)), 24);
        assert!(canvas.is_square_pixel());
        assert!((canvas.display_aspect() - 1.0).abs() < 1e-12);
        assert_eq!(canvas.frame_bytes(), 16 * 16 * 4);
    }

    #[test]
    fn display_aspect_accounts_for_pixel_aspect() {
        let pa = Rational::new(2, 1).unwrap();
        let canvas =
            CanvasSpec::new(720, 576, pa, film(), Nanos::from_secs(1)).unwrap();
        assert!(!canvas.is_square_pixel());
        assert!((canvas.display_aspect() - 2.5).abs() < 1e-12);
    }

    #[test]
    fn timebase_helpers() {
        let tb = Timebase::new(film(), Nanos::from_secs(1)).unwrap();
        assert_eq!(tb.frame_count(), 24);
        assert!(tb.contains(Nanos(999_999_999)));
        assert!(!tb.contains(Nanos::from_secs(1)));
        assert_eq!(tb.snap(Nanos(1_000_000)), Nanos::ZERO);
        assert_eq!(tb.snap(Nanos(40_000_000)), tb.frame_time(1));
        assert_eq!(tb.span(0, 24), Some((Nanos::ZERO, Nanos::from_secs(1))));
        assert_eq!(tb.span(0, 25), None);
        assert_eq!(tb.span(4, 0), None);
        assert_eq!(tb.span(u64::MAX, 1), None);
    }

    #[test]
    fn subframe_time_is_clamped() {
        let tb = Timebase::new(film(), Nanos::from_secs(1)).unwrap();
        let mid = tb.subframe_time(0, 0.5);
        assert!(mid.0 > 0 && mid.0 < tb.frame_time(1).0);
        assert_eq!(tb.subframe_time(0, -1.0), tb.frame_time(0));
        assert_eq!(tb.subframe_time(0, f64::NAN), tb.frame_time(0));
        assert!(tb.subframe_time(0, 5.0) < tb.frame_time(1));
    }

    #[test]
    fn timebase_rejects_degenerate_input() {
        assert!(matches!(
            Timebase::new(film(), Nanos::ZERO),
            Err(CanvasError::ZeroDuration)
        ));
        let zero_rate = FrameRate::new(0, 1).unwrap();
        assert!(matches!(
            Timebase::new(zero_rate, Nanos::from_secs(1)),
            Err(CanvasError::ZeroRate)
        ));
    }

    #[test]
    fn ntsc_frame_count_is_exact() {
        let canvas =
            CanvasSpec::square(8, 8, FrameRate::ntsc(), Nanos::from_secs(10))
                .unwrap();
        // 10 s at 30000/1001 fps is 299.7 frames; the floor is 299.
        assert_eq!(canvas.frame_count(), 299);
        for index in 0..canvas.frame_count() {
            assert_eq!(canvas.frame_index(canvas.frame_time(index)), index);
        }
    }
}
