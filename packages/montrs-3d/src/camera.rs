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

//! Cameras: view/projection matrices, thin-lens depth of field and primary
//! ray generation.

use crate::error::{Error, Result};
use montrs_math::{DVec2, Mat4, Vec3};

/// A ray in world space.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ray {
    /// Origin.
    pub origin: Vec3,
    /// Unit direction.
    pub dir: Vec3,
}

impl Ray {
    /// Build a ray; the direction is not normalised.
    pub const fn new(origin: Vec3, dir: Vec3) -> Self {
        Self { origin, dir }
    }

    /// Point at distance `t`.
    pub fn at(&self, t: f32) -> Vec3 {
        self.origin + self.dir * t
    }

    /// `true` when both origin and direction are finite and the direction is
    /// non-zero.
    pub fn is_valid(&self) -> bool {
        self.origin.is_finite()
            && self.dir.is_finite()
            && self.dir.length_squared() > 0.0
    }
}

/// A pinhole camera with an optional thin lens.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera {
    /// Eye position.
    pub position: Vec3,
    /// Point the camera looks at.
    pub target: Vec3,
    /// Approximate up vector.
    pub up: Vec3,
    /// Vertical field of view in radians.
    pub fov_y_radians: f32,
    /// Width divided by height.
    pub aspect: f32,
    /// Lens aperture radius in world units (zero disables depth of field).
    pub aperture: f32,
    /// Focus distance in world units.
    pub focus_distance: f32,
}

impl Camera {
    /// Build a camera with no depth of field.
    pub fn new(
        position: Vec3,
        target: Vec3,
        up: Vec3,
        fov_y_radians: f32,
        aspect: f32,
    ) -> Result<Self> {
        let camera = Self {
            position,
            target,
            up,
            fov_y_radians,
            aspect,
            aperture: 0.0,
            focus_distance: 1.0,
        };
        camera.validate()?;
        Ok(camera)
    }

    /// Enable thin-lens depth of field.
    pub fn with_depth_of_field(
        mut self,
        aperture: f32,
        focus_distance: f32,
    ) -> Self {
        self.aperture = aperture;
        self.focus_distance = focus_distance;
        self
    }

    /// Reject degenerate cameras.
    pub fn validate(&self) -> Result<()> {
        if !self.position.is_finite()
            || !self.target.is_finite()
            || !self.up.is_finite()
        {
            return Err(Error::invalid_scene("camera vectors must be finite"));
        }
        if !self.fov_y_radians.is_finite()
            || self.fov_y_radians <= 0.0
            || self.fov_y_radians >= core::f32::consts::PI
        {
            return Err(Error::invalid_scene(format!(
                "fov {} is outside (0, pi)",
                self.fov_y_radians
            )));
        }
        if !self.aspect.is_finite() || self.aspect <= 0.0 {
            return Err(Error::invalid_scene(format!(
                "aspect {} is not positive",
                self.aspect
            )));
        }
        if !self.aperture.is_finite() || self.aperture < 0.0 {
            return Err(Error::invalid_scene(
                "aperture must be finite and non-negative",
            ));
        }
        if !self.focus_distance.is_finite() || self.focus_distance <= 0.0 {
            return Err(Error::invalid_scene(
                "focus distance must be positive",
            ));
        }
        if self.basis().is_none() {
            return Err(Error::invalid_scene(
                "camera view direction and up vector are degenerate",
            ));
        }
        Ok(())
    }

    /// Orthonormal camera basis `(forward, right, up)`.
    pub fn basis(&self) -> Option<(Vec3, Vec3, Vec3)> {
        let forward = (self.target - self.position).try_normalize()?;
        let right = forward.cross(self.up).try_normalize()?;
        let up = right.cross(forward);
        Some((forward, right, up))
    }

    /// View matrix.
    pub fn view_matrix(&self) -> Option<Mat4> {
        Mat4::look_at(self.position, self.target, self.up)
    }

    /// Perspective projection with `[0, 1]` depth.
    pub fn projection_matrix(&self, near: f32, far: f32) -> Option<Mat4> {
        Mat4::perspective(self.fov_y_radians, self.aspect, near, far)
    }

    /// Primary ray through normalised image coordinates `(u, v)`, with `u`
    /// running left to right and `v` top to bottom. `lens` is a sample in the
    /// unit disk used for depth of field.
    pub fn ray(&self, u: f32, v: f32, lens: DVec2) -> Option<Ray> {
        let (forward, right, up) = self.basis()?;
        if !u.is_finite()
            || !v.is_finite()
            || !lens.x.is_finite()
            || !lens.y.is_finite()
        {
            return None;
        }
        let half_h = (self.fov_y_radians * 0.5).tan();
        let half_w = half_h * self.aspect;
        let dir = forward
            + right * ((2.0 * u - 1.0) * half_w)
            + up * ((1.0 - 2.0 * v) * half_h);
        let dir = dir.try_normalize()?;
        if self.aperture <= 0.0 {
            return Some(Ray::new(self.position, dir));
        }
        let offset =
            (right * (lens.x as f32) + up * (lens.y as f32)) * self.aperture;
        let cos = dir.dot(forward);
        if cos <= 0.0 {
            return None;
        }
        let focus_point = self.position + dir * (self.focus_distance / cos);
        let origin = self.position + offset;
        let dir = (focus_point - origin).try_normalize()?;
        Some(Ray::new(origin, dir))
    }

    /// Normalised image coordinates for a pixel plus a sub-pixel jitter.
    pub fn pixel_uv(
        x: usize,
        y: usize,
        width: usize,
        height: usize,
        jitter: DVec2,
    ) -> Option<(f32, f32)> {
        if width == 0 || height == 0 || x >= width || y >= height {
            return None;
        }
        let u = (x as f64 + jitter.x) / width as f64;
        let v = (y as f64 + jitter.y) / height as f64;
        Some((u as f32, v as f32))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn camera() -> Camera {
        Camera::new(
            Vec3::new(0.0, 0.0, 5.0),
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(0.0, 1.0, 0.0),
            core::f32::consts::FRAC_PI_3,
            16.0 / 9.0,
        )
        .expect("valid camera")
    }

    #[test]
    fn rejects_degenerate_cameras() {
        assert!(
            Camera::new(
                Vec3::zero(),
                Vec3::zero(),
                Vec3::new(0.0, 1.0, 0.0),
                1.0,
                1.0
            )
            .is_err()
        );
        assert!(
            Camera::new(
                Vec3::new(0.0, 0.0, 5.0),
                Vec3::zero(),
                Vec3::new(0.0, 0.0, 1.0),
                1.0,
                1.0
            )
            .is_err()
        );
        assert!(
            Camera::new(
                Vec3::new(0.0, 0.0, 5.0),
                Vec3::zero(),
                Vec3::new(0.0, 1.0, 0.0),
                0.0,
                1.0
            )
            .is_err()
        );
        assert!(
            Camera::new(
                Vec3::new(0.0, 0.0, 5.0),
                Vec3::zero(),
                Vec3::new(0.0, 1.0, 0.0),
                1.0,
                0.0
            )
            .is_err()
        );
    }

    #[test]
    fn centre_ray_points_at_target() {
        let cam = camera();
        let ray = cam.ray(0.5, 0.5, DVec2::new(0.0, 0.0)).expect("ray");
        assert!((ray.dir.z + 1.0).abs() < 1e-5);
        assert!((ray.dir.length() - 1.0).abs() < 1e-5);
        assert!(ray.is_valid());
    }

    #[test]
    fn corner_rays_are_symmetric() {
        let cam = camera();
        let left = cam.ray(0.0, 0.5, DVec2::new(0.0, 0.0)).unwrap();
        let right = cam.ray(1.0, 0.5, DVec2::new(0.0, 0.0)).unwrap();
        assert!((left.dir.x + right.dir.x).abs() < 1e-5);
        assert!(left.dir.x < 0.0 && right.dir.x > 0.0);
        let top = cam.ray(0.5, 0.0, DVec2::new(0.0, 0.0)).unwrap();
        let bottom = cam.ray(0.5, 1.0, DVec2::new(0.0, 0.0)).unwrap();
        assert!(top.dir.y > 0.0 && bottom.dir.y < 0.0);
    }

    #[test]
    fn depth_of_field_offsets_origin() {
        let cam = camera().with_depth_of_field(0.1, 5.0);
        let a = cam.ray(0.5, 0.5, DVec2::new(0.0, 0.0)).unwrap();
        let b = cam.ray(0.5, 0.5, DVec2::new(0.9, 0.0)).unwrap();
        assert!((a.origin - cam.position).length() < 1e-6);
        assert!((b.origin - cam.position).length() > 1e-3);
        // Both rays still converge on the focal plane.
        let focus_a = a.origin
            + a.dir * (5.0 / a.dir.dot(-Vec3::new(0.0, 0.0, 1.0)).abs());
        let focus_b = b.origin
            + b.dir * (5.0 / b.dir.dot(-Vec3::new(0.0, 0.0, 1.0)).abs());
        assert!((focus_a - focus_b).length() < 1e-3);
    }

    #[test]
    fn non_finite_samples_are_rejected() {
        let cam = camera();
        assert!(cam.ray(f32::NAN, 0.5, DVec2::new(0.0, 0.0)).is_none());
        assert!(cam.ray(0.5, 0.5, DVec2::new(f64::NAN, 0.0)).is_none());
    }

    #[test]
    fn matrices_are_available() {
        let cam = camera();
        assert!(cam.view_matrix().is_some());
        assert!(cam.projection_matrix(0.1, 100.0).is_some());
        assert!(cam.projection_matrix(1.0, 1.0).is_none());
        let (forward, right, up) = cam.basis().unwrap();
        assert!(forward.dot(right).abs() < 1e-6);
        assert!(right.dot(up).abs() < 1e-6);
    }

    #[test]
    fn pixel_uv_bounds() {
        assert!(Camera::pixel_uv(0, 0, 4, 4, DVec2::new(0.5, 0.5)).is_some());
        assert!(Camera::pixel_uv(4, 0, 4, 4, DVec2::new(0.0, 0.0)).is_none());
        assert!(Camera::pixel_uv(0, 0, 0, 4, DVec2::new(0.0, 0.0)).is_none());
        let (u, v) =
            Camera::pixel_uv(1, 2, 4, 4, DVec2::new(0.0, 0.0)).unwrap();
        assert!((u - 0.25).abs() < 1e-6);
        assert!((v - 0.5).abs() < 1e-6);
    }
}
