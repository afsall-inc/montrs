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

//! Light baking for hybrid mode.
//!
//! A native process path-traces irradiance into a portable [`BakeArtifact`]
//! that a browser plays back in real time. Bakes are progressive: texels are
//! accumulated per tile, tiles are emitted in a deterministic order, and every
//! artifact carries the scene fingerprint it was baked from so a stale bake is
//! detected instead of silently displayed.
//!
//! Texel values are cosine-weighted mean incoming radiance, i.e. irradiance
//! divided by pi, so `albedo * texel` is the outgoing diffuse radiance.

use crate::{
    camera::Ray,
    error::{Error, Result},
    image::{FrameBuffer, LinearRgba},
    pathtrace::{PathTraceConfig, PathTracer, pixel_seed},
    scene::{FlattenedScene, RenderScene},
    surface::to_world,
};
use montrs_math::{DVec2, Rgb, Vec3, sampling::cosine_hemisphere};

/// Magic bytes at the start of every artifact.
pub const BAKE_MAGIC: &[u8; 8] = b"MRSBAKE1";
/// Magic bytes at the start of every streamed tile.
pub const TILE_MAGIC: &[u8; 8] = b"MRSBTIL1";
/// Artifact format version.
pub const BAKE_VERSION: u32 = 1;

fn fnv1a64(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for b in bytes {
        hash ^= u64::from(*b);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

/// A planar rectangle in world space that light is baked onto.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BakePatch {
    /// Corner of the patch at texel `(0, 0)`.
    pub origin: Vec3,
    /// Full extent along `u`.
    pub u_axis: Vec3,
    /// Full extent along `v`.
    pub v_axis: Vec3,
    /// Unit normal, `u x v`.
    pub normal: Vec3,
}

impl BakePatch {
    /// Build a patch; fails when the axes are degenerate or parallel.
    pub fn new(origin: Vec3, u_axis: Vec3, v_axis: Vec3) -> Result<Self> {
        if !origin.is_finite() || !u_axis.is_finite() || !v_axis.is_finite() {
            return Err(Error::invalid_scene(
                "bake patch vectors must be finite",
            ));
        }
        let normal = u_axis.cross(v_axis).try_normalize().ok_or_else(|| {
            Error::invalid_scene("bake patch axes are parallel or degenerate")
        })?;
        Ok(Self {
            origin,
            u_axis,
            v_axis,
            normal,
        })
    }

    /// World position of the centre of texel `(x, y)`.
    pub fn texel_center(
        &self,
        x: usize,
        y: usize,
        width: usize,
        height: usize,
    ) -> Option<Vec3> {
        if width == 0 || height == 0 || x >= width || y >= height {
            return None;
        }
        let u = (x as f32 + 0.5) / width as f32;
        let v = (y as f32 + 0.5) / height as f32;
        Some(self.origin + self.u_axis * u + self.v_axis * v)
    }

    /// Total area of the patch.
    pub fn area(&self) -> f32 {
        self.u_axis.cross(self.v_axis).length()
    }
}

/// Bake settings.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BakeConfig {
    /// Texels along `u`.
    pub width: usize,
    /// Texels along `v`.
    pub height: usize,
    /// Path-traced samples per texel.
    pub samples_per_texel: u32,
    /// Seed mixed into every texel sample stream.
    pub seed: u32,
}

impl Default for BakeConfig {
    fn default() -> Self {
        Self {
            width: 64,
            height: 64,
            samples_per_texel: 64,
            seed: 1,
        }
    }
}

impl BakeConfig {
    /// Reject degenerate bake targets.
    pub fn validate(&self) -> Result<()> {
        if self.width == 0 || self.height == 0 {
            return Err(Error::invalid_target(format!(
                "{}x{} is not a valid bake size",
                self.width, self.height
            )));
        }
        if self.width.checked_mul(self.height).is_none() {
            return Err(Error::invalid_target("bake size overflows"));
        }
        if self.samples_per_texel == 0 {
            return Err(Error::invalid_target(
                "samples_per_texel must be at least 1",
            ));
        }
        Ok(())
    }
}

/// Progressive accumulation of baked texels.
#[derive(Clone, Debug)]
pub struct BakeAccumulator {
    width: usize,
    height: usize,
    sum: Vec<[f64; 3]>,
    samples: Vec<u32>,
    fingerprint: u64,
}

impl BakeAccumulator {
    /// Allocate an accumulator for `width` x `height` texels.
    pub fn new(width: usize, height: usize, fingerprint: u64) -> Result<Self> {
        if width == 0 || height == 0 {
            return Err(Error::invalid_target(format!(
                "{width}x{height} is not a valid bake size"
            )));
        }
        Ok(Self {
            width,
            height,
            sum: vec![[0.0; 3]; width * height],
            samples: vec![0; width * height],
            fingerprint,
        })
    }

    /// Width in texels.
    pub fn width(&self) -> usize {
        self.width
    }

    /// Height in texels.
    pub fn height(&self) -> usize {
        self.height
    }

    /// Samples accumulated for texel `(x, y)`.
    pub fn samples_at(&self, x: usize, y: usize) -> Option<u32> {
        if x >= self.width || y >= self.height {
            return None;
        }
        Some(self.samples[y * self.width + x])
    }

    /// Mean of the samples accumulated for texel `(x, y)`; black when the
    /// texel has no samples yet.
    pub fn mean_at(&self, x: usize, y: usize) -> Option<Rgb> {
        if x >= self.width || y >= self.height {
            return None;
        }
        let index = y * self.width + x;
        let count = self.samples[index];
        if count == 0 {
            return Some(Rgb::BLACK);
        }
        let n = f64::from(count);
        Some(Rgb::new(
            (self.sum[index][0] / n) as f32,
            (self.sum[index][1] / n) as f32,
            (self.sum[index][2] / n) as f32,
        ))
    }

    /// Add one radiance sample to texel `(x, y)`.
    pub fn add_sample(
        &mut self,
        x: usize,
        y: usize,
        radiance: Rgb,
    ) -> Option<()> {
        if x >= self.width || y >= self.height {
            return None;
        }
        if !radiance.is_finite() {
            return None;
        }
        let index = y * self.width + x;
        self.sum[index][0] += f64::from(radiance.r);
        self.sum[index][1] += f64::from(radiance.g);
        self.sum[index][2] += f64::from(radiance.b);
        self.samples[index] += 1;
        Some(())
    }

    /// Snapshot the current state as an artifact. Texels without samples are
    /// black.
    pub fn to_artifact(&self, samples_per_texel: u32) -> Result<BakeArtifact> {
        let mut texels = Vec::with_capacity(self.sum.len());
        for (sum, count) in self.sum.iter().zip(self.samples.iter()) {
            if *count == 0 {
                texels.push(Rgb::BLACK);
            } else {
                let n = f64::from(*count);
                texels.push(Rgb::new(
                    (sum[0] / n) as f32,
                    (sum[1] / n) as f32,
                    (sum[2] / n) as f32,
                ));
            }
        }
        BakeArtifact::new(
            self.width,
            self.height,
            samples_per_texel,
            self.fingerprint,
            texels,
        )
    }
}

/// A portable light bake.
#[derive(Clone, Debug, PartialEq)]
pub struct BakeArtifact {
    width: usize,
    height: usize,
    samples_per_texel: u32,
    fingerprint: u64,
    texels: Vec<Rgb>,
}

impl BakeArtifact {
    /// Build an artifact; fails on a size mismatch or non-finite texels.
    pub fn new(
        width: usize,
        height: usize,
        samples_per_texel: u32,
        fingerprint: u64,
        texels: Vec<Rgb>,
    ) -> Result<Self> {
        if width == 0 || height == 0 {
            return Err(Error::invalid_target(format!(
                "{width}x{height} is not a valid bake size"
            )));
        }
        if texels.len() != width * height {
            return Err(Error::Bake(format!(
                "expected {} texels, got {}",
                width * height,
                texels.len()
            )));
        }
        if let Some(bad) = texels.iter().position(|t| !t.is_finite()) {
            return Err(Error::Bake(format!("texel {bad} is not finite")));
        }
        Ok(Self {
            width,
            height,
            samples_per_texel,
            fingerprint,
            texels,
        })
    }

    /// Width in texels.
    pub fn width(&self) -> usize {
        self.width
    }

    /// Height in texels.
    pub fn height(&self) -> usize {
        self.height
    }

    /// Samples per texel the bake targeted.
    pub fn samples_per_texel(&self) -> u32 {
        self.samples_per_texel
    }

    /// Fingerprint of the scene this bake came from.
    pub fn fingerprint(&self) -> u64 {
        self.fingerprint
    }

    /// Texels, row-major.
    pub fn texels(&self) -> &[Rgb] {
        &self.texels
    }

    /// Nearest texel lookup.
    pub fn texel(&self, x: usize, y: usize) -> Option<Rgb> {
        if x >= self.width || y >= self.height {
            return None;
        }
        Some(self.texels[y * self.width + x])
    }

    /// Bilinear lookup at normalised coordinates `(u, v)` in `[0, 1]`.
    pub fn sample(&self, u: f32, v: f32) -> Option<Rgb> {
        if !u.is_finite() || !v.is_finite() {
            return None;
        }
        let fx = u.clamp(0.0, 1.0) * self.width as f32 - 0.5;
        let fy = v.clamp(0.0, 1.0) * self.height as f32 - 0.5;
        let x0 = fx.floor().max(0.0) as usize;
        let y0 = fy.floor().max(0.0) as usize;
        let x1 = (x0 + 1).min(self.width - 1);
        let y1 = (y0 + 1).min(self.height - 1);
        let tx = (fx - x0 as f32).clamp(0.0, 1.0);
        let ty = (fy - y0 as f32).clamp(0.0, 1.0);
        let a = self.texel(x0, y0)?;
        let b = self.texel(x1, y0)?;
        let c = self.texel(x0, y1)?;
        let d = self.texel(x1, y1)?;
        Some(Rgb::new(
            (a.r * (1.0 - tx) + b.r * tx) * (1.0 - ty)
                + (c.r * (1.0 - tx) + d.r * tx) * ty,
            (a.g * (1.0 - tx) + b.g * tx) * (1.0 - ty)
                + (c.g * (1.0 - tx) + d.g * tx) * ty,
            (a.b * (1.0 - tx) + b.b * tx) * (1.0 - ty)
                + (c.b * (1.0 - tx) + d.b * tx) * ty,
        ))
    }

    /// View the bake as a frame buffer.
    pub fn to_frame(&self) -> Result<FrameBuffer> {
        let mut frame = FrameBuffer::new(self.width, self.height)?;
        for (pixel, texel) in
            frame.pixels_mut().iter_mut().zip(self.texels.iter())
        {
            *pixel = LinearRgba::new(texel.r, texel.g, texel.b, 1.0);
        }
        Ok(frame)
    }

    /// Reject the artifact when it was baked from a different scene.
    pub fn check_fingerprint(&self, fingerprint: u64) -> Result<()> {
        if self.fingerprint != fingerprint {
            return Err(Error::Bake(format!(
                "artifact fingerprint {:#018x} does not match scene \
                 {fingerprint:#018x}",
                self.fingerprint
            )));
        }
        Ok(())
    }

    /// Serialise to bytes: magic, version, sizes, fingerprint, payload and a
    /// trailing FNV-1a checksum.
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(40 + self.texels.len() * 12);
        out.extend_from_slice(BAKE_MAGIC);
        out.extend_from_slice(&BAKE_VERSION.to_le_bytes());
        out.extend_from_slice(&(self.width as u32).to_le_bytes());
        out.extend_from_slice(&(self.height as u32).to_le_bytes());
        out.extend_from_slice(&self.samples_per_texel.to_le_bytes());
        out.extend_from_slice(&self.fingerprint.to_le_bytes());
        out.extend_from_slice(&((self.texels.len() * 12) as u64).to_le_bytes());
        for texel in &self.texels {
            for value in [texel.r, texel.g, texel.b] {
                out.extend_from_slice(&value.to_bits().to_le_bytes());
            }
        }
        let checksum = fnv1a64(&out);
        out.extend_from_slice(&checksum.to_le_bytes());
        out
    }

    /// Parse and validate an artifact produced by [`BakeArtifact::encode`].
    pub fn decode(bytes: &[u8]) -> Result<Self> {
        if bytes.len() < 40 {
            return Err(Error::Bake("artifact is truncated".to_string()));
        }
        if &bytes[0..8] != BAKE_MAGIC {
            return Err(Error::Bake(
                "artifact magic does not match".to_string(),
            ));
        }
        let read_u32 = |offset: usize| -> u32 {
            u32::from_le_bytes([
                bytes[offset],
                bytes[offset + 1],
                bytes[offset + 2],
                bytes[offset + 3],
            ])
        };
        let read_u64 = |offset: usize| -> u64 {
            let mut buf = [0u8; 8];
            buf.copy_from_slice(&bytes[offset..offset + 8]);
            u64::from_le_bytes(buf)
        };
        let version = read_u32(8);
        if version != BAKE_VERSION {
            return Err(Error::Bake(format!(
                "artifact version {version} is not {BAKE_VERSION}"
            )));
        }
        let width = read_u32(12) as usize;
        let height = read_u32(16) as usize;
        let samples_per_texel = read_u32(20);
        let fingerprint = read_u64(24);
        let payload_len = read_u64(32) as usize;
        if !payload_len.is_multiple_of(12) {
            return Err(Error::Bake(
                "payload length is not a multiple of 12".to_string(),
            ));
        }
        let body_end = 40 + payload_len;
        if bytes.len() != body_end + 8 {
            return Err(Error::Bake(
                "artifact length does not match its header".to_string(),
            ));
        }
        let expected = fnv1a64(&bytes[..body_end]);
        let found = read_u64(body_end);
        if found != expected {
            return Err(Error::Bake(format!(
                "artifact checksum {found:#018x} is not {expected:#018x}"
            )));
        }
        if width == 0 || height == 0 || width * height * 12 != payload_len {
            return Err(Error::Bake(
                "artifact dimensions do not match the payload".to_string(),
            ));
        }
        let mut texels = Vec::with_capacity(payload_len / 12);
        for i in 0..payload_len / 12 {
            let offset = 40 + i * 12;
            let mut channels = [0.0f32; 3];
            for (c, channel) in channels.iter_mut().enumerate() {
                let mut buf = [0u8; 4];
                buf.copy_from_slice(&bytes[offset + c * 4..offset + c * 4 + 4]);
                *channel = f32::from_bits(u32::from_le_bytes(buf));
            }
            texels.push(Rgb::new(channels[0], channels[1], channels[2]));
        }
        Self::new(width, height, samples_per_texel, fingerprint, texels)
    }
}

/// One streamed tile of a progressive bake.
#[derive(Clone, Debug, PartialEq)]
pub struct BakeTile {
    /// Tile index in the deterministic tile plan.
    pub index: u32,
    /// First texel column.
    pub x: usize,
    /// First texel row.
    pub y: usize,
    /// Tile width in texels.
    pub width: usize,
    /// Tile height in texels.
    pub height: usize,
    /// Baked texels, row-major.
    pub texels: Vec<Rgb>,
}

impl BakeTile {
    /// Serialise the tile for transport to a browser.
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(32 + self.texels.len() * 12);
        out.extend_from_slice(TILE_MAGIC);
        out.extend_from_slice(&self.index.to_le_bytes());
        out.extend_from_slice(&(self.x as u32).to_le_bytes());
        out.extend_from_slice(&(self.y as u32).to_le_bytes());
        out.extend_from_slice(&(self.width as u32).to_le_bytes());
        out.extend_from_slice(&(self.height as u32).to_le_bytes());
        for texel in &self.texels {
            for value in [texel.r, texel.g, texel.b] {
                out.extend_from_slice(&value.to_bits().to_le_bytes());
            }
        }
        let checksum = fnv1a64(&out);
        out.extend_from_slice(&checksum.to_le_bytes());
        out
    }

    /// Parse a tile produced by [`BakeTile::encode`].
    pub fn decode(bytes: &[u8]) -> Result<Self> {
        if bytes.len() < 36 || &bytes[0..8] != TILE_MAGIC {
            return Err(Error::Bake("tile header is invalid".to_string()));
        }
        let read_u32 = |offset: usize| -> u32 {
            u32::from_le_bytes([
                bytes[offset],
                bytes[offset + 1],
                bytes[offset + 2],
                bytes[offset + 3],
            ])
        };
        let index = read_u32(8);
        let x = read_u32(12) as usize;
        let y = read_u32(16) as usize;
        let width = read_u32(20) as usize;
        let height = read_u32(24) as usize;
        let body_end = bytes.len() - 8;
        let mut buf = [0u8; 8];
        buf.copy_from_slice(&bytes[body_end..]);
        let found = u64::from_le_bytes(buf);
        let expected = fnv1a64(&bytes[..body_end]);
        if found != expected {
            return Err(Error::Bake("tile checksum mismatch".to_string()));
        }
        if width == 0 || height == 0 || body_end != 28 + width * height * 12 {
            return Err(Error::Bake(
                "tile dimensions do not match the payload".to_string(),
            ));
        }
        let mut texels = Vec::with_capacity(width * height);
        for i in 0..width * height {
            let offset = 28 + i * 12;
            let mut channels = [0.0f32; 3];
            for (c, channel) in channels.iter_mut().enumerate() {
                let mut raw = [0u8; 4];
                raw.copy_from_slice(&bytes[offset + c * 4..offset + c * 4 + 4]);
                *channel = f32::from_bits(u32::from_le_bytes(raw));
            }
            texels.push(Rgb::new(channels[0], channels[1], channels[2]));
        }
        Ok(Self {
            index,
            x,
            y,
            width,
            height,
            texels,
        })
    }

    /// Texel inside the tile.
    pub fn texel(&self, x: usize, y: usize) -> Option<Rgb> {
        if x >= self.width || y >= self.height {
            return None;
        }
        Some(self.texels[y * self.width + x])
    }
}

/// Bakes irradiance onto a patch by path tracing the scene.
#[derive(Clone, Debug)]
pub struct LightmapBaker {
    tracer: PathTracer,
    patch: BakePatch,
    config: BakeConfig,
    fingerprint: u64,
}

impl LightmapBaker {
    /// Build a baker for `scene`.
    pub fn new(
        scene: &RenderScene,
        patch: BakePatch,
        config: BakeConfig,
    ) -> Result<Self> {
        config.validate()?;
        let flat = scene.flatten()?;
        let fingerprint = scene_fingerprint(&flat);
        let tracer = PathTracer::new(
            flat,
            PathTraceConfig {
                seed: config.seed,
                ..PathTraceConfig::default()
            },
        );
        Ok(Self {
            tracer,
            patch,
            config,
            fingerprint,
        })
    }

    /// The patch being baked.
    pub fn patch(&self) -> &BakePatch {
        &self.patch
    }

    /// The bake settings.
    pub fn config(&self) -> &BakeConfig {
        &self.config
    }

    /// Fingerprint of the scene this baker traces.
    pub fn fingerprint(&self) -> u64 {
        self.fingerprint
    }

    /// Accumulate `samples` more samples for the rectangle
    /// `[x0, x1) x [y0, y1)`.
    pub fn bake_tile(
        &self,
        accumulator: &mut BakeAccumulator,
        x0: usize,
        y0: usize,
        x1: usize,
        y1: usize,
        samples: u32,
    ) -> Result<()> {
        if accumulator.width() != self.config.width
            || accumulator.height() != self.config.height
        {
            return Err(Error::invalid_target(
                "accumulator size does not match the bake configuration",
            ));
        }
        if x0 > x1
            || y0 > y1
            || x1 > self.config.width
            || y1 > self.config.height
        {
            return Err(Error::invalid_target(format!(
                "tile [{x0},{x1})x[{y0},{y1}) does not fit {}x{}",
                self.config.width, self.config.height
            )));
        }
        for y in y0..y1 {
            for x in x0..x1 {
                let Some(position) = self.patch.texel_center(
                    x,
                    y,
                    self.config.width,
                    self.config.height,
                ) else {
                    continue;
                };
                let origin = position + self.patch.normal * 1e-4;
                let already = accumulator.samples_at(x, y).unwrap_or(0);
                for s in 0..samples {
                    let mut seed =
                        pixel_seed(x, y, already + s, self.config.seed);
                    let u =
                        DVec2::new(next_f64(&mut seed), next_f64(&mut seed));
                    let local = cosine_hemisphere(u);
                    let dir = to_world(
                        Vec3::new(
                            local.x as f32,
                            local.y as f32,
                            local.z as f32,
                        ),
                        self.patch.normal,
                    )
                    .and_then(|d| d.try_normalize())
                    .unwrap_or(self.patch.normal);
                    let radiance =
                        self.tracer.trace(Ray::new(origin, dir), seed);
                    accumulator.add_sample(x, y, radiance);
                }
            }
        }
        Ok(())
    }

    /// Bake the whole patch in one go.
    pub fn bake(&self) -> Result<BakeArtifact> {
        let mut accumulator = BakeAccumulator::new(
            self.config.width,
            self.config.height,
            self.fingerprint,
        )?;
        self.bake_tile(
            &mut accumulator,
            0,
            0,
            self.config.width,
            self.config.height,
            self.config.samples_per_texel,
        )?;
        accumulator.to_artifact(self.config.samples_per_texel)
    }

    /// Deterministic tile plan: row-major rectangles of at most `tile_size`.
    pub fn tile_plan(
        &self,
        tile_size: usize,
    ) -> Vec<(usize, usize, usize, usize)> {
        let size = tile_size.max(1);
        let mut plan = Vec::new();
        let mut y = 0;
        while y < self.config.height {
            let y1 = (y + size).min(self.config.height);
            let mut x = 0;
            while x < self.config.width {
                let x1 = (x + size).min(self.config.width);
                plan.push((x, y, x1, y1));
                x = x1;
            }
            y = y1;
        }
        plan
    }

    /// Render one tile of the plan at a given sample depth.
    pub fn bake_stream_tile(
        &self,
        index: usize,
        tile_size: usize,
        samples: u32,
    ) -> Result<Option<BakeTile>> {
        let plan = self.tile_plan(tile_size);
        let Some((x0, y0, x1, y1)) = plan.get(index).copied() else {
            return Ok(None);
        };
        let mut accumulator = BakeAccumulator::new(
            self.config.width,
            self.config.height,
            self.fingerprint,
        )?;
        self.bake_tile(&mut accumulator, x0, y0, x1, y1, samples)?;
        let mut texels = Vec::with_capacity((x1 - x0) * (y1 - y0));
        for y in y0..y1 {
            for x in x0..x1 {
                texels.push(accumulator.mean_at(x, y).unwrap_or(Rgb::BLACK));
            }
        }
        Ok(Some(BakeTile {
            index: index as u32,
            x: x0,
            y: y0,
            width: x1 - x0,
            height: y1 - y0,
            texels,
        }))
    }
}

fn next_f64(state: &mut u64) -> f64 {
    // SplitMix64 step: keeps texel sample streams independent of the tracer's
    // internal generator while staying deterministic.
    *state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^= z >> 31;
    (z >> 11) as f64 / (1u64 << 53) as f64
}

/// Deterministic fingerprint of a flattened scene: geometry, materials, lights
/// and environment.
pub fn scene_fingerprint(scene: &FlattenedScene) -> u64 {
    let mut bytes: Vec<u8> = Vec::new();
    for tri in scene.triangles() {
        for v in [tri.v0, tri.v1, tri.v2] {
            for value in [v.x, v.y, v.z] {
                bytes.extend_from_slice(&value.to_bits().to_le_bytes());
            }
        }
        bytes.extend_from_slice(&tri.material.to_le_bytes());
    }
    for material in scene.materials() {
        material.hash_into(&mut bytes);
    }
    for value in [
        scene.environment().r,
        scene.environment().g,
        scene.environment().b,
    ] {
        bytes.extend_from_slice(&value.to_bits().to_le_bytes());
    }
    fnv1a64(&bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        bvh::Triangle,
        scene::{Instance, Light, Material, Mesh},
    };
    use montrs_math::Transform32;

    fn scene() -> RenderScene {
        let mut scene = RenderScene::new();
        let mesh = scene.add_mesh(Mesh::new(vec![
            Triangle::new(
                Vec3::new(-1.0, -1.0, 0.0),
                Vec3::new(1.0, -1.0, 0.0),
                Vec3::new(1.0, 1.0, 0.0),
                0,
            ),
            Triangle::new(
                Vec3::new(-1.0, -1.0, 0.0),
                Vec3::new(1.0, 1.0, 0.0),
                Vec3::new(-1.0, 1.0, 0.0),
                0,
            ),
        ]));
        scene.add_material(Material::diffuse(Rgb::new(0.8, 0.8, 0.8)));
        scene.add_instance(Instance {
            mesh,
            transform: Transform32::identity(),
            material: Some(0),
        });
        scene.add_light(Light::Point {
            position: Vec3::new(0.0, 0.0, 2.0),
            intensity: Rgb::new(30.0, 30.0, 30.0),
        });
        scene.set_environment(Rgb::new(0.4, 0.4, 0.4));
        scene
    }

    fn patch() -> BakePatch {
        BakePatch::new(
            Vec3::new(-0.5, -0.5, 1.0),
            Vec3::new(1.0, 0.0, 0.0),
            Vec3::new(0.0, 1.0, 0.0),
        )
        .unwrap()
    }

    fn config() -> BakeConfig {
        BakeConfig {
            width: 4,
            height: 4,
            samples_per_texel: 4,
            seed: 3,
        }
    }

    #[test]
    fn patch_rejects_degenerate_axes() {
        assert!(
            BakePatch::new(Vec3::zero(), Vec3::zero(), Vec3::zero()).is_err()
        );
        assert!(
            BakePatch::new(
                Vec3::zero(),
                Vec3::new(1.0, 0.0, 0.0),
                Vec3::new(2.0, 0.0, 0.0)
            )
            .is_err()
        );
        let p = patch();
        assert!((p.normal.z - 1.0).abs() < 1e-6);
        assert!((p.area() - 1.0).abs() < 1e-6);
        assert!(p.texel_center(4, 0, 4, 4).is_none());
        assert!(p.texel_center(0, 0, 4, 4).is_some());
    }

    #[test]
    fn config_validation() {
        let mut cfg = config();
        assert!(cfg.validate().is_ok());
        cfg.width = 0;
        assert!(cfg.validate().is_err());
        cfg = config();
        cfg.samples_per_texel = 0;
        assert!(cfg.validate().is_err());
    }

    #[test]
    fn bake_is_deterministic_and_lit() {
        let baker = LightmapBaker::new(&scene(), patch(), config()).unwrap();
        let a = baker.bake().unwrap();
        let b = baker.bake().unwrap();
        assert_eq!(a, b);
        assert_eq!(a.width(), 4);
        assert_eq!(a.height(), 4);
        let centre = a.texel(2, 2).unwrap();
        assert!(centre.r > 0.0, "baked texel was black");
    }

    #[test]
    fn tiles_match_a_single_bake() {
        let baker = LightmapBaker::new(&scene(), patch(), config()).unwrap();
        let mut accumulator =
            BakeAccumulator::new(4, 4, baker.fingerprint()).unwrap();
        baker.bake_tile(&mut accumulator, 0, 0, 2, 4, 4).unwrap();
        baker.bake_tile(&mut accumulator, 2, 0, 4, 4, 4).unwrap();
        let tiled = accumulator.to_artifact(4).unwrap();
        assert_eq!(tiled, baker.bake().unwrap());
    }

    #[test]
    fn progressive_bake_refines_texels() {
        let baker = LightmapBaker::new(&scene(), patch(), config()).unwrap();
        let mut accumulator =
            BakeAccumulator::new(4, 4, baker.fingerprint()).unwrap();
        baker.bake_tile(&mut accumulator, 0, 0, 4, 4, 1).unwrap();
        assert_eq!(accumulator.samples_at(0, 0), Some(1));
        baker.bake_tile(&mut accumulator, 0, 0, 4, 4, 1).unwrap();
        assert_eq!(accumulator.samples_at(0, 0), Some(2));
        let artifact = accumulator.to_artifact(2).unwrap();
        assert_eq!(artifact.samples_per_texel(), 2);
    }

    #[test]
    fn rejects_bad_tiles_and_accumulators() {
        let baker = LightmapBaker::new(&scene(), patch(), config()).unwrap();
        let mut accumulator =
            BakeAccumulator::new(4, 4, baker.fingerprint()).unwrap();
        assert!(baker.bake_tile(&mut accumulator, 0, 0, 8, 8, 1).is_err());
        let wrong = BakeAccumulator::new(2, 2, 0).unwrap();
        let mut wrong = wrong;
        assert!(baker.bake_tile(&mut wrong, 0, 0, 2, 2, 1).is_err());
    }

    #[test]
    fn artifact_roundtrip_and_validation() {
        let baker = LightmapBaker::new(&scene(), patch(), config()).unwrap();
        let artifact = baker.bake().unwrap();
        let bytes = artifact.encode();
        let decoded = BakeArtifact::decode(&bytes).unwrap();
        assert_eq!(artifact, decoded);
        assert!(decoded.check_fingerprint(baker.fingerprint()).is_ok());
        assert!(decoded.check_fingerprint(baker.fingerprint() ^ 1).is_err());

        let mut corrupted = bytes.clone();
        let index = corrupted.len() - 12;
        corrupted[index] ^= 0xFF;
        assert!(BakeArtifact::decode(&corrupted).is_err());
        assert!(BakeArtifact::decode(&bytes[..bytes.len() - 1]).is_err());
        assert!(
            BakeArtifact::decode(b"not a bake artifact at all, really not")
                .is_err()
        );
    }

    #[test]
    fn artifact_sampling_and_frame() {
        let baker = LightmapBaker::new(&scene(), patch(), config()).unwrap();
        let artifact = baker.bake().unwrap();
        let frame = artifact.to_frame().unwrap();
        assert_eq!(frame.width(), 4);
        assert!(artifact.sample(0.5, 0.5).is_some());
        assert!(artifact.sample(f32::NAN, 0.5).is_none());
        assert!(artifact.texel(9, 9).is_none());
    }

    #[test]
    fn artifact_construction_rejects_mismatches() {
        assert!(BakeArtifact::new(2, 2, 1, 0, vec![Rgb::BLACK; 3]).is_err());
        assert!(BakeArtifact::new(0, 2, 1, 0, vec![]).is_err());
        assert!(
            BakeArtifact::new(1, 1, 1, 0, vec![Rgb::new(f32::NAN, 0.0, 0.0)])
                .is_err()
        );
    }

    #[test]
    fn tile_plan_covers_the_patch() {
        let baker = LightmapBaker::new(&scene(), patch(), config()).unwrap();
        let plan = baker.tile_plan(2);
        assert_eq!(plan.len(), 4);
        let mut covered = 0;
        for (x0, y0, x1, y1) in &plan {
            covered += (x1 - x0) * (y1 - y0);
        }
        assert_eq!(covered, 16);
        assert!(baker.bake_stream_tile(99, 2, 1).unwrap().is_none());
    }

    #[test]
    fn stream_tiles_roundtrip() {
        let baker = LightmapBaker::new(&scene(), patch(), config()).unwrap();
        let tile = baker.bake_stream_tile(0, 2, 2).unwrap().expect("tile");
        assert_eq!(tile.width, 2);
        assert_eq!(tile.height, 2);
        let decoded = BakeTile::decode(&tile.encode()).unwrap();
        assert_eq!(tile, decoded);
        assert!(tile.texel(0, 0).is_some());
        assert!(tile.texel(5, 5).is_none());

        let mut corrupted = tile.encode();
        let last = corrupted.len() - 10;
        corrupted[last] ^= 0xFF;
        assert!(BakeTile::decode(&corrupted).is_err());
        assert!(BakeTile::decode(b"short").is_err());
    }

    #[test]
    fn fingerprint_tracks_scene_content() {
        let base = scene_fingerprint(&scene().flatten().unwrap());
        let mut other = scene();
        other.set_environment(Rgb::new(0.2, 0.2, 0.2));
        assert_ne!(base, scene_fingerprint(&other.flatten().unwrap()));
        assert_eq!(base, scene_fingerprint(&scene().flatten().unwrap()));
    }

    #[test]
    fn accumulator_ignores_bad_input() {
        let mut accumulator = BakeAccumulator::new(2, 2, 0).unwrap();
        assert!(accumulator.add_sample(5, 0, Rgb::WHITE).is_none());
        assert!(
            accumulator
                .add_sample(0, 0, Rgb::new(f32::NAN, 0.0, 0.0))
                .is_none()
        );
        assert!(accumulator.add_sample(0, 0, Rgb::WHITE).is_some());
        let artifact = accumulator.to_artifact(1).unwrap();
        assert_eq!(artifact.texel(0, 0), Some(Rgb::WHITE));
        assert_eq!(artifact.texel(1, 1), Some(Rgb::BLACK));
        assert!(BakeAccumulator::new(0, 4, 0).is_err());
    }
}
