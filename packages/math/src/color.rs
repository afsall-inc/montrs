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

//! Colour primitives: linear-light RGB, sRGB transfer functions and the
//! Rec.709 / CIE XYZ conversions used by the renderer and the grade pipeline.

/// Linear-light RGB triple.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Rgb {
    /// Red.
    pub r: f32,
    /// Green.
    pub g: f32,
    /// Blue.
    pub b: f32,
}

/// Linear-light RGB with straight alpha.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Rgba {
    /// Red.
    pub r: f32,
    /// Green.
    pub g: f32,
    /// Blue.
    pub b: f32,
    /// Alpha in `[0, 1]`.
    pub a: f32,
}

/// sRGB electro-optical transfer function (encoded -> linear).
pub fn srgb_to_linear(c: f32) -> f32 {
    if c <= 0.040_45 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

/// Inverse sRGB transfer function (linear -> encoded).
pub fn linear_to_srgb(c: f32) -> f32 {
    if c <= 0.003_130_8 {
        c * 12.92
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    }
}

impl Rgb {
    /// Black.
    pub const BLACK: Self = Self::new(0.0, 0.0, 0.0);
    /// White.
    pub const WHITE: Self = Self::new(1.0, 1.0, 1.0);

    /// Construct from components.
    pub const fn new(r: f32, g: f32, b: f32) -> Self {
        Self { r, g, b }
    }

    /// Construct from sRGB-encoded components.
    pub fn from_srgb(r: f32, g: f32, b: f32) -> Self {
        Self::new(srgb_to_linear(r), srgb_to_linear(g), srgb_to_linear(b))
    }

    /// sRGB-encoded components.
    pub fn to_srgb(self) -> Self {
        Self::new(
            linear_to_srgb(self.r),
            linear_to_srgb(self.g),
            linear_to_srgb(self.b),
        )
    }

    /// Component array.
    pub fn to_array(self) -> [f32; 3] {
        [self.r, self.g, self.b]
    }

    /// Build from a component array.
    pub fn from_array(v: [f32; 3]) -> Self {
        Self::new(v[0], v[1], v[2])
    }

    /// Rec.709 relative luminance.
    pub fn luminance(self) -> f32 {
        0.212_6 * self.r + 0.715_2 * self.g + 0.072_2 * self.b
    }

    /// Component-wise linear interpolation.
    pub fn lerp(self, o: Self, t: f32) -> Self {
        self + (o - self) * t
    }

    /// Clamp every component to `[0, 1]`.
    pub fn saturate(self) -> Self {
        Self::new(
            self.r.clamp(0.0, 1.0),
            self.g.clamp(0.0, 1.0),
            self.b.clamp(0.0, 1.0),
        )
    }

    /// `true` when every component is finite.
    pub fn is_finite(self) -> bool {
        self.r.is_finite() && self.g.is_finite() && self.b.is_finite()
    }

    /// CIE XYZ (D65) from linear Rec.709.
    pub fn to_xyz(self) -> [f32; 3] {
        [
            0.412_456_4 * self.r + 0.357_576_1 * self.g + 0.180_437_5 * self.b,
            0.212_672_9 * self.r + 0.715_152_2 * self.g + 0.072_175 * self.b,
            0.019_333_9 * self.r + 0.119_192 * self.g + 0.950_304_1 * self.b,
        ]
    }

    /// Linear Rec.709 from CIE XYZ (D65).
    pub fn from_xyz(xyz: [f32; 3]) -> Self {
        Self::new(
            3.240_454_2 * xyz[0] - 1.537_138_5 * xyz[1] - 0.498_531_4 * xyz[2],
            -0.969_266 * xyz[0] + 1.876_010_8 * xyz[1] + 0.041_556 * xyz[2],
            0.055_643_4 * xyz[0] - 0.204_025_9 * xyz[1] + 1.057_225_2 * xyz[2],
        )
    }

    /// CIE L* (lightness) of this colour.
    pub fn l_star(self) -> f32 {
        let y = self.to_xyz()[1];
        let f = if y > 0.008_856 {
            y.cbrt()
        } else {
            7.787 * y + 16.0 / 116.0
        };
        116.0 * f - 16.0
    }
}

impl core::ops::Add for Rgb {
    type Output = Self;
    fn add(self, o: Self) -> Self {
        Self::new(self.r + o.r, self.g + o.g, self.b + o.b)
    }
}

impl core::ops::Sub for Rgb {
    type Output = Self;
    fn sub(self, o: Self) -> Self {
        Self::new(self.r - o.r, self.g - o.g, self.b - o.b)
    }
}

impl core::ops::Mul for Rgb {
    type Output = Self;
    fn mul(self, o: Self) -> Self {
        Self::new(self.r * o.r, self.g * o.g, self.b * o.b)
    }
}

impl core::ops::Mul<f32> for Rgb {
    type Output = Self;
    fn mul(self, k: f32) -> Self {
        Self::new(self.r * k, self.g * k, self.b * k)
    }
}

impl Rgba {
    /// Construct from components.
    pub const fn new(r: f32, g: f32, b: f32, a: f32) -> Self {
        Self { r, g, b, a }
    }

    /// Opaque black.
    pub const fn black() -> Self {
        Self::new(0.0, 0.0, 0.0, 1.0)
    }

    /// Drop alpha.
    pub fn rgb(self) -> Rgb {
        Rgb::new(self.r, self.g, self.b)
    }

    /// Premultiply by alpha.
    pub fn premultiplied(self) -> Self {
        Self::new(self.r * self.a, self.g * self.a, self.b * self.a, self.a)
    }

    /// Un-premultiply; returns `self` when alpha is zero.
    pub fn unpremultiplied(self) -> Self {
        if self.a <= 0.0 {
            return self;
        }
        Self::new(self.r / self.a, self.g / self.a, self.b / self.a, self.a)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transfer_roundtrip() {
        for i in 0..=100 {
            let v = i as f32 / 100.0;
            let back = linear_to_srgb(srgb_to_linear(v));
            assert!((back - v).abs() < 1e-5, "{v} -> {back}");
        }
    }

    #[test]
    fn transfer_known_values() {
        assert!((srgb_to_linear(0.5) - 0.214_041_14).abs() < 1e-6);
        assert_eq!(srgb_to_linear(0.0), 0.0);
        assert!((linear_to_srgb(1.0) - 1.0).abs() < 1e-6);
        assert!((srgb_to_linear(0.040_45) - 0.040_45 / 12.92).abs() < 1e-7);
    }

    #[test]
    fn luminance_of_white_is_one() {
        assert!((Rgb::WHITE.luminance() - 1.0).abs() < 1e-5);
        assert_eq!(Rgb::BLACK.luminance(), 0.0);
        assert!(
            Rgb::new(0.0, 1.0, 0.0).luminance()
                > Rgb::new(0.0, 0.0, 1.0).luminance()
        );
    }

    #[test]
    fn xyz_roundtrip() {
        let c = Rgb::new(0.2, 0.7, 0.4);
        let back = Rgb::from_xyz(c.to_xyz());
        assert!((back.r - c.r).abs() < 1e-5);
        assert!((back.g - c.g).abs() < 1e-5);
        assert!((back.b - c.b).abs() < 1e-5);
    }

    #[test]
    fn l_star_anchors() {
        assert!(Rgb::BLACK.l_star().abs() < 1e-5);
        assert!((Rgb::WHITE.l_star() - 100.0).abs() < 1e-3);
    }

    #[test]
    fn alpha_helpers() {
        let c = Rgba::new(0.5, 0.25, 1.0, 0.5);
        let p = c.premultiplied();
        assert_eq!(p.r, 0.25);
        let u = p.unpremultiplied();
        assert!((u.r - 0.5).abs() < 1e-6);
        let zero = Rgba::new(1.0, 1.0, 1.0, 0.0);
        assert_eq!(zero.unpremultiplied(), zero);
    }

    #[test]
    fn lerp_and_saturate() {
        let a = Rgb::new(0.0, 0.0, 0.0);
        let b = Rgb::new(1.0, 2.0, -1.0);
        assert_eq!(a.lerp(b, 0.5), Rgb::new(0.5, 1.0, -0.5));
        assert_eq!(b.saturate(), Rgb::new(1.0, 1.0, 0.0));
        assert!(!Rgb::new(f32::NAN, 0.0, 0.0).is_finite());
    }
}
