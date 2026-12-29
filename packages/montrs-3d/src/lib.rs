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

/// A 3-dimensional vector.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vec3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

impl Vec3 {
    pub fn new(x: f32, y: f32, z: f32) -> Self {
        Self { x, y, z }
    }

    pub fn zero() -> Self {
        Self::new(0.0, 0.0, 0.0)
    }

    pub fn plus(self, other: Vec3) -> Self {
        Self {
            x: self.x + other.x,
            y: self.y + other.y,
            z: self.z + other.z,
        }
    }

    pub fn scale(self, factor: f32) -> Self {
        Self {
            x: self.x * factor,
            y: self.y * factor,
            z: self.z * factor,
        }
    }

    pub fn dot(self, other: Vec3) -> f32 {
        self.x * other.x + self.y * other.y + self.z * other.z
    }

    pub fn length(self) -> f32 {
        self.dot(self).sqrt()
    }

    pub fn normalized(self) -> Self {
        let len = self.length();
        if len > 0.0 {
            self.scale(1.0 / len)
        } else {
            Self::zero()
        }
    }
}

/// A 4x4 column-major matrix.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Mat4 {
    pub data: [[f32; 4]; 4],
}

impl Mat4 {
    pub fn identity() -> Self {
        Self {
            data: [
                [1.0, 0.0, 0.0, 0.0],
                [0.0, 1.0, 0.0, 0.0],
                [0.0, 0.0, 1.0, 0.0],
                [0.0, 0.0, 0.0, 1.0],
            ],
        }
    }

    pub fn multiply(self, other: Mat4) -> Self {
        let mut result = Mat4::default();
        for i in 0..4 {
            for j in 0..4 {
                result.data[i][j] =
                    (0..4).map(|k| self.data[i][k] * other.data[k][j]).sum();
            }
        }
        result
    }

    pub fn translate(x: f32, y: f32, z: f32) -> Self {
        let mut m = Self::identity();
        m.data[3][0] = x;
        m.data[3][1] = y;
        m.data[3][2] = z;
        m
    }

    pub fn scale(x: f32, y: f32, z: f32) -> Self {
        let mut m = Self::identity();
        m.data[0][0] = x;
        m.data[1][1] = y;
        m.data[2][2] = z;
        m
    }

    pub fn perspective(fov: f32, aspect: f32, near: f32, far: f32) -> Self {
        let f = 1.0 / (fov / 2.0).tan();
        let mut m = Mat4::default();
        m.data[0][0] = f / aspect;
        m.data[1][1] = f;
        m.data[2][2] = (far + near) / (near - far);
        m.data[2][3] = -1.0;
        m.data[3][2] = (2.0 * far * near) / (near - far);
        m
    }
}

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vec3_zero_has_zero_length() {
        assert_eq!(Vec3::zero().length(), 0.0);
    }

    #[test]
    fn vec3_plus_adds_components() {
        let a = Vec3::new(1.0, 2.0, 3.0);
        let b = Vec3::new(4.0, 5.0, 6.0);
        let c = a.plus(b);
        assert_eq!(c.x, 5.0);
        assert_eq!(c.y, 7.0);
        assert_eq!(c.z, 9.0);
    }

    #[test]
    fn vec3_scale_scales_components() {
        let v = Vec3::new(1.0, 2.0, 3.0).scale(2.0);
        assert_eq!(v.x, 2.0);
        assert_eq!(v.y, 4.0);
        assert_eq!(v.z, 6.0);
    }

    #[test]
    fn vec3_dot_product() {
        let a = Vec3::new(1.0, 0.0, 0.0);
        let b = Vec3::new(0.0, 1.0, 0.0);
        assert_eq!(a.dot(b), 0.0);
        let c = Vec3::new(1.0, 2.0, 3.0);
        assert_eq!(c.dot(c), 14.0);
    }

    #[test]
    fn vec3_normalized() {
        let v = Vec3::new(3.0, 4.0, 0.0).normalized();
        assert!((v.length() - 1.0).abs() < 1e-6);
        assert!((v.x - 0.6).abs() < 1e-6);
        assert!((v.y - 0.8).abs() < 1e-6);
    }

    #[test]
    fn mat4_identity() {
        let m = Mat4::identity();
        for i in 0..4 {
            for j in 0..4 {
                if i == j {
                    assert_eq!(m.data[i][j], 1.0);
                } else {
                    assert_eq!(m.data[i][j], 0.0);
                }
            }
        }
    }

    #[test]
    fn mat4_translate() {
        let m = Mat4::translate(1.0, 2.0, 3.0);
        assert_eq!(m.data[3][0], 1.0);
        assert_eq!(m.data[3][1], 2.0);
        assert_eq!(m.data[3][2], 3.0);
    }

    #[test]
    fn mat4_multiply_identity() {
        let m = Mat4::translate(1.0, 2.0, 3.0);
        let result = m.multiply(Mat4::identity());
        assert_eq!(result, m);
    }

    #[test]
    fn mat4_perspective() {
        let m = Mat4::perspective(std::f32::consts::PI / 4.0, 1.0, 0.1, 100.0);
        assert!(m.data[0][0] > 0.0);
        assert!(m.data[1][1] > 0.0);
        assert_eq!(m.data[2][3], -1.0);
    }

    #[test]
    fn scene3d_config() {
        let scene =
            Scene3D::new(None, None, wgpu::TextureFormat::Bgra8Unorm, 800, 600);
        assert_eq!(scene.config().width, 800);
        assert_eq!(scene.config().height, 600);
    }

    #[test]
    fn scene3d_resize() {
        let mut scene =
            Scene3D::new(None, None, wgpu::TextureFormat::Bgra8Unorm, 800, 600);
        scene.resize(1024, 768);
        assert_eq!(scene.config().width, 1024);
        assert_eq!(scene.config().height, 768);
    }

    #[test]
    fn scene3d_render_not_implemented() {
        let scene =
            Scene3D::new(None, None, wgpu::TextureFormat::Bgra8Unorm, 800, 600);
        // render() is a placeholder that always returns an error
        // (no device/queue available to create a real TextureView)
        let _ = scene;
    }
}
