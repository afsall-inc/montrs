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

//! Texture data, sampling descriptors, procedural generation hooks and the
//! `.mrstex` container.
//!
//! A [`Texture`] is renderer-agnostic pixel data plus the [`Sampler`] that
//! says how it should be filtered and wrapped. Pixels are either 8-bit
//! integers or 32-bit floats, with one to four channels.
//!
//! The CPU sampling here is a *reference implementation*: it exists so tests
//! and tools can evaluate a texture without a GPU, and so the renderer's
//! behaviour can be checked against it. It never touches a GPU.
//!
//! # Container
//!
//! [`encode_texture`] writes a `.mrstex` blob: an 8-byte magic, a version, a
//! compression tag, a payload length and a CRC-32 of the stored payload (see
//! [`crate::codec`]). The payload is a set of tagged sections, so a future
//! version can add sections without breaking older readers.

use crate::codec::{
    self, ByteReader, ByteWriter, Compression, ContainerError, ContainerHeader,
};
use montrs_math::{Rgb, Rgba, Vec2};
use serde::{Deserialize, Serialize};

/// Identifier of a texture inside a [`crate::scene::Scene`].
#[derive(
    Clone,
    Copy,
    Debug,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    Serialize,
    Deserialize,
)]
pub struct TextureId(pub u32);

/// How the values of a texture are to be interpreted.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize,
)]
pub enum ColorSpace {
    /// Linear-light values.
    #[default]
    Linear,
    /// sRGB-encoded colour values.
    Srgb,
    /// Non-colour data (masks, roughness, normals): never colour-converted.
    Data,
}

impl ColorSpace {
    /// Wire tag used by the `.mrstex` container.
    pub fn tag(self) -> u8 {
        match self {
            ColorSpace::Linear => 0,
            ColorSpace::Srgb => 1,
            ColorSpace::Data => 2,
        }
    }

    /// Wire tag to colour space; `None` for an unknown tag.
    pub fn from_tag(tag: u8) -> Option<Self> {
        match tag {
            0 => Some(ColorSpace::Linear),
            1 => Some(ColorSpace::Srgb),
            2 => Some(ColorSpace::Data),
            _ => None,
        }
    }
}

/// How a texture coordinate is wrapped outside `[0, 1]`.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize,
)]
pub enum Wrap {
    /// Repeat the texture.
    #[default]
    Repeat,
    /// Clamp to the edge texel.
    ClampToEdge,
    /// Mirror the texture on every other repetition.
    MirroredRepeat,
}

impl Wrap {
    /// Wire tag used by the `.mrstex` container.
    pub fn tag(self) -> u8 {
        match self {
            Wrap::Repeat => 0,
            Wrap::ClampToEdge => 1,
            Wrap::MirroredRepeat => 2,
        }
    }

    /// Wire tag to wrap mode; `None` for an unknown tag.
    pub fn from_tag(tag: u8) -> Option<Self> {
        match tag {
            0 => Some(Wrap::Repeat),
            1 => Some(Wrap::ClampToEdge),
            2 => Some(Wrap::MirroredRepeat),
            _ => None,
        }
    }

    /// Wrap a coordinate into `[0, 1]`.
    pub fn apply(self, value: f32) -> f32 {
        if !value.is_finite() {
            return 0.0;
        }
        match self {
            Wrap::ClampToEdge => value.clamp(0.0, 1.0),
            Wrap::Repeat => value.rem_euclid(1.0),
            Wrap::MirroredRepeat => {
                let t = value.rem_euclid(2.0);
                if t > 1.0 { 2.0 - t } else { t }
            }
        }
    }
}

/// Texel filter used when minifying or magnifying.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize,
)]
pub enum Filter {
    /// Take the nearest texel.
    Nearest,
    /// Bilinear interpolation between the four nearest texels.
    #[default]
    Linear,
}

impl Filter {
    /// Wire tag used by the `.mrstex` container.
    pub fn tag(self) -> u8 {
        match self {
            Filter::Nearest => 0,
            Filter::Linear => 1,
        }
    }

    /// Wire tag to filter; `None` for an unknown tag.
    pub fn from_tag(tag: u8) -> Option<Self> {
        match tag {
            0 => Some(Filter::Nearest),
            1 => Some(Filter::Linear),
            _ => None,
        }
    }
}

/// Mipmap filter used when minifying.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize,
)]
pub enum MipFilter {
    /// Never use mipmaps.
    None,
    /// Pick the nearest mip level.
    Nearest,
    /// Blend two mip levels.
    #[default]
    Linear,
}

impl MipFilter {
    /// Wire tag used by the `.mrstex` container.
    pub fn tag(self) -> u8 {
        match self {
            MipFilter::None => 0,
            MipFilter::Nearest => 1,
            MipFilter::Linear => 2,
        }
    }

    /// Wire tag to mip filter; `None` for an unknown tag.
    pub fn from_tag(tag: u8) -> Option<Self> {
        match tag {
            0 => Some(MipFilter::None),
            1 => Some(MipFilter::Nearest),
            2 => Some(MipFilter::Linear),
            _ => None,
        }
    }
}

/// How a texture is filtered and wrapped.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Sampler {
    /// Filter used when a texel covers less than a pixel.
    pub min_filter: Filter,
    /// Filter used when a texel covers more than a pixel.
    pub mag_filter: Filter,
    /// Mipmap filter.
    pub mip_filter: MipFilter,
    /// Wrapping along U.
    pub wrap_s: Wrap,
    /// Wrapping along V.
    pub wrap_t: Wrap,
    /// Anisotropic filtering level (`1` disables it).
    pub anisotropy: u8,
}

impl Default for Sampler {
    fn default() -> Self {
        Self {
            min_filter: Filter::Linear,
            mag_filter: Filter::Linear,
            mip_filter: MipFilter::Linear,
            wrap_s: Wrap::Repeat,
            wrap_t: Wrap::Repeat,
            anisotropy: 1,
        }
    }
}

impl Sampler {
    /// A nearest-neighbour sampler that clamps to the edge.
    pub fn nearest_clamped() -> Self {
        Self {
            min_filter: Filter::Nearest,
            mag_filter: Filter::Nearest,
            mip_filter: MipFilter::None,
            wrap_s: Wrap::ClampToEdge,
            wrap_t: Wrap::ClampToEdge,
            anisotropy: 1,
        }
    }
}

/// Pixel storage of a [`Texture`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Pixels {
    /// 8-bit values, row-major, `channels` per pixel.
    U8(Vec<u8>),
    /// 32-bit float values, row-major, `channels` per pixel.
    F32(Vec<f32>),
}

impl Pixels {
    /// Number of stored values.
    pub fn len(&self) -> usize {
        match self {
            Pixels::U8(data) => data.len(),
            Pixels::F32(data) => data.len(),
        }
    }

    /// `true` when no value is stored.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The value at `index`, normalised to `[0, 1]` for 8-bit data.
    pub fn value(&self, index: usize) -> Option<f32> {
        match self {
            Pixels::U8(data) => data.get(index).map(|v| f32::from(*v) / 255.0),
            Pixels::F32(data) => data.get(index).copied(),
        }
    }
}

/// Errors produced by the texture module.
#[derive(Clone, Debug, PartialEq, thiserror::Error)]
pub enum TextureError {
    /// The pixel array does not match the declared dimensions.
    #[error(
        "texture data holds {found} values but {width}x{height}x{channels} \
         needs {expected}"
    )]
    DataLength {
        /// Declared width.
        width: u32,
        /// Declared height.
        height: u32,
        /// Declared channel count.
        channels: u8,
        /// Values required.
        expected: usize,
        /// Values found.
        found: usize,
    },
    /// A texture dimension is zero.
    #[error("texture dimensions must be non-zero, got {width}x{height}")]
    ZeroSize {
        /// Declared width.
        width: u32,
        /// Declared height.
        height: u32,
    },
    /// The channel count is outside `1..=4`.
    #[error("unsupported channel count {0} (1 to 4 channels are supported)")]
    UnsupportedChannels(u8),
    /// A float pixel is NaN or infinite.
    #[error("texture value {index} is not finite")]
    NonFiniteValue {
        /// Index into the pixel array.
        index: usize,
    },
    /// The container layer rejected the blob.
    #[error("texture container error: {0}")]
    Container(#[from] ContainerError),
    /// The container payload is structurally invalid.
    #[error("malformed texture container: {0}")]
    Malformed(String),
    /// The container names a tag this build does not know.
    #[error("unknown texture container tag {0}")]
    UnknownTag(u8),
    /// A procedural generator was asked for an impossible size.
    #[error("cannot generate a {width}x{height} texture")]
    InvalidSize {
        /// Requested width.
        width: u32,
        /// Requested height.
        height: u32,
    },
}

/// Renderer-agnostic texture data.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Texture {
    /// Human-readable name; may be empty.
    pub name: String,
    /// Width in texels.
    pub width: u32,
    /// Height in texels.
    pub height: u32,
    /// Channels per texel (`1..=4`).
    pub channels: u8,
    /// How the stored values are interpreted.
    pub color_space: ColorSpace,
    /// Pixel storage.
    pub pixels: Pixels,
    /// Filtering and wrapping.
    pub sampler: Sampler,
}

impl Texture {
    /// Build a texture, validating dimensions and data length.
    pub fn new(
        name: impl Into<String>,
        width: u32,
        height: u32,
        channels: u8,
        color_space: ColorSpace,
        pixels: Pixels,
    ) -> Result<Self, TextureError> {
        let texture = Self {
            name: name.into(),
            width,
            height,
            channels,
            color_space,
            pixels,
            sampler: Sampler::default(),
        };
        texture.validate()?;
        Ok(texture)
    }

    /// A one-texel texture holding `color` (linear-light).
    pub fn solid(name: impl Into<String>, color: Rgba) -> Self {
        let pixels = Pixels::F32(vec![color.r, color.g, color.b, color.a]);
        Self {
            name: name.into(),
            width: 1,
            height: 1,
            channels: 4,
            color_space: ColorSpace::Linear,
            pixels,
            sampler: Sampler::default(),
        }
    }

    /// A one-texel texture holding `color`, stored as sRGB-encoded bytes.
    pub fn solid_srgb(name: impl Into<String>, color: Rgb) -> Self {
        let encoded = color.to_srgb();
        let to_byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        Self {
            name: name.into(),
            width: 1,
            height: 1,
            channels: 4,
            color_space: ColorSpace::Srgb,
            pixels: Pixels::U8(vec![
                to_byte(encoded.r),
                to_byte(encoded.g),
                to_byte(encoded.b),
                255,
            ]),
            sampler: Sampler::default(),
        }
    }

    /// Number of texels.
    pub fn texel_count(&self) -> usize {
        self.width as usize * self.height as usize
    }

    /// Number of stored values.
    pub fn value_count(&self) -> usize {
        self.pixels.len()
    }

    /// `true` when the texture has no texels.
    pub fn is_empty(&self) -> bool {
        self.texel_count() == 0
    }

    /// Check dimensions, channel count, data length and finiteness.
    pub fn validate(&self) -> Result<(), TextureError> {
        if self.width == 0 || self.height == 0 {
            return Err(TextureError::ZeroSize {
                width: self.width,
                height: self.height,
            });
        }
        if !(1..=4).contains(&self.channels) {
            return Err(TextureError::UnsupportedChannels(self.channels));
        }
        let expected = self.texel_count() * usize::from(self.channels);
        let found = self.pixels.len();
        if expected != found {
            return Err(TextureError::DataLength {
                width: self.width,
                height: self.height,
                channels: self.channels,
                expected,
                found,
            });
        }
        if let Pixels::F32(data) = &self.pixels
            && let Some(index) = data.iter().position(|v| !v.is_finite())
        {
            return Err(TextureError::NonFiniteValue { index });
        }
        Ok(())
    }

    /// The texel at `(x, y)`, with missing channels filled in (`alpha = 1`).
    ///
    /// Returns `None` when the coordinates are outside the texture or a
    /// stored value is not finite.
    pub fn texel(&self, x: u32, y: u32) -> Option<Rgba> {
        if x >= self.width || y >= self.height {
            return None;
        }
        let base = (y as usize * self.width as usize + x as usize)
            * usize::from(self.channels);
        let mut out = [0.0f32; 4];
        out[3] = 1.0;
        for (channel, slot) in
            out.iter_mut().enumerate().take(usize::from(self.channels))
        {
            let value = self.pixels.value(base + channel)?;
            if !value.is_finite() {
                return None;
            }
            *slot = value;
        }
        Some(Rgba::new(out[0], out[1], out[2], out[3]))
    }

    fn wrapped_texel(&self, u: f32, v: f32) -> Option<Rgba> {
        let u = self.sampler.wrap_s.apply(u);
        let v = self.sampler.wrap_t.apply(v);
        let x = ((u * self.width as f32).floor() as i64)
            .clamp(0, i64::from(self.width) - 1);
        let y = ((v * self.height as f32).floor() as i64)
            .clamp(0, i64::from(self.height) - 1);
        self.texel(x as u32, y as u32)
    }

    /// Sample the texture at `uv` using its [`Sampler`].
    ///
    /// `v = 0` is the first stored row. Values are returned as stored (no
    /// colour-space conversion); use [`Texture::sample_color`] for linear
    /// light. Returns `None` for a degenerate texture or non-finite `uv`.
    pub fn sample(&self, uv: Vec2) -> Option<Rgba> {
        if !uv.is_finite() || self.is_empty() {
            return None;
        }
        match self.sampler.mag_filter {
            Filter::Nearest => self.wrapped_texel(uv.x, uv.y),
            Filter::Linear => {
                let x = uv.x * self.width as f32 - 0.5;
                let y = uv.y * self.height as f32 - 0.5;
                let (x0, y0) = (x.floor(), y.floor());
                let (fx, fy) = (x - x0, y - y0);
                let step_u = 1.0 / self.width as f32;
                let step_v = 1.0 / self.height as f32;
                let u0 = (x0 + 0.5) * step_u;
                let v0 = (y0 + 0.5) * step_v;
                let a = self.wrapped_texel(u0, v0)?;
                let b = self.wrapped_texel(u0 + step_u, v0)?;
                let c = self.wrapped_texel(u0, v0 + step_v)?;
                let d = self.wrapped_texel(u0 + step_u, v0 + step_v)?;
                let mix = |p: f32, q: f32, r: f32, s: f32| {
                    let top = p + (q - p) * fx;
                    let bottom = r + (s - r) * fx;
                    top + (bottom - top) * fy
                };
                Some(Rgba::new(
                    mix(a.r, b.r, c.r, d.r),
                    mix(a.g, b.g, c.g, d.g),
                    mix(a.b, b.b, c.b, d.b),
                    mix(a.a, b.a, c.a, d.a),
                ))
            }
        }
    }

    /// Sample the texture and convert to linear light.
    ///
    /// sRGB textures are decoded with the sRGB transfer function; `Linear`
    /// and `Data` textures are returned unchanged.
    pub fn sample_color(&self, uv: Vec2) -> Option<Rgba> {
        let texel = self.sample(uv)?;
        if self.color_space != ColorSpace::Srgb {
            return Some(texel);
        }
        Some(Rgba::new(
            montrs_math::color::srgb_to_linear(texel.r),
            montrs_math::color::srgb_to_linear(texel.g),
            montrs_math::color::srgb_to_linear(texel.b),
            texel.a,
        ))
    }

    /// Build a box-filtered mip chain, largest level first.
    ///
    /// The chain excludes the base level and stops at `1x1`. The result is
    /// deterministic and allocates one texture per level.
    pub fn generate_mips(&self) -> Vec<Texture> {
        let mut out = Vec::new();
        let mut current = self.clone();
        while current.width > 1 || current.height > 1 {
            let width = (current.width / 2).max(1);
            let height = (current.height / 2).max(1);
            let mut accumulated =
                vec![0.0f32; width as usize * height as usize * 4];
            let mut counts = vec![0.0f32; width as usize * height as usize];
            for y in 0..current.height {
                for x in 0..current.width {
                    let Some(texel) = current.texel(x, y) else {
                        continue;
                    };
                    let dx = (x / 2).min(width - 1) as usize;
                    let dy = (y / 2).min(height - 1) as usize;
                    let index = dy * width as usize + dx;
                    accumulated[index * 4] += texel.r;
                    accumulated[index * 4 + 1] += texel.g;
                    accumulated[index * 4 + 2] += texel.b;
                    accumulated[index * 4 + 3] += texel.a;
                    counts[index] += 1.0;
                }
            }
            let mut values =
                Vec::with_capacity(width as usize * height as usize * 4);
            for (index, count) in counts.iter().enumerate() {
                let divisor = if *count > 0.0 { *count } else { 1.0 };
                for channel in 0..4 {
                    values.push(accumulated[index * 4 + channel] / divisor);
                }
            }
            let pixels = match self.pixels {
                Pixels::U8(_) => Pixels::U8(
                    values
                        .iter()
                        .map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8)
                        .collect(),
                ),
                Pixels::F32(_) => Pixels::F32(values),
            };
            current = Texture {
                name: format!("{}:mip{}", self.name, out.len() + 1),
                width,
                height,
                channels: 4,
                color_space: self.color_space,
                pixels,
                sampler: self.sampler,
            };
            out.push(current.clone());
        }
        out
    }
}

/// Hook for procedural texture generation.
///
/// Implementors produce a [`Texture`] of the requested size. The built-in
/// generators are collected in [`ProceduralTexture`]; a renderer may add its
/// own implementation without changing this crate.
pub trait TextureGenerator {
    /// Generate a `width` x `height` texture.
    fn generate(
        &self,
        width: u32,
        height: u32,
    ) -> Result<Texture, TextureError>;
}

/// Built-in procedural textures.
///
/// Every generator takes linear-light colours and produces a four-channel
/// `f32` texture in [`ColorSpace::Linear`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum ProceduralTexture {
    /// A single colour everywhere.
    Solid(Rgba),
    /// A checkerboard of two colours.
    Checker {
        /// Cells per edge.
        cells: u32,
        /// First cell colour.
        a: Rgba,
        /// Second cell colour.
        b: Rgba,
    },
    /// A linear gradient along a direction.
    Gradient {
        /// Gradient direction in UV space.
        direction: Vec2,
        /// Colour at the start.
        start: Rgb,
        /// Colour at the end.
        end: Rgb,
    },
    /// Seeded fractal noise in `[0, 1]`, greyscale.
    Noise {
        /// Deterministic seed.
        seed: u32,
        /// Base frequency in cycles per texture.
        frequency: f64,
        /// Number of octaves.
        octaves: u32,
    },
}

impl TextureGenerator for ProceduralTexture {
    fn generate(
        &self,
        width: u32,
        height: u32,
    ) -> Result<Texture, TextureError> {
        if width == 0 || height == 0 || width > 16_384 || height > 16_384 {
            return Err(TextureError::InvalidSize { width, height });
        }
        let mut values =
            Vec::with_capacity(width as usize * height as usize * 4);
        let mut push = |rgba: Rgba| {
            values.extend_from_slice(&[rgba.r, rgba.g, rgba.b, rgba.a])
        };
        for y in 0..height {
            for x in 0..width {
                let u = (f64::from(x) + 0.5) / f64::from(width);
                let v = (f64::from(y) + 0.5) / f64::from(height);
                match self {
                    ProceduralTexture::Solid(color) => push(*color),
                    ProceduralTexture::Checker { cells, a, b } => {
                        let cells = (*cells).max(1);
                        let cu = (u * f64::from(cells)).floor() as u32;
                        let cv = (v * f64::from(cells)).floor() as u32;
                        push(if (cu + cv).is_multiple_of(2) { *a } else { *b });
                    }
                    ProceduralTexture::Gradient {
                        direction,
                        start,
                        end,
                    } => {
                        let dx = f64::from(direction.x);
                        let dy = f64::from(direction.y);
                        let len = (dx * dx + dy * dy).sqrt();
                        let t = if len > 0.0 {
                            (((u - 0.5) * dx + (v - 0.5) * dy) / len + 0.5)
                                .clamp(0.0, 1.0)
                                as f32
                        } else {
                            0.0
                        };
                        push(Rgba::new(
                            start.r + (end.r - start.r) * t,
                            start.g + (end.g - start.g) * t,
                            start.b + (end.b - start.b) * t,
                            1.0,
                        ));
                    }
                    ProceduralTexture::Noise {
                        seed,
                        frequency,
                        octaves,
                    } => {
                        let value = montrs_math::noise::fbm2(
                            u * frequency,
                            v * frequency,
                            *seed,
                            *octaves,
                            2.0,
                            0.5,
                        );
                        let grey = (value * 0.5 + 0.5).clamp(0.0, 1.0) as f32;
                        push(Rgba::new(grey, grey, grey, 1.0));
                    }
                }
            }
        }
        Texture::new(
            "procedural",
            width,
            height,
            4,
            ColorSpace::Linear,
            Pixels::F32(values),
        )
    }
}

/// Magic bytes of a `.mrstex` blob.
pub const TEXTURE_CONTAINER_MAGIC: [u8; 8] = *b"MRSTEX\0\0";

/// Version written by [`encode_texture`].
pub const TEXTURE_CONTAINER_VERSION: u16 = 1;

/// Parsed header of a `.mrstex` blob.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextureContainerHeader {
    /// Format version.
    pub version: u16,
    /// Compression applied to the payload.
    pub compression: Compression,
    /// Stored payload length in bytes.
    pub payload_len: u32,
    /// CRC-32 of the stored payload.
    pub checksum: u32,
}

impl From<ContainerHeader> for TextureContainerHeader {
    fn from(header: ContainerHeader) -> Self {
        Self {
            version: header.version,
            compression: header.compression,
            payload_len: header.payload_len,
            checksum: header.checksum,
        }
    }
}

/// Options for [`encode_texture`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextureContainerOptions {
    /// Compression applied to the payload.
    pub compression: Compression,
}

impl Default for TextureContainerOptions {
    fn default() -> Self {
        Self {
            compression: Compression::PackBits,
        }
    }
}

const SECTION_INFO: [u8; 4] = *b"INFO";
const SECTION_DATA: [u8; 4] = *b"DATA";

/// Encode a texture into a `.mrstex` blob.
pub fn encode_texture(
    texture: &Texture,
    options: &TextureContainerOptions,
) -> Result<Vec<u8>, TextureError> {
    texture.validate()?;
    let mut info = ByteWriter::new();
    info.string(&texture.name);
    info.u32(texture.width);
    info.u32(texture.height);
    info.u8(texture.channels);
    info.u8(texture.color_space.tag());
    info.u8(match texture.pixels {
        Pixels::U8(_) => 0,
        Pixels::F32(_) => 1,
    });
    info.u8(texture.sampler.min_filter.tag());
    info.u8(texture.sampler.mag_filter.tag());
    info.u8(texture.sampler.mip_filter.tag());
    info.u8(texture.sampler.wrap_s.tag());
    info.u8(texture.sampler.wrap_t.tag());
    info.u8(texture.sampler.anisotropy);

    let mut data = ByteWriter::new();
    match &texture.pixels {
        Pixels::U8(values) => data.bytes(values),
        Pixels::F32(values) => {
            for value in values {
                data.f32(*value);
            }
        }
    }

    let mut payload = ByteWriter::new();
    codec::write_section(&mut payload, &SECTION_INFO, info.as_slice());
    codec::write_section(&mut payload, &SECTION_DATA, data.as_slice());

    Ok(codec::seal_container(
        &TEXTURE_CONTAINER_MAGIC,
        TEXTURE_CONTAINER_VERSION,
        options.compression,
        payload.as_slice(),
    )?)
}

/// Parse only the header of a `.mrstex` blob.
pub fn read_texture_header(
    bytes: &[u8],
) -> Result<TextureContainerHeader, TextureError> {
    Ok(codec::read_container_header(bytes, &TEXTURE_CONTAINER_MAGIC)?.into())
}

/// Decode a `.mrstex` blob written by [`encode_texture`].
pub fn decode_texture(bytes: &[u8]) -> Result<Texture, TextureError> {
    let (_, payload) = codec::open_container(
        bytes,
        &TEXTURE_CONTAINER_MAGIC,
        TEXTURE_CONTAINER_VERSION,
    )?;
    let sections = codec::read_sections(&payload)?;
    let info = sections.get(&SECTION_INFO).ok_or_else(|| {
        TextureError::Malformed("missing INFO section".into())
    })?;
    let data = sections.get(&SECTION_DATA).ok_or_else(|| {
        TextureError::Malformed("missing DATA section".into())
    })?;

    let mut reader = ByteReader::new(info);
    let name = reader.string()?;
    let width = reader.u32()?;
    let height = reader.u32()?;
    let channels = reader.u8()?;
    let color_space = ColorSpace::from_tag(reader.u8()?)
        .ok_or(TextureError::UnknownTag(0))?;
    let pixel_tag = reader.u8()?;
    let min_filter =
        Filter::from_tag(reader.u8()?).ok_or(TextureError::UnknownTag(1))?;
    let mag_filter =
        Filter::from_tag(reader.u8()?).ok_or(TextureError::UnknownTag(2))?;
    let mip_filter =
        MipFilter::from_tag(reader.u8()?).ok_or(TextureError::UnknownTag(3))?;
    let wrap_s =
        Wrap::from_tag(reader.u8()?).ok_or(TextureError::UnknownTag(4))?;
    let wrap_t =
        Wrap::from_tag(reader.u8()?).ok_or(TextureError::UnknownTag(5))?;
    let anisotropy = reader.u8()?;

    let pixels = match pixel_tag {
        0 => Pixels::U8(data.clone()),
        1 => {
            let mut reader = ByteReader::new(data);
            let count = data.len() / 4;
            let mut values = Vec::with_capacity(count);
            for _ in 0..count {
                values.push(reader.f32()?);
            }
            Pixels::F32(values)
        }
        other => return Err(TextureError::UnknownTag(other)),
    };

    let texture = Texture {
        name,
        width,
        height,
        channels,
        color_space,
        pixels,
        sampler: Sampler {
            min_filter,
            mag_filter,
            mip_filter,
            wrap_s,
            wrap_t,
            anisotropy,
        },
    };
    texture.validate()?;
    Ok(texture)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn quad() -> Texture {
        Texture::new(
            "quad",
            2,
            2,
            4,
            ColorSpace::Linear,
            Pixels::F32(vec![
                0.0, 0.0, 0.0, 1.0, //
                1.0, 0.0, 0.0, 1.0, //
                0.0, 1.0, 0.0, 1.0, //
                1.0, 1.0, 0.0, 1.0, //
            ]),
        )
        .unwrap()
    }

    #[test]
    fn validation_rejects_bad_textures() {
        assert!(matches!(
            Texture::new("x", 0, 4, 4, ColorSpace::Linear, Pixels::F32(vec![])),
            Err(TextureError::ZeroSize { .. })
        ));
        assert!(matches!(
            Texture::new(
                "x",
                1,
                1,
                5,
                ColorSpace::Linear,
                Pixels::F32(vec![0.0; 5])
            ),
            Err(TextureError::UnsupportedChannels(5))
        ));
        assert!(matches!(
            Texture::new(
                "x",
                2,
                2,
                4,
                ColorSpace::Linear,
                Pixels::F32(vec![0.0; 4])
            ),
            Err(TextureError::DataLength {
                expected: 16,
                found: 4,
                ..
            })
        ));
        assert!(matches!(
            Texture::new(
                "x",
                1,
                1,
                1,
                ColorSpace::Linear,
                Pixels::F32(vec![f32::NAN])
            ),
            Err(TextureError::NonFiniteValue { index: 0 })
        ));
    }

    #[test]
    fn texel_reads_padded_channels() {
        let texture =
            Texture::new("g", 1, 1, 1, ColorSpace::Data, Pixels::U8(vec![128]))
                .unwrap();
        let texel = texture.texel(0, 0).unwrap();
        assert!((texel.r - 128.0 / 255.0).abs() < 1e-6);
        assert_eq!(texel.a, 1.0);
        assert!(texture.texel(1, 0).is_none());
    }

    #[test]
    fn nearest_and_linear_sampling_agree_on_texel_centres() {
        let mut texture = quad();
        texture.sampler = Sampler::nearest_clamped();
        let centre = texture.sample(Vec2::new(0.25, 0.25)).unwrap();
        assert_eq!(centre, Rgba::new(0.0, 0.0, 0.0, 1.0));
        texture.sampler.mag_filter = Filter::Linear;
        let centre = texture.sample(Vec2::new(0.25, 0.25)).unwrap();
        assert!((centre.r - 0.0).abs() < 1e-6);
        assert!((centre.g - 0.0).abs() < 1e-6);
        let middle = texture.sample(Vec2::new(0.5, 0.5)).unwrap();
        assert!((middle.r - 0.5).abs() < 1e-6);
        assert!((middle.g - 0.5).abs() < 1e-6);
    }

    #[test]
    fn wrapping_modes_behave() {
        assert_eq!(Wrap::Repeat.apply(1.25), 0.25);
        assert_eq!(Wrap::Repeat.apply(-0.25), 0.75);
        assert_eq!(Wrap::ClampToEdge.apply(1.5), 1.0);
        assert_eq!(Wrap::MirroredRepeat.apply(1.25), 0.75);
        assert_eq!(Wrap::MirroredRepeat.apply(0.25), 0.25);
        assert_eq!(Wrap::Repeat.apply(f32::NAN), 0.0);
    }

    #[test]
    fn srgb_sampling_decodes_to_linear() {
        let texture = Texture::solid_srgb("white", Rgb::new(0.5, 0.5, 0.5));
        let raw = texture.sample(Vec2::new(0.5, 0.5)).unwrap();
        let linear = texture.sample_color(Vec2::new(0.5, 0.5)).unwrap();
        assert!(raw.r > linear.r);
        assert!(linear.r > 0.0);
        let data = Texture::solid("x", Rgba::new(0.5, 0.5, 0.5, 1.0));
        assert_eq!(
            data.sample_color(Vec2::new(0.5, 0.5)).unwrap(),
            data.sample(Vec2::new(0.5, 0.5)).unwrap()
        );
    }

    #[test]
    fn mip_chain_averages_down_to_one_texel() {
        let texture = quad();
        let mips = texture.generate_mips();
        assert_eq!(mips.len(), 1);
        assert_eq!((mips[0].width, mips[0].height), (1, 1));
        let texel = mips[0].texel(0, 0).unwrap();
        assert!((texel.r - 0.5).abs() < 1e-6);
        assert!((texel.g - 0.5).abs() < 1e-6);
        let single = Texture::solid("s", Rgba::new(1.0, 1.0, 1.0, 1.0));
        assert!(single.generate_mips().is_empty());
    }

    #[test]
    fn container_roundtrips_both_pixel_kinds() {
        let float = quad();
        let bytes = encode_texture(&float, &TextureContainerOptions::default())
            .unwrap();
        assert_eq!(decode_texture(&bytes).unwrap(), float);
        let header = read_texture_header(&bytes).unwrap();
        assert_eq!(header.version, TEXTURE_CONTAINER_VERSION);

        let mut bytes_texture = float.clone();
        bytes_texture.pixels = Pixels::U8(vec![7u8; 16]);
        bytes_texture.color_space = ColorSpace::Data;
        let plain = encode_texture(
            &bytes_texture,
            &TextureContainerOptions {
                compression: Compression::None,
            },
        )
        .unwrap();
        assert_eq!(decode_texture(&plain).unwrap(), bytes_texture);
    }

    #[test]
    fn container_rejects_foreign_and_corrupt_blobs() {
        assert!(matches!(
            decode_texture(b"not a texture at all"),
            Err(TextureError::Container(ContainerError::BadMagic))
        ));
        let bytes =
            encode_texture(&quad(), &TextureContainerOptions::default())
                .unwrap();
        let mut corrupt = bytes.clone();
        let last = corrupt.len() - 1;
        corrupt[last] ^= 0xFF;
        assert!(matches!(
            decode_texture(&corrupt),
            Err(TextureError::Container(
                ContainerError::ChecksumMismatch { .. }
            ))
        ));
    }

    #[test]
    fn procedural_generators_are_deterministic() {
        let generator = ProceduralTexture::Checker {
            cells: 2,
            a: Rgba::new(1.0, 1.0, 1.0, 1.0),
            b: Rgba::new(0.0, 0.0, 0.0, 1.0),
        };
        let first = generator.generate(4, 4).unwrap();
        let second = generator.generate(4, 4).unwrap();
        assert_eq!(first, second);
        assert_eq!(first.texel(0, 0).unwrap().r, 1.0);
        assert_eq!(first.texel(3, 0).unwrap().r, 0.0);
        assert!(matches!(
            generator.generate(0, 4),
            Err(TextureError::InvalidSize { .. })
        ));

        let noise = ProceduralTexture::Noise {
            seed: 3,
            frequency: 4.0,
            octaves: 3,
        };
        let a = noise.generate(8, 8).unwrap();
        let b = noise.generate(8, 8).unwrap();
        assert_eq!(a, b);
        for y in 0..8 {
            for x in 0..8 {
                let v = a.texel(x, y).unwrap().r;
                assert!((0.0..=1.0).contains(&v));
            }
        }
    }
}
