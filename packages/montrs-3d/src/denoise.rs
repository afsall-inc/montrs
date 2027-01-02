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

//! Edge-avoiding à-trous wavelet denoiser for progressive path-traced frames.
//!
//! The filter is a pure function of the input frame and its guide buffers, so
//! it is deterministic: the same noisy frame always produces the same result,
//! on any machine. Guide buffers are optional; with none the filter degrades
//! to a colour-only bilateral blur.

use crate::{
    error::{Error, Result},
    image::{FrameBuffer, LinearRgba},
};
use montrs_math::{Rgb, Vec3};

/// 1D B3-spline kernel used by the à-trous filter.
const KERNEL: [f32; 5] =
    [1.0 / 16.0, 1.0 / 4.0, 3.0 / 8.0, 1.0 / 4.0, 1.0 / 16.0];

/// Optional guide buffers that stop the filter bleeding across edges.
#[derive(Clone, Debug, Default)]
pub struct Guides {
    /// Per-pixel world-space normals.
    pub normal: Option<Vec<Vec3>>,
    /// Per-pixel view depth.
    pub depth: Option<Vec<f32>>,
    /// Per-pixel albedo; when present the filter runs on demodulated colour.
    pub albedo: Option<Vec<Rgb>>,
}

impl Guides {
    /// No guides: colour-only filtering.
    pub fn none() -> Self {
        Self::default()
    }

    /// Check that every present guide matches the frame size.
    pub fn validate(&self, width: usize, height: usize) -> Result<()> {
        let expected = width * height;
        for (name, len) in [
            ("normal", self.normal.as_ref().map(|v| v.len())),
            ("depth", self.depth.as_ref().map(|v| v.len())),
            ("albedo", self.albedo.as_ref().map(|v| v.len())),
        ] {
            if let Some(len) = len
                && len != expected
            {
                return Err(Error::invalid_target(format!(
                    "{name} guide has {len} entries, expected {expected}"
                )));
            }
        }
        Ok(())
    }
}

/// Denoiser settings.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DenoiseConfig {
    /// Number of à-trous passes; each pass doubles the tap spacing.
    pub iterations: u32,
    /// Colour edge-stopping strength (luminance difference).
    pub sigma_color: f32,
    /// Normal edge-stopping exponent.
    pub sigma_normal: f32,
    /// Relative depth edge-stopping strength.
    pub sigma_depth: f32,
    /// Demodulate by albedo before filtering, when an albedo guide exists.
    pub demodulate: bool,
}

impl Default for DenoiseConfig {
    fn default() -> Self {
        Self {
            iterations: 4,
            sigma_color: 0.35,
            sigma_normal: 32.0,
            sigma_depth: 0.05,
            demodulate: true,
        }
    }
}

impl DenoiseConfig {
    /// Reject settings that would make the filter a no-op or unstable.
    pub fn validate(&self) -> Result<()> {
        if self.iterations > 8 {
            return Err(Error::invalid_target(format!(
                "{} iterations is too many (max 8)",
                self.iterations
            )));
        }
        for (name, value) in [
            ("sigma_color", self.sigma_color),
            ("sigma_normal", self.sigma_normal),
            ("sigma_depth", self.sigma_depth),
        ] {
            if !value.is_finite() || value <= 0.0 {
                return Err(Error::invalid_target(format!(
                    "{name} must be finite and positive, got {value}"
                )));
            }
        }
        Ok(())
    }
}

/// Clamp isolated fireflies: any pixel brighter than `threshold` times the
/// mean of its 3x3 neighbourhood is pulled back to that mean.
pub fn clamp_fireflies(
    frame: &FrameBuffer,
    threshold: f32,
) -> Result<FrameBuffer> {
    if !threshold.is_finite() || threshold <= 1.0 {
        return Err(Error::invalid_target(
            "firefly threshold must be finite and greater than 1",
        ));
    }
    let (w, h) = (frame.width(), frame.height());
    let mut out = FrameBuffer::new(w, h)?;
    for y in 0..h {
        for x in 0..w {
            let pixel = frame.get(x, y).unwrap_or_else(LinearRgba::black);
            let mut sum = 0.0f32;
            let mut count = 0.0f32;
            for dy in -1i64..=1 {
                for dx in -1i64..=1 {
                    if dx == 0 && dy == 0 {
                        continue;
                    }
                    let nx = x as i64 + dx;
                    let ny = y as i64 + dy;
                    if nx < 0 || ny < 0 || nx >= w as i64 || ny >= h as i64 {
                        continue;
                    }
                    if let Some(p) = frame.get(nx as usize, ny as usize) {
                        sum += p.rgb().luminance();
                        count += 1.0;
                    }
                }
            }
            let mean = if count > 0.0 { sum / count } else { 0.0 };
            let lum = pixel.rgb().luminance();
            if lum > mean * threshold && mean > 0.0 {
                let k = mean / lum;
                out.set(
                    x,
                    y,
                    LinearRgba::new(
                        pixel.r * k,
                        pixel.g * k,
                        pixel.b * k,
                        pixel.a,
                    ),
                );
            } else {
                out.set(x, y, pixel);
            }
        }
    }
    Ok(out)
}

/// Run the à-trous filter over `frame` using `guides`.
pub fn denoise(
    frame: &FrameBuffer,
    guides: &Guides,
    config: &DenoiseConfig,
) -> Result<FrameBuffer> {
    config.validate()?;
    guides.validate(frame.width(), frame.height())?;
    if !frame.is_finite() {
        return Err(Error::invalid_target("frame contains non-finite samples"));
    }

    let (w, h) = (frame.width(), frame.height());
    let albedo = if config.demodulate {
        guides.albedo.as_ref()
    } else {
        None
    };

    // Work in demodulated space when an albedo guide is available.
    let mut current: Vec<Rgb> = frame
        .pixels()
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let rgb = p.rgb();
            match albedo {
                Some(a) => {
                    let al = a[i];
                    Rgb::new(
                        rgb.r / al.r.max(1e-3),
                        rgb.g / al.g.max(1e-3),
                        rgb.b / al.b.max(1e-3),
                    )
                }
                None => rgb,
            }
        })
        .collect();

    for iteration in 0..config.iterations {
        let step = 1usize << iteration;
        let mut next = vec![Rgb::BLACK; current.len()];
        for y in 0..h {
            for x in 0..w {
                let index = y * w + x;
                let centre = current[index];
                let centre_lum = centre.luminance();
                let mut sum = Rgb::BLACK;
                let mut weight_sum = 0.0f32;
                for (ky, &wy) in KERNEL.iter().enumerate() {
                    for (kx, &wx) in KERNEL.iter().enumerate() {
                        let nx = x as i64 + (kx as i64 - 2) * step as i64;
                        let ny = y as i64 + (ky as i64 - 2) * step as i64;
                        if nx < 0 || ny < 0 || nx >= w as i64 || ny >= h as i64
                        {
                            continue;
                        }
                        let nindex = ny as usize * w + nx as usize;
                        let sample = current[nindex];
                        let mut weight = wy * wx;

                        let dl = (sample.luminance() - centre_lum).abs();
                        weight *= (-dl * dl
                            / (config.sigma_color * config.sigma_color))
                            .exp();

                        if let Some(normals) = &guides.normal {
                            let cos = normals[index]
                                .dot(normals[nindex])
                                .clamp(0.0, 1.0);
                            weight *= cos.powf(config.sigma_normal);
                        }
                        if let Some(depth) = &guides.depth {
                            let d0 = depth[index];
                            let d1 = depth[nindex];
                            let scale = config.sigma_depth * d0.abs().max(1.0);
                            weight *= (-(d0 - d1).abs() / scale).exp();
                        }
                        if weight <= 0.0 || !weight.is_finite() {
                            continue;
                        }
                        sum = sum + sample * weight;
                        weight_sum += weight;
                    }
                }
                next[index] = if weight_sum > 0.0 {
                    sum * (1.0 / weight_sum)
                } else {
                    centre
                };
            }
        }
        current = next;
    }

    let mut out = FrameBuffer::new(w, h)?;
    for (i, pixel) in out.pixels_mut().iter_mut().enumerate() {
        let rgb = current[i];
        let alpha = frame.pixels()[i].a;
        *pixel = match albedo {
            Some(a) => {
                let al = a[i];
                LinearRgba::new(rgb.r * al.r, rgb.g * al.g, rgb.b * al.b, alpha)
            }
            None => LinearRgba::new(rgb.r, rgb.g, rgb.b, alpha),
        };
    }
    Ok(out)
}

/// Blend a history frame into the current one: `out = current * (1 - alpha)
/// + history * alpha`. Used for temporal accumulation in the browser viewer.
pub fn temporal_blend(
    current: &FrameBuffer,
    history: &FrameBuffer,
    alpha: f32,
) -> Result<FrameBuffer> {
    if current.width() != history.width()
        || current.height() != history.height()
    {
        return Err(Error::invalid_target(format!(
            "current is {}x{} but history is {}x{}",
            current.width(),
            current.height(),
            history.width(),
            history.height()
        )));
    }
    if !alpha.is_finite() || !(0.0..=1.0).contains(&alpha) {
        return Err(Error::invalid_target(format!(
            "blend alpha {alpha} is outside [0, 1]"
        )));
    }
    let mut out = FrameBuffer::new(current.width(), current.height())?;
    for (i, pixel) in out.pixels_mut().iter_mut().enumerate() {
        let c = current.pixels()[i];
        let h = history.pixels()[i];
        *pixel = LinearRgba::new(
            c.r * (1.0 - alpha) + h.r * alpha,
            c.g * (1.0 - alpha) + h.g * alpha,
            c.b * (1.0 - alpha) + h.b * alpha,
            c.a,
        );
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pathtrace::pixel_seed;
    use montrs_math::rng::Pcg32;

    fn noisy(seed: u64) -> FrameBuffer {
        let mut frame = FrameBuffer::new(16, 16).unwrap();
        for y in 0..16 {
            for x in 0..16 {
                let mut rng = Pcg32::new(pixel_seed(x, y, 0, seed as u32), 1);
                let n = rng.next_f64() as f32;
                let v = 0.4 + 0.4 * n;
                frame.set(x, y, LinearRgba::new(v, v, v, 1.0)).unwrap();
            }
        }
        frame
    }

    fn variance(frame: &FrameBuffer) -> f32 {
        let values: Vec<f32> = frame.pixels().iter().map(|p| p.r).collect();
        let mean = values.iter().sum::<f32>() / values.len() as f32;
        values.iter().map(|v| (v - mean) * (v - mean)).sum::<f32>()
            / values.len() as f32
    }

    #[test]
    fn config_validation() {
        let mut cfg = DenoiseConfig::default();
        assert!(cfg.validate().is_ok());
        cfg.iterations = 9;
        assert!(cfg.validate().is_err());
        cfg = DenoiseConfig::default();
        cfg.sigma_color = 0.0;
        assert!(cfg.validate().is_err());
    }

    #[test]
    fn guide_length_is_checked() {
        let guides = Guides {
            normal: Some(vec![Vec3::new(0.0, 0.0, 1.0); 3]),
            ..Guides::none()
        };
        assert!(guides.validate(4, 4).is_err());
        assert!(Guides::none().validate(4, 4).is_ok());
    }

    #[test]
    fn constant_image_is_preserved() {
        let mut frame = FrameBuffer::new(8, 8).unwrap();
        frame.fill(LinearRgba::new(0.25, 0.5, 0.75, 1.0));
        let out = denoise(&frame, &Guides::none(), &DenoiseConfig::default())
            .unwrap();
        for p in out.pixels() {
            assert!((p.r - 0.25).abs() < 1e-4);
            assert!((p.g - 0.5).abs() < 1e-4);
            assert!((p.b - 0.75).abs() < 1e-4);
        }
    }

    #[test]
    fn noise_variance_drops() {
        let frame = noisy(7);
        let out = denoise(&frame, &Guides::none(), &DenoiseConfig::default())
            .unwrap();
        assert!(variance(&out) < variance(&frame));
        assert!(out.is_finite());
    }

    #[test]
    fn denoising_is_deterministic() {
        let frame = noisy(11);
        let a = denoise(&frame, &Guides::none(), &DenoiseConfig::default())
            .unwrap();
        let b = denoise(&frame, &Guides::none(), &DenoiseConfig::default())
            .unwrap();
        assert_eq!(a.hash(), b.hash());
    }

    #[test]
    fn depth_guide_preserves_a_hard_edge() {
        let mut frame = FrameBuffer::new(8, 8).unwrap();
        let mut depth = Vec::new();
        for y in 0..8 {
            for x in 0..8 {
                let left = x < 4;
                let v = if left { 0.1 } else { 0.9 };
                frame.set(x, y, LinearRgba::new(v, v, v, 1.0)).unwrap();
                depth.push(if left { 1.0 } else { 10.0 });
            }
        }
        let guides = Guides {
            depth: Some(depth),
            ..Guides::none()
        };
        let out = denoise(&frame, &guides, &DenoiseConfig::default()).unwrap();
        // Pixels just inside each half keep their own brightness.
        assert!((out.get(3, 4).unwrap().r - 0.1).abs() < 0.05);
        assert!((out.get(4, 4).unwrap().r - 0.9).abs() < 0.05);
    }

    #[test]
    fn albedo_demodulation_restores_texture() {
        let mut frame = FrameBuffer::new(4, 4).unwrap();
        let mut albedo = Vec::new();
        for y in 0..4 {
            for x in 0..4 {
                let a = Rgb::new(0.5, 0.25, 0.75);
                frame
                    .set(
                        x,
                        y,
                        LinearRgba::new(a.r * 2.0, a.g * 2.0, a.b * 2.0, 1.0),
                    )
                    .unwrap();
                albedo.push(a);
            }
        }
        let guides = Guides {
            albedo: Some(albedo),
            ..Guides::none()
        };
        let out = denoise(&frame, &guides, &DenoiseConfig::default()).unwrap();
        let p = out.get(1, 1).unwrap();
        assert!((p.r - 1.0).abs() < 1e-3);
        assert!((p.g - 0.5).abs() < 1e-3);
        assert!((p.b - 1.5).abs() < 1e-3);
    }

    #[test]
    fn non_finite_input_is_rejected() {
        let mut frame = FrameBuffer::new(2, 2).unwrap();
        frame
            .set(0, 0, LinearRgba::new(f32::NAN, 0.0, 0.0, 1.0))
            .unwrap();
        assert!(
            denoise(&frame, &Guides::none(), &DenoiseConfig::default())
                .is_err()
        );
    }

    #[test]
    fn firefly_clamp_pulls_outliers_back() {
        let mut frame = FrameBuffer::new(3, 3).unwrap();
        frame.fill(LinearRgba::new(0.1, 0.1, 0.1, 1.0));
        frame
            .set(1, 1, LinearRgba::new(10.0, 10.0, 10.0, 1.0))
            .unwrap();
        let out = clamp_fireflies(&frame, 4.0).unwrap();
        assert!(out.get(1, 1).unwrap().r < 1.0);
        assert!((out.get(0, 0).unwrap().r - 0.1).abs() < 1e-6);
        assert!(clamp_fireflies(&frame, 0.5).is_err());
    }

    #[test]
    fn temporal_blend_interpolates() {
        let mut a = FrameBuffer::new(2, 2).unwrap();
        a.fill(LinearRgba::new(1.0, 1.0, 1.0, 1.0));
        let mut b = FrameBuffer::new(2, 2).unwrap();
        b.fill(LinearRgba::new(0.0, 0.0, 0.0, 1.0));
        let out = temporal_blend(&a, &b, 0.25).unwrap();
        assert!((out.get(0, 0).unwrap().r - 0.75).abs() < 1e-6);
        assert!(temporal_blend(&a, &b, 1.5).is_err());
        let small = FrameBuffer::new(1, 1).unwrap();
        assert!(temporal_blend(&a, &small, 0.5).is_err());
    }
}
