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

//! Render targets: linear-light frames and progressive accumulation.

use crate::error::{Error, Result};
pub use montrs_math::{Rgb, Rgba as LinearRgba};

/// A width x height image of linear-light RGBA samples.
#[derive(Clone, Debug, PartialEq)]
pub struct FrameBuffer {
    width: usize,
    height: usize,
    pixels: Vec<LinearRgba>,
}

impl FrameBuffer {
    /// Allocate a black frame; fails on a zero-sized target.
    pub fn new(width: usize, height: usize) -> Result<Self> {
        if width == 0 || height == 0 {
            return Err(Error::invalid_target(format!(
                "{width}x{height} is not a valid size"
            )));
        }
        if width.checked_mul(height).is_none() {
            return Err(Error::invalid_target("target size overflows"));
        }
        Ok(Self {
            width,
            height,
            pixels: vec![LinearRgba::new(0.0, 0.0, 0.0, 1.0); width * height],
        })
    }

    /// Width in pixels.
    pub fn width(&self) -> usize {
        self.width
    }

    /// Height in pixels.
    pub fn height(&self) -> usize {
        self.height
    }

    /// Number of pixels.
    pub fn len(&self) -> usize {
        self.pixels.len()
    }

    /// `true` when the frame holds no pixels.
    pub fn is_empty(&self) -> bool {
        self.pixels.is_empty()
    }

    /// Immutable pixel slice, row-major from the top-left corner.
    pub fn pixels(&self) -> &[LinearRgba] {
        &self.pixels
    }

    /// Mutable pixel slice, row-major from the top-left corner.
    pub fn pixels_mut(&mut self) -> &mut [LinearRgba] {
        &mut self.pixels
    }

    /// Pixel at `(x, y)`; `None` when out of bounds.
    pub fn get(&self, x: usize, y: usize) -> Option<LinearRgba> {
        if x >= self.width || y >= self.height {
            return None;
        }
        Some(self.pixels[y * self.width + x])
    }

    /// Write a pixel; `None` when out of bounds.
    pub fn set(&mut self, x: usize, y: usize, pixel: LinearRgba) -> Option<()> {
        if x >= self.width || y >= self.height {
            return None;
        }
        self.pixels[y * self.width + x] = pixel;
        Some(())
    }

    /// Overwrite every pixel.
    pub fn fill(&mut self, pixel: LinearRgba) {
        self.pixels.fill(pixel);
    }

    /// `true` when every channel of every pixel is finite.
    pub fn is_finite(&self) -> bool {
        self.pixels.iter().all(|p| {
            p.r.is_finite()
                && p.g.is_finite()
                && p.b.is_finite()
                && p.a.is_finite()
        })
    }

    /// Encode to 8-bit sRGB RGBA, clamping to `[0, 1]`.
    pub fn to_srgb8(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.pixels.len() * 4);
        for p in &self.pixels {
            let c = Rgb::new(p.r, p.g, p.b).to_srgb().saturate();
            out.push((c.r * 255.0 + 0.5) as u8);
            out.push((c.g * 255.0 + 0.5) as u8);
            out.push((c.b * 255.0 + 0.5) as u8);
            out.push((p.a.clamp(0.0, 1.0) * 255.0 + 0.5) as u8);
        }
        out
    }

    /// Bit-exact hash of the frame, used for golden-image tests.
    pub fn hash(&self) -> u64 {
        let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
        for p in &self.pixels {
            for value in [p.r, p.g, p.b, p.a] {
                for b in value.to_bits().to_le_bytes() {
                    hash ^= u64::from(b);
                    hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
                }
            }
        }
        hash
    }

    /// Mean absolute difference per channel against another frame of the
    /// same size; `None` when the sizes differ.
    pub fn mean_absolute_difference(&self, other: &Self) -> Option<f64> {
        if self.width != other.width || self.height != other.height {
            return None;
        }
        let mut acc = 0.0;
        for (a, b) in self.pixels.iter().zip(other.pixels.iter()) {
            acc += (a.r - b.r).abs() as f64
                + (a.g - b.g).abs() as f64
                + (a.b - b.b).abs() as f64
                + (a.a - b.a).abs() as f64;
        }
        Some(acc / (self.pixels.len() as f64 * 4.0))
    }
}

/// Progressive accumulation buffer: sums samples in `f64` and resolves to a
/// frame. Deterministic: samples are added in call order.
#[derive(Clone, Debug)]
pub struct Accumulation {
    width: usize,
    height: usize,
    sum: Vec<[f64; 3]>,
    samples: u32,
}

impl Accumulation {
    /// Allocate an accumulator; fails on a zero-sized target.
    pub fn new(width: usize, height: usize) -> Result<Self> {
        if width == 0 || height == 0 {
            return Err(Error::invalid_target(format!(
                "{width}x{height} is not a valid size"
            )));
        }
        Ok(Self {
            width,
            height,
            sum: vec![[0.0; 3]; width * height],
            samples: 0,
        })
    }

    /// Width in pixels.
    pub fn width(&self) -> usize {
        self.width
    }

    /// Height in pixels.
    pub fn height(&self) -> usize {
        self.height
    }

    /// Number of accumulated sample sets.
    pub fn samples(&self) -> u32 {
        self.samples
    }

    /// Add one RGB sample at `(x, y)`.
    pub fn add_sample(&mut self, x: usize, y: usize, rgb: Rgb) -> Option<()> {
        if x >= self.width || y >= self.height {
            return None;
        }
        let slot = &mut self.sum[y * self.width + x];
        slot[0] += rgb.r as f64;
        slot[1] += rgb.g as f64;
        slot[2] += rgb.b as f64;
        Some(())
    }

    /// Add a whole frame of samples and bump the sample count.
    pub fn add_frame(&mut self, frame: &FrameBuffer) -> Result<()> {
        self.add_summed_frame(frame, 1)
    }

    /// Add a frame whose pixels are the sum of `samples` individual samples,
    /// bumping the sample count by `samples`.
    ///
    /// Used by backends that accumulate several samples on the device and
    /// read the total back once.
    pub fn add_summed_frame(
        &mut self,
        frame: &FrameBuffer,
        samples: u32,
    ) -> Result<()> {
        if frame.width() != self.width || frame.height() != self.height {
            return Err(Error::invalid_target(format!(
                "frame is {}x{} but accumulator is {}x{}",
                frame.width(),
                frame.height(),
                self.width,
                self.height
            )));
        }
        for (slot, p) in self.sum.iter_mut().zip(frame.pixels().iter()) {
            slot[0] += p.r as f64;
            slot[1] += p.g as f64;
            slot[2] += p.b as f64;
        }
        self.samples = self.samples.saturating_add(samples);
        Ok(())
    }

    /// Average the accumulated samples into a frame.
    pub fn resolve(&self) -> Result<FrameBuffer> {
        let mut frame = FrameBuffer::new(self.width, self.height)?;
        if self.samples == 0 {
            return Ok(frame);
        }
        let n = self.samples as f64;
        for (pixel, sum) in frame.pixels_mut().iter_mut().zip(self.sum.iter()) {
            *pixel = LinearRgba::new(
                (sum[0] / n) as f32,
                (sum[1] / n) as f32,
                (sum[2] / n) as f32,
                1.0,
            );
        }
        Ok(frame)
    }

    /// Discard accumulated samples.
    pub fn reset(&mut self) {
        self.sum.iter_mut().for_each(|slot| *slot = [0.0; 3]);
        self.samples = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_zero_sizes() {
        assert!(FrameBuffer::new(0, 4).is_err());
        assert!(FrameBuffer::new(4, 0).is_err());
        assert!(Accumulation::new(0, 0).is_err());
    }

    #[test]
    fn bounds_are_checked() {
        let mut fb = FrameBuffer::new(2, 2).unwrap();
        assert!(fb.get(2, 0).is_none());
        assert!(fb.set(0, 2, LinearRgba::black()).is_none());
        assert!(fb.set(1, 1, LinearRgba::new(1.0, 0.0, 0.0, 1.0)).is_some());
        assert_eq!(fb.get(1, 1).unwrap().r, 1.0);
        assert_eq!(fb.len(), 4);
        assert!(!fb.is_empty());
    }

    #[test]
    fn srgb8_encodes_and_clamps() {
        let mut fb = FrameBuffer::new(1, 2).unwrap();
        fb.set(0, 0, LinearRgba::new(1.0, 1.0, 1.0, 1.0)).unwrap();
        fb.set(0, 1, LinearRgba::new(-1.0, 2.0, 0.0, 0.5)).unwrap();
        let bytes = fb.to_srgb8();
        assert_eq!(&bytes[0..4], &[255, 255, 255, 255]);
        assert_eq!(&bytes[4..8], &[0, 255, 0, 128]);
    }

    #[test]
    fn accumulation_averages() {
        let mut acc = Accumulation::new(1, 1).unwrap();
        acc.add_sample(0, 0, Rgb::new(1.0, 0.0, 0.0)).unwrap();
        acc.add_sample(0, 0, Rgb::new(0.0, 1.0, 0.0)).unwrap();
        assert_eq!(acc.samples(), 0);
        let mut frame = FrameBuffer::new(1, 1).unwrap();
        frame
            .set(0, 0, LinearRgba::new(1.0, 1.0, 1.0, 1.0))
            .unwrap();
        acc.add_frame(&frame).unwrap();
        acc.add_frame(&frame).unwrap();
        assert_eq!(acc.samples(), 2);
        let resolved = acc.resolve().unwrap();
        let px = resolved.get(0, 0).unwrap();
        assert!((px.r - 1.5).abs() < 1e-6);
        assert!((px.g - 1.5).abs() < 1e-6);
        acc.reset();
        assert_eq!(acc.samples(), 0);
        assert_eq!(acc.resolve().unwrap().get(0, 0).unwrap().r, 0.0);
    }

    #[test]
    fn accumulation_rejects_mismatched_frames() {
        let mut acc = Accumulation::new(2, 2).unwrap();
        let frame = FrameBuffer::new(1, 1).unwrap();
        assert!(acc.add_frame(&frame).is_err());
    }

    #[test]
    fn hash_and_difference() {
        let a = FrameBuffer::new(2, 2).unwrap();
        let mut b = FrameBuffer::new(2, 2).unwrap();
        assert_eq!(a.hash(), b.hash());
        b.set(0, 0, LinearRgba::new(0.5, 0.0, 0.0, 1.0)).unwrap();
        assert_ne!(a.hash(), b.hash());
        let mad = a.mean_absolute_difference(&b).unwrap();
        assert!((mad - 0.5 / 16.0).abs() < 1e-9);
        let c = FrameBuffer::new(1, 1).unwrap();
        assert!(a.mean_absolute_difference(&c).is_none());
    }
}
