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

use crate::{
    Frame, Paint, Path, Point, Quad, Rect, Renderer, Shape, Stroke, Viewport,
    pipeline::{
        image::ImagePipeline, quad::QuadPipeline, svg::SvgPipeline,
        text::TextPipeline,
    },
};
use std::sync::Arc;
use wgpu::util::DeviceExt;

#[allow(dead_code)]
struct LayerState {
    alpha: f32,
    texture: wgpu::Texture,
    view: wgpu::TextureView,
    encoder: wgpu::CommandEncoder,
    quad_pipeline: QuadPipeline,
}

/// Frame resources acquired in `begin` and consumed in `finish`.
///
/// Modeling the three resources as one value makes the frame lifecycle an
/// explicit `Idle -> Active -> Idle` state instead of three independent
/// options that can drift out of sync.
struct ActiveFrame {
    frame: wgpu::SurfaceTexture,
    view: wgpu::TextureView,
    encoder: wgpu::CommandEncoder,
}

pub struct WgpuRenderer<'a> {
    surface: wgpu::Surface<'a>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: wgpu::SurfaceConfiguration,
    viewport: Viewport,
    quad_pipeline: QuadPipeline,
    text_pipeline: TextPipeline,
    image_pipeline: ImagePipeline,
    svg_pipeline: SvgPipeline,
    active_frame: Option<ActiveFrame>,
    layer_stack: Vec<LayerState>,
    clip_rect: Option<Rect>,
    quad_batch: Vec<(Quad, Paint)>,
}

impl<'a> WgpuRenderer<'a> {
    pub async fn new(window: Arc<winit::window::Window>) -> Self {
        let instance = wgpu::Instance::new(
            wgpu::InstanceDescriptor::new_without_display_handle(),
        );
        let surface = instance.create_surface(window).unwrap();
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                compatible_surface: Some(&surface),
                force_fallback_adapter: false,
                apply_limit_buckets: false,
            })
            .await
            .unwrap();
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor::default())
            .await
            .unwrap();
        let formats = surface.get_capabilities(&adapter).formats;
        let format = formats[0];
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            width: 800,
            height: 600,
            present_mode: wgpu::PresentMode::Fifo,
            alpha_mode: wgpu::CompositeAlphaMode::Auto,
            color_space: wgpu::SurfaceColorSpace::Auto,
            view_formats: vec![],
            desired_maximum_frame_latency: 2,
        };
        surface.configure(&device, &config);

        let viewport = Viewport::new(800.0, 600.0, 1.0);
        let quad_pipeline = QuadPipeline::new(&device, &config);
        let text_pipeline = TextPipeline::new(&device, &queue, config.format);
        let image_pipeline = ImagePipeline::new(&device);
        let svg_pipeline = SvgPipeline::new();

        Self {
            surface,
            device,
            queue,
            config,
            viewport,
            quad_pipeline,
            text_pipeline,
            image_pipeline,
            svg_pipeline,
            active_frame: None,
            layer_stack: Vec::new(),
            clip_rect: None,
            quad_batch: Vec::new(),
        }
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        self.config.width = width;
        self.config.height = height;
        self.surface.configure(&self.device, &self.config);
        self.viewport = Viewport::new(width as f32, height as f32, 1.0);
        self.text_pipeline
            .resize(&self.device, &self.queue, width, height);
    }
}

impl Renderer for WgpuRenderer<'_> {
    fn begin(&mut self, _viewport: &Viewport) {
        let frame = match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(t) => t,
            wgpu::CurrentSurfaceTexture::Suboptimal(t) => t,
            wgpu::CurrentSurfaceTexture::Timeout => {
                panic!("Timeout acquiring surface texture")
            }
            wgpu::CurrentSurfaceTexture::Occluded => panic!("Surface occluded"),
            wgpu::CurrentSurfaceTexture::Outdated => {
                panic!("Surface outdated - needs reconfigure")
            }
            wgpu::CurrentSurfaceTexture::Lost => panic!("Surface lost"),
            wgpu::CurrentSurfaceTexture::Validation => {
                panic!("Validation error acquiring surface texture")
            }
        };
        let view = frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let encoder = self.device.create_command_encoder(
            &wgpu::CommandEncoderDescriptor {
                label: Some("Frame Encoder"),
            },
        );
        self.active_frame = Some(ActiveFrame {
            frame,
            view,
            encoder,
        });
        self.quad_batch.clear();
    }

    fn fill_quad(&mut self, quad: &Quad, paint: &Paint) {
        if self.active_frame.is_none() {
            return;
        }
        self.quad_batch.push((quad.clone(), paint.clone()));
    }

    fn fill_path(&mut self, path: &Path, _paint: &Paint) {
        let Some(active) = self.active_frame.as_mut() else {
            return;
        };
        let encoder = &mut active.encoder;
        let view = &active.view;

        use lyon::{
            math::Point as LPoint,
            tessellation::{
                FillOptions, FillTessellator, VertexBuffers,
                geometry_builder::simple_builder,
            },
        };

        let mut lyon_path = lyon::path::Path::builder();
        for segment in &path.segments {
            match segment {
                crate::PathSegment::MoveTo(p) => {
                    lyon_path.begin(LPoint::new(p.x, p.y));
                }
                crate::PathSegment::LineTo(p) => {
                    lyon_path.line_to(LPoint::new(p.x, p.y));
                }
                crate::PathSegment::QuadTo(c, p) => {
                    lyon_path.quadratic_bezier_to(
                        LPoint::new(c.x, c.y),
                        LPoint::new(p.x, p.y),
                    );
                }
                crate::PathSegment::CubicTo(c1, c2, p) => {
                    lyon_path.cubic_bezier_to(
                        LPoint::new(c1.x, c1.y),
                        LPoint::new(c2.x, c2.y),
                        LPoint::new(p.x, p.y),
                    );
                }
                crate::PathSegment::Close => {
                    lyon_path.close();
                }
            }
        }
        let lyon_path = lyon_path.build();

        let mut geometry: VertexBuffers<LPoint, u16> = VertexBuffers::new();
        let mut tessellator = FillTessellator::new();
        let _ = tessellator.tessellate_path(
            &lyon_path,
            &FillOptions::default(),
            &mut simple_builder(&mut geometry),
        );

        if geometry.vertices.is_empty() {
            return;
        }

        let verts: Vec<[f32; 2]> =
            geometry.vertices.iter().map(|p| [p.x, p.y]).collect();
        let vertex_buffer =
            self.device
                .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("Path Fill Vertex Buffer"),
                    contents: bytemuck::cast_slice(&verts),
                    usage: wgpu::BufferUsages::VERTEX,
                });
        let index_buffer =
            self.device
                .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("Path Fill Index Buffer"),
                    contents: bytemuck::cast_slice(&geometry.indices),
                    usage: wgpu::BufferUsages::INDEX,
                });

        let mut rp = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("Path Fill Pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view,
                resolve_target: None,
                depth_slice: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            occlusion_query_set: None,
            timestamp_writes: None,
            multiview_mask: None,
        });
        rp.set_pipeline(self.quad_pipeline.get_pipeline());
        rp.set_vertex_buffer(0, vertex_buffer.slice(..));
        rp.set_index_buffer(index_buffer.slice(..), wgpu::IndexFormat::Uint16);
        rp.draw_indexed(0..geometry.indices.len() as u32, 0, 0..1);
    }

    fn stroke_path(&mut self, path: &Path, stroke: &Stroke, _paint: &Paint) {
        let Some(active) = self.active_frame.as_mut() else {
            return;
        };
        let encoder = &mut active.encoder;
        let view = &active.view;

        use lyon::{
            math::Point as LPoint,
            tessellation::{
                StrokeOptions, StrokeTessellator, VertexBuffers,
                geometry_builder::simple_builder,
            },
        };

        let mut lyon_path = lyon::path::Path::builder();
        for segment in &path.segments {
            match segment {
                crate::PathSegment::MoveTo(p) => {
                    lyon_path.begin(LPoint::new(p.x, p.y));
                }
                crate::PathSegment::LineTo(p) => {
                    lyon_path.line_to(LPoint::new(p.x, p.y));
                }
                crate::PathSegment::QuadTo(c, p) => {
                    lyon_path.quadratic_bezier_to(
                        LPoint::new(c.x, c.y),
                        LPoint::new(p.x, p.y),
                    );
                }
                crate::PathSegment::CubicTo(c1, c2, p) => {
                    lyon_path.cubic_bezier_to(
                        LPoint::new(c1.x, c1.y),
                        LPoint::new(c2.x, c2.y),
                        LPoint::new(p.x, p.y),
                    );
                }
                crate::PathSegment::Close => {
                    lyon_path.close();
                }
            }
        }
        let lyon_path = lyon_path.build();

        let line_cap = match stroke.line_cap {
            crate::LineCap::Butt => lyon::tessellation::LineCap::Butt,
            crate::LineCap::Round => lyon::tessellation::LineCap::Round,
            crate::LineCap::Square => lyon::tessellation::LineCap::Square,
        };
        let line_join = match stroke.line_join {
            crate::LineJoin::Miter => lyon::tessellation::LineJoin::Miter,
            crate::LineJoin::Round => lyon::tessellation::LineJoin::Round,
            crate::LineJoin::Bevel => lyon::tessellation::LineJoin::Bevel,
        };

        let mut geometry: VertexBuffers<LPoint, u16> = VertexBuffers::new();
        let mut tessellator = StrokeTessellator::new();
        let _ = tessellator.tessellate_path(
            &lyon_path,
            &StrokeOptions::default()
                .with_line_width(stroke.width)
                .with_line_cap(line_cap)
                .with_line_join(line_join),
            &mut simple_builder(&mut geometry),
        );

        if geometry.vertices.is_empty() {
            return;
        }

        let verts: Vec<[f32; 2]> =
            geometry.vertices.iter().map(|p| [p.x, p.y]).collect();
        let vertex_buffer =
            self.device
                .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("Stroke Vertex Buffer"),
                    contents: bytemuck::cast_slice(&verts),
                    usage: wgpu::BufferUsages::VERTEX,
                });
        let index_buffer =
            self.device
                .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("Stroke Index Buffer"),
                    contents: bytemuck::cast_slice(&geometry.indices),
                    usage: wgpu::BufferUsages::INDEX,
                });

        let mut rp = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("Stroke Pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view,
                resolve_target: None,
                depth_slice: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            occlusion_query_set: None,
            timestamp_writes: None,
            multiview_mask: None,
        });
        rp.set_pipeline(self.quad_pipeline.get_pipeline());
        rp.set_vertex_buffer(0, vertex_buffer.slice(..));
        rp.set_index_buffer(index_buffer.slice(..), wgpu::IndexFormat::Uint16);
        rp.draw_indexed(0..geometry.indices.len() as u32, 0, 0..1);
    }

    fn draw_glyphs(
        &mut self,
        pos: Point,
        glyphs: &[crate::GlyphRun],
        paint: &Paint,
    ) {
        if glyphs.is_empty() {
            return;
        }
        for g in glyphs {
            let first_pos = g
                .positions
                .first()
                .copied()
                .unwrap_or(Point { x: 0.0, y: 0.0 });
            self.text_pipeline.push(
                pos.x + first_pos.x,
                pos.y + first_pos.y,
                &format!("[glyph run: {} glyphs]", g.glyph_ids.len()),
                g.font_size,
                [paint.color.r, paint.color.g, paint.color.b, paint.color.a],
            );
        }
    }

    fn draw_image(&mut self, image: &crate::Image, rect: Rect) {
        let id = self.image_pipeline.upload(
            &self.device,
            &self.queue,
            &image.data,
            image.width,
            image.height,
        );
        let Some(active) = self.active_frame.as_mut() else {
            return;
        };
        let encoder = &mut active.encoder;
        let view = &active.view;
        let mut rp = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("Image Pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view,
                resolve_target: None,
                depth_slice: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            occlusion_query_set: None,
            timestamp_writes: None,
            multiview_mask: None,
        });
        self.image_pipeline.draw(
            &mut rp,
            id,
            rect.x,
            rect.y,
            rect.width,
            rect.height,
            1.0,
        );
    }

    fn draw_svg(&mut self, svg: &crate::Svg, rect: Rect) {
        let id = self.svg_pipeline.render(
            &svg.data,
            rect.width as u32,
            rect.height as u32,
        );
        if id == 0 {
            return;
        }
        let Some(active) = self.active_frame.as_mut() else {
            return;
        };
        let encoder = &mut active.encoder;
        let view = &active.view;
        let _ = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("SVG Pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view,
                resolve_target: None,
                depth_slice: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            occlusion_query_set: None,
            timestamp_writes: None,
            multiview_mask: None,
        });
    }

    fn clip(&mut self, shape: &Shape) {
        let bounds = shape.path.segments.iter().fold(
            (f32::MAX, f32::MAX, f32::MIN, f32::MIN),
            |(min_x, min_y, max_x, max_y), seg| match seg {
                crate::PathSegment::MoveTo(p)
                | crate::PathSegment::LineTo(p) => (
                    min_x.min(p.x),
                    min_y.min(p.y),
                    max_x.max(p.x),
                    max_y.max(p.y),
                ),
                crate::PathSegment::QuadTo(c, p) => (
                    min_x.min(c.x).min(p.x),
                    min_y.min(c.y).min(p.y),
                    max_x.max(c.x).max(p.x),
                    max_y.max(c.y).max(p.y),
                ),
                crate::PathSegment::CubicTo(c1, c2, p) => (
                    min_x.min(c1.x).min(c2.x).min(p.x),
                    min_y.min(c1.y).min(c2.y).min(p.y),
                    max_x.max(c1.x).max(c2.x).max(p.x),
                    max_y.max(c1.y).max(c2.y).max(p.y),
                ),
                crate::PathSegment::Close => (min_x, min_y, max_x, max_y),
            },
        );
        self.clip_rect = Some(Rect {
            x: bounds.0,
            y: bounds.1,
            width: bounds.2 - bounds.0,
            height: bounds.3 - bounds.1,
        });
    }

    fn clear_clip(&mut self) {
        self.clip_rect = None;
    }

    fn push_layer(&mut self, alpha: f32, _transform: &[f32; 6]) {
        let size = self.viewport.physical_size();
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Layer Texture"),
            size: wgpu::Extent3d {
                width: size.0.max(1),
                height: size.1.max(1),
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: self.config.format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let encoder = self.device.create_command_encoder(
            &wgpu::CommandEncoderDescriptor {
                label: Some("Layer Encoder"),
            },
        );
        let quad_pipeline = QuadPipeline::new(&self.device, &self.config);
        self.layer_stack.push(LayerState {
            alpha,
            texture,
            view,
            encoder,
            quad_pipeline,
        });
    }

    fn pop_layer(&mut self) {
        if let Some(_layer) = self.layer_stack.pop() {}
    }

    fn finish(&mut self) -> Frame {
        if let Some(ActiveFrame {
            frame,
            view,
            mut encoder,
        }) = self.active_frame.take()
        {
            {
                let mut rp =
                    encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                        label: Some("Main Render Pass"),
                        color_attachments: &[Some(
                            wgpu::RenderPassColorAttachment {
                                view: &view,
                                resolve_target: None,
                                depth_slice: None,
                                ops: wgpu::Operations {
                                    load: wgpu::LoadOp::Clear(wgpu::Color {
                                        r: 0.1,
                                        g: 0.1,
                                        b: 0.1,
                                        a: 1.0,
                                    }),
                                    store: wgpu::StoreOp::Store,
                                },
                            },
                        )],
                        depth_stencil_attachment: None,
                        occlusion_query_set: None,
                        timestamp_writes: None,
                        multiview_mask: None,
                    });

                let batch = std::mem::take(&mut self.quad_batch);
                for (quad, paint) in &batch {
                    self.quad_pipeline.push(quad, paint);
                }
                self.quad_pipeline.flush(&self.device, &self.queue, &mut rp);
            }

            self.queue.submit(std::iter::once(encoder.finish()));
            self.queue.present(frame);
        }

        let size = self.viewport.physical_size();
        Frame {
            data: Vec::new(),
            width: size.0,
            height: size.1,
        }
    }
}
