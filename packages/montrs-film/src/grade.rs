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

//! Colour grade: exposure, contrast, saturation, temperature, tint,
//! lift/gamma/gain, monotone 1D curves, a trilinear 3D LUT, HSL qualifiers,
//! power windows, film looks and deterministic application to frames.
//!
//! All primaries operate on linear-light RGB (`montrs_math::Rgb`). The
//! pipeline order is fixed and documented on [`Grade::apply_rgb`], so the
//! same grade always produces the same bytes.

use crate::timeline::Frame;
use montrs_math::{Rgb, Rgba};
use serde::{Deserialize, Serialize};

/// Errors from curve, LUT or grade construction.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum GradeError {
    /// A curve needs at least two control points.
    #[error("a curve needs at least two control points")]
    CurveTooFewPoints,
    /// Curve control-point x values must be strictly increasing.
    #[error(
        "curve x values must be strictly increasing, got {x} after {previous}"
    )]
    CurveNotIncreasing {
        /// The offending x value.
        x: u32,
        /// The previous x value, scaled by 1e6 for exact comparison.
        previous: u32,
    },
    /// A curve coordinate or value was not finite.
    #[error("curve control point is not finite")]
    NonFiniteCurve,
    /// A 3D LUT must have size at least 2.
    #[error("LUT size must be at least 2, got {0}")]
    LutTooSmall(usize),
    /// The LUT data length did not equal `size^3`.
    #[error("LUT expects {expected} entries but got {actual}")]
    LutLengthMismatch {
        /// Expected entry count.
        expected: usize,
        /// Actual entry count.
        actual: usize,
    },
    /// A LUT entry was NaN or infinite.
    #[error("LUT entry {0} is not finite")]
    NonFiniteLut(usize),
}

/// One control point of a 1D curve, in `[0, 1]`.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct CurvePoint {
    /// Input value.
    pub x: f32,
    /// Output value.
    pub y: f32,
}

impl CurvePoint {
    /// Construct a control point.
    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }
}

/// Monotone 1D response curve built from control points using
/// Fritsch-Carlson cubic Hermite interpolation.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Curve {
    /// Control points, sorted by strictly increasing `x`.
    pub points: Vec<CurvePoint>,
}

impl Curve {
    /// Validate and build a curve.
    pub fn new(points: Vec<CurvePoint>) -> Result<Self, GradeError> {
        if points.len() < 2 {
            return Err(GradeError::CurveTooFewPoints);
        }
        for (index, point) in points.iter().enumerate() {
            if !point.x.is_finite() || !point.y.is_finite() {
                return Err(GradeError::NonFiniteCurve);
            }
            if index > 0 && point.x <= points[index - 1].x {
                return Err(GradeError::CurveNotIncreasing {
                    x: (point.x.clamp(0.0, 1.0) * 1_000_000.0) as u32,
                    previous: (points[index - 1].x.clamp(0.0, 1.0)
                        * 1_000_000.0) as u32,
                });
            }
        }
        Ok(Self { points })
    }

    /// The identity curve through `(0, 0)` and `(1, 1)`.
    pub fn identity() -> Self {
        Self {
            points: vec![CurvePoint::new(0.0, 0.0), CurvePoint::new(1.0, 1.0)],
        }
    }

    /// Build a curve from `(x, y)` pairs.
    pub fn from_pairs(pairs: &[(f32, f32)]) -> Result<Self, GradeError> {
        Self::new(pairs.iter().map(|&(x, y)| CurvePoint::new(x, y)).collect())
    }

    fn tangents(&self) -> Vec<f32> {
        let n = self.points.len();
        if n < 2 {
            return vec![1.0; n];
        }
        let mut h = Vec::with_capacity(n - 1);
        let mut delta = Vec::with_capacity(n - 1);
        for i in 0..n - 1 {
            let dx = self.points[i + 1].x - self.points[i].x;
            let dy = self.points[i + 1].y - self.points[i].y;
            h.push(dx);
            delta.push(if dx > 0.0 { dy / dx } else { 0.0 });
        }
        let mut m = vec![0.0f32; n];
        m[0] = delta[0];
        m[n - 1] = delta[n - 2];
        for i in 1..n - 1 {
            let d0 = delta[i - 1];
            let d1 = delta[i];
            if d0 * d1 <= 0.0 {
                m[i] = 0.0;
            } else {
                let w1 = 2.0 * h[i] + h[i - 1];
                let w2 = h[i] + 2.0 * h[i - 1];
                m[i] = (w1 + w2) / (w1 / d0 + w2 / d1);
            }
        }
        m
    }

    /// Evaluate the curve at `x`. Values outside the control-point range
    /// clamp to the nearest endpoint; a degenerate curve acts as identity.
    pub fn eval(&self, x: f32) -> f32 {
        if !x.is_finite() {
            return 0.0;
        }
        let points = &self.points;
        if points.len() < 2 {
            return x.clamp(0.0, 1.0);
        }
        if x <= points[0].x {
            return points[0].y.clamp(0.0, 1.0);
        }
        let last = points.len() - 1;
        if x >= points[last].x {
            return points[last].y.clamp(0.0, 1.0);
        }
        let m = self.tangents();
        let mut i = 0;
        while i + 1 < points.len() && points[i + 1].x < x {
            i += 1;
        }
        i = i.min(last - 1);
        let p0 = points[i];
        let p1 = points[i + 1];
        let h = p1.x - p0.x;
        if h <= 0.0 {
            return p0.y.clamp(0.0, 1.0);
        }
        let t = (x - p0.x) / h;
        let t2 = t * t;
        let t3 = t2 * t;
        let h00 = 2.0 * t3 - 3.0 * t2 + 1.0;
        let h10 = t3 - 2.0 * t2 + t;
        let h01 = -2.0 * t3 + 3.0 * t2;
        let h11 = t3 - t2;
        let value =
            h00 * p0.y + h10 * h * m[i] + h01 * p1.y + h11 * h * m[i + 1];
        value.clamp(0.0, 1.0)
    }

    /// Precompute a lookup table of `size` evenly spaced samples over
    /// `[0, 1]`.
    pub fn bake(&self, size: usize) -> Vec<f32> {
        if size == 0 {
            return Vec::new();
        }
        if size == 1 {
            return vec![self.eval(0.0)];
        }
        (0..size)
            .map(|i| self.eval(i as f32 / (size - 1) as f32))
            .collect()
    }
}

/// Per-channel and master 1D curves, applied channel-first then master.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ChannelCurves {
    /// Master curve.
    pub master: Curve,
    /// Red channel curve.
    pub red: Curve,
    /// Green channel curve.
    pub green: Curve,
    /// Blue channel curve.
    pub blue: Curve,
}

impl Default for ChannelCurves {
    fn default() -> Self {
        Self {
            master: Curve::identity(),
            red: Curve::identity(),
            green: Curve::identity(),
            blue: Curve::identity(),
        }
    }
}

impl ChannelCurves {
    /// `true` when every curve is the identity.
    pub fn is_identity(&self) -> bool {
        [&self.master, &self.red, &self.green, &self.blue]
            .iter()
            .all(|curve| {
                curve.points.len() == 2
                    && curve.points[0] == CurvePoint::new(0.0, 0.0)
                    && curve.points[1] == CurvePoint::new(1.0, 1.0)
            })
    }

    /// Apply red/green/blue curves and then the master curve.
    pub fn apply(&self, color: Rgb) -> Rgb {
        let r = self.master.eval(self.red.eval(color.r));
        let g = self.master.eval(self.green.eval(color.g));
        let b = self.master.eval(self.blue.eval(color.b));
        Rgb::new(r, g, b)
    }
}

/// A 3D colour lookup table with red varying fastest, green next and blue
/// slowest, sampled with trilinear interpolation.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Lut3d {
    size: usize,
    data: Vec<Rgb>,
}

impl Lut3d {
    /// Build and validate a 3D LUT.
    pub fn new(size: usize, data: Vec<Rgb>) -> Result<Self, GradeError> {
        if size < 2 {
            return Err(GradeError::LutTooSmall(size));
        }
        let expected = size
            .checked_mul(size)
            .and_then(|v| v.checked_mul(size))
            .ok_or(GradeError::LutLengthMismatch {
                expected: usize::MAX,
                actual: data.len(),
            })?;
        if data.len() != expected {
            return Err(GradeError::LutLengthMismatch {
                expected,
                actual: data.len(),
            });
        }
        for (index, entry) in data.iter().enumerate() {
            if !entry.is_finite() {
                return Err(GradeError::NonFiniteLut(index));
            }
        }
        Ok(Self { size, data })
    }

    /// The identity LUT of the given size.
    pub fn identity(size: usize) -> Result<Self, GradeError> {
        if size < 2 {
            return Err(GradeError::LutTooSmall(size));
        }
        let denom = (size - 1) as f32;
        let mut data = Vec::with_capacity(size * size * size);
        for b in 0..size {
            for g in 0..size {
                for r in 0..size {
                    data.push(Rgb::new(
                        r as f32 / denom,
                        g as f32 / denom,
                        b as f32 / denom,
                    ));
                }
            }
        }
        Self::new(size, data)
    }

    /// Grid size along each axis.
    pub fn size(&self) -> usize {
        self.size
    }

    /// Entry at an integer grid coordinate, or `None` when out of range.
    pub fn at(&self, r: usize, g: usize, b: usize) -> Option<Rgb> {
        if r >= self.size || g >= self.size || b >= self.size {
            return None;
        }
        self.data.get((b * self.size + g) * self.size + r).copied()
    }

    /// Sample the LUT at a linear RGB colour, clamping the input to `[0, 1]`
    /// and interpolating trilinearly between the eight surrounding entries.
    pub fn sample(&self, color: Rgb) -> Rgb {
        let max = (self.size - 1) as f32;
        let scale = |v: f32| {
            let c = if v.is_finite() {
                v.clamp(0.0, 1.0)
            } else {
                0.0
            };
            c * max
        };
        let (r, g, b) = (scale(color.r), scale(color.g), scale(color.b));
        let lo = |v: f32| (v.floor() as usize).min(self.size - 1);
        let hi = |v: f32| ((v.ceil() as usize).min(self.size - 1)).max(lo(v));
        let frac = |v: f32| v - v.floor();
        let (r0, r1, fr) = (lo(r), hi(r), frac(r));
        let (g0, g1, fg) = (lo(g), hi(g), frac(g));
        let (b0, b1, fb) = (lo(b), hi(b), frac(b));
        let corner = |ri: usize, gi: usize, bi: usize| {
            self.data[(bi * self.size + gi) * self.size + ri]
        };
        let c000 = corner(r0, g0, b0);
        let c100 = corner(r1, g0, b0);
        let c010 = corner(r0, g1, b0);
        let c110 = corner(r1, g1, b0);
        let c001 = corner(r0, g0, b1);
        let c101 = corner(r1, g0, b1);
        let c011 = corner(r0, g1, b1);
        let c111 = corner(r1, g1, b1);
        let c00 = c000.lerp(c100, fr);
        let c10 = c010.lerp(c110, fr);
        let c01 = c001.lerp(c101, fr);
        let c11 = c011.lerp(c111, fr);
        let c0 = c00.lerp(c10, fg);
        let c1 = c01.lerp(c11, fg);
        c0.lerp(c1, fb)
    }
}

/// Primary colour grade parameters.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Grade {
    /// Exposure in stops (linear gain `2^exposure`).
    pub exposure: f32,
    /// Contrast multiplier around the 0.18 linear pivot; `1.0` is neutral.
    pub contrast: f32,
    /// Saturation multiplier; `1.0` is neutral, `0.0` is monochrome.
    pub saturation: f32,
    /// White-balance temperature in `[-1, 1]`; positive warms.
    pub temperature: f32,
    /// White-balance tint in `[-1, 1]`; positive shifts toward magenta.
    pub tint: f32,
    /// Per-channel lift (shadow offset), neutral `[0, 0, 0]`.
    pub lift: [f32; 3],
    /// Per-channel gamma, neutral `[1, 1, 1]`.
    pub gamma: [f32; 3],
    /// Per-channel gain, neutral `[1, 1, 1]`.
    pub gain: [f32; 3],
    /// Optional 1D channel curves.
    pub curves: Option<ChannelCurves>,
    /// Optional 3D LUT applied last.
    pub lut: Option<Lut3d>,
}

impl Default for Grade {
    fn default() -> Self {
        Self {
            exposure: 0.0,
            contrast: 1.0,
            saturation: 1.0,
            temperature: 0.0,
            tint: 0.0,
            lift: [0.0; 3],
            gamma: [1.0; 3],
            gain: [1.0; 3],
            curves: None,
            lut: None,
        }
    }
}

fn sanitize(value: f32) -> f32 {
    if value.is_finite() { value } else { 0.0 }
}

impl Grade {
    /// `true` when the grade leaves colours unchanged.
    pub fn is_neutral(&self) -> bool {
        *self == Self::default()
            || (self.exposure == 0.0
                && self.contrast == 1.0
                && self.saturation == 1.0
                && self.temperature == 0.0
                && self.tint == 0.0
                && self.lift == [0.0; 3]
                && self.gamma == [1.0; 3]
                && self.gain == [1.0; 3]
                && self.curves.as_ref().is_none_or(ChannelCurves::is_identity)
                && self.lut.is_none())
    }

    /// Apply the primary pipeline to a linear-light colour.
    ///
    /// Order: exposure -> temperature/tint -> lift/gamma/gain -> channel and
    /// master curves -> contrast -> saturation -> 3D LUT. Non-finite inputs
    /// are treated as zero and negative results are clamped to zero.
    pub fn apply_rgb(&self, color: Rgb) -> Rgb {
        let mut c =
            Rgb::new(sanitize(color.r), sanitize(color.g), sanitize(color.b));
        // 1. Exposure.
        let ev = sanitize(self.exposure).clamp(-32.0, 32.0);
        c = c * 2.0f32.powf(ev);
        // 2. Temperature and tint.
        let temp = sanitize(self.temperature).clamp(-1.0, 1.0);
        let tint = sanitize(self.tint).clamp(-1.0, 1.0);
        c.r *= 1.0 + 0.25 * temp + 0.1 * tint;
        c.g *= 1.0 - 0.2 * tint;
        c.b *= 1.0 - 0.25 * temp + 0.1 * tint;
        // 3. Lift/gamma/gain per channel.
        let mut out = [0.0f32; 3];
        let src = [c.r, c.g, c.b];
        for i in 0..3 {
            let lift = sanitize(self.lift[i]);
            let gain = sanitize(self.gain[i]);
            let gamma = sanitize(self.gamma[i]);
            let g = if gamma > 1e-4 { gamma } else { 1.0 };
            let mapped = (src[i] * (gain - lift) + lift).max(0.0);
            out[i] = mapped.powf(1.0 / g);
        }
        c = Rgb::new(out[0], out[1], out[2]);
        // 4. Curves (channel then master).
        if let Some(curves) = &self.curves {
            c = curves.apply(c);
        }
        // 5. Contrast around the 0.18 linear pivot.
        let contrast = sanitize(self.contrast);
        c = (c - Rgb::new(0.18, 0.18, 0.18)) * contrast
            + Rgb::new(0.18, 0.18, 0.18);
        // 6. Saturation via Rec.709 luminance.
        let saturation = sanitize(self.saturation);
        let luma = c.luminance();
        let gray = Rgb::new(luma, luma, luma);
        c = gray + (c - gray) * saturation;
        // 7. 3D LUT.
        if let Some(lut) = &self.lut {
            c = lut.sample(c);
        }
        Rgb::new(
            if c.r.is_finite() { c.r.max(0.0) } else { 0.0 },
            if c.g.is_finite() { c.g.max(0.0) } else { 0.0 },
            if c.b.is_finite() { c.b.max(0.0) } else { 0.0 },
        )
    }

    /// Apply the primary pipeline to a straight-alpha RGBA colour, preserving
    /// alpha.
    pub fn apply_rgba(&self, color: Rgba) -> Rgba {
        let rgb = self.apply_rgb(color.rgb());
        Rgba::new(rgb.r, rgb.g, rgb.b, color.a)
    }

    /// Apply the grade to every pixel of a frame with the result clamped to
    /// `[0, 1]` and alpha preserved.
    pub fn apply_frame(&self, frame: &Frame) -> Frame {
        frame.map(|px| {
            let graded = self.apply_rgb(px.rgb()).saturate();
            Rgba::new(graded.r, graded.g, graded.b, px.a)
        })
    }

    /// Preset grade for a named film look.
    pub fn for_look(look: FilmLook) -> Grade {
        match look {
            FilmLook::Neutral => Grade::default(),
            FilmLook::Portra => Grade {
                temperature: 0.18,
                contrast: 0.92,
                saturation: 0.9,
                lift: [0.012, 0.008, 0.004],
                gain: [1.03, 1.0, 0.97],
                ..Grade::default()
            },
            FilmLook::Velvia => Grade {
                temperature: -0.06,
                contrast: 1.28,
                saturation: 1.35,
                gain: [1.02, 1.0, 1.02],
                ..Grade::default()
            },
            FilmLook::Cinestill800T => Grade {
                temperature: -0.28,
                tint: 0.06,
                contrast: 1.08,
                saturation: 1.05,
                lift: [0.0, 0.006, 0.02],
                gain: [0.95, 1.0, 1.06],
                ..Grade::default()
            },
            FilmLook::BleachBypass => Grade {
                contrast: 1.32,
                saturation: 0.32,
                gamma: [0.92, 0.92, 0.92],
                ..Grade::default()
            },
            FilmLook::TealOrange => Grade {
                contrast: 1.12,
                saturation: 1.1,
                lift: [-0.005, 0.0, 0.02],
                gain: [1.06, 1.0, 0.92],
                ..Grade::default()
            },
            FilmLook::Noir => Grade {
                contrast: 1.45,
                saturation: 0.0,
                curves: Some(ChannelCurves {
                    master: Curve::from_pairs(&[
                        (0.0, 0.02),
                        (0.25, 0.18),
                        (0.5, 0.5),
                        (0.75, 0.84),
                        (1.0, 0.98),
                    ])
                    .unwrap_or_else(|_| Curve::identity()),
                    ..ChannelCurves::default()
                }),
                ..Grade::default()
            },
        }
    }
}

/// Named film look presets.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum FilmLook {
    /// No look (identity grade).
    Neutral,
    /// Warm, soft negative stock.
    Portra,
    /// Saturated, punchy transparency stock.
    Velvia,
    /// Cool tungsten-balanced cine stock.
    Cinestill800T,
    /// Desaturated, high-contrast silver-retention look.
    BleachBypass,
    /// Teal shadows and orange highlights.
    TealOrange,
    /// Monochrome high-contrast noir.
    Noir,
}

impl FilmLook {
    /// Every look in stable order.
    pub const ALL: [FilmLook; 7] = [
        FilmLook::Neutral,
        FilmLook::Portra,
        FilmLook::Velvia,
        FilmLook::Cinestill800T,
        FilmLook::BleachBypass,
        FilmLook::TealOrange,
        FilmLook::Noir,
    ];

    /// Preset grade for this look.
    pub fn grade(self) -> Grade {
        Grade::for_look(self)
    }

    /// Stable lowercase name.
    pub fn name(self) -> &'static str {
        match self {
            FilmLook::Neutral => "neutral",
            FilmLook::Portra => "portra",
            FilmLook::Velvia => "velvia",
            FilmLook::Cinestill800T => "cinestill800t",
            FilmLook::BleachBypass => "bleach-bypass",
            FilmLook::TealOrange => "teal-orange",
            FilmLook::Noir => "noir",
        }
    }
}

fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    if edge1 <= edge0 {
        return if x >= edge1 { 1.0 } else { 0.0 };
    }
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Convert linear RGB to HSL (hue degrees in `[0, 360)`, saturation and
/// lightness in `[0, 1]`) using the sRGB-encoded components.
pub fn rgb_to_hsl(color: Rgb) -> (f32, f32, f32) {
    let enc = color.saturate().to_srgb();
    let r = if enc.r.is_finite() {
        enc.r.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let g = if enc.g.is_finite() {
        enc.g.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let b = if enc.b.is_finite() {
        enc.b.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) / 2.0;
    let delta = max - min;
    if delta <= 1e-7 {
        return (0.0, 0.0, l);
    }
    let s = if l > 0.5 {
        delta / (2.0 - max - min)
    } else {
        delta / (max + min)
    };
    let h = if max == r {
        60.0 * (((g - b) / delta) % 6.0)
    } else if max == g {
        60.0 * ((b - r) / delta + 2.0)
    } else {
        60.0 * ((r - g) / delta + 4.0)
    };
    let h = if h < 0.0 { h + 360.0 } else { h };
    (h, s.clamp(0.0, 1.0), l.clamp(0.0, 1.0))
}

/// Convert HSL (hue degrees, saturation, lightness) to linear-light RGB.
pub fn hsl_to_rgb(hue: f32, saturation: f32, lightness: f32) -> Rgb {
    let h = if hue.is_finite() {
        hue.rem_euclid(360.0)
    } else {
        0.0
    };
    let s = if saturation.is_finite() {
        saturation.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let l = if lightness.is_finite() {
        lightness.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let hp = h / 60.0;
    let x = c * (1.0 - (hp % 2.0 - 1.0).abs());
    let (r1, g1, b1) = match hp as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = l - c / 2.0;
    Rgb::from_srgb(r1 + m, g1 + m, b1 + m)
}

fn band_matte(value: f32, min: f32, max: f32, softness: f32) -> f32 {
    if value < min - softness || value > max + softness {
        return 0.0;
    }
    if value < min {
        return smoothstep(min - softness, min, value);
    }
    if value > max {
        return 1.0 - smoothstep(max, max + softness, value);
    }
    1.0
}

/// Primary HSL qualifier selecting pixels inside hue, saturation and
/// luminance windows with soft edges.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct HslQualifier {
    /// Hue centre in degrees `[0, 360)`.
    pub hue_center: f32,
    /// Hue half-width in degrees `[0, 180]`.
    pub hue_range: f32,
    /// Minimum saturation `[0, 1]`.
    pub saturation_min: f32,
    /// Maximum saturation `[0, 1]`.
    pub saturation_max: f32,
    /// Minimum lightness `[0, 1]`.
    pub luminance_min: f32,
    /// Maximum lightness `[0, 1]`.
    pub luminance_max: f32,
    /// Feather fraction in `[0, 1]` applied to each window edge.
    pub softness: f32,
    /// Invert the resulting matte.
    pub invert: bool,
}

impl Default for HslQualifier {
    fn default() -> Self {
        Self {
            hue_center: 0.0,
            hue_range: 180.0,
            saturation_min: 0.0,
            saturation_max: 1.0,
            luminance_min: 0.0,
            luminance_max: 1.0,
            softness: 0.0,
            invert: false,
        }
    }
}

impl HslQualifier {
    /// Matte weight in `[0, 1]` for a colour.
    pub fn matte(&self, color: Rgb) -> f32 {
        let (h, s, l) = rgb_to_hsl(color);
        let center = if self.hue_center.is_finite() {
            self.hue_center.rem_euclid(360.0)
        } else {
            0.0
        };
        let range = if self.hue_range.is_finite() {
            self.hue_range.clamp(0.0, 180.0)
        } else {
            180.0
        };
        let raw_distance = (h - center).abs();
        let distance = raw_distance.min(360.0 - raw_distance);
        let hue_feather = range * self.softness.clamp(0.0, 1.0);
        let hue_w = if distance <= range - hue_feather {
            1.0
        } else if distance >= range {
            0.0
        } else {
            1.0 - smoothstep(range - hue_feather, range, distance)
        };
        let width = (self.saturation_max - self.saturation_min).max(0.0);
        let lum_width = (self.luminance_max - self.luminance_min).max(0.0);
        let sat_w = band_matte(
            s,
            self.saturation_min,
            self.saturation_max,
            width * 0.5 * self.softness.clamp(0.0, 1.0),
        );
        let lum_w = band_matte(
            l,
            self.luminance_min,
            self.luminance_max,
            lum_width * 0.5 * self.softness.clamp(0.0, 1.0),
        );
        let matte = (hue_w * sat_w * lum_w).clamp(0.0, 1.0);
        if self.invert { 1.0 - matte } else { matte }
    }
}

/// Shape of a power window mask.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum WindowShape {
    /// Elliptical window.
    Ellipse,
    /// Rectangular window.
    Rectangle,
}

/// Feathered power window over normalised frame coordinates `[0, 1]`.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct PowerWindow {
    /// Shape of the window.
    pub shape: WindowShape,
    /// Centre in normalised coordinates.
    pub center: (f32, f32),
    /// Half-extents along the rotated axes.
    pub radius: (f32, f32),
    /// Rotation in degrees (clockwise).
    pub rotation_deg: f32,
    /// Feather fraction in `[0, 1]`.
    pub softness: f32,
    /// Invert the mask.
    pub invert: bool,
}

impl PowerWindow {
    /// Elliptical window with the given centre, radius and softness.
    pub fn ellipse(
        center: (f32, f32),
        radius: (f32, f32),
        softness: f32,
    ) -> Self {
        Self {
            shape: WindowShape::Ellipse,
            center,
            radius,
            rotation_deg: 0.0,
            softness,
            invert: false,
        }
    }

    /// Matte weight in `[0, 1]` at normalised frame coordinates `uv`.
    pub fn matte(&self, uv: (f32, f32)) -> f32 {
        let rx = self.radius.0.abs();
        let ry = self.radius.1.abs();
        if rx <= 1e-6 || ry <= 1e-6 {
            return if self.invert { 1.0 } else { 0.0 };
        }
        let dx = uv.0 - self.center.0;
        let dy = uv.1 - self.center.1;
        let angle = if self.rotation_deg.is_finite() {
            self.rotation_deg.to_radians()
        } else {
            0.0
        };
        let (sin, cos) = angle.sin_cos();
        let lx = dx * cos + dy * sin;
        let ly = -dx * sin + dy * cos;
        let normalized = match self.shape {
            WindowShape::Ellipse => {
                ((lx / rx).powi(2) + (ly / ry).powi(2)).sqrt()
            }
            WindowShape::Rectangle => (lx / rx).abs().max((ly / ry).abs()),
        };
        let soft = self.softness.clamp(0.0, 1.0);
        let inner = 1.0 - soft;
        let mut mask = if normalized <= inner {
            1.0
        } else if normalized >= 1.0 {
            0.0
        } else {
            1.0 - smoothstep(inner, 1.0, normalized)
        };
        if self.invert {
            mask = 1.0 - mask;
        }
        mask.clamp(0.0, 1.0)
    }
}

/// A secondary correction driven by an HSL qualifier and an optional power
/// window.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Secondary {
    /// Colour qualifier.
    pub qualifier: HslQualifier,
    /// Optional spatial window.
    pub window: Option<PowerWindow>,
    /// Grade applied inside the matte.
    pub grade: Grade,
}

impl Secondary {
    /// Apply the secondary to a colour at normalised position `uv`,
    /// blending toward the corrected result by the combined matte.
    pub fn apply(&self, color: Rgb, uv: (f32, f32)) -> Rgb {
        let mut weight = self.qualifier.matte(color);
        if let Some(window) = &self.window {
            weight *= window.matte(uv);
        }
        if weight <= 0.0 {
            return color;
        }
        let target = self.grade.apply_rgb(color);
        color.lerp(target, weight.clamp(0.0, 1.0))
    }
}

/// Primary grade plus an ordered list of secondary corrections.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct GradeStack {
    /// Primary grade.
    pub primary: Grade,
    /// Secondary corrections applied in order after the primary.
    pub secondaries: Vec<Secondary>,
}

impl GradeStack {
    /// Build a stack from a primary grade.
    pub fn new(primary: Grade) -> Self {
        Self {
            primary,
            secondaries: Vec::new(),
        }
    }

    /// Append a secondary correction.
    pub fn push(&mut self, secondary: Secondary) -> &mut Self {
        self.secondaries.push(secondary);
        self
    }

    /// Apply the primary and every secondary at normalised position `uv`.
    pub fn apply_rgb(&self, color: Rgb, uv: (f32, f32)) -> Rgb {
        let mut c = self.primary.apply_rgb(color);
        for secondary in &self.secondaries {
            c = secondary.apply(c, uv);
        }
        Rgb::new(
            if c.r.is_finite() { c.r.max(0.0) } else { 0.0 },
            if c.g.is_finite() { c.g.max(0.0) } else { 0.0 },
            if c.b.is_finite() { c.b.max(0.0) } else { 0.0 },
        )
    }

    /// Apply the stack to every pixel of a frame, using pixel centres as
    /// normalised coordinates and clamping the output to `[0, 1]`.
    pub fn apply_frame(&self, frame: &Frame) -> Frame {
        let width = frame.width().max(1) as f32;
        let height = frame.height().max(1) as f32;
        let mut out = Frame::new(frame.width(), frame.height(), Rgba::black())
            .unwrap_or_else(|_| frame.clone());
        for y in 0..frame.height() {
            for x in 0..frame.width() {
                let uv = ((x as f32 + 0.5) / width, (y as f32 + 0.5) / height);
                if let Some(px) = frame.get(x, y) {
                    let graded = self.apply_rgb(px.rgb(), uv).saturate();
                    let _ = out.set(
                        x,
                        y,
                        Rgba::new(graded.r, graded.g, graded.b, px.a),
                    );
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn neutral_grade_is_identity() {
        let grade = Grade::default();
        assert!(grade.is_neutral());
        let c = Rgb::new(0.2, 0.4, 0.6);
        assert_eq!(grade.apply_rgb(c), c);
        assert!(Grade::for_look(FilmLook::Neutral).is_neutral());
    }

    #[test]
    fn exposure_contrast_and_saturation_behave() {
        let exposure = Grade {
            exposure: 1.0,
            ..Grade::default()
        };
        let c = exposure.apply_rgb(Rgb::new(0.1, 0.2, 0.05));
        assert!((c.r - 0.2).abs() < 1e-6);
        assert!((c.g - 0.4).abs() < 1e-6);
        let mono = Grade {
            saturation: 0.0,
            ..Grade::default()
        };
        let gray = mono.apply_rgb(Rgb::new(0.8, 0.1, 0.3));
        assert!(
            (gray.r - gray.g).abs() < 1e-6 && (gray.g - gray.b).abs() < 1e-6
        );
        let contrast = Grade {
            contrast: 2.0,
            ..Grade::default()
        };
        let pivot = contrast.apply_rgb(Rgb::new(0.18, 0.18, 0.18));
        assert!((pivot.r - 0.18).abs() < 1e-6);
        let bright = contrast.apply_rgb(Rgb::new(0.3, 0.3, 0.3));
        assert!(bright.r > 0.3);
    }

    #[test]
    fn temperature_and_tint_shift_channels() {
        let warm = Grade {
            temperature: 1.0,
            ..Grade::default()
        };
        let c = warm.apply_rgb(Rgb::new(0.5, 0.5, 0.5));
        assert!(c.r > c.g && c.g > c.b);
        let magenta = Grade {
            tint: 1.0,
            ..Grade::default()
        };
        let m = magenta.apply_rgb(Rgb::new(0.5, 0.5, 0.5));
        assert!(m.g < m.r && m.g < m.b);
    }

    #[test]
    fn lift_gamma_gain_map_endpoints() {
        let grade = Grade {
            lift: [0.1, 0.0, 0.0],
            gain: [1.2, 1.0, 1.0],
            gamma: [1.0, 1.0, 1.0],
            ..Grade::default()
        };
        let black = grade.apply_rgb(Rgb::new(0.0, 0.0, 0.0));
        assert!((black.r - 0.1).abs() < 1e-6);
        let white = grade.apply_rgb(Rgb::new(1.0, 0.0, 0.0));
        assert!((white.r - 1.2).abs() < 1e-5);
        let gamma = Grade {
            gamma: [2.0, 1.0, 1.0],
            ..Grade::default()
        };
        let g = gamma.apply_rgb(Rgb::new(0.25, 0.0, 0.0));
        assert!((g.r - 0.5).abs() < 1e-5);
    }

    #[test]
    fn monotone_curve_is_monotone_and_validated() {
        let curve = Curve::from_pairs(&[
            (0.0, 0.0),
            (0.25, 0.1),
            (0.5, 0.5),
            (1.0, 1.0),
        ])
        .unwrap();
        let mut prev = curve.eval(0.0);
        for i in 1..=100 {
            let v = curve.eval(i as f32 / 100.0);
            assert!(v >= prev - 1e-5, "not monotone at {i}");
            prev = v;
        }
        assert_eq!(curve.eval(0.0), 0.0);
        assert!((curve.eval(1.0) - 1.0).abs() < 1e-6);
        let identifier = Curve::identity();
        assert!((identifier.eval(0.37) - 0.37).abs() < 1e-5);
        assert_eq!(
            Curve::new(vec![CurvePoint::new(0.0, 0.0)]),
            Err(GradeError::CurveTooFewPoints)
        );
        assert!(matches!(
            Curve::from_pairs(&[(0.5, 0.0), (0.5, 1.0)]),
            Err(GradeError::CurveNotIncreasing { .. })
        ));
        assert!(matches!(
            Curve::from_pairs(&[(0.0, f32::NAN), (1.0, 1.0)]),
            Err(GradeError::NonFiniteCurve)
        ));
        assert_eq!(curve.bake(5).len(), 5);
    }

    #[test]
    fn channel_curves_apply_then_master() {
        let curves = ChannelCurves {
            master: Curve::from_pairs(&[(0.0, 0.0), (1.0, 0.5)]).unwrap(),
            red: Curve::identity(),
            green: Curve::identity(),
            blue: Curve::identity(),
        };
        let c = curves.apply(Rgb::new(1.0, 0.5, 0.0));
        assert!((c.r - 0.5).abs() < 1e-5);
        assert!((c.g - 0.25).abs() < 1e-5);
        assert_eq!(c.b, 0.0);
    }

    #[test]
    fn lut_identity_and_trilinear_interpolation() {
        let lut = Lut3d::identity(5).unwrap();
        for color in [Rgb::new(0.0, 0.5, 1.0), Rgb::new(0.33, 0.66, 0.12)] {
            let out = lut.sample(color);
            assert!((out.r - color.r).abs() < 1e-5);
            assert!((out.g - color.g).abs() < 1e-5);
            assert!((out.b - color.b).abs() < 1e-5);
        }
        // A 2x2x2 LUT whose red output is the average of r and g.
        let mut data = Vec::new();
        for _b in 0..2 {
            for g in 0..2 {
                for r in 0..2 {
                    data.push(Rgb::new(
                        (r as f32 + g as f32) / 2.0,
                        g as f32,
                        0.0,
                    ));
                }
            }
        }
        let lut = Lut3d::new(2, data).unwrap();
        let out = lut.sample(Rgb::new(1.0, 1.0, 0.0));
        assert!((out.r - 1.0).abs() < 1e-6);
        let mid = lut.sample(Rgb::new(1.0, 0.0, 0.0));
        assert!((mid.r - 0.5).abs() < 1e-6);
        assert_eq!(lut.at(1, 1, 0), Some(Rgb::new(1.0, 1.0, 0.0)));
        assert_eq!(lut.at(2, 0, 0), None);
        assert_eq!(Lut3d::new(1, vec![]), Err(GradeError::LutTooSmall(1)));
        assert!(matches!(
            Lut3d::new(2, vec![Rgb::BLACK; 7]),
            Err(GradeError::LutLengthMismatch { .. })
        ));
        assert!(matches!(
            Lut3d::new(2, vec![Rgb::new(f32::NAN, 0.0, 0.0); 8]),
            Err(GradeError::NonFiniteLut(0))
        ));
    }

    #[test]
    fn hsl_qualifier_and_power_window_mattes() {
        let red = Rgb::new(1.0, 0.0, 0.0);
        let blue = Rgb::new(0.0, 0.0, 1.0);
        let qualifier = HslQualifier {
            hue_center: 0.0,
            hue_range: 30.0,
            softness: 0.2,
            ..HslQualifier::default()
        };
        assert!(qualifier.matte(red) > 0.99);
        assert_eq!(qualifier.matte(blue), 0.0);
        let smooth = HslQualifier {
            hue_center: 0.0,
            hue_range: 90.0,
            softness: 0.5,
            ..HslQualifier::default()
        };
        let (h, s, l) = (60.0, 1.0, 0.5);
        let mid_colour = hsl_to_rgb(h, s, l);
        let matte = smooth.matte(mid_colour);
        assert!(matte > 0.0 && matte <= 1.0);
        let inverted = HslQualifier {
            invert: true,
            ..qualifier
        };
        assert!(inverted.matte(blue) > 0.99);

        let window = PowerWindow::ellipse((0.5, 0.5), (0.25, 0.25), 0.5);
        assert_eq!(window.matte((0.5, 0.5)), 1.0);
        assert_eq!(window.matte((0.0, 0.0)), 0.0);
        let edge = window.matte((0.7, 0.5));
        assert!(edge > 0.0 && edge < 1.0);
        let rect = PowerWindow {
            shape: WindowShape::Rectangle,
            ..window
        };
        assert_eq!(rect.matte((0.6, 0.6)), 1.0);
        let degenerate = PowerWindow::ellipse((0.5, 0.5), (0.0, 0.0), 0.5);
        assert_eq!(degenerate.matte((0.5, 0.5)), 0.0);
    }

    #[test]
    fn secondary_respects_qualifier_and_window() {
        let secondary = Secondary {
            qualifier: HslQualifier {
                hue_center: 0.0,
                hue_range: 30.0,
                ..HslQualifier::default()
            },
            window: Some(PowerWindow::ellipse((0.5, 0.5), (0.2, 0.2), 0.0)),
            grade: Grade {
                saturation: 0.0,
                ..Grade::default()
            },
        };
        let red = Rgb::new(1.0, 0.0, 0.0);
        let inside = secondary.apply(red, (0.5, 0.5));
        assert!((inside.r - inside.g).abs() < 1e-5);
        let outside = secondary.apply(red, (0.0, 0.0));
        assert_eq!(outside, red);
        let blue = Rgb::new(0.0, 0.0, 1.0);
        assert_eq!(secondary.apply(blue, (0.5, 0.5)), blue);
    }

    #[test]
    fn rgb_hsl_roundtrip() {
        for color in [
            Rgb::new(0.8, 0.2, 0.1),
            Rgb::new(0.1, 0.7, 0.3),
            Rgb::new(0.2, 0.2, 0.9),
            Rgb::new(0.5, 0.5, 0.5),
        ] {
            let (h, s, l) = rgb_to_hsl(color);
            let back = hsl_to_rgb(h, s, l);
            assert!((back.r - color.r).abs() < 2e-2, "{color:?} -> {back:?}");
            assert!((back.g - color.g).abs() < 2e-2);
            assert!((back.b - color.b).abs() < 2e-2);
        }
    }

    #[test]
    fn film_looks_are_deterministic_and_finite() {
        for look in FilmLook::ALL {
            let grade = look.grade();
            assert_eq!(grade, Grade::for_look(look));
            assert!(!look.name().is_empty());
            let out = grade.apply_rgb(Rgb::new(0.4, 0.3, 0.2));
            assert!(out.is_finite());
            let again = grade.apply_rgb(Rgb::new(0.4, 0.3, 0.2));
            assert_eq!(out, again);
        }
        let noir =
            Grade::for_look(FilmLook::Noir).apply_rgb(Rgb::new(0.8, 0.2, 0.1));
        assert!((noir.r - noir.g).abs() < 1e-5);
    }

    #[test]
    fn graded_image_test() {
        let mut frame =
            Frame::new(3, 2, Rgba::new(0.0, 0.0, 0.0, 1.0)).unwrap();
        frame.set(0, 0, Rgba::new(0.25, 0.25, 0.25, 1.0)).unwrap();
        frame.set(1, 0, Rgba::new(0.5, 0.0, 0.0, 0.5)).unwrap();
        frame.set(2, 1, Rgba::new(1.0, 1.0, 1.0, 1.0)).unwrap();
        let grade = Grade {
            exposure: 1.0,
            ..Grade::default()
        };
        let graded = grade.apply_frame(&frame);
        assert_eq!(graded.width(), 3);
        assert_eq!(graded.height(), 2);
        let p = graded.get(0, 0).unwrap();
        assert!((p.r - 0.5).abs() < 1e-5);
        assert_eq!(p.a, 1.0);
        let red = graded.get(1, 0).unwrap();
        assert!((red.r - 1.0).abs() < 1e-5);
        assert_eq!(red.a, 0.5);
        // HDR exposure is clamped on the frame surface.
        let white = graded.get(2, 1).unwrap();
        assert_eq!(white.r, 1.0);
        // Deterministic: re-running gives identical buffers.
        assert_eq!(graded.data(), grade.apply_frame(&frame).data());

        let mut stack = GradeStack::new(Grade::default());
        stack.push(Secondary {
            qualifier: HslQualifier {
                hue_center: 0.0,
                hue_range: 40.0,
                ..HslQualifier::default()
            },
            window: Some(PowerWindow::ellipse((0.5, 0.5), (1.0, 1.0), 0.0)),
            grade: Grade {
                exposure: 1.0,
                ..Grade::default()
            },
        });
        let stacked = stack.apply_frame(&frame);
        let blue = stacked.get(0, 0).unwrap();
        assert!(blue.b <= 1.0);
        let red = stacked.get(1, 0).unwrap();
        assert!(red.r > 0.9);
    }
}
