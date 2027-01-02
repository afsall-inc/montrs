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

//! Rivulet droplets, thin water sheets, contact-angle hysteresis and
//! deterministic coalescence on a height field.
//!
//! A droplet is pinned while the terrain slope angle is below its advancing
//! contact angle; once moving it keeps moving until the slope falls below the
//! receding angle. A thin film (the sheet layer) flows conservatively downhill
//! with quadratic-free linear mobility and optional evaporation. Droplets merge
//! deterministically in index order, conserving volume and momentum.

use crate::{
    core::{
        CheckpointError, CheckpointReader, CheckpointWriter, Receipt, Solver,
        StepConfig, hash_combine, hash_f64s, hash_u64s,
    },
    error::{FluidError, FluidResult},
    field::ScalarField2,
};
use core::f64::consts::PI;
use montrs_math::DVec2;

/// Tuning of a [`RivuletWorld`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RivuletParams {
    /// Downhill gravitational acceleration, finite and non-negative.
    pub gravity: f64,
    /// Advancing contact angle in radians, in `(0, π)`.
    pub advancing_angle: f64,
    /// Receding contact angle in radians, in `(0, advancing_angle)`.
    pub receding_angle: f64,
    /// Kinetic velocity damping in `1 / s`.
    pub friction: f64,
    /// Film evaporation rate in `1 / s`.
    pub evaporation: f64,
    /// Thin-sheet mobility (velocity per unit surface gradient).
    pub film_flow_rate: f64,
    /// Multiplier on the sum of droplet radii used as the merge distance.
    pub coalescence_factor: f64,
    /// Largest droplet speed, in world units per second.
    pub max_speed: f64,
    /// Droplets losing more volume than this would evaporate; kept as a guard.
    pub min_volume: f64,
}

impl Default for RivuletParams {
    fn default() -> Self {
        Self {
            gravity: 9.81,
            advancing_angle: 0.9,
            receding_angle: 0.5,
            friction: 0.4,
            evaporation: 0.0,
            film_flow_rate: 0.25,
            coalescence_factor: 1.5,
            max_speed: 10.0,
            min_volume: 1e-4,
        }
    }
}

impl RivuletParams {
    /// Validate every parameter.
    pub fn validate(&self) -> FluidResult<()> {
        if !self.gravity.is_finite() || self.gravity < 0.0 {
            return Err(FluidError::invalid(
                "gravity",
                "gravity must be finite and non-negative",
            ));
        }
        if !self.advancing_angle.is_finite()
            || self.advancing_angle <= 0.0
            || self.advancing_angle >= PI
        {
            return Err(FluidError::invalid(
                "advancing_angle",
                "advancing angle must lie in (0, pi)",
            ));
        }
        if !self.receding_angle.is_finite()
            || self.receding_angle <= 0.0
            || self.receding_angle >= self.advancing_angle
        {
            return Err(FluidError::invalid(
                "receding_angle",
                "receding angle must lie in (0, advancing_angle)",
            ));
        }
        for (name, value) in [
            ("friction", self.friction),
            ("evaporation", self.evaporation),
            ("film_flow_rate", self.film_flow_rate),
        ] {
            if !value.is_finite() || value < 0.0 {
                return Err(FluidError::invalid(
                    name,
                    "value must be finite and non-negative",
                ));
            }
        }
        if !self.coalescence_factor.is_finite()
            || self.coalescence_factor <= 0.0
        {
            return Err(FluidError::invalid(
                "coalescence_factor",
                "coalescence factor must be finite and positive",
            ));
        }
        if !self.max_speed.is_finite() || self.max_speed <= 0.0 {
            return Err(FluidError::invalid(
                "max_speed",
                "maximum speed must be finite and positive",
            ));
        }
        if !self.min_volume.is_finite() || self.min_volume <= 0.0 {
            return Err(FluidError::invalid(
                "min_volume",
                "minimum volume must be finite and positive",
            ));
        }
        Ok(())
    }
}

/// Radius of a spherical droplet of the given volume.
pub fn droplet_radius(volume: f64) -> f64 {
    if !volume.is_finite() || volume <= 0.0 {
        return 0.0;
    }
    (3.0 * volume / (4.0 * PI)).cbrt()
}

/// One rivulet droplet on the terrain.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RivuletDroplet {
    /// Horizontal position.
    pub position: DVec2,
    /// Horizontal velocity.
    pub velocity: DVec2,
    /// Droplet volume in cubic world units.
    pub volume: f64,
    /// Current apparent contact angle in radians.
    pub contact_angle: f64,
    /// Whether the droplet is currently pinned by hysteresis.
    pub pinned: bool,
}

/// Summary of one solver step.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RivuletStats {
    /// Live droplets after the step.
    pub droplets: usize,
    /// Droplets currently pinned.
    pub pinned: usize,
    /// Merge events during the step.
    pub coalesced: usize,
    /// Droplets that left the domain.
    pub spilled: usize,
    /// Total water volume held in the film.
    pub film_volume: f64,
}

/// A rivulet simulation over a height field.
#[derive(Clone, Debug, PartialEq)]
pub struct RivuletWorld {
    terrain: ScalarField2,
    film: ScalarField2,
    droplets: Vec<RivuletDroplet>,
    params: RivuletParams,
    step: u64,
}

impl RivuletWorld {
    /// Build a dry rivulet world over `terrain`.
    pub fn new(
        terrain: ScalarField2,
        params: RivuletParams,
    ) -> FluidResult<Self> {
        if terrain.nx() < 2 || terrain.ny() < 2 {
            return Err(FluidError::Degenerate(
                "rivulet terrain needs at least 2x2 nodes",
            ));
        }
        params.validate()?;
        let film = ScalarField2::new(
            terrain.nx(),
            terrain.ny(),
            terrain.h(),
            terrain.origin(),
        )?;
        Ok(Self {
            terrain,
            film,
            droplets: Vec::new(),
            params,
            step: 0,
        })
    }

    /// Parameters.
    pub fn params(&self) -> RivuletParams {
        self.params
    }

    /// Terrain height field.
    pub fn terrain(&self) -> &ScalarField2 {
        &self.terrain
    }

    /// Thin water sheet depth field.
    pub fn film(&self) -> &ScalarField2 {
        &self.film
    }

    /// Droplets in deterministic index order.
    pub fn droplets(&self) -> &[RivuletDroplet] {
        &self.droplets
    }

    /// Total water volume: film plus droplets.
    pub fn total_volume(&self) -> f64 {
        let area = self.film.h() * self.film.h();
        let film_volume: f64 = self.film.values().iter().sum::<f64>() * area;
        let droplet_volume: f64 = self.droplets.iter().map(|d| d.volume).sum();
        film_volume + droplet_volume
    }

    /// Add a moving droplet; returns its index.
    pub fn add_droplet(
        &mut self,
        position: DVec2,
        volume: f64,
    ) -> FluidResult<usize> {
        if !position.is_finite() {
            return Err(FluidError::invalid(
                "position",
                "droplet position must be finite",
            ));
        }
        if !volume.is_finite() || volume <= 0.0 {
            return Err(FluidError::invalid(
                "volume",
                "droplet volume must be finite and positive",
            ));
        }
        let (lo, hi) = self.domain();
        if position.x < lo.x
            || position.y < lo.y
            || position.x > hi.x
            || position.y > hi.y
        {
            return Err(FluidError::invalid(
                "position",
                "droplet must start inside the terrain domain",
            ));
        }
        self.droplets.push(RivuletDroplet {
            position,
            velocity: DVec2::zero(),
            volume,
            contact_angle: self.params.receding_angle,
            pinned: false,
        });
        Ok(self.droplets.len() - 1)
    }

    /// Pin or unpin droplet `index`; returns `false` when out of range.
    pub fn set_pinned(&mut self, index: usize, pinned: bool) -> bool {
        match self.droplets.get_mut(index) {
            Some(droplet) => {
                droplet.pinned = pinned;
                if pinned {
                    droplet.velocity = DVec2::zero();
                }
                true
            }
            None => false,
        }
    }

    /// Add a smooth bell-shaped depth to the film around `center`.
    pub fn add_film(
        &mut self,
        center: DVec2,
        radius: f64,
        depth: f64,
    ) -> FluidResult<()> {
        if !center.is_finite()
            || !radius.is_finite()
            || radius <= 0.0
            || !depth.is_finite()
            || depth < 0.0
        {
            return Err(FluidError::invalid(
                "film",
                "centre must be finite, radius positive and depth non-negative",
            ));
        }
        let inv_r2 = 1.0 / (radius * radius);
        let nx = self.film.nx();
        let ny = self.film.ny();
        let h = self.film.h();
        let origin = self.film.origin();
        for j in 0..ny {
            for i in 0..nx {
                let p = DVec2::new(
                    origin.x + i as f64 * h,
                    origin.y + j as f64 * h,
                );
                let d2 = (p - center).length_squared();
                if d2 < radius * radius {
                    let falloff = 1.0 - d2 * inv_r2;
                    let idx = i + nx * j;
                    self.film.values_mut()[idx] += depth * falloff * falloff;
                }
            }
        }
        Ok(())
    }

    fn domain(&self) -> (DVec2, DVec2) {
        let origin = self.terrain.origin();
        let hi = DVec2::new(
            origin.x + self.terrain.h() * self.terrain.nx() as f64,
            origin.y + self.terrain.h() * self.terrain.ny() as f64,
        );
        (origin, hi)
    }

    fn step_film(&mut self, dt: f64) {
        let nx = self.film.nx();
        let ny = self.film.ny();
        let h = self.film.h();
        let mobility = self.params.film_flow_rate;
        let max_speed = self.params.max_speed;
        let evap = (1.0 - self.params.evaporation * dt).clamp(0.0, 1.0);
        let substeps = (dt * max_speed / h).ceil().clamp(1.0, 1024.0) as u32;
        let sub_dt = dt / substeps as f64;
        let mut surface = vec![0.0; nx * ny];
        for (idx, slot) in surface.iter_mut().enumerate() {
            *slot = self.terrain.values()[idx] + self.film.values()[idx];
        }
        let mut flux_x = vec![0.0; (nx + 1) * ny];
        let mut flux_y = vec![0.0; nx * (ny + 1)];
        let mut next = vec![0.0; nx * ny];
        for _ in 0..substeps {
            flux_x.fill(0.0);
            flux_y.fill(0.0);
            for j in 0..ny {
                for i in 1..nx {
                    let left = i - 1 + nx * j;
                    let right = i + nx * j;
                    let gradient = (surface[right] - surface[left]) / h;
                    let velocity =
                        (-mobility * gradient).clamp(-max_speed, max_speed);
                    let upwind = if velocity >= 0.0 {
                        self.film.values()[left]
                    } else {
                        self.film.values()[right]
                    };
                    flux_x[i + (nx + 1) * j] = velocity * upwind;
                }
            }
            for j in 1..ny {
                for i in 0..nx {
                    let low = i + nx * (j - 1);
                    let high = i + nx * j;
                    let gradient = (surface[high] - surface[low]) / h;
                    let velocity =
                        (-mobility * gradient).clamp(-max_speed, max_speed);
                    let upwind = if velocity >= 0.0 {
                        self.film.values()[low]
                    } else {
                        self.film.values()[high]
                    };
                    flux_y[i + nx * j] = velocity * upwind;
                }
            }
            for j in 0..ny {
                for i in 0..nx {
                    let idx = i + nx * j;
                    let fx_r = flux_x[(i + 1) + (nx + 1) * j];
                    let fx_l = flux_x[i + (nx + 1) * j];
                    let fy_u = flux_y[i + nx * (j + 1)];
                    let fy_d = flux_y[i + nx * j];
                    let mut value = self.film.values()[idx]
                        - sub_dt / h * ((fx_r - fx_l) + (fy_u - fy_d));
                    if !value.is_finite() {
                        value = 0.0;
                    }
                    next[idx] = (value.max(0.0)) * evap;
                }
            }
            self.film.values_mut().copy_from_slice(&next);
            for (idx, slot) in surface.iter_mut().enumerate() {
                *slot = self.terrain.values()[idx] + self.film.values()[idx];
            }
        }
    }

    fn coalesce(&mut self) -> usize {
        let factor = self.params.coalescence_factor;
        let mut merged: Vec<RivuletDroplet> =
            Vec::with_capacity(self.droplets.len());
        let mut events = 0usize;
        for droplet in self.droplets.drain(..) {
            let mut absorbed = false;
            for target in merged.iter_mut() {
                let reach = factor
                    * (droplet_radius(target.volume)
                        + droplet_radius(droplet.volume));
                if (target.position - droplet.position).length() <= reach {
                    let total = target.volume + droplet.volume;
                    if total > 0.0 && total.is_finite() {
                        let inv = 1.0 / total;
                        target.position = (target.position * target.volume
                            + droplet.position * droplet.volume)
                            * inv;
                        target.velocity = (target.velocity * target.volume
                            + droplet.velocity * droplet.volume)
                            * inv;
                        target.contact_angle = (target.contact_angle
                            * target.volume
                            + droplet.contact_angle * droplet.volume)
                            * inv;
                        target.pinned = target.pinned && droplet.pinned;
                        target.volume = total;
                    }
                    events += 1;
                    absorbed = true;
                    break;
                }
            }
            if !absorbed {
                merged.push(droplet);
            }
        }
        self.droplets = merged;
        events
    }

    fn substep(&mut self, dt: f64) -> RivuletStats {
        self.step_film(dt);
        let (lo, hi) = self.domain();
        let params = self.params;
        let mut spilled = 0usize;
        let mut kept = Vec::with_capacity(self.droplets.len());
        for mut droplet in self.droplets.drain(..) {
            let gradient = self.terrain.gradient(droplet.position);
            let steepness = gradient.length();
            if !steepness.is_finite() {
                droplet.pinned = true;
                droplet.velocity = DVec2::zero();
                kept.push(droplet);
                continue;
            }
            let angle = steepness.atan();
            if droplet.pinned {
                if angle > params.advancing_angle {
                    droplet.pinned = false;
                    droplet.contact_angle = params.advancing_angle;
                } else {
                    droplet.velocity = DVec2::zero();
                    let fraction =
                        (angle / params.advancing_angle).clamp(0.0, 1.0);
                    droplet.contact_angle = params.receding_angle
                        + (params.advancing_angle - params.receding_angle)
                            * fraction;
                }
            } else if angle <= params.receding_angle {
                droplet.pinned = true;
                droplet.velocity = DVec2::zero();
                droplet.contact_angle = params.receding_angle;
            } else {
                let along =
                    params.gravity / (1.0 + steepness * steepness).sqrt();
                let mut velocity = droplet.velocity - gradient * (along * dt);
                let damping = (1.0 - params.friction * dt).clamp(0.0, 1.0);
                velocity *= damping;
                let speed = velocity.length();
                if !speed.is_finite() {
                    velocity = DVec2::zero();
                } else if speed > params.max_speed {
                    velocity *= params.max_speed / speed;
                }
                droplet.velocity = velocity;
                droplet.position += velocity * dt;
                droplet.contact_angle = params.advancing_angle;
            }
            if !droplet.position.is_finite()
                || droplet.position.x < lo.x
                || droplet.position.y < lo.y
                || droplet.position.x > hi.x
                || droplet.position.y > hi.y
            {
                spilled += 1;
                continue;
            }
            kept.push(droplet);
        }
        self.droplets = kept;
        let coalesced = self.coalesce();
        self.droplets
            .retain(|d| d.volume >= params.min_volume || !d.pinned);
        let pinned = self.droplets.iter().filter(|d| d.pinned).count();
        let area = self.film.h() * self.film.h();
        let film_volume: f64 = self.film.values().iter().sum::<f64>() * area;
        RivuletStats {
            droplets: self.droplets.len(),
            pinned,
            coalesced,
            spilled,
            film_volume,
        }
    }
}

impl Solver for RivuletWorld {
    fn step(&mut self, config: &StepConfig) -> FluidResult<Receipt> {
        let sub_dt = config.checked_substep_dt()?;
        let mut stats: Option<RivuletStats> = None;
        let mut coalesced = 0usize;
        let mut spilled = 0usize;
        for _ in 0..config.substeps {
            let current = self.substep(sub_dt);
            coalesced += current.coalesced;
            spilled += current.spilled;
            stats = Some(current);
        }
        let stats = stats.unwrap_or_default();
        let _ = stats.film_volume;
        self.step += 1;
        let mut max_residual: f64 = 0.0;
        for droplet in &self.droplets {
            let residual = droplet.velocity.length();
            if residual > max_residual {
                max_residual = residual;
            }
        }
        let iterations =
            config.substeps.saturating_add((coalesced + spilled) as u32);
        let converged = max_residual.is_finite();
        let hash = self.state_hash();
        Ok(Receipt::new(
            self.step,
            config.dt,
            max_residual,
            iterations,
            converged,
            hash,
        ))
    }

    fn checkpoint(&self) -> Vec<u8> {
        let mut writer = CheckpointWriter::new();
        writer
            .usize(self.terrain.nx())
            .usize(self.terrain.ny())
            .f64(self.terrain.h())
            .f64(self.terrain.origin().x)
            .f64(self.terrain.origin().y)
            .f64_slice(self.terrain.values())
            .f64_slice(self.film.values());
        let p = &self.params;
        writer
            .f64(p.gravity)
            .f64(p.advancing_angle)
            .f64(p.receding_angle)
            .f64(p.friction)
            .f64(p.evaporation)
            .f64(p.film_flow_rate)
            .f64(p.coalescence_factor)
            .f64(p.max_speed)
            .f64(p.min_volume)
            .u64(self.step)
            .usize(self.droplets.len());
        for droplet in &self.droplets {
            writer
                .f64(droplet.position.x)
                .f64(droplet.position.y)
                .f64(droplet.velocity.x)
                .f64(droplet.velocity.y)
                .f64(droplet.volume)
                .f64(droplet.contact_angle)
                .bool(droplet.pinned);
        }
        writer.finish()
    }

    fn restore(&mut self, bytes: &[u8]) -> Result<(), CheckpointError> {
        let mut reader = CheckpointReader::open(bytes)?;
        let nx = reader.usize()?;
        let ny = reader.usize()?;
        let h = reader.f64()?;
        let origin = DVec2::new(reader.f64()?, reader.f64()?);
        let mut terrain =
            ScalarField2::new(nx, ny, h, origin).map_err(|_| {
                CheckpointError::Malformed("rivulet terrain is degenerate")
            })?;
        let terrain_values = reader.f64_vec()?;
        let film_values = reader.f64_vec()?;
        if terrain_values.len() != nx * ny || film_values.len() != nx * ny {
            return Err(CheckpointError::Malformed(
                "rivulet field length mismatch",
            ));
        }
        terrain.values_mut().copy_from_slice(&terrain_values);
        let params = RivuletParams {
            gravity: reader.f64()?,
            advancing_angle: reader.f64()?,
            receding_angle: reader.f64()?,
            friction: reader.f64()?,
            evaporation: reader.f64()?,
            film_flow_rate: reader.f64()?,
            coalescence_factor: reader.f64()?,
            max_speed: reader.f64()?,
            min_volume: reader.f64()?,
        };
        params.validate().map_err(|_| {
            CheckpointError::Malformed("rivulet parameters are invalid")
        })?;
        let step = reader.u64()?;
        let count = reader.usize()?;
        if count > reader.remaining() / 8 {
            return Err(CheckpointError::Truncated);
        }
        let mut droplets = Vec::with_capacity(count);
        for _ in 0..count {
            let position = DVec2::new(reader.f64()?, reader.f64()?);
            let velocity = DVec2::new(reader.f64()?, reader.f64()?);
            let volume = reader.f64()?;
            let contact_angle = reader.f64()?;
            let pinned = reader.bool()?;
            if !position.is_finite()
                || !velocity.is_finite()
                || !volume.is_finite()
                || volume <= 0.0
                || !contact_angle.is_finite()
            {
                return Err(CheckpointError::Malformed(
                    "rivulet droplet is invalid",
                ));
            }
            droplets.push(RivuletDroplet {
                position,
                velocity,
                volume,
                contact_angle,
                pinned,
            });
        }
        reader.finish()?;
        let mut film = ScalarField2::new(nx, ny, h, origin).map_err(|_| {
            CheckpointError::Malformed("rivulet film is degenerate")
        })?;
        film.values_mut().copy_from_slice(&film_values);
        self.terrain = terrain;
        self.film = film;
        self.droplets = droplets;
        self.params = params;
        self.step = step;
        Ok(())
    }

    fn state_hash(&self) -> u64 {
        let mut scalars = Vec::with_capacity(self.droplets.len() * 6 + 1);
        for droplet in &self.droplets {
            scalars.extend_from_slice(&[
                droplet.position.x,
                droplet.position.y,
                droplet.velocity.x,
                droplet.velocity.y,
                droplet.volume,
                droplet.contact_angle,
            ]);
        }
        let pinned: Vec<u64> =
            self.droplets.iter().map(|d| u64::from(d.pinned)).collect();
        let mut hash =
            hash_combine(self.terrain.state_hash(), self.film.state_hash());
        hash = hash_combine(hash, hash_f64s(&scalars));
        hash = hash_combine(hash, hash_u64s(&pinned));
        hash_combine(hash, hash_u64s(&[self.step, self.droplets.len() as u64]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn slope_terrain(rise: f64) -> ScalarField2 {
        let mut f = ScalarField2::new(16, 8, 1.0, DVec2::zero()).unwrap();
        for j in 0..8 {
            for i in 0..16 {
                f.set(i, j, rise * i as f64);
            }
        }
        f
    }

    fn config() -> StepConfig {
        StepConfig {
            dt: 1.0 / 60.0,
            substeps: 1,
            solver_iterations: 1,
            seed: 0,
        }
    }

    #[test]
    fn parameter_and_input_validation() {
        let terrain = slope_terrain(0.5);
        let mut params = RivuletParams::default();
        assert!(RivuletWorld::new(terrain.clone(), params).is_ok());
        params.receding_angle = params.advancing_angle;
        assert!(RivuletWorld::new(terrain.clone(), params).is_err());
        params = RivuletParams::default();
        params.coalescence_factor = 0.0;
        assert!(RivuletWorld::new(terrain.clone(), params).is_err());
        let mut world =
            RivuletWorld::new(terrain, RivuletParams::default()).unwrap();
        assert!(world.add_droplet(DVec2::new(2.0, 2.0), 0.0).is_err());
        assert!(world.add_droplet(DVec2::new(100.0, 2.0), 0.5).is_err());
        assert!(world.add_droplet(DVec2::new(2.0, 2.0), 0.5).is_ok());
        assert!(world.add_film(DVec2::new(2.0, 2.0), 0.0, 1.0).is_err());
    }

    #[test]
    fn contact_angle_hysteresis_pins_and_moves() {
        // Slope angle atan(0.8) is between receding (0.5) and advancing (0.9).
        let mut world =
            RivuletWorld::new(slope_terrain(0.8), RivuletParams::default())
                .unwrap();
        world.add_droplet(DVec2::new(8.0, 4.0), 0.5).unwrap();
        world.set_pinned(0, true);
        let before_pinned = world.droplets()[0].position;
        for _ in 0..5 {
            world.step(&config()).unwrap();
        }
        assert!(world.droplets()[0].pinned);
        assert_eq!(world.droplets()[0].position, before_pinned);

        let mut moving =
            RivuletWorld::new(slope_terrain(0.8), RivuletParams::default())
                .unwrap();
        moving.add_droplet(DVec2::new(8.0, 4.0), 0.5).unwrap();
        for _ in 0..5 {
            moving.step(&config()).unwrap();
        }
        assert!(!moving.droplets()[0].pinned);
        assert!(moving.droplets()[0].position.x < 8.0);
    }

    #[test]
    fn steep_droplet_moves_downhill_and_gentle_droplet_pins() {
        let mut steep =
            RivuletWorld::new(slope_terrain(2.0), RivuletParams::default())
                .unwrap();
        steep.add_droplet(DVec2::new(10.0, 4.0), 0.5).unwrap();
        steep.step(&config()).unwrap();
        assert!(steep.droplets()[0].velocity.x < 0.0);

        let mut gentle =
            RivuletWorld::new(slope_terrain(0.2), RivuletParams::default())
                .unwrap();
        gentle.add_droplet(DVec2::new(10.0, 4.0), 0.5).unwrap();
        gentle.step(&config()).unwrap();
        assert!(gentle.droplets()[0].pinned);
        assert_eq!(gentle.droplets()[0].velocity, DVec2::zero());
    }

    #[test]
    fn coalescence_conserves_volume() {
        let mut world =
            RivuletWorld::new(slope_terrain(0.2), RivuletParams::default())
                .unwrap();
        world.add_droplet(DVec2::new(5.0, 4.0), 0.4).unwrap();
        world.add_droplet(DVec2::new(5.05, 4.0), 0.6).unwrap();
        let before = world.total_volume();
        let receipt = world.step(&config()).unwrap();
        assert!(receipt.iterations >= 2);
        assert_eq!(world.droplets().len(), 1);
        assert!((world.droplets()[0].volume - 1.0).abs() < 1e-9);
        assert!((world.total_volume() - before).abs() < 1e-9);
    }

    #[test]
    fn film_flows_downhill_and_determinism_holds() {
        let mut a =
            RivuletWorld::new(slope_terrain(1.0), RivuletParams::default())
                .unwrap();
        let mut b =
            RivuletWorld::new(slope_terrain(1.0), RivuletParams::default())
                .unwrap();
        for world in [&mut a, &mut b] {
            world.add_film(DVec2::new(10.0, 4.0), 2.0, 0.5).unwrap();
            world.add_droplet(DVec2::new(6.0, 3.0), 0.25).unwrap();
        }
        let volume_before = a.film().values().iter().sum::<f64>();
        for _ in 0..5 {
            a.step(&config()).unwrap();
            b.step(&config()).unwrap();
        }
        assert_eq!(a.state_hash(), b.state_hash());
        let volume_after = a.film().values().iter().sum::<f64>();
        assert!((volume_before - volume_after).abs() < 1e-9);
        // Higher x has higher terrain, so film should spread toward lower x.
        assert!(a.film().get(8, 4).unwrap() > 0.0);
    }

    #[test]
    fn checkpoint_roundtrip_preserves_future_steps() {
        let mut world =
            RivuletWorld::new(slope_terrain(1.5), RivuletParams::default())
                .unwrap();
        world.add_film(DVec2::new(10.0, 4.0), 2.0, 0.4).unwrap();
        world.add_droplet(DVec2::new(8.0, 4.0), 0.5).unwrap();
        world.step(&config()).unwrap();
        let payload = world.checkpoint();
        let mut restored =
            RivuletWorld::new(slope_terrain(1.5), RivuletParams::default())
                .unwrap();
        restored.restore(&payload).unwrap();
        assert_eq!(restored.state_hash(), world.state_hash());
        let expected = world.step(&config()).unwrap();
        let actual = restored.step(&config()).unwrap();
        assert_eq!(actual.state_hash, expected.state_hash);
        let mut broken = payload.clone();
        let last = broken.len() - 1;
        broken[last] ^= 0xFF;
        assert!(restored.restore(&broken).is_err());
    }

    #[test]
    fn empty_world_steps_without_panicking() {
        let mut world =
            RivuletWorld::new(slope_terrain(1.0), RivuletParams::default())
                .unwrap();
        let receipt = world.step(&config()).unwrap();
        assert_eq!(receipt.step, 1);
        assert_eq!(world.droplets().len(), 0);
        assert!(receipt.max_residual.is_finite());
    }
}
