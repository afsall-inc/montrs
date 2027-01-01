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

//! Lights: area, point, spot, distant and environment emitters, photometric
//! units and IES profiles.
//!
//! A [`Light`] is *data only*: a [`LightKind`], a colour, an intensity with
//! explicit units, an optional IES distribution and a shadow flag. The
//! renderer in `montrs-3d` turns a light into GPU state.
//!
//! # Units
//!
//! [`LightUnits`] says whether `intensity` is radiometric or photometric.
//! Emitters (point, spot, area) store *flux* (watts or lumens); a
//! [`LightKind::Distant`] light stores *irradiance* (W/m²) or *illuminance*
//! (lux); a [`LightKind::Environment`] light stores a *radiance* scale. The
//! two are bridged by [`Light::luminous_efficacy`] (lumens per watt), which
//! defaults to the photopic peak of 683 lm/W.

pub mod ies;

use crate::texture::TextureId;
pub use ies::{IesDistribution, IesError, IesProfile, IesTilt};
use montrs_math::Rgb;
use serde::{Deserialize, Serialize};

/// Identifier of a light inside a [`crate::scene::Scene`].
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
pub struct LightId(pub u32);

/// Photopic peak luminous efficacy in lumens per watt (555 nm).
pub const MAX_LUMINOUS_EFFICACY: f64 = 683.0;

/// Errors produced by the light module.
#[derive(Clone, Debug, PartialEq, thiserror::Error)]
pub enum LightError {
    /// A numeric field is NaN or infinite.
    #[error("light field `{field}` must be finite, got {value}")]
    NonFinite {
        /// Field name.
        field: &'static str,
        /// Offending value.
        value: f64,
    },
    /// A dimension or radius is negative.
    #[error("light field `{field}` must not be negative, got {value}")]
    Negative {
        /// Field name.
        field: &'static str,
        /// Offending value.
        value: f64,
    },
    /// A spot cone is not usable.
    #[error("invalid spot cone: {0}")]
    InvalidCone(&'static str),
    /// The intensity is negative.
    #[error("light intensity must not be negative, got {0}")]
    NegativeIntensity(f64),
    /// The luminous efficacy is not positive and finite.
    #[error("luminous efficacy must be positive and finite, got {0}")]
    InvalidEfficacy(f64),
    /// A colour component is not finite.
    #[error("light colour must be finite")]
    InvalidColor,
    /// The attached IES profile could not be used.
    #[error("light IES profile is invalid: {0}")]
    Ies(#[from] IesError),
}

/// Shape of an area light.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum AreaShape {
    /// A rectangle in the light's local XY plane.
    Rect {
        /// Width in metres.
        width: f64,
        /// Height in metres.
        height: f64,
    },
    /// A disc in the light's local XY plane.
    Disc {
        /// Radius in metres.
        radius: f64,
    },
}

impl AreaShape {
    /// Area of the shape in square metres.
    pub fn area(&self) -> f64 {
        match self {
            AreaShape::Rect { width, height } => width * height,
            AreaShape::Disc { radius } => {
                std::f64::consts::PI * radius * radius
            }
        }
    }
}

/// What kind of emitter a light is.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum LightKind {
    /// An isotropic point emitter with a soft radius.
    Point {
        /// Emitter radius in metres (`0` is a true point).
        radius: f64,
    },
    /// A cone emitter around the light's local `-Z` axis.
    Spot {
        /// Inner cone half-angle in radians (full intensity inside).
        inner_angle: f64,
        /// Outer cone half-angle in radians (zero intensity outside).
        outer_angle: f64,
        /// Emitter radius in metres.
        radius: f64,
    },
    /// A rectangular or disc emitter facing local `-Z`.
    Area {
        /// Shape and size of the emitter.
        shape: AreaShape,
        /// Whether the emitter also emits from its back face.
        two_sided: bool,
    },
    /// A directional emitter (sun, moon) with an angular diameter.
    Distant {
        /// Angular diameter in radians.
        angular_diameter: f64,
    },
    /// An environment (image-based) emitter.
    Environment {
        /// Radiance texture, when the environment is textured.
        texture: Option<TextureId>,
        /// Rotation of the environment about `+Y`, in radians.
        rotation: f64,
    },
}

impl LightKind {
    /// Stable lowercase name of the kind.
    pub fn name(&self) -> &'static str {
        match self {
            LightKind::Point { .. } => "point",
            LightKind::Spot { .. } => "spot",
            LightKind::Area { .. } => "area",
            LightKind::Distant { .. } => "distant",
            LightKind::Environment { .. } => "environment",
        }
    }

    /// `true` when the kind stores a flux (point, spot, area).
    pub fn is_emitter(&self) -> bool {
        matches!(
            self,
            LightKind::Point { .. }
                | LightKind::Spot { .. }
                | LightKind::Area { .. }
        )
    }

    /// Check the geometric parameters of the kind.
    pub fn validate(&self) -> Result<(), LightError> {
        let finite =
            |field: &'static str, value: f64| -> Result<(), LightError> {
                if value.is_finite() {
                    Ok(())
                } else {
                    Err(LightError::NonFinite { field, value })
                }
            };
        let non_negative =
            |field: &'static str, value: f64| -> Result<(), LightError> {
                finite(field, value)?;
                if value < 0.0 {
                    return Err(LightError::Negative { field, value });
                }
                Ok(())
            };
        match self {
            LightKind::Point { radius } => non_negative("radius", *radius),
            LightKind::Spot {
                inner_angle,
                outer_angle,
                radius,
            } => {
                non_negative("inner_angle", *inner_angle)?;
                non_negative("outer_angle", *outer_angle)?;
                non_negative("radius", *radius)?;
                if *outer_angle == 0.0 {
                    return Err(LightError::InvalidCone(
                        "outer angle must be positive",
                    ));
                }
                if *inner_angle > *outer_angle {
                    return Err(LightError::InvalidCone(
                        "inner angle must not exceed outer angle",
                    ));
                }
                if *outer_angle > std::f64::consts::PI {
                    return Err(LightError::InvalidCone(
                        "outer angle must not exceed pi radians",
                    ));
                }
                Ok(())
            }
            LightKind::Area { shape, .. } => {
                let (width, height) = match shape {
                    AreaShape::Rect { width, height } => (*width, *height),
                    AreaShape::Disc { radius } => (*radius, *radius),
                };
                non_negative("width", width)?;
                non_negative("height", height)?;
                if shape.area() <= 0.0 {
                    return Err(LightError::Negative {
                        field: "area",
                        value: shape.area(),
                    });
                }
                Ok(())
            }
            LightKind::Distant { angular_diameter } => {
                finite("angular_diameter", *angular_diameter)?;
                if *angular_diameter <= 0.0
                    || *angular_diameter > std::f64::consts::PI
                {
                    return Err(LightError::InvalidCone(
                        "angular diameter must be within (0, pi]",
                    ));
                }
                Ok(())
            }
            LightKind::Environment { rotation, .. } => {
                finite("rotation", *rotation)
            }
        }
    }
}

/// Whether an intensity is radiometric or photometric.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize,
)]
pub enum LightUnits {
    /// Watts (or W/m², W/m²/sr).
    #[default]
    Radiant,
    /// Lumens (or lux, cd/m²).
    Luminous,
}

/// A light source.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Light {
    /// Human-readable name; may be empty.
    pub name: String,
    /// Emitter kind and geometry.
    pub kind: LightKind,
    /// Emitted colour (linear light).
    pub color: Rgb,
    /// Intensity, interpreted according to [`Light::units`] and
    /// [`Light::kind`].
    pub intensity: f64,
    /// Whether `intensity` is radiometric or photometric.
    pub units: LightUnits,
    /// Luminous efficacy in lumens per watt, used to bridge the two unit
    /// systems.
    pub luminous_efficacy: f64,
    /// Optional IES candela distribution.
    pub ies: Option<IesProfile>,
    /// Whether the light casts shadows.
    pub cast_shadows: bool,
}

impl Light {
    /// A light of the given kind with unit intensity and white colour.
    pub fn new(name: impl Into<String>, kind: LightKind) -> Self {
        Self {
            name: name.into(),
            kind,
            color: Rgb::WHITE,
            intensity: 1.0,
            units: LightUnits::Radiant,
            luminous_efficacy: MAX_LUMINOUS_EFFICACY,
            ies: None,
            cast_shadows: true,
        }
    }

    /// A point light with the given radius.
    pub fn point(name: impl Into<String>, radius: f64) -> Self {
        Self::new(name, LightKind::Point { radius })
    }

    /// A spot light with the given cone, in radians.
    pub fn spot(
        name: impl Into<String>,
        inner_angle: f64,
        outer_angle: f64,
        radius: f64,
    ) -> Self {
        Self::new(
            name,
            LightKind::Spot {
                inner_angle,
                outer_angle,
                radius,
            },
        )
    }

    /// A rectangular area light facing local `-Z`.
    pub fn rect(name: impl Into<String>, width: f64, height: f64) -> Self {
        Self::new(
            name,
            LightKind::Area {
                shape: AreaShape::Rect { width, height },
                two_sided: false,
            },
        )
    }

    /// A disc area light facing local `-Z`.
    pub fn disc(name: impl Into<String>, radius: f64) -> Self {
        Self::new(
            name,
            LightKind::Area {
                shape: AreaShape::Disc { radius },
                two_sided: false,
            },
        )
    }

    /// A distant light with the given angular diameter in radians.
    pub fn distant(name: impl Into<String>, angular_diameter: f64) -> Self {
        Self::new(name, LightKind::Distant { angular_diameter })
    }

    /// An environment light, optionally textured.
    pub fn environment(
        name: impl Into<String>,
        texture: Option<TextureId>,
    ) -> Self {
        Self::new(
            name,
            LightKind::Environment {
                texture,
                rotation: 0.0,
            },
        )
    }

    /// Set the colour.
    pub fn with_color(mut self, color: Rgb) -> Self {
        self.color = color;
        self
    }

    /// Set the intensity and its units.
    pub fn with_intensity(mut self, intensity: f64, units: LightUnits) -> Self {
        self.intensity = intensity;
        self.units = units;
        self
    }

    /// Attach an IES candela distribution.
    pub fn with_ies(mut self, profile: IesProfile) -> Self {
        self.ies = Some(profile);
        self
    }

    /// Check the geometry, the units and the attached profile.
    pub fn validate(&self) -> Result<(), LightError> {
        self.kind.validate()?;
        if !self.intensity.is_finite() {
            return Err(LightError::NonFinite {
                field: "intensity",
                value: self.intensity,
            });
        }
        if self.intensity < 0.0 {
            return Err(LightError::NegativeIntensity(self.intensity));
        }
        if !self.luminous_efficacy.is_finite() || self.luminous_efficacy <= 0.0
        {
            return Err(LightError::InvalidEfficacy(self.luminous_efficacy));
        }
        if !self.color.is_finite() {
            return Err(LightError::InvalidColor);
        }
        if let Some(profile) = &self.ies {
            if profile.value_count()
                != profile.vertical_angles.len()
                    * profile.horizontal_angles.len()
            {
                return Err(LightError::Ies(IesError::TruncatedData {
                    expected: profile.vertical_angles.len()
                        * profile.horizontal_angles.len(),
                    found: profile.value_count(),
                }));
            }
            if profile.vertical_angles.is_empty()
                || profile.horizontal_angles.is_empty()
            {
                return Err(LightError::Ies(IesError::BadCount {
                    field: "angles",
                    value: 0,
                }));
            }
        }
        Ok(())
    }

    /// Radiant power in watts for emitter kinds; `None` otherwise.
    pub fn radiant_power_watts(&self) -> Option<f64> {
        if !self.kind.is_emitter() {
            return None;
        }
        let value = match self.units {
            LightUnits::Radiant => self.intensity,
            LightUnits::Luminous => self.intensity / self.luminous_efficacy,
        };
        value.is_finite().then_some(value)
    }

    /// Luminous flux in lumens for emitter kinds; `None` otherwise.
    pub fn luminous_flux_lumens(&self) -> Option<f64> {
        if !self.kind.is_emitter() {
            return None;
        }
        let value = match self.units {
            LightUnits::Radiant => self.intensity * self.luminous_efficacy,
            LightUnits::Luminous => self.intensity,
        };
        value.is_finite().then_some(value)
    }

    /// Irradiance in W/m² for a distant light; `None` otherwise.
    pub fn irradiance_watts_per_m2(&self) -> Option<f64> {
        if !matches!(self.kind, LightKind::Distant { .. }) {
            return None;
        }
        let value = match self.units {
            LightUnits::Radiant => self.intensity,
            LightUnits::Luminous => self.intensity / self.luminous_efficacy,
        };
        value.is_finite().then_some(value)
    }

    /// Illuminance in lux for a distant light; `None` otherwise.
    pub fn illuminance_lux(&self) -> Option<f64> {
        if !matches!(self.kind, LightKind::Distant { .. }) {
            return None;
        }
        let value = match self.units {
            LightUnits::Radiant => self.intensity * self.luminous_efficacy,
            LightUnits::Luminous => self.intensity,
        };
        value.is_finite().then_some(value)
    }

    /// Peak luminous intensity in candela for emitter kinds; `None`
    /// otherwise.
    ///
    /// A point light is isotropic (`flux / 4pi`), a spot light is uniform
    /// inside its outer cone (`flux / (2pi (1 - cos(outer)))`) and an area
    /// light is Lambertian (`flux / pi` along its normal). When an IES
    /// profile is attached the peak comes from the profile instead.
    pub fn peak_intensity_candela(&self) -> Option<f64> {
        let flux = self.luminous_flux_lumens()?;
        if let Some(profile) = &self.ies {
            let scale = self.ies_scale(profile);
            return Some(profile.max_candela() * scale);
        }
        let solid_angle = match self.kind {
            LightKind::Point { .. } => 4.0 * std::f64::consts::PI,
            LightKind::Spot { outer_angle, .. } => {
                2.0 * std::f64::consts::PI * (1.0 - outer_angle.cos())
            }
            LightKind::Area { two_sided, .. } => {
                if two_sided {
                    2.0 * std::f64::consts::PI
                } else {
                    std::f64::consts::PI
                }
            }
            _ => return None,
        };
        if solid_angle <= 0.0 {
            return None;
        }
        Some(flux / solid_angle)
    }

    /// Factor that rescales an IES profile so its integrated flux matches
    /// this light's luminous flux.
    pub fn ies_scale(&self, profile: &IesProfile) -> f64 {
        let Some(flux) = self.luminous_flux_lumens() else {
            return 1.0;
        };
        let profile_flux = profile.total_flux_lumens();
        if profile_flux > 0.0 && profile_flux.is_finite() {
            flux / profile_flux
        } else {
            1.0
        }
    }

    /// Candela emitted in a direction given as vertical/horizontal angles in
    /// degrees, when an IES profile is attached.
    pub fn candela_at(
        &self,
        vertical_deg: f64,
        horizontal_deg: f64,
    ) -> Option<f64> {
        let profile = self.ies.as_ref()?;
        let scale = self.ies_scale(profile);
        profile
            .sample(vertical_deg, horizontal_deg)
            .map(|v| v * scale)
    }

    /// Illuminance in lux on a surface facing the light, `distance` metres
    /// away along the light's axis.
    ///
    /// Uses the inverse-square law; `None` for non-emitter kinds, a spot
    /// light outside its cone, or a non-positive distance.
    pub fn illuminance_at(&self, distance: f64) -> Option<f64> {
        if !distance.is_finite() || distance <= 0.0 {
            return None;
        }
        let candela = self.peak_intensity_candela()?;
        let attenuation = match self.kind {
            LightKind::Spot { .. } => self.spot_attenuation(0.0),
            _ => 1.0,
        };
        Some(candela * attenuation / (distance * distance))
    }

    /// Smooth falloff of a spot cone at `angle` radians from its axis.
    ///
    /// Returns `1` inside the inner cone, `0` outside the outer cone and a
    /// smoothstep in between. Non-spot lights always return `1`.
    pub fn spot_attenuation(&self, angle: f64) -> f64 {
        let LightKind::Spot {
            inner_angle,
            outer_angle,
            ..
        } = self.kind
        else {
            return 1.0;
        };
        if !angle.is_finite() {
            return 0.0;
        }
        let angle = angle.abs();
        if angle <= inner_angle {
            return 1.0;
        }
        if angle >= outer_angle || outer_angle <= inner_angle {
            return 0.0;
        }
        let t = (angle - inner_angle) / (outer_angle - inner_angle);
        montrs_math::smoothstep(0.0, 1.0, t)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PROFILE: &str = "IESNA:LM-63-2002\nTILT=NONE\n1 1000 1.0 3 2 1 2 0 \
                           0 0\n0 90 180\n0 360\n100 100 100\n100 100 100\n";

    #[test]
    fn unit_conversions_are_consistent() {
        let mut light = Light::point("p", 0.0);
        light.intensity = 100.0;
        assert_eq!(light.units, LightUnits::Radiant);
        assert_eq!(light.radiant_power_watts(), Some(100.0));
        assert_eq!(
            light.luminous_flux_lumens(),
            Some(100.0 * MAX_LUMINOUS_EFFICACY)
        );
        light.units = LightUnits::Luminous;
        light.intensity = 683.0;
        assert_eq!(light.luminous_flux_lumens(), Some(683.0));
        assert!((light.radiant_power_watts().unwrap() - 1.0).abs() < 1e-12);
    }

    #[test]
    fn peak_intensity_matches_the_solid_angle() {
        let mut point = Light::point("p", 0.0)
            .with_intensity(4.0 * std::f64::consts::PI, LightUnits::Luminous);
        assert!((point.peak_intensity_candela().unwrap() - 1.0).abs() < 1e-9);
        point.kind = LightKind::Spot {
            inner_angle: 0.1,
            outer_angle: std::f64::consts::FRAC_PI_2,
            radius: 0.0,
        };
        let expected = (4.0 * std::f64::consts::PI)
            / (2.0
                * std::f64::consts::PI
                * (1.0 - std::f64::consts::FRAC_PI_2.cos()));
        assert!(
            (point.peak_intensity_candela().unwrap() - expected).abs() < 1e-9
        );
        let area = Light::rect("a", 1.0, 1.0)
            .with_intensity(std::f64::consts::PI, LightUnits::Luminous);
        assert!((area.peak_intensity_candela().unwrap() - 1.0).abs() < 1e-9);
    }

    #[test]
    fn distant_and_environment_lights_are_not_emitters() {
        let distant = Light::distant("sun", 0.009)
            .with_intensity(1000.0, LightUnits::Luminous);
        assert_eq!(distant.luminous_flux_lumens(), None);
        assert_eq!(distant.peak_intensity_candela(), None);
        assert_eq!(distant.illuminance_lux(), Some(1000.0));
        assert!(distant.irradiance_watts_per_m2().unwrap() > 0.0);
        assert_eq!(distant.illuminance_at(10.0), None);
        let environment = Light::environment("sky", Some(TextureId(1)));
        assert_eq!(environment.radiant_power_watts(), None);
        environment.validate().unwrap();
    }

    #[test]
    fn spot_attenuation_is_smooth() {
        let light = Light::spot("s", 0.2, 0.6, 0.0);
        assert_eq!(light.spot_attenuation(0.0), 1.0);
        assert_eq!(light.spot_attenuation(0.2), 1.0);
        assert_eq!(light.spot_attenuation(0.7), 0.0);
        let mid = light.spot_attenuation(0.4);
        assert!(mid > 0.0 && mid < 1.0);
        assert_eq!(light.spot_attenuation(f64::NAN), 0.0);
        assert_eq!(Light::point("p", 0.0).spot_attenuation(1.0), 1.0);
    }

    #[test]
    fn illuminance_follows_the_inverse_square_law() {
        let light = Light::point("p", 0.0)
            .with_intensity(4.0 * std::f64::consts::PI, LightUnits::Luminous);
        let near = light.illuminance_at(1.0).unwrap();
        let far = light.illuminance_at(2.0).unwrap();
        assert!((near - 1.0).abs() < 1e-9);
        assert!((far - 0.25).abs() < 1e-9);
        assert_eq!(light.illuminance_at(0.0), None);
        assert_eq!(light.illuminance_at(-1.0), None);
    }

    #[test]
    fn ies_profiles_rescale_to_the_light_flux() {
        let profile = IesProfile::parse(PROFILE).unwrap();
        let light = Light::spot("s", 0.1, 1.0, 0.0)
            .with_intensity(1000.0, LightUnits::Luminous)
            .with_ies(profile.clone());
        light.validate().unwrap();
        let scale = light.ies_scale(&profile);
        let expected = 1000.0 / profile.total_flux_lumens();
        assert!((scale - expected).abs() / expected < 1e-9);
        let candela = light.candela_at(0.0, 0.0).unwrap();
        assert!((candela - 100.0 * scale).abs() < 1e-6);
        assert_eq!(light.peak_intensity_candela(), Some(100.0 * scale));
    }

    #[test]
    fn degenerate_lights_are_rejected() {
        let mut light = Light::point("p", -1.0);
        assert!(matches!(
            light.validate(),
            Err(LightError::Negative {
                field: "radius",
                ..
            })
        ));
        light.kind = LightKind::Point { radius: 0.0 };
        light.intensity = -1.0;
        assert_eq!(light.validate(), Err(LightError::NegativeIntensity(-1.0)));
        light.intensity = 1.0;
        light.luminous_efficacy = 0.0;
        assert_eq!(light.validate(), Err(LightError::InvalidEfficacy(0.0)));
        light.luminous_efficacy = 683.0;
        light.color = Rgb::new(f32::NAN, 0.0, 0.0);
        assert_eq!(light.validate(), Err(LightError::InvalidColor));
        assert!(Light::spot("s", 0.9, 0.5, 0.0).validate().is_err());
        assert!(Light::spot("s", 0.1, 0.0, 0.0).validate().is_err());
        assert!(Light::distant("d", 0.0).validate().is_err());
        assert!(Light::rect("r", 0.0, 1.0).validate().is_err());
    }

    #[test]
    fn lights_roundtrip_through_serde() {
        let light = Light::disc("d", 0.5)
            .with_color(Rgb::new(1.0, 0.5, 0.25))
            .with_intensity(12.0, LightUnits::Luminous)
            .with_ies(IesProfile::parse(PROFILE).unwrap());
        let json = serde_json::to_string(&light).unwrap();
        let back: Light = serde_json::from_str(&json).unwrap();
        assert_eq!(back, light);
        back.validate().unwrap();
    }
}
