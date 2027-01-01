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

//! Cameras and photography: projections, view matrices, depth of field,
//! exposure and sensor models.
//!
//! A [`Camera`] describes *how a scene is looked at*: a [`Projection`]
//! (perspective or orthographic), the [`SensorSize`] it is framed on, an
//! optional [`DepthOfField`] and an [`Exposure`] triple (ISO, shutter,
//! aperture). Nothing here touches a GPU; `montrs-3d` turns the matrices and
//! ray helpers into render state.
//!
//! # Conventions
//!
//! - Right-handed, the camera looks down its local `-Z` axis, `+Y` is up.
//! - Clip-space depth is `[0, 1]` (see [`montrs_math::Matrix4::perspective`]).
//! - Normalised device coordinates span `[-1, 1]` on X and Y; `v` points up.
//! - All angles are radians, all lengths metres unless a name says
//!   otherwise (sensor sizes and focal lengths are millimetres).

use montrs_math::{DMat4, DVec2, DVec3, DVec4};
use serde::{Deserialize, Serialize};

/// Identifier of a camera inside a [`crate::scene::Scene`].
#[derive(
    Clone,
    Copy,
    Debug,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    Serialize,
    Deserialize,
)]
pub struct CameraId(pub u32);

/// Errors produced by the camera module.
#[derive(Clone, Debug, PartialEq, thiserror::Error)]
pub enum CameraError {
    /// A numeric field is NaN or infinite.
    #[error("camera field `{field}` must be finite, got {value}")]
    NonFinite {
        /// Field name.
        field: &'static str,
        /// Offending value.
        value: f64,
    },
    /// The frustum cannot be built.
    #[error("degenerate camera frustum: {0}")]
    DegenerateFrustum(&'static str),
    /// The sensor has a non-positive or non-finite dimension.
    #[error(
        "sensor must have positive finite dimensions, got {width_mm} x \
         {height_mm} mm"
    )]
    InvalidSensor {
        /// Sensor width in millimetres.
        width_mm: f64,
        /// Sensor height in millimetres.
        height_mm: f64,
    },
    /// The aperture f-number is not positive and finite.
    #[error("aperture f-number must be positive and finite, got {0}")]
    InvalidAperture(f64),
    /// The focus distance is not positive and finite.
    #[error("focus distance must be positive and finite, got {0}")]
    InvalidFocusDistance(f64),
    /// The exposure triple is not usable.
    #[error("invalid exposure: {0}")]
    InvalidExposure(&'static str),
    /// A matrix could not be inverted.
    #[error("camera transform is singular")]
    SingularTransform,
    /// A depth-of-field query needs a focal length, which an orthographic
    /// camera does not have.
    #[error("camera has no focal length (orthographic projection)")]
    NoFocalLength,
    /// The camera has no depth-of-field settings.
    #[error("camera has no depth-of-field settings")]
    NoDepthOfField,
}

fn finite(field: &'static str, value: f64) -> Result<f64, CameraError> {
    if value.is_finite() {
        Ok(value)
    } else {
        Err(CameraError::NonFinite { field, value })
    }
}

/// Physical sensor size in millimetres.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct SensorSize {
    /// Width in millimetres.
    pub width_mm: f64,
    /// Height in millimetres.
    pub height_mm: f64,
}

impl SensorSize {
    /// Build a sensor, rejecting non-positive or non-finite dimensions.
    pub fn new(width_mm: f64, height_mm: f64) -> Result<Self, CameraError> {
        let sensor = Self {
            width_mm,
            height_mm,
        };
        if !sensor.is_valid() {
            return Err(CameraError::InvalidSensor {
                width_mm,
                height_mm,
            });
        }
        Ok(sensor)
    }

    /// 35 mm full frame (`36 x 24 mm`).
    pub fn full_frame() -> Self {
        Self {
            width_mm: 36.0,
            height_mm: 24.0,
        }
    }

    /// Super 35 motion-picture frame (`24.89 x 18.66 mm`).
    pub fn super35() -> Self {
        Self {
            width_mm: 24.89,
            height_mm: 18.66,
        }
    }

    /// APS-C (`23.6 x 15.6 mm`).
    pub fn aps_c() -> Self {
        Self {
            width_mm: 23.6,
            height_mm: 15.6,
        }
    }

    /// Micro four thirds (`17.3 x 13 mm`).
    pub fn micro_four_thirds() -> Self {
        Self {
            width_mm: 17.3,
            height_mm: 13.0,
        }
    }

    /// 645 medium format (`56 x 41.5 mm`).
    pub fn medium_format_645() -> Self {
        Self {
            width_mm: 56.0,
            height_mm: 41.5,
        }
    }

    /// `true` when both dimensions are positive and finite.
    pub fn is_valid(&self) -> bool {
        self.width_mm.is_finite()
            && self.height_mm.is_finite()
            && self.width_mm > 0.0
            && self.height_mm > 0.0
    }

    /// Diagonal in millimetres.
    pub fn diagonal(&self) -> f64 {
        (self.width_mm * self.width_mm + self.height_mm * self.height_mm).sqrt()
    }

    /// Width divided by height; `None` for an invalid sensor.
    pub fn aspect(&self) -> Option<f64> {
        if !self.is_valid() {
            return None;
        }
        Some(self.width_mm / self.height_mm)
    }

    /// Crop factor relative to a 35 mm full-frame diagonal.
    pub fn crop_factor(&self) -> Option<f64> {
        if !self.is_valid() {
            return None;
        }
        Some(SensorSize::full_frame().diagonal() / self.diagonal())
    }
}

impl Default for SensorSize {
    fn default() -> Self {
        Self::full_frame()
    }
}

/// Perspective frustum.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Perspective {
    /// Vertical field of view in radians.
    pub fov_y_radians: f64,
    /// Width divided by height.
    pub aspect: f64,
    /// Near plane distance in metres (`> 0`).
    pub near: f64,
    /// Far plane distance in metres (`> near`).
    pub far: f64,
}

/// Orthographic frustum.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Orthographic {
    /// Visible height in metres at the near plane.
    pub height: f64,
    /// Width divided by height.
    pub aspect: f64,
    /// Near plane distance in metres (`> 0`).
    pub near: f64,
    /// Far plane distance in metres (`> near`).
    pub far: f64,
}

/// How a camera maps view space to clip space.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Projection {
    /// Perspective projection.
    Perspective(Perspective),
    /// Orthographic projection.
    Orthographic(Orthographic),
}

impl Projection {
    /// Near plane distance.
    pub fn near(&self) -> f64 {
        match self {
            Projection::Perspective(p) => p.near,
            Projection::Orthographic(o) => o.near,
        }
    }

    /// Far plane distance.
    pub fn far(&self) -> f64 {
        match self {
            Projection::Perspective(p) => p.far,
            Projection::Orthographic(o) => o.far,
        }
    }

    /// Aspect ratio of the projection.
    pub fn aspect(&self) -> f64 {
        match self {
            Projection::Perspective(p) => p.aspect,
            Projection::Orthographic(o) => o.aspect,
        }
    }

    /// Replace the aspect ratio.
    pub fn set_aspect(&mut self, aspect: f64) {
        match self {
            Projection::Perspective(p) => p.aspect = aspect,
            Projection::Orthographic(o) => o.aspect = aspect,
        }
    }

    /// Check the frustum.
    pub fn validate(&self) -> Result<(), CameraError> {
        let (near, far, aspect) = (self.near(), self.far(), self.aspect());
        finite("near", near)?;
        finite("far", far)?;
        finite("aspect", aspect)?;
        if near <= 0.0 {
            return Err(CameraError::DegenerateFrustum(
                "near plane must be positive",
            ));
        }
        if far <= near {
            return Err(CameraError::DegenerateFrustum(
                "far plane must exceed near",
            ));
        }
        if aspect <= 0.0 {
            return Err(CameraError::DegenerateFrustum(
                "aspect must be positive",
            ));
        }
        match self {
            Projection::Perspective(p) => {
                finite("fov_y_radians", p.fov_y_radians)?;
                if p.fov_y_radians <= 0.0
                    || p.fov_y_radians >= std::f64::consts::PI
                {
                    return Err(CameraError::DegenerateFrustum(
                        "vertical field of view must be within (0, pi)",
                    ));
                }
            }
            Projection::Orthographic(o) => {
                finite("height", o.height)?;
                if o.height <= 0.0 {
                    return Err(CameraError::DegenerateFrustum(
                        "height must be positive",
                    ));
                }
            }
        }
        Ok(())
    }

    /// The projection matrix, or `None` for a degenerate frustum.
    pub fn matrix(&self) -> Option<DMat4> {
        if self.validate().is_err() {
            return None;
        }
        match self {
            Projection::Perspective(p) => {
                DMat4::perspective(p.fov_y_radians, p.aspect, p.near, p.far)
            }
            Projection::Orthographic(o) => {
                let half_height = o.height / 2.0;
                let half_width = half_height * o.aspect;
                let depth = 1.0 / (o.near - o.far);
                Some(DMat4::from_cols(
                    DVec4::new(1.0 / half_width, 0.0, 0.0, 0.0),
                    DVec4::new(0.0, 1.0 / half_height, 0.0, 0.0),
                    DVec4::new(0.0, 0.0, depth, 0.0),
                    DVec4::new(0.0, 0.0, o.near * depth, 1.0),
                ))
            }
        }
    }
}

/// Thin-lens depth of field.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct DepthOfField {
    /// Distance of the focal plane from the camera, in metres.
    pub focus_distance: f64,
    /// Aperture f-number (`f/2.8` is `2.8`).
    pub aperture_fstop: f64,
    /// Number of aperture blades (`0` means a circular aperture).
    pub aperture_blades: u32,
    /// Rotation of the aperture polygon in radians.
    pub aperture_rotation: f64,
}

impl Default for DepthOfField {
    fn default() -> Self {
        Self {
            focus_distance: 2.0,
            aperture_fstop: 2.8,
            aperture_blades: 0,
            aperture_rotation: 0.0,
        }
    }
}

impl DepthOfField {
    /// Check the settings.
    pub fn validate(&self) -> Result<(), CameraError> {
        if !self.focus_distance.is_finite() || self.focus_distance <= 0.0 {
            return Err(CameraError::InvalidFocusDistance(self.focus_distance));
        }
        if !self.aperture_fstop.is_finite() || self.aperture_fstop <= 0.0 {
            return Err(CameraError::InvalidAperture(self.aperture_fstop));
        }
        finite("aperture_rotation", self.aperture_rotation)?;
        if self.aperture_blades > 64 {
            return Err(CameraError::DegenerateFrustum(
                "aperture blade count must not exceed 64",
            ));
        }
        Ok(())
    }

    /// Aperture diameter in metres for a focal length in millimetres.
    pub fn aperture_diameter(&self, focal_length_mm: f64) -> Option<f64> {
        if !focal_length_mm.is_finite() || focal_length_mm <= 0.0 {
            return None;
        }
        if self.validate().is_err() {
            return None;
        }
        Some((focal_length_mm * 1e-3) / self.aperture_fstop)
    }

    /// Circle of confusion on the sensor, in metres, for a point at `depth`.
    ///
    /// Uses the thin-lens relation `c = A * f * |d - s| / (d * (s - f))` with
    /// `A` the aperture diameter, `f` the focal length, `s` the focus distance
    /// and `d` the depth, all in metres. Returns `None` for unusable input or
    /// when the focus distance is shorter than the focal length.
    pub fn circle_of_confusion(
        &self,
        depth: f64,
        focal_length_mm: f64,
    ) -> Option<f64> {
        if !depth.is_finite() || depth <= 0.0 {
            return None;
        }
        let f = focal_length_mm * 1e-3;
        let aperture = self.aperture_diameter(focal_length_mm)?;
        let s = self.focus_distance;
        if s <= f {
            return None;
        }
        Some(aperture * f * (depth - s).abs() / (depth * (s - f)))
    }
}

/// Photographic exposure triple.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Exposure {
    /// Sensor sensitivity (ISO).
    pub iso: f64,
    /// Shutter time in seconds.
    pub shutter_seconds: f64,
    /// Aperture f-number.
    pub aperture_fstop: f64,
}

/// Calibration constant relating exposure value and scene luminance
/// (ISO 2720 reflected-light constant, in cd·s/m²).
pub const EXPOSURE_CALIBRATION_K: f64 = 12.5;

/// Mid-grey in linear light.
pub const MID_GREY: f64 = 0.18;

impl Default for Exposure {
    fn default() -> Self {
        Self {
            iso: 100.0,
            shutter_seconds: 1.0 / 125.0,
            aperture_fstop: 8.0,
        }
    }
}

impl Exposure {
    /// Build an exposure triple, rejecting non-positive or non-finite input.
    pub fn new(
        iso: f64,
        shutter_seconds: f64,
        aperture_fstop: f64,
    ) -> Result<Self, CameraError> {
        let exposure = Self {
            iso,
            shutter_seconds,
            aperture_fstop,
        };
        exposure.validate()?;
        Ok(exposure)
    }

    /// The classic "sunny 16" exposure (ISO 100, f/16, 1/100 s).
    pub fn sunny_sixteen() -> Self {
        Self {
            iso: 100.0,
            shutter_seconds: 1.0 / 100.0,
            aperture_fstop: 16.0,
        }
    }

    /// Check the triple.
    pub fn validate(&self) -> Result<(), CameraError> {
        if !self.iso.is_finite() || self.iso <= 0.0 {
            return Err(CameraError::InvalidExposure("ISO must be positive"));
        }
        if !self.shutter_seconds.is_finite() || self.shutter_seconds <= 0.0 {
            return Err(CameraError::InvalidExposure(
                "shutter time must be positive",
            ));
        }
        if !self.aperture_fstop.is_finite() || self.aperture_fstop <= 0.0 {
            return Err(CameraError::InvalidAperture(self.aperture_fstop));
        }
        Ok(())
    }

    /// Exposure value at ISO 100: `log2(N^2 / t) - log2(ISO / 100)`.
    pub fn ev100(&self) -> Option<f64> {
        self.validate().ok()?;
        let n = self.aperture_fstop;
        let value =
            (n * n / self.shutter_seconds).log2() - (self.iso / 100.0).log2();
        value.is_finite().then_some(value)
    }

    /// Scene luminance in cd/m² that exposes to mid-grey at these settings.
    ///
    /// From the ISO 2720 relation `N^2 / t = L * S / K`, so
    /// `L = K * N^2 / (t * S)`.
    pub fn scene_luminance(&self) -> Option<f64> {
        self.validate().ok()?;
        let n = self.aperture_fstop;
        let value =
            EXPOSURE_CALIBRATION_K * n * n / (self.shutter_seconds * self.iso);
        value.is_finite().then_some(value)
    }

    /// Multiplier that maps scene luminance (cd/m²) to a display-referred
    /// linear value where mid-grey is [`MID_GREY`].
    pub fn exposure_scale(&self) -> Option<f64> {
        let luminance = self.scene_luminance()?;
        if luminance <= 0.0 {
            return None;
        }
        Some(MID_GREY / luminance)
    }

    /// Build an exposure with a target EV100, a fixed ISO and aperture.
    ///
    /// The shutter time is solved from the EV definition; returns `None`
    /// when the result is not a usable positive time.
    pub fn from_ev100(
        ev100: f64,
        iso: f64,
        aperture_fstop: f64,
    ) -> Option<Self> {
        if !ev100.is_finite() || !iso.is_finite() || iso <= 0.0 {
            return None;
        }
        let n = aperture_fstop;
        let shutter = n * n / (2f64.powf(ev100) * (iso / 100.0));
        Self::new(iso, shutter, aperture_fstop).ok()
    }
}

/// A ray in world space produced by a camera.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct CameraRay {
    /// Ray origin in world space.
    pub origin: DVec3,
    /// Unit ray direction in world space.
    pub direction: DVec3,
}

impl CameraRay {
    /// The point `t` metres along the ray.
    pub fn at(&self, t: f64) -> DVec3 {
        self.origin + self.direction * t
    }
}

/// A point projected through a camera.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct ProjectedPoint {
    /// Normalised device coordinates: `x` and `y` in `[-1, 1]`, `z` in
    /// `[0, 1]` (clip-space depth).
    pub ndc: DVec3,
    /// Distance in front of the camera in metres.
    pub view_depth: f64,
}

/// A camera: projection, sensor, depth of field and exposure.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Camera {
    /// Human-readable name; may be empty.
    pub name: String,
    /// How view space maps to clip space.
    pub projection: Projection,
    /// Physical sensor size.
    pub sensor: SensorSize,
    /// Optional thin-lens depth of field.
    pub depth_of_field: Option<DepthOfField>,
    /// Photographic exposure.
    pub exposure: Exposure,
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            name: String::new(),
            projection: Projection::Perspective(Perspective {
                fov_y_radians: 60f64.to_radians(),
                aspect: 16.0 / 9.0,
                near: 0.1,
                far: 1000.0,
            }),
            sensor: SensorSize::full_frame(),
            depth_of_field: None,
            exposure: Exposure::default(),
        }
    }
}

impl Camera {
    /// A camera with the default perspective projection.
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            ..Self::default()
        }
    }

    /// A perspective camera with the vertical field of view in degrees.
    pub fn perspective(
        name: impl Into<String>,
        fov_y_degrees: f64,
        aspect: f64,
        near: f64,
        far: f64,
    ) -> Result<Self, CameraError> {
        let camera = Self {
            name: name.into(),
            projection: Projection::Perspective(Perspective {
                fov_y_radians: fov_y_degrees.to_radians(),
                aspect,
                near,
                far,
            }),
            sensor: SensorSize::full_frame(),
            depth_of_field: None,
            exposure: Exposure::default(),
        };
        camera.validate()?;
        Ok(camera)
    }

    /// An orthographic camera showing `height` metres vertically.
    pub fn orthographic(
        name: impl Into<String>,
        height: f64,
        aspect: f64,
        near: f64,
        far: f64,
    ) -> Result<Self, CameraError> {
        let camera = Self {
            name: name.into(),
            projection: Projection::Orthographic(Orthographic {
                height,
                aspect,
                near,
                far,
            }),
            sensor: SensorSize::full_frame(),
            depth_of_field: None,
            exposure: Exposure::default(),
        };
        camera.validate()?;
        Ok(camera)
    }

    /// Check the projection, sensor, depth of field and exposure.
    pub fn validate(&self) -> Result<(), CameraError> {
        self.projection.validate()?;
        if !self.sensor.is_valid() {
            return Err(CameraError::InvalidSensor {
                width_mm: self.sensor.width_mm,
                height_mm: self.sensor.height_mm,
            });
        }
        if let Some(dof) = &self.depth_of_field {
            dof.validate()?;
        }
        self.exposure.validate()
    }

    /// The projection matrix, or `None` for a degenerate frustum.
    pub fn projection_matrix(&self) -> Option<DMat4> {
        self.projection.matrix()
    }

    /// The view matrix for a camera placed at `world`, or `None` when the
    /// transform cannot be inverted.
    pub fn view_matrix(&self, world: &DMat4) -> Option<DMat4> {
        world.try_inverse()
    }

    /// `projection * view` for a camera placed at `world`.
    pub fn view_projection(&self, world: &DMat4) -> Option<DMat4> {
        Some(self.projection_matrix()? * self.view_matrix(world)?)
    }

    /// Vertical field of view in radians; `None` for an orthographic camera.
    pub fn fov_y_radians(&self) -> Option<f64> {
        match self.projection {
            Projection::Perspective(p) => Some(p.fov_y_radians),
            Projection::Orthographic(_) => None,
        }
    }

    /// Vertical field of view in degrees; `None` for an orthographic camera.
    pub fn fov_y_degrees(&self) -> Option<f64> {
        self.fov_y_radians().map(f64::to_degrees)
    }

    /// Horizontal field of view in radians; `None` for an orthographic
    /// camera or a degenerate frustum.
    pub fn fov_x_radians(&self) -> Option<f64> {
        let fov_y = self.fov_y_radians()?;
        let aspect = self.projection.aspect();
        if aspect <= 0.0 || !aspect.is_finite() {
            return None;
        }
        Some(2.0 * (aspect * (fov_y / 2.0).tan()).atan())
    }

    /// Focal length in millimetres implied by the vertical field of view and
    /// the sensor height; `None` for an orthographic camera.
    pub fn focal_length_mm(&self) -> Option<f64> {
        let fov_y = self.fov_y_radians()?;
        if !self.sensor.is_valid()
            || fov_y <= 0.0
            || fov_y >= std::f64::consts::PI
        {
            return None;
        }
        Some((self.sensor.height_mm / 2.0) / (fov_y / 2.0).tan())
    }

    /// Replace the vertical field of view from a focal length in millimetres.
    ///
    /// Returns `false` for an orthographic camera or an unusable focal
    /// length.
    pub fn set_focal_length_mm(&mut self, focal_length_mm: f64) -> bool {
        if !focal_length_mm.is_finite()
            || focal_length_mm <= 0.0
            || !self.sensor.is_valid()
        {
            return false;
        }
        let fov =
            2.0 * (self.sensor.height_mm / (2.0 * focal_length_mm)).atan();
        match &mut self.projection {
            Projection::Perspective(p) => {
                p.fov_y_radians = fov;
                true
            }
            Projection::Orthographic(_) => false,
        }
    }

    /// Circle of confusion on the sensor, in metres, for a point at `depth`.
    ///
    /// Returns `None` when the camera has no depth of field or no focal
    /// length.
    pub fn circle_of_confusion(&self, depth: f64) -> Option<f64> {
        let dof = self.depth_of_field.as_ref()?;
        let focal = self.focal_length_mm()?;
        dof.circle_of_confusion(depth, focal)
    }

    /// Circle of confusion in pixels for a point at `depth`, given the
    /// height of the rendered image in pixels.
    pub fn circle_of_confusion_pixels(
        &self,
        depth: f64,
        image_height_px: u32,
    ) -> Option<f64> {
        if image_height_px == 0 || !self.sensor.is_valid() {
            return None;
        }
        let coc = self.circle_of_confusion(depth)?;
        Some(coc * 1e3 * f64::from(image_height_px) / self.sensor.height_mm)
    }

    /// A point on the aperture disk, in metres, for a unit-square sample.
    ///
    /// Uses the concentric disk mapping so the sample distribution is
    /// deterministic and free of rejection sampling. Returns `None` when the
    /// camera has no depth of field or focal length.
    pub fn aperture_sample(&self, u: DVec2) -> Option<DVec2> {
        let dof = self.depth_of_field.as_ref()?;
        let radius = dof.aperture_diameter(self.focal_length_mm()?)? / 2.0;
        let disk = montrs_math::sampling::concentric_disk(u);
        Some(DVec2::new(disk.x * radius, disk.y * radius))
    }

    /// The world-space ray through a normalised device coordinate.
    ///
    /// `ndc.x` and `ndc.y` span `[-1, 1]` with `+Y` up. Returns `None` when
    /// the frustum or the camera transform is degenerate.
    pub fn ray(&self, world: &DMat4, ndc: DVec2) -> Option<CameraRay> {
        if !ndc.is_finite() {
            return None;
        }
        self.projection.validate().ok()?;
        let (origin_view, direction_view) = match self.projection {
            Projection::Perspective(p) => {
                let tan = (p.fov_y_radians / 2.0).tan();
                (
                    DVec3::zero(),
                    DVec3::new(ndc.x * tan * p.aspect, ndc.y * tan, -1.0),
                )
            }
            Projection::Orthographic(o) => {
                let half_height = o.height / 2.0;
                (
                    DVec3::new(
                        ndc.x * half_height * o.aspect,
                        ndc.y * half_height,
                        0.0,
                    ),
                    DVec3::new(0.0, 0.0, -1.0),
                )
            }
        };
        let origin = world.transform_point(origin_view);
        let direction =
            world.transform_vector(direction_view).try_normalize()?;
        Some(CameraRay { origin, direction })
    }

    /// The world-space ray through pixel `(x, y)` of a `width` x `height`
    /// image, with the pixel centre sampled.
    pub fn ray_through_pixel(
        &self,
        world: &DMat4,
        x: u32,
        y: u32,
        width: u32,
        height: u32,
    ) -> Option<CameraRay> {
        if width == 0 || height == 0 || x >= width || y >= height {
            return None;
        }
        let ndc = DVec2::new(
            (f64::from(x) + 0.5) / f64::from(width) * 2.0 - 1.0,
            1.0 - (f64::from(y) + 0.5) / f64::from(height) * 2.0,
        );
        self.ray(world, ndc)
    }

    /// Project a world-space point.
    ///
    /// Returns `None` when the point is behind the near plane or the
    /// transform is degenerate.
    pub fn project(
        &self,
        world: &DMat4,
        point: DVec3,
    ) -> Option<ProjectedPoint> {
        let view = self.view_matrix(world)?;
        let projection = self.projection_matrix()?;
        let view_point = view.transform_point(point);
        let view_depth = -view_point.z;
        if !view_depth.is_finite() || view_depth < self.projection.near() {
            return None;
        }
        let clip = projection * view_point.extend(1.0);
        let ndc = clip.project()?;
        Some(ProjectedPoint { ndc, view_depth })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use montrs_math::{DQuat, DTransform};

    fn placement() -> DMat4 {
        DTransform {
            translation: DVec3::new(0.0, 0.0, 5.0),
            rotation: DQuat::identity(),
            scale: DVec3::new(1.0, 1.0, 1.0),
        }
        .to_matrix4()
    }

    #[test]
    fn perspective_projection_maps_near_and_far_to_zero_and_one() {
        let camera = Camera::perspective("cam", 60.0, 1.0, 0.1, 100.0).unwrap();
        let matrix = camera.projection_matrix().unwrap();
        let near = matrix * DVec4::new(0.0, 0.0, -0.1, 1.0);
        let far = matrix * DVec4::new(0.0, 0.0, -100.0, 1.0);
        assert!(near.project().unwrap().z.abs() < 1e-9);
        assert!((far.project().unwrap().z - 1.0).abs() < 1e-9);
    }

    #[test]
    fn orthographic_projection_maps_near_and_far_to_zero_and_one() {
        let camera =
            Camera::orthographic("ortho", 2.0, 2.0, 1.0, 11.0).unwrap();
        let matrix = camera.projection_matrix().unwrap();
        let near = matrix * DVec4::new(0.0, 0.0, -1.0, 1.0);
        let far = matrix * DVec4::new(0.0, 0.0, -11.0, 1.0);
        assert!(near.project().unwrap().z.abs() < 1e-12);
        assert!((far.project().unwrap().z - 1.0).abs() < 1e-12);
        let edge = matrix * DVec4::new(2.0, 1.0, -5.0, 1.0);
        let ndc = edge.project().unwrap();
        assert!((ndc.x - 1.0).abs() < 1e-12);
        assert!((ndc.y - 1.0).abs() < 1e-12);
    }

    #[test]
    fn degenerate_cameras_are_rejected() {
        assert!(Camera::perspective("x", 60.0, 0.0, 0.1, 10.0).is_err());
        assert!(Camera::perspective("x", 60.0, 1.0, 10.0, 1.0).is_err());
        assert!(Camera::perspective("x", 0.0, 1.0, 0.1, 10.0).is_err());
        assert!(Camera::perspective("x", 400.0, 1.0, 0.1, 10.0).is_err());
        assert!(Camera::orthographic("x", 0.0, 1.0, 0.1, 10.0).is_err());
        assert!(Camera::perspective("x", f64::NAN, 1.0, 0.1, 10.0).is_err());
        let mut camera = Camera::new("c");
        camera.sensor = SensorSize {
            width_mm: 0.0,
            height_mm: 24.0,
        };
        assert!(camera.validate().is_err());
        assert!(camera.projection_matrix().is_some());
    }

    #[test]
    fn sensor_helpers() {
        let full = SensorSize::full_frame();
        assert!((full.diagonal() - 43.266).abs() < 1e-2);
        assert!((full.crop_factor().unwrap() - 1.0).abs() < 1e-12);
        assert!((full.aspect().unwrap() - 1.5).abs() < 1e-12);
        let aps = SensorSize::aps_c();
        assert!(aps.crop_factor().unwrap() > 1.0);
        assert!(SensorSize::new(0.0, 1.0).is_err());
        assert!(SensorSize::new(f64::NAN, 1.0).is_err());
    }

    #[test]
    fn focal_length_roundtrips_with_field_of_view() {
        let mut camera =
            Camera::perspective("cam", 60.0, 1.5, 0.1, 100.0).unwrap();
        let focal = camera.focal_length_mm().unwrap();
        assert!((focal - 20.78).abs() < 0.01, "{focal}");
        assert!(camera.set_focal_length_mm(35.0));
        let fov = camera.fov_y_degrees().unwrap();
        assert!((fov - 37.85).abs() < 0.01, "{fov}");
        assert!(!camera.set_focal_length_mm(0.0));
        let ortho = Camera::orthographic("o", 2.0, 1.0, 0.1, 10.0).unwrap();
        assert_eq!(ortho.focal_length_mm(), None);
        assert!(!ortho.clone().set_focal_length_mm(35.0));
    }

    #[test]
    fn centre_ray_points_down_negative_z() {
        let camera = Camera::perspective("cam", 60.0, 1.0, 0.1, 100.0).unwrap();
        let ray = camera.ray(&placement(), DVec2::new(0.0, 0.0)).unwrap();
        assert!((ray.origin.z - 5.0).abs() < 1e-12);
        assert!((ray.direction.z + 1.0).abs() < 1e-12);
        let corner = camera.ray(&placement(), DVec2::new(1.0, 1.0)).unwrap();
        assert!(corner.direction.x > 0.0);
        assert!(corner.direction.y > 0.0);
        assert!(corner.direction.length() > 0.99);
        assert!(
            camera
                .ray(&placement(), DVec2::new(f64::NAN, 0.0))
                .is_none()
        );
    }

    #[test]
    fn orthographic_rays_share_a_direction() {
        let camera = Camera::orthographic("o", 2.0, 1.0, 0.1, 10.0).unwrap();
        let world = DMat4::identity();
        let a = camera.ray(&world, DVec2::new(-1.0, 0.0)).unwrap();
        let b = camera.ray(&world, DVec2::new(1.0, 0.0)).unwrap();
        assert!((a.direction - b.direction).length() < 1e-12);
        assert!((a.origin.x + 1.0).abs() < 1e-12);
        assert!((b.origin.x - 1.0).abs() < 1e-12);
    }

    #[test]
    fn pixel_rays_cover_the_frame() {
        let camera = Camera::perspective("cam", 60.0, 2.0, 0.1, 100.0).unwrap();
        let world = DMat4::identity();
        let top_left = camera.ray_through_pixel(&world, 0, 0, 8, 4).unwrap();
        assert!(top_left.direction.x < 0.0);
        assert!(top_left.direction.y > 0.0);
        let bottom_right =
            camera.ray_through_pixel(&world, 7, 3, 8, 4).unwrap();
        assert!(bottom_right.direction.x > 0.0);
        assert!(bottom_right.direction.y < 0.0);
        assert!(camera.ray_through_pixel(&world, 8, 0, 8, 4).is_none());
        assert!(camera.ray_through_pixel(&world, 0, 0, 0, 4).is_none());
    }

    #[test]
    fn projection_roundtrips_through_ray_generation() {
        let camera =
            Camera::perspective("cam", 60.0, 16.0 / 9.0, 0.1, 100.0).unwrap();
        let world = placement();
        let point = DVec3::new(1.0, 0.5, 0.0);
        let projected = camera.project(&world, point).unwrap();
        assert!(projected.view_depth > 4.9 && projected.view_depth < 5.1);
        let ray = camera
            .ray(&world, DVec2::new(projected.ndc.x, projected.ndc.y))
            .unwrap();
        let hit = ray.at(projected.view_depth / -ray.direction.z);
        assert!((hit - point).length() < 1e-9, "{hit:?}");
        assert!(camera.project(&world, DVec3::new(0.0, 0.0, 10.0)).is_none());
    }

    #[test]
    fn depth_of_field_grows_away_from_the_focal_plane() {
        let mut camera =
            Camera::perspective("cam", 60.0, 1.5, 0.1, 100.0).unwrap();
        camera.depth_of_field = Some(DepthOfField {
            focus_distance: 2.0,
            aperture_fstop: 2.0,
            aperture_blades: 0,
            aperture_rotation: 0.0,
        });
        let focal = camera.focal_length_mm().unwrap();
        assert!((camera.circle_of_confusion(2.0).unwrap()).abs() < 1e-12);
        let near = camera.circle_of_confusion(1.0).unwrap();
        let far = camera.circle_of_confusion(20.0).unwrap();
        assert!(near > 0.0 && far > 0.0);
        let pixels = camera.circle_of_confusion_pixels(1.0, 1080).unwrap();
        assert!(pixels > 0.0);
        assert_eq!(camera.circle_of_confusion_pixels(1.0, 0), None);
        assert_eq!(camera.circle_of_confusion(0.0), None);
        let sample = camera.aperture_sample(DVec2::new(0.5, 0.5)).unwrap();
        assert!(sample.length() < 1e-12);
        let rim = camera.aperture_sample(DVec2::new(1.0, 0.5)).unwrap();
        assert!(rim.length() <= focal * 1e-3 / 2.0 / 2.0 + 1e-12);
        camera.depth_of_field = Some(DepthOfField {
            focus_distance: f64::NAN,
            ..DepthOfField::default()
        });
        assert!(camera.circle_of_confusion(1.0).is_none());
    }

    #[test]
    fn exposure_model_is_consistent() {
        let exposure = Exposure::new(100.0, 1.0 / 100.0, 16.0).unwrap();
        let ev = exposure.ev100().unwrap();
        let expected_ev = (16.0f64 * 16.0 * 100.0).log2();
        assert!((ev - expected_ev).abs() < 1e-9, "{ev}");
        let luminance = exposure.scene_luminance().unwrap();
        assert!((luminance - 3200.0).abs() < 1e-6, "{luminance}");
        let scale = exposure.exposure_scale().unwrap();
        assert!((scale * luminance - MID_GREY).abs() < 1e-12);
        assert!(Exposure::new(0.0, 1.0, 8.0).is_err());
        assert!(Exposure::new(100.0, 0.0, 8.0).is_err());
        assert!(Exposure::new(100.0, 1.0, 0.0).is_err());
    }

    #[test]
    fn exposure_from_ev100_inverts_the_definition() {
        let exposure = Exposure::from_ev100(12.0, 200.0, 4.0).unwrap();
        assert!((exposure.ev100().unwrap() - 12.0).abs() < 1e-9);
        assert_eq!(Exposure::from_ev100(f64::NAN, 100.0, 4.0), None);
        assert_eq!(Exposure::from_ev100(12.0, 0.0, 4.0), None);
        assert_eq!(Exposure::sunny_sixteen().ev100().unwrap().round(), 15.0);
    }

    #[test]
    fn cameras_roundtrip_through_serde() {
        let mut camera =
            Camera::perspective("cam", 45.0, 1.5, 0.1, 100.0).unwrap();
        camera.sensor = SensorSize::aps_c();
        camera.depth_of_field = Some(DepthOfField::default());
        camera.exposure = Exposure::sunny_sixteen();
        let json = serde_json::to_string(&camera).unwrap();
        let back: Camera = serde_json::from_str(&json).unwrap();
        assert_eq!(back, camera);
        back.validate().unwrap();
    }
}
