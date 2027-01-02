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

//! Render-side scene description.
//!
//! `montrs-scene` owns the authoring scene (hierarchy, assets, documents).
//! This module owns the flattened, renderer-facing form: triangle meshes
//! with their own BVH, a flat material table, instances, lights and the
//! environment. Everything here is plain data — no GPU types.

use crate::{
    bvh::{Aabb, Bvh, Triangle},
    error::{Error, Result},
};
use montrs_math::{DVec2, Rgb, Transform32, Vec3};

/// A triangle mesh with an acceleration structure.
#[derive(Clone, Debug, Default)]
pub struct Mesh {
    triangles: Vec<Triangle>,
    bvh: Bvh,
}

impl Mesh {
    /// Build a mesh and its BVH.
    pub fn new(triangles: Vec<Triangle>) -> Self {
        let bvh = Bvh::build(&triangles);
        Self { triangles, bvh }
    }

    /// Triangles in local space.
    pub fn triangles(&self) -> &[Triangle] {
        &self.triangles
    }

    /// Acceleration structure over [`Mesh::triangles`].
    pub fn bvh(&self) -> &Bvh {
        &self.bvh
    }

    /// Local-space bounds.
    pub fn bounds(&self) -> Aabb {
        self.bvh.bounds()
    }

    /// Number of triangles.
    pub fn len(&self) -> usize {
        self.triangles.len()
    }

    /// `true` when the mesh has no triangles.
    pub fn is_empty(&self) -> bool {
        self.triangles.is_empty()
    }

    /// Reject meshes with non-finite vertices.
    pub fn validate(&self) -> Result<()> {
        for (i, tri) in self.triangles.iter().enumerate() {
            for v in [tri.v0, tri.v1, tri.v2] {
                if !v.is_finite() {
                    return Err(Error::invalid_scene(format!(
                        "triangle {i} has a non-finite vertex"
                    )));
                }
            }
        }
        Ok(())
    }
}

/// A physically based material.
///
/// The parameter set mirrors the OpenPBR-style authoring model in
/// `montrs-scene` (base, specular, transmission, subsurface, coat, sheen,
/// fuzz, thin film) so authoring data lowers onto it without loss of the
/// parameters the renderer shades. Everything is plain data: no textures and
/// no GPU types. `dispersion` is accepted for parity but not simulated.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Material {
    /// Diffuse albedo (linear).
    pub base_color: Rgb,
    /// Perceptual specular roughness in `[0, 1]`.
    pub roughness: f32,
    /// Metalness in `[0, 1]`.
    pub metallic: f32,
    /// Emitted radiance (linear).
    pub emission: Rgb,
    /// Index of refraction, used by transmissive surfaces and to derive the
    /// dielectric specular reflectance.
    pub ior: f32,
    /// Transmission weight in `[0, 1]`.
    pub transmission: f32,
    /// Diffuse (Oren-Nayar) roughness in `[0, 1]`.
    pub diffuse_roughness: f32,
    /// Dielectric specular weight in `[0, 1]`.
    pub specular_weight: f32,
    /// Specular tint.
    pub specular_tint: Rgb,
    /// Specular anisotropy in `[0, 1]`.
    pub anisotropy: f32,
    /// Transmission colour.
    pub transmission_color: Rgb,
    /// Optical dispersion in `[0, 1]`; stored for parity, not simulated.
    pub dispersion: f32,
    /// Whether the surface is a thin wall (no refraction offset).
    pub thin_walled: bool,
    /// Subsurface weight in `[0, 1]`.
    pub subsurface_weight: f32,
    /// Per-channel mean free path used to tint the diffuse albedo.
    pub subsurface_radius: Vec3,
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
    /// Thin-film thickness in nanometres (`0` disables it).
    pub thin_film_thickness: f32,
    /// Thin-film index of refraction (`>= 1`).
    pub thin_film_ior: f32,
}

impl Default for Material {
    fn default() -> Self {
        Self {
            base_color: Rgb::new(0.8, 0.8, 0.8),
            roughness: 0.5,
            metallic: 0.0,
            emission: Rgb::BLACK,
            ior: 1.5,
            transmission: 0.0,
            diffuse_roughness: 0.0,
            specular_weight: 1.0,
            specular_tint: Rgb::WHITE,
            anisotropy: 0.0,
            transmission_color: Rgb::WHITE,
            dispersion: 0.0,
            thin_walled: false,
            subsurface_weight: 0.0,
            subsurface_radius: Vec3::new(1.0, 1.0, 1.0),
            coat_weight: 0.0,
            coat_roughness: 0.1,
            coat_ior: 1.5,
            coat_tint: Rgb::WHITE,
            sheen_weight: 0.0,
            sheen_roughness: 0.5,
            sheen_tint: Rgb::WHITE,
            fuzz_weight: 0.0,
            fuzz_roughness: 0.5,
            thin_film_thickness: 0.0,
            thin_film_ior: 1.33,
        }
    }
}

impl Material {
    /// A pure diffuse material.
    pub fn diffuse(color: Rgb) -> Self {
        Self {
            base_color: color,
            roughness: 1.0,
            ..Self::default()
        }
    }

    /// A metal with the given base colour and roughness.
    pub fn metal(color: Rgb, roughness: f32) -> Self {
        Self {
            base_color: color,
            roughness,
            metallic: 1.0,
            ..Self::default()
        }
    }

    /// An emissive material.
    pub fn emissive(radiance: Rgb) -> Self {
        Self {
            base_color: Rgb::BLACK,
            emission: radiance,
            ..Self::default()
        }
    }

    /// A dielectric (glass-like) material.
    pub fn dielectric(ior: f32) -> Self {
        Self {
            base_color: Rgb::WHITE,
            roughness: 0.0,
            transmission: 1.0,
            ior,
            ..Self::default()
        }
    }

    /// A thin-walled (single-surface) glass: refracts nothing, only reflects
    /// and transmits straight through.
    pub fn thin_glass(ior: f32) -> Self {
        Self {
            thin_walled: true,
            ..Self::dielectric(ior)
        }
    }

    /// A woven fabric: rough diffuse with sheen and a little fuzz.
    pub fn fabric(color: Rgb) -> Self {
        Self {
            base_color: color,
            roughness: 0.7,
            diffuse_roughness: 0.5,
            sheen_weight: 0.6,
            sheen_roughness: 0.6,
            sheen_tint: color,
            fuzz_weight: 0.25,
            fuzz_roughness: 0.5,
            ..Self::default()
        }
    }

    /// Add a clear coat layer.
    pub fn with_coat(mut self, weight: f32, roughness: f32) -> Self {
        self.coat_weight = weight;
        self.coat_roughness = roughness;
        self
    }

    /// Add a sheen lobe (velvet, silk, worn cloth).
    pub fn with_sheen(
        mut self,
        weight: f32,
        roughness: f32,
        tint: Rgb,
    ) -> Self {
        self.sheen_weight = weight;
        self.sheen_roughness = roughness;
        self.sheen_tint = tint;
        self
    }

    /// Add a fuzz lobe (dust, micro-fibres).
    pub fn with_fuzz(mut self, weight: f32, roughness: f32) -> Self {
        self.fuzz_weight = weight;
        self.fuzz_roughness = roughness;
        self
    }

    /// Add a thin-film interference layer (soap bubbles, oil, anodised metal).
    pub fn with_thin_film(mut self, thickness_nm: f32, ior: f32) -> Self {
        self.thin_film_thickness = thickness_nm;
        self.thin_film_ior = ior;
        self
    }

    /// Add subsurface scattering approximated by a radius-tinted diffuse lobe.
    pub fn with_subsurface(mut self, weight: f32, radius: Vec3) -> Self {
        self.subsurface_weight = weight;
        self.subsurface_radius = radius;
        self
    }

    /// Set the specular anisotropy.
    pub fn with_anisotropy(mut self, anisotropy: f32) -> Self {
        self.anisotropy = anisotropy;
        self
    }

    /// Set the diffuse roughness (Oren-Nayar).
    pub fn with_diffuse_roughness(mut self, roughness: f32) -> Self {
        self.diffuse_roughness = roughness;
        self
    }

    /// Set the dielectric specular weight and tint.
    pub fn with_specular(mut self, weight: f32, tint: Rgb) -> Self {
        self.specular_weight = weight;
        self.specular_tint = tint;
        self
    }

    /// Clamp every parameter into its valid range.
    pub fn sanitized(self) -> Self {
        let unit = |v: f32| {
            if v.is_finite() {
                v.clamp(0.0, 1.0)
            } else {
                0.0
            }
        };
        let ior = |v: f32| {
            if v.is_finite() {
                v.clamp(1.0, 4.0)
            } else {
                1.5
            }
        };
        let film_ior = |v: f32| {
            if v.is_finite() {
                v.clamp(1.0, 3.0)
            } else {
                1.33
            }
        };
        let nonneg = |v: f32| if v.is_finite() { v.max(0.0) } else { 0.0 };
        Self {
            base_color: clamp_rgb(self.base_color),
            roughness: unit(self.roughness),
            metallic: unit(self.metallic),
            emission: clamp_rgb(self.emission),
            ior: ior(self.ior),
            transmission: unit(self.transmission),
            diffuse_roughness: unit(self.diffuse_roughness),
            specular_weight: unit(self.specular_weight),
            specular_tint: clamp_rgb(self.specular_tint),
            anisotropy: unit(self.anisotropy),
            transmission_color: clamp_rgb(self.transmission_color),
            dispersion: unit(self.dispersion),
            thin_walled: self.thin_walled,
            subsurface_weight: unit(self.subsurface_weight),
            subsurface_radius: Vec3::new(
                nonneg(self.subsurface_radius.x),
                nonneg(self.subsurface_radius.y),
                nonneg(self.subsurface_radius.z),
            ),
            coat_weight: unit(self.coat_weight),
            coat_roughness: unit(self.coat_roughness),
            coat_ior: ior(self.coat_ior),
            coat_tint: clamp_rgb(self.coat_tint),
            sheen_weight: unit(self.sheen_weight),
            sheen_roughness: unit(self.sheen_roughness),
            sheen_tint: clamp_rgb(self.sheen_tint),
            fuzz_weight: unit(self.fuzz_weight),
            fuzz_roughness: unit(self.fuzz_roughness),
            thin_film_thickness: nonneg(self.thin_film_thickness),
            thin_film_ior: film_ior(self.thin_film_ior),
        }
    }

    /// Reject non-finite or negative parameters.
    pub fn validate(&self) -> Result<()> {
        for (name, value) in [
            ("base_color.r", self.base_color.r),
            ("base_color.g", self.base_color.g),
            ("base_color.b", self.base_color.b),
            ("roughness", self.roughness),
            ("metallic", self.metallic),
            ("emission.r", self.emission.r),
            ("emission.g", self.emission.g),
            ("emission.b", self.emission.b),
            ("ior", self.ior),
            ("transmission", self.transmission),
            ("diffuse_roughness", self.diffuse_roughness),
            ("specular_weight", self.specular_weight),
            ("specular_tint.r", self.specular_tint.r),
            ("specular_tint.g", self.specular_tint.g),
            ("specular_tint.b", self.specular_tint.b),
            ("anisotropy", self.anisotropy),
            ("transmission_color.r", self.transmission_color.r),
            ("transmission_color.g", self.transmission_color.g),
            ("transmission_color.b", self.transmission_color.b),
            ("dispersion", self.dispersion),
            ("subsurface_weight", self.subsurface_weight),
            ("subsurface_radius.x", self.subsurface_radius.x),
            ("subsurface_radius.y", self.subsurface_radius.y),
            ("subsurface_radius.z", self.subsurface_radius.z),
            ("coat_weight", self.coat_weight),
            ("coat_roughness", self.coat_roughness),
            ("coat_ior", self.coat_ior),
            ("coat_tint.r", self.coat_tint.r),
            ("coat_tint.g", self.coat_tint.g),
            ("coat_tint.b", self.coat_tint.b),
            ("sheen_weight", self.sheen_weight),
            ("sheen_roughness", self.sheen_roughness),
            ("sheen_tint.r", self.sheen_tint.r),
            ("sheen_tint.g", self.sheen_tint.g),
            ("sheen_tint.b", self.sheen_tint.b),
            ("fuzz_weight", self.fuzz_weight),
            ("fuzz_roughness", self.fuzz_roughness),
            ("thin_film_thickness", self.thin_film_thickness),
            ("thin_film_ior", self.thin_film_ior),
        ] {
            if !value.is_finite() || value < 0.0 {
                return Err(Error::invalid_scene(format!(
                    "material parameter `{name}` is {value}"
                )));
            }
        }
        Ok(())
    }

    /// Append every field, little-endian, for deterministic fingerprints.
    pub fn hash_into(&self, out: &mut Vec<u8>) {
        for value in [
            self.base_color.r,
            self.base_color.g,
            self.base_color.b,
            self.roughness,
            self.metallic,
            self.emission.r,
            self.emission.g,
            self.emission.b,
            self.ior,
            self.transmission,
            self.diffuse_roughness,
            self.specular_weight,
            self.specular_tint.r,
            self.specular_tint.g,
            self.specular_tint.b,
            self.anisotropy,
            self.transmission_color.r,
            self.transmission_color.g,
            self.transmission_color.b,
            self.dispersion,
            self.subsurface_weight,
            self.subsurface_radius.x,
            self.subsurface_radius.y,
            self.subsurface_radius.z,
            self.coat_weight,
            self.coat_roughness,
            self.coat_ior,
            self.coat_tint.r,
            self.coat_tint.g,
            self.coat_tint.b,
            self.sheen_weight,
            self.sheen_roughness,
            self.sheen_tint.r,
            self.sheen_tint.g,
            self.sheen_tint.b,
            self.fuzz_weight,
            self.fuzz_roughness,
            self.thin_film_thickness,
            self.thin_film_ior,
        ] {
            out.extend_from_slice(&value.to_bits().to_le_bytes());
        }
        out.push(u8::from(self.thin_walled));
    }
}

fn clamp_rgb(c: Rgb) -> Rgb {
    Rgb::new(
        if c.r.is_finite() { c.r.max(0.0) } else { 0.0 },
        if c.g.is_finite() { c.g.max(0.0) } else { 0.0 },
        if c.b.is_finite() { c.b.max(0.0) } else { 0.0 },
    )
}

/// A light source.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Light {
    /// An omnidirectional point light.
    Point {
        /// World position.
        position: Vec3,
        /// Radiant intensity.
        intensity: Rgb,
    },
    /// A rectangular area light: `position` is the centre, `u`/`v` are
    /// half-extent vectors.
    Area {
        /// Centre.
        position: Vec3,
        /// First half-extent.
        u: Vec3,
        /// Second half-extent.
        v: Vec3,
        /// Radiance emitted along the surface normal.
        radiance: Rgb,
    },
    /// A distant (directional) light.
    Distant {
        /// Direction the light travels along.
        direction: Vec3,
        /// Radiance.
        radiance: Rgb,
        /// Angular radius in radians (zero for a delta light).
        angular_radius: f32,
    },
}

impl Light {
    /// Approximate emitted power, used to pick lights for sampling.
    pub fn power(&self) -> f32 {
        match self {
            Light::Point { intensity, .. } => {
                4.0 * core::f32::consts::PI
                    * (intensity.r + intensity.g + intensity.b)
                    / 3.0
            }
            Light::Area { u, v, radiance, .. } => {
                let area = 4.0 * u.cross(*v).length();
                area * core::f32::consts::PI
                    * (radiance.r + radiance.g + radiance.b)
                    / 3.0
            }
            Light::Distant { radiance, .. } => {
                (radiance.r + radiance.g + radiance.b) / 3.0
            }
        }
    }

    /// `true` when the light has zero power and can be skipped.
    pub fn is_black(&self) -> bool {
        self.power() <= 0.0 || !self.power().is_finite()
    }

    /// Validate the light parameters.
    pub fn validate(&self) -> Result<()> {
        let finite = match self {
            Light::Point {
                position,
                intensity,
            } => position.is_finite() && rgb_finite(*intensity),
            Light::Area {
                position,
                u,
                v,
                radiance,
            } => {
                position.is_finite()
                    && u.is_finite()
                    && v.is_finite()
                    && rgb_finite(*radiance)
            }
            Light::Distant {
                direction,
                radiance,
                angular_radius,
            } => {
                direction.is_finite()
                    && rgb_finite(*radiance)
                    && angular_radius.is_finite()
            }
        };
        if !finite {
            return Err(Error::invalid_scene(
                "light has non-finite parameters",
            ));
        }
        Ok(())
    }
}

fn rgb_finite(c: Rgb) -> bool {
    c.r.is_finite() && c.g.is_finite() && c.b.is_finite()
}

/// A mesh placed in the world.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Instance {
    /// Index into [`RenderScene::meshes`].
    pub mesh: usize,
    /// Local-to-world transform.
    pub transform: Transform32,
    /// Optional material override; otherwise each triangle's slot is used.
    pub material: Option<usize>,
}

/// The renderer's view of a scene.
#[derive(Clone, Debug, Default)]
pub struct RenderScene {
    meshes: Vec<Mesh>,
    materials: Vec<Material>,
    instances: Vec<Instance>,
    lights: Vec<Light>,
    environment: Rgb,
}

impl RenderScene {
    /// An empty scene with a black environment.
    pub fn new() -> Self {
        Self::default()
    }

    /// Add a mesh and return its index.
    pub fn add_mesh(&mut self, mesh: Mesh) -> usize {
        self.meshes.push(mesh);
        self.meshes.len() - 1
    }

    /// Add a material and return its index.
    pub fn add_material(&mut self, material: Material) -> usize {
        self.materials.push(material);
        self.materials.len() - 1
    }

    /// Add an instance.
    pub fn add_instance(&mut self, instance: Instance) {
        self.instances.push(instance);
    }

    /// Add a light.
    pub fn add_light(&mut self, light: Light) {
        self.lights.push(light);
    }

    /// Replace the uniform environment radiance.
    pub fn set_environment(&mut self, radiance: Rgb) {
        self.environment = radiance;
    }

    /// Meshes.
    pub fn meshes(&self) -> &[Mesh] {
        &self.meshes
    }

    /// Materials.
    pub fn materials(&self) -> &[Material] {
        &self.materials
    }

    /// Instances.
    pub fn instances(&self) -> &[Instance] {
        &self.instances
    }

    /// Lights.
    pub fn lights(&self) -> &[Light] {
        &self.lights
    }

    /// Uniform environment radiance.
    pub fn environment(&self) -> Rgb {
        self.environment
    }

    /// Validate every mesh, material, instance and light.
    pub fn validate(&self) -> Result<()> {
        for (i, mesh) in self.meshes.iter().enumerate() {
            mesh.validate()
                .map_err(|e| Error::invalid_scene(format!("mesh {i}: {e}")))?;
        }
        for (i, material) in self.materials.iter().enumerate() {
            material.validate().map_err(|e| {
                Error::invalid_scene(format!("material {i}: {e}"))
            })?;
        }
        for (i, instance) in self.instances.iter().enumerate() {
            if instance.mesh >= self.meshes.len() {
                return Err(Error::invalid_scene(format!(
                    "instance {i} references mesh {} of {}",
                    instance.mesh,
                    self.meshes.len()
                )));
            }
            if let Some(m) = instance.material
                && m >= self.materials.len()
            {
                return Err(Error::invalid_scene(format!(
                    "instance {i} references material {m} of {}",
                    self.materials.len()
                )));
            }
            if !instance.transform.translation.is_finite()
                || !instance.transform.scale.is_finite()
            {
                return Err(Error::invalid_scene(format!(
                    "instance {i} has a non-finite transform"
                )));
            }
        }
        for (i, light) in self.lights.iter().enumerate() {
            light
                .validate()
                .map_err(|e| Error::invalid_scene(format!("light {i}: {e}")))?;
        }
        if !rgb_finite(self.environment) {
            return Err(Error::invalid_scene(
                "environment radiance is not finite",
            ));
        }
        Ok(())
    }

    /// Flatten instances into a world-space triangle list with one BVH.
    pub fn flatten(&self) -> Result<FlattenedScene> {
        self.validate()?;
        let mut triangles = Vec::new();
        for instance in &self.instances {
            let mesh = &self.meshes[instance.mesh];
            for tri in mesh.triangles() {
                let material =
                    instance.material.map(|m| m as u32).unwrap_or(tri.material);
                triangles.push(Triangle::new(
                    instance.transform.transform_point(tri.v0),
                    instance.transform.transform_point(tri.v1),
                    instance.transform.transform_point(tri.v2),
                    material,
                ));
            }
        }
        let bvh = Bvh::build(&triangles);
        Ok(FlattenedScene {
            triangles,
            bvh,
            materials: self.materials.iter().map(|m| m.sanitized()).collect(),
            lights: self
                .lights
                .iter()
                .filter(|l| !l.is_black())
                .copied()
                .collect(),
            environment: self.environment,
        })
    }
}

/// A scene flattened into world space, ready to trace.
#[derive(Clone, Debug, Default)]
pub struct FlattenedScene {
    triangles: Vec<Triangle>,
    bvh: Bvh,
    materials: Vec<Material>,
    lights: Vec<Light>,
    environment: Rgb,
}

impl FlattenedScene {
    /// World-space triangles.
    pub fn triangles(&self) -> &[Triangle] {
        &self.triangles
    }

    /// BVH over [`FlattenedScene::triangles`].
    pub fn bvh(&self) -> &Bvh {
        &self.bvh
    }

    /// Sanitised materials.
    pub fn materials(&self) -> &[Material] {
        &self.materials
    }

    /// Lights with non-zero power.
    pub fn lights(&self) -> &[Light] {
        &self.lights
    }

    /// Uniform environment radiance.
    pub fn environment(&self) -> Rgb {
        self.environment
    }

    /// Bounds of the whole scene.
    pub fn bounds(&self) -> Aabb {
        self.bvh.bounds()
    }

    /// Material for a triangle index; falls back to a neutral diffuse.
    pub fn material_for(&self, triangle: u32) -> Material {
        let slot = self
            .triangles
            .get(triangle as usize)
            .map(|t| t.material as usize)
            .unwrap_or(0);
        self.materials.get(slot).copied().unwrap_or_default()
    }

    /// Uniform sample over the unit square, exposed for integrators.
    pub fn sample_disk(u: DVec2) -> DVec2 {
        montrs_math::sampling::concentric_disk(u)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use montrs_math::Quat;

    fn unit_quad() -> Mesh {
        Mesh::new(vec![
            Triangle::new(
                Vec3::new(-0.5, -0.5, 0.0),
                Vec3::new(0.5, -0.5, 0.0),
                Vec3::new(0.5, 0.5, 0.0),
                0,
            ),
            Triangle::new(
                Vec3::new(-0.5, -0.5, 0.0),
                Vec3::new(0.5, 0.5, 0.0),
                Vec3::new(-0.5, 0.5, 0.0),
                0,
            ),
        ])
    }

    #[test]
    fn mesh_validation() {
        let mesh = unit_quad();
        assert_eq!(mesh.len(), 2);
        assert!(!mesh.is_empty());
        assert!(mesh.validate().is_ok());
        let bad = Mesh::new(vec![Triangle::new(
            Vec3::new(f32::NAN, 0.0, 0.0),
            Vec3::zero(),
            Vec3::zero(),
            0,
        )]);
        assert!(bad.validate().is_err());
        assert!(Mesh::default().is_empty());
    }

    #[test]
    fn material_presets_and_sanitising() {
        let d = Material::diffuse(Rgb::new(0.5, 0.5, 0.5));
        assert_eq!(d.roughness, 1.0);
        assert_eq!(d.metallic, 0.0);
        let m = Material::metal(Rgb::new(1.0, 0.8, 0.2), 0.2);
        assert_eq!(m.metallic, 1.0);
        assert_eq!(Material::dielectric(1.5).transmission, 1.0);

        let dirty = Material {
            base_color: Rgb::new(-1.0, f32::NAN, 2.0),
            roughness: 5.0,
            metallic: -1.0,
            emission: Rgb::new(f32::INFINITY, 0.0, 0.0),
            ior: f32::NAN,
            transmission: 9.0,
            coat_weight: 2.0,
            coat_roughness: f32::NAN,
            sheen_weight: -1.0,
            thin_film_thickness: f32::NAN,
            subsurface_radius: Vec3::new(-1.0, f32::NAN, 0.5),
            ..Material::default()
        };
        assert!(dirty.validate().is_err());
        let clean = dirty.sanitized();
        assert!(clean.validate().is_ok());
        assert_eq!(clean.roughness, 1.0);
        assert_eq!(clean.metallic, 0.0);
        assert_eq!(clean.ior, 1.5);
        assert_eq!(clean.base_color.r, 0.0);
        assert_eq!(clean.coat_weight, 1.0);
        assert_eq!(clean.coat_roughness, 0.0);
        assert_eq!(clean.sheen_weight, 0.0);
        assert_eq!(clean.thin_film_thickness, 0.0);
        assert_eq!(clean.subsurface_radius.x, 0.0);

        // Presets and builder helpers stay valid.
        let rich = Material::metal(Rgb::new(1.0, 0.7, 0.3), 0.2)
            .with_coat(0.8, 0.05)
            .with_anisotropy(0.6)
            .with_thin_film(420.0, 1.38);
        assert!(rich.validate().is_ok());
        assert_eq!(rich.coat_weight, 0.8);
        assert_eq!(rich.anisotropy, 0.6);
        assert_eq!(rich.thin_film_thickness, 420.0);
        assert!(Material::fabric(Rgb::new(0.3, 0.5, 0.2)).sheen_weight > 0.0);
        assert!(Material::thin_glass(1.5).thin_walled);
        let with_sheen = Material::diffuse(Rgb::new(0.5, 0.5, 0.5))
            .with_sheen(0.4, 0.6, Rgb::WHITE)
            .with_fuzz(0.2, 0.5)
            .with_subsurface(0.3, Vec3::new(1.0, 0.5, 0.5))
            .with_diffuse_roughness(0.5)
            .with_specular(0.5, Rgb::new(0.9, 0.9, 1.0));
        assert!(with_sheen.validate().is_ok());
        assert_eq!(with_sheen.fuzz_weight, 0.2);
        assert_eq!(with_sheen.subsurface_weight, 0.3);
        assert_eq!(with_sheen.specular_weight, 0.5);
        // Fingerprints change when any field changes.
        let mut a = Vec::new();
        let mut b = Vec::new();
        Material::default().hash_into(&mut a);
        Material::default().with_coat(1.0, 0.1).hash_into(&mut b);
        assert_ne!(a, b);
        assert_eq!(a.len(), 39 * 4 + 1);
    }

    #[test]
    fn lights_power_and_validation() {
        let point = Light::Point {
            position: Vec3::zero(),
            intensity: Rgb::new(1.0, 1.0, 1.0),
        };
        assert!(point.power() > 0.0);
        assert!(!point.is_black());
        let black = Light::Point {
            position: Vec3::zero(),
            intensity: Rgb::BLACK,
        };
        assert!(black.is_black());
        let bad = Light::Distant {
            direction: Vec3::new(f32::NAN, 0.0, 0.0),
            radiance: Rgb::WHITE,
            angular_radius: 0.0,
        };
        assert!(bad.validate().is_err());
        let area = Light::Area {
            position: Vec3::zero(),
            u: Vec3::new(1.0, 0.0, 0.0),
            v: Vec3::new(0.0, 1.0, 0.0),
            radiance: Rgb::WHITE,
        };
        assert!(area.power() > 0.0);
    }

    #[test]
    fn scene_validation_catches_bad_references() {
        let mut scene = RenderScene::new();
        scene.add_mesh(unit_quad());
        scene.add_material(Material::default());
        scene.add_instance(Instance {
            mesh: 5,
            transform: Transform32::identity(),
            material: None,
        });
        assert!(scene.validate().is_err());

        let mut scene = RenderScene::new();
        let mesh = scene.add_mesh(unit_quad());
        scene.add_instance(Instance {
            mesh,
            transform: Transform32::identity(),
            material: Some(3),
        });
        assert!(scene.validate().is_err());
    }

    #[test]
    fn flatten_transforms_and_filters_lights() {
        let mut scene = RenderScene::new();
        let mesh = scene.add_mesh(unit_quad());
        scene.add_material(Material::diffuse(Rgb::new(0.2, 0.4, 0.6)));
        scene.add_instance(Instance {
            mesh,
            transform: Transform32 {
                translation: Vec3::new(0.0, 0.0, 2.0),
                rotation: Quat::identity(),
                scale: Vec3::new(2.0, 2.0, 1.0),
            },
            material: Some(0),
        });
        scene.add_light(Light::Point {
            position: Vec3::new(0.0, 1.0, 0.0),
            intensity: Rgb::WHITE,
        });
        scene.add_light(Light::Point {
            position: Vec3::zero(),
            intensity: Rgb::BLACK,
        });
        scene.set_environment(Rgb::new(0.1, 0.1, 0.1));

        let flat = scene.flatten().expect("valid");
        assert_eq!(flat.triangles().len(), 2);
        assert_eq!(flat.lights().len(), 1);
        assert!(flat.triangles().iter().all(|t| t.material == 0));
        let bounds = flat.bounds();
        assert!((bounds.min.z - 2.0).abs() < 1e-5);
        assert!((bounds.max.x - 1.0).abs() < 1e-5);
        assert_eq!(flat.material_for(0).base_color.g, 0.4);
        assert_eq!(flat.environment().r, 0.1);
    }

    #[test]
    fn material_for_unknown_triangle_is_default() {
        let flat = FlattenedScene::default();
        assert_eq!(flat.material_for(99), Material::default());
    }
}
