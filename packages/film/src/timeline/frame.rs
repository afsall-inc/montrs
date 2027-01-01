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

//! Pixel buffers shared by every film module.
//!
//! [`Frame`] is the working surface of the package: straight-alpha RGBA in
//! `f32`, row-major, origin in the top-left corner. [`Frame8`] is the 8-bit
//! RGBA form used by the codecs and by golden-still comparison. Both types
//! are plain owned buffers, so every operation on them is a pure function of
//! the buffer contents - there is no hidden state and no shared mutable
//! surface.

use crate::timeline::take::ContentHash;
use montrs_math::Rgba;
use serde::{Deserialize, Serialize};

/// Upper bound on the pixel count of a single frame (4096 x 4096).
pub const MAX_FRAME_PIXELS: u64 = 4096 * 4096;

/// Errors from frame construction and conversion.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum FrameError {
    /// A dimension was zero.
    #[error("frame dimensions must be non-zero, got {width}x{height}")]
    ZeroSize {
        /// Width in pixels.
        width: u32,
        /// Height in pixels.
        height: u32,
    },
    /// The frame exceeds [`MAX_FRAME_PIXELS`].
    #[error("frame of {width}x{height} exceeds the {max} pixel limit")]
    TooLarge {
        /// Width in pixels.
        width: u32,
        /// Height in pixels.
        height: u32,
        /// The limit that was exceeded.
        max: u64,
    },
    /// A raw buffer length did not match `width * height * 4`.
    #[error("buffer of {len} values does not match {width}x{height} RGBA")]
    BadLength {
        /// Length of the supplied buffer.
        len: usize,
        /// Expected width.
        width: u32,
        /// Expected height.
        height: u32,
    },
}

fn check_dims(width: u32, height: u32) -> Result<usize, FrameError> {
    if width == 0 || height == 0 {
        return Err(FrameError::ZeroSize { width, height });
    }
    let pixels = width as u64 * height as u64;
    if pixels > MAX_FRAME_PIXELS {
        return Err(FrameError::TooLarge {
            width,
            height,
            max: MAX_FRAME_PIXELS,
        });
    }
    Ok(pixels as usize)
}

fn canonical_bits(value: f32) -> u32 {
    if value.is_nan() {
        0x7FC0_0000
    } else if value == 0.0 {
        0
    } else {
        value.to_bits()
    }
}

/// Component-wise linear interpolation between two straight-alpha colours.
pub fn lerp_rgba(a: Rgba, b: Rgba, t: f32) -> Rgba {
    Rgba::new(
        a.r + (b.r - a.r) * t,
        a.g + (b.g - a.g) * t,
        a.b + (b.b - a.b) * t,
        a.a + (b.a - a.a) * t,
    )
}

/// Straight-alpha RGBA frame in `f32`.
#[derive(Clone, Debug, PartialEq)]
pub struct Frame {
    width: u32,
    height: u32,
    data: Vec<f32>,
}

impl Frame {
    /// Build a frame filled with `fill`.
    ///
    /// Returns [`FrameError::ZeroSize`] for a zero dimension and
    /// [`FrameError::TooLarge`] beyond [`MAX_FRAME_PIXELS`].
    pub fn new(
        width: u32,
        height: u32,
        fill: Rgba,
    ) -> Result<Self, FrameError> {
        let pixels = check_dims(width, height)?;
        let mut data = Vec::with_capacity(pixels * 4);
        for _ in 0..pixels {
            data.extend_from_slice(&[fill.r, fill.g, fill.b, fill.a]);
        }
        Ok(Self {
            width,
            height,
            data,
        })
    }

    /// Build a frame from a flat RGBA buffer (`width * height * 4` values).
    pub fn from_vec(
        width: u32,
        height: u32,
        data: Vec<f32>,
    ) -> Result<Self, FrameError> {
        let pixels = check_dims(width, height)?;
        if data.len() != pixels * 4 {
            return Err(FrameError::BadLength {
                len: data.len(),
                width,
                height,
            });
        }
        Ok(Self {
            width,
            height,
            data,
        })
    }

    /// Width in pixels.
    pub fn width(&self) -> u32 {
        self.width
    }

    /// Height in pixels.
    pub fn height(&self) -> u32 {
        self.height
    }

    /// Total pixel count.
    pub fn pixel_count(&self) -> usize {
        self.width as usize * self.height as usize
    }

    /// The flat RGBA buffer.
    pub fn data(&self) -> &[f32] {
        &self.data
    }

    /// The flat RGBA buffer, mutable.
    pub fn data_mut(&mut self) -> &mut [f32] {
        &mut self.data
    }

    /// Pixel at `(x, y)`, or `None` when out of bounds.
    pub fn get(&self, x: u32, y: u32) -> Option<Rgba> {
        if x >= self.width || y >= self.height {
            return None;
        }
        let i = (y as usize * self.width as usize + x as usize) * 4;
        Some(Rgba::new(
            self.data[i],
            self.data[i + 1],
            self.data[i + 2],
            self.data[i + 3],
        ))
    }

    /// Write a pixel; returns `None` when out of bounds.
    pub fn set(&mut self, x: u32, y: u32, color: Rgba) -> Option<()> {
        if x >= self.width || y >= self.height {
            return None;
        }
        let i = (y as usize * self.width as usize + x as usize) * 4;
        self.data[i] = color.r;
        self.data[i + 1] = color.g;
        self.data[i + 2] = color.b;
        self.data[i + 3] = color.a;
        Some(())
    }

    /// Every pixel, in row-major order.
    pub fn pixels(&self) -> impl Iterator<Item = Rgba> + '_ {
        self.data
            .chunks_exact(4)
            .map(|c| Rgba::new(c[0], c[1], c[2], c[3]))
    }

    /// Overwrite every pixel.
    pub fn fill(&mut self, color: Rgba) {
        for px in self.data.chunks_exact_mut(4) {
            px[0] = color.r;
            px[1] = color.g;
            px[2] = color.b;
            px[3] = color.a;
        }
    }

    /// New frame with `f` applied to every pixel.
    pub fn map(&self, f: impl Fn(Rgba) -> Rgba) -> Frame {
        let data = self
            .data
            .chunks_exact(4)
            .flat_map(|c| {
                let out = f(Rgba::new(c[0], c[1], c[2], c[3]));
                [out.r, out.g, out.b, out.a]
            })
            .collect();
        Frame {
            width: self.width,
            height: self.height,
            data,
        }
    }

    /// Bilinear sample at continuous pixel coordinates, clamped to the
    /// frame edges.
    pub fn sample(&self, x: f32, y: f32) -> Rgba {
        let max_x = (self.width as f32 - 1.0).max(0.0);
        let max_y = (self.height as f32 - 1.0).max(0.0);
        let x = if x.is_finite() {
            x.clamp(0.0, max_x)
        } else {
            0.0
        };
        let y = if y.is_finite() {
            y.clamp(0.0, max_y)
        } else {
            0.0
        };
        let x0 = x.floor();
        let y0 = y.floor();
        let fx = x - x0;
        let fy = y - y0;
        let x1 = (x0 as u32 + 1).min(self.width - 1);
        let y1 = (y0 as u32 + 1).min(self.height - 1);
        let (x0, y0) = (x0 as u32, y0 as u32);
        let p00 = self.get(x0, y0).unwrap_or_else(Rgba::black);
        let p10 = self.get(x1, y0).unwrap_or_else(Rgba::black);
        let p01 = self.get(x0, y1).unwrap_or_else(Rgba::black);
        let p11 = self.get(x1, y1).unwrap_or_else(Rgba::black);
        let top = lerp_rgba(p00, p10, fx);
        let bottom = lerp_rgba(p01, p11, fx);
        lerp_rgba(top, bottom, fy)
    }

    /// Rec.709 luminance of one pixel, or `0.0` out of bounds.
    pub fn luma_at(&self, x: u32, y: u32) -> f32 {
        self.get(x, y).map(|c| c.rgb().luminance()).unwrap_or(0.0)
    }

    /// Mean Rec.709 luminance over the whole frame.
    pub fn mean_luma(&self) -> f32 {
        let n = self.pixel_count();
        if n == 0 {
            return 0.0;
        }
        let sum: f32 = self
            .pixels()
            .map(|p| 0.212_6 * p.r + 0.715_2 * p.g + 0.072_2 * p.b)
            .sum();
        sum / n as f32
    }

    /// `true` when every component is finite.
    pub fn is_finite(&self) -> bool {
        self.data.iter().all(|v| v.is_finite())
    }

    /// Content hash over dimensions and canonicalised pixel bits.
    pub fn content_hash(&self) -> ContentHash {
        let mut hasher = ContentHash::hasher();
        hasher.write_u32(self.width);
        hasher.write_u32(self.height);
        for value in &self.data {
            hasher.write_u32(canonical_bits(*value));
        }
        hasher.finish()
    }

    /// Quantise to 8-bit RGBA (values are clamped to `[0, 1]`).
    pub fn to_frame8(&self) -> Frame8 {
        let data = self
            .data
            .iter()
            .map(|v| (v.clamp(0.0, 1.0) * 255.0 + 0.5).floor() as u8)
            .collect();
        Frame8 {
            width: self.width,
            height: self.height,
            data,
        }
    }

    /// Widen an 8-bit frame; values map to `[0, 1]` exactly as stored
    /// (no transfer function is applied).
    pub fn from_frame8(frame: &Frame8) -> Frame {
        let data = frame.data.iter().map(|v| *v as f32 / 255.0).collect();
        Frame {
            width: frame.width,
            height: frame.height,
            data,
        }
    }
}

/// 8-bit straight-alpha RGBA frame.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Frame8 {
    width: u32,
    height: u32,
    data: Vec<u8>,
}

impl Frame8 {
    /// Build an 8-bit frame filled with `fill`.
    pub fn new(
        width: u32,
        height: u32,
        fill: [u8; 4],
    ) -> Result<Self, FrameError> {
        let pixels = check_dims(width, height)?;
        let mut data = Vec::with_capacity(pixels * 4);
        for _ in 0..pixels {
            data.extend_from_slice(&fill);
        }
        Ok(Self {
            width,
            height,
            data,
        })
    }

    /// Build an 8-bit frame from a flat RGBA buffer.
    pub fn from_vec(
        width: u32,
        height: u32,
        data: Vec<u8>,
    ) -> Result<Self, FrameError> {
        let pixels = check_dims(width, height)?;
        if data.len() != pixels * 4 {
            return Err(FrameError::BadLength {
                len: data.len(),
                width,
                height,
            });
        }
        Ok(Self {
            width,
            height,
            data,
        })
    }

    /// Width in pixels.
    pub fn width(&self) -> u32 {
        self.width
    }

    /// Height in pixels.
    pub fn height(&self) -> u32 {
        self.height
    }

    /// Total pixel count.
    pub fn pixel_count(&self) -> usize {
        self.width as usize * self.height as usize
    }

    /// The flat RGBA buffer.
    pub fn data(&self) -> &[u8] {
        &self.data
    }

    /// The flat RGBA buffer, mutable.
    pub fn data_mut(&mut self) -> &mut [u8] {
        &mut self.data
    }

    /// Pixel at `(x, y)`, or `None` when out of bounds.
    pub fn get(&self, x: u32, y: u32) -> Option<[u8; 4]> {
        if x >= self.width || y >= self.height {
            return None;
        }
        let i = (y as usize * self.width as usize + x as usize) * 4;
        Some([
            self.data[i],
            self.data[i + 1],
            self.data[i + 2],
            self.data[i + 3],
        ])
    }

    /// Content hash over dimensions and bytes.
    pub fn content_hash(&self) -> ContentHash {
        let mut hasher = ContentHash::hasher();
        hasher.write_u32(self.width);
        hasher.write_u32(self.height);
        hasher.write_bytes(&self.data);
        hasher.finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn px(r: f32, g: f32, b: f32, a: f32) -> Rgba {
        Rgba::new(r, g, b, a)
    }

    #[test]
    fn new_rejects_degenerate_sizes() {
        assert!(matches!(
            Frame::new(0, 4, Rgba::black()),
            Err(FrameError::ZeroSize { .. })
        ));
        assert!(matches!(
            Frame::new(4, 0, Rgba::black()),
            Err(FrameError::ZeroSize { .. })
        ));
        assert!(matches!(
            Frame::new(70_000, 70_000, Rgba::black()),
            Err(FrameError::TooLarge { .. })
        ));
        assert!(matches!(
            Frame8::new(0, 1, [0; 4]),
            Err(FrameError::ZeroSize { .. })
        ));
    }

    #[test]
    fn from_vec_checks_length() {
        assert!(matches!(
            Frame::from_vec(2, 2, vec![0.0; 15]),
            Err(FrameError::BadLength { .. })
        ));
        assert!(Frame::from_vec(2, 2, vec![0.0; 16]).is_ok());
        assert!(matches!(
            Frame8::from_vec(2, 2, vec![0u8; 3]),
            Err(FrameError::BadLength { .. })
        ));
    }

    #[test]
    fn get_set_and_bounds() {
        let mut f = Frame::new(3, 2, px(0.0, 0.0, 0.0, 1.0)).unwrap();
        assert!(f.set(2, 1, px(1.0, 0.5, 0.25, 0.5)).is_some());
        assert_eq!(f.get(2, 1).unwrap(), px(1.0, 0.5, 0.25, 0.5));
        assert!(f.get(3, 0).is_none());
        assert!(f.set(0, 2, Rgba::black()).is_none());
        assert_eq!(f.pixel_count(), 6);
        assert_eq!(f.pixels().count(), 6);
    }

    #[test]
    fn fill_and_map_are_pure() {
        let f = Frame::new(2, 2, px(0.25, 0.25, 0.25, 1.0)).unwrap();
        let g = f.map(|p| px(p.r * 2.0, p.g, p.b, p.a));
        assert_eq!(g.get(0, 0).unwrap().r, 0.5);
        assert_eq!(f.get(0, 0).unwrap().r, 0.25);
        let mut h = f.clone();
        h.fill(px(1.0, 0.0, 0.0, 1.0));
        assert_eq!(h.get(1, 1).unwrap().r, 1.0);
        assert_eq!(f.get(1, 1).unwrap().r, 0.25);
    }

    #[test]
    fn sample_clamps_and_interpolates() {
        let mut f = Frame::new(2, 1, px(0.0, 0.0, 0.0, 1.0)).unwrap();
        f.set(1, 0, px(1.0, 1.0, 1.0, 1.0)).unwrap();
        let mid = f.sample(0.5, 0.0);
        assert!((mid.r - 0.5).abs() < 1e-6);
        assert!((f.sample(-5.0, 0.0).r - 0.0).abs() < 1e-6);
        assert!((f.sample(99.0, 0.0).r - 1.0).abs() < 1e-6);
        let nan = f.sample(f32::NAN, 0.0);
        assert!(nan.r.is_finite());
    }

    #[test]
    fn quantise_roundtrip() {
        let f = Frame::new(2, 1, px(0.0, 0.5, 1.0, 1.0)).unwrap();
        let f8 = f.to_frame8();
        assert_eq!(f8.get(0, 0).unwrap(), [0, 128, 255, 255]);
        let back = Frame::from_frame8(&f8);
        assert!((back.get(0, 0).unwrap().g - 128.0 / 255.0).abs() < 1e-6);
    }

    #[test]
    fn hash_is_stable_and_nan_canonical() {
        let a = Frame::new(2, 2, px(0.5, 0.5, 0.5, 1.0)).unwrap();
        let b = a.clone();
        assert_eq!(a.content_hash(), b.content_hash());
        let mut c = a.clone();
        c.data_mut()[0] = f32::NAN;
        let mut d = a.clone();
        d.data_mut()[0] = -f32::NAN;
        assert_eq!(c.content_hash(), d.content_hash());
        let mut e = a.clone();
        e.data_mut()[1] = 0.51;
        assert_ne!(a.content_hash(), e.content_hash());
        assert!(!c.is_finite());
        assert!(a.is_finite());
    }

    #[test]
    fn mean_luma_and_luma_at() {
        let f = Frame::new(2, 1, px(1.0, 1.0, 1.0, 1.0)).unwrap();
        assert!((f.mean_luma() - 1.0).abs() < 1e-5);
        assert_eq!(f.luma_at(9, 9), 0.0);
    }

    #[test]
    fn frame8_basics() {
        let mut f = Frame8::new(2, 2, [1, 2, 3, 4]).unwrap();
        assert_eq!(f.get(0, 0).unwrap(), [1, 2, 3, 4]);
        assert!(f.get(2, 0).is_none());
        f.data_mut()[0] = 9;
        assert_eq!(f.get(0, 0).unwrap()[0], 9);
        assert_eq!(f.pixel_count(), 4);
        assert_eq!(f.content_hash(), f.clone().content_hash());
    }
}
