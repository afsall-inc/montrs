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

//! Backend abstraction: one trait, several implementations, and the always
//! available CPU reference.

use crate::{
    camera::Camera,
    error::Result,
    image::{Accumulation, FrameBuffer, LinearRgba},
    mode::{Backend, Mode, QualityTier},
    pathtrace::{PathTraceConfig, PathTracer},
    scene::RenderScene,
};

/// What a backend can do.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Caps {
    /// Which backend this describes.
    pub backend: Backend,
    /// Which mode it belongs to.
    pub mode: Mode,
    /// Largest texture edge, in pixels.
    pub max_texture_size: u32,
    /// Largest single buffer, in bytes.
    pub max_buffer_bytes: u64,
    /// Whether compute shaders are available.
    pub supports_compute: bool,
    /// Whether results are bit-identical across machines.
    pub deterministic: bool,
}

impl Caps {
    /// A coarse device score in `[0, 1]` used to pick a quality tier.
    pub fn score(&self) -> f32 {
        let texture = (self.max_texture_size as f32 / 16_384.0).clamp(0.0, 1.0);
        let memory = (self.max_buffer_bytes as f32
            / (2.0 * 1024.0 * 1024.0 * 1024.0))
            .clamp(0.0, 1.0);
        let compute = if self.supports_compute { 1.0 } else { 0.4 };
        (0.4 * texture + 0.3 * memory + 0.3 * compute).clamp(0.0, 1.0)
    }

    /// Suggested tier for this device.
    pub fn suggested_tier(&self) -> QualityTier {
        QualityTier::from_score(self.score())
    }
}

/// A rendering backend.
pub trait RenderBackend {
    /// Which backend this is.
    fn backend(&self) -> Backend;

    /// Device capabilities.
    fn capabilities(&self) -> Caps;

    /// Render one sample per pixel into a new frame.
    fn render_frame(
        &mut self,
        scene: &RenderScene,
        camera: &Camera,
        width: usize,
        height: usize,
    ) -> Result<FrameBuffer>;

    /// Render `samples` sample sets and add them to an accumulator.
    fn accumulate(
        &mut self,
        scene: &RenderScene,
        camera: &Camera,
        accumulation: &mut Accumulation,
        samples: u32,
    ) -> Result<()>;

    /// Resolve an accumulator into a frame.
    fn resolve(&self, accumulation: &Accumulation) -> Result<FrameBuffer> {
        accumulation.resolve()
    }
}

/// The exact, deterministic CPU reference backend.
///
/// It is slow, but it is the source of truth: every GPU backend is validated
/// against it with a tolerance.
#[derive(Clone, Debug)]
pub struct CpuReference {
    config: PathTraceConfig,
    tier: QualityTier,
}

impl CpuReference {
    /// Build a reference backend with the given integrator settings.
    pub fn new(config: PathTraceConfig) -> Self {
        Self {
            config,
            tier: QualityTier::Medium,
        }
    }

    /// Override the quality tier.
    pub fn with_tier(mut self, tier: QualityTier) -> Self {
        self.tier = tier;
        self
    }

    /// The quality tier in use.
    pub fn tier(&self) -> QualityTier {
        self.tier
    }

    /// Integrator settings.
    pub fn config(&self) -> &PathTraceConfig {
        &self.config
    }
}

impl Default for CpuReference {
    fn default() -> Self {
        Self::new(PathTraceConfig::default())
    }
}

impl RenderBackend for CpuReference {
    fn backend(&self) -> Backend {
        Backend::CpuReference
    }

    fn capabilities(&self) -> Caps {
        Caps {
            backend: Backend::CpuReference,
            mode: Mode::Native,
            max_texture_size: 16_384,
            max_buffer_bytes: 1 << 30,
            supports_compute: false,
            deterministic: true,
        }
    }

    fn render_frame(
        &mut self,
        scene: &RenderScene,
        camera: &Camera,
        width: usize,
        height: usize,
    ) -> Result<FrameBuffer> {
        let flat = scene.flatten()?;
        let tracer = PathTracer::new(flat, self.config);
        tracer.render_sample(camera, width, height, 0)
    }

    fn accumulate(
        &mut self,
        scene: &RenderScene,
        camera: &Camera,
        accumulation: &mut Accumulation,
        samples: u32,
    ) -> Result<()> {
        camera.validate()?;
        let flat = scene.flatten()?;
        let tracer = PathTracer::new(flat, self.config);
        let base = accumulation.samples();
        let (width, height) = (accumulation.width(), accumulation.height());
        let workers = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(1)
            .clamp(1, 16);
        let mut frame = FrameBuffer::new(width, height)?;
        for sample in 0..samples {
            let index = base + sample;
            if workers <= 1 || height < workers * 2 {
                for y in 0..height {
                    for x in 0..width {
                        let radiance = tracer
                            .sample_pixel(camera, x, y, width, height, index);
                        frame.set(
                            x,
                            y,
                            LinearRgba::new(
                                radiance.r, radiance.g, radiance.b, 1.0,
                            ),
                        );
                    }
                }
            } else {
                // Every pixel is traced with the same seed regardless of how
                // rows are split, so the result is bit-identical for any
                // worker count.
                let rows_per = height.div_ceil(workers);
                let pixels = frame.pixels_mut();
                std::thread::scope(|scope| {
                    let tracer = &tracer;
                    for (chunk_index, chunk) in
                        pixels.chunks_mut(rows_per * width).enumerate()
                    {
                        let y0 = chunk_index * rows_per;
                        scope.spawn(move || {
                            for (offset, pixel) in chunk.iter_mut().enumerate()
                            {
                                let row = y0 + offset / width;
                                let x = offset % width;
                                let radiance = tracer.sample_pixel(
                                    camera, x, row, width, height, index,
                                );
                                *pixel = LinearRgba::new(
                                    radiance.r, radiance.g, radiance.b, 1.0,
                                );
                            }
                        });
                    }
                });
            }
            accumulation.add_frame(&frame)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        bvh::Triangle,
        scene::{Instance, Light, Material, Mesh},
    };
    use montrs_math::{Rgb, Transform32, Vec3};

    fn scene() -> RenderScene {
        let mut scene = RenderScene::new();
        let mesh = scene.add_mesh(Mesh::new(vec![Triangle::new(
            Vec3::new(-1.0, -1.0, 0.0),
            Vec3::new(1.0, -1.0, 0.0),
            Vec3::new(0.0, 1.0, 0.0),
            0,
        )]));
        scene.add_material(Material::diffuse(Rgb::new(0.7, 0.7, 0.7)));
        scene.add_instance(Instance {
            mesh,
            transform: Transform32::identity(),
            material: Some(0),
        });
        scene.add_light(Light::Point {
            position: Vec3::new(0.0, 0.0, 3.0),
            intensity: Rgb::new(10.0, 10.0, 10.0),
        });
        scene
    }

    fn camera() -> Camera {
        Camera::new(
            Vec3::new(0.0, 0.0, 4.0),
            Vec3::zero(),
            Vec3::new(0.0, 1.0, 0.0),
            1.0,
            1.0,
        )
        .unwrap()
    }

    #[test]
    fn caps_score_and_tier() {
        let caps = CpuReference::default().capabilities();
        assert!(caps.deterministic);
        assert!(caps.score() > 0.0 && caps.score() <= 1.0);
        assert!(caps.suggested_tier() >= QualityTier::Medium);
        let weak = Caps {
            max_texture_size: 1024,
            max_buffer_bytes: 1 << 20,
            supports_compute: false,
            ..caps
        };
        assert!(weak.score() < caps.score());
    }

    #[test]
    fn render_frame_is_deterministic() {
        let mut backend = CpuReference::default();
        let a = backend.render_frame(&scene(), &camera(), 6, 6).unwrap();
        let b = backend.render_frame(&scene(), &camera(), 6, 6).unwrap();
        assert_eq!(a.hash(), b.hash());
        assert!(a.is_finite());
    }

    #[test]
    fn accumulation_converges_and_resolves() {
        let mut backend = CpuReference::default().with_tier(QualityTier::Low);
        let mut acc = Accumulation::new(6, 6).unwrap();
        backend
            .accumulate(&scene(), &camera(), &mut acc, 4)
            .unwrap();
        assert_eq!(acc.samples(), 4);
        let frame = backend.resolve(&acc).unwrap();
        assert!(frame.is_finite());
        assert!(frame.get(3, 3).unwrap().r > 0.0);
    }

    #[test]
    fn invalid_targets_are_rejected() {
        let mut backend = CpuReference::default();
        assert!(backend.render_frame(&scene(), &camera(), 0, 4).is_err());
    }

    #[test]
    fn invalid_scenes_are_rejected() {
        let mut backend = CpuReference::default();
        let mut broken = scene();
        broken.add_instance(Instance {
            mesh: 99,
            transform: Transform32::identity(),
            material: None,
        });
        assert!(backend.render_frame(&broken, &camera(), 4, 4).is_err());
    }
}
