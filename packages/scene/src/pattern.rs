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

//! Procedural pattern descriptors shared by materials and shaders.
//!
//! A [`PatternDescriptor`] is *data only*: it names a procedural pattern, its
//! parameters, a seed and a tiling scale. This crate never evaluates a
//! pattern (there is no shader here); the renderer in `montrs-3d` turns a
//! descriptor into GPU code.
//!
//! Every pattern kind has a documented default parameter set, so
//! `PatternKind::default_for(...)` and [`PatternDescriptor::new`] always yield
//! a usable descriptor.

use montrs_math::{Rgb, Vec2};
use serde::{Deserialize, Serialize};

/// Number of pattern kinds this crate describes.
pub const PATTERN_KIND_COUNT: usize = 17;

/// Errors produced by pattern descriptors.
#[derive(Clone, Debug, PartialEq, thiserror::Error)]
pub enum PatternError {
    /// A parameter is outside its documented range.
    #[error(
        "pattern `{kind}` parameter `{parameter}` must be within [{min}, \
         {max}], got {value}"
    )]
    OutOfRange {
        /// Pattern kind name.
        kind: &'static str,
        /// Parameter name.
        parameter: &'static str,
        /// Allowed minimum (inclusive).
        min: f32,
        /// Allowed maximum (inclusive).
        max: f32,
        /// Offending value.
        value: f32,
    },
    /// A parameter is NaN or infinite.
    #[error(
        "pattern `{kind}` parameter `{parameter}` must be finite, got {value}"
    )]
    NonFinite {
        /// Pattern kind name.
        kind: &'static str,
        /// Parameter name.
        parameter: &'static str,
        /// Offending value.
        value: f32,
    },
    /// The descriptor scale is not a positive finite number.
    #[error("pattern scale must be positive and finite, got {0}")]
    InvalidScale(f32),
    /// The descriptor strength is outside `[0, 1]`.
    #[error("pattern strength must be within [0, 1], got {0}")]
    InvalidStrength(f32),
}

fn check(
    kind: &'static str,
    parameter: &'static str,
    value: f32,
    min: f32,
    max: f32,
) -> Result<(), PatternError> {
    if !value.is_finite() {
        return Err(PatternError::NonFinite {
            kind,
            parameter,
            value,
        });
    }
    if value < min || value > max {
        return Err(PatternError::OutOfRange {
            kind,
            parameter,
            min,
            max,
            value,
        });
    }
    Ok(())
}

fn check_color(
    kind: &'static str,
    parameter: &'static str,
    color: Rgb,
) -> Result<(), PatternError> {
    for value in [color.r, color.g, color.b] {
        if !value.is_finite() {
            return Err(PatternError::NonFinite {
                kind,
                parameter,
                value,
            });
        }
    }
    Ok(())
}

macro_rules! pattern_params {
    (
        $(#[$meta:meta])*
        $name:ident { $( $(#[$fmeta:meta])* $field:ident : $ty:ty = $default:expr ),* $(,)? }
    ) => {
        $(#[$meta])*
        #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
        pub struct $name {
            $( $(#[$fmeta])* pub $field : $ty, )*
        }

        impl Default for $name {
            fn default() -> Self {
                Self { $( $field: $default, )* }
            }
        }
    };
}

pattern_params! {
    /// Uniform colour with no spatial variation.
    PlainParams {
        /// Surface colour. Default: mid grey.
        color: Rgb = Rgb::new(0.5, 0.5, 0.5),
        /// Roughness applied to the surface. Default: `0.5`.
        roughness: f32 = 0.5,
    }
}

pattern_params! {
    /// Growth-ring wood with fibre streaks.
    WoodParams {
        /// Number of growth rings across the pattern domain. Default: `4.0`.
        ring_count: f32 = 4.0,
        /// How sharply a ring transitions from light to dark. Default: `0.5`.
        ring_sharpness: f32 = 0.5,
        /// Strength of the fine fibre streaks. Default: `0.25`.
        fiber_strength: f32 = 0.25,
        /// Domain warp applied before ringing. Default: `0.15`.
        warp: f32 = 0.15,
        /// Early-wood colour. Default: light tan.
        light: Rgb = Rgb::new(0.76, 0.60, 0.42),
        /// Late-wood colour. Default: dark brown.
        dark: Rgb = Rgb::new(0.36, 0.24, 0.15),
    }
}

pattern_params! {
    /// Blotchy stains layered over the base material.
    StainsParams {
        /// Number of blotches in the domain. Default: `8`.
        blotch_count: u32 = 8,
        /// Blotch radius relative to the domain. Default: `0.35`.
        blotch_radius: f32 = 0.35,
        /// How much darker the blotch rim is. Default: `0.4`.
        edge_darkening: f32 = 0.4,
        /// Overall stain strength. Default: `0.6`.
        strength: f32 = 0.6,
    }
}

pattern_params! {
    /// Wax coating with streaks and drips.
    WaxParams {
        /// Thickness of the wax coat. Default: `0.6`.
        coat_thickness: f32 = 0.6,
        /// Strength of brush streaks. Default: `0.2`.
        streak_strength: f32 = 0.2,
        /// Number of drips in the domain. Default: `5`.
        drip_count: u32 = 5,
        /// Gloss of the cured wax. Default: `0.7`.
        gloss: f32 = 0.7,
    }
}

pattern_params! {
    /// Metal with worn edges, scratches and patina.
    WornMetalParams {
        /// Overall wear amount. Default: `0.35`.
        wear: f32 = 0.35,
        /// Density of fine scratches. Default: `0.4`.
        scratch_density: f32 = 0.4,
        /// Extra wear applied to convex edges. Default: `0.5`.
        edge_wear: f32 = 0.5,
        /// Amount of surface patina (oxide). Default: `0.2`.
        patina: f32 = 0.2,
    }
}

pattern_params! {
    /// A stylised eye: sclera, iris and pupil.
    EyeParams {
        /// Iris radius relative to the domain. Default: `0.45`.
        iris_radius: f32 = 0.45,
        /// Pupil radius relative to the domain. Default: `0.18`.
        pupil_radius: f32 = 0.18,
        /// Width of the dark limbal ring. Default: `0.1`.
        limbus: f32 = 0.1,
        /// Sclera colour. Default: off-white.
        sclera: Rgb = Rgb::new(0.92, 0.90, 0.88),
        /// Iris colour. Default: blue-grey.
        iris: Rgb = Rgb::new(0.25, 0.42, 0.60),
    }
}

pattern_params! {
    /// Two-colour gradient along a direction.
    GradientParams {
        /// Gradient direction in UV space. Default: `+Y`.
        direction: Vec2 = Vec2::new(0.0, 1.0),
        /// Colour at the start of the gradient. Default: black.
        start: Rgb = Rgb::BLACK,
        /// Colour at the end of the gradient. Default: white.
        end: Rgb = Rgb::WHITE,
        /// Shaping exponent (`1.0` is linear). Default: `1.0`.
        exponent: f32 = 1.0,
        /// Whether the gradient radiates from the domain centre. Default:
        /// `false`.
        radial: bool = false,
    }
}

pattern_params! {
    /// Two-colour checkerboard.
    ChecksParams {
        /// Cells per domain edge. Default: `8`.
        cells: u32 = 8,
        /// First cell colour. Default: white.
        color_a: Rgb = Rgb::WHITE,
        /// Second cell colour. Default: black.
        color_b: Rgb = Rgb::BLACK,
        /// Softness of the cell edge (`0.0` is a hard step). Default: `0.0`.
        soft_edge: f32 = 0.0,
    }
}

pattern_params! {
    /// Flame tongues with a hot core and cooler tips.
    FlameParams {
        /// Number of flame tongues. Default: `6`.
        tongues: u32 = 6,
        /// Height of the flames relative to the domain. Default: `0.8`.
        height: f32 = 0.8,
        /// Turbulence of the flame edges. Default: `0.5`.
        turbulence: f32 = 0.5,
        /// Colour of the flame core. Default: yellow-white.
        core: Rgb = Rgb::new(1.0, 0.92, 0.55),
        /// Colour of the flame tip. Default: orange-red.
        tip: Rgb = Rgb::new(0.90, 0.25, 0.05),
    }
}

pattern_params! {
    /// Per-vertex pattern driven by an existing vertex attribute.
    VerticesParams {
        /// Which vertex attribute drives the pattern. Default:
        /// [`VertexAttribute::Color`].
        attribute: VertexAttribute = VertexAttribute::Color,
        /// Frequency applied to the attribute. Default: `1.0`.
        frequency: f32 = 1.0,
        /// Colour used at the low end. Default: black.
        color_a: Rgb = Rgb::BLACK,
        /// Colour used at the high end. Default: white.
        color_b: Rgb = Rgb::WHITE,
    }
}

pattern_params! {
    /// Overlapping scales (fish, reptile, roof tiles).
    ScalesParams {
        /// Rows of scales. Default: `12`.
        rows: u32 = 12,
        /// Columns of scales. Default: `12`.
        columns: u32 = 12,
        /// How much a scale overlaps the row below. Default: `0.3`.
        overlap: f32 = 0.3,
        /// Random offset applied per scale. Default: `0.15`.
        jitter: f32 = 0.15,
        /// Scale base colour. Default: green.
        color_a: Rgb = Rgb::new(0.20, 0.45, 0.25),
        /// Scale rim colour. Default: dark green.
        color_b: Rgb = Rgb::new(0.05, 0.15, 0.08),
    }
}

pattern_params! {
    /// Scales with an eye-like ocellus in the middle of each scale.
    EyeScalesParams {
        /// Rows of scales. Default: `10`.
        rows: u32 = 10,
        /// Columns of scales. Default: `10`.
        columns: u32 = 10,
        /// Radius of the ocellus relative to a scale. Default: `0.2`.
        eye_radius: f32 = 0.2,
        /// Relative size of the dark pupil. Default: `0.35`.
        pupil: f32 = 0.35,
        /// Scale colour. Default: teal.
        scale: Rgb = Rgb::new(0.10, 0.35, 0.38),
        /// Ocellus colour. Default: amber.
        eye: Rgb = Rgb::new(0.85, 0.60, 0.15),
    }
}

pattern_params! {
    /// Cracked ground with moss in the cracks.
    GroundParams {
        /// Size of the stone cells. Default: `0.4`.
        stone_scale: f32 = 0.4,
        /// Width of the cracks. Default: `0.05`.
        crack_width: f32 = 0.05,
        /// Amount of moss in the cracks. Default: `0.2`.
        moss: f32 = 0.2,
        /// Stone colour. Default: grey.
        base: Rgb = Rgb::new(0.42, 0.40, 0.37),
        /// Moss colour. Default: green.
        moss_color: Rgb = Rgb::new(0.18, 0.32, 0.12),
    }
}

pattern_params! {
    /// Iris fibres with a collarette and crypts.
    IrisParams {
        /// Number of radial fibres. Default: `64`.
        fiber_count: u32 = 64,
        /// Radius of the collarette ring. Default: `0.35`.
        collarette: f32 = 0.35,
        /// Depth of the crypts. Default: `0.3`.
        crypt_depth: f32 = 0.3,
        /// Colour near the pupil. Default: amber.
        inner: Rgb = Rgb::new(0.55, 0.36, 0.12),
        /// Colour at the limbus. Default: blue.
        outer: Rgb = Rgb::new(0.16, 0.34, 0.52),
    }
}

pattern_params! {
    /// A fly: segmented body, wings and bristles.
    FlyParams {
        /// Body length relative to the domain. Default: `0.5`.
        body_length: f32 = 0.5,
        /// Wing span relative to the domain. Default: `0.6`.
        wing_span: f32 = 0.6,
        /// Density of the bristles. Default: `0.5`.
        bristle_density: f32 = 0.5,
        /// Body colour. Default: dark grey-green.
        body: Rgb = Rgb::new(0.12, 0.14, 0.12),
        /// Wing colour. Default: translucent pale blue.
        wing: Rgb = Rgb::new(0.70, 0.80, 0.90),
    }
}

pattern_params! {
    /// A compound fly eye built from hexagonal facets.
    FlyEyeParams {
        /// Number of facets across the domain. Default: `24`.
        ommatidia: u32 = 24,
        /// Relative size of a facet. Default: `0.8`.
        facet_size: f32 = 0.8,
        /// Iridescence of the facets. Default: `0.6`.
        iridescence: f32 = 0.6,
        /// Base colour. Default: red-brown.
        base: Rgb = Rgb::new(0.45, 0.10, 0.08),
    }
}

pattern_params! {
    /// Fine surface grain (micro detail on paper, skin or brushed finish).
    GrainParams {
        /// Average grain size relative to the domain. Default: `0.2`.
        grain_size: f32 = 0.2,
        /// Contrast of the grain. Default: `0.5`.
        contrast: f32 = 0.5,
        /// Amount of isolated speckle. Default: `0.1`.
        speckle: f32 = 0.1,
        /// Stretch of the grain along the U axis. Default: `0.0`.
        anisotropy: f32 = 0.0,
    }
}

/// Vertex attribute a [`VerticesParams`] pattern reads.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize,
)]
pub enum VertexAttribute {
    /// Vertex colour.
    #[default]
    Color,
    /// Vertex position in object space.
    Position,
    /// Vertex normal.
    Normal,
    /// First UV set.
    Uv,
}

/// Which procedural pattern a descriptor names, with its parameters.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum PatternKind {
    /// Uniform colour. See [`PlainParams`].
    Plain(PlainParams),
    /// Growth-ring wood. See [`WoodParams`].
    Wood(WoodParams),
    /// Blotchy stains. See [`StainsParams`].
    Stains(StainsParams),
    /// Wax coating. See [`WaxParams`].
    Wax(WaxParams),
    /// Worn metal. See [`WornMetalParams`].
    WornMetal(WornMetalParams),
    /// Stylised eye. See [`EyeParams`].
    Eye(EyeParams),
    /// Two-colour gradient. See [`GradientParams`].
    Gradient(GradientParams),
    /// Checkerboard. See [`ChecksParams`].
    Checks(ChecksParams),
    /// Flame tongues. See [`FlameParams`].
    Flame(FlameParams),
    /// Per-vertex attribute pattern. See [`VerticesParams`].
    Vertices(VerticesParams),
    /// Overlapping scales. See [`ScalesParams`].
    Scales(ScalesParams),
    /// Scales with ocelli. See [`EyeScalesParams`].
    EyeScales(EyeScalesParams),
    /// Cracked ground. See [`GroundParams`].
    Ground(GroundParams),
    /// Iris fibres. See [`IrisParams`].
    Iris(IrisParams),
    /// Fly body and wings. See [`FlyParams`].
    Fly(FlyParams),
    /// Compound fly eye. See [`FlyEyeParams`].
    FlyEye(FlyEyeParams),
    /// Fine surface grain. See [`GrainParams`].
    Grain(GrainParams),
}

impl PatternKind {
    /// Every kind with its default parameters, in declaration order.
    pub fn all() -> Vec<PatternKind> {
        vec![
            PatternKind::Plain(PlainParams::default()),
            PatternKind::Wood(WoodParams::default()),
            PatternKind::Stains(StainsParams::default()),
            PatternKind::Wax(WaxParams::default()),
            PatternKind::WornMetal(WornMetalParams::default()),
            PatternKind::Eye(EyeParams::default()),
            PatternKind::Gradient(GradientParams::default()),
            PatternKind::Checks(ChecksParams::default()),
            PatternKind::Flame(FlameParams::default()),
            PatternKind::Vertices(VerticesParams::default()),
            PatternKind::Scales(ScalesParams::default()),
            PatternKind::EyeScales(EyeScalesParams::default()),
            PatternKind::Ground(GroundParams::default()),
            PatternKind::Iris(IrisParams::default()),
            PatternKind::Fly(FlyParams::default()),
            PatternKind::FlyEye(FlyEyeParams::default()),
            PatternKind::Grain(GrainParams::default()),
        ]
    }

    /// Stable lowercase name of the kind.
    pub fn name(&self) -> &'static str {
        match self {
            PatternKind::Plain(_) => "plain",
            PatternKind::Wood(_) => "wood",
            PatternKind::Stains(_) => "stains",
            PatternKind::Wax(_) => "wax",
            PatternKind::WornMetal(_) => "worn-metal",
            PatternKind::Eye(_) => "eye",
            PatternKind::Gradient(_) => "gradient",
            PatternKind::Checks(_) => "checks",
            PatternKind::Flame(_) => "flame",
            PatternKind::Vertices(_) => "vertices",
            PatternKind::Scales(_) => "scales",
            PatternKind::EyeScales(_) => "eye-scales",
            PatternKind::Ground(_) => "ground",
            PatternKind::Iris(_) => "iris",
            PatternKind::Fly(_) => "fly",
            PatternKind::FlyEye(_) => "fly-eye",
            PatternKind::Grain(_) => "grain",
        }
    }

    /// Check that every parameter of the kind is finite and in range.
    pub fn validate(&self) -> Result<(), PatternError> {
        let kind = self.name();
        match self {
            PatternKind::Plain(p) => {
                check_color(kind, "color", p.color)?;
                check(kind, "roughness", p.roughness, 0.0, 1.0)
            }
            PatternKind::Wood(p) => {
                check(kind, "ring_count", p.ring_count, 0.0, 1024.0)?;
                check(kind, "ring_sharpness", p.ring_sharpness, 0.0, 1.0)?;
                check(kind, "fiber_strength", p.fiber_strength, 0.0, 1.0)?;
                check(kind, "warp", p.warp, 0.0, 1.0)?;
                check_color(kind, "light", p.light)?;
                check_color(kind, "dark", p.dark)
            }
            PatternKind::Stains(p) => {
                check(kind, "blotch_radius", p.blotch_radius, 0.0, 1.0)?;
                check(kind, "edge_darkening", p.edge_darkening, 0.0, 1.0)?;
                check(kind, "strength", p.strength, 0.0, 1.0)
            }
            PatternKind::Wax(p) => {
                check(kind, "coat_thickness", p.coat_thickness, 0.0, 1.0)?;
                check(kind, "streak_strength", p.streak_strength, 0.0, 1.0)?;
                check(kind, "gloss", p.gloss, 0.0, 1.0)
            }
            PatternKind::WornMetal(p) => {
                check(kind, "wear", p.wear, 0.0, 1.0)?;
                check(kind, "scratch_density", p.scratch_density, 0.0, 1.0)?;
                check(kind, "edge_wear", p.edge_wear, 0.0, 1.0)?;
                check(kind, "patina", p.patina, 0.0, 1.0)
            }
            PatternKind::Eye(p) => {
                check(kind, "iris_radius", p.iris_radius, 0.0, 1.0)?;
                check(kind, "pupil_radius", p.pupil_radius, 0.0, 1.0)?;
                check(kind, "limbus", p.limbus, 0.0, 1.0)?;
                if p.pupil_radius > p.iris_radius {
                    return Err(PatternError::OutOfRange {
                        kind,
                        parameter: "pupil_radius",
                        min: 0.0,
                        max: p.iris_radius,
                        value: p.pupil_radius,
                    });
                }
                check_color(kind, "sclera", p.sclera)?;
                check_color(kind, "iris", p.iris)
            }
            PatternKind::Gradient(p) => {
                if !p.direction.is_finite() || p.direction.length() == 0.0 {
                    return Err(PatternError::NonFinite {
                        kind,
                        parameter: "direction",
                        value: p.direction.length(),
                    });
                }
                check(kind, "exponent", p.exponent, 0.0, 16.0)?;
                check_color(kind, "start", p.start)?;
                check_color(kind, "end", p.end)
            }
            PatternKind::Checks(p) => {
                if p.cells == 0 {
                    return Err(PatternError::OutOfRange {
                        kind,
                        parameter: "cells",
                        min: 1.0,
                        max: 4096.0,
                        value: 0.0,
                    });
                }
                check(kind, "soft_edge", p.soft_edge, 0.0, 1.0)?;
                check_color(kind, "color_a", p.color_a)?;
                check_color(kind, "color_b", p.color_b)
            }
            PatternKind::Flame(p) => {
                check(kind, "height", p.height, 0.0, 1.0)?;
                check(kind, "turbulence", p.turbulence, 0.0, 1.0)?;
                check_color(kind, "core", p.core)?;
                check_color(kind, "tip", p.tip)
            }
            PatternKind::Vertices(p) => {
                check(kind, "frequency", p.frequency, 0.0, 1024.0)?;
                check_color(kind, "color_a", p.color_a)?;
                check_color(kind, "color_b", p.color_b)
            }
            PatternKind::Scales(p) => {
                check(kind, "overlap", p.overlap, 0.0, 1.0)?;
                check(kind, "jitter", p.jitter, 0.0, 1.0)?;
                check_color(kind, "color_a", p.color_a)?;
                check_color(kind, "color_b", p.color_b)
            }
            PatternKind::EyeScales(p) => {
                check(kind, "eye_radius", p.eye_radius, 0.0, 1.0)?;
                check(kind, "pupil", p.pupil, 0.0, 1.0)?;
                check_color(kind, "scale", p.scale)?;
                check_color(kind, "eye", p.eye)
            }
            PatternKind::Ground(p) => {
                check(kind, "stone_scale", p.stone_scale, 0.0, 1.0)?;
                check(kind, "crack_width", p.crack_width, 0.0, 1.0)?;
                check(kind, "moss", p.moss, 0.0, 1.0)?;
                check_color(kind, "base", p.base)?;
                check_color(kind, "moss_color", p.moss_color)
            }
            PatternKind::Iris(p) => {
                check(kind, "collarette", p.collarette, 0.0, 1.0)?;
                check(kind, "crypt_depth", p.crypt_depth, 0.0, 1.0)?;
                check_color(kind, "inner", p.inner)?;
                check_color(kind, "outer", p.outer)
            }
            PatternKind::Fly(p) => {
                check(kind, "body_length", p.body_length, 0.0, 1.0)?;
                check(kind, "wing_span", p.wing_span, 0.0, 1.0)?;
                check(kind, "bristle_density", p.bristle_density, 0.0, 1.0)?;
                check_color(kind, "body", p.body)?;
                check_color(kind, "wing", p.wing)
            }
            PatternKind::FlyEye(p) => {
                check(kind, "facet_size", p.facet_size, 0.0, 1.0)?;
                check(kind, "iridescence", p.iridescence, 0.0, 1.0)?;
                check_color(kind, "base", p.base)
            }
            PatternKind::Grain(p) => {
                check(kind, "grain_size", p.grain_size, 0.0, 1.0)?;
                check(kind, "contrast", p.contrast, 0.0, 1.0)?;
                check(kind, "speckle", p.speckle, 0.0, 1.0)?;
                check(kind, "anisotropy", p.anisotropy, -1.0, 1.0)
            }
        }
    }
}

/// A procedural pattern: which kind, its parameters, a seed and a tiling.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PatternDescriptor {
    /// The pattern kind and its parameters.
    pub kind: PatternKind,
    /// Deterministic seed for every random decision of the pattern.
    pub seed: u32,
    /// Tiling scale applied to the pattern domain (must be positive).
    pub scale: f32,
    /// How strongly the pattern blends over the base material (`[0, 1]`).
    pub strength: f32,
}

impl PatternDescriptor {
    /// A descriptor for `kind` with seed `0`, scale `1` and full strength.
    pub fn new(kind: PatternKind) -> Self {
        Self {
            kind,
            seed: 0,
            scale: 1.0,
            strength: 1.0,
        }
    }

    /// A plain single-colour pattern.
    pub fn plain(color: Rgb) -> Self {
        Self::new(PatternKind::Plain(PlainParams {
            color,
            ..PlainParams::default()
        }))
    }

    /// Replace the seed.
    pub fn with_seed(mut self, seed: u32) -> Self {
        self.seed = seed;
        self
    }

    /// Replace the tiling scale.
    pub fn with_scale(mut self, scale: f32) -> Self {
        self.scale = scale;
        self
    }

    /// Replace the blend strength.
    pub fn with_strength(mut self, strength: f32) -> Self {
        self.strength = strength;
        self
    }

    /// Stable lowercase name of the pattern kind.
    pub fn name(&self) -> &'static str {
        self.kind.name()
    }

    /// Check the descriptor and its parameters.
    pub fn validate(&self) -> Result<(), PatternError> {
        if !self.scale.is_finite() || self.scale <= 0.0 {
            return Err(PatternError::InvalidScale(self.scale));
        }
        if !self.strength.is_finite() || !(0.0..=1.0).contains(&self.strength) {
            return Err(PatternError::InvalidStrength(self.strength));
        }
        self.kind.validate()
    }
}

impl Default for PatternDescriptor {
    fn default() -> Self {
        Self::new(PatternKind::Plain(PlainParams::default()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_kind_has_a_valid_default() {
        let all = PatternKind::all();
        assert_eq!(all.len(), PATTERN_KIND_COUNT);
        for kind in &all {
            kind.validate().unwrap_or_else(|e| panic!("{e}"));
            assert!(!kind.name().is_empty());
        }
        let mut names: Vec<&str> = all.iter().map(PatternKind::name).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), PATTERN_KIND_COUNT, "names must be unique");
    }

    #[test]
    fn descriptor_defaults_validate() {
        let descriptor = PatternDescriptor::default();
        descriptor.validate().unwrap();
        assert_eq!(descriptor.name(), "plain");
        assert_eq!(descriptor.scale, 1.0);
        assert_eq!(descriptor.strength, 1.0);
    }

    #[test]
    fn builder_setters_apply() {
        let descriptor = PatternDescriptor::plain(Rgb::new(1.0, 0.0, 0.0))
            .with_seed(7)
            .with_scale(2.0)
            .with_strength(0.5);
        assert_eq!(descriptor.seed, 7);
        assert_eq!(descriptor.scale, 2.0);
        assert_eq!(descriptor.strength, 0.5);
        descriptor.validate().unwrap();
    }

    #[test]
    fn degenerate_descriptors_are_rejected() {
        let base = PatternDescriptor::default();
        assert_eq!(
            base.clone().with_scale(0.0).validate(),
            Err(PatternError::InvalidScale(0.0))
        );
        assert_eq!(
            base.clone().with_strength(1.5).validate(),
            Err(PatternError::InvalidStrength(1.5))
        );
        let bad = PatternDescriptor::new(PatternKind::Wood(WoodParams {
            ring_count: f32::NAN,
            ..WoodParams::default()
        }));
        assert!(matches!(
            bad.validate(),
            Err(PatternError::NonFinite {
                parameter: "ring_count",
                ..
            })
        ));
    }

    #[test]
    fn cross_parameter_rules_are_enforced() {
        let eye = PatternKind::Eye(EyeParams {
            iris_radius: 0.2,
            pupil_radius: 0.5,
            ..EyeParams::default()
        });
        assert!(matches!(
            eye.validate(),
            Err(PatternError::OutOfRange {
                parameter: "pupil_radius",
                ..
            })
        ));
        let gradient = PatternKind::Gradient(GradientParams {
            direction: Vec2::new(0.0, 0.0),
            ..GradientParams::default()
        });
        assert!(gradient.validate().is_err());
        let checks = PatternKind::Checks(ChecksParams {
            cells: 0,
            ..ChecksParams::default()
        });
        assert!(checks.validate().is_err());
    }

    #[test]
    fn descriptors_roundtrip_through_serde() {
        for kind in PatternKind::all() {
            let descriptor = PatternDescriptor::new(kind.clone()).with_seed(3);
            let json = serde_json::to_string(&descriptor).unwrap();
            let back: PatternDescriptor = serde_json::from_str(&json).unwrap();
            assert_eq!(back, descriptor);
        }
    }
}
