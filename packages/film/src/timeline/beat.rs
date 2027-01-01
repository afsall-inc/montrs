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

//! Musical timing: an exact beat grid derived from a tempo.
//!
//! The grid is stored as a whole number of nanoseconds per beat plus an
//! offset, so beat positions are integer arithmetic and never drift. A tempo
//! given in BPM is rounded once, at construction, and the rounding is
//! documented in [`BeatGrid::from_bpm`].

use montrs_math::Nanos;
use serde::{Deserialize, Serialize};

/// Nanoseconds in one minute.
const NS_PER_MINUTE: f64 = 60_000_000_000.0;

/// Errors from building a [`BeatGrid`].
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum BeatGridError {
    /// The tempo was zero, negative or not finite.
    #[error("tempo must be a finite positive number of beats per minute")]
    BadTempo,
    /// The tempo does not map to a whole number of nanoseconds per beat
    /// inside the representable range.
    #[error("tempo does not map to a representable beat duration")]
    OutOfRange,
    /// A bar or subdivision count was zero.
    #[error("beats per bar and subdivisions must both be greater than zero")]
    ZeroCount,
}

/// An exact musical grid: beat duration, offset and metre.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct BeatGrid {
    beat_ns: u64,
    offset: Nanos,
    beats_per_bar: u32,
    subdivision: u32,
}

impl BeatGrid {
    /// Build from an exact beat duration.
    pub fn new(
        beat: Nanos,
        offset: Nanos,
        beats_per_bar: u32,
        subdivision: u32,
    ) -> Result<Self, BeatGridError> {
        if beat.0 == 0 {
            return Err(BeatGridError::BadTempo);
        }
        if beats_per_bar == 0 || subdivision == 0 {
            return Err(BeatGridError::ZeroCount);
        }
        Ok(Self {
            beat_ns: beat.0,
            offset,
            beats_per_bar,
            subdivision,
        })
    }

    /// Build from a tempo in beats per minute.
    ///
    /// The beat duration is `60e9 / bpm` rounded to the nearest nanosecond;
    /// every later beat position is an exact multiple of that value.
    pub fn from_bpm(
        bpm: f64,
        offset: Nanos,
        beats_per_bar: u32,
        subdivision: u32,
    ) -> Result<Self, BeatGridError> {
        if !bpm.is_finite() || bpm <= 0.0 {
            return Err(BeatGridError::BadTempo);
        }
        let beat = (NS_PER_MINUTE / bpm).round();
        if beat < 1.0 || beat > u64::MAX as f64 {
            return Err(BeatGridError::OutOfRange);
        }
        Self::new(Nanos(beat as u64), offset, beats_per_bar, subdivision)
    }

    /// Duration of one beat.
    pub fn beat(&self) -> Nanos {
        Nanos(self.beat_ns)
    }

    /// Grid offset (time of beat zero).
    pub fn offset(&self) -> Nanos {
        self.offset
    }

    /// Beats in one bar.
    pub fn beats_per_bar(&self) -> u32 {
        self.beats_per_bar
    }

    /// Subdivisions per beat.
    pub fn subdivision(&self) -> u32 {
        self.subdivision
    }

    /// Tempo in beats per minute (lossy, for display).
    pub fn bpm(&self) -> f64 {
        NS_PER_MINUTE / self.beat_ns as f64
    }

    /// Time of the subdivision `index` counted from the grid offset.
    ///
    /// One subdivision is `beat / subdivision`, rounded **down** so the whole
    /// grid stays on exact integers.
    pub fn sub_time(&self, index: u64) -> Nanos {
        let step = (self.beat_ns / u64::from(self.subdivision)).max(1);
        self.offset
            .saturating_add(Nanos(step.saturating_mul(index)))
    }

    /// Time of beat `index`.
    pub fn beat_time(&self, index: u64) -> Nanos {
        self.offset
            .saturating_add(Nanos(self.beat_ns.saturating_mul(index)))
    }

    /// Time of bar `bar`, beat `beat` within the bar.
    pub fn bar_beat_time(&self, bar: u64, beat: u32) -> Nanos {
        let index = bar
            .saturating_mul(u64::from(self.beats_per_bar))
            .saturating_add(u64::from(beat));
        self.beat_time(index)
    }

    /// Beat index containing `time`; zero before the offset.
    pub fn beat_at(&self, time: Nanos) -> u64 {
        let rel = time.saturating_sub(self.offset).0;
        rel / self.beat_ns
    }

    /// `(bar, beat)` containing `time`.
    pub fn bar_beat_at(&self, time: Nanos) -> (u64, u32) {
        let beat = self.beat_at(time);
        (
            beat / u64::from(self.beats_per_bar),
            (beat % u64::from(self.beats_per_bar)) as u32,
        )
    }

    /// Position of `time` inside its beat, in `[0, 1)`.
    pub fn beat_phase(&self, time: Nanos) -> f64 {
        let rel = time.saturating_sub(self.offset).0;
        (rel % self.beat_ns) as f64 / self.beat_ns as f64
    }

    /// Nearest beat boundary to `time`; ties resolve to the earlier beat.
    pub fn snap(&self, time: Nanos) -> Nanos {
        let rel = time.saturating_sub(self.offset).0;
        let index = rel / self.beat_ns;
        let within = rel % self.beat_ns;
        let chosen = if within * 2 >= self.beat_ns {
            index + 1
        } else {
            index
        };
        self.beat_time(chosen)
    }

    /// Nearest subdivision boundary to `time`.
    pub fn snap_subdivision(&self, time: Nanos) -> Nanos {
        let step = (self.beat_ns / u64::from(self.subdivision)).max(1);
        let rel = time.saturating_sub(self.offset).0;
        let index = rel / step;
        let within = rel % step;
        let chosen = if within * 2 >= step { index + 1 } else { index };
        self.sub_time(chosen)
    }

    /// Index of the bar containing `time`.
    pub fn bar_at(&self, time: Nanos) -> u64 {
        self.bar_beat_at(time).0
    }

    /// `true` when `time` sits exactly on a beat boundary.
    pub fn is_on_beat(&self, time: Nanos) -> bool {
        time.saturating_sub(self.offset)
            .0
            .is_multiple_of(self.beat_ns)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grid() -> BeatGrid {
        // 120 BPM: half a second per beat, 4/4, eighth-note subdivisions.
        BeatGrid::from_bpm(120.0, Nanos::ZERO, 4, 2).unwrap()
    }

    #[test]
    fn bpm_rounds_once_and_stays_exact() {
        let g = BeatGrid::from_bpm(120.0, Nanos::ZERO, 4, 2).unwrap();
        assert_eq!(g.beat(), Nanos(500_000_000));
        assert!((g.bpm() - 120.0).abs() < 1e-9);
        assert_eq!(g.beat_time(1_000), Nanos(500_000_000_000));
    }

    #[test]
    fn rejects_degenerate_tempo_and_counts() {
        for bad in [0.0, -1.0, f64::NAN, f64::INFINITY] {
            assert_eq!(
                BeatGrid::from_bpm(bad, Nanos::ZERO, 4, 2),
                Err(BeatGridError::BadTempo)
            );
        }
        assert_eq!(
            BeatGrid::from_bpm(1e18, Nanos::ZERO, 4, 2),
            Err(BeatGridError::OutOfRange)
        );
        assert_eq!(
            BeatGrid::from_bpm(120.0, Nanos::ZERO, 0, 2),
            Err(BeatGridError::ZeroCount)
        );
        assert_eq!(
            BeatGrid::from_bpm(120.0, Nanos::ZERO, 4, 0),
            Err(BeatGridError::ZeroCount)
        );
        assert_eq!(
            BeatGrid::new(Nanos::ZERO, Nanos::ZERO, 4, 2),
            Err(BeatGridError::BadTempo)
        );
    }

    #[test]
    fn beat_and_bar_positions() {
        let g = grid();
        assert_eq!(g.beat_time(0), Nanos::ZERO);
        assert_eq!(g.beat_time(3), Nanos(1_500_000_000));
        assert_eq!(g.bar_beat_time(1, 2), Nanos(3_000_000_000));
        assert_eq!(g.sub_time(4), Nanos(1_000_000_000));
        assert_eq!(g.beat_at(Nanos(1_200_000_000)), 2);
        assert_eq!(g.beat_at(Nanos::ZERO), 0);
        assert_eq!(g.bar_beat_at(Nanos(1_200_000_000)), (0, 2));
        assert_eq!(g.bar_beat_at(Nanos(4_000_000_000)), (2, 0));
        assert_eq!(g.bar_at(Nanos(4_000_000_000)), 2);
    }

    #[test]
    fn offset_shifts_the_grid() {
        let g = BeatGrid::from_bpm(120.0, Nanos(250_000_000), 4, 2).unwrap();
        assert_eq!(g.beat_time(0), Nanos(250_000_000));
        assert_eq!(g.beat_at(Nanos(100_000_000)), 0);
        assert_eq!(g.beat_at(Nanos(800_000_000)), 1);
        assert!(g.is_on_beat(Nanos(750_000_000)));
        assert!(!g.is_on_beat(Nanos(760_000_000)));
    }

    #[test]
    fn phase_and_snapping() {
        let g = grid();
        assert!((g.beat_phase(Nanos(250_000_000)) - 0.5).abs() < 1e-12);
        assert_eq!(g.snap(Nanos(240_000_000)), Nanos::ZERO);
        assert_eq!(g.snap(Nanos(260_000_000)), Nanos(500_000_000));
        assert_eq!(g.snap(Nanos(250_000_000)), Nanos(500_000_000));
        assert_eq!(g.snap_subdivision(Nanos(240_000_000)), Nanos(250_000_000));
        assert_eq!(g.snap_subdivision(Nanos(260_000_000)), Nanos(250_000_000));
        assert_eq!(g.snap(Nanos::ZERO), Nanos::ZERO);
    }

    #[test]
    fn snap_before_offset_stays_at_offset() {
        let g = BeatGrid::from_bpm(120.0, Nanos(500_000_000), 4, 2).unwrap();
        assert_eq!(g.snap(Nanos(100_000_000)), Nanos(500_000_000));
        assert_eq!(g.beat_at(Nanos::ZERO), 0);
    }

    #[test]
    fn subdivision_floor_is_stable() {
        // 100 BPM with triplets: 600_000_000 / 3 = 200_000_000 exactly.
        let g = BeatGrid::from_bpm(100.0, Nanos::ZERO, 3, 3).unwrap();
        assert_eq!(g.sub_time(1), Nanos(200_000_000));
        assert_eq!(g.sub_time(3), Nanos(600_000_000));
        assert_eq!(g.beat_time(1), Nanos(600_000_000));
    }

    #[test]
    fn saturating_arithmetic_never_panics() {
        let g = BeatGrid::new(Nanos(u64::MAX), Nanos::ZERO, 4, 1).unwrap();
        assert_eq!(g.beat_time(u64::MAX), Nanos(u64::MAX));
        assert_eq!(g.sub_time(u64::MAX), Nanos(u64::MAX));
    }
}
