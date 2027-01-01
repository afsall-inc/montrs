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

//! Pyro visual descriptors and helpers: dust suspension, thermal plumes,
//! deterministic electric arcs, cryogenic mist, frost and embers.
//!
//! Every helper is a pure function of its arguments plus an explicit seed where
//! randomness is needed. None reads a clock or allocates in hash order.

use crate::{
    error::{FluidError, FluidResult},
    field::ScalarField3,
};
use core::f64::consts::PI;
use montrs_math::{DVec3, Pcg32};

/// Parameters of a dust particle cloud.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DustParams {
    /// Gravitational acceleration.
    pub gravity: f64,
    /// Dust particle density.
    pub particle_density: f64,
    /// Dust particle radius.
    pub particle_radius: f64,
    /// Dynamic viscosity of air.
    pub air_viscosity: f64,
    /// Extinction coefficient per unit concentration.
    pub extinction: f64,
}

impl Default for DustParams {
    fn default() -> Self {
        Self {
            gravity: 9.81,
            particle_density: 2500.0,
            particle_radius: 2.0e-5,
            air_viscosity: 1.8e-5,
            extinction: 1.0,
        }
    }
}

impl DustParams {
    /// Validate the dust parameters.
    pub fn validate(&self) -> FluidResult<()> {
        for (name, value) in [
            ("particle_density", self.particle_density),
            ("particle_radius", self.particle_radius),
            ("air_viscosity", self.air_viscosity),
        ] {
            if !value.is_finite() || value <= 0.0 {
                return Err(FluidError::invalid(
                    name,
                    "dust parameter must be finite and positive",
                ));
            }
        }
        if !self.gravity.is_finite() || self.gravity < 0.0 {
            return Err(FluidError::invalid(
                "gravity",
                "gravity must be finite and non-negative",
            ));
        }
        if !self.extinction.is_finite() || self.extinction < 0.0 {
            return Err(FluidError::invalid(
                "extinction",
                "extinction must be finite and non-negative",
            ));
        }
        Ok(())
    }
}

/// Suspension and visibility summary of a dust cloud.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DustDescriptor {
    /// Stokes settling velocity in metres per second.
    pub settling_velocity: f64,
    /// Fraction of dust held aloft by turbulence, in `[0, 1]`.
    pub suspension_fraction: f64,
    /// Optical depth of the cloud.
    pub optical_depth: f64,
}

/// Compute a [`DustDescriptor`] from concentration and turbulence intensity.
pub fn dust_descriptor(
    concentration: f64,
    turbulence: f64,
    params: &DustParams,
) -> FluidResult<DustDescriptor> {
    params.validate()?;
    if !concentration.is_finite() || concentration < 0.0 {
        return Err(FluidError::invalid(
            "concentration",
            "dust concentration must be finite and non-negative",
        ));
    }
    if !turbulence.is_finite() || turbulence < 0.0 {
        return Err(FluidError::invalid(
            "turbulence",
            "turbulence must be finite and non-negative",
        ));
    }
    let r = params.particle_radius;
    let settling_velocity =
        2.0 / 9.0 * params.particle_density * params.gravity * r * r
            / params.air_viscosity;
    let suspension_fraction =
        (turbulence / (turbulence + settling_velocity + 1e-12)).clamp(0.0, 1.0);
    Ok(DustDescriptor {
        settling_velocity,
        suspension_fraction,
        optical_depth: concentration * params.extinction,
    })
}

/// Parameters of a thermal plume.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlumeParams {
    /// Ambient temperature.
    pub ambient_temperature: f64,
    /// Gravitational acceleration.
    pub gravity: f64,
    /// Entrainment coefficient.
    pub entrainment: f64,
}

impl Default for PlumeParams {
    fn default() -> Self {
        Self {
            ambient_temperature: 300.0,
            gravity: 9.81,
            entrainment: 0.1,
        }
    }
}

impl PlumeParams {
    /// Validate the plume parameters.
    pub fn validate(&self) -> FluidResult<()> {
        if !self.ambient_temperature.is_finite()
            || self.ambient_temperature <= 0.0
        {
            return Err(FluidError::invalid(
                "ambient_temperature",
                "ambient temperature must be finite and positive",
            ));
        }
        for (name, value) in
            [("gravity", self.gravity), ("entrainment", self.entrainment)]
        {
            if !value.is_finite() || value < 0.0 {
                return Err(FluidError::invalid(
                    name,
                    "plume parameter must be finite and non-negative",
                ));
            }
        }
        Ok(())
    }
}

/// Buoyancy and entrainment summary of a thermal plume.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlumeDescriptor {
    /// Reduced gravity `g (T - T_ambient) / T_ambient`.
    pub reduced_gravity: f64,
    /// Characteristic rise speed.
    pub rise_rate: f64,
    /// Entrainment rate at the source.
    pub entrainment_rate: f64,
    /// Visible plume height scale.
    pub visible_height: f64,
}

/// Compute a [`PlumeDescriptor`] from a temperature excess and source radius.
pub fn plume_descriptor(
    temperature_excess: f64,
    source_radius: f64,
    params: &PlumeParams,
) -> FluidResult<PlumeDescriptor> {
    params.validate()?;
    if !temperature_excess.is_finite() {
        return Err(FluidError::invalid(
            "temperature_excess",
            "temperature excess must be finite",
        ));
    }
    if !source_radius.is_finite() || source_radius < 0.0 {
        return Err(FluidError::invalid(
            "source_radius",
            "source radius must be finite and non-negative",
        ));
    }
    let excess = temperature_excess.max(0.0);
    let reduced_gravity = params.gravity * excess / params.ambient_temperature;
    let rise_rate = (reduced_gravity * source_radius).max(0.0).sqrt();
    let entrainment_rate = params.entrainment * rise_rate;
    let visible_height = 4.0
        * source_radius
        * (excess / params.ambient_temperature).max(0.0).sqrt();
    Ok(PlumeDescriptor {
        reduced_gravity,
        rise_rate,
        entrainment_rate,
        visible_height,
    })
}

/// Parameters of a deterministic electric arc polyline.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ArcParams {
    /// Number of polyline segments; at least 2.
    pub segments: usize,
    /// Maximum midpoint displacement in world units.
    pub jitter: f64,
    /// Arc voltage used for field and glow descriptors.
    pub voltage: f64,
}

impl Default for ArcParams {
    fn default() -> Self {
        Self {
            segments: 16,
            jitter: 0.2,
            voltage: 10_000.0,
        }
    }
}

impl ArcParams {
    /// Validate the arc parameters.
    pub fn validate(&self) -> FluidResult<()> {
        if self.segments < 2 {
            return Err(FluidError::invalid(
                "segments",
                "an arc needs at least two segments",
            ));
        }
        if self.segments > 100_000 {
            return Err(FluidError::invalid(
                "segments",
                "an arc cannot exceed 100000 segments",
            ));
        }
        for (name, value) in
            [("jitter", self.jitter), ("voltage", self.voltage)]
        {
            if !value.is_finite() || value < 0.0 {
                return Err(FluidError::invalid(
                    name,
                    "arc parameter must be finite and non-negative",
                ));
            }
        }
        Ok(())
    }
}

/// A generated electric arc.
#[derive(Clone, Debug, PartialEq)]
pub struct ElectricArc {
    /// Polyline points from start to end (inclusive).
    pub points: Vec<DVec3>,
    /// Sum of segment lengths.
    pub total_length: f64,
    /// Peak field proxy `voltage / length`.
    pub peak_field: f64,
    /// Glow intensity in `[0, 1]`.
    pub glow: f64,
}

/// Generate a jagged arc from `start` to `end` using seeded linear jitter.
pub fn generate_electric_arc(
    start: DVec3,
    end: DVec3,
    params: &ArcParams,
    seed: u64,
) -> FluidResult<ElectricArc> {
    params.validate()?;
    if !start.is_finite() || !end.is_finite() {
        return Err(FluidError::invalid(
            "endpoints",
            "arc endpoints must be finite",
        ));
    }
    let axis = end - start;
    let axis_unit = axis.try_normalize().unwrap_or(DVec3::new(1.0, 0.0, 0.0));
    let reference = if axis_unit.x.abs() < 0.9 {
        DVec3::new(1.0, 0.0, 0.0)
    } else {
        DVec3::new(0.0, 1.0, 0.0)
    };
    let perp1 = axis_unit.cross(reference).normalize_or_zero();
    let perp2 = axis_unit.cross(perp1).normalize_or_zero();
    let mut rng = Pcg32::new(seed, 0xE1EC);
    let mut points = Vec::with_capacity(params.segments + 1);
    for step in 0..=params.segments {
        let t = step as f64 / params.segments as f64;
        let base = start + axis * t;
        let envelope = if step == 0 || step == params.segments {
            0.0
        } else {
            (PI * t).sin()
        };
        let r1 = rng.next_f64() * 2.0 - 1.0;
        let r2 = rng.next_f64() * 2.0 - 1.0;
        let point = base
            + perp1 * (r1 * params.jitter * envelope)
            + perp2 * (r2 * params.jitter * envelope);
        points.push(point);
    }
    let mut total_length = 0.0;
    for pair in points.windows(2) {
        total_length += (pair[1] - pair[0]).length();
    }
    let peak_field = params.voltage / total_length.max(1e-9);
    let glow = (params.voltage / 100_000.0).clamp(0.0, 1.0);
    Ok(ElectricArc {
        points,
        total_length,
        peak_field,
        glow,
    })
}

/// Parameters of a cryogenic source.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CryoParams {
    /// Ambient temperature.
    pub ambient_temperature: f64,
    /// Freezing point of water.
    pub freezing_point: f64,
}

impl Default for CryoParams {
    fn default() -> Self {
        Self {
            ambient_temperature: 293.15,
            freezing_point: 273.15,
        }
    }
}

impl CryoParams {
    /// Validate the cryo parameters.
    pub fn validate(&self) -> FluidResult<()> {
        if !self.ambient_temperature.is_finite()
            || self.ambient_temperature <= 0.0
        {
            return Err(FluidError::invalid(
                "ambient_temperature",
                "ambient temperature must be finite and positive",
            ));
        }
        if !self.freezing_point.is_finite() || self.freezing_point <= 0.0 {
            return Err(FluidError::invalid(
                "freezing_point",
                "freezing point must be finite and positive",
            ));
        }
        Ok(())
    }
}

/// Cryogenic mist and frost risk summary.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CryoDescriptor {
    /// Mist density in `[0, 1]`.
    pub mist_density: f64,
    /// Saturation vapour pressure over ice/water in pascals.
    pub vapor_saturation: f64,
    /// Frost risk in `[0, 1]`.
    pub frost_risk: f64,
    /// Relative air viscosity multiplier.
    pub viscosity_scale: f64,
}

/// Compute a [`CryoDescriptor`] from temperature, humidity and parameters.
pub fn cryo_descriptor(
    temperature: f64,
    humidity: f64,
    params: &CryoParams,
) -> FluidResult<CryoDescriptor> {
    params.validate()?;
    if !temperature.is_finite() || temperature <= 0.0 {
        return Err(FluidError::invalid(
            "temperature",
            "temperature must be finite and positive",
        ));
    }
    if !humidity.is_finite() || !(0.0..=1.0).contains(&humidity) {
        return Err(FluidError::invalid(
            "humidity",
            "humidity must be finite and in [0, 1]",
        ));
    }
    let coldness = ((params.ambient_temperature - temperature)
        / params.ambient_temperature)
        .clamp(0.0, 1.0);
    let mist_density = (coldness * (0.5 + 0.5 * humidity)).clamp(0.0, 1.0);
    let vapor_saturation = if temperature > 1.0 {
        let t_c = temperature - 273.15;
        611.2 * (17.67 * t_c / (temperature - 35.85)).exp()
    } else {
        0.0
    };
    let frost_risk = ((params.freezing_point - temperature)
        / params.freezing_point)
        .clamp(0.0, 1.0)
        * humidity;
    let viscosity_scale = 1.0 + 0.5 * coldness;
    Ok(CryoDescriptor {
        mist_density,
        vapor_saturation: if vapor_saturation.is_finite() {
            vapor_saturation
        } else {
            0.0
        },
        frost_risk,
        viscosity_scale,
    })
}

/// Frost appearance on a cold surface.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FrostDescriptor {
    /// Surface frost coverage in `[0, 1]`.
    pub coverage: f64,
    /// Relative crystal size multiplier.
    pub crystal_scale: f64,
    /// Opacity in `[0, 1]`.
    pub opacity: f64,
}

/// Compute a [`FrostDescriptor`] from air temperature, humidity and surface
/// temperature (Celsius for the air and surface are avoided by using kelvin).
pub fn frost_descriptor(
    temperature: f64,
    humidity: f64,
    surface_temperature: f64,
) -> FluidResult<FrostDescriptor> {
    if !temperature.is_finite()
        || !surface_temperature.is_finite()
        || temperature <= 0.0
    {
        return Err(FluidError::invalid(
            "temperature",
            "temperatures must be finite and positive",
        ));
    }
    if !humidity.is_finite() || !(0.0..=1.0).contains(&humidity) {
        return Err(FluidError::invalid(
            "humidity",
            "humidity must be finite and in [0, 1]",
        ));
    }
    let freezing = 273.15;
    let coldness = ((freezing - surface_temperature) / 50.0).clamp(0.0, 1.0);
    let air_cold = ((freezing - temperature) / 50.0).clamp(0.0, 1.0);
    let coverage =
        (coldness * humidity * (0.5 + 0.5 * air_cold)).clamp(0.0, 1.0);
    Ok(FrostDescriptor {
        coverage,
        crystal_scale: 0.25 + 1.5 * coverage,
        opacity: (coverage * 0.85).clamp(0.0, 1.0),
    })
}

/// Parameters of ember particles.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EmberParams {
    /// Gravity vector.
    pub gravity: DVec3,
    /// Ambient temperature.
    pub ambient_temperature: f64,
    /// Velocity drag in `1 / s`.
    pub drag: f64,
    /// Temperature cooling rate in `1 / s`.
    pub cooling: f64,
    /// Nominal lifetime in seconds.
    pub lifetime: f64,
    /// Initial speed scale.
    pub initial_speed: f64,
}

impl Default for EmberParams {
    fn default() -> Self {
        Self {
            gravity: DVec3::new(0.0, -9.81, 0.0),
            ambient_temperature: 300.0,
            drag: 0.5,
            cooling: 20.0,
            lifetime: 2.0,
            initial_speed: 3.0,
        }
    }
}

impl EmberParams {
    /// Validate the ember parameters.
    pub fn validate(&self) -> FluidResult<()> {
        if !self.gravity.is_finite() {
            return Err(FluidError::invalid(
                "gravity",
                "gravity must be finite",
            ));
        }
        for (name, value) in [
            ("ambient_temperature", self.ambient_temperature),
            ("lifetime", self.lifetime),
        ] {
            if !value.is_finite() || value <= 0.0 {
                return Err(FluidError::invalid(
                    name,
                    "ember parameter must be finite and positive",
                ));
            }
        }
        for (name, value) in [
            ("drag", self.drag),
            ("cooling", self.cooling),
            ("initial_speed", self.initial_speed),
        ] {
            if !value.is_finite() || value < 0.0 {
                return Err(FluidError::invalid(
                    name,
                    "ember parameter must be finite and non-negative",
                ));
            }
        }
        Ok(())
    }
}

/// One ember particle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ember {
    /// World position.
    pub position: DVec3,
    /// World velocity.
    pub velocity: DVec3,
    /// Ember temperature.
    pub temperature: f64,
    /// Age in seconds.
    pub age: f64,
    /// Lifetime in seconds.
    pub lifetime: f64,
}

/// Spawn embers deterministically from cells above a temperature threshold.
pub fn spawn_embers(
    temperature: &ScalarField3,
    threshold: f64,
    count: usize,
    seed: u64,
    params: &EmberParams,
) -> FluidResult<Vec<Ember>> {
    params.validate()?;
    if !threshold.is_finite() {
        return Err(FluidError::invalid(
            "threshold",
            "ember threshold must be finite",
        ));
    }
    if count == 0 {
        return Ok(Vec::new());
    }
    let mut hot = Vec::new();
    for (idx, value) in temperature.values().iter().enumerate() {
        if value.is_finite() && *value >= threshold {
            hot.push(idx);
        }
    }
    if hot.is_empty() {
        return Ok(Vec::new());
    }
    let nx = temperature.nx();
    let ny = temperature.ny();
    let h = temperature.h();
    let origin = temperature.origin();
    let mut rng = Pcg32::new(seed, 0xE3B3);
    let mut out = Vec::with_capacity(count);
    for _ in 0..count {
        let pick = rng.next_bounded(hot.len() as u32).unwrap_or(0) as usize;
        let idx = hot[pick.min(hot.len() - 1)];
        let i = idx % nx;
        let j = (idx / nx) % ny;
        let k = idx / (nx * ny);
        let jitter = |rng: &mut Pcg32| (rng.next_f64() - 0.5) * 0.25 * h;
        let position = DVec3::new(
            origin.x + (i as f64 + 0.5) * h + jitter(&mut rng),
            origin.y + (j as f64 + 0.5) * h + jitter(&mut rng),
            origin.z + (k as f64 + 0.5) * h + jitter(&mut rng),
        );
        let side = |rng: &mut Pcg32| {
            (rng.next_f64() * 2.0 - 1.0) * params.initial_speed
        };
        let velocity = DVec3::new(
            side(&mut rng),
            params.initial_speed * (0.5 + rng.next_f64()),
            side(&mut rng),
        );
        let cell_temp = temperature.values()[idx];
        out.push(Ember {
            position,
            velocity,
            temperature: cell_temp * (0.8 + 0.4 * rng.next_f64()),
            age: 0.0,
            lifetime: params.lifetime * (0.5 + rng.next_f64()),
        });
    }
    Ok(out)
}

/// Advance one ember; returns `true` while it is still alive.
pub fn step_ember(
    ember: &mut Ember,
    params: &EmberParams,
    dt: f64,
) -> FluidResult<bool> {
    params.validate()?;
    if !dt.is_finite() || dt <= 0.0 {
        return Err(FluidError::invalid(
            "dt",
            "dt must be finite and positive",
        ));
    }
    ember.age += dt;
    if ember.age >= ember.lifetime || !ember.position.is_finite() {
        return Ok(false);
    }
    let drag = (1.0 - params.drag * dt).clamp(0.0, 1.0);
    ember.velocity = ember.velocity * drag + params.gravity * dt;
    ember.position += ember.velocity * dt;
    let fraction = (1.0 - (-params.cooling * dt).exp()).clamp(0.0, 1.0);
    ember.temperature +=
        (params.ambient_temperature - ember.temperature) * fraction;
    let alive = ember.position.is_finite()
        && ember.velocity.is_finite()
        && ember.temperature.is_finite()
        && ember.temperature > params.ambient_temperature
        && ember.age < ember.lifetime;
    Ok(alive)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dust_suspension_and_validation() {
        let params = DustParams::default();
        let low = dust_descriptor(1.0, 0.01, &params).unwrap();
        let high = dust_descriptor(1.0, 10.0, &params).unwrap();
        assert!(low.settling_velocity > 0.0);
        assert!(high.suspension_fraction > low.suspension_fraction);
        assert!(
            dust_descriptor(2.0, 1.0, &params).unwrap().optical_depth > 1.0
        );
        assert!(dust_descriptor(-1.0, 1.0, &params).is_err());
    }

    #[test]
    fn plume_grows_with_excess_temperature() {
        let params = PlumeParams::default();
        let cool = plume_descriptor(50.0, 1.0, &params).unwrap();
        let hot = plume_descriptor(500.0, 1.0, &params).unwrap();
        assert!(hot.reduced_gravity > cool.reduced_gravity);
        assert!(hot.rise_rate > cool.rise_rate);
        assert!(hot.visible_height > cool.visible_height);
        assert!(
            plume_descriptor(-10.0, 1.0, &params).unwrap().rise_rate == 0.0
        );
        assert!(plume_descriptor(10.0, -1.0, &params).is_err());
    }

    #[test]
    fn electric_arc_is_deterministic_and_anchored() {
        let params = ArcParams::default();
        let start = DVec3::new(0.0, 0.0, 0.0);
        let end = DVec3::new(2.0, 1.0, 0.0);
        let a = generate_electric_arc(start, end, &params, 42).unwrap();
        let b = generate_electric_arc(start, end, &params, 42).unwrap();
        assert_eq!(a, b);
        assert_eq!(a.points.len(), params.segments + 1);
        assert_eq!(a.points[0], start);
        assert_eq!(*a.points.last().unwrap(), end);
        assert!(a.total_length >= (end - start).length());
        assert!(a.peak_field.is_finite() && a.peak_field > 0.0);
        let straight = ArcParams {
            jitter: 0.0,
            ..params
        };
        let line = generate_electric_arc(start, end, &straight, 42).unwrap();
        assert!((line.total_length - (end - start).length()).abs() < 1e-9);
        assert!(
            generate_electric_arc(
                start,
                end,
                &ArcParams {
                    segments: 1,
                    ..params
                },
                1
            )
            .is_err()
        );
    }

    #[test]
    fn cryo_and_frost_respond_to_cold_and_humidity() {
        let params = CryoParams::default();
        let warm = cryo_descriptor(290.0, 0.5, &params).unwrap();
        let cold = cryo_descriptor(200.0, 0.9, &params).unwrap();
        assert!(cold.mist_density > warm.mist_density);
        assert!(cold.frost_risk > warm.frost_risk);
        assert!(cryo_descriptor(200.0, 1.5, &params).is_err());

        let dry = frost_descriptor(250.0, 0.1, 250.0).unwrap();
        let humid = frost_descriptor(250.0, 0.9, 230.0).unwrap();
        assert!(humid.coverage > dry.coverage);
        assert!(humid.opacity > dry.opacity);
        assert!(frost_descriptor(250.0, 0.5, 250.0).is_ok());
        assert!(frost_descriptor(250.0, -0.1, 250.0).is_err());
    }

    #[test]
    fn embers_spawn_deterministically_and_cool() {
        let params = EmberParams::default();
        let mut temp = ScalarField3::new(4, 4, 4, 1.0, DVec3::zero()).unwrap();
        temp.set(1, 1, 1, 900.0);
        let a = spawn_embers(&temp, 500.0, 3, 9, &params).unwrap();
        let b = spawn_embers(&temp, 500.0, 3, 9, &params).unwrap();
        assert_eq!(a, b);
        assert_eq!(a.len(), 3);
        assert!(
            spawn_embers(&temp, 2000.0, 3, 9, &params)
                .unwrap()
                .is_empty()
        );
        let mut ember = a[0];
        let before_temp = ember.temperature;
        let alive = step_ember(&mut ember, &params, 0.05).unwrap();
        assert!(alive);
        assert!(ember.temperature < before_temp);
        assert!(ember.position.y != a[0].position.y);
        assert!(step_ember(&mut ember, &params, 0.0).is_err());
        for _ in 0..100 {
            if !step_ember(&mut ember, &params, 0.1).unwrap() {
                break;
            }
        }
        assert!(!step_ember(&mut ember, &params, 0.1).unwrap());
    }
}
