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

//! The reel: takes placed into a frame-indexed sequence.
//!
//! A [`Reel`] owns an ordered list of takes and the segments that place them
//! on the canvas frame grid. Lookup is a binary search over segments sorted by
//! start frame, so resolving a frame is exact and independent of insertion
//! order.

use crate::timeline::{CanvasSpec, ContentHash, Take, TakeError, TakeId};
use serde::{Deserialize, Serialize};

/// Errors from building a [`Reel`].
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ReelError {
    /// The canvas failed validation.
    #[error("invalid canvas: {0}")]
    Canvas(String),
    /// A take failed validation.
    #[error("invalid take: {0}")]
    Take(#[from] TakeError),
    /// Two takes shared an id.
    #[error("take {0} is already in the reel")]
    DuplicateTake(TakeId),
    /// A take index was out of range.
    #[error("take index {0} is not in the reel")]
    UnknownTake(usize),
    /// A segment covered no frames.
    #[error("a segment must cover at least one frame")]
    ZeroFrames,
    /// A segment ran past the end of its take.
    #[error("segment needs {needed} frames but the take only has {available}")]
    PastTakeEnd {
        /// Frames requested.
        needed: u64,
        /// Frames the take holds.
        available: u64,
    },
    /// A segment ran past the end of the canvas.
    #[error(
        "segment ends at frame {end} but the canvas holds {available} frames"
    )]
    PastCanvasEnd {
        /// First frame past the segment.
        end: u64,
        /// Frames the canvas holds.
        available: u64,
    },
    /// Two segments covered the same frame.
    #[error(
        "segment starting at frame {start} overlaps a segment ending at frame \
         {end}"
    )]
    Overlap {
        /// Start of the new segment.
        start: u64,
        /// End of the existing segment.
        end: u64,
    },
}

/// One placement of a take on the canvas frame grid.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReelSegment {
    /// Index into [`Reel::takes`].
    pub take: usize,
    /// First canvas frame covered.
    pub start_frame: u64,
    /// Number of canvas frames covered.
    pub frame_count: u64,
}

impl ReelSegment {
    /// First frame past the segment.
    pub fn end_frame(&self) -> u64 {
        self.start_frame.saturating_add(self.frame_count)
    }

    /// `true` when `frame` lies inside the segment.
    pub fn contains(&self, frame: u64) -> bool {
        frame >= self.start_frame && frame < self.end_frame()
    }
}

/// Where a canvas frame comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReelSlot {
    /// Index into [`Reel::takes`].
    pub take: usize,
    /// Frame index inside that take.
    pub take_frame: u64,
    /// Index into [`Reel::segments`].
    pub segment: usize,
}

/// An ordered assembly of takes on a canvas.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reel {
    canvas: CanvasSpec,
    takes: Vec<Take>,
    segments: Vec<ReelSegment>,
}

impl Reel {
    /// An empty reel on `canvas`.
    pub fn new(canvas: CanvasSpec) -> Result<Self, ReelError> {
        canvas
            .validate()
            .map_err(|e| ReelError::Canvas(e.to_string()))?;
        Ok(Self {
            canvas,
            takes: Vec::new(),
            segments: Vec::new(),
        })
    }

    /// The canvas this reel fills.
    pub fn canvas(&self) -> CanvasSpec {
        self.canvas
    }

    /// The takes, in insertion order.
    pub fn takes(&self) -> &[Take] {
        &self.takes
    }

    /// The segments, sorted by start frame.
    pub fn segments(&self) -> &[ReelSegment] {
        &self.segments
    }

    /// Frames the canvas holds.
    pub fn frame_count(&self) -> u64 {
        self.canvas.frame_count()
    }

    /// Frames covered by at least one segment.
    pub fn filled_frames(&self) -> u64 {
        self.segments.iter().map(|s| s.frame_count).sum()
    }

    /// Add a take, returning its index.
    pub fn add_take(&mut self, take: Take) -> Result<usize, ReelError> {
        take.validate()?;
        if self.takes.iter().any(|t| t.id == take.id) {
            return Err(ReelError::DuplicateTake(take.id));
        }
        self.takes.push(take);
        Ok(self.takes.len() - 1)
    }

    /// Place `frame_count` frames of take `take`, starting at canvas frame
    /// `start_frame`.
    ///
    /// A segment always plays its take from the take's first frame, so the
    /// requested frame count must fit inside the take.
    pub fn place(
        &mut self,
        take: usize,
        start_frame: u64,
        frame_count: u64,
    ) -> Result<(), ReelError> {
        let available = self
            .takes
            .get(take)
            .ok_or(ReelError::UnknownTake(take))?
            .frame_count;
        if frame_count == 0 {
            return Err(ReelError::ZeroFrames);
        }
        if frame_count > available {
            return Err(ReelError::PastTakeEnd {
                needed: frame_count,
                available,
            });
        }
        let end = start_frame.checked_add(frame_count).ok_or(
            ReelError::PastCanvasEnd {
                end: u64::MAX,
                available: self.frame_count(),
            },
        )?;
        if end > self.frame_count() {
            return Err(ReelError::PastCanvasEnd {
                end,
                available: self.frame_count(),
            });
        }
        let segment = ReelSegment {
            take,
            start_frame,
            frame_count,
        };
        let index = self
            .segments
            .partition_point(|s| s.start_frame < start_frame);
        if let Some(next) = self.segments.get(index)
            && next.start_frame < end
        {
            return Err(ReelError::Overlap {
                start: start_frame,
                end: next.start_frame,
            });
        }
        if index > 0 {
            let prev = self.segments[index - 1];
            if prev.end_frame() > start_frame {
                return Err(ReelError::Overlap {
                    start: start_frame,
                    end: prev.end_frame(),
                });
            }
        }
        self.segments.insert(index, segment);
        Ok(())
    }

    /// Resolve a canvas frame to the take frame that supplies it.
    ///
    /// `None` when the frame is not covered by any segment.
    pub fn resolve(&self, frame: u64) -> Option<ReelSlot> {
        let index = self.segments.partition_point(|s| s.end_frame() <= frame);
        let segment = self.segments.get(index)?;
        if !segment.contains(frame) {
            return None;
        }
        Some(ReelSlot {
            take: segment.take,
            take_frame: frame - segment.start_frame,
            segment: index,
        })
    }

    /// Take frame for a canvas frame, or `None` when uncovered.
    pub fn take_frame(&self, frame: u64) -> Option<(usize, u64)> {
        self.resolve(frame).map(|slot| (slot.take, slot.take_frame))
    }

    /// Re-check every invariant of the reel.
    pub fn validate(&self) -> Result<(), ReelError> {
        self.canvas
            .validate()
            .map_err(|e| ReelError::Canvas(e.to_string()))?;
        for (index, take) in self.takes.iter().enumerate() {
            take.validate()?;
            if self.takes[..index].iter().any(|t| t.id == take.id) {
                return Err(ReelError::DuplicateTake(take.id));
            }
        }
        let mut previous_end = 0u64;
        for segment in &self.segments {
            let take = self
                .takes
                .get(segment.take)
                .ok_or(ReelError::UnknownTake(segment.take))?;
            if segment.frame_count == 0 {
                return Err(ReelError::ZeroFrames);
            }
            if segment.frame_count > take.frame_count {
                return Err(ReelError::PastTakeEnd {
                    needed: segment.frame_count,
                    available: take.frame_count,
                });
            }
            let end = segment.end_frame();
            if end > self.frame_count() {
                return Err(ReelError::PastCanvasEnd {
                    end,
                    available: self.frame_count(),
                });
            }
            if segment.start_frame < previous_end {
                return Err(ReelError::Overlap {
                    start: segment.start_frame,
                    end: previous_end,
                });
            }
            previous_end = end;
        }
        Ok(())
    }

    /// Content hash over the canvas, takes and segments.
    pub fn reel_hash(&self) -> ContentHash {
        let mut hasher = ContentHash::hasher();
        hasher.write_u32(self.canvas.width);
        hasher.write_u32(self.canvas.height);
        hasher.write_u64(self.canvas.pixel_aspect.num());
        hasher.write_u64(self.canvas.pixel_aspect.den());
        hasher.write_u64(self.canvas.frame_rate.rate.num());
        hasher.write_u64(self.canvas.frame_rate.rate.den());
        hasher.write_u64(self.canvas.duration.0);
        for take in &self.takes {
            hasher.write_u64(take.id.hash().as_u64());
        }
        for segment in &self.segments {
            hasher.write_u64(segment.take as u64);
            hasher.write_u64(segment.start_frame);
            hasher.write_u64(segment.frame_count);
        }
        hasher.finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::timeline::{FrameRate, Nanos, Payload, TakeKind};
    use montrs_math::Rational;

    fn canvas() -> CanvasSpec {
        CanvasSpec::new(
            4,
            4,
            Rational::new(1, 1).unwrap(),
            FrameRate::film(),
            Nanos::from_secs(1),
        )
        .unwrap()
    }

    fn take(label: &str, frames: u64) -> Take {
        let mut payload = Payload::new();
        payload.push_str(label);
        Take::new(label, TakeKind::Render, FrameRate::film(), frames, &payload)
            .unwrap()
    }

    #[test]
    fn empty_reel_resolves_nothing() {
        let reel = Reel::new(canvas()).unwrap();
        assert_eq!(reel.frame_count(), 24);
        assert_eq!(reel.filled_frames(), 0);
        assert_eq!(reel.resolve(0), None);
        assert_eq!(reel.take_frame(3), None);
        assert!(reel.validate().is_ok());
    }

    #[test]
    fn placement_and_resolution() {
        let mut reel = Reel::new(canvas()).unwrap();
        let a = reel.add_take(take("a", 10)).unwrap();
        let b = reel.add_take(take("b", 10)).unwrap();
        reel.place(a, 0, 10).unwrap();
        reel.place(b, 12, 8).unwrap();
        assert_eq!(reel.segments().len(), 2);
        assert_eq!(reel.filled_frames(), 18);
        assert_eq!(
            reel.resolve(0),
            Some(ReelSlot {
                take: a,
                take_frame: 0,
                segment: 0
            })
        );
        assert_eq!(reel.take_frame(9), Some((a, 9)));
        assert_eq!(reel.take_frame(10), None);
        assert_eq!(reel.take_frame(11), None);
        assert_eq!(reel.take_frame(12), Some((b, 0)));
        assert_eq!(reel.take_frame(19), Some((b, 7)));
        assert_eq!(reel.take_frame(20), None);
        assert!(reel.validate().is_ok());
    }

    #[test]
    fn placement_is_insertion_order_independent() {
        let mut forward = Reel::new(canvas()).unwrap();
        let a = forward.add_take(take("a", 6)).unwrap();
        let b = forward.add_take(take("b", 6)).unwrap();
        forward.place(a, 0, 6).unwrap();
        forward.place(b, 6, 6).unwrap();

        let mut backward = Reel::new(canvas()).unwrap();
        let a2 = backward.add_take(take("a", 6)).unwrap();
        let b2 = backward.add_take(take("b", 6)).unwrap();
        backward.place(b2, 6, 6).unwrap();
        backward.place(a2, 0, 6).unwrap();

        assert_eq!(forward.segments(), backward.segments());
        assert_eq!(forward.reel_hash(), backward.reel_hash());
    }

    #[test]
    fn rejects_bad_placements() {
        let mut reel = Reel::new(canvas()).unwrap();
        let a = reel.add_take(take("a", 10)).unwrap();
        assert_eq!(reel.place(7, 0, 1), Err(ReelError::UnknownTake(7)));
        assert_eq!(reel.place(a, 0, 0), Err(ReelError::ZeroFrames));
        assert!(matches!(
            reel.place(a, 0, 11),
            Err(ReelError::PastTakeEnd { .. })
        ));
        assert!(matches!(
            reel.place(a, 20, 6),
            Err(ReelError::PastCanvasEnd { .. })
        ));
        assert!(matches!(
            reel.place(a, u64::MAX, 2),
            Err(ReelError::PastCanvasEnd { .. })
        ));
        reel.place(a, 4, 4).unwrap();
        assert!(matches!(
            reel.place(a, 2, 4),
            Err(ReelError::Overlap { .. })
        ));
        assert!(matches!(
            reel.place(a, 6, 4),
            Err(ReelError::Overlap { .. })
        ));
        reel.place(a, 0, 4).unwrap();
        reel.place(a, 8, 2).unwrap();
        assert_eq!(reel.segments().len(), 3);
    }

    #[test]
    fn duplicate_takes_are_rejected() {
        let mut reel = Reel::new(canvas()).unwrap();
        reel.add_take(take("a", 4)).unwrap();
        assert!(matches!(
            reel.add_take(take("a", 4)),
            Err(ReelError::DuplicateTake(_))
        ));
    }

    #[test]
    fn hash_covers_canvas_and_layout() {
        let mut base = Reel::new(canvas()).unwrap();
        let a = base.add_take(take("a", 8)).unwrap();
        base.place(a, 0, 8).unwrap();
        let mut moved = base.clone();
        moved.segments[0].start_frame = 4;
        assert_ne!(base.reel_hash(), moved.reel_hash());

        let mut other_canvas = Reel::new(
            CanvasSpec::new(
                8,
                4,
                Rational::new(1, 1).unwrap(),
                FrameRate::film(),
                Nanos::from_secs(1),
            )
            .unwrap(),
        )
        .unwrap();
        let b = other_canvas.add_take(take("a", 8)).unwrap();
        other_canvas.place(b, 0, 8).unwrap();
        assert_ne!(base.reel_hash(), other_canvas.reel_hash());
        assert_eq!(base.reel_hash(), base.clone().reel_hash());
    }

    #[test]
    fn validate_catches_corrupted_reels() {
        let mut reel = Reel::new(canvas()).unwrap();
        let a = reel.add_take(take("a", 8)).unwrap();
        reel.place(a, 0, 8).unwrap();
        reel.segments[0].frame_count = 0;
        assert_eq!(reel.validate(), Err(ReelError::ZeroFrames));
        reel.segments[0].frame_count = 8;
        reel.segments[0].start_frame = 30;
        assert!(matches!(
            reel.validate(),
            Err(ReelError::PastCanvasEnd { .. })
        ));
        reel.segments[0].start_frame = 0;
        reel.segments[0].take = 9;
        assert_eq!(reel.validate(), Err(ReelError::UnknownTake(9)));
    }

    #[test]
    fn invalid_canvas_is_rejected() {
        let bad = CanvasSpec {
            width: 0,
            height: 4,
            pixel_aspect: Rational::new(1, 1).unwrap(),
            frame_rate: FrameRate::film(),
            duration: Nanos::from_secs(1),
        };
        assert!(matches!(Reel::new(bad), Err(ReelError::Canvas(_))));
    }

    #[test]
    fn segment_helpers() {
        let segment = ReelSegment {
            take: 0,
            start_frame: 4,
            frame_count: 3,
        };
        assert_eq!(segment.end_frame(), 7);
        assert!(segment.contains(4));
        assert!(segment.contains(6));
        assert!(!segment.contains(7));
        assert!(!segment.contains(3));
    }
}
