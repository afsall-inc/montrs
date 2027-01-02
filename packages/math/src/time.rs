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

//! Exact time: nanosecond timebase, rational frame rates and easing curves.
//!
//! Everything here is integer or rational arithmetic so a timeline maps to
//! the same frame index on every machine.

use core::fmt;

/// Exact nanosecond timestamp.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Nanos(pub u64);

impl Nanos {
    /// Zero.
    pub const ZERO: Self = Self(0);
    /// One second.
    pub const SECOND: Self = Self(1_000_000_000);

    /// Seconds as `f64` (lossy, for display and interpolation only).
    pub fn as_secs_f64(self) -> f64 {
        self.0 as f64 * 1e-9
    }

    /// Build from whole seconds.
    pub const fn from_secs(secs: u64) -> Self {
        Self(secs * 1_000_000_000)
    }

    /// Saturating addition.
    pub fn saturating_add(self, other: Self) -> Self {
        Self(self.0.saturating_add(other.0))
    }

    /// Saturating subtraction.
    pub fn saturating_sub(self, other: Self) -> Self {
        Self(self.0.saturating_sub(other.0))
    }
}

impl fmt::Display for Nanos {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let secs = self.0 / 1_000_000_000;
        let sub = self.0 % 1_000_000_000;
        write!(f, "{secs}.{sub:09}s")
    }
}

fn gcd(mut a: u64, mut b: u64) -> u64 {
    while b != 0 {
        let t = a % b;
        a = b;
        b = t;
    }
    a
}

/// A non-negative rational number, always kept in lowest terms.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Rational {
    num: u64,
    den: u64,
}

impl Rational {
    /// Build a rational, reduced to lowest terms. A zero denominator yields
    /// `None`.
    pub fn new(num: u64, den: u64) -> Option<Self> {
        if den == 0 {
            return None;
        }
        let g = gcd(num, den).max(1);
        Some(Self {
            num: num / g,
            den: den / g,
        })
    }

    /// Numerator.
    pub fn num(self) -> u64 {
        self.num
    }

    /// Denominator (never zero).
    pub fn den(self) -> u64 {
        self.den
    }

    /// Value as `f64` (lossy).
    pub fn as_f64(self) -> f64 {
        self.num as f64 / self.den as f64
    }
}

impl fmt::Display for Rational {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.num, self.den)
    }
}

/// Frames per second as an exact rational, plus the timebase unit.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct FrameRate {
    /// Frames per second.
    pub rate: Rational,
}

impl FrameRate {
    /// Build from numerator/denominator (for example `30000/1001`).
    pub fn new(num: u64, den: u64) -> Option<Self> {
        Some(Self {
            rate: Rational::new(num, den)?,
        })
    }

    /// 24 fps.
    pub fn film() -> Self {
        Self::new(24, 1).expect("valid")
    }

    /// 30 fps.
    pub fn thirty() -> Self {
        Self::new(30, 1).expect("valid")
    }

    /// 29.97 fps (NTSC).
    pub fn ntsc() -> Self {
        Self::new(30_000, 1_001).expect("valid")
    }

    /// 60 fps.
    pub fn sixty() -> Self {
        Self::new(60, 1).expect("valid")
    }

    /// Duration of one frame in nanoseconds, rounded to nearest.
    pub fn frame_duration(self) -> Nanos {
        let ns = 1_000_000_000u128 * self.rate.den() as u128;
        let d = self.rate.num() as u128;
        Nanos(((ns + d / 2) / d) as u64)
    }

    /// Index of the frame containing `time`.
    pub fn frame_index(self, time: Nanos) -> u64 {
        let num = self.rate.num() as u128;
        let den = self.rate.den() as u128;
        let index = time.0 as u128 * num / (1_000_000_000u128 * den);
        index.min(u64::MAX as u128) as u64
    }

    /// Start time of a frame index, rounded **up** to the next whole
    /// nanosecond so a frame never begins before its exact boundary and
    /// `frame_index(frame_time(i)) == i` holds for every rate.
    pub fn frame_time(self, index: u64) -> Nanos {
        let ns = 1_000_000_000u128 * index as u128 * self.rate.den() as u128;
        let d = self.rate.num() as u128;
        Nanos(ns.div_ceil(d) as u64)
    }
}

/// Easing vocabulary used by timelines and animation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Ease {
    /// Linear.
    Linear,
    /// Quadratic ease-in.
    InQuad,
    /// Quadratic ease-out.
    OutQuad,
    /// Quadratic ease-in-out.
    InOutQuad,
    /// Cubic ease-in.
    InCubic,
    /// Cubic ease-out.
    OutCubic,
    /// Cubic ease-in-out.
    InOutCubic,
    /// Sinusoidal ease-in-out.
    InOutSine,
    /// Exponential ease-out.
    OutExpo,
    /// Overshooting ease-out.
    OutBack,
    /// Step: holds `0` until the end.
    Step,
}

impl Ease {
    /// Apply the curve to `t`, clamped to `[0, 1]`.
    pub fn apply(self, t: f64) -> f64 {
        let t = t.clamp(0.0, 1.0);
        match self {
            Ease::Linear => t,
            Ease::InQuad => t * t,
            Ease::OutQuad => 1.0 - (1.0 - t) * (1.0 - t),
            Ease::InOutQuad => {
                if t < 0.5 {
                    2.0 * t * t
                } else {
                    1.0 - (-2.0 * t + 2.0).powi(2) / 2.0
                }
            }
            Ease::InCubic => t * t * t,
            Ease::OutCubic => 1.0 - (1.0 - t).powi(3),
            Ease::InOutCubic => {
                if t < 0.5 {
                    4.0 * t * t * t
                } else {
                    1.0 - (-2.0 * t + 2.0).powi(3) / 2.0
                }
            }
            Ease::InOutSine => -((std::f64::consts::PI * t).cos() - 1.0) / 2.0,
            Ease::OutExpo => {
                if t >= 1.0 {
                    1.0
                } else {
                    1.0 - 2f64.powf(-10.0 * t)
                }
            }
            Ease::OutBack => {
                let c1 = 1.701_58;
                let c3 = c1 + 1.0;
                1.0 + c3 * (t - 1.0).powi(3) + c1 * (t - 1.0).powi(2)
            }
            Ease::Step => {
                if t >= 1.0 {
                    1.0
                } else {
                    0.0
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nanos_display_and_arithmetic() {
        assert_eq!(Nanos::from_secs(2).0, 2_000_000_000);
        assert_eq!(format!("{}", Nanos(1_500_000_000)), "1.500000000s");
        assert_eq!(Nanos(5).saturating_sub(Nanos(10)), Nanos::ZERO);
        assert!((Nanos::from_secs(1).as_secs_f64() - 1.0).abs() < 1e-12);
    }

    #[test]
    fn rational_reduces_and_rejects_zero() {
        let r = Rational::new(30_000, 1_001).unwrap();
        assert_eq!((r.num(), r.den()), (30_000, 1_001));
        let r2 = Rational::new(4, 2).unwrap();
        assert_eq!((r2.num(), r2.den()), (2, 1));
        assert!(Rational::new(1, 0).is_none());
    }

    #[test]
    fn frame_index_roundtrip() {
        for rate in [
            FrameRate::film(),
            FrameRate::thirty(),
            FrameRate::ntsc(),
            FrameRate::sixty(),
        ] {
            for index in 0..64u64 {
                let t = rate.frame_time(index);
                assert_eq!(
                    rate.frame_index(t),
                    index,
                    "rate {rate:?} index {index}"
                );
            }
        }
    }

    #[test]
    fn frame_duration_is_sane() {
        assert_eq!(FrameRate::film().frame_duration(), Nanos(41_666_667));
        assert_eq!(FrameRate::sixty().frame_duration(), Nanos(16_666_667));
    }

    #[test]
    fn ease_endpoints_and_monotonicity() {
        let all = [
            Ease::Linear,
            Ease::InQuad,
            Ease::OutQuad,
            Ease::InOutQuad,
            Ease::InCubic,
            Ease::OutCubic,
            Ease::InOutCubic,
            Ease::InOutSine,
            Ease::OutExpo,
        ];
        for e in all {
            assert!(e.apply(0.0).abs() < 1e-12, "{e:?} at 0");
            assert!((e.apply(1.0) - 1.0).abs() < 1e-9, "{e:?} at 1");
            let mut prev = e.apply(0.0);
            for i in 1..=100 {
                let v = e.apply(i as f64 / 100.0);
                assert!(v >= prev - 1e-12, "{e:?} not monotonic at {i}");
                prev = v;
            }
        }
        // OutBack overshoots by design; only its endpoints are fixed.
        assert!(Ease::OutBack.apply(0.0).abs() < 1e-12);
        assert!((Ease::OutBack.apply(1.0) - 1.0).abs() < 1e-12);
        assert!(Ease::OutBack.apply(0.7) > 1.0);
        assert_eq!(Ease::Step.apply(0.99), 0.0);
        assert_eq!(Ease::Step.apply(1.0), 1.0);
    }
}
