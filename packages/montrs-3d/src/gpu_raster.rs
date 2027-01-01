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

//! Real-time PBR rasterisation on the GPU (wgpu), behind the `gpu` feature.
//!
//! This is the fast path: one forward pass over the packed vertex buffer with
//! the analytic lights in [`crate::layout::GpuLight`], using the same
//! [`crate::surface`] BRDF as the path tracer. It renders to an off-screen
//! sRGB8 target and reads the result back as a linear [`FrameBuffer`], so a
//! windowing layer only has to blit the bytes.
//!
//! It has no depth buffer yet: triangles are drawn in scene order. That is
//! enough for the single-object product demos and for visualising a path
//! trace preview; overlapping geometry should use the compute tracer.

use crate::{
    backend::{Caps, RenderBackend},
    camera::Camera,
    error::{Error, Result},
    gpu::{
        GpuContext, binding, block_on, read_back, storage_buffer,
        uniform_buffer,
    },
    image::{Accumulation, FrameBuffer, LinearRgba},
    layout::{
        GpuLight, GpuMaterial, GpuScene, GpuVertex, LIGHT_SIZE, MATERIAL_SIZE,
        RASTER_UNIFORM_SIZE, RasterUniforms,
    },
    mode::{Backend, Mode, QualityTier},
    scene::RenderScene,
    shaders::raster_wgsl,
};
use montrs_math::color::srgb_to_linear;
use std::borrow::Cow;

const BACKEND_NAME: &str = "wgpu-raster";
const TARGET_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;

/// A forward PBR rasteriser on a headless wgpu device.
pub struct GpuRasterizer {
    context: GpuContext,
    bind_group_layout: wgpu::BindGroupLayout,
    pipeline: wgpu::RenderPipeline,
    /// Environment radiance added to every surface.
    pub environment: [f32; 3],
    tier: QualityTier,
}

impl GpuRasterizer {
    /// Create a rasteriser on the default headless adapter.
    pub fn new() -> Result<Self> {
        let context = GpuContext::new()?;
        let device = &context.device;
        let bind_group_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("montrs-3d raster layout"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Storage {
                                read_only: true,
                            },
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 2,
                        visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Storage {
                                read_only: true,
                            },
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                ],
            });
        let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
        let shader =
            device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("montrs-3d raster shader"),
                source: wgpu::ShaderSource::Wgsl(Cow::Owned(raster_wgsl())),
            });
        let pipeline_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("montrs-3d raster pipeline layout"),
                bind_group_layouts: &[Some(&bind_group_layout)],
                immediate_size: 0,
            });
        let attributes = [
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x3,
                offset: 0,
                shader_location: 0,
            },
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x3,
                offset: 12,
                shader_location: 1,
            },
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Uint32,
                offset: 24,
                shader_location: 2,
            },
        ];
        let buffers = [Some(wgpu::VertexBufferLayout {
            array_stride: crate::layout::VERTEX_SIZE as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &attributes,
        })];
        let pipeline =
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("montrs-3d raster pipeline"),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs_main"),
                    compilation_options:
                        wgpu::PipelineCompilationOptions::default(),
                    buffers: &buffers,
                },
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    cull_mode: None,
                    ..Default::default()
                },
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some("fs_main"),
                    compilation_options:
                        wgpu::PipelineCompilationOptions::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: TARGET_FORMAT,
                        blend: None,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            });
        if let Some(error) = block_on(scope.pop()) {
            return Err(Error::backend(
                BACKEND_NAME,
                format!("shader validation failed: {error}"),
            ));
        }
        Ok(Self {
            context,
            bind_group_layout,
            pipeline,
            environment: [0.0, 0.0, 0.0],
            tier: QualityTier::Medium,
        })
    }

    /// Override the quality tier reported in capabilities.
    pub fn with_tier(mut self, tier: QualityTier) -> Self {
        self.tier = tier;
        self
    }

    /// The quality tier in use.
    pub fn tier(&self) -> QualityTier {
        self.tier
    }

    /// Rasterise `scene` from `camera` into a linear-light frame.
    pub fn rasterize(
        &self,
        scene: &RenderScene,
        camera: &Camera,
        width: usize,
        height: usize,
    ) -> Result<FrameBuffer> {
        if width == 0 || height == 0 {
            return Err(Error::invalid_target("zero-sized render target"));
        }
        let max_edge = self.context.info.max_texture_size as usize;
        if width > max_edge || height > max_edge {
            return Err(Error::invalid_target(format!(
                "{width}x{height} exceeds the device limit of {max_edge}"
            )));
        }
        camera.validate()?;
        let flat = scene.flatten()?;
        let packed = GpuScene::from_scene(&flat);

        let view = camera
            .view_matrix()
            .ok_or_else(|| Error::invalid_target("degenerate camera view"))?;
        let projection = camera
            .projection_matrix(0.1, 1000.0)
            .ok_or_else(|| Error::invalid_target("degenerate projection"))?;
        let view_proj = projection * view;
        // WGSL expects column-major matrices; `to_array` is row-major.
        let mut matrix = [0.0f32; 16];
        for (c, col) in view_proj.cols.iter().enumerate() {
            let components = col.to_array();
            for (r, value) in components.iter().enumerate() {
                matrix[c * 4 + r] = *value;
            }
        }
        let uniforms = RasterUniforms {
            view_proj: matrix,
            camera_pos: [
                camera.position.x,
                camera.position.y,
                camera.position.z,
                1.0,
            ],
            environment: [
                self.environment[0],
                self.environment[1],
                self.environment[2],
                1.0,
            ],
            counts: [
                packed.lights.len() as u32,
                packed.materials.len() as u32,
                0,
                0,
            ],
        };

        let device = &self.context.device;
        let queue = &self.context.queue;

        let vertices = packed.raster_vertices();
        let vertex_bytes = vertex_bytes(&vertices);
        let vertex_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("raster vertices"),
            size: vertex_bytes.len().max(16) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        if !vertex_bytes.is_empty() {
            queue.write_buffer(&vertex_buffer, 0, &vertex_bytes);
        }

        let uniform_bytes = uniforms.to_bytes();
        let uniform_buffer = uniform_buffer(
            device,
            queue,
            "raster uniforms",
            &uniform_bytes,
            RASTER_UNIFORM_SIZE,
        );
        let material_bytes = material_storage_bytes(&packed.materials);
        let light_bytes = light_storage_bytes(&packed.lights);
        let materials_buffer = storage_buffer(
            device,
            queue,
            "raster materials",
            &material_bytes,
            MATERIAL_SIZE,
        );
        let lights_buffer = storage_buffer(
            device,
            queue,
            "raster lights",
            &light_bytes,
            LIGHT_SIZE,
        );

        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("montrs-3d raster bind group"),
            layout: &self.bind_group_layout,
            entries: &[
                binding(0, &uniform_buffer),
                binding(1, &materials_buffer),
                binding(2, &lights_buffer),
            ],
        });

        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("montrs-3d raster target"),
            size: wgpu::Extent3d {
                width: width as u32,
                height: height as u32,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: TARGET_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());

        let row_bytes = width * 4;
        let padded_row = row_bytes.div_ceil(256) * 256;
        let readback_size = padded_row * height;
        let staging = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("raster readback"),
            size: readback_size as u64,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let mut encoder =
            device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("montrs-3d raster encoder"),
            });
        {
            let mut pass =
                encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("montrs-3d raster pass"),
                    color_attachments: &[Some(
                        wgpu::RenderPassColorAttachment {
                            view: &view,
                            depth_slice: None,
                            resolve_target: None,
                            ops: wgpu::Operations {
                                load: wgpu::LoadOp::Clear(wgpu::Color {
                                    r: 0.0,
                                    g: 0.0,
                                    b: 0.0,
                                    a: 1.0,
                                }),
                                store: wgpu::StoreOp::Store,
                            },
                        },
                    )],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &bind_group, &[]);
            pass.set_vertex_buffer(0, vertex_buffer.slice(..));
            pass.draw(0..vertices.len() as u32, 0..1);
        }
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &staging,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded_row as u32),
                    rows_per_image: Some(height as u32),
                },
            },
            wgpu::Extent3d {
                width: width as u32,
                height: height as u32,
                depth_or_array_layers: 1,
            },
        );
        queue.submit(Some(encoder.finish()));

        let bytes = read_back(device, &staging, readback_size)?;
        let mut frame = FrameBuffer::new(width, height)?;
        for y in 0..height {
            let row = &bytes[y * padded_row..y * padded_row + row_bytes];
            for x in 0..width {
                let o = x * 4;
                frame.set(
                    x,
                    y,
                    LinearRgba::new(
                        srgb_to_linear(f32::from(row[o]) / 255.0),
                        srgb_to_linear(f32::from(row[o + 1]) / 255.0),
                        srgb_to_linear(f32::from(row[o + 2]) / 255.0),
                        f32::from(row[o + 3]) / 255.0,
                    ),
                );
            }
        }
        Ok(frame)
    }
}

impl RenderBackend for GpuRasterizer {
    fn backend(&self) -> Backend {
        Backend::WgpuNative
    }

    fn capabilities(&self) -> Caps {
        Caps {
            backend: Backend::WgpuNative,
            mode: Mode::Native,
            max_texture_size: self.context.info.max_texture_size.min(16_384),
            max_buffer_bytes: self.context.info.max_buffer_bytes,
            supports_compute: false,
            deterministic: false,
        }
    }

    fn render_frame(
        &mut self,
        scene: &RenderScene,
        camera: &Camera,
        width: usize,
        height: usize,
    ) -> Result<FrameBuffer> {
        self.rasterize(scene, camera, width, height)
    }

    fn accumulate(
        &mut self,
        scene: &RenderScene,
        camera: &Camera,
        accumulation: &mut Accumulation,
        samples: u32,
    ) -> Result<()> {
        if samples == 0 {
            return Ok(());
        }
        let frame = self.rasterize(
            scene,
            camera,
            accumulation.width(),
            accumulation.height(),
        )?;
        for _ in 0..samples {
            accumulation.add_frame(&frame)?;
        }
        Ok(())
    }
}

fn vertex_bytes(vertices: &[GpuVertex]) -> Vec<u8> {
    let mut out =
        Vec::with_capacity(vertices.len() * crate::layout::VERTEX_SIZE);
    for vertex in vertices {
        vertex.write(&mut out);
    }
    out
}

fn material_storage_bytes(materials: &[GpuMaterial]) -> Vec<u8> {
    let mut out = Vec::with_capacity(materials.len() * MATERIAL_SIZE);
    for material in materials {
        material.write(&mut out);
    }
    out
}

fn light_storage_bytes(lights: &[GpuLight]) -> Vec<u8> {
    let mut out = Vec::with_capacity(lights.len() * LIGHT_SIZE);
    for light in lights {
        light.write(&mut out);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        bvh::Triangle,
        scene::{Instance, Light, Material, Mesh},
    };
    use montrs_math::{Rgb, Transform32, Vec3};

    fn test_scene() -> RenderScene {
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

    fn test_camera() -> Camera {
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
    fn rasterizes_a_lit_triangle_when_available() {
        let Ok(raster) = GpuRasterizer::new() else {
            return;
        };
        let frame = raster
            .rasterize(&test_scene(), &test_camera(), 16, 16)
            .expect("rasterizes");
        assert!(frame.is_finite());
        let centre = frame.get(8, 8).expect("pixel");
        assert!(centre.r > 0.0 || centre.g > 0.0 || centre.b > 0.0);
        let corner = frame.get(0, 0).expect("pixel");
        assert!(corner.r == 0.0 && corner.g == 0.0 && corner.b == 0.0);
    }

    #[test]
    fn raster_rejects_zero_sizes_when_available() {
        let Ok(raster) = GpuRasterizer::new() else {
            return;
        };
        assert!(
            raster
                .rasterize(&test_scene(), &test_camera(), 0, 4)
                .is_err()
        );
    }
}
