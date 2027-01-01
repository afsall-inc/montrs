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

//! Material data: OpenPBR-style parameters, 23 mask slots, texture bindings
//! and alpha modes.
//!
//! A [`Material`] is *data only*. It describes how a surface responds to
//! light (base, specular, transmission, subsurface, coat, sheen, fuzz, hair,
//! emission) plus the [`MaskBinding`]s and [`TextureBinding`]s that modulate
//! those parameters. `montrs-3d` compiles a material into GPU state; nothing
//! here touches a GPU.
//!
//! # Masks
//!
//! Every scalar parameter has a matching [`MaskSlot`]; a mask multiplies or
//! overrides the parameter through a texture channel. Slots are stored in a
//! `BTreeMap`, so iteration is deterministic.

pub mod library;

use crate::{pattern::PatternDescriptor, texture::TextureId};
pub use library::MaterialLibrary;
use montrs_math::{Rgb, Vec2, Vec3};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Identifier of a material inside a [`crate::scene::Scene`].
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
pub struct MaterialId(pub u32);

/// Number of mask slots a material can bind.
pub const MASK_SLOT_COUNT: usize = 23;

/// A scalar material parameter that a texture channel can modulate.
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
pub enum MaskSlot {
    /// Base colour weight.
    BaseColor,
    /// Metalness.
    BaseMetalness,
    /// Roughness of the base layer.
    BaseRoughness,
    /// Roughness of the diffuse lobe.
    BaseDiffuseRoughness,
    /// Weight of the dielectric specular lobe.
    SpecularWeight,
    /// Roughness of the specular lobe.
    SpecularRoughness,
    /// Index of refraction of the specular lobe.
    SpecularIor,
    /// Tint of the specular lobe.
    SpecularTint,
    /// Anisotropy strength.
    Anisotropy,
    /// Transmission weight.
    TransmissionWeight,
    /// Subsurface weight.
    SubsurfaceWeight,
    /// Subsurface radius (mean free path).
    SubsurfaceRadius,
    /// Coat weight.
    CoatWeight,
    /// Coat roughness.
    CoatRoughness,
    /// Coat tint.
    CoatTint,
    /// Sheen weight.
    SheenWeight,
    /// Sheen roughness.
    SheenRoughness,
    /// Sheen tint.
    SheenTint,
    /// Fuzz weight.
    FuzzWeight,
    /// Thin-film thickness.
    ThinFilmThickness,
    /// Emission weight.
    EmissionWeight,
    /// Height / displacement.
    Height,
    /// Opacity.
    Alpha,
}

impl MaskSlot {
    /// Every slot in declaration order.
    pub const ALL: [MaskSlot; MASK_SLOT_COUNT] = [
        MaskSlot::BaseColor,
        MaskSlot::BaseMetalness,
        MaskSlot::BaseRoughness,
        MaskSlot::BaseDiffuseRoughness,
        MaskSlot::SpecularWeight,
        MaskSlot::SpecularRoughness,
        MaskSlot::SpecularIor,
        MaskSlot::SpecularTint,
        MaskSlot::Anisotropy,
        MaskSlot::TransmissionWeight,
        MaskSlot::SubsurfaceWeight,
        MaskSlot::SubsurfaceRadius,
        MaskSlot::CoatWeight,
        MaskSlot::CoatRoughness,
        MaskSlot::CoatTint,
        MaskSlot::SheenWeight,
        MaskSlot::SheenRoughness,
        MaskSlot::SheenTint,
        MaskSlot::FuzzWeight,
        MaskSlot::ThinFilmThickness,
        MaskSlot::EmissionWeight,
        MaskSlot::Height,
        MaskSlot::Alpha,
    ];

    /// Dense index of the slot (`0..MASK_SLOT_COUNT`).
    pub fn index(self) -> usize {
        MaskSlot::ALL
            .iter()
            .position(|slot| *slot == self)
            .unwrap_or(0)
    }

    /// Slot from a dense index; `None` when out of range.
    pub fn from_index(index: usize) -> Option<Self> {
        MaskSlot::ALL.get(index).copied()
    }

    /// Stable snake_case name of the slot.
    pub fn name(self) -> &'static str {
        match self {
            MaskSlot::BaseColor => "base_color",
            MaskSlot::BaseMetalness => "base_metalness",
            MaskSlot::BaseRoughness => "base_roughness",
            MaskSlot::BaseDiffuseRoughness => "base_diffuse_roughness",
            MaskSlot::SpecularWeight => "specular_weight",
            MaskSlot::SpecularRoughness => "specular_roughness",
            MaskSlot::SpecularIor => "specular_ior",
            MaskSlot::SpecularTint => "specular_tint",
            MaskSlot::Anisotropy => "anisotropy",
            MaskSlot::TransmissionWeight => "transmission_weight",
            MaskSlot::SubsurfaceWeight => "subsurface_weight",
            MaskSlot::SubsurfaceRadius => "subsurface_radius",
            MaskSlot::CoatWeight => "coat_weight",
            MaskSlot::CoatRoughness => "coat_roughness",
            MaskSlot::CoatTint => "coat_tint",
            MaskSlot::SheenWeight => "sheen_weight",
            MaskSlot::SheenRoughness => "sheen_roughness",
            MaskSlot::SheenTint => "sheen_tint",
            MaskSlot::FuzzWeight => "fuzz_weight",
            MaskSlot::ThinFilmThickness => "thin_film_thickness",
            MaskSlot::EmissionWeight => "emission_weight",
            MaskSlot::Height => "height",
            MaskSlot::Alpha => "alpha",
        }
    }
}

/// A multi-channel texture role a material can bind.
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
pub enum TextureSlot {
    /// Base colour.
    BaseColor,
    /// Tangent-space normal map.
    Normal,
    /// Coat normal map.
    CoatNormal,
    /// Ambient occlusion.
    Occlusion,
    /// Emissive colour.
    Emissive,
    /// Displacement / height map.
    Displacement,
}

/// Channel of a texture a binding reads.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize,
)]
pub enum ColorChannel {
    /// Red (or the single channel of a greyscale texture).
    #[default]
    Red,
    /// Green.
    Green,
    /// Blue.
    Blue,
    /// Alpha.
    Alpha,
}

/// How the alpha of a material is used.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum AlphaMode {
    /// Alpha is ignored.
    #[default]
    Opaque,
    /// Fragments below the cutoff are discarded.
    Mask,
    /// Alpha blends the fragment.
    Blend,
}

/// Affine transform applied to the UVs of a texture binding.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct TextureTransform {
    /// UV offset.
    pub offset: Vec2,
    /// Rotation in radians.
    pub rotation: f32,
    /// UV scale.
    pub scale: Vec2,
}

impl Default for TextureTransform {
    fn default() -> Self {
        Self {
            offset: Vec2::new(0.0, 0.0),
            rotation: 0.0,
            scale: Vec2::new(1.0, 1.0),
        }
    }
}

impl TextureTransform {
    /// Apply the transform to a UV coordinate.
    pub fn apply(&self, uv: Vec2) -> Vec2 {
        let scaled = uv * self.scale;
        let rotated = scaled.rotated(self.rotation);
        rotated + self.offset
    }
}

/// A texture bound to a [`TextureSlot`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TextureBinding {
    /// The bound texture.
    pub texture: TextureId,
    /// UV set index (`0` or `1`).
    pub uv_set: u8,
    /// Optional UV transform.
    pub transform: Option<TextureTransform>,
    /// Strength of the effect (`1.0` for most slots, normal scale for
    /// normal maps).
    pub strength: f32,
}

impl TextureBinding {
    /// A binding with no transform and unit strength.
    pub fn new(texture: TextureId) -> Self {
        Self {
            texture,
            uv_set: 0,
            transform: None,
            strength: 1.0,
        }
    }
}

/// A texture channel bound to a [`MaskSlot`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MaskBinding {
    /// The bound texture.
    pub texture: TextureId,
    /// Channel read from the texture.
    pub channel: ColorChannel,
    /// UV set index (`0` or `1`).
    pub uv_set: u8,
    /// Multiplier applied to the sampled value.
    pub scale: f32,
    /// Offset added after scaling.
    pub bias: f32,
    /// Whether the sampled value is inverted (`1 - value`).
    pub invert: bool,
}

impl MaskBinding {
    /// A binding reading the red channel with no remapping.
    pub fn new(texture: TextureId) -> Self {
        Self {
            texture,
            channel: ColorChannel::Red,
            uv_set: 0,
            scale: 1.0,
            bias: 0.0,
            invert: false,
        }
    }

    /// Map a sampled texel value to the masked parameter value.
    pub fn apply(&self, sampled: f32) -> f32 {
        if !sampled.is_finite() {
            return 0.0;
        }
        let value = sampled * self.scale + self.bias;
        if self.invert { 1.0 - value } else { value }
    }
}

/// Hair pigment, described by its melanin content.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct HairPigment {
    /// Melanin concentration in `[0, 1]` (`0` is white hair).
    pub melanin: f32,
    /// Pheomelanin share in `[0, 1]` (`0` is eumelanin, `1` is red).
    pub melanin_redness: f32,
}

impl Default for HairPigment {
    fn default() -> Self {
        Self {
            melanin: 0.5,
            melanin_redness: 0.3,
        }
    }
}

impl HairPigment {
    /// Per-channel absorption coefficient of the pigment.
    ///
    /// This is a deliberately simple phenomenological model (blue is
    /// absorbed most, redness shifts absorption towards red), not a measured
    /// melanin spectrum. It is documented so a renderer can replace it.
    pub fn absorption(&self) -> Rgb {
        let melanin = self.melanin.clamp(0.0, 1.0);
        let redness = self.melanin_redness.clamp(0.0, 1.0);
        Rgb::new(
            melanin * (0.20 + 0.30 * redness),
            melanin * (0.35 + 0.10 * redness),
            melanin * (0.55 - 0.20 * redness),
        )
    }
}

/// Woven-fabric parameters.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct WeaveParams {
    /// Threads per unit length along the warp direction.
    pub warp_threads: f32,
    /// Threads per unit length along the weft direction.
    pub weft_threads: f32,
    /// Roughness of a single thread.
    pub thread_roughness: f32,
    /// How much the threads crimp over each other, in `[0, 1]`.
    pub crimp: f32,
}

impl Default for WeaveParams {
    fn default() -> Self {
        Self {
            warp_threads: 32.0,
            weft_threads: 32.0,
            thread_roughness: 0.6,
            crimp: 0.3,
        }
    }
}

/// Surface weathering layered over the base material.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Weathering {
    /// Amount of settled dirt.
    pub dirt: f32,
    /// Density of scratches.
    pub scratches: f32,
    /// Wear applied to convex edges.
    pub edge_wear: f32,
    /// Amount of rust / oxide.
    pub rust: f32,
    /// Deterministic seed for the weathering pattern.
    pub seed: u32,
}

impl Default for Weathering {
    fn default() -> Self {
        Self {
            dirt: 0.1,
            scratches: 0.0,
            edge_wear: 0.0,
            rust: 0.0,
            seed: 0,
        }
    }
}

/// Parallax occlusion mapping parameters.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct ParallaxOcclusion {
    /// Height scale in object-space units.
    pub height_scale: f32,
    /// Ray-march steps (`1..=256`).
    pub steps: u32,
    /// Depth bias applied before marching.
    pub bias: f32,
    /// Reference plane height in `[0, 1]`.
    pub reference_plane: f32,
}

impl Default for ParallaxOcclusion {
    fn default() -> Self {
        Self {
            height_scale: 0.05,
            steps: 16,
            bias: 0.01,
            reference_plane: 0.5,
        }
    }
}

/// Errors produced by the material module.
#[derive(Clone, Debug, PartialEq, thiserror::Error)]
pub enum MaterialError {
    /// A parameter is outside its documented range.
    #[error(
        "material parameter `{parameter}` must be within [{min}, {max}], got \
         {value}"
    )]
    OutOfRange {
        /// Parameter name.
        parameter: &'static str,
        /// Inclusive minimum.
        min: f32,
        /// Inclusive maximum.
        max: f32,
        /// Offending value.
        value: f32,
    },
    /// A parameter is NaN or infinite.
    #[error("material parameter `{parameter}` must be finite, got {value}")]
    NonFinite {
        /// Parameter name.
        parameter: &'static str,
        /// Offending value.
        value: f32,
    },
    /// A binding refers to a UV set that does not exist.
    #[error("binding uses uv set {0}, but only sets 0 and 1 exist")]
    InvalidUvSet(u8),
    /// Two materials in a library share a name.
    #[error("material name `{0}` is already used")]
    DuplicateName(String),
    /// The id does not refer to a material in the library.
    #[error("material {0:?} does not exist")]
    UnknownMaterial(MaterialId),
    /// The library ran out of identifiers.
    #[error("material identifier space is exhausted")]
    IdSpaceExhausted,
    /// The pattern attached to the material is invalid.
    #[error("material pattern is invalid: {0}")]
    Pattern(#[from] crate::pattern::PatternError),
}

fn check(
    parameter: &'static str,
    value: f32,
    min: f32,
    max: f32,
) -> Result<(), MaterialError> {
    if !value.is_finite() {
        return Err(MaterialError::NonFinite { parameter, value });
    }
    if value < min || value > max {
        return Err(MaterialError::OutOfRange {
            parameter,
            min,
            max,
            value,
        });
    }
    Ok(())
}

fn check_color(
    parameter: &'static str,
    color: Rgb,
) -> Result<(), MaterialError> {
    for value in [color.r, color.g, color.b] {
        if !value.is_finite() {
            return Err(MaterialError::NonFinite { parameter, value });
        }
    }
    Ok(())
}

fn check_vec3(
    parameter: &'static str,
    value: Vec3,
) -> Result<(), MaterialError> {
    for component in [value.x, value.y, value.z] {
        if !component.is_finite() {
            return Err(MaterialError::NonFinite {
                parameter,
                value: component,
            });
        }
    }
    Ok(())
}

/// OpenPBR-style material description.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Material {
    /// Human-readable name; may be empty.
    pub name: String,

    /// Base colour (linear light).
    pub base_color: Rgb,
    /// Metalness in `[0, 1]`.
    pub base_metalness: f32,
    /// Base roughness in `[0, 1]`.
    pub base_roughness: f32,
    /// Diffuse (Oren-Nayar) roughness in `[0, 1]`.
    pub base_diffuse_roughness: f32,

    /// Dielectric specular weight in `[0, 1]`.
    pub specular_weight: f32,
    /// Index of refraction (`>= 1`).
    pub specular_ior: f32,
    /// Specular roughness in `[0, 1]`.
    pub specular_roughness: f32,
    /// Specular tint.
    pub specular_tint: Rgb,
    /// Anisotropy in `[0, 1]`.
    pub specular_anisotropy: f32,
    /// Anisotropy direction in radians.
    pub specular_rotation: f32,

    /// Transmission weight in `[0, 1]`.
    pub transmission_weight: f32,
    /// Transmission colour.
    pub transmission_color: Rgb,
    /// Optical dispersion in `[0, 1]` (`0` disables it).
    pub transmission_dispersion: f32,
    /// Whether the surface is a thin wall (no refraction offset).
    pub thin_walled: bool,

    /// Subsurface weight in `[0, 1]`.
    pub subsurface_weight: f32,
    /// Per-channel mean free path.
    pub subsurface_radius: Vec3,
    /// Subsurface phase anisotropy in `[-1, 1]`.
    pub subsurface_anisotropy: f32,

    /// Coat weight in `[0, 1]`.
    pub coat_weight: f32,
    /// Coat roughness in `[0, 1]`.
    pub coat_roughness: f32,
    /// Coat index of refraction (`>= 1`).
    pub coat_ior: f32,
    /// Coat tint.
    pub coat_tint: Rgb,

    /// Sheen weight in `[0, 1]`.
    pub sheen_weight: f32,
    /// Sheen roughness in `[0, 1]`.
    pub sheen_roughness: f32,
    /// Sheen tint.
    pub sheen_tint: Rgb,

    /// Fuzz weight in `[0, 1]`.
    pub fuzz_weight: f32,
    /// Fuzz roughness in `[0, 1]`.
    pub fuzz_roughness: f32,
    /// Fuzz tint.
    pub fuzz_tint: Rgb,

    /// Thin-film thickness in nanometres (`0` disables it).
    pub thin_film_thickness: f32,
    /// Thin-film index of refraction (`>= 1`).
    pub thin_film_ior: f32,

    /// Hair pigment, when the material describes hair.
    pub hair_pigment: Option<HairPigment>,
    /// Woven-fabric parameters, when the material describes cloth.
    pub weave: Option<WeaveParams>,
    /// Surface wetness in `[0, 1]`.
    pub wetness: f32,
    /// Weathering layered over the base material.
    pub weathering: Option<Weathering>,
    /// Parallax occlusion mapping.
    pub parallax: Option<ParallaxOcclusion>,

    /// Emissive colour (linear light).
    pub emission_color: Rgb,
    /// Emission strength multiplier (`>= 0`).
    pub emission_strength: f32,
    /// Blackbody temperature in kelvin; overrides `emission_color` when set.
    pub emission_blackbody_kelvin: Option<f32>,

    /// How alpha is used.
    pub alpha_mode: AlphaMode,
    /// Cutoff used by [`AlphaMode::Mask`].
    pub alpha_cutoff: f32,
    /// Whether back faces are shaded.
    pub double_sided: bool,

    /// Mask bindings, keyed by slot.
    pub masks: BTreeMap<MaskSlot, MaskBinding>,
    /// Multi-channel texture bindings, keyed by slot.
    pub textures: BTreeMap<TextureSlot, TextureBinding>,
    /// Procedural pattern layered over the base material.
    pub pattern: Option<PatternDescriptor>,
}

impl Default for Material {
    fn default() -> Self {
        Self {
            name: String::new(),
            base_color: Rgb::new(0.8, 0.8, 0.8),
            base_metalness: 0.0,
            base_roughness: 0.5,
            base_diffuse_roughness: 0.0,
            specular_weight: 1.0,
            specular_ior: 1.5,
            specular_roughness: 0.5,
            specular_tint: Rgb::WHITE,
            specular_anisotropy: 0.0,
            specular_rotation: 0.0,
            transmission_weight: 0.0,
            transmission_color: Rgb::WHITE,
            transmission_dispersion: 0.0,
            thin_walled: false,
            subsurface_weight: 0.0,
            subsurface_radius: Vec3::new(1.0, 1.0, 1.0),
            subsurface_anisotropy: 0.0,
            coat_weight: 0.0,
            coat_roughness: 0.1,
            coat_ior: 1.5,
            coat_tint: Rgb::WHITE,
            sheen_weight: 0.0,
            sheen_roughness: 0.5,
            sheen_tint: Rgb::WHITE,
            fuzz_weight: 0.0,
            fuzz_roughness: 0.5,
            fuzz_tint: Rgb::WHITE,
            thin_film_thickness: 0.0,
            thin_film_ior: 1.33,
            hair_pigment: None,
            weave: None,
            wetness: 0.0,
            weathering: None,
            parallax: None,
            emission_color: Rgb::BLACK,
            emission_strength: 0.0,
            emission_blackbody_kelvin: None,
            alpha_mode: AlphaMode::Opaque,
            alpha_cutoff: 0.5,
            double_sided: false,
            masks: BTreeMap::new(),
            textures: BTreeMap::new(),
            pattern: None,
        }
    }
}

impl Material {
    /// A neutral dielectric material with the given name.
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            ..Self::default()
        }
    }

    /// A material with the given base colour.
    pub fn with_base_color(name: impl Into<String>, color: Rgb) -> Self {
        Self {
            name: name.into(),
            base_color: color,
            ..Self::default()
        }
    }

    /// A fully metallic material.
    pub fn metal(name: impl Into<String>, color: Rgb, roughness: f32) -> Self {
        Self {
            name: name.into(),
            base_color: color,
            base_metalness: 1.0,
            base_roughness: roughness,
            specular_roughness: roughness,
            ..Self::default()
        }
    }

    /// The mask bound to `slot`, if any.
    pub fn mask(&self, slot: MaskSlot) -> Option<&MaskBinding> {
        self.masks.get(&slot)
    }

    /// Bind a mask to `slot`, replacing any previous binding.
    pub fn set_mask(&mut self, slot: MaskSlot, binding: MaskBinding) {
        self.masks.insert(slot, binding);
    }

    /// The texture bound to `slot`, if any.
    pub fn texture(&self, slot: TextureSlot) -> Option<&TextureBinding> {
        self.textures.get(&slot)
    }

    /// Bind a texture to `slot`, replacing any previous binding.
    pub fn set_texture(&mut self, slot: TextureSlot, binding: TextureBinding) {
        self.textures.insert(slot, binding);
    }

    /// Every texture id this material references, in deterministic order.
    pub fn referenced_textures(&self) -> Vec<TextureId> {
        let mut out: Vec<TextureId> = self
            .textures
            .values()
            .map(|binding| binding.texture)
            .chain(self.masks.values().map(|binding| binding.texture))
            .collect();
        out.sort_unstable();
        out.dedup();
        out
    }

    /// `true` when the material transmits light.
    pub fn is_transmissive(&self) -> bool {
        self.transmission_weight > 0.0
    }

    /// `true` when the material emits light.
    pub fn is_emissive(&self) -> bool {
        self.emission_strength > 0.0
            && (self.emission_color != Rgb::BLACK
                || self.emission_blackbody_kelvin.is_some())
    }

    /// `true` when the material needs alpha blending or alpha testing.
    pub fn needs_alpha(&self) -> bool {
        !matches!(self.alpha_mode, AlphaMode::Opaque)
    }

    /// Check every parameter, binding and the attached pattern.
    pub fn validate(&self) -> Result<(), MaterialError> {
        check_color("base_color", self.base_color)?;
        check("base_metalness", self.base_metalness, 0.0, 1.0)?;
        check("base_roughness", self.base_roughness, 0.0, 1.0)?;
        check(
            "base_diffuse_roughness",
            self.base_diffuse_roughness,
            0.0,
            1.0,
        )?;
        check("specular_weight", self.specular_weight, 0.0, 1.0)?;
        check("specular_ior", self.specular_ior, 1.0, 8.0)?;
        check("specular_roughness", self.specular_roughness, 0.0, 1.0)?;
        check_color("specular_tint", self.specular_tint)?;
        check("specular_anisotropy", self.specular_anisotropy, 0.0, 1.0)?;
        if !self.specular_rotation.is_finite() {
            return Err(MaterialError::NonFinite {
                parameter: "specular_rotation",
                value: self.specular_rotation,
            });
        }
        check("transmission_weight", self.transmission_weight, 0.0, 1.0)?;
        check_color("transmission_color", self.transmission_color)?;
        check(
            "transmission_dispersion",
            self.transmission_dispersion,
            0.0,
            1.0,
        )?;
        check("subsurface_weight", self.subsurface_weight, 0.0, 1.0)?;
        check_vec3("subsurface_radius", self.subsurface_radius)?;
        if let Some(negative) = [
            self.subsurface_radius.x,
            self.subsurface_radius.y,
            self.subsurface_radius.z,
        ]
        .into_iter()
        .find(|value| *value < 0.0)
        {
            return Err(MaterialError::OutOfRange {
                parameter: "subsurface_radius",
                min: 0.0,
                max: f32::MAX,
                value: negative,
            });
        }
        check(
            "subsurface_anisotropy",
            self.subsurface_anisotropy,
            -1.0,
            1.0,
        )?;
        check("coat_weight", self.coat_weight, 0.0, 1.0)?;
        check("coat_roughness", self.coat_roughness, 0.0, 1.0)?;
        check("coat_ior", self.coat_ior, 1.0, 8.0)?;
        check_color("coat_tint", self.coat_tint)?;
        check("sheen_weight", self.sheen_weight, 0.0, 1.0)?;
        check("sheen_roughness", self.sheen_roughness, 0.0, 1.0)?;
        check_color("sheen_tint", self.sheen_tint)?;
        check("fuzz_weight", self.fuzz_weight, 0.0, 1.0)?;
        check("fuzz_roughness", self.fuzz_roughness, 0.0, 1.0)?;
        check_color("fuzz_tint", self.fuzz_tint)?;
        check(
            "thin_film_thickness",
            self.thin_film_thickness,
            0.0,
            10_000.0,
        )?;
        check("thin_film_ior", self.thin_film_ior, 1.0, 8.0)?;
        check("wetness", self.wetness, 0.0, 1.0)?;
        check_color("emission_color", self.emission_color)?;
        check("emission_strength", self.emission_strength, 0.0, f32::MAX)?;
        if let Some(kelvin) = self.emission_blackbody_kelvin {
            check("emission_blackbody_kelvin", kelvin, 0.0, 100_000.0)?;
        }
        check("alpha_cutoff", self.alpha_cutoff, 0.0, 1.0)?;
        if let Some(pigment) = &self.hair_pigment {
            check("hair_pigment.melanin", pigment.melanin, 0.0, 1.0)?;
            check(
                "hair_pigment.melanin_redness",
                pigment.melanin_redness,
                0.0,
                1.0,
            )?;
        }
        if let Some(weave) = &self.weave {
            check("weave.warp_threads", weave.warp_threads, 0.0, 100_000.0)?;
            check("weave.weft_threads", weave.weft_threads, 0.0, 100_000.0)?;
            check("weave.thread_roughness", weave.thread_roughness, 0.0, 1.0)?;
            check("weave.crimp", weave.crimp, 0.0, 1.0)?;
        }
        if let Some(weathering) = &self.weathering {
            check("weathering.dirt", weathering.dirt, 0.0, 1.0)?;
            check("weathering.scratches", weathering.scratches, 0.0, 1.0)?;
            check("weathering.edge_wear", weathering.edge_wear, 0.0, 1.0)?;
            check("weathering.rust", weathering.rust, 0.0, 1.0)?;
        }
        if let Some(parallax) = &self.parallax {
            if !parallax.height_scale.is_finite() {
                return Err(MaterialError::NonFinite {
                    parameter: "parallax.height_scale",
                    value: parallax.height_scale,
                });
            }
            if !parallax.bias.is_finite() {
                return Err(MaterialError::NonFinite {
                    parameter: "parallax.bias",
                    value: parallax.bias,
                });
            }
            check(
                "parallax.reference_plane",
                parallax.reference_plane,
                0.0,
                1.0,
            )?;
            if parallax.steps == 0 || parallax.steps > 256 {
                return Err(MaterialError::OutOfRange {
                    parameter: "parallax.steps",
                    min: 1.0,
                    max: 256.0,
                    value: parallax.steps as f32,
                });
            }
        }
        for binding in self.masks.values() {
            if binding.uv_set > 1 {
                return Err(MaterialError::InvalidUvSet(binding.uv_set));
            }
            if !binding.scale.is_finite() {
                return Err(MaterialError::NonFinite {
                    parameter: "mask.scale",
                    value: binding.scale,
                });
            }
            if !binding.bias.is_finite() {
                return Err(MaterialError::NonFinite {
                    parameter: "mask.bias",
                    value: binding.bias,
                });
            }
        }
        for binding in self.textures.values() {
            if binding.uv_set > 1 {
                return Err(MaterialError::InvalidUvSet(binding.uv_set));
            }
            if !binding.strength.is_finite() {
                return Err(MaterialError::NonFinite {
                    parameter: "texture.strength",
                    value: binding.strength,
                });
            }
            if let Some(transform) = &binding.transform
                && (!transform.offset.is_finite()
                    || !transform.scale.is_finite()
                    || !transform.rotation.is_finite())
            {
                return Err(MaterialError::NonFinite {
                    parameter: "texture.transform",
                    value: f32::NAN,
                });
            }
        }
        if let Some(pattern) = &self.pattern {
            pattern.validate()?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pattern::{PatternKind, WoodParams};

    #[test]
    fn defaults_validate() {
        Material::default().validate().unwrap();
        Material::new("steel")
            .validate()
            .expect("named default validates");
        Material::metal("gold", Rgb::new(1.0, 0.77, 0.34), 0.2)
            .validate()
            .unwrap();
    }

    #[test]
    fn mask_slots_are_dense_and_unique() {
        assert_eq!(MaskSlot::ALL.len(), MASK_SLOT_COUNT);
        for (index, slot) in MaskSlot::ALL.iter().enumerate() {
            assert_eq!(slot.index(), index);
            assert_eq!(MaskSlot::from_index(index), Some(*slot));
            assert!(!slot.name().is_empty());
        }
        assert_eq!(MaskSlot::from_index(MASK_SLOT_COUNT), None);
    }

    #[test]
    fn mask_binding_remaps_sampled_values() {
        let mut binding = MaskBinding::new(TextureId(1));
        assert_eq!(binding.apply(0.5), 0.5);
        binding.scale = 2.0;
        binding.bias = 0.1;
        assert!((binding.apply(0.5) - 1.1).abs() < 1e-6);
        binding.invert = true;
        assert!((binding.apply(0.5) + 0.1).abs() < 1e-6);
        assert_eq!(binding.apply(f32::NAN), 0.0);
    }

    #[test]
    fn texture_transform_applies_scale_rotation_offset() {
        let transform = TextureTransform {
            offset: Vec2::new(1.0, 0.0),
            rotation: 0.0,
            scale: Vec2::new(2.0, 2.0),
        };
        let uv = transform.apply(Vec2::new(0.5, 0.5));
        assert_eq!(uv, Vec2::new(2.0, 1.0));
        let rotated = TextureTransform {
            rotation: std::f32::consts::FRAC_PI_2,
            ..TextureTransform::default()
        };
        let uv = rotated.apply(Vec2::new(1.0, 0.0));
        assert!((uv.x).abs() < 1e-6);
        assert!((uv.y - 1.0).abs() < 1e-6);
    }

    #[test]
    fn validation_reports_out_of_range_parameters() {
        let material = Material {
            base_roughness: 1.5,
            ..Material::default()
        };
        assert!(matches!(
            material.validate(),
            Err(MaterialError::OutOfRange {
                parameter: "base_roughness",
                ..
            })
        ));
        let material = Material {
            specular_ior: 0.5,
            ..Material::default()
        };
        assert!(material.validate().is_err());
        let material = Material {
            emission_strength: -1.0,
            ..Material::default()
        };
        assert!(material.validate().is_err());
        let material = Material {
            base_color: Rgb::new(f32::NAN, 0.0, 0.0),
            ..Material::default()
        };
        assert!(matches!(
            material.validate(),
            Err(MaterialError::NonFinite {
                parameter: "base_color",
                ..
            })
        ));
    }

    #[test]
    fn binding_and_pattern_problems_are_reported() {
        let mut material = Material::default();
        material.set_mask(
            MaskSlot::BaseRoughness,
            MaskBinding {
                uv_set: 4,
                ..MaskBinding::new(TextureId(0))
            },
        );
        assert_eq!(material.validate(), Err(MaterialError::InvalidUvSet(4)));

        let mut material = Material::default();
        material.set_texture(
            TextureSlot::Normal,
            TextureBinding {
                uv_set: 2,
                ..TextureBinding::new(TextureId(0))
            },
        );
        assert!(material.validate().is_err());

        let material = Material {
            pattern: Some(PatternDescriptor::new(PatternKind::Wood(
                WoodParams {
                    ring_count: -1.0,
                    ..WoodParams::default()
                },
            ))),
            ..Material::default()
        };
        assert!(matches!(
            material.validate(),
            Err(MaterialError::Pattern(_))
        ));
    }

    #[test]
    fn referenced_textures_are_sorted_and_deduplicated() {
        let mut material = Material::default();
        material.set_texture(
            TextureSlot::BaseColor,
            TextureBinding::new(TextureId(3)),
        );
        material.set_mask(MaskSlot::Alpha, MaskBinding::new(TextureId(1)));
        material.set_mask(MaskSlot::Height, MaskBinding::new(TextureId(3)));
        assert_eq!(
            material.referenced_textures(),
            vec![TextureId(1), TextureId(3)]
        );
    }

    #[test]
    fn classification_helpers() {
        let mut material = Material::default();
        assert!(!material.is_transmissive());
        assert!(!material.is_emissive());
        assert!(!material.needs_alpha());
        material.transmission_weight = 1.0;
        material.emission_color = Rgb::WHITE;
        material.emission_strength = 2.0;
        material.alpha_mode = AlphaMode::Blend;
        assert!(material.is_transmissive());
        assert!(material.is_emissive());
        assert!(material.needs_alpha());
    }

    #[test]
    fn hair_absorption_is_monotonic_in_melanin() {
        let pale = HairPigment {
            melanin: 0.1,
            melanin_redness: 0.0,
        };
        let dark = HairPigment {
            melanin: 0.9,
            melanin_redness: 0.0,
        };
        let pale_absorption = pale.absorption();
        let dark_absorption = dark.absorption();
        assert!(dark_absorption.r > pale_absorption.r);
        assert!(pale_absorption.b > pale_absorption.r);
    }

    #[test]
    fn materials_roundtrip_through_serde() {
        let mut material =
            Material::metal("copper", Rgb::new(0.9, 0.5, 0.3), 0.3);
        material
            .set_mask(MaskSlot::BaseRoughness, MaskBinding::new(TextureId(2)));
        material.parallax = Some(ParallaxOcclusion::default());
        material.weathering = Some(Weathering::default());
        material.weave = Some(WeaveParams::default());
        let json = serde_json::to_string(&material).unwrap();
        let back: Material = serde_json::from_str(&json).unwrap();
        assert_eq!(back, material);
    }
}
