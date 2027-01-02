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

//! Progressive path tracing on the CPU: the reference integrator every other
//! backend is validated against.
//!
//! Features: next-event estimation with power-heuristic MIS, cosine/GGX BSDF
//! sampling, smooth dielectrics, thin-lens depth of field, Russian roulette
//! and firefly clamping. Sampling is a pure function of
//! `(pixel, sample index, seed)`, so tiles can be rendered in any order and
//! the result is bit-identical.

use crate::{
    bvh::Hit,
    camera::{Camera, Ray},
    error::{Error, Result},
    image::{FrameBuffer, LinearRgba},
    scene::{FlattenedScene, Light},
    surface::{Bsdf, StandardSurface, to_tangent, to_world},
};
use montrs_math::{DVec2, Rgb, Vec3, rng::Pcg32, sampling::concentric_disk};

/// Integrator settings.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PathTraceConfig {
    /// Maximum path length in bounces.
    pub max_bounces: u32,
    /// Bounces before Russian roulette starts.
    pub min_bounces: u32,
    /// Firefly clamp on per-sample radiance (zero disables clamping).
    pub clamp_radiance: f32,
    /// Seed mixed into every per-pixel sample stream.
    pub seed: u32,
    /// Enable next-event estimation.
    pub next_event_estimation: bool,
}

impl Default for PathTraceConfig {
    fn default() -> Self {
        Self {
            max_bounces: 8,
            min_bounces: 3,
            clamp_radiance: 50.0,
            seed: 1,
            next_event_estimation: true,
        }
    }
}

/// Directional weight applied to the scene's uniform environment radiance so
/// open backgrounds read as a sky: bright overhead, a soft warm horizon band
/// and a darker ground bounce. Multiply-only, so a black environment stays
/// black.
fn sky_weight(dir: Vec3) -> Rgb {
    let up = dir
        .try_normalize()
        .map(|d| d.y)
        .unwrap_or(0.0)
        .clamp(-1.0, 1.0);
    let gradient = 0.35 + 0.65 * (up + 1.0) * 0.5;
    let horizon = (1.0 - up.abs()).powi(4) * 0.22;
    Rgb::new(
        gradient + horizon * 1.10,
        gradient + horizon,
        gradient + horizon * 0.82,
    )
}

/// The CPU reference path tracer.
#[derive(Clone, Debug)]
pub struct PathTracer {
    scene: FlattenedScene,
    config: PathTraceConfig,
}

impl PathTracer {
    /// Build a tracer over a flattened scene.
    pub fn new(scene: FlattenedScene, config: PathTraceConfig) -> Self {
        Self { scene, config }
    }

    /// The scene being traced.
    pub fn scene(&self) -> &FlattenedScene {
        &self.scene
    }

    /// The integrator settings.
    pub fn config(&self) -> &PathTraceConfig {
        &self.config
    }

    /// Render one sample per pixel into a new frame.
    pub fn render_sample(
        &self,
        camera: &Camera,
        width: usize,
        height: usize,
        sample: u32,
    ) -> Result<FrameBuffer> {
        let mut frame = FrameBuffer::new(width, height)?;
        self.render_tile(
            camera,
            Tile::new(0, 0, width, height),
            sample,
            &mut frame,
        )?;
        Ok(frame)
    }

    /// Render one sample per pixel for `tile`.
    pub fn render_tile(
        &self,
        camera: &Camera,
        tile: Tile,
        sample: u32,
        out: &mut FrameBuffer,
    ) -> Result<()> {
        camera.validate()?;
        let (x0, y0, x1, y1) = (tile.x0, tile.y0, tile.x1, tile.y1);
        if x1 > out.width() || y1 > out.height() || x0 > x1 || y0 > y1 {
            return Err(Error::invalid_target(format!(
                "tile [{x0},{x1})x[{y0},{y1}) does not fit {}x{}",
                out.width(),
                out.height()
            )));
        }
        for y in y0..y1 {
            for x in x0..x1 {
                let radiance = self.sample_pixel(
                    camera,
                    x,
                    y,
                    out.width(),
                    out.height(),
                    sample,
                );
                out.set(
                    x,
                    y,
                    LinearRgba::new(radiance.r, radiance.g, radiance.b, 1.0),
                );
            }
        }
        Ok(())
    }

    /// Trace one sample for one pixel.
    pub fn sample_pixel(
        &self,
        camera: &Camera,
        x: usize,
        y: usize,
        width: usize,
        height: usize,
        sample: u32,
    ) -> Rgb {
        let mut rng = Pcg32::new(pixel_seed(x, y, sample, self.config.seed), 1);
        let jitter = DVec2::new(rng.next_f64(), rng.next_f64());
        let Some((u, v)) = Camera::pixel_uv(x, y, width, height, jitter) else {
            return Rgb::BLACK;
        };
        let lens = concentric_disk(DVec2::new(rng.next_f64(), rng.next_f64()));
        let Some(ray) = camera.ray(u, v, lens) else {
            return Rgb::BLACK;
        };
        self.radiance(ray, &mut rng)
    }

    /// Trace a single ray with an explicit seed. Baking and tooling use this
    /// to gather radiance at arbitrary surface points.
    pub fn trace(&self, ray: Ray, seed: u64) -> Rgb {
        let mut rng = Pcg32::new(seed, 1);
        self.radiance(ray, &mut rng)
    }

    fn radiance(&self, ray: Ray, rng: &mut Pcg32) -> Rgb {
        let mut throughput = Rgb::WHITE;
        let mut ray = ray;
        let mut last_delta = true;
        let mut radiance = Rgb::BLACK;
        for depth in 0..self.config.max_bounces.max(1) {
            let hit = self.scene.bvh().intersect(
                self.scene.triangles(),
                ray.origin,
                ray.dir,
                1e-4,
                f32::INFINITY,
            );
            let Some(hit) = hit else {
                let env = scale(self.scene.environment(), sky_weight(ray.dir));
                radiance = radiance + scale(throughput, env);
                break;
            };
            let material = self.scene.material_for(hit.triangle);
            if (depth == 0 || last_delta) && material.emission.luminance() > 0.0
            {
                radiance = radiance + scale(throughput, material.emission);
            }
            let Some(geometric_normal) =
                self.scene.triangles()[hit.triangle as usize].unit_normal()
            else {
                break;
            };
            let entering = ray.dir.dot(geometric_normal) < 0.0;
            let normal = if entering {
                geometric_normal
            } else {
                -geometric_normal
            };
            let hit_point = ray.at(hit.t);
            let wo_world = -ray.dir;
            let Some(wo) = to_tangent(wo_world, normal) else {
                break;
            };
            if wo.z <= 0.0 {
                break;
            }
            let surface =
                StandardSurface::from_material(&material).with_side(entering);
            let origin = hit_point + normal * 1e-4;

            if self.config.next_event_estimation
                && !surface.is_delta()
                && let Some(direct) =
                    self.direct_light(origin, normal, &surface, wo, rng)
            {
                radiance = radiance + scale(throughput, direct);
            }

            let u = DVec2::new(rng.next_f64(), rng.next_f64());
            let Some(sample) = surface.sample(wo, u) else {
                break;
            };
            let Some(wi_world) = to_world(sample.wi, normal) else {
                break;
            };
            let wi_world = wi_world.try_normalize().unwrap_or(wi_world);
            throughput = scale(throughput, sample.weight);
            if !throughput.is_finite() || throughput.luminance() <= 0.0 {
                break;
            }
            last_delta = sample.is_delta;
            ray = Ray::new(origin, wi_world);

            if depth + 1 >= self.config.min_bounces {
                let survival = throughput.luminance().clamp(0.05, 0.95);
                if rng.next_f64() > survival as f64 {
                    break;
                }
                throughput = throughput * (1.0 / survival);
            }
        }
        clamp_rgb(radiance, self.config.clamp_radiance)
    }

    fn direct_light(
        &self,
        origin: Vec3,
        normal: Vec3,
        surface: &StandardSurface,
        wo: Vec3,
        rng: &mut Pcg32,
    ) -> Option<Rgb> {
        let lights = self.scene.lights();
        if lights.is_empty() {
            return None;
        }
        let index = rng.next_bounded(lights.len() as u32)? as usize;
        let light = &lights[index];
        let pdf_pick = 1.0 / lights.len() as f32;
        let (position, radiance, light_normal, area) = match light {
            Light::Point {
                position,
                intensity,
            } => {
                let to_light = *position - origin;
                let dist_sq = to_light.length_squared();
                let dist = dist_sq.sqrt();
                if dist <= 0.0 {
                    return None;
                }
                let dir = to_light / dist;
                let cos = dir.dot(normal);
                if cos <= 0.0 {
                    return None;
                }
                if self.scene.bvh().occluded(
                    self.scene.triangles(),
                    origin,
                    dir,
                    1e-4,
                    dist - 1e-3,
                ) {
                    return None;
                }
                let wi = to_tangent(dir, normal)?;
                let f = surface.eval(wo, wi);
                return Some(Rgb::new(
                    f.r * cos * intensity.r / dist_sq / pdf_pick,
                    f.g * cos * intensity.g / dist_sq / pdf_pick,
                    f.b * cos * intensity.b / dist_sq / pdf_pick,
                ));
            }
            Light::Distant {
                direction,
                radiance,
                angular_radius,
            } => {
                let dir = (-*direction).try_normalize()?;
                let dir = if *angular_radius > 0.0 {
                    let disk = concentric_disk(DVec2::new(
                        rng.next_f64(),
                        rng.next_f64(),
                    ));
                    let (t, b) = crate::surface::orthonormal_basis(dir)?;
                    (dir + t * (disk.x as f32 * *angular_radius)
                        + b * (disk.y as f32 * *angular_radius))
                        .try_normalize()?
                } else {
                    dir
                };
                let cos = dir.dot(normal);
                if cos <= 0.0 {
                    return None;
                }
                if self.scene.bvh().occluded(
                    self.scene.triangles(),
                    origin,
                    dir,
                    1e-4,
                    f32::INFINITY,
                ) {
                    return None;
                }
                let wi = to_tangent(dir, normal)?;
                let f = surface.eval(wo, wi);
                let pdf_bsdf = surface.pdf(wo, wi);
                let weight = if *angular_radius > 0.0 {
                    mis_weight(pdf_pick, pdf_bsdf)
                } else {
                    1.0
                };
                return Some(Rgb::new(
                    f.r * cos * radiance.r * weight / pdf_pick,
                    f.g * cos * radiance.g * weight / pdf_pick,
                    f.b * cos * radiance.b * weight / pdf_pick,
                ));
            }
            Light::Area {
                position,
                u,
                v,
                radiance,
            } => {
                let area = 4.0 * u.cross(*v).length();
                if area <= 0.0 {
                    return None;
                }
                let a = rng.next_f64() as f32 * 2.0 - 1.0;
                let b = rng.next_f64() as f32 * 2.0 - 1.0;
                let p = *position + *u * a + *v * b;
                let light_normal = u.cross(*v).try_normalize()?;
                (p, *radiance, light_normal, area)
            }
        };
        let to_light = position - origin;
        let dist_sq = to_light.length_squared();
        let dist = dist_sq.sqrt();
        if dist <= 0.0 {
            return None;
        }
        let dir = to_light / dist;
        let cos_surface = dir.dot(normal);
        let cos_light = -dir.dot(light_normal);
        if cos_surface <= 0.0 || cos_light <= 0.0 {
            return None;
        }
        if self.scene.bvh().occluded(
            self.scene.triangles(),
            origin,
            dir,
            1e-4,
            dist - 1e-3,
        ) {
            return None;
        }
        let pdf_solid = pdf_pick * dist_sq / (area * cos_light);
        let wi = to_tangent(dir, normal)?;
        let f = surface.eval(wo, wi);
        let pdf_bsdf = surface.pdf(wo, wi);
        let weight = mis_weight(pdf_solid, pdf_bsdf);
        let scale_factor = weight * cos_surface / pdf_solid;
        Some(Rgb::new(
            f.r * radiance.r * scale_factor,
            f.g * radiance.g * scale_factor,
            f.b * radiance.b * scale_factor,
        ))
    }
}

fn mis_weight(pdf_a: f32, pdf_b: f32) -> f32 {
    if pdf_a <= 0.0 {
        return 0.0;
    }
    if pdf_b <= 0.0 {
        return 1.0;
    }
    let a = pdf_a * pdf_a;
    let b = pdf_b * pdf_b;
    a / (a + b)
}

fn scale(a: Rgb, b: Rgb) -> Rgb {
    Rgb::new(a.r * b.r, a.g * b.g, a.b * b.b)
}

fn clamp_rgb(c: Rgb, limit: f32) -> Rgb {
    if limit <= 0.0 {
        return c;
    }
    let lum = c.luminance();
    if !lum.is_finite() {
        return Rgb::BLACK;
    }
    if lum > limit {
        let k = limit / lum;
        Rgb::new(c.r * k, c.g * k, c.b * k)
    } else {
        c
    }
}

/// A half-open pixel rectangle `[x0, x1) x [y0, y1)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Tile {
    /// First column.
    pub x0: usize,
    /// First row.
    pub y0: usize,
    /// One past the last column.
    pub x1: usize,
    /// One past the last row.
    pub y1: usize,
}

impl Tile {
    /// Build a tile.
    pub const fn new(x0: usize, y0: usize, x1: usize, y1: usize) -> Self {
        Self { x0, y0, x1, y1 }
    }

    /// Width in pixels.
    pub fn width(&self) -> usize {
        self.x1.saturating_sub(self.x0)
    }

    /// Height in pixels.
    pub fn height(&self) -> usize {
        self.y1.saturating_sub(self.y0)
    }

    /// `true` when the tile covers no pixels.
    pub fn is_empty(&self) -> bool {
        self.width() == 0 || self.height() == 0
    }
}

/// Deterministic per-pixel, per-sample seed.
pub fn pixel_seed(x: usize, y: usize, sample: u32, seed: u32) -> u64 {
    let mut h: u64 = 0x9E37_79B9_7F4A_7C15;
    for value in [x as u64, y as u64, sample as u64, seed as u64] {
        h ^= value.wrapping_mul(0xD6E8_FEB8_6659_FD93);
        h = h.rotate_left(27).wrapping_mul(0x1656_67B1_9E37_79F9);
    }
    h ^ (h >> 31)
}

/// Trace a single ray against the scene; used by tests and tooling.
pub fn closest_hit(scene: &FlattenedScene, ray: Ray) -> Option<Hit> {
    scene.bvh().intersect(
        scene.triangles(),
        ray.origin,
        ray.dir,
        1e-4,
        f32::INFINITY,
    )
}

/// Schlick Fresnel re-exported for tooling and tests.
pub use crate::surface::fresnel_schlick as path_fresnel;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        bvh::Triangle,
        scene::{Instance, Material, Mesh, RenderScene},
    };
    use montrs_math::Transform32;

    fn cornell() -> RenderScene {
        let mut scene = RenderScene::new();
        let floor = scene.add_mesh(Mesh::new(vec![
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
            mesh: floor,
            transform: Transform32::identity(),
            material: Some(0),
        });
        scene.add_light(Light::Point {
            position: Vec3::new(0.0, 0.0, 2.0),
            intensity: Rgb::new(20.0, 20.0, 20.0),
        });
        scene.set_environment(Rgb::new(0.05, 0.05, 0.05));
        scene
    }

    fn camera() -> Camera {
        Camera::new(
            Vec3::new(0.0, 0.0, 4.0),
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(0.0, 1.0, 0.0),
            core::f32::consts::FRAC_PI_3,
            1.0,
        )
        .unwrap()
    }

    #[test]
    fn pixel_seed_is_stable_and_distinct() {
        assert_eq!(pixel_seed(1, 2, 3, 4), pixel_seed(1, 2, 3, 4));
        assert_ne!(pixel_seed(1, 2, 3, 4), pixel_seed(2, 1, 3, 4));
        assert_ne!(pixel_seed(1, 2, 3, 4), pixel_seed(1, 2, 4, 4));
        assert_ne!(pixel_seed(1, 2, 3, 4), pixel_seed(1, 2, 3, 5));
    }

    #[test]
    fn render_is_deterministic() {
        let tracer = PathTracer::new(
            cornell().flatten().unwrap(),
            PathTraceConfig::default(),
        );
        let a = tracer.render_sample(&camera(), 8, 8, 0).unwrap();
        let b = tracer.render_sample(&camera(), 8, 8, 0).unwrap();
        assert_eq!(a.hash(), b.hash());
        let c = tracer.render_sample(&camera(), 8, 8, 1).unwrap();
        assert_ne!(a.hash(), c.hash());
    }

    #[test]
    fn lit_scene_is_brighter_than_dark() {
        let mut dark = cornell();
        dark.set_environment(Rgb::BLACK);
        let tracer = PathTracer::new(
            dark.flatten().unwrap(),
            PathTraceConfig::default(),
        );
        let frame = tracer.render_sample(&camera(), 8, 8, 0).unwrap();
        let centre = frame.get(4, 4).unwrap();
        assert!(centre.r > 0.0, "centre pixel was black");
        assert!(frame.is_finite());
    }

    #[test]
    fn tile_rendering_matches_full_frame() {
        let tracer = PathTracer::new(
            cornell().flatten().unwrap(),
            PathTraceConfig::default(),
        );
        let full = tracer.render_sample(&camera(), 8, 8, 3).unwrap();
        let mut tiled = FrameBuffer::new(8, 8).unwrap();
        tracer
            .render_tile(&camera(), Tile::new(0, 0, 4, 8), 3, &mut tiled)
            .unwrap();
        tracer
            .render_tile(&camera(), Tile::new(4, 0, 8, 8), 3, &mut tiled)
            .unwrap();
        assert_eq!(full.hash(), tiled.hash());
        assert_eq!(Tile::new(0, 0, 4, 8).width(), 4);
        assert!(Tile::new(2, 2, 2, 2).is_empty());
    }

    #[test]
    fn rejects_tiles_outside_the_target() {
        let tracer = PathTracer::new(
            cornell().flatten().unwrap(),
            PathTraceConfig::default(),
        );
        let mut frame = FrameBuffer::new(4, 4).unwrap();
        assert!(
            tracer
                .render_tile(&camera(), Tile::new(0, 0, 8, 8), 0, &mut frame)
                .is_err()
        );
        assert!(
            tracer
                .render_tile(&camera(), Tile::new(2, 2, 1, 1), 0, &mut frame)
                .is_err()
        );
    }

    #[test]
    fn mis_weights_are_bounded() {
        assert_eq!(mis_weight(0.0, 1.0), 0.0);
        assert_eq!(mis_weight(1.0, 0.0), 1.0);
        assert!((mis_weight(1.0, 1.0) - 0.5).abs() < 1e-6);
        assert!(mis_weight(3.0, 1.0) > 0.5);
    }

    #[test]
    fn firefly_clamp_limits_radiance() {
        let clamped = clamp_rgb(Rgb::new(1000.0, 1000.0, 1000.0), 50.0);
        assert!((clamped.luminance() - 50.0).abs() < 1e-3);
        assert_eq!(clamp_rgb(Rgb::new(1.0, 1.0, 1.0), 50.0).r, 1.0);
        assert_eq!(clamp_rgb(Rgb::new(f32::NAN, 0.0, 0.0), 50.0), Rgb::BLACK);
        assert_eq!(clamp_rgb(Rgb::new(1e9, 0.0, 0.0), 0.0).r, 1e9);
    }

    #[test]
    fn closest_hit_finds_the_floor() {
        let flat = cornell().flatten().unwrap();
        let ray = Ray::new(Vec3::new(0.0, 0.0, 4.0), Vec3::new(0.0, 0.0, -1.0));
        let hit = closest_hit(&flat, ray).expect("hit");
        assert!((hit.t - 4.0).abs() < 1e-3);
    }

    #[test]
    fn zero_bounce_config_still_terminates() {
        let config = PathTraceConfig {
            max_bounces: 0,
            ..PathTraceConfig::default()
        };
        let tracer = PathTracer::new(cornell().flatten().unwrap(), config);
        let frame = tracer.render_sample(&camera(), 4, 4, 0).unwrap();
        assert!(frame.is_finite());
    }

    #[test]
    fn fresnel_reexport_is_available() {
        let f = path_fresnel(1.0, Rgb::new(0.04, 0.04, 0.04));
        assert!((f.r - 0.04).abs() < 1e-6);
    }
}
