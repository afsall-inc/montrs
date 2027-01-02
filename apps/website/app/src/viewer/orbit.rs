// This file is part of montrs.
// Copyright (C) 2026-Present Afsall Inc.
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Orbit camera for the website 3D viewer.

use montrs_math::{Mat4, Vec3, Vec4};

/// Spherical orbit camera around a target point.
#[derive(Clone, Copy, Debug)]
pub struct OrbitCam {
    /// Horizontal angle in radians.
    pub yaw: f32,
    /// Vertical angle in radians.
    pub pitch: f32,
    /// Distance from the target in metres.
    pub dist: f32,
    /// Point the camera orbits.
    pub target: Vec3,
    /// Closest allowed distance.
    pub min_dist: f32,
    /// Furthest allowed distance.
    pub max_dist: f32,
    /// Vertical field of view in radians.
    pub fov: f32,
}

/// Saved default view.
#[derive(Clone, Copy, Debug)]
pub struct HomeView {
    pub yaw: f32,
    pub pitch: f32,
    pub dist: f32,
    pub target: Vec3,
    pub fov: f32,
}

impl OrbitCam {
    /// Initial view used before a scene provides its own framing.
    pub fn initial() -> Self {
        Self {
            yaw: 0.7,
            pitch: 0.3,
            dist: 5.0,
            target: Vec3::zero(),
            min_dist: 0.8,
            max_dist: 40.0,
            fov: core::f32::consts::FRAC_PI_4,
        }
    }

    /// Eye position derived from the spherical coordinates.
    pub fn eye(&self) -> Vec3 {
        let cp = self.pitch.cos();
        let sp = self.pitch.sin();
        Vec3::new(
            self.target.x + self.dist * cp * self.yaw.sin(),
            self.target.y + self.dist * sp,
            self.target.z + self.dist * cp * self.yaw.cos(),
        )
    }

    /// Right-hand camera basis vector perpendicular to the view direction.
    pub fn right(&self) -> Vec3 {
        let eye = self.eye();
        Vec3::new(0.0, 1.0, 0.0)
            .cross(eye - self.target)
            .normalize_or_zero()
    }

    /// Eye position and combined view-projection matrix for WebGL.
    pub fn view_projection(&self, aspect: f32) -> (Vec3, Mat4) {
        let eye = self.eye();
        let up = Vec3::new(0.0, 1.0, 0.0);
        let view =
            Mat4::look_at(eye, self.target, up).unwrap_or_else(Mat4::identity);
        let near = (self.dist * 0.02).max(0.01);
        let far = (self.dist * 60.0).max(200.0);
        let projection = gl_perspective(
            self.fov.clamp(0.1, 2.6),
            aspect.max(1.0e-3),
            near,
            far,
        );
        (eye, projection.mul_mat4(view))
    }

    /// Clamp the distance to `[min_dist, max_dist]`.
    pub fn clamp_dist(&mut self) {
        self.dist = self.dist.clamp(self.min_dist, self.max_dist);
    }
}

/// Right-handed perspective projection with OpenGL `[-1, 1]` depth.
///
/// `montrs_math::Mat4::perspective` targets WebGPU's `[0, 1]` clip depth, so
/// the browser viewer carries its own GL-compatible variant.
pub fn gl_perspective(fov_y: f32, aspect: f32, near: f32, far: f32) -> Mat4 {
    let f = 1.0 / (fov_y * 0.5).tan();
    let nf = 1.0 / (near - far);
    Mat4::from_cols(
        Vec4::new(f / aspect, 0.0, 0.0, 0.0),
        Vec4::new(0.0, f, 0.0, 0.0),
        Vec4::new(0.0, 0.0, (far + near) * nf, -1.0),
        Vec4::new(0.0, 0.0, 2.0 * far * near * nf, 0.0),
    )
}
