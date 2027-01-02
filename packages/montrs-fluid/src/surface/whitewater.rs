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

//! Whitewater: spray, foam and bubbles, plus surface wakes.
//!
//! Whitewater particles are emitted deterministically from source particles
//! (typically the fastest liquid particles) and are integrated with a
//! per-kind gravity scale: spray falls, foam lingers near the surface and
//! bubbles rise. Emission jitter comes from an explicitly seeded
//! [`montrs_math::Pcg32`], never from ambient entropy.

use crate::{
    core::{hash_combine, hash_f64s, hash_u64s},
    error::{FluidError, FluidResult},
    field::ScalarField2,
};
use montrs_math::{DVec2, DVec3, Pcg32};

/// The three whitewater classes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WhitewaterKind {
    /// Ballistic droplets thrown off the surface.
    Spray,
    /// Surface foam that lingers.
    Foam,
    /// Bubbles entrained below the surface; they rise.
    Bubble,
}

impl WhitewaterKind {
    /// Gravity multiplier applied to this class.
    pub fn gravity_scale(self) -> f64 {
        match self {
            Self::Spray => 1.0,
            Self::Foam => 0.1,
            Self::Bubble => -0.25,
        }
    }

    /// Stable tag used in checkpoints and hashes.
    pub fn tag(self) -> u64 {
        match self {
            Self::Spray => 0,
            Self::Foam => 1,
            Self::Bubble => 2,
        }
    }
}

/// One whitewater particle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WhitewaterParticle {
    /// World position.
    pub position: DVec3,
    /// World velocity.
    pub velocity: DVec3,
    /// Seconds since emission.
    pub age: f64,
    /// Seconds the particle lives.
    pub lifetime: f64,
    /// Class of the particle.
    pub kind: WhitewaterKind,
}

/// Tuning of a [`Whitewater`] system.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WhitewaterConfig {
    /// Speed above which a source emits spray.
    pub spray_threshold: f64,
    /// Speed above which a source emits foam.
    pub foam_threshold: f64,
    /// Speed above which a source emits bubbles.
    pub bubble_threshold: f64,
    /// Hard cap on the particle count.
    pub max_particles: usize,
    /// Gravity applied to spray; the other classes scale it.
    pub gravity: DVec3,
    /// Fraction of velocity lost per second.
    pub drag: f64,
    /// Velocity jitter applied at emission, in world units per second.
    pub jitter: f64,
}

impl Default for WhitewaterConfig {
    fn default() -> Self {
        Self {
            spray_threshold: 4.0,
            foam_threshold: 2.0,
            bubble_threshold: 0.5,
            max_particles: 4096,
            gravity: DVec3::new(0.0, -9.81, 0.0),
            drag: 0.5,
            jitter: 0.25,
        }
    }
}

impl WhitewaterConfig {
    /// Validate the configuration.
    pub fn validate(&self) -> FluidResult<()> {
        for (name, value) in [
            ("spray_threshold", self.spray_threshold),
            ("foam_threshold", self.foam_threshold),
            ("bubble_threshold", self.bubble_threshold),
            ("drag", self.drag),
            ("jitter", self.jitter),
        ] {
            if !value.is_finite() || value < 0.0 {
                return Err(FluidError::invalid(
                    name,
                    "value must be finite and non-negative",
                ));
            }
        }
        if !self.gravity.is_finite() {
            return Err(FluidError::invalid(
                "gravity",
                "gravity must be finite",
            ));
        }
        if self.max_particles == 0 {
            return Err(FluidError::invalid(
                "max_particles",
                "at least one particle must be allowed",
            ));
        }
        Ok(())
    }
}

/// Result of one [`Whitewater::step`].
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct WhitewaterStats {
    /// Particles that expired during the step.
    pub expired: usize,
    /// Particles still alive.
    pub active: usize,
}

/// A deterministic spray/foam/bubble system.
#[derive(Clone, Debug, PartialEq)]
pub struct Whitewater {
    particles: Vec<WhitewaterParticle>,
    config: WhitewaterConfig,
}

impl Whitewater {
    /// Build an empty system.
    pub fn new(config: WhitewaterConfig) -> FluidResult<Self> {
        config.validate()?;
        Ok(Self {
            particles: Vec::new(),
            config,
        })
    }

    /// Configuration.
    pub fn config(&self) -> WhitewaterConfig {
        self.config
    }

    /// The live particles, in emission order.
    pub fn particles(&self) -> &[WhitewaterParticle] {
        &self.particles
    }

    /// Emit one particle; returns `false` when the system is full or the
    /// input is not finite.
    pub fn emit(
        &mut self,
        position: DVec3,
        velocity: DVec3,
        kind: WhitewaterKind,
        lifetime: f64,
    ) -> bool {
        if self.particles.len() >= self.config.max_particles {
            return false;
        }
        if !position.is_finite()
            || !velocity.is_finite()
            || !lifetime.is_finite()
            || lifetime <= 0.0
        {
            return false;
        }
        self.particles.push(WhitewaterParticle {
            position,
            velocity,
            age: 0.0,
            lifetime,
            kind,
        });
        true
    }

    /// Classify source particles by speed and emit whitewater for them.
    ///
    /// `seed` drives the emission jitter, so the same sources and seed always
    /// produce the same particles. Returns the number emitted.
    pub fn emit_from_sources(
        &mut self,
        positions: &[DVec3],
        velocities: &[DVec3],
        seed: u64,
    ) -> FluidResult<usize> {
        if positions.len() != velocities.len() {
            return Err(FluidError::invalid(
                "sources",
                "position and velocity arrays must have the same length",
            ));
        }
        let mut rng = Pcg32::new(seed, 0x5eed);
        let mut emitted = 0usize;
        for index in 0..positions.len() {
            if self.particles.len() >= self.config.max_particles {
                break;
            }
            let position = positions[index];
            let velocity = velocities[index];
            if !position.is_finite() || !velocity.is_finite() {
                continue;
            }
            let speed = velocity.length();
            let kind = if speed >= self.config.spray_threshold {
                WhitewaterKind::Spray
            } else if speed >= self.config.foam_threshold {
                WhitewaterKind::Foam
            } else if speed >= self.config.bubble_threshold {
                WhitewaterKind::Bubble
            } else {
                continue;
            };
            let jitter = DVec3::new(
                rng.next_f64() - 0.5,
                rng.next_f64() - 0.5,
                rng.next_f64() - 0.5,
            ) * (2.0 * self.config.jitter);
            let lifetime = 0.5 + rng.next_f64();
            if self.emit(position, velocity + jitter, kind, lifetime) {
                emitted += 1;
            }
        }
        Ok(emitted)
    }

    /// Integrate the particles by `dt` seconds and drop the expired ones.
    pub fn step(&mut self, dt: f64) -> FluidResult<WhitewaterStats> {
        if !dt.is_finite() || dt < 0.0 {
            return Err(FluidError::invalid(
                "dt",
                "timestep must be finite and non-negative",
            ));
        }
        let drag = (1.0 - self.config.drag * dt).clamp(0.0, 1.0);
        let mut expired = 0usize;
        let mut kept = Vec::with_capacity(self.particles.len());
        for particle in self.particles.iter() {
            let mut next = *particle;
            next.velocity = (next.velocity
                + self.config.gravity * (dt * next.kind.gravity_scale()))
                * drag;
            next.position += next.velocity * dt;
            next.age += dt;
            if next.age >= next.lifetime || !next.position.is_finite() {
                expired += 1;
                continue;
            }
            kept.push(next);
        }
        self.particles = kept;
        Ok(WhitewaterStats {
            expired,
            active: self.particles.len(),
        })
    }

    /// Bit-exact hash of the particle set.
    pub fn state_hash(&self) -> u64 {
        let mut scalars = Vec::with_capacity(self.particles.len() * 8);
        let mut tags = Vec::with_capacity(self.particles.len());
        for particle in &self.particles {
            scalars.extend_from_slice(&[
                particle.position.x,
                particle.position.y,
                particle.position.z,
                particle.velocity.x,
                particle.velocity.y,
                particle.velocity.z,
                particle.age,
                particle.lifetime,
            ]);
            tags.push(particle.kind.tag());
        }
        hash_combine(hash_f64s(&scalars), hash_u64s(&tags))
    }
}

/// A surface wake: a displacement bump plus a foam trail on a 2D lattice.
#[derive(Clone, Debug, PartialEq)]
pub struct WakeField {
    height: ScalarField2,
    foam: ScalarField2,
}

impl WakeField {
    /// Build a calm wake field.
    pub fn new(
        nx: usize,
        ny: usize,
        h: f64,
        origin: DVec2,
    ) -> FluidResult<Self> {
        Ok(Self {
            height: ScalarField2::new(nx, ny, h, origin)?,
            foam: ScalarField2::new(nx, ny, h, origin)?,
        })
    }

    /// Surface displacement.
    pub fn height(&self) -> &ScalarField2 {
        &self.height
    }

    /// Foam coverage in `[0, 1]`.
    pub fn foam(&self) -> &ScalarField2 {
        &self.foam
    }

    /// Add a smooth bump of `strength` within `radius` of `p`.
    pub fn deposit(
        &mut self,
        p: DVec2,
        radius: f64,
        strength: f64,
    ) -> FluidResult<()> {
        if !p.is_finite()
            || !radius.is_finite()
            || radius <= 0.0
            || !strength.is_finite()
        {
            return Err(FluidError::invalid(
                "wake",
                "position and strength must be finite and radius positive",
            ));
        }
        let origin = self.height.origin();
        let h = self.height.h();
        let reach = (radius / h).ceil() as i64 + 1;
        let cx = ((p.x - origin.x) / h).round() as i64;
        let cy = ((p.y - origin.y) / h).round() as i64;
        for j in
            (cy - reach).max(0)..=(cy + reach).min(self.height.ny() as i64 - 1)
        {
            for i in (cx - reach).max(0)
                ..=(cx + reach).min(self.height.nx() as i64 - 1)
            {
                let node = DVec2::new(
                    origin.x + h * i as f64,
                    origin.y + h * j as f64,
                );
                let q = (node - p).length_squared() / (radius * radius);
                if q >= 1.0 {
                    continue;
                }
                let weight = (1.0 - q) * (1.0 - q);
                let idx = i as usize + self.height.nx() * j as usize;
                self.height.values_mut()[idx] += strength * weight;
                let foam = &mut self.foam.values_mut()[idx];
                *foam = (*foam + weight * strength.abs()).clamp(0.0, 1.0);
            }
        }
        Ok(())
    }

    /// Decay both fields; `decay` is the fraction lost per second.
    pub fn step(&mut self, dt: f64, decay: f64) -> FluidResult<()> {
        if !dt.is_finite() || dt < 0.0 || !decay.is_finite() || decay < 0.0 {
            return Err(FluidError::invalid(
                "decay",
                "timestep and decay must be finite and non-negative",
            ));
        }
        let keep = (1.0 - decay * dt).clamp(0.0, 1.0);
        for value in self.height.values_mut() {
            *value *= keep;
        }
        for value in self.foam.values_mut() {
            *value *= keep;
        }
        Ok(())
    }

    /// Bit-exact hash of both fields.
    pub fn state_hash(&self) -> u64 {
        hash_combine(
            hash_f64s(self.height.values()),
            hash_f64s(self.foam.values()),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn configuration_is_validated() {
        let mut config = WhitewaterConfig::default();
        assert!(Whitewater::new(config).is_ok());
        config.max_particles = 0;
        assert!(Whitewater::new(config).is_err());
        config = WhitewaterConfig::default();
        config.drag = -1.0;
        assert!(Whitewater::new(config).is_err());
    }

    #[test]
    fn emission_classifies_by_speed() {
        let mut w = Whitewater::new(WhitewaterConfig::default()).unwrap();
        let positions =
            vec![DVec3::zero(), DVec3::zero(), DVec3::zero(), DVec3::zero()];
        let velocities = vec![
            DVec3::new(0.0, 0.0, 0.0),
            DVec3::new(1.0, 0.0, 0.0),
            DVec3::new(3.0, 0.0, 0.0),
            DVec3::new(9.0, 0.0, 0.0),
        ];
        let emitted = w.emit_from_sources(&positions, &velocities, 7).unwrap();
        assert_eq!(emitted, 3);
        let kinds: Vec<WhitewaterKind> =
            w.particles().iter().map(|p| p.kind).collect();
        assert_eq!(
            kinds,
            vec![
                WhitewaterKind::Bubble,
                WhitewaterKind::Foam,
                WhitewaterKind::Spray
            ]
        );
    }

    #[test]
    fn emission_is_reproducible_for_a_seed() {
        let mut a = Whitewater::new(WhitewaterConfig::default()).unwrap();
        let mut b = Whitewater::new(WhitewaterConfig::default()).unwrap();
        let positions = vec![DVec3::new(1.0, 2.0, 3.0); 4];
        let velocities = vec![DVec3::new(0.0, -6.0, 0.0); 4];
        a.emit_from_sources(&positions, &velocities, 11).unwrap();
        b.emit_from_sources(&positions, &velocities, 11).unwrap();
        assert_eq!(a.state_hash(), b.state_hash());
        let mut c = Whitewater::new(WhitewaterConfig::default()).unwrap();
        c.emit_from_sources(&positions, &velocities, 12).unwrap();
        assert_ne!(a.state_hash(), c.state_hash());
    }

    #[test]
    fn particles_expire_and_bubbles_rise() {
        let mut w = Whitewater::new(WhitewaterConfig::default()).unwrap();
        assert!(w.emit(
            DVec3::zero(),
            DVec3::zero(),
            WhitewaterKind::Bubble,
            1.0
        ));
        assert!(!w.emit(
            DVec3::zero(),
            DVec3::zero(),
            WhitewaterKind::Spray,
            0.0
        ));
        w.step(0.5).unwrap();
        assert_eq!(w.particles().len(), 1);
        assert!(w.particles()[0].position.y > 0.0);
        let stats = w.step(1.0).unwrap();
        assert_eq!(stats.expired, 1);
        assert_eq!(stats.active, 0);
        assert!(w.step(-1.0).is_err());
    }

    #[test]
    fn particle_cap_is_respected() {
        let config = WhitewaterConfig {
            max_particles: 2,
            ..WhitewaterConfig::default()
        };
        let mut w = Whitewater::new(config).unwrap();
        let positions = vec![DVec3::zero(); 5];
        let velocities = vec![DVec3::new(9.0, 0.0, 0.0); 5];
        let emitted = w.emit_from_sources(&positions, &velocities, 1).unwrap();
        assert_eq!(emitted, 2);
    }

    #[test]
    fn mismatched_sources_are_rejected() {
        let mut w = Whitewater::new(WhitewaterConfig::default()).unwrap();
        assert!(w.emit_from_sources(&[DVec3::zero()], &[], 1).is_err());
    }

    #[test]
    fn wake_deposit_and_decay() {
        let mut wake = WakeField::new(8, 8, 0.5, DVec2::zero()).unwrap();
        wake.deposit(DVec2::new(2.0, 2.0), 1.0, 0.5).unwrap();
        assert!(wake.height().max().unwrap() > 0.0);
        assert!(wake.foam().max().unwrap() > 0.0);
        let before = wake.state_hash();
        wake.step(1.0, 0.5).unwrap();
        assert_ne!(wake.state_hash(), before);
        assert!(wake.deposit(DVec2::new(0.0, 0.0), 0.0, 1.0).is_err());
        assert!(wake.step(1.0, -1.0).is_err());
    }
}
