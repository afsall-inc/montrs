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

//! IES photometric profiles (LM-63 style text) and sampled distributions.
//!
//! An [`IesProfile`] is parsed from the plain-text format used by lighting
//! manufacturers: an optional standard line, keyword lines, a `TILT=`
//! declaration, a ten-number parameter line, the vertical and horizontal
//! angle lists and finally the candela table (one row of vertical samples per
//! horizontal angle).
//!
//! Sampling is bilinear and deterministic. Tilt data is parsed and kept for
//! round-tripping but is not applied to sampling; see the crate docs.

use serde::{Deserialize, Serialize};

/// Largest angle count accepted while parsing.
pub const MAX_IES_ANGLES: usize = 4096;

/// Errors produced while parsing or sampling an IES profile.
#[derive(Clone, Debug, PartialEq, thiserror::Error)]
pub enum IesError {
    /// No `TILT=` line was found.
    #[error("IES file has no TILT declaration")]
    MissingTilt,
    /// A required field of the parameter line is missing.
    #[error("IES parameter line is missing `{0}`")]
    MissingParameter(&'static str),
    /// A token could not be parsed as a number.
    #[error("IES field `{field}` is not a number: `{value}`")]
    BadToken {
        /// Field name.
        field: &'static str,
        /// The offending token.
        value: String,
    },
    /// A numeric field is NaN or infinite.
    #[error("IES field `{field}` must be finite, got {value}")]
    NonFinite {
        /// Field name.
        field: &'static str,
        /// Offending value.
        value: f64,
    },
    /// An angle count is zero or absurdly large.
    #[error("IES field `{field}` has an unusable count {value}")]
    BadCount {
        /// Field name.
        field: &'static str,
        /// Offending count.
        value: usize,
    },
    /// The file ended before every value was read.
    #[error("IES data is truncated: needed {expected} values, found {found}")]
    TruncatedData {
        /// Values required.
        expected: usize,
        /// Values found.
        found: usize,
    },
    /// An angle list is not sorted in ascending order.
    #[error("IES {axis} angles are not ascending at index {index}")]
    UnsortedAngles {
        /// `"vertical"` or `"horizontal"`.
        axis: &'static str,
        /// First out-of-order index.
        index: usize,
    },
    /// A sampling request is degenerate.
    #[error(
        "cannot resample an IES profile to {vertical}x{horizontal} samples"
    )]
    BadResolution {
        /// Requested vertical samples.
        vertical: u32,
        /// Requested horizontal samples.
        horizontal: u32,
    },
}

/// Lamp-to-luminaire tilt data.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct IesTilt {
    /// Lamp-to-luminaire geometry code.
    pub geometry: u32,
    /// Tilt angles in degrees.
    pub angles: Vec<f64>,
    /// Multiplier for each tilt angle.
    pub multipliers: Vec<f64>,
}

/// A parsed IES photometric profile.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct IesProfile {
    /// Standard line of the file (`IESNA:LM-63-2002`, ...), when present.
    pub standard: Option<String>,
    /// Keyword lines in file order, as `(key, value)` pairs.
    pub keywords: Vec<(String, String)>,
    /// Tilt data, when the file declares one.
    pub tilt: Option<IesTilt>,
    /// Number of lamps.
    pub num_lamps: u32,
    /// Rated lumens per lamp.
    pub lumens_per_lamp: f64,
    /// Multiplier applied to every candela value.
    pub candela_multiplier: f64,
    /// Photometric type (`1` = C, `2` = B, `3` = A).
    pub photometric_type: u32,
    /// Units of the opening dimensions (`1` = feet, `2` = metres).
    pub units_type: u32,
    /// Opening width.
    pub opening_width: f64,
    /// Opening height.
    pub opening_height: f64,
    /// Opening shape code.
    pub opening_shape: u32,
    /// Vertical angles in degrees, ascending.
    pub vertical_angles: Vec<f64>,
    /// Horizontal angles in degrees, ascending.
    pub horizontal_angles: Vec<f64>,
    /// Candela values, row-major: one row of `vertical_angles.len()` values
    /// per horizontal angle, before `candela_multiplier`.
    pub candela: Vec<f32>,
}

fn take<'a>(
    tokens: &[&'a str],
    cursor: &mut usize,
    field: &'static str,
) -> Result<&'a str, IesError> {
    let token = tokens
        .get(*cursor)
        .copied()
        .ok_or(IesError::MissingParameter(field))?;
    *cursor += 1;
    Ok(token)
}

fn parse_number(field: &'static str, token: &str) -> Result<f64, IesError> {
    let value: f64 = token.parse().map_err(|_| IesError::BadToken {
        field,
        value: token.to_string(),
    })?;
    if !value.is_finite() {
        return Err(IesError::NonFinite { field, value });
    }
    Ok(value)
}

fn parse_count(field: &'static str, token: &str) -> Result<usize, IesError> {
    let value = parse_number(field, token)?;
    if value < 1.0 || value > MAX_IES_ANGLES as f64 || value.fract() != 0.0 {
        return Err(IesError::BadCount {
            field,
            value: value as usize,
        });
    }
    Ok(value as usize)
}

fn check_ascending(axis: &'static str, angles: &[f64]) -> Result<(), IesError> {
    for index in 1..angles.len() {
        if angles[index] < angles[index - 1] {
            return Err(IesError::UnsortedAngles { axis, index });
        }
    }
    Ok(())
}

/// Locate `value` in an ascending angle list, returning `(lo, hi, t)`.
///
/// `t` is the interpolation factor between `lo` and `hi`; both indices are
/// equal when the value is clamped.
fn locate(angles: &[f64], value: f64) -> (usize, usize, f64) {
    let last = angles.len() - 1;
    if angles.len() == 1 || value <= angles[0] {
        return (0, 0, 0.0);
    }
    if value >= angles[last] {
        return (last, last, 0.0);
    }
    let hi = angles.partition_point(|a| *a <= value);
    let lo = hi - 1;
    let span = angles[hi] - angles[lo];
    let t = if span > 0.0 {
        (value - angles[lo]) / span
    } else {
        0.0
    };
    (lo, hi, t)
}

impl IesProfile {
    /// Parse an LM-63 style IES file.
    pub fn parse(text: &str) -> Result<Self, IesError> {
        let mut standard = None;
        let mut keywords = Vec::new();
        let mut tilt_line: Option<(String, String)> = None;
        let mut after_tilt: Vec<&str> = Vec::new();
        let mut seen_tilt = false;

        for line in text.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            if seen_tilt {
                after_tilt.push(trimmed);
                continue;
            }
            let upper = trimmed.to_ascii_uppercase();
            if upper.starts_with("IESNA:") || upper.starts_with("LM-63") {
                standard = Some(trimmed.to_string());
                continue;
            }
            if let Some(rest) = upper.strip_prefix("TILT=") {
                seen_tilt = true;
                let geometry = rest.trim().to_string();
                let value = trimmed
                    .split_once('=')
                    .map(|(_, v)| v.trim().to_string())
                    .unwrap_or_default();
                tilt_line = Some((geometry, value));
                continue;
            }
            if let Some((key, value)) = trimmed.split_once(char::is_whitespace)
            {
                keywords.push((key.to_string(), value.trim().to_string()));
            } else {
                keywords.push((trimmed.to_string(), String::new()));
            }
        }

        if !seen_tilt {
            return Err(IesError::MissingTilt);
        }
        let (geometry_text, tilt_value) = tilt_line.unwrap_or_default();

        let tokens: Vec<&str> = after_tilt
            .iter()
            .flat_map(|line| line.split_whitespace())
            .collect();
        let mut cursor = 0usize;
        macro_rules! next {
            ($field:expr) => {
                take(&tokens, &mut cursor, $field)?
            };
        }

        let tilt = if tilt_value.eq_ignore_ascii_case("NONE") {
            None
        } else {
            let geometry =
                parse_number("tilt.geometry", &geometry_text)? as u32;
            let pairs =
                parse_count("tilt.angle_count", next!("tilt.angle_count"))?;
            let mut angles = Vec::with_capacity(pairs);
            let mut multipliers = Vec::with_capacity(pairs);
            for _ in 0..pairs {
                angles.push(parse_number("tilt.angle", next!("tilt.angle"))?);
                multipliers.push(parse_number(
                    "tilt.multiplier",
                    next!("tilt.multiplier"),
                )?);
            }
            Some(IesTilt {
                geometry,
                angles,
                multipliers,
            })
        };

        let num_lamps = parse_number("num_lamps", next!("num_lamps"))? as u32;
        let lumens_per_lamp =
            parse_number("lumens_per_lamp", next!("lumens_per_lamp"))?;
        let candela_multiplier =
            parse_number("candela_multiplier", next!("candela_multiplier"))?;
        let vertical_count =
            parse_count("vertical_angle_count", next!("vertical_angle_count"))?;
        let horizontal_count = parse_count(
            "horizontal_angle_count",
            next!("horizontal_angle_count"),
        )?;
        let photometric_type =
            parse_number("photometric_type", next!("photometric_type"))? as u32;
        let units_type =
            parse_number("units_type", next!("units_type"))? as u32;
        let opening_width =
            parse_number("opening_width", next!("opening_width"))?;
        let opening_height =
            parse_number("opening_height", next!("opening_height"))?;
        let opening_shape =
            parse_number("opening_shape", next!("opening_shape"))? as u32;

        let mut vertical_angles = Vec::with_capacity(vertical_count);
        for _ in 0..vertical_count {
            vertical_angles
                .push(parse_number("vertical_angle", next!("vertical_angle"))?);
        }
        let mut horizontal_angles = Vec::with_capacity(horizontal_count);
        for _ in 0..horizontal_count {
            horizontal_angles.push(parse_number(
                "horizontal_angle",
                next!("horizontal_angle"),
            )?);
        }
        check_ascending("vertical", &vertical_angles)?;
        check_ascending("horizontal", &horizontal_angles)?;

        let expected = vertical_count * horizontal_count;
        let mut candela = Vec::with_capacity(expected);
        for _ in 0..expected {
            let token = tokens.get(cursor).copied();
            let Some(token) = token else {
                return Err(IesError::TruncatedData {
                    expected,
                    found: candela.len(),
                });
            };
            cursor += 1;
            candela.push(parse_number("candela", token)? as f32);
        }

        Ok(Self {
            standard,
            keywords,
            tilt,
            num_lamps,
            lumens_per_lamp,
            candela_multiplier,
            photometric_type,
            units_type,
            opening_width,
            opening_height,
            opening_shape,
            vertical_angles,
            horizontal_angles,
            candela,
        })
    }

    /// `true` when the horizontal angles cover a full revolution.
    pub fn wraps_horizontally(&self) -> bool {
        match (
            self.horizontal_angles.first(),
            self.horizontal_angles.last(),
        ) {
            (Some(first), Some(last)) => last - first >= 360.0 - 1e-6,
            _ => false,
        }
    }

    /// Number of stored candela values.
    pub fn value_count(&self) -> usize {
        self.candela.len()
    }

    /// Candela at a vertical/horizontal angle pair, bilinearly interpolated.
    ///
    /// Angles outside the tabulated range clamp to the nearest sample. When
    /// the profile wraps horizontally the angle is folded into the tabulated
    /// revolution. Returns `None` for an empty profile.
    pub fn sample(
        &self,
        vertical_deg: f64,
        horizontal_deg: f64,
    ) -> Option<f64> {
        let vertical_count = self.vertical_angles.len();
        let horizontal_count = self.horizontal_angles.len();
        if vertical_count == 0
            || horizontal_count == 0
            || self.candela.len() != vertical_count * horizontal_count
            || !vertical_deg.is_finite()
            || !horizontal_deg.is_finite()
        {
            return None;
        }
        let (v_lo, v_hi, v_t) = locate(&self.vertical_angles, vertical_deg);

        let mut horizontal = horizontal_deg;
        let wrap = self.wraps_horizontally();
        if wrap {
            let first = self.horizontal_angles[0];
            let span = self.horizontal_angles[horizontal_count - 1] - first;
            if span > 0.0 {
                horizontal = first + (horizontal - first).rem_euclid(span);
            }
        }
        let (h_lo, h_hi, h_t) = if wrap
            && horizontal > self.horizontal_angles[horizontal_count - 1]
        {
            let first = self.horizontal_angles[0];
            let last = self.horizontal_angles[horizontal_count - 1];
            let span = first + 360.0 - last;
            let t = if span > 0.0 {
                (horizontal - last) / span
            } else {
                0.0
            };
            (horizontal_count - 1, 0, t)
        } else {
            locate(&self.horizontal_angles, horizontal)
        };

        let at = |h: usize, v: usize| {
            f64::from(self.candela[h * vertical_count + v])
        };
        let top = at(h_lo, v_lo) + (at(h_lo, v_hi) - at(h_lo, v_lo)) * v_t;
        let bottom = at(h_hi, v_lo) + (at(h_hi, v_hi) - at(h_hi, v_lo)) * v_t;
        let value = top + (bottom - top) * h_t;
        Some(value * self.candela_multiplier)
    }

    /// Largest candela value in the profile.
    pub fn max_candela(&self) -> f64 {
        f64::from(self.candela.iter().copied().fold(0.0f32, f32::max))
            * self.candela_multiplier
    }

    /// Rated lumens declared by the file (`num_lamps * lumens_per_lamp`).
    pub fn rated_lumens(&self) -> f64 {
        f64::from(self.num_lamps) * self.lumens_per_lamp
    }

    /// Flux in lumens obtained by integrating the stored distribution.
    ///
    /// Each tabulated cell is integrated with a midpoint rule over eight
    /// sub-steps in `sin(theta)` (the candela values are treated as linear in
    /// angle), and horizontal cells wrap when the profile covers a full
    /// revolution.
    pub fn total_flux_lumens(&self) -> f64 {
        const SUBSTEPS: usize = 8;
        let vertical_count = self.vertical_angles.len();
        let horizontal_count = self.horizontal_angles.len();
        if vertical_count < 2
            || horizontal_count < 1
            || self.candela.len() != vertical_count * horizontal_count
        {
            return 0.0;
        }
        let at = |h: usize, v: usize| {
            f64::from(self.candela[h * vertical_count + v])
        };
        let mut total = 0.0;
        let horizontal_cells = if self.wraps_horizontally() {
            horizontal_count
        } else {
            horizontal_count - 1
        };
        for cell in 0..horizontal_cells {
            let h0 = cell;
            let h1 = (cell + 1) % horizontal_count;
            let a0 = self.horizontal_angles[h0];
            let mut a1 = self.horizontal_angles[h1];
            if h1 == 0 {
                a1 += 360.0;
            }
            let delta_h = (a1 - a0).to_radians();
            if delta_h <= 0.0 {
                continue;
            }
            let mut column = 0.0;
            for v in 0..vertical_count - 1 {
                let t0 = self.vertical_angles[v];
                let t1 = self.vertical_angles[v + 1];
                let delta = (t1 - t0).to_radians();
                if delta <= 0.0 {
                    continue;
                }
                let (i0_lo, i0_hi) = (at(h0, v), at(h1, v));
                let (i1_lo, i1_hi) = (at(h0, v + 1), at(h1, v + 1));
                let step = delta / SUBSTEPS as f64;
                for sub in 0..SUBSTEPS {
                    let t = (t0
                        + (t1 - t0) * (sub as f64 + 0.5) / SUBSTEPS as f64)
                        .to_radians();
                    let w = (sub as f64 + 0.5) / SUBSTEPS as f64;
                    let i_lo = i0_lo + (i1_lo - i0_lo) * w;
                    let i_hi = i0_hi + (i1_hi - i0_hi) * w;
                    column += 0.5 * (i_lo + i_hi) * t.sin() * step;
                }
            }
            total += column * delta_h;
        }
        total * self.candela_multiplier
    }

    /// Resample the profile onto a uniform grid.
    ///
    /// Vertical samples span `[0, 180]` degrees; horizontal samples span
    /// `[0, 360)` degrees. The result is what a renderer uploads as a lookup
    /// texture.
    pub fn sampled(
        &self,
        vertical_samples: u32,
        horizontal_samples: u32,
    ) -> Result<IesDistribution, IesError> {
        if vertical_samples < 2
            || horizontal_samples < 1
            || vertical_samples > 1024
            || horizontal_samples > 1024
        {
            return Err(IesError::BadResolution {
                vertical: vertical_samples,
                horizontal: horizontal_samples,
            });
        }
        let vertical_angles: Vec<f64> = (0..vertical_samples)
            .map(|i| 180.0 * f64::from(i) / f64::from(vertical_samples - 1))
            .collect();
        let horizontal_angles: Vec<f64> = (0..horizontal_samples)
            .map(|i| 360.0 * f64::from(i) / f64::from(horizontal_samples))
            .collect();
        let mut candela = Vec::with_capacity(
            vertical_samples as usize * horizontal_samples as usize,
        );
        for horizontal in &horizontal_angles {
            for vertical in &vertical_angles {
                candela
                    .push(self.sample(*vertical, *horizontal).unwrap_or(0.0)
                        as f32);
            }
        }
        Ok(IesDistribution {
            vertical_angles,
            horizontal_angles,
            candela,
        })
    }
}

/// A uniformly resampled candela distribution.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct IesDistribution {
    /// Uniform vertical sample angles in degrees.
    pub vertical_angles: Vec<f64>,
    /// Uniform horizontal sample angles in degrees.
    pub horizontal_angles: Vec<f64>,
    /// Candela values, row-major (`horizontal` outer, `vertical` inner).
    pub candela: Vec<f32>,
}

impl IesDistribution {
    /// Number of stored values.
    pub fn len(&self) -> usize {
        self.candela.len()
    }

    /// `true` when the distribution holds no value.
    pub fn is_empty(&self) -> bool {
        self.candela.is_empty()
    }

    /// Bilinear lookup in the resampled grid; `None` for a degenerate grid.
    ///
    /// Vertical angles clamp to the tabulated range; horizontal angles wrap
    /// around a full revolution.
    pub fn sample(
        &self,
        vertical_deg: f64,
        horizontal_deg: f64,
    ) -> Option<f64> {
        let vertical_count = self.vertical_angles.len();
        let horizontal_count = self.horizontal_angles.len();
        if vertical_count == 0
            || horizontal_count == 0
            || self.candela.len() != vertical_count * horizontal_count
            || !vertical_deg.is_finite()
            || !horizontal_deg.is_finite()
        {
            return None;
        }
        let (v_lo, v_hi, v_t) = locate(&self.vertical_angles, vertical_deg);
        let step = 360.0 / horizontal_count as f64;
        let u = ((horizontal_deg - self.horizontal_angles[0]) / step)
            .rem_euclid(horizontal_count as f64);
        let h_lo = (u.floor() as usize) % horizontal_count;
        let h_hi = (h_lo + 1) % horizontal_count;
        let h_t = u - u.floor();
        let at = |h: usize, v: usize| {
            f64::from(self.candela[h * vertical_count + v])
        };
        let top = at(h_lo, v_lo) + (at(h_lo, v_hi) - at(h_lo, v_lo)) * v_t;
        let bottom = at(h_hi, v_lo) + (at(h_hi, v_hi) - at(h_hi, v_lo)) * v_t;
        Some(top + (bottom - top) * h_t)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIMPLE: &str = "IESNA:LM-63-2002\n[TEST] LAB-1\n[MANUFAC] \
                          MontRS\nTILT=NONE\n1 1000 1.0 3 2 1 2 0.1 0.1 0\n0 \
                          45 90\n0 360\n100 50 10\n100 50 10\n";

    #[test]
    fn parses_a_minimal_profile() {
        let profile = IesProfile::parse(SIMPLE).unwrap();
        assert_eq!(profile.standard.as_deref(), Some("IESNA:LM-63-2002"));
        assert_eq!(profile.keywords.len(), 2);
        assert_eq!(profile.keywords[0].0, "[TEST]");
        assert_eq!(profile.num_lamps, 1);
        assert_eq!(profile.lumens_per_lamp, 1000.0);
        assert_eq!(profile.vertical_angles, vec![0.0, 45.0, 90.0]);
        assert_eq!(profile.horizontal_angles, vec![0.0, 360.0]);
        assert_eq!(profile.value_count(), 6);
        assert!(profile.tilt.is_none());
        assert!(profile.wraps_horizontally());
    }

    #[test]
    fn samples_interpolate_and_clamp() {
        let profile = IesProfile::parse(SIMPLE).unwrap();
        assert_eq!(profile.sample(0.0, 0.0), Some(100.0));
        assert_eq!(profile.sample(90.0, 0.0), Some(10.0));
        let mid = profile.sample(22.5, 0.0).unwrap();
        assert!((mid - 75.0).abs() < 1e-9, "{mid}");
        assert_eq!(profile.sample(-10.0, 0.0), Some(100.0));
        assert_eq!(profile.sample(500.0, 0.0), Some(10.0));
        assert_eq!(profile.sample(f64::NAN, 0.0), None);
    }

    #[test]
    fn horizontal_wrapping_folds_angles() {
        let profile = IesProfile::parse(SIMPLE).unwrap();
        // 180 degrees is halfway between the two tabulated rows.
        let value = profile.sample(0.0, 180.0).unwrap();
        assert!((value - 100.0).abs() < 1e-9, "{value}");
        let wrapped = profile.sample(0.0, 720.0).unwrap();
        assert!((wrapped - 100.0).abs() < 1e-9, "{wrapped}");
    }

    #[test]
    fn integration_matches_a_known_sphere() {
        // An isotropic source: 100 cd everywhere integrates to 4*pi*100.
        let mut text = String::from(
            "IESNA:LM-63-2002\nTILT=NONE\n1 1000 1.0 3 2 1 2 0 0 0\n",
        );
        text.push_str("0 90 180\n0 360\n");
        for _ in 0..2 {
            for _ in 0..3 {
                text.push_str("100 ");
            }
            text.push('\n');
        }
        let profile = IesProfile::parse(&text).unwrap();
        let flux = profile.total_flux_lumens();
        let expected = 4.0 * std::f64::consts::PI * 100.0;
        assert!(
            (flux - expected).abs() / expected < 0.02,
            "{flux} vs {expected}"
        );
        assert_eq!(profile.max_candela(), 100.0);
        assert_eq!(profile.rated_lumens(), 1000.0);
    }

    #[test]
    fn tilt_data_is_parsed() {
        let text = "IESNA:LM-63-2002\nTILT=1\n3\n0 1.0\n45 0.9\n90 0.5\n1 \
                    1000 1.0 2 1 1 2 0 0 0\n0 90\n0\n100 50\n";
        let profile = IesProfile::parse(text).unwrap();
        let tilt = profile.tilt.as_ref().unwrap();
        assert_eq!(tilt.geometry, 1);
        assert_eq!(tilt.angles, vec![0.0, 45.0, 90.0]);
        assert_eq!(tilt.multipliers, vec![1.0, 0.9, 0.5]);
        assert_eq!(profile.value_count(), 2);
    }

    #[test]
    fn malformed_files_are_rejected() {
        assert_eq!(
            IesProfile::parse(
                "IESNA:LM-63-2002\n1 1000 1.0 1 1 1 2 0 0 0\n0\n0\n100\n"
            ),
            Err(IesError::MissingTilt)
        );
        let truncated =
            "TILT=NONE\n1 1000 1.0 3 2 1 2 0 0 0\n0 45 90\n0 360\n100 50 10\n";
        assert!(matches!(
            IesProfile::parse(truncated),
            Err(IesError::TruncatedData {
                expected: 6,
                found: 3
            })
        ));
        let bad_token = "TILT=NONE\n1 1000 1.0 1 1 1 2 0 0 0\nzero\n0\n100\n";
        assert!(matches!(
            IesProfile::parse(bad_token),
            Err(IesError::BadToken {
                field: "vertical_angle",
                ..
            })
        ));
        let bad_count = "TILT=NONE\n1 1000 1.0 0 1 1 2 0 0 0\n0\n0\n100\n";
        assert!(matches!(
            IesProfile::parse(bad_count),
            Err(IesError::BadCount { .. })
        ));
        let unsorted = "TILT=NONE\n1 1000 1.0 2 1 1 2 0 0 0\n90 0\n0\n100 50\n";
        assert!(matches!(
            IesProfile::parse(unsorted),
            Err(IesError::UnsortedAngles {
                axis: "vertical",
                index: 1
            })
        ));
        let missing = "TILT=NONE\n1 1000 1.0\n";
        assert!(matches!(
            IesProfile::parse(missing),
            Err(IesError::MissingParameter("vertical_angle_count"))
        ));
    }

    #[test]
    fn resampling_produces_a_uniform_grid() {
        let profile = IesProfile::parse(SIMPLE).unwrap();
        let distribution = profile.sampled(5, 8).unwrap();
        assert_eq!(distribution.len(), 40);
        assert_eq!(distribution.vertical_angles.len(), 5);
        assert_eq!(distribution.horizontal_angles.len(), 8);
        assert_eq!(distribution.vertical_angles[4], 180.0);
        let value = distribution.sample(0.0, 0.0).unwrap();
        assert!((value - 100.0).abs() < 1e-6, "{value}");
        assert!(matches!(
            profile.sampled(1, 8),
            Err(IesError::BadResolution { .. })
        ));
        let empty = IesProfile {
            vertical_angles: Vec::new(),
            horizontal_angles: Vec::new(),
            candela: Vec::new(),
            ..profile
        };
        assert_eq!(empty.sample(0.0, 0.0), None);
        assert_eq!(empty.total_flux_lumens(), 0.0);
    }

    #[test]
    fn profiles_roundtrip_through_serde() {
        let profile = IesProfile::parse(SIMPLE).unwrap();
        let json = serde_json::to_string(&profile).unwrap();
        let back: IesProfile = serde_json::from_str(&json).unwrap();
        assert_eq!(back, profile);
    }
}
