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

//! Small procedural mesh builder used by the built-in demo scenes.
//!
//! Everything is emitted directly in world space into one triangle soup with
//! per-triangle material slots. That keeps each demo to a single mesh and a
//! single BVH, which is what makes the preview renders cheap enough to run in
//! tests.

use crate::{
    bvh::Triangle,
    error::Result,
    scene::{Instance, Light, Material, Mesh, RenderScene},
};
use montrs_math::{Rgb, Transform32, Vec3};

const PI: f32 = core::f32::consts::PI;
const TAU: f32 = core::f32::consts::TAU;

/// Fluent-ish accumulator for one demo scene.
#[derive(Debug, Default)]
pub struct SceneBuilder {
    materials: Vec<Material>,
    triangles: Vec<Triangle>,
    lights: Vec<Light>,
    environment: Rgb,
}

fn rgb(color: [f32; 3]) -> Rgb {
    Rgb::new(color[0], color[1], color[2])
}

/// Two rings of a tube: the centres and radii at each end.
#[derive(Clone, Copy, Debug)]
struct Tube {
    a: Vec3,
    b: Vec3,
    r_a: f32,
    r_b: f32,
}

impl Tube {
    fn emit(
        &self,
        segments: u32,
        mat: u32,
        caps: bool,
        out: &mut Vec<Triangle>,
    ) {
        let (a, b, r_a, r_b) = (self.a, self.b, self.r_a, self.r_b);
        let Some((u, v)) = basis(b - a) else {
            return;
        };
        let ring = |center: Vec3, r: f32, k: u32| {
            let angle = k as f32 / segments as f32 * TAU;
            center + u * (angle.cos() * r) + v * (angle.sin() * r)
        };
        for i in 0..segments {
            let a1 = ring(a, r_a, i);
            let a2 = ring(a, r_a, i + 1);
            let b1 = ring(b, r_b, i);
            let b2 = ring(b, r_b, i + 1);
            if r_b > 1.0e-5 {
                out.push(Triangle::new(a1, b1, b2, mat));
                out.push(Triangle::new(a1, b2, a2, mat));
            } else {
                out.push(Triangle::new(a1, b, a2, mat));
            }
            if caps && r_a > 1.0e-5 {
                out.push(Triangle::new(a, a2, a1, mat));
            }
            if caps && r_b > 1.0e-5 {
                out.push(Triangle::new(b, b1, b2, mat));
            }
        }
    }
}

fn basis(axis: Vec3) -> Option<(Vec3, Vec3)> {
    let n = axis.try_normalize()?;
    let helper = if n.x.abs() < 0.9 {
        Vec3::new(1.0, 0.0, 0.0)
    } else {
        Vec3::new(0.0, 1.0, 0.0)
    };
    let u = n.cross(helper).try_normalize()?;
    let v = n.cross(u);
    Some((u, v))
}

impl SceneBuilder {
    /// Empty builder with a black environment.
    pub fn new() -> Self {
        Self::default()
    }

    /// Register a material and return its slot.
    pub fn material(&mut self, material: Material) -> u32 {
        self.materials.push(material);
        (self.materials.len() - 1) as u32
    }

    /// Diffuse material with a custom roughness.
    pub fn diffuse(&mut self, color: [f32; 3], roughness: f32) -> u32 {
        self.material(Material {
            base_color: rgb(color),
            roughness,
            ..Material::default()
        })
    }

    /// Metal with the given base colour and roughness.
    pub fn metal(&mut self, color: [f32; 3], roughness: f32) -> u32 {
        self.material(Material::metal(rgb(color), roughness))
    }

    /// Glossy dielectric with the given base colour, roughness and IOR.
    pub fn glossy(&mut self, color: [f32; 3], roughness: f32, ior: f32) -> u32 {
        self.material(Material {
            base_color: rgb(color),
            roughness,
            ior,
            ..Material::default()
        })
    }

    /// Emissive material with the given radiance.
    pub fn emissive(&mut self, radiance: [f32; 3]) -> u32 {
        self.material(Material::emissive(rgb(radiance)))
    }

    /// Clear glass (smooth dielectric).
    pub fn glass(&mut self, ior: f32) -> u32 {
        self.material(Material::dielectric(ior))
    }

    /// Clear glass with a tinted transmission colour.
    pub fn tinted_glass(&mut self, color: [f32; 3], ior: f32) -> u32 {
        self.material(Material {
            base_color: rgb(color),
            ..Material::dielectric(ior)
        })
    }

    /// Thin-walled glass: reflects and transmits straight through.
    pub fn thin_glass(&mut self, ior: f32) -> u32 {
        self.material(Material::thin_glass(ior))
    }

    /// Glossy surface under a clear coat (varnish, lacquer, enamel).
    pub fn varnish(
        &mut self,
        color: [f32; 3],
        roughness: f32,
        coat: f32,
    ) -> u32 {
        self.material(
            Material {
                base_color: rgb(color),
                roughness,
                ..Material::default()
            }
            .with_coat(coat, 0.04),
        )
    }

    /// Woven fabric with sheen and fuzz.
    pub fn fabric(&mut self, color: [f32; 3]) -> u32 {
        self.material(Material::fabric(rgb(color)))
    }

    /// Brushed metal with anisotropic highlights.
    pub fn brushed_metal(
        &mut self,
        color: [f32; 3],
        roughness: f32,
        anisotropy: f32,
    ) -> u32 {
        self.material(
            Material::metal(rgb(color), roughness).with_anisotropy(anisotropy),
        )
    }

    /// Iridescent thin-film material (oil, soap, anodised metal).
    pub fn iridescent(
        &mut self,
        color: [f32; 3],
        roughness: f32,
        thickness_nm: f32,
    ) -> u32 {
        self.material(Material {
            base_color: rgb(color),
            roughness,
            thin_film_thickness: thickness_nm,
            thin_film_ior: 1.38,
            ..Material::default()
        })
    }

    /// Add a light.
    pub fn light(&mut self, light: Light) {
        self.lights.push(light);
    }

    /// Set the uniform environment radiance.
    pub fn environment(&mut self, radiance: [f32; 3]) {
        self.environment = rgb(radiance);
    }

    /// Emit a single triangle with the given material slot.
    pub fn triangle(&mut self, a: Vec3, b: Vec3, c: Vec3, mat: u32) {
        self.triangles.push(Triangle::new(a, b, c, mat));
    }

    /// Emit a quad as two triangles.
    pub fn quad(&mut self, a: Vec3, b: Vec3, c: Vec3, d: Vec3, mat: u32) {
        self.triangle(a, b, c, mat);
        self.triangle(a, c, d, mat);
    }

    /// Axis-aligned box between `min` and `max`.
    pub fn box_min_max(&mut self, min: Vec3, max: Vec3, mat: u32) {
        let (x0, y0, z0) = (min.x, min.y, min.z);
        let (x1, y1, z1) = (max.x, max.y, max.z);
        let p = |x: f32, y: f32, z: f32| Vec3::new(x, y, z);
        self.quad(
            p(x0, y0, z1),
            p(x1, y0, z1),
            p(x1, y1, z1),
            p(x0, y1, z1),
            mat,
        );
        self.quad(
            p(x1, y0, z0),
            p(x0, y0, z0),
            p(x0, y1, z0),
            p(x1, y1, z0),
            mat,
        );
        self.quad(
            p(x0, y1, z1),
            p(x1, y1, z1),
            p(x1, y1, z0),
            p(x0, y1, z0),
            mat,
        );
        self.quad(
            p(x0, y0, z0),
            p(x1, y0, z0),
            p(x1, y0, z1),
            p(x0, y0, z1),
            mat,
        );
        self.quad(
            p(x1, y0, z1),
            p(x1, y0, z0),
            p(x1, y1, z0),
            p(x1, y1, z1),
            mat,
        );
        self.quad(
            p(x0, y0, z0),
            p(x0, y0, z1),
            p(x0, y1, z1),
            p(x0, y1, z0),
            mat,
        );
    }

    /// Axis-aligned box from its centre and half extents.
    pub fn box_center(&mut self, center: Vec3, half: Vec3, mat: u32) {
        self.box_min_max(center - half, center + half, mat);
    }

    /// Horizontal floor rectangle at height `y`.
    pub fn floor(
        &mut self,
        y: f32,
        x0: f32,
        x1: f32,
        z0: f32,
        z1: f32,
        mat: u32,
    ) {
        self.quad(
            Vec3::new(x0, y, z0),
            Vec3::new(x1, y, z0),
            Vec3::new(x1, y, z1),
            Vec3::new(x0, y, z1),
            mat,
        );
    }

    /// Emissive panel (or any quad) from a centre and two half-extent axes.
    pub fn panel(&mut self, center: Vec3, u: Vec3, v: Vec3, mat: u32) {
        self.quad(
            center - u - v,
            center + u - v,
            center + u + v,
            center - u + v,
            mat,
        );
    }

    /// Ellipsoid with the given radii, tessellated 64 x 40.
    pub fn ellipsoid(&mut self, center: Vec3, radii: Vec3, mat: u32) {
        let segments = 64u32;
        let rings = 40u32;
        let point = |theta: f32, phi: f32| {
            Vec3::new(
                center.x + radii.x * theta.sin() * phi.cos(),
                center.y + radii.y * theta.cos(),
                center.z + radii.z * theta.sin() * phi.sin(),
            )
        };
        for i in 0..rings {
            let t1 = i as f32 / rings as f32 * PI;
            let t2 = (i + 1) as f32 / rings as f32 * PI;
            for j in 0..segments {
                let p1 = j as f32 / segments as f32 * TAU;
                let p2 = (j + 1) as f32 / segments as f32 * TAU;
                let a = point(t1, p1);
                let b = point(t2, p1);
                let c = point(t2, p2);
                let d = point(t1, p2);
                if i + 1 < rings {
                    self.triangle(a, b, c, mat);
                }
                if i > 0 {
                    self.triangle(a, c, d, mat);
                }
            }
        }
    }

    /// Sphere of the given radius.
    pub fn sphere(&mut self, center: Vec3, radius: f32, mat: u32) {
        self.ellipsoid(center, Vec3::splat(radius), mat);
    }

    /// Sphere whose latitude rings cycle through the given material slots.
    pub fn sphere_bands(&mut self, center: Vec3, radius: f32, bands: &[u32]) {
        if bands.is_empty() {
            return;
        }
        let segments = 64u32;
        let rings = 40u32;
        let point = |theta: f32, phi: f32| {
            Vec3::new(
                center.x + radius * theta.sin() * phi.cos(),
                center.y + radius * theta.cos(),
                center.z + radius * theta.sin() * phi.sin(),
            )
        };
        for i in 0..rings {
            let mat = bands[(i as usize) % bands.len()];
            let t1 = i as f32 / rings as f32 * PI;
            let t2 = (i + 1) as f32 / rings as f32 * PI;
            for j in 0..segments {
                let p1 = j as f32 / segments as f32 * TAU;
                let p2 = (j + 1) as f32 / segments as f32 * TAU;
                let a = point(t1, p1);
                let b = point(t2, p1);
                let c = point(t2, p2);
                let d = point(t1, p2);
                if i + 1 < rings {
                    self.triangle(a, b, c, mat);
                }
                if i > 0 {
                    self.triangle(a, c, d, mat);
                }
            }
        }
    }

    fn tube(&mut self, tube: Tube, segments: u32, mat: u32, caps: bool) {
        tube.emit(segments, mat, caps, &mut self.triangles);
    }

    /// Frustum (or cone when `r_b` is zero) between two points.
    pub fn frustum(
        &mut self,
        a: Vec3,
        b: Vec3,
        r_a: f32,
        r_b: f32,
        segments: u32,
        mat: u32,
    ) {
        self.tube(Tube { a, b, r_a, r_b }, segments, mat, true);
    }

    /// Cylinder between two points.
    pub fn cylinder(&mut self, a: Vec3, b: Vec3, radius: f32, mat: u32) {
        self.frustum(a, b, radius, radius, 40, mat);
    }

    /// Cone from a base circle at `a` to the apex at `b`.
    pub fn cone(&mut self, a: Vec3, b: Vec3, radius: f32, mat: u32) {
        self.frustum(a, b, radius, 0.0, 40, mat);
    }

    /// One curved hair/fur strand from `base` along `dir`, bending by `droop`.
    pub fn strand(
        &mut self,
        base: Vec3,
        dir: Vec3,
        length: f32,
        droop: Vec3,
        radius: f32,
        mat: u32,
    ) {
        let Some(d) = dir.try_normalize() else {
            return;
        };
        let mid = base + d * (length * 0.5) + droop * 0.3;
        let tip = base + d * length + droop;
        self.tube(
            Tube {
                a: base,
                b: mid,
                r_a: radius,
                r_b: radius * 0.8,
            },
            5,
            mat,
            false,
        );
        self.tube(
            Tube {
                a: mid,
                b: tip,
                r_a: radius * 0.8,
                r_b: radius * 0.35,
            },
            5,
            mat,
            false,
        );
    }

    /// Torus centred at `center` around `axis`.
    pub fn torus(
        &mut self,
        center: Vec3,
        axis: Vec3,
        major: f32,
        minor: f32,
        mat: u32,
    ) {
        let Some((u, v)) = basis(axis) else {
            return;
        };
        let Some(n) = axis.try_normalize() else {
            return;
        };
        let segments = 48u32;
        let tube = 16u32;
        let point = |i: u32, j: u32| {
            let a = i as f32 / segments as f32 * TAU;
            let t = j as f32 / tube as f32 * TAU;
            let radial = u * a.cos() + v * a.sin();
            center + radial * (major + minor * t.cos()) + n * (minor * t.sin())
        };
        for i in 0..segments {
            for j in 0..tube {
                let p00 = point(i, j);
                let p10 = point(i + 1, j);
                let p11 = point(i + 1, j + 1);
                let p01 = point(i, j + 1);
                self.triangle(p00, p10, p11, mat);
                self.triangle(p00, p11, p01, mat);
            }
        }
    }

    /// Wavy cloth sheet centred on `center` spanning `half_u` and `half_v`.
    pub fn cloth(
        &mut self,
        center: Vec3,
        half_u: Vec3,
        half_v: Vec3,
        waves: f32,
        mat: u32,
    ) {
        let cells = 28u32;
        let lift = Vec3::new(0.0, 1.0, 0.0);
        let point = |i: u32, j: u32| {
            let s = i as f32 / cells as f32 * 2.0 - 1.0;
            let t = j as f32 / cells as f32 * 2.0 - 1.0;
            let ripple = (s * 7.0).sin() * (t * 5.0).cos() * waves;
            let edge = (1.0 - s * s).max(0.0) * (1.0 - t * t).max(0.0);
            center + half_u * s + half_v * t + lift * (ripple + edge * 0.04)
        };
        for i in 0..cells {
            for j in 0..cells {
                let a = point(i, j);
                let b = point(i + 1, j);
                let c = point(i + 1, j + 1);
                let d = point(i, j + 1);
                self.quad(a, b, c, d, mat);
            }
        }
    }

    /// Finalise the scene: one mesh, one identity instance, all lights.
    pub fn finish(self) -> Result<RenderScene> {
        let mut scene = RenderScene::new();
        for material in self.materials {
            scene.add_material(material);
        }
        let mesh = scene.add_mesh(Mesh::new(self.triangles));
        scene.add_instance(Instance {
            mesh,
            transform: Transform32::identity(),
            material: None,
        });
        for light in self.lights {
            scene.add_light(light);
        }
        scene.set_environment(self.environment);
        scene.validate()?;
        Ok(scene)
    }
}
