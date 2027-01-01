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

//! Keyframe tracks: values, easing, tangents and spatial shaping.
//!
//! A [`Track`] is an ordered set of [`Keyframe`]s. Sampling is a pure function
//! of the exact nanosecond time, so a track evaluated at a frame time always
//! produces the same value on every machine.
//!
//! Interpolation rules, in priority order:
//!
//! 1. If both endpoints of the segment carry a tangent, the segment uses a
//!    cubic Hermite curve in time with those slopes (the key's `ease` is
//!    ignored, because the tangents already define the shape).
//! 2. Otherwise the segment parameter is eased with the *arriving* key's
//!    [`Ease`] and the values are blended with [`Spatial`] shaping.

use montrs_math::{Ease, Nanos};
use serde::{Deserialize, Serialize};

/// A keyframe value: one to four `f64` components.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Value {
    /// A single number (opacity, gain, focus distance, ...).
    Scalar(f64),
    /// A 2D vector (position, scale).
    Vec2([f64; 2]),
    /// A 3D vector (position, rotation).
    Vec3([f64; 3]),
    /// Four components, conventionally RGBA.
    Rgba([f64; 4]),
}

impl Value {
    /// Number of components.
    pub fn len(&self) -> usize {
        self.as_slice().len()
    }

    /// `true` when the value has no components (never happens; provided for
    /// clippy-friendly length checks).
    pub fn is_empty(&self) -> bool {
        self.as_slice().is_empty()
    }

    /// The components as a slice.
    pub fn as_slice(&self) -> &[f64] {
        match self {
            Value::Scalar(v) => std::slice::from_ref(v),
            Value::Vec2(v) => v,
            Value::Vec3(v) => v,
            Value::Rgba(v) => v,
        }
    }

    /// The single component of a [`Value::Scalar`].
    pub fn scalar(&self) -> Option<f64> {
        match self {
            Value::Scalar(v) => Some(*v),
            _ => None,
        }
    }

    /// Build from a slice of one to four components.
    pub fn from_slice(components: &[f64]) -> Option<Self> {
        match components {
            [a] => Some(Value::Scalar(*a)),
            [a, b] => Some(Value::Vec2([*a, *b])),
            [a, b, c] => Some(Value::Vec3([*a, *b, *c])),
            [a, b, c, d] => Some(Value::Rgba([*a, *b, *c, *d])),
            _ => None,
        }
    }

    /// `true` when every component is finite.
    pub fn is_finite(&self) -> bool {
        self.as_slice().iter().all(|c| c.is_finite())
    }

    /// Component-wise blend; `None` when the arities differ.
    pub fn lerp(&self, other: &Value, t: f64) -> Option<Value> {
        let a = self.as_slice();
        let b = other.as_slice();
        if a.len() != b.len() {
            return None;
        }
        let blended: Vec<f64> = a
            .iter()
            .zip(b.iter())
            .map(|(x, y)| x + (y - x) * t)
            .collect();
        Value::from_slice(&blended)
    }
}

/// Spatial shaping applied to a segment after easing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum Spatial {
    /// Straight line between the two keys.
    #[default]
    Linear,
    /// Quadratic arc for 2D/3D values.
    ///
    /// `bulge` is the offset of the curve midpoint from the chord midpoint,
    /// perpendicular to the chord, as a fraction of the chord length. The
    /// remaining components (the third component of a `Vec3`) are blended
    /// linearly.
    Arc {
        /// Signed perpendicular offset, in chord lengths.
        bulge: f64,
    },
    /// Uniform Catmull-Rom spline through the neighbouring keys. Keys at the
    /// ends of the track reuse their own position, which degenerates to a
    /// clamped spline.
    CatmullRom,
}

/// One key on a [`Track`].
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Keyframe {
    /// Exact time of the key.
    pub time: Nanos,
    /// Value at the key.
    pub value: Value,
    /// Easing used when *arriving* at this key.
    pub ease: Ease,
    /// Spatial shaping used when arriving at this key.
    pub spatial: Spatial,
    /// Incoming slope in value units per second, if the key is Hermite.
    pub tangent_in: Option<f64>,
    /// Outgoing slope in value units per second, if the key is Hermite.
    pub tangent_out: Option<f64>,
}

impl Keyframe {
    /// A linear, tangent-free key.
    pub fn new(time: Nanos, value: Value) -> Self {
        Self {
            time,
            value,
            ease: Ease::Linear,
            spatial: Spatial::Linear,
            tangent_in: None,
            tangent_out: None,
        }
    }

    /// Set the arrival ease.
    pub fn with_ease(mut self, ease: Ease) -> Self {
        self.ease = ease;
        self
    }

    /// Set the arrival spatial shaping.
    pub fn with_spatial(mut self, spatial: Spatial) -> Self {
        self.spatial = spatial;
        self
    }

    /// Set both Hermite slopes (value units per second).
    pub fn with_tangents(mut self, tangent_in: f64, tangent_out: f64) -> Self {
        self.tangent_in = Some(tangent_in);
        self.tangent_out = Some(tangent_out);
        self
    }

    /// The slope leaving this key, falling back to the incoming slope.
    pub fn slope_out(&self) -> Option<f64> {
        self.tangent_out.or(self.tangent_in)
    }

    /// The slope arriving at this key, falling back to the outgoing slope.
    pub fn slope_in(&self) -> Option<f64> {
        self.tangent_in.or(self.tangent_out)
    }
}

/// Errors from building a [`Track`].
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum TrackError {
    /// A key value or tangent was not finite.
    #[error("key at {time} is not finite")]
    NonFinite {
        /// Time of the offending key.
        time: u64,
    },
    /// A key used a different number of components than the track.
    #[error(
        "key at {time} has {found} components but the track uses {expected}"
    )]
    Arity {
        /// Time of the offending key.
        time: u64,
        /// Components already used by the track.
        expected: usize,
        /// Components of the offending key.
        found: usize,
    },
}

fn hermite(p0: f64, p1: f64, m0: f64, m1: f64, u: f64) -> f64 {
    let u2 = u * u;
    let u3 = u2 * u;
    (2.0 * u3 - 3.0 * u2 + 1.0) * p0
        + (u3 - 2.0 * u2 + u) * m0
        + (-2.0 * u3 + 3.0 * u2) * p1
        + (u3 - u2) * m1
}

fn catmull_rom(p0: f64, p1: f64, p2: f64, p3: f64, u: f64) -> f64 {
    let u2 = u * u;
    let u3 = u2 * u;
    0.5 * ((2.0 * p1)
        + (-p0 + p2) * u
        + (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3) * u2
        + (-p0 + 3.0 * p1 - 3.0 * p2 + p3) * u3)
}

fn blend_component(
    k0: &Keyframe,
    k1: &Keyframe,
    prev: Option<&Keyframe>,
    next: Option<&Keyframe>,
    index: usize,
    u: f64,
    seconds: f64,
) -> f64 {
    let p0 = k0.value.as_slice()[index];
    let p1 = k1.value.as_slice()[index];
    match (k0.slope_out(), k1.slope_in()) {
        (Some(m0), Some(m1)) => hermite(p0, p1, m0 * seconds, m1 * seconds, u),
        _ => match k1.spatial {
            Spatial::Linear => p0 + (p1 - p0) * u,
            Spatial::Arc { .. } => p0 + (p1 - p0) * u,
            Spatial::CatmullRom => {
                let before =
                    prev.map(|k| k.value.as_slice()[index]).unwrap_or(p0);
                let after =
                    next.map(|k| k.value.as_slice()[index]).unwrap_or(p1);
                catmull_rom(before, p0, p1, after, u)
            }
        },
    }
}

fn arc_point(a: [f64; 2], b: [f64; 2], bulge: f64, u: f64) -> [f64; 2] {
    let dx = b[0] - a[0];
    let dy = b[1] - a[1];
    let chord = (dx * dx + dy * dy).sqrt();
    if chord <= 0.0 || !bulge.is_finite() {
        return [a[0] + dx * u, a[1] + dy * u];
    }
    // Perpendicular of the chord, scaled so the curve midpoint sits `bulge`
    // chord lengths off the chord midpoint (quadratic Bezier control point at
    // twice that offset).
    let nx = -dy / chord * bulge * chord;
    let ny = dx / chord * bulge * chord;
    let cx = (a[0] + b[0]) * 0.5 + nx * 2.0;
    let cy = (a[1] + b[1]) * 0.5 + ny * 2.0;
    let v = 1.0 - u;
    [
        v * v * a[0] + 2.0 * v * u * cx + u * u * b[0],
        v * v * a[1] + 2.0 * v * u * cy + u * u * b[1],
    ]
}

/// An ordered, immutable-by-convention keyframe track.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Track {
    name: String,
    keys: Vec<Keyframe>,
}

impl Track {
    /// An empty track.
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            keys: Vec::new(),
        }
    }

    /// The track name.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The keys, in ascending time order.
    pub fn keys(&self) -> &[Keyframe] {
        &self.keys
    }

    /// `true` when the track has no keys.
    pub fn is_empty(&self) -> bool {
        self.keys.is_empty()
    }

    /// Number of keys.
    pub fn len(&self) -> usize {
        self.keys.len()
    }

    /// Time range covered by the keys.
    pub fn bounds(&self) -> Option<(Nanos, Nanos)> {
        match (self.keys.first(), self.keys.last()) {
            (Some(first), Some(last)) => Some((first.time, last.time)),
            _ => None,
        }
    }

    /// Insert a key, replacing any key at the same time.
    ///
    /// Rejects non-finite values and tangents, and keys whose component count
    /// differs from the keys already on the track.
    pub fn insert(&mut self, key: Keyframe) -> Result<(), TrackError> {
        let finite = key.value.is_finite()
            && key.tangent_in.map(f64::is_finite).unwrap_or(true)
            && key.tangent_out.map(f64::is_finite).unwrap_or(true)
            && match key.spatial {
                Spatial::Arc { bulge } => bulge.is_finite(),
                _ => true,
            };
        if !finite {
            return Err(TrackError::NonFinite { time: key.time.0 });
        }
        if let Some(existing) = self.keys.first() {
            let expected = existing.value.len();
            let found = key.value.len();
            if expected != found {
                return Err(TrackError::Arity {
                    time: key.time.0,
                    expected,
                    found,
                });
            }
        }
        match self.keys.binary_search_by(|k| k.time.cmp(&key.time)) {
            Ok(index) => self.keys[index] = key,
            Err(index) => self.keys.insert(index, key),
        }
        Ok(())
    }

    /// Consuming variant of [`Track::insert`].
    pub fn with_key(mut self, key: Keyframe) -> Result<Self, TrackError> {
        self.insert(key)?;
        Ok(self)
    }

    /// Remove the key at `time`, if any.
    pub fn remove_at(&mut self, time: Nanos) -> Option<Keyframe> {
        self.keys
            .binary_search_by(|k| k.time.cmp(&time))
            .ok()
            .map(|index| self.keys.remove(index))
    }

    /// Value at `time`.
    ///
    /// Returns `None` for an empty track. Before the first key the first value
    /// is held; after the last key the last value is held.
    pub fn sample(&self, time: Nanos) -> Option<Value> {
        let first = self.keys.first()?;
        let last = self.keys.last()?;
        if time <= first.time {
            return Some(first.value);
        }
        if time >= last.time {
            return Some(last.value);
        }
        let upper = self
            .keys
            .partition_point(|k| k.time <= time)
            .clamp(1, self.keys.len() - 1);
        let lower = upper - 1;
        let k0 = &self.keys[lower];
        let k1 = &self.keys[upper];
        let span = k1.time.0.saturating_sub(k0.time.0);
        if span == 0 {
            return Some(k1.value);
        }
        let raw = (time.0 - k0.time.0) as f64 / span as f64;
        let hermite_segment =
            k0.slope_out().is_some() && k1.slope_in().is_some();
        let u = if hermite_segment {
            raw
        } else {
            k1.ease.apply(raw)
        };
        let seconds = span as f64 * 1e-9;
        let prev = lower.checked_sub(1).map(|i| &self.keys[i]);
        let next = self.keys.get(upper + 1);

        if let (Value::Vec2(a), Value::Vec2(b)) = (&k0.value, &k1.value)
            && let Spatial::Arc { bulge } = k1.spatial
            && !hermite_segment
        {
            let p = arc_point(*a, *b, bulge, u);
            return Some(Value::Vec2(p));
        }
        let components: Vec<f64> = (0..k0.value.len())
            .map(|index| blend_component(k0, k1, prev, next, index, u, seconds))
            .collect();
        Value::from_slice(&components)
    }

    /// Scalar convenience wrapper around [`Track::sample`].
    pub fn sample_scalar(&self, time: Nanos) -> Option<f64> {
        self.sample(time).and_then(|v| v.scalar())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(ns: u64, value: f64) -> Keyframe {
        Keyframe::new(Nanos(ns), Value::Scalar(value))
    }

    #[test]
    fn value_helpers() {
        assert_eq!(Value::Scalar(1.0).len(), 1);
        assert_eq!(Value::Rgba([0.0; 4]).len(), 4);
        assert!(!Value::Scalar(1.0).is_empty());
        assert_eq!(Value::Scalar(2.0).scalar(), Some(2.0));
        assert_eq!(Value::Vec2([1.0, 2.0]).scalar(), None);
        assert_eq!(
            Value::from_slice(&[1.0, 2.0, 3.0]),
            Some(Value::Vec3([1.0, 2.0, 3.0]))
        );
        assert_eq!(Value::from_slice(&[]), None);
        assert_eq!(Value::from_slice(&[1.0; 5]), None);
        assert!(!Value::Scalar(f64::NAN).is_finite());
        let blended =
            Value::Vec2([0.0, 0.0]).lerp(&Value::Vec2([2.0, 4.0]), 0.5);
        assert_eq!(blended, Some(Value::Vec2([1.0, 2.0])));
        assert!(
            Value::Scalar(0.0)
                .lerp(&Value::Vec2([1.0, 1.0]), 0.5)
                .is_none()
        );
    }

    #[test]
    fn empty_track_samples_to_none() {
        let track = Track::new("empty");
        assert!(track.is_empty());
        assert_eq!(track.len(), 0);
        assert_eq!(track.bounds(), None);
        assert_eq!(track.sample(Nanos(0)), None);
        assert_eq!(track.sample_scalar(Nanos(0)), None);
    }

    #[test]
    fn holds_outside_the_key_range() {
        let track = Track::new("t")
            .with_key(key(1_000_000_000, 0.0))
            .unwrap()
            .with_key(key(2_000_000_000, 1.0))
            .unwrap();
        assert_eq!(track.sample(Nanos(0)), Some(Value::Scalar(0.0)));
        assert_eq!(
            track.sample(Nanos(9_000_000_000)),
            Some(Value::Scalar(1.0))
        );
        assert_eq!(
            track.bounds(),
            Some((Nanos(1_000_000_000), Nanos(2_000_000_000)))
        );
    }

    #[test]
    fn linear_interpolation_is_exact_at_midpoint() {
        let track = Track::new("t")
            .with_key(key(0, 0.0))
            .unwrap()
            .with_key(key(2_000_000_000, 10.0))
            .unwrap();
        let mid = track.sample_scalar(Nanos(1_000_000_000)).unwrap();
        assert!((mid - 5.0).abs() < 1e-12);
    }

    #[test]
    fn ease_applies_on_arrival() {
        let track = Track::new("t")
            .with_key(key(0, 0.0))
            .unwrap()
            .with_key(key(1_000_000_000, 1.0).with_ease(Ease::InQuad))
            .unwrap();
        let half = track.sample_scalar(Nanos(500_000_000)).unwrap();
        assert!((half - 0.25).abs() < 1e-12);
    }

    #[test]
    fn step_ease_holds_until_the_key() {
        let track = Track::new("t")
            .with_key(key(0, 0.0))
            .unwrap()
            .with_key(key(1_000_000_000, 1.0).with_ease(Ease::Step))
            .unwrap();
        assert_eq!(track.sample_scalar(Nanos(999_999_999)), Some(0.0));
        assert_eq!(track.sample_scalar(Nanos(1_000_000_000)), Some(1.0));
    }

    #[test]
    fn hermite_tangents_override_ease() {
        let track = Track::new("t")
            .with_key(key(0, 0.0).with_tangents(0.0, 0.0))
            .unwrap()
            .with_key(
                key(1_000_000_000, 1.0)
                    .with_ease(Ease::InQuad)
                    .with_tangents(0.0, 0.0),
            )
            .unwrap();
        let half = track.sample_scalar(Nanos(500_000_000)).unwrap();
        assert!(
            (half - 0.5).abs() < 1e-12,
            "flat tangents give an S-curve: {half}"
        );
    }

    #[test]
    fn hermite_respects_slopes() {
        let track = Track::new("t")
            .with_key(key(0, 0.0).with_tangents(2.0, 2.0))
            .unwrap()
            .with_key(key(1_000_000_000, 1.0).with_tangents(2.0, 2.0))
            .unwrap();
        let half = track.sample_scalar(Nanos(500_000_000)).unwrap();
        assert!((half - 0.5).abs() < 1e-12);
        let quarter = track.sample_scalar(Nanos(250_000_000)).unwrap();
        assert!(quarter > 0.25, "positive slopes start fast: {quarter}");
    }

    #[test]
    fn arc_bulges_off_the_chord() {
        let a = Keyframe::new(Nanos(0), Value::Vec2([0.0, 0.0]));
        let b = Keyframe::new(Nanos(1_000_000_000), Value::Vec2([2.0, 0.0]))
            .with_spatial(Spatial::Arc { bulge: 0.5 });
        let track = Track::new("t").with_key(a).unwrap().with_key(b).unwrap();
        let mid = track.sample(Nanos(500_000_000)).unwrap();
        match mid {
            Value::Vec2(p) => {
                assert!((p[0] - 1.0).abs() < 1e-12);
                // Chord length is 2, so a bulge of 0.5 chord lengths is 1.0.
                assert!((p[1] - 1.0).abs() < 1e-12, "midpoint offset: {p:?}");
            }
            other => panic!("unexpected value {other:?}"),
        }
    }

    #[test]
    fn degenerate_arc_falls_back_to_linear() {
        let a = Keyframe::new(Nanos(0), Value::Vec2([1.0, 1.0]));
        let b = Keyframe::new(Nanos(1_000_000_000), Value::Vec2([1.0, 1.0]))
            .with_spatial(Spatial::Arc { bulge: 3.0 });
        let track = Track::new("t").with_key(a).unwrap().with_key(b).unwrap();
        assert_eq!(
            track.sample(Nanos(500_000_000)),
            Some(Value::Vec2([1.0, 1.0]))
        );
    }

    #[test]
    fn catmull_rom_passes_through_keys() {
        let track = Track::new("t")
            .with_key(key(0, 0.0))
            .unwrap()
            .with_key(key(1_000_000_000, 1.0).with_spatial(Spatial::CatmullRom))
            .unwrap()
            .with_key(key(2_000_000_000, 0.0).with_spatial(Spatial::CatmullRom))
            .unwrap();
        assert_eq!(track.sample_scalar(Nanos(1_000_000_000)), Some(1.0));
        let between = track.sample_scalar(Nanos(500_000_000)).unwrap();
        assert!(between > 0.0 && between < 1.0);
    }

    #[test]
    fn insert_validates_and_replaces() {
        let mut track = Track::new("t");
        track.insert(key(10, 1.0)).unwrap();
        track.insert(key(5, 0.0)).unwrap();
        assert_eq!(track.keys()[0].time, Nanos(5));
        track.insert(key(5, 0.5)).unwrap();
        assert_eq!(track.len(), 2);
        assert_eq!(track.sample_scalar(Nanos(5)), Some(0.5));
        assert!(matches!(
            track.insert(Keyframe::new(Nanos(6), Value::Scalar(f64::NAN))),
            Err(TrackError::NonFinite { .. })
        ));
        assert!(matches!(
            track.insert(Keyframe::new(Nanos(6), Value::Vec2([0.0, 0.0]))),
            Err(TrackError::Arity {
                expected: 1,
                found: 2,
                ..
            })
        ));
        assert!(matches!(
            track.insert(key(6, 1.0).with_tangents(0.0, f64::INFINITY)),
            Err(TrackError::NonFinite { .. })
        ));
        assert!(matches!(
            track.insert(
                key(6, 1.0).with_spatial(Spatial::Arc { bulge: f64::NAN })
            ),
            Err(TrackError::NonFinite { .. })
        ));
    }

    #[test]
    fn remove_at_works() {
        let mut track = Track::new("t")
            .with_key(key(0, 0.0))
            .unwrap()
            .with_key(key(10, 1.0))
            .unwrap();
        assert!(track.remove_at(Nanos(10)).is_some());
        assert!(track.remove_at(Nanos(10)).is_none());
        assert_eq!(track.len(), 1);
    }

    #[test]
    fn duplicate_times_do_not_divide_by_zero() {
        let mut track = Track::new("t");
        track.insert(key(10, 0.0)).unwrap();
        track.insert(key(10, 1.0)).unwrap();
        assert_eq!(track.sample(Nanos(10)), Some(Value::Scalar(1.0)));
        assert_eq!(track.sample(Nanos(11)), Some(Value::Scalar(1.0)));
    }
}
