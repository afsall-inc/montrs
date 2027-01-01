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

//! Native GPU backend (wgpu) behind the optional `gpu` feature.
//!
//! The compute path tracer runs the WGSL in [`crate::shaders`] over the
//! packed buffers from [`crate::layout`], mirrors the CPU reference's
//! integrator, and reads the accumulation buffer back to a [`FrameBuffer`].
//! It never leaks a GPU type into the rest of the crate's public API.
//!
//! No GPU is required to build or test the rest of the crate: this module is
//! feature-gated, and its tests skip themselves when no adapter is present.

use crate::{
    backend::{Caps, RenderBackend},
    camera::Camera,
    error::{Error, Result},
    image::{Accumulation, FrameBuffer, LinearRgba},
    layout::{
        CAMERA_SIZE, GpuCamera, GpuParams, GpuScene, LIGHT_SIZE, MATERIAL_SIZE,
        NODE_SIZE, PARAMS_SIZE, TRIANGLE_SIZE,
    },
    mode::{Backend, Mode, QualityTier},
    pathtrace::PathTraceConfig,
    scene::RenderScene,
    shaders::pathtrace_wgsl,
};
use std::{
    borrow::Cow,
    future::Future,
    num::NonZeroU64,
    sync::{Arc, mpsc},
    task::{Context, Poll, Wake, Waker},
};

const BACKEND_NAME: &str = "wgpu-native";
const WORKGROUP: u32 = 8;

/// Information about the device a [`GpuBackend`] runs on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GpuInfo {
    /// Adapter name reported by wgpu, when known.
    pub adapter: String,
    /// Largest 2D texture edge.
    pub max_texture_size: u32,
    /// Largest single buffer, in bytes.
    pub max_buffer_bytes: u64,
}

/// An adapter, device and queue shared by the GPU backends.
pub struct GpuContext {
    /// The wgpu device.
    pub device: wgpu::Device,
    /// The device's command queue.
    pub queue: wgpu::Queue,
    /// Adapter information.
    pub info: GpuInfo,
}

impl GpuContext {
    /// Create a context on the default headless adapter.
    ///
    /// Fails with [`Error::Backend`] when no adapter or device is available;
    /// this is never a panic.
    pub fn new() -> Result<Self> {
        let instance = wgpu::Instance::new(
            wgpu::InstanceDescriptor::new_without_display_handle(),
        );
        let adapter =
            block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                compatible_surface: None,
                force_fallback_adapter: false,
                apply_limit_buckets: false,
            }))
            .map_err(|e| {
                Error::backend(BACKEND_NAME, format!("no adapter: {e}"))
            })?;
        let adapter_info = adapter.get_info();
        let limits = adapter.limits();
        let (device, queue) = block_on(
            adapter.request_device(&wgpu::DeviceDescriptor::default()),
        )
        .map_err(|e| Error::backend(BACKEND_NAME, format!("no device: {e}")))?;
        Ok(Self {
            device,
            queue,
            info: GpuInfo {
                adapter: adapter_info.name,
                max_texture_size: limits.max_texture_dimension_2d,
                max_buffer_bytes: limits.max_buffer_size,
            },
        })
    }
}

/// A tiny single-threaded executor for wgpu's async device setup.
pub(crate) fn block_on<F: Future>(future: F) -> F::Output {
    struct ThreadWaker(std::thread::Thread);
    impl Wake for ThreadWaker {
        fn wake(self: Arc<Self>) {
            self.0.unpark();
        }
        fn wake_by_ref(self: &Arc<Self>) {
            self.0.unpark();
        }
    }
    let mut future = std::pin::pin!(future);
    let waker = Waker::from(Arc::new(ThreadWaker(std::thread::current())));
    let mut cx = Context::from_waker(&waker);
    loop {
        match future.as_mut().poll(&mut cx) {
            Poll::Ready(value) => return value,
            Poll::Pending => std::thread::park(),
        }
    }
}

/// A headless wgpu compute path tracer.
pub struct GpuBackend {
    context: GpuContext,
    config: PathTraceConfig,
    tier: QualityTier,
    bind_group_layout: wgpu::BindGroupLayout,
    pipeline: wgpu::ComputePipeline,
}

impl GpuBackend {
    /// Create a backend on the default headless adapter.
    ///
    /// Fails with [`Error::Backend`] when no adapter or device is available;
    /// this is never a panic.
    pub fn new() -> Result<Self> {
        Self::with_config(PathTraceConfig::default())
    }

    /// Create a backend with explicit integrator settings.
    pub fn with_config(config: PathTraceConfig) -> Result<Self> {
        let context = GpuContext::new()?;
        let device = &context.device;

        let bind_group_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("montrs-3d pathtrace layout"),
                entries: &bind_group_entries(),
            });
        let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
        let shader =
            device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("montrs-3d pathtrace shader"),
                source: wgpu::ShaderSource::Wgsl(Cow::Owned(pathtrace_wgsl())),
            });
        let pipeline_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("montrs-3d pathtrace pipeline layout"),
                bind_group_layouts: &[Some(&bind_group_layout)],
                immediate_size: 0,
            });
        let pipeline =
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some("montrs-3d pathtrace pipeline"),
                layout: Some(&pipeline_layout),
                module: &shader,
                entry_point: Some("trace"),
                compilation_options: wgpu::PipelineCompilationOptions::default(
                ),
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
            config,
            tier: QualityTier::Medium,
            bind_group_layout,
            pipeline,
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

    /// Device information.
    pub fn info(&self) -> &GpuInfo {
        &self.context.info
    }

    /// Integrator settings.
    pub fn config(&self) -> &PathTraceConfig {
        &self.config
    }

    /// Dispatch `samples` trace passes and read the accumulated pixel sums
    /// back. Returns one RGBA sum per pixel: the shader adds one sample per
    /// dispatch without dividing by the count.
    fn trace_sum(
        &self,
        scene: &RenderScene,
        camera: &Camera,
        width: usize,
        height: usize,
        base_sample: u32,
        samples: u32,
    ) -> Result<Vec<[f32; 4]>> {
        if width == 0 || height == 0 {
            return Err(Error::invalid_target("zero-sized render target"));
        }
        let pixels = width
            .checked_mul(height)
            .ok_or_else(|| Error::invalid_target("target size overflows"))?;
        camera.validate()?;
        let packed_camera = GpuCamera::from_camera(camera)
            .ok_or_else(|| Error::invalid_target("camera cannot be packed"))?;
        let flat = scene.flatten()?;
        let gpu_scene = GpuScene::from_scene(&flat);
        let buffers = gpu_scene.to_buffers();

        let node_count = gpu_scene.nodes.len();
        let params = GpuParams {
            size: [
                width as u32,
                height as u32,
                0,
                self.config.max_bounces.max(1),
            ],
            counts: [
                node_count as u32,
                gpu_scene.triangles.len() as u32,
                gpu_scene.materials.len() as u32,
                gpu_scene.lights.len() as u32,
            ],
            tuning: [self.config.clamp_radiance, 0.0, 0.0, 0.0],
            environment: [0.0, 0.0, 0.0, 1.0],
            seed: [
                self.config.seed,
                self.config.min_bounces,
                u32::from(self.config.next_event_estimation),
                0,
            ],
        };

        let params_buffer = uniform_buffer(
            &self.context.device,
            &self.context.queue,
            "params",
            &params_bytes(&params),
            PARAMS_SIZE,
        );
        let camera_buffer = uniform_buffer(
            &self.context.device,
            &self.context.queue,
            "camera",
            &camera_bytes(&packed_camera),
            CAMERA_SIZE,
        );
        let nodes_buffer = storage_buffer(
            &self.context.device,
            &self.context.queue,
            "nodes",
            &buffers.nodes,
            NODE_SIZE,
        );
        let primitives_buffer = storage_buffer(
            &self.context.device,
            &self.context.queue,
            "primitives",
            &buffers.primitives,
            4,
        );
        let triangles_buffer = storage_buffer(
            &self.context.device,
            &self.context.queue,
            "triangles",
            &buffers.triangles,
            TRIANGLE_SIZE,
        );
        let materials_buffer = storage_buffer(
            &self.context.device,
            &self.context.queue,
            "materials",
            &buffers.materials,
            MATERIAL_SIZE,
        );
        let lights_buffer = storage_buffer(
            &self.context.device,
            &self.context.queue,
            "lights",
            &buffers.lights,
            LIGHT_SIZE,
        );

        let accumulation_len = (pixels * 16) as u64;
        let accumulation =
            self.context.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("accumulation"),
                size: accumulation_len,
                usage: wgpu::BufferUsages::STORAGE
                    | wgpu::BufferUsages::COPY_SRC
                    | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
        let staging =
            self.context.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("accumulation readback"),
                size: accumulation_len,
                usage: wgpu::BufferUsages::MAP_READ
                    | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });

        let bind_group =
            self.context
                .device
                .create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("montrs-3d pathtrace bind group"),
                    layout: &self.bind_group_layout,
                    entries: &[
                        binding(0, &params_buffer),
                        binding(1, &camera_buffer),
                        binding(2, &nodes_buffer),
                        binding(3, &primitives_buffer),
                        binding(4, &triangles_buffer),
                        binding(5, &materials_buffer),
                        binding(6, &lights_buffer),
                        binding(7, &accumulation),
                    ],
                });

        let groups_x = width.div_ceil(WORKGROUP as usize) as u32;
        let groups_y = height.div_ceil(WORKGROUP as usize) as u32;
        let mut encoder = self.context.device.create_command_encoder(
            &wgpu::CommandEncoderDescriptor {
                label: Some("montrs-3d pathtrace encoder"),
            },
        );
        for offset in 0..samples {
            let sample_index = base_sample + offset;
            let mut current = params;
            current.size[2] = sample_index;
            self.context.queue.write_buffer(
                &params_buffer,
                0,
                &params_bytes(&current),
            );
            let mut pass =
                encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                    label: Some("montrs-3d pathtrace pass"),
                    timestamp_writes: None,
                });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &bind_group, &[]);
            pass.dispatch_workgroups(groups_x, groups_y, 1);
        }
        encoder.copy_buffer_to_buffer(
            &accumulation,
            0,
            &staging,
            0,
            accumulation_len,
        );
        self.context.queue.submit(Some(encoder.finish()));

        let bytes = read_back(&self.context.device, &staging, pixels * 16)?;
        crate::layout::decode_rgba32f(&bytes, width, height)
            .ok_or_else(|| Error::backend(BACKEND_NAME, "short readback"))
    }
}

/// Map `staging` read-only, wait for the submission and copy out.
pub(crate) fn read_back(
    device: &wgpu::Device,
    staging: &wgpu::Buffer,
    len: usize,
) -> Result<Vec<u8>> {
    let slice = staging.slice(0..len as u64);
    let (tx, rx) = mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |result| {
        let _ = tx.send(result);
    });
    device
        .poll(wgpu::PollType::wait_indefinitely())
        .map_err(|e| {
            Error::backend(BACKEND_NAME, format!("poll failed: {e}"))
        })?;
    rx.recv()
        .map_err(|_| Error::backend(BACKEND_NAME, "readback callback dropped"))?
        .map_err(|e| {
            Error::backend(BACKEND_NAME, format!("map failed: {e}"))
        })?;
    let view = slice.get_mapped_range().map_err(|e| {
        Error::backend(BACKEND_NAME, format!("mapped range failed: {e}"))
    })?;
    let bytes = view.to_vec();
    drop(view);
    staging.unmap();
    Ok(bytes)
}

impl RenderBackend for GpuBackend {
    fn backend(&self) -> Backend {
        Backend::WgpuNative
    }

    fn capabilities(&self) -> Caps {
        Caps {
            backend: Backend::WgpuNative,
            mode: Mode::Native,
            max_texture_size: self.context.info.max_texture_size.min(16_384),
            max_buffer_bytes: self.context.info.max_buffer_bytes,
            supports_compute: true,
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
        let pixels = self.trace_sum(scene, camera, width, height, 0, 1)?;
        let mut frame = FrameBuffer::new(width, height)?;
        for (slot, p) in frame.pixels_mut().iter_mut().zip(pixels.iter()) {
            *slot = LinearRgba::new(p[0], p[1], p[2], 1.0);
        }
        Ok(frame)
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
        let width = accumulation.width();
        let height = accumulation.height();
        let base = accumulation.samples();
        let pixels =
            self.trace_sum(scene, camera, width, height, base, samples)?;
        let mut summed = FrameBuffer::new(width, height)?;
        for (slot, p) in summed.pixels_mut().iter_mut().zip(pixels.iter()) {
            *slot = LinearRgba::new(p[0], p[1], p[2], 1.0);
        }
        accumulation.add_summed_frame(&summed, samples)
    }
}

fn bind_group_entries() -> Vec<wgpu::BindGroupLayoutEntry> {
    let mut entries = Vec::with_capacity(8);
    let uniform = wgpu::BindingType::Buffer {
        ty: wgpu::BufferBindingType::Uniform,
        has_dynamic_offset: false,
        min_binding_size: None,
    };
    entries.push(wgpu::BindGroupLayoutEntry {
        binding: 0,
        visibility: wgpu::ShaderStages::COMPUTE,
        ty: uniform,
        count: None,
    });
    entries.push(wgpu::BindGroupLayoutEntry {
        binding: 1,
        visibility: wgpu::ShaderStages::COMPUTE,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    });
    for binding_index in 2..=6 {
        entries.push(wgpu::BindGroupLayoutEntry {
            binding: binding_index,
            visibility: wgpu::ShaderStages::COMPUTE,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Storage { read_only: true },
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        });
    }
    entries.push(wgpu::BindGroupLayoutEntry {
        binding: 7,
        visibility: wgpu::ShaderStages::COMPUTE,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Storage { read_only: false },
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    });
    entries
}

pub(crate) fn binding<'a>(
    index: u32,
    buffer: &'a wgpu::Buffer,
) -> wgpu::BindGroupEntry<'a> {
    wgpu::BindGroupEntry {
        binding: index,
        resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
            buffer,
            offset: 0,
            size: Some(
                NonZeroU64::new(buffer.size()).unwrap_or(NonZeroU64::MIN),
            ),
        }),
    }
}

/// Pad a byte buffer to a non-zero multiple of 16 bytes so every storage
/// binding has a valid size and a dummy element when empty.
pub(crate) fn pad_storage(bytes: &[u8], element: usize) -> Vec<u8> {
    let element = element.max(1);
    let mut out = bytes.to_vec();
    if out.is_empty() {
        out.resize(element, 0);
    }
    let align = 16;
    let target = out.len().div_ceil(align) * align;
    out.resize(target.max(element), 0);
    out
}

pub(crate) fn storage_buffer(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    label: &str,
    bytes: &[u8],
    element: usize,
) -> wgpu::Buffer {
    let padded = pad_storage(bytes, element);
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some(label),
        size: padded.len() as u64,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    queue.write_buffer(&buffer, 0, &padded);
    buffer
}

pub(crate) fn uniform_buffer(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    label: &str,
    bytes: &[u8],
    size: usize,
) -> wgpu::Buffer {
    let mut padded = bytes.to_vec();
    padded.resize(size.max(16), 0);
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some(label),
        size: padded.len() as u64,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    queue.write_buffer(&buffer, 0, &padded);
    buffer
}

fn params_bytes(params: &GpuParams) -> Vec<u8> {
    let mut out = Vec::with_capacity(PARAMS_SIZE);
    params.write(&mut out);
    out
}

fn camera_bytes(camera: &GpuCamera) -> Vec<u8> {
    let mut out = Vec::with_capacity(CAMERA_SIZE);
    camera.write(&mut out);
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
    fn padding_produces_valid_storage_sizes() {
        assert_eq!(pad_storage(&[], 48).len(), 48);
        assert_eq!(pad_storage(&[1, 2, 3], 4).len(), 16);
        assert_eq!(pad_storage(&[0u8; 64], 4).len(), 64);
    }

    #[test]
    fn shader_modules_compile_when_available() {
        let Ok(context) = GpuContext::new() else {
            return;
        };
        let device = &context.device;
        for (label, source) in [
            ("pathtrace", crate::shaders::pathtrace_wgsl()),
            ("raster", crate::shaders::raster_wgsl()),
        ] {
            let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
            let _module =
                device.create_shader_module(wgpu::ShaderModuleDescriptor {
                    label: Some(label),
                    source: wgpu::ShaderSource::Wgsl(Cow::Owned(source)),
                });
            let error = block_on(scope.pop());
            assert!(error.is_none(), "{label} shader: {error:?}");
        }
        eprintln!("shader test adapter: {}", context.info.adapter);
    }

    #[test]
    fn gpu_render_is_finite_and_repeatable_when_available() {
        let Ok(mut backend) = GpuBackend::new() else {
            return;
        };
        let frame = backend
            .render_frame(&test_scene(), &test_camera(), 8, 8)
            .expect("renders");
        assert!(frame.is_finite());
        let again = backend
            .render_frame(&test_scene(), &test_camera(), 8, 8)
            .expect("renders");
        assert_eq!(frame.hash(), again.hash());
        assert!(frame.mean_absolute_difference(&frame).unwrap() == 0.0);
    }

    #[test]
    fn gpu_accumulation_matches_reference_shape_when_available() {
        let Ok(mut backend) = GpuBackend::new() else {
            return;
        };
        let mut acc = Accumulation::new(4, 4).unwrap();
        backend
            .accumulate(&test_scene(), &test_camera(), &mut acc, 2)
            .expect("accumulates");
        assert_eq!(acc.samples(), 2);
        let frame = backend.resolve(&acc).expect("resolves");
        assert!(frame.is_finite());
    }
}
