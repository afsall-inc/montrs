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

//! GPU-facing data layouts.
//!
//! Every struct here mirrors a WGSL struct in [`crate::shaders`] field for
//! field, using `vec4` slots so the Rust and WGSL layouts agree without
//! padding guesswork. All layouts are multiples of 16 bytes, which is what
//! WGSL requires for uniform and storage buffers.
//!
//! This module is always compiled — no feature flag — so the packing code is
//! covered by hermetic tests even when no GPU backend is built.

use crate::{
    bvh::{Bvh, Triangle},
    camera::Camera,
    scene::{FlattenedScene, Light, Material},
};
use montrs_math::{Rgb, Vec3};

/// Size in bytes of one packed material.
pub const MATERIAL_SIZE: usize = 160;
/// Size in bytes of one packed light.
pub const LIGHT_SIZE: usize = 96;
/// Size in bytes of one packed BVH node.
pub const NODE_SIZE: usize = 48;
/// Size in bytes of one packed triangle.
pub const TRIANGLE_SIZE: usize = 64;
/// Size in bytes of the packed camera.
pub const CAMERA_SIZE: usize = 64;
/// Size in bytes of the packed path-tracing parameters.
pub const PARAMS_SIZE: usize = 80;
/// Size in bytes of the raster uniform block.
pub const RASTER_UNIFORM_SIZE: usize = 112;
/// Size in bytes of one raster vertex.
pub const VERTEX_SIZE: usize = 28;

fn push_f32s(out: &mut Vec<u8>, values: &[f32; 4]) {
    for v in values {
        out.extend_from_slice(&v.to_le_bytes());
    }
}

fn push_u32s(out: &mut Vec<u8>, values: &[u32; 4]) {
    for v in values {
        out.extend_from_slice(&v.to_le_bytes());
    }
}

fn read_f32(bytes: &[u8], offset: usize) -> f32 {
    let mut buf = [0u8; 4];
    buf.copy_from_slice(&bytes[offset..offset + 4]);
    f32::from_le_bytes(buf)
}

fn read_u32(bytes: &[u8], offset: usize) -> u32 {
    let mut buf = [0u8; 4];
    buf.copy_from_slice(&bytes[offset..offset + 4]);
    u32::from_le_bytes(buf)
}

/// A packed material: ten `vec4` words, laid out in the same order as the
/// `GpuMaterial` struct in [`crate::shaders::COMMON_WGSL`].
///
/// | word | `x` | `y` | `z` | `w` |
/// |------|-----|-----|-----|-----|
/// | `base_color` | base r | base g | base b | roughness |
/// | `params` | metallic | transmission | ior | specular weight |
/// | `emission` | emit r | emit g | emit b | diffuse roughness |
/// | `specular` | tint r | tint g | tint b | anisotropy |
/// | `coat` | weight | roughness | coat ior | thin-film thickness (nm) |
/// | `coat_tint` | tint r | tint g | tint b | thin-film ior |
/// | `sheen` | weight | roughness | fuzz weight | fuzz roughness |
/// | `sheen_tint` | tint r | tint g | tint b | subsurface weight |
/// | `transmission` | colour r | colour g | colour b | dispersion |
/// | `flags` | thin-walled | subsurface radius r | g | b |
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GpuMaterial {
    /// Base colour and roughness.
    pub base_color: [f32; 4],
    /// Metallic, transmission, IOR and specular weight.
    pub params: [f32; 4],
    /// Emitted radiance and diffuse roughness.
    pub emission: [f32; 4],
    /// Specular tint and anisotropy.
    pub specular: [f32; 4],
    /// Coat weight, roughness, IOR and thin-film thickness.
    pub coat: [f32; 4],
    /// Coat tint and thin-film IOR.
    pub coat_tint: [f32; 4],
    /// Sheen weight, sheen roughness, fuzz weight and fuzz roughness.
    pub sheen: [f32; 4],
    /// Sheen tint and subsurface weight.
    pub sheen_tint: [f32; 4],
    /// Transmission colour and dispersion.
    pub transmission: [f32; 4],
    /// Thin-walled flag and subsurface radius.
    pub flags: [f32; 4],
}

impl GpuMaterial {
    /// Pack a scene material.
    pub fn from_material(material: &Material) -> Self {
        let m = material.sanitized();
        Self {
            base_color: [
                m.base_color.r,
                m.base_color.g,
                m.base_color.b,
                m.roughness,
            ],
            params: [m.metallic, m.transmission, m.ior, m.specular_weight],
            emission: [
                m.emission.r,
                m.emission.g,
                m.emission.b,
                m.diffuse_roughness,
            ],
            specular: [
                m.specular_tint.r,
                m.specular_tint.g,
                m.specular_tint.b,
                m.anisotropy,
            ],
            coat: [
                m.coat_weight,
                m.coat_roughness,
                m.coat_ior,
                m.thin_film_thickness,
            ],
            coat_tint: [
                m.coat_tint.r,
                m.coat_tint.g,
                m.coat_tint.b,
                m.thin_film_ior,
            ],
            sheen: [
                m.sheen_weight,
                m.sheen_roughness,
                m.fuzz_weight,
                m.fuzz_roughness,
            ],
            sheen_tint: [
                m.sheen_tint.r,
                m.sheen_tint.g,
                m.sheen_tint.b,
                m.subsurface_weight,
            ],
            transmission: [
                m.transmission_color.r,
                m.transmission_color.g,
                m.transmission_color.b,
                m.dispersion,
            ],
            flags: [
                if m.thin_walled { 1.0 } else { 0.0 },
                m.subsurface_radius.x,
                m.subsurface_radius.y,
                m.subsurface_radius.z,
            ],
        }
    }

    /// Roughness.
    pub fn roughness(&self) -> f32 {
        self.base_color[3]
    }

    /// Metalness.
    pub fn metallic(&self) -> f32 {
        self.params[0]
    }

    /// Transmission weight.
    pub fn transmission(&self) -> f32 {
        self.params[1]
    }

    /// Index of refraction.
    pub fn ior(&self) -> f32 {
        self.params[2]
    }

    /// Coat weight.
    pub fn coat_weight(&self) -> f32 {
        self.coat[0]
    }

    fn words(&self) -> [[f32; 4]; 10] {
        [
            self.base_color,
            self.params,
            self.emission,
            self.specular,
            self.coat,
            self.coat_tint,
            self.sheen,
            self.sheen_tint,
            self.transmission,
            self.flags,
        ]
    }

    /// Append the packed bytes.
    pub fn write(&self, out: &mut Vec<u8>) {
        for word in self.words() {
            push_f32s(out, &word);
        }
    }

    /// Parse packed bytes; `None` when the slice is too short.
    pub fn read(bytes: &[u8]) -> Option<Self> {
        if bytes.len() < MATERIAL_SIZE {
            return None;
        }
        let word = |index: usize| {
            let base = index * 16;
            [
                read_f32(bytes, base),
                read_f32(bytes, base + 4),
                read_f32(bytes, base + 8),
                read_f32(bytes, base + 12),
            ]
        };
        Some(Self {
            base_color: word(0),
            params: word(1),
            emission: word(2),
            specular: word(3),
            coat: word(4),
            coat_tint: word(5),
            sheen: word(6),
            sheen_tint: word(7),
            transmission: word(8),
            flags: word(9),
        })
    }
}

/// Light kinds understood by the shaders.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LightKind {
    /// Omnidirectional point light.
    Point = 0,
    /// Distant (directional) light.
    Distant = 1,
    /// Rectangular area light.
    Area = 2,
}

/// A packed light.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GpuLight {
    /// `x` is the [`LightKind`] discriminant.
    pub kind: [u32; 4],
    /// Position (point, area centre).
    pub position: [f32; 4],
    /// Radiance or intensity.
    pub radiance: [f32; 4],
    /// Direction for distant lights; `w` is the angular radius.
    pub direction: [f32; 4],
    /// First half-extent for area lights.
    pub u_axis: [f32; 4],
    /// Second half-extent for area lights.
    pub v_axis: [f32; 4],
}

impl GpuLight {
    /// Pack a scene light; `None` for lights the shaders cannot represent.
    pub fn from_light(light: &Light) -> Option<Self> {
        let zero = [0.0f32; 4];
        Some(match light {
            Light::Point {
                position,
                intensity,
            } => Self {
                kind: [LightKind::Point as u32, 0, 0, 0],
                position: [position.x, position.y, position.z, 0.0],
                radiance: [intensity.r, intensity.g, intensity.b, 0.0],
                direction: zero,
                u_axis: zero,
                v_axis: zero,
            },
            Light::Distant {
                direction,
                radiance,
                angular_radius,
            } => Self {
                kind: [LightKind::Distant as u32, 0, 0, 0],
                position: zero,
                radiance: [radiance.r, radiance.g, radiance.b, 0.0],
                direction: [
                    direction.x,
                    direction.y,
                    direction.z,
                    *angular_radius,
                ],
                u_axis: zero,
                v_axis: zero,
            },
            Light::Area {
                position,
                u,
                v,
                radiance,
            } => Self {
                kind: [LightKind::Area as u32, 0, 0, 0],
                position: [position.x, position.y, position.z, 0.0],
                radiance: [radiance.r, radiance.g, radiance.b, 0.0],
                direction: zero,
                u_axis: [u.x, u.y, u.z, 0.0],
                v_axis: [v.x, v.y, v.z, 0.0],
            },
        })
    }

    /// The light kind.
    pub fn kind(&self) -> Option<LightKind> {
        match self.kind[0] {
            0 => Some(LightKind::Point),
            1 => Some(LightKind::Distant),
            2 => Some(LightKind::Area),
            _ => None,
        }
    }

    /// Append the packed bytes.
    pub fn write(&self, out: &mut Vec<u8>) {
        push_u32s(out, &self.kind);
        push_f32s(out, &self.position);
        push_f32s(out, &self.radiance);
        push_f32s(out, &self.direction);
        push_f32s(out, &self.u_axis);
        push_f32s(out, &self.v_axis);
    }

    /// Parse packed bytes; `None` when the slice is too short.
    pub fn read(bytes: &[u8]) -> Option<Self> {
        if bytes.len() < LIGHT_SIZE {
            return None;
        }
        Some(Self {
            kind: [
                read_u32(bytes, 0),
                read_u32(bytes, 4),
                read_u32(bytes, 8),
                read_u32(bytes, 12),
            ],
            position: [
                read_f32(bytes, 16),
                read_f32(bytes, 20),
                read_f32(bytes, 24),
                read_f32(bytes, 28),
            ],
            radiance: [
                read_f32(bytes, 32),
                read_f32(bytes, 36),
                read_f32(bytes, 40),
                read_f32(bytes, 44),
            ],
            direction: [
                read_f32(bytes, 48),
                read_f32(bytes, 52),
                read_f32(bytes, 56),
                read_f32(bytes, 60),
            ],
            u_axis: [
                read_f32(bytes, 64),
                read_f32(bytes, 68),
                read_f32(bytes, 72),
                read_f32(bytes, 76),
            ],
            v_axis: [
                read_f32(bytes, 80),
                read_f32(bytes, 84),
                read_f32(bytes, 88),
                read_f32(bytes, 92),
            ],
        })
    }
}

/// A packed BVH node.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GpuBvhNode {
    /// Minimum corner in `xyz`.
    pub min: [f32; 4],
    /// Maximum corner in `xyz`.
    pub max: [f32; 4],
    /// `x` left child or first primitive, `y` primitive count.
    pub data: [u32; 4],
}

impl GpuBvhNode {
    /// Append the packed bytes.
    pub fn write(&self, out: &mut Vec<u8>) {
        push_f32s(out, &self.min);
        push_f32s(out, &self.max);
        push_u32s(out, &self.data);
    }

    /// Parse packed bytes; `None` when the slice is too short.
    pub fn read(bytes: &[u8]) -> Option<Self> {
        if bytes.len() < NODE_SIZE {
            return None;
        }
        Some(Self {
            min: [
                read_f32(bytes, 0),
                read_f32(bytes, 4),
                read_f32(bytes, 8),
                read_f32(bytes, 12),
            ],
            max: [
                read_f32(bytes, 16),
                read_f32(bytes, 20),
                read_f32(bytes, 24),
                read_f32(bytes, 28),
            ],
            data: [
                read_u32(bytes, 32),
                read_u32(bytes, 36),
                read_u32(bytes, 40),
                read_u32(bytes, 44),
            ],
        })
    }
}

/// A packed triangle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GpuTriangle {
    /// First vertex.
    pub v0: [f32; 4],
    /// Second vertex.
    pub v1: [f32; 4],
    /// Third vertex.
    pub v2: [f32; 4],
    /// `x` is the material slot.
    pub material: [u32; 4],
}

impl GpuTriangle {
    /// Pack a scene triangle.
    pub fn from_triangle(triangle: &Triangle) -> Self {
        Self {
            v0: [triangle.v0.x, triangle.v0.y, triangle.v0.z, 0.0],
            v1: [triangle.v1.x, triangle.v1.y, triangle.v1.z, 0.0],
            v2: [triangle.v2.x, triangle.v2.y, triangle.v2.z, 0.0],
            material: [triangle.material, 0, 0, 0],
        }
    }

    /// Append the packed bytes.
    pub fn write(&self, out: &mut Vec<u8>) {
        push_f32s(out, &self.v0);
        push_f32s(out, &self.v1);
        push_f32s(out, &self.v2);
        push_u32s(out, &self.material);
    }

    /// Parse packed bytes; `None` when the slice is too short.
    pub fn read(bytes: &[u8]) -> Option<Self> {
        if bytes.len() < TRIANGLE_SIZE {
            return None;
        }
        Some(Self {
            v0: [
                read_f32(bytes, 0),
                read_f32(bytes, 4),
                read_f32(bytes, 8),
                read_f32(bytes, 12),
            ],
            v1: [
                read_f32(bytes, 16),
                read_f32(bytes, 20),
                read_f32(bytes, 24),
                read_f32(bytes, 28),
            ],
            v2: [
                read_f32(bytes, 32),
                read_f32(bytes, 36),
                read_f32(bytes, 40),
                read_f32(bytes, 44),
            ],
            material: [
                read_u32(bytes, 48),
                read_u32(bytes, 52),
                read_u32(bytes, 56),
                read_u32(bytes, 60),
            ],
        })
    }
}

/// A packed camera for the compute tracer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GpuCamera {
    /// Eye position; `w` is the aperture radius.
    pub position: [f32; 4],
    /// Forward vector; `w` is the focus distance.
    pub forward: [f32; 4],
    /// Right vector; `w` is `tan(fov_x / 2)`.
    pub right: [f32; 4],
    /// Up vector; `w` is `tan(fov_y / 2)`.
    pub up: [f32; 4],
}

impl GpuCamera {
    /// Pack a camera; `None` when the camera is degenerate.
    pub fn from_camera(camera: &Camera) -> Option<Self> {
        let (forward, right, up) = camera.basis()?;
        let half_h = (camera.fov_y_radians * 0.5).tan();
        let half_w = half_h * camera.aspect;
        if !half_h.is_finite() || !half_w.is_finite() {
            return None;
        }
        Some(Self {
            position: [
                camera.position.x,
                camera.position.y,
                camera.position.z,
                camera.aperture.max(0.0),
            ],
            forward: [
                forward.x,
                forward.y,
                forward.z,
                camera.focus_distance.max(1e-6),
            ],
            right: [right.x, right.y, right.z, half_w],
            up: [up.x, up.y, up.z, half_h],
        })
    }

    /// Append the packed bytes.
    pub fn write(&self, out: &mut Vec<u8>) {
        push_f32s(out, &self.position);
        push_f32s(out, &self.forward);
        push_f32s(out, &self.right);
        push_f32s(out, &self.up);
    }

    /// Parse packed bytes; `None` when the slice is too short.
    pub fn read(bytes: &[u8]) -> Option<Self> {
        if bytes.len() < CAMERA_SIZE {
            return None;
        }
        Some(Self {
            position: [
                read_f32(bytes, 0),
                read_f32(bytes, 4),
                read_f32(bytes, 8),
                read_f32(bytes, 12),
            ],
            forward: [
                read_f32(bytes, 16),
                read_f32(bytes, 20),
                read_f32(bytes, 24),
                read_f32(bytes, 28),
            ],
            right: [
                read_f32(bytes, 32),
                read_f32(bytes, 36),
                read_f32(bytes, 40),
                read_f32(bytes, 44),
            ],
            up: [
                read_f32(bytes, 48),
                read_f32(bytes, 52),
                read_f32(bytes, 56),
                read_f32(bytes, 60),
            ],
        })
    }
}

/// Per-dispatch parameters for the compute tracer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GpuParams {
    /// `x` width, `y` height, `z` sample index, `w` maximum bounces.
    pub size: [u32; 4],
    /// `x` node count, `y` triangle count, `z` material count, `w` light
    /// count.
    pub counts: [u32; 4],
    /// `x` radiance clamp (zero disables), `y` unused.
    pub tuning: [f32; 4],
    /// Environment radiance.
    pub environment: [f32; 4],
    /// `x` seed, `y` minimum bounces before Russian roulette, `z` next-event
    /// estimation flag.
    pub seed: [u32; 4],
}

impl GpuParams {
    /// Append the packed bytes.
    pub fn write(&self, out: &mut Vec<u8>) {
        push_u32s(out, &self.size);
        push_u32s(out, &self.counts);
        push_f32s(out, &self.tuning);
        push_f32s(out, &self.environment);
        push_u32s(out, &self.seed);
    }

    /// Parse packed bytes; `None` when the slice is too short.
    pub fn read(bytes: &[u8]) -> Option<Self> {
        if bytes.len() < PARAMS_SIZE {
            return None;
        }
        Some(Self {
            size: [
                read_u32(bytes, 0),
                read_u32(bytes, 4),
                read_u32(bytes, 8),
                read_u32(bytes, 12),
            ],
            counts: [
                read_u32(bytes, 16),
                read_u32(bytes, 20),
                read_u32(bytes, 24),
                read_u32(bytes, 28),
            ],
            tuning: [
                read_f32(bytes, 32),
                read_f32(bytes, 36),
                read_f32(bytes, 40),
                read_f32(bytes, 44),
            ],
            environment: [
                read_f32(bytes, 48),
                read_f32(bytes, 52),
                read_f32(bytes, 56),
                read_f32(bytes, 60),
            ],
            seed: [
                read_u32(bytes, 64),
                read_u32(bytes, 68),
                read_u32(bytes, 72),
                read_u32(bytes, 76),
            ],
        })
    }
}

/// Uniform block for the raster pipeline.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RasterUniforms {
    /// Column-major view-projection matrix.
    pub view_proj: [f32; 16],
    /// Camera position in `xyz`.
    pub camera_pos: [f32; 4],
    /// Environment radiance.
    pub environment: [f32; 4],
    /// `x` light count, `y` material count.
    pub counts: [u32; 4],
}

impl RasterUniforms {
    /// Append the packed bytes.
    pub fn write(&self, out: &mut Vec<u8>) {
        for v in self.view_proj {
            out.extend_from_slice(&v.to_le_bytes());
        }
        push_f32s(out, &self.camera_pos);
        push_f32s(out, &self.environment);
        push_u32s(out, &self.counts);
    }

    /// Serialise to a byte vector.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(RASTER_UNIFORM_SIZE);
        self.write(&mut out);
        out
    }
}

/// One raster vertex: position, normal and material slot.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GpuVertex {
    /// World position.
    pub position: [f32; 3],
    /// World normal.
    pub normal: [f32; 3],
    /// Material slot.
    pub material: u32,
}

impl GpuVertex {
    /// Append the packed bytes.
    pub fn write(&self, out: &mut Vec<u8>) {
        for v in self.position {
            out.extend_from_slice(&v.to_le_bytes());
        }
        for v in self.normal {
            out.extend_from_slice(&v.to_le_bytes());
        }
        out.extend_from_slice(&self.material.to_le_bytes());
    }

    /// Serialise to a byte vector.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(VERTEX_SIZE);
        self.write(&mut out);
        out
    }
}

/// Pack a flattened scene for the compute tracer: nodes, primitive indices,
/// triangles, materials and lights.
#[derive(Clone, Debug, Default)]
pub struct GpuScene {
    /// Packed BVH nodes in depth-first order.
    pub nodes: Vec<GpuBvhNode>,
    /// Primitive indices, matching the BVH leaf ranges.
    pub primitives: Vec<u32>,
    /// Packed triangles.
    pub triangles: Vec<GpuTriangle>,
    /// Packed materials.
    pub materials: Vec<GpuMaterial>,
    /// Packed lights.
    pub lights: Vec<GpuLight>,
}

impl GpuScene {
    /// Pack a flattened scene.
    pub fn from_scene(scene: &FlattenedScene) -> Self {
        let nodes = scene
            .bvh()
            .nodes()
            .iter()
            .map(|node| GpuBvhNode {
                min: [
                    node.bounds.min.x,
                    node.bounds.min.y,
                    node.bounds.min.z,
                    0.0,
                ],
                max: [
                    node.bounds.max.x,
                    node.bounds.max.y,
                    node.bounds.max.z,
                    0.0,
                ],
                data: [node.left_or_first, node.count, 0, 0],
            })
            .collect();
        Self {
            nodes,
            primitives: scene.bvh().primitives().to_vec(),
            triangles: scene
                .triangles()
                .iter()
                .map(GpuTriangle::from_triangle)
                .collect(),
            materials: scene
                .materials()
                .iter()
                .map(GpuMaterial::from_material)
                .collect(),
            lights: scene
                .lights()
                .iter()
                .filter_map(GpuLight::from_light)
                .collect(),
        }
    }

    /// Serialise the nodes, primitives, triangles, materials and lights into
    /// five byte buffers.
    pub fn to_buffers(&self) -> GpuSceneBuffers {
        let mut nodes = Vec::with_capacity(self.nodes.len() * NODE_SIZE);
        for node in &self.nodes {
            node.write(&mut nodes);
        }
        let mut primitives = Vec::with_capacity(self.primitives.len() * 4);
        for index in &self.primitives {
            primitives.extend_from_slice(&index.to_le_bytes());
        }
        let mut triangles =
            Vec::with_capacity(self.triangles.len() * TRIANGLE_SIZE);
        for triangle in &self.triangles {
            triangle.write(&mut triangles);
        }
        let mut materials =
            Vec::with_capacity(self.materials.len() * MATERIAL_SIZE);
        for material in &self.materials {
            material.write(&mut materials);
        }
        let mut lights = Vec::with_capacity(self.lights.len() * LIGHT_SIZE);
        for light in &self.lights {
            light.write(&mut lights);
        }
        GpuSceneBuffers {
            nodes,
            primitives,
            triangles,
            materials,
            lights,
        }
    }

    /// Non-indexed raster vertices for the whole scene.
    pub fn raster_vertices(&self) -> Vec<GpuVertex> {
        let mut out = Vec::with_capacity(self.triangles.len() * 3);
        for triangle in &self.triangles {
            let v0 = Vec3::new(triangle.v0[0], triangle.v0[1], triangle.v0[2]);
            let v1 = Vec3::new(triangle.v1[0], triangle.v1[1], triangle.v1[2]);
            let v2 = Vec3::new(triangle.v2[0], triangle.v2[1], triangle.v2[2]);
            let normal = (v1 - v0)
                .cross(v2 - v0)
                .try_normalize()
                .unwrap_or_else(|| Vec3::new(0.0, 0.0, 1.0));
            for v in [v0, v1, v2] {
                out.push(GpuVertex {
                    position: [v.x, v.y, v.z],
                    normal: [normal.x, normal.y, normal.z],
                    material: triangle.material[0],
                });
            }
        }
        out
    }
}

/// Byte buffers ready for upload.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GpuSceneBuffers {
    /// Packed BVH nodes.
    pub nodes: Vec<u8>,
    /// Primitive indices.
    pub primitives: Vec<u8>,
    /// Packed triangles.
    pub triangles: Vec<u8>,
    /// Packed materials.
    pub materials: Vec<u8>,
    /// Packed lights.
    pub lights: Vec<u8>,
}

/// Pack a BVH and triangle list directly, for tests and tooling.
pub fn pack_bvh(bvh: &Bvh) -> (Vec<GpuBvhNode>, Vec<u32>) {
    let nodes = bvh
        .nodes()
        .iter()
        .map(|node| GpuBvhNode {
            min: [node.bounds.min.x, node.bounds.min.y, node.bounds.min.z, 0.0],
            max: [node.bounds.max.x, node.bounds.max.y, node.bounds.max.z, 0.0],
            data: [node.left_or_first, node.count, 0, 0],
        })
        .collect();
    (nodes, bvh.primitives().to_vec())
}

/// Decode an accumulation buffer of `width * height` RGBA sums.
pub fn decode_accumulation(
    bytes: &[u8],
    width: usize,
    height: usize,
) -> Option<Vec<[f32; 4]>> {
    let expected = width.checked_mul(height)?.checked_mul(16)?;
    if bytes.len() < expected {
        return None;
    }
    let mut out = Vec::with_capacity(width * height);
    for i in 0..width * height {
        let base = i * 16;
        out.push([
            read_f32(bytes, base),
            read_f32(bytes, base + 4),
            read_f32(bytes, base + 8),
            read_f32(bytes, base + 12),
        ]);
    }
    Some(out)
}

/// Decode an `Rgba32Float` readback into linear RGBA pixels.
pub fn decode_rgba32f(
    bytes: &[u8],
    width: usize,
    height: usize,
) -> Option<Vec<[f32; 4]>> {
    decode_accumulation(bytes, width, height)
}

/// Environment radiance as a packed `vec4`.
pub fn pack_environment(radiance: Rgb) -> [f32; 4] {
    [radiance.r, radiance.g, radiance.b, 1.0]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        bvh::Triangle,
        scene::{Instance, Mesh, RenderScene},
    };
    use montrs_math::Transform32;

    fn scene() -> FlattenedScene {
        let mut scene = RenderScene::new();
        let mesh = scene.add_mesh(Mesh::new(vec![Triangle::new(
            Vec3::new(-1.0, -1.0, 0.0),
            Vec3::new(1.0, -1.0, 0.0),
            Vec3::new(0.0, 1.0, 0.0),
            0,
        )]));
        scene.add_material(Material::diffuse(Rgb::new(0.5, 0.25, 0.75)));
        scene.add_instance(Instance {
            mesh,
            transform: Transform32::identity(),
            material: Some(0),
        });
        scene.add_light(Light::Point {
            position: Vec3::new(0.0, 0.0, 2.0),
            intensity: Rgb::new(4.0, 4.0, 4.0),
        });
        scene.add_light(Light::Distant {
            direction: Vec3::new(0.0, 0.0, -1.0),
            radiance: Rgb::new(1.0, 1.0, 1.0),
            angular_radius: 0.01,
        });
        scene.add_light(Light::Area {
            position: Vec3::new(0.0, 0.0, 1.0),
            u: Vec3::new(0.5, 0.0, 0.0),
            v: Vec3::new(0.0, 0.5, 0.0),
            radiance: Rgb::new(2.0, 2.0, 2.0),
        });
        scene.flatten().unwrap()
    }

    #[test]
    fn sizes_are_multiples_of_sixteen() {
        for size in [
            MATERIAL_SIZE,
            LIGHT_SIZE,
            NODE_SIZE,
            TRIANGLE_SIZE,
            CAMERA_SIZE,
            PARAMS_SIZE,
            RASTER_UNIFORM_SIZE,
        ] {
            assert_eq!(size % 16, 0, "size {size} is not a multiple of 16");
        }
        assert_eq!(VERTEX_SIZE, 28);
    }

    #[test]
    fn material_roundtrip() {
        let material = GpuMaterial::from_material(&Material::metal(
            Rgb::new(1.0, 0.5, 0.25),
            0.3,
        ));
        let mut bytes = Vec::new();
        material.write(&mut bytes);
        assert_eq!(bytes.len(), MATERIAL_SIZE);
        assert_eq!(GpuMaterial::read(&bytes), Some(material));
        assert_eq!(material.roughness(), 0.3);
        assert_eq!(material.metallic(), 1.0);
        assert!(GpuMaterial::read(&bytes[..10]).is_none());

        let rich = Material::diffuse(Rgb::new(0.5, 0.4, 0.3))
            .with_coat(0.7, 0.08)
            .with_sheen(0.4, 0.6, Rgb::new(0.9, 0.8, 0.7))
            .with_fuzz(0.2, 0.4)
            .with_thin_film(380.0, 1.35)
            .with_anisotropy(0.5)
            .with_subsurface(0.3, Vec3::new(1.0, 0.5, 0.25))
            .with_diffuse_roughness(0.6)
            .with_specular(0.8, Rgb::new(0.9, 0.9, 1.0));
        let packed = GpuMaterial::from_material(&rich);
        let mut bytes = Vec::new();
        packed.write(&mut bytes);
        assert_eq!(bytes.len(), MATERIAL_SIZE);
        assert_eq!(GpuMaterial::read(&bytes), Some(packed));
        assert_eq!(packed.coat_weight(), 0.7);
        assert_eq!(packed.coat[1], 0.08);
        assert_eq!(packed.sheen[0], 0.4);
        assert_eq!(packed.flags[0], 0.0);
        assert_eq!(packed.flags[3], 0.25);
        let thin = GpuMaterial::from_material(&Material::thin_glass(1.5));
        assert_eq!(thin.flags[0], 1.0);
    }

    #[test]
    fn light_roundtrip_and_kinds() {
        let flat = scene();
        assert_eq!(flat.lights().len(), 3);
        for light in flat.lights() {
            let packed = GpuLight::from_light(light).expect("packable");
            let mut bytes = Vec::new();
            packed.write(&mut bytes);
            assert_eq!(bytes.len(), LIGHT_SIZE);
            assert_eq!(GpuLight::read(&bytes), Some(packed));
            assert!(packed.kind().is_some());
        }
        assert!(GpuLight::read(&[0u8; 8]).is_none());
    }

    #[test]
    fn triangle_and_node_roundtrip() {
        let flat = scene();
        let packed = GpuScene::from_scene(&flat);
        assert_eq!(packed.triangles.len(), flat.triangles().len());
        assert!(!packed.nodes.is_empty());

        let mut bytes = Vec::new();
        packed.triangles[0].write(&mut bytes);
        assert_eq!(bytes.len(), TRIANGLE_SIZE);
        assert_eq!(GpuTriangle::read(&bytes), Some(packed.triangles[0]));

        let mut bytes = Vec::new();
        packed.nodes[0].write(&mut bytes);
        assert_eq!(bytes.len(), NODE_SIZE);
        assert_eq!(GpuBvhNode::read(&bytes), Some(packed.nodes[0]));
        assert!(GpuBvhNode::read(&bytes[..4]).is_none());
    }

    #[test]
    fn camera_roundtrip() {
        let camera = Camera::new(
            Vec3::new(0.0, 0.0, 4.0),
            Vec3::zero(),
            Vec3::new(0.0, 1.0, 0.0),
            1.0,
            1.5,
        )
        .unwrap()
        .with_depth_of_field(0.05, 3.0);
        let packed = GpuCamera::from_camera(&camera).expect("packable");
        let mut bytes = Vec::new();
        packed.write(&mut bytes);
        assert_eq!(bytes.len(), CAMERA_SIZE);
        assert_eq!(GpuCamera::read(&bytes), Some(packed));
        assert!((packed.up[3] - (0.5f32).tan()).abs() < 1e-5);
        assert_eq!(packed.position[3], 0.05);
        assert!(GpuCamera::read(&bytes[..8]).is_none());
    }

    #[test]
    fn params_roundtrip() {
        let params = GpuParams {
            size: [64, 32, 7, 8],
            counts: [10, 20, 1, 2],
            tuning: [50.0, 0.0, 0.0, 0.0],
            environment: [0.1, 0.2, 0.3, 1.0],
            seed: [99, 3, 1, 0],
        };
        let mut bytes = Vec::new();
        params.write(&mut bytes);
        assert_eq!(bytes.len(), PARAMS_SIZE);
        assert_eq!(GpuParams::read(&bytes), Some(params));
        assert!(GpuParams::read(&bytes[..16]).is_none());
    }

    #[test]
    fn raster_uniforms_and_vertices_pack() {
        let uniforms = RasterUniforms {
            view_proj: [0.0; 16],
            camera_pos: [0.0, 0.0, 4.0, 1.0],
            environment: [0.1, 0.1, 0.1, 1.0],
            counts: [2, 1, 0, 0],
        };
        let bytes = uniforms.to_bytes();
        assert_eq!(bytes.len(), RASTER_UNIFORM_SIZE);

        let vertex = GpuVertex {
            position: [1.0, 2.0, 3.0],
            normal: [0.0, 0.0, 1.0],
            material: 4,
        };
        let bytes = vertex.to_bytes();
        assert_eq!(bytes.len(), VERTEX_SIZE);
        assert_eq!(read_u32(&bytes, 24), 4);
    }

    #[test]
    fn scene_buffers_have_the_expected_sizes() {
        let flat = scene();
        let packed = GpuScene::from_scene(&flat);
        let buffers = packed.to_buffers();
        assert_eq!(buffers.nodes.len(), packed.nodes.len() * NODE_SIZE);
        assert_eq!(buffers.primitives.len(), packed.primitives.len() * 4);
        assert_eq!(
            buffers.triangles.len(),
            packed.triangles.len() * TRIANGLE_SIZE
        );
        assert_eq!(
            buffers.materials.len(),
            packed.materials.len() * MATERIAL_SIZE
        );
        assert_eq!(buffers.lights.len(), packed.lights.len() * LIGHT_SIZE);
    }

    #[test]
    fn raster_vertices_are_non_indexed() {
        let packed = GpuScene::from_scene(&scene());
        let vertices = packed.raster_vertices();
        assert_eq!(vertices.len(), packed.triangles.len() * 3);
        assert!(vertices.iter().all(|v| v.material == 0));
        let normal = vertices[0].normal;
        let length = (normal[0] * normal[0]
            + normal[1] * normal[1]
            + normal[2] * normal[2])
            .sqrt();
        assert!((length - 1.0).abs() < 1e-5);
    }

    #[test]
    fn pack_bvh_matches_scene_packing() {
        let flat = scene();
        let (nodes, primitives) = pack_bvh(flat.bvh());
        let packed = GpuScene::from_scene(&flat);
        assert_eq!(nodes, packed.nodes);
        assert_eq!(primitives, packed.primitives);
    }

    #[test]
    fn accumulation_decoding() {
        let mut bytes = Vec::new();
        for value in [1.0f32, 2.0, 3.0, 1.0] {
            bytes.extend_from_slice(&value.to_le_bytes());
        }
        let decoded = decode_accumulation(&bytes, 1, 1).expect("decodes");
        assert_eq!(decoded, vec![[1.0, 2.0, 3.0, 1.0]]);
        assert!(decode_accumulation(&bytes, 2, 2).is_none());
        assert!(decode_rgba32f(&bytes, 1, 1).is_some());
    }

    #[test]
    fn environment_packs_alpha() {
        assert_eq!(
            pack_environment(Rgb::new(0.1, 0.2, 0.3)),
            [0.1, 0.2, 0.3, 1.0]
        );
    }
}
