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

//! Visemes: mouth-shape targets, phoneme and text mapping, and a deterministic
//! viseme track sampled at exact nanosecond times.

use super::CharacterError;
use montrs_math::Nanos;
use serde::{Deserialize, Serialize};

/// The fifteen Oculus-style mouth shapes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Viseme {
    /// Silence / rest.
    Sil,
    /// P, B, M (closed lips).
    Pp,
    /// F, V (lower lip on teeth).
    Ff,
    /// TH, DH (tongue on teeth).
    Th,
    /// T, D, L (tongue on ridge).
    Dd,
    /// K, G (back closure).
    Kk,
    /// CH, J, SH, ZH.
    Ch,
    /// S, Z (teeth close).
    Ss,
    /// N, NG.
    Nn,
    /// R.
    Rr,
    /// Open A (father).
    Aa,
    /// E (bet).
    Ee,
    /// I (bit).
    Ii,
    /// O (go).
    Oo,
    /// U (boot).
    Uu,
}

impl Viseme {
    /// Every viseme in declaration order.
    pub const ALL: [Viseme; 15] = [
        Self::Sil,
        Self::Pp,
        Self::Ff,
        Self::Th,
        Self::Dd,
        Self::Kk,
        Self::Ch,
        Self::Ss,
        Self::Nn,
        Self::Rr,
        Self::Aa,
        Self::Ee,
        Self::Ii,
        Self::Oo,
        Self::Uu,
    ];

    /// Canonical lowercase name.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Sil => "sil",
            Self::Pp => "pp",
            Self::Ff => "ff",
            Self::Th => "th",
            Self::Dd => "dd",
            Self::Kk => "kk",
            Self::Ch => "ch",
            Self::Ss => "ss",
            Self::Nn => "nn",
            Self::Rr => "rr",
            Self::Aa => "aa",
            Self::Ee => "ee",
            Self::Ii => "ii",
            Self::Oo => "oo",
            Self::Uu => "uu",
        }
    }

    /// Parse a canonical viseme name.
    pub fn from_name(name: &str) -> Option<Self> {
        let lower = name.to_ascii_lowercase();
        Self::ALL.into_iter().find(|viseme| viseme.name() == lower)
    }

    /// Mouth-shape weights for this viseme.
    pub const fn weights(self) -> VisemeWeights {
        match self {
            Self::Sil => VisemeWeights {
                jaw_open: 0.0,
                mouth_wide: 0.0,
                mouth_round: 0.0,
                lips_closed: 0.0,
            },
            Self::Pp => VisemeWeights {
                jaw_open: 0.05,
                mouth_wide: 0.0,
                mouth_round: 0.0,
                lips_closed: 1.0,
            },
            Self::Ff => VisemeWeights {
                jaw_open: 0.1,
                mouth_wide: 0.1,
                mouth_round: 0.0,
                lips_closed: 0.4,
            },
            Self::Th => VisemeWeights {
                jaw_open: 0.15,
                mouth_wide: 0.2,
                mouth_round: 0.0,
                lips_closed: 0.2,
            },
            Self::Dd => VisemeWeights {
                jaw_open: 0.25,
                mouth_wide: 0.25,
                mouth_round: 0.0,
                lips_closed: 0.05,
            },
            Self::Kk => VisemeWeights {
                jaw_open: 0.3,
                mouth_wide: 0.1,
                mouth_round: 0.0,
                lips_closed: 0.0,
            },
            Self::Ch => VisemeWeights {
                jaw_open: 0.2,
                mouth_wide: 0.2,
                mouth_round: 0.3,
                lips_closed: 0.0,
            },
            Self::Ss => VisemeWeights {
                jaw_open: 0.12,
                mouth_wide: 0.5,
                mouth_round: 0.0,
                lips_closed: 0.1,
            },
            Self::Nn => VisemeWeights {
                jaw_open: 0.18,
                mouth_wide: 0.2,
                mouth_round: 0.0,
                lips_closed: 0.05,
            },
            Self::Rr => VisemeWeights {
                jaw_open: 0.2,
                mouth_wide: 0.1,
                mouth_round: 0.3,
                lips_closed: 0.0,
            },
            Self::Aa => VisemeWeights {
                jaw_open: 0.85,
                mouth_wide: 0.2,
                mouth_round: 0.0,
                lips_closed: 0.0,
            },
            Self::Ee => VisemeWeights {
                jaw_open: 0.5,
                mouth_wide: 0.7,
                mouth_round: 0.0,
                lips_closed: 0.0,
            },
            Self::Ii => VisemeWeights {
                jaw_open: 0.35,
                mouth_wide: 0.8,
                mouth_round: 0.0,
                lips_closed: 0.0,
            },
            Self::Oo => VisemeWeights {
                jaw_open: 0.6,
                mouth_wide: 0.0,
                mouth_round: 0.85,
                lips_closed: 0.0,
            },
            Self::Uu => VisemeWeights {
                jaw_open: 0.4,
                mouth_wide: 0.0,
                mouth_round: 1.0,
                lips_closed: 0.0,
            },
        }
    }
}

/// Blended mouth-shape controls, each in `[0, 1]`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct VisemeWeights {
    /// Jaw opening (`0` closed, `1` wide open).
    pub jaw_open: f64,
    /// Mouth widening (`0` neutral, `1` stretched).
    pub mouth_wide: f64,
    /// Lip rounding (`0` neutral, `1` rounded).
    pub mouth_round: f64,
    /// Lip closure (`0` open, `1` pressed together).
    pub lips_closed: f64,
}

impl VisemeWeights {
    /// All-zero weights (closed, neutral mouth).
    pub const ZERO: Self = Self {
        jaw_open: 0.0,
        mouth_wide: 0.0,
        mouth_round: 0.0,
        lips_closed: 0.0,
    };

    /// Multiply every control by `scale`.
    pub fn scaled(self, scale: f64) -> Self {
        Self {
            jaw_open: self.jaw_open * scale,
            mouth_wide: self.mouth_wide * scale,
            mouth_round: self.mouth_round * scale,
            lips_closed: self.lips_closed * scale,
        }
    }

    /// Linear blend toward `other` by `t` in `[0, 1]`.
    pub fn lerp(self, other: Self, t: f64) -> Self {
        Self {
            jaw_open: self.jaw_open + (other.jaw_open - self.jaw_open) * t,
            mouth_wide: self.mouth_wide
                + (other.mouth_wide - self.mouth_wide) * t,
            mouth_round: self.mouth_round
                + (other.mouth_round - self.mouth_round) * t,
            lips_closed: self.lips_closed
                + (other.lips_closed - self.lips_closed) * t,
        }
    }

    /// `true` when every control is finite and in `[0, 1]`.
    pub fn is_valid(&self) -> bool {
        let check =
            |value: f64| value.is_finite() && (0.0..=1.0).contains(&value);
        check(self.jaw_open)
            && check(self.mouth_wide)
            && check(self.mouth_round)
            && check(self.lips_closed)
    }
}

/// Map a phoneme symbol (ARPAbet-style, with stress digits stripped) to a
/// viseme. Unknown symbols map to [`Viseme::Sil`].
pub fn phoneme_to_viseme(phoneme: &str) -> Viseme {
    let cleaned: String = phoneme
        .chars()
        .filter(|c| c.is_ascii_alphabetic())
        .collect::<String>()
        .to_ascii_lowercase();
    match cleaned.as_str() {
        "" | "sil" | "sp" | "h" | "hh" => Viseme::Sil,
        "p" | "b" | "m" => Viseme::Pp,
        "f" | "v" => Viseme::Ff,
        "th" | "dh" => Viseme::Th,
        "t" | "d" | "l" => Viseme::Dd,
        "k" | "g" => Viseme::Kk,
        "ch" | "jh" | "sh" | "zh" => Viseme::Ch,
        "s" | "z" => Viseme::Ss,
        "n" | "ng" => Viseme::Nn,
        "r" => Viseme::Rr,
        "aa" | "ae" | "ah" | "a" => Viseme::Aa,
        "eh" | "ey" | "e" => Viseme::Ee,
        "ih" | "iy" | "y" | "i" => Viseme::Ii,
        "ao" | "aw" | "ow" | "oy" | "o" => Viseme::Oo,
        "uh" | "uw" | "w" | "u" => Viseme::Uu,
        _ => Viseme::Sil,
    }
}

/// Map plain text to a sequence of visemes, collapsing repeats.
pub fn text_to_visemes(text: &str) -> Vec<Viseme> {
    let chars: Vec<char> = text.to_ascii_lowercase().chars().collect();
    let mut out: Vec<Viseme> = Vec::new();
    let push = |viseme: Viseme, out: &mut Vec<Viseme>| {
        if out.last() != Some(&viseme) {
            out.push(viseme);
        }
    };
    let mut index = 0;
    while index < chars.len() {
        let current = chars[index];
        if !current.is_ascii_alphabetic() {
            push(Viseme::Sil, &mut out);
            index += 1;
            continue;
        }
        let next = chars.get(index + 1).copied();
        let (viseme, step) = match (current, next) {
            ('t', Some('h')) => (Viseme::Th, 2),
            ('s', Some('h')) | ('c', Some('h')) => (Viseme::Ch, 2),
            ('n', Some('g')) => (Viseme::Nn, 2),
            ('o', Some('o')) => (Viseme::Uu, 2),
            ('e', Some('e')) => (Viseme::Ee, 2),
            ('a', Some('a')) => (Viseme::Aa, 2),
            _ => (phoneme_to_viseme(&current.to_string()), 1),
        };
        push(viseme, &mut out);
        index += step;
    }
    if out.is_empty() {
        out.push(Viseme::Sil);
    }
    out
}

/// One timed phoneme.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Phoneme {
    /// Phoneme symbol (for example `"AA1"` or `"m"`).
    pub symbol: String,
    /// Duration of the phoneme.
    pub duration: Nanos,
}

impl Phoneme {
    /// Build a phoneme.
    pub fn new(symbol: impl Into<String>, duration: Nanos) -> Self {
        Self {
            symbol: symbol.into(),
            duration,
        }
    }
}

/// One key of a [`VisemeTrack`].
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct VisemeKey {
    /// Key time.
    pub time: Nanos,
    /// Mouth shape.
    pub viseme: Viseme,
    /// Amplitude in `[0, 1]`.
    pub weight: f64,
}

impl VisemeKey {
    /// Build a key.
    pub fn new(time: Nanos, viseme: Viseme, weight: f64) -> Self {
        Self {
            time,
            viseme,
            weight,
        }
    }

    /// Scaled weights of this key.
    pub fn weights(&self) -> VisemeWeights {
        self.viseme.weights().scaled(self.weight)
    }
}

/// A deterministic sequence of viseme keys sampled at exact times.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct VisemeTrack {
    /// Keys in non-decreasing time order.
    pub keys: Vec<VisemeKey>,
}

impl VisemeTrack {
    /// An empty track (silent).
    pub fn new() -> Self {
        Self::default()
    }

    /// Build a track from text, distributing `duration` evenly across the
    /// distinct visemes and collapsing repeated shapes.
    pub fn from_text(text: &str, start: Nanos, duration: Nanos) -> Self {
        let visemes = text_to_visemes(text);
        let count = visemes.len() as u128;
        let keys = visemes
            .into_iter()
            .enumerate()
            .map(|(index, viseme)| {
                let offset =
                    (duration.0 as u128 * index as u128 / count) as u64;
                VisemeKey::new(
                    Nanos(start.0.saturating_add(offset)),
                    viseme,
                    1.0,
                )
            })
            .collect();
        Self { keys }
    }

    /// Build a track from timed phonemes.
    pub fn from_phonemes(phonemes: &[Phoneme], start: Nanos) -> Self {
        if phonemes.is_empty() {
            return Self {
                keys: vec![VisemeKey::new(start, Viseme::Sil, 1.0)],
            };
        }
        let mut cursor = start.0;
        let mut keys = Vec::with_capacity(phonemes.len());
        for phoneme in phonemes {
            let viseme = phoneme_to_viseme(&phoneme.symbol);
            keys.push(VisemeKey::new(Nanos(cursor), viseme, 1.0));
            cursor = cursor.saturating_add(phoneme.duration.0);
        }
        Self { keys }
    }

    /// Validate key ordering and weight ranges.
    pub fn validate(&self) -> Result<(), CharacterError> {
        let mut previous = None;
        for key in &self.keys {
            if let Some(time) = previous
                && key.time.0 < time
            {
                return Err(CharacterError::Invalid(
                    "viseme keys must be sorted by time".into(),
                ));
            }
            previous = Some(key.time.0);
            if !(key.weight.is_finite() && (0.0..=1.0).contains(&key.weight)) {
                return Err(CharacterError::Invalid(format!(
                    "viseme weight must be in [0, 1], got {}",
                    key.weight
                )));
            }
        }
        Ok(())
    }

    /// Sample blended mouth weights at an exact time.
    pub fn sample(&self, time: Nanos) -> VisemeWeights {
        let Some(first) = self.keys.first() else {
            return VisemeWeights::ZERO;
        };
        if time.0 <= first.time.0 {
            return first.weights();
        }
        let Some(last) = self.keys.last() else {
            return VisemeWeights::ZERO;
        };
        if time.0 >= last.time.0 {
            return last.weights();
        }
        for window in self.keys.windows(2) {
            let a = window[0];
            let b = window[1];
            if time.0 >= a.time.0 && time.0 <= b.time.0 {
                let span = b.time.0.saturating_sub(a.time.0);
                if span == 0 {
                    return b.weights();
                }
                let alpha = (time.0 - a.time.0) as f64 / span as f64;
                return a.weights().lerp(b.weights(), alpha);
            }
        }
        last.weights()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_viseme_weights_are_valid_and_distinct_enough() {
        for viseme in Viseme::ALL {
            assert!(viseme.weights().is_valid(), "{}", viseme.name());
            assert_eq!(Viseme::from_name(viseme.name()), Some(viseme));
        }
        assert!(Viseme::Aa.weights().jaw_open > Viseme::Pp.weights().jaw_open);
        assert!(Viseme::Pp.weights().lips_closed > 0.9);
        assert!(Viseme::Uu.weights().mouth_round > 0.9);
        assert!(Viseme::Ii.weights().mouth_wide > 0.7);
    }

    #[test]
    fn phoneme_mapping_covers_common_symbols() {
        assert_eq!(phoneme_to_viseme("p"), Viseme::Pp);
        assert_eq!(phoneme_to_viseme("B"), Viseme::Pp);
        assert_eq!(phoneme_to_viseme("AA1"), Viseme::Aa);
        assert_eq!(phoneme_to_viseme("SH"), Viseme::Ch);
        assert_eq!(phoneme_to_viseme("UW0"), Viseme::Uu);
        assert_eq!(phoneme_to_viseme("sil"), Viseme::Sil);
        assert_eq!(phoneme_to_viseme("???"), Viseme::Sil);
    }

    #[test]
    fn text_maps_to_collapsed_visemes() {
        let visemes = text_to_visemes("hello there");
        assert_eq!(visemes[0], Viseme::Sil);
        assert!(visemes.contains(&Viseme::Dd));
        assert!(visemes.contains(&Viseme::Ee));
        assert!(visemes.contains(&Viseme::Th));
        // Repeats collapse: "mmm" is one closed-lip shape.
        assert_eq!(text_to_visemes("mmm"), vec![Viseme::Pp]);
        assert_eq!(text_to_visemes(""), vec![Viseme::Sil]);
        assert_eq!(text_to_visemes("sh"), vec![Viseme::Ch]);
    }

    #[test]
    fn track_sampling_is_deterministic_and_interpolates() {
        let track = VisemeTrack::from_text(
            "hello",
            Nanos::from_secs(1),
            Nanos(500_000_000),
        );
        track.validate().unwrap();
        assert!(!track.keys.is_empty());
        assert_eq!(track.keys[0].time, Nanos::from_secs(1));
        let at_start = track.sample(Nanos::from_secs(1));
        assert!(at_start.is_valid());
        let before = track.sample(Nanos(0));
        assert_eq!(before, track.keys[0].weights());
        let after = track.sample(Nanos::from_secs(10));
        assert_eq!(after, track.keys.last().unwrap().weights());
        let mid = track.sample(Nanos(1_250_000_000));
        assert!(mid.is_valid());
        assert_eq!(mid, track.sample(Nanos(1_250_000_000)));
        assert!(track.keys.windows(2).all(|w| w[0].time.0 <= w[1].time.0));
    }

    #[test]
    fn phoneme_tracks_accumulate_durations_and_validate() {
        let phonemes = [
            Phoneme::new("m", Nanos(100_000_000)),
            Phoneme::new("AA1", Nanos(200_000_000)),
            Phoneme::new("n", Nanos(100_000_000)),
        ];
        let track = VisemeTrack::from_phonemes(&phonemes, Nanos::from_secs(2));
        assert_eq!(track.keys.len(), 3);
        assert_eq!(track.keys[0].time, Nanos::from_secs(2));
        assert_eq!(track.keys[1].time, Nanos(2_100_000_000));
        assert_eq!(track.keys[2].time, Nanos(2_300_000_000));
        assert_eq!(track.keys[1].viseme, Viseme::Aa);
        let empty = VisemeTrack::from_phonemes(&[], Nanos::from_secs(1));
        assert_eq!(empty.keys.len(), 1);
        assert_eq!(empty.keys[0].viseme, Viseme::Sil);
        let unsorted = VisemeTrack {
            keys: vec![
                VisemeKey::new(Nanos(2), Viseme::Aa, 1.0),
                VisemeKey::new(Nanos(1), Viseme::Ee, 1.0),
            ],
        };
        assert!(unsorted.validate().is_err());
        let bad_weight = VisemeTrack {
            keys: vec![VisemeKey::new(Nanos(1), Viseme::Aa, 2.0)],
        };
        assert!(bad_weight.validate().is_err());
        assert_eq!(VisemeTrack::new().sample(Nanos(5)), VisemeWeights::ZERO);
    }
}
