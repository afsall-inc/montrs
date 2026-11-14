//! montrs-3d: a standalone wgpu 30 renderer for 3D scenes.
//!
//! This crate does **not** depend on `montrs-renderer` (which is pinned to wgpu
//! 0.19). It owns its own `wgpu::Device`/`Queue` and its own shader pipeline, so
//! 3D can move to wgpu 30 independently of the 2D renderer stack.
//!
//! TODO: implement proper wgpu 30 integration (camera, render pipeline,
//! geometry primitives, scene management). For now, the crate provides
//! basic structs and placeholder functions that compile.

use std::sync::Arc;

/// A stub renderer that will become a proper wgpu 30 scene renderer.
#[allow(dead_code)]
pub struct Scene3D {
    device: Option<Arc<wgpu::Device>>,
    queue: Option<Arc<wgpu::Queue>>,
    pipeline: Option<wgpu::RenderPipeline>,
    config: SurfaceConfig,
}

/// Surface configuration.
#[derive(Clone, Copy, Debug)]
pub struct SurfaceConfig {
    pub width: u32,
    pub height: u32,
    pub format: wgpu::TextureFormat,
}

impl Scene3D {
    /// Placeholder for renderer construction. Returns a dummy Scene3d.
    pub fn new(
        device: Option<Arc<wgpu::Device>>,
        queue: Option<Arc<wgpu::Queue>>,
        format: wgpu::TextureFormat,
        width: u32,
        height: u32,
    ) -> Self {
        Scene3D {
            device,
            queue,
            pipeline: None,
            config: SurfaceConfig {
                width,
                height,
                format,
            },
        }
    }

    /// Placeholder for rendering.
    pub fn render(&self, _view: &wgpu::TextureView) -> Result<(), String> {
        Err("montrs-3d: render() not yet implemented".to_string())
    }

    /// Placeholder for resize.
    pub fn resize(&mut self, width: u32, height: u32) {
        self.config.width = width;
        self.config.height = height;
    }

    /// Current surface configuration.
    pub fn config(&self) -> &SurfaceConfig {
        &self.config
    }
}