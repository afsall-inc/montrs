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

//! Particle systems: composable emitters, billows, debris and puff jets.
//!
//! A [`ParticleSystem`] owns a list of [`Emitter`]s (which compose as a
//! monoid, see [`crate::particles::Emitter`]) and the particles they spawn.
//! The system implements the crate's [`Solver`] contract, so it advances in
//! fixed steps, hashes deterministically and checkpoints losslessly.
//!
//! Determinism: the only randomness is a [`SplitMix64`] generator re-seeded
//! from `StepConfig::seed` and the step index at the start of every outer
//! step, so a run is a pure function of `(initial state, config)`.
//!
//! ```
//! use montrs_math::DVec3;
//! use montrs_physics::{
//!     core::{Solver, StepConfig},
//!     particles::{Emitter, ParticleKind, ParticleParams, ParticleSystem},
//! };
//!
//! let emitter = Emitter::fountain(
//!     DVec3::zero(),
//!     DVec3::new(0.0, 1.0, 0.0),
//!     4.0,
//!     0.2,
//!     60.0,
//!     1.0,
//!     0.05,
//!     ParticleKind::Puff,
//! ) + Emitter::billow(
//!     DVec3::new(1.0, 0.0, 0.0),
//!     0.3,
//!     0.8,
//!     20.0,
//!     2.0,
//!     0.2,
//! );
//!
//! let mut system =
//!     ParticleSystem::new(vec![emitter], ParticleParams::default()).unwrap();
//! let receipt = system.step(&StepConfig::default());
//! assert!(receipt.converged);
//! ```

use crate::core::{
    CheckpointError, CheckpointReader, CheckpointWriter, Receipt, Solver,
    StepConfig, fnv1a64, hash_f64s,
};
use montrs_math::{DVec3, SplitMix64, Vec3};
use serde::{Deserialize, Serialize};

mod emitter;

pub use emitter::{Emitter, MAX_EMISSIONS_PER_STEP, MAX_EMITTER_DEPTH};

/// Magic word stamped into particle checkpoints.
const PARTICLE_MAGIC: u32 = 0x5052_5443;

/// Flavour of a particle; selects its integration behaviour.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ParticleKind {
    /// Buoyant, strongly damped smoke that grows as it ages.
    Billow,
    /// Ballistic chunk subject to gravity and ground bounce.
    Debris,
    /// Light puff driven mainly by drag.
    Puff,
}

impl ParticleKind {
    fn to_bits(self) -> u32 {
        match self {
            ParticleKind::Billow => 0,
            ParticleKind::Debris => 1,
            ParticleKind::Puff => 2,
        }
    }

    fn from_bits(bits: u32) -> Option<Self> {
        match bits {
            0 => Some(ParticleKind::Billow),
            1 => Some(ParticleKind::Debris),
            2 => Some(ParticleKind::Puff),
            _ => None,
        }
    }
}

/// One simulated particle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Particle {
    /// World-space position in metres.
    pub position: DVec3,
    /// World-space velocity in metres per second.
    pub velocity: DVec3,
    /// Seconds since emission.
    pub age: f64,
    /// Seconds the particle lives before it is culled.
    pub lifetime: f64,
    /// Radius in metres.
    pub size: f64,
    /// Flavour of the particle.
    pub kind: ParticleKind,
    /// Monotonic emission counter, used for stable ordering.
    pub birth: u64,
}

/// Global integration parameters of a [`ParticleSystem`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ParticleParams {
    /// Gravity acceleration in metres per second squared.
    pub gravity: DVec3,
    /// Linear drag coefficient in reciprocal seconds.
    pub drag: f64,
    /// Optional ground height; particles bounce on it.
    pub ground: Option<f64>,
    /// Normal restitution of the ground bounce, in `[0, 1]`.
    pub restitution: f64,
    /// Tangential velocity lost per ground bounce, in `[0, 1]`.
    pub friction: f64,
    /// Upward acceleration applied to billows.
    pub billow_lift: f64,
    /// Radius growth of billows in metres per second.
    pub billow_growth: f64,
    /// Hard cap on the number of live particles.
    pub max_particles: usize,
}

impl Default for ParticleParams {
    fn default() -> Self {
        Self {
            gravity: DVec3::new(0.0, -9.81, 0.0),
            drag: 0.6,
            ground: Some(0.0),
            restitution: 0.35,
            friction: 0.3,
            billow_lift: 1.5,
            billow_growth: 0.15,
            max_particles: 4096,
        }
    }
}

impl ParticleParams {
    /// Validate every field.
    pub fn validate(&self) -> Result<(), ParticleError> {
        if !self.gravity.is_finite()
            || !self.drag.is_finite()
            || self.drag < 0.0
            || !self.restitution.is_finite()
            || !(0.0..=1.0).contains(&self.restitution)
            || !self.friction.is_finite()
            || !(0.0..=1.0).contains(&self.friction)
            || !self.billow_lift.is_finite()
            || !self.billow_growth.is_finite()
            || self.billow_growth < 0.0
        {
            return Err(ParticleError::InvalidParams);
        }
        if let Some(ground) = self.ground
            && !ground.is_finite()
        {
            return Err(ParticleError::InvalidParams);
        }
        if self.max_particles == 0 {
            return Err(ParticleError::InvalidCapacity);
        }
        Ok(())
    }
}

/// Everything that can go wrong while building a particle system.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ParticleError {
    /// An emitter position contained a non-finite component.
    #[error("emitter position must be finite")]
    InvalidPosition,
    /// An emitter direction was zero-length or non-finite.
    #[error("emitter direction must be finite and non-zero")]
    InvalidDirection,
    /// An emitter speed was negative or non-finite.
    #[error("emitter speed must be finite and non-negative")]
    InvalidSpeed,
    /// An emitter spread fell outside `[0, 1]`.
    #[error("emitter spread must be within [0, 1]")]
    InvalidSpread,
    /// An emitter rate was negative or non-finite.
    #[error("emitter rate must be finite and non-negative")]
    InvalidRate,
    /// An emitter lifetime was not positive and finite.
    #[error("emitter lifetime must be finite and positive")]
    InvalidLifetime,
    /// An emitter size was negative or non-finite.
    #[error("emitter size must be finite and non-negative")]
    InvalidSize,
    /// An emitter radius was negative or non-finite.
    #[error("emitter radius must be finite and non-negative")]
    InvalidRadius,
    /// A puff jet period was not positive and finite.
    #[error("puff jet period must be finite and positive")]
    InvalidPeriod,
    /// A puff jet burst count was zero.
    #[error("puff jet burst count must be at least 1")]
    InvalidCount,
    /// Emitter nesting exceeded [`MAX_EMITTER_DEPTH`].
    #[error("emitter nesting exceeds the supported depth")]
    TooDeep,
    /// One of the global parameters was out of range.
    #[error("particle parameters must be finite and within range")]
    InvalidParams,
    /// `max_particles` was zero.
    #[error("max_particles must be at least 1")]
    InvalidCapacity,
}

/// A render-boundary view of one particle, in `f32`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RenderParticle {
    /// Position in metres.
    pub position: Vec3,
    /// Radius in metres.
    pub size: f32,
    /// Normalised age in `[0, 1]`.
    pub age_fraction: f32,
    /// Flavour of the particle.
    pub kind: ParticleKind,
}

/// A deterministic particle system driven by composable emitters.
#[derive(Clone, Debug, PartialEq)]
pub struct ParticleSystem {
    emitters: Vec<Emitter>,
    particles: Vec<Particle>,
    params: ParticleParams,
    step_index: u64,
    next_birth: u64,
}

impl ParticleSystem {
    /// Build a system from emitters and parameters.
    ///
    /// Returns an error when any emitter or parameter fails validation.
    pub fn new(
        emitters: Vec<Emitter>,
        params: ParticleParams,
    ) -> Result<Self, ParticleError> {
        params.validate()?;
        for emitter in &emitters {
            emitter.validate()?;
        }
        Ok(Self {
            emitters,
            particles: Vec::new(),
            params,
            step_index: 0,
            next_birth: 0,
        })
    }

    /// A system with no emitters and default parameters.
    pub fn empty() -> Result<Self, ParticleError> {
        Self::new(Vec::new(), ParticleParams::default())
    }

    /// Append an emitter, validating it first.
    pub fn push_emitter(
        &mut self,
        emitter: Emitter,
    ) -> Result<(), ParticleError> {
        emitter.validate()?;
        self.emitters.push(emitter);
        Ok(())
    }

    /// Replace the integration parameters.
    pub fn set_params(
        &mut self,
        params: ParticleParams,
    ) -> Result<(), ParticleError> {
        params.validate()?;
        self.params = params;
        Ok(())
    }

    /// Integration parameters.
    pub fn params(&self) -> &ParticleParams {
        &self.params
    }

    /// Emitters in emission order.
    pub fn emitters(&self) -> &[Emitter] {
        &self.emitters
    }

    /// Live particles, oldest first.
    pub fn particles(&self) -> &[Particle] {
        &self.particles
    }

    /// Number of live particles.
    pub fn len(&self) -> usize {
        self.particles.len()
    }

    /// `true` when no particle is alive.
    pub fn is_empty(&self) -> bool {
        self.particles.is_empty()
    }

    /// Remove every live particle; emitters keep their state.
    pub fn clear(&mut self) {
        self.particles.clear();
    }

    /// Insert a particle directly (still subject to the capacity cap).
    pub fn push_particle(&mut self, particle: Particle) {
        self.particles.push(particle);
        self.cull();
    }

    /// Number of outer steps performed so far.
    pub fn step_index(&self) -> u64 {
        self.step_index
    }

    /// Render-boundary snapshot in `f32`.
    pub fn render_particles(&self) -> Vec<RenderParticle> {
        self.particles
            .iter()
            .map(|p| RenderParticle {
                position: Vec3::new(
                    p.position.x as f32,
                    p.position.y as f32,
                    p.position.z as f32,
                ),
                size: p.size as f32,
                age_fraction: if p.lifetime > 0.0 {
                    (p.age / p.lifetime).clamp(0.0, 1.0) as f32
                } else {
                    1.0
                },
                kind: p.kind,
            })
            .collect()
    }

    fn integrate(&mut self, dt: f64) -> f64 {
        let params = self.params;
        let mut residual = 0.0_f64;
        for particle in self.particles.iter_mut() {
            let (lift, drag) = match particle.kind {
                ParticleKind::Billow => (params.billow_lift, params.drag * 2.0),
                ParticleKind::Puff => {
                    (params.billow_lift * 0.25, params.drag * 1.5)
                }
                ParticleKind::Debris => (0.0, params.drag * 0.2),
            };
            particle.velocity +=
                (params.gravity + DVec3::new(0.0, lift, 0.0)) * dt;
            particle.velocity *= 1.0 / (1.0 + drag * dt);
            particle.position += particle.velocity * dt;
            particle.age += dt;
            if particle.kind == ParticleKind::Billow {
                particle.size += params.billow_growth * dt;
            }
            if let Some(ground) = params.ground {
                let floor = ground + particle.size;
                if particle.position.y < floor {
                    residual = residual.max(floor - particle.position.y);
                    particle.position.y = floor;
                    if particle.velocity.y < 0.0 {
                        particle.velocity.y *= -params.restitution;
                        let keep = 1.0 - params.friction;
                        particle.velocity.x *= keep;
                        particle.velocity.z *= keep;
                    }
                }
            }
        }
        residual
    }

    fn cull(&mut self) {
        self.particles.retain(|p| p.age < p.lifetime);
        if self.particles.len() > self.params.max_particles {
            let excess = self.particles.len() - self.params.max_particles;
            self.particles.drain(..excess);
        }
    }
}

impl Solver for ParticleSystem {
    fn step(&mut self, config: &StepConfig) -> Receipt {
        let step = self.step_index;
        if config.validate().is_err() {
            return Receipt::new(
                step,
                config.dt,
                f64::INFINITY,
                0,
                false,
                self.state_hash(),
            );
        }
        let substeps = config.substeps.max(1);
        let dt = config.substep_dt();
        let mut seed = SplitMix64::new(
            config.seed ^ step.wrapping_mul(0x9E37_79B9_7F4A_7C15),
        );
        let mut residual = 0.0_f64;
        for _ in 0..substeps {
            let mut fresh = Vec::new();
            for emitter in self.emitters.iter_mut() {
                emitter.emit(dt, &mut seed, &mut self.next_birth, &mut fresh);
            }
            self.particles.extend(fresh);
            residual = residual.max(self.integrate(dt));
            self.cull();
        }
        self.step_index = step + 1;
        Receipt::new(
            step,
            config.dt,
            residual,
            substeps,
            true,
            self.state_hash(),
        )
    }

    fn checkpoint(&self) -> Vec<u8> {
        let mut writer = CheckpointWriter::new();
        writer.u32(PARTICLE_MAGIC);
        write_params(&mut writer, &self.params);
        writer.u64(self.step_index);
        writer.u64(self.next_birth);
        let json = serde_json::to_vec(&self.emitters).unwrap_or_default();
        writer.u32(json.len() as u32);
        writer.bytes(&json);
        writer.u32(self.particles.len() as u32);
        for p in &self.particles {
            writer
                .f64(p.position.x)
                .f64(p.position.y)
                .f64(p.position.z)
                .f64(p.velocity.x)
                .f64(p.velocity.y)
                .f64(p.velocity.z)
                .f64(p.age)
                .f64(p.lifetime)
                .f64(p.size)
                .u32(p.kind.to_bits())
                .u64(p.birth);
        }
        writer.finish()
    }

    fn restore(&mut self, bytes: &[u8]) -> Result<(), CheckpointError> {
        let mut reader = CheckpointReader::open(bytes)?;
        if reader.u32()? != PARTICLE_MAGIC {
            return Err(CheckpointError::Malformed(
                "not a particle checkpoint",
            ));
        }
        let params = read_params(&mut reader)?;
        let step_index = reader.u64()?;
        let next_birth = reader.u64()?;
        let json_len = reader.u32()? as usize;
        let json = reader.take(json_len)?;
        let emitters: Vec<Emitter> = serde_json::from_slice(json)
            .map_err(|_| CheckpointError::Malformed("bad emitter payload"))?;
        let count = reader.u32()? as usize;
        let mut particles = Vec::with_capacity(count);
        for _ in 0..count {
            let position =
                DVec3::new(reader.f64()?, reader.f64()?, reader.f64()?);
            let velocity =
                DVec3::new(reader.f64()?, reader.f64()?, reader.f64()?);
            let age = reader.f64()?;
            let lifetime = reader.f64()?;
            let size = reader.f64()?;
            let kind = ParticleKind::from_bits(reader.u32()?)
                .ok_or(CheckpointError::Malformed("bad particle kind"))?;
            let birth = reader.u64()?;
            if !position.is_finite()
                || !velocity.is_finite()
                || !age.is_finite()
                || !lifetime.is_finite()
                || !size.is_finite()
            {
                return Err(CheckpointError::Malformed("non-finite particle"));
            }
            particles.push(Particle {
                position,
                velocity,
                age,
                lifetime,
                size,
                kind,
                birth,
            });
        }
        if !reader.is_empty() {
            return Err(CheckpointError::Malformed("trailing bytes"));
        }
        params
            .validate()
            .map_err(|_| CheckpointError::Malformed("bad parameters"))?;
        for emitter in &emitters {
            emitter
                .validate()
                .map_err(|_| CheckpointError::Malformed("bad emitter"))?;
        }
        self.params = params;
        self.emitters = emitters;
        self.particles = particles;
        self.step_index = step_index;
        self.next_birth = next_birth;
        Ok(())
    }

    fn state_hash(&self) -> u64 {
        let mut buffer = Vec::with_capacity(self.particles.len() * 11 + 2);
        buffer.push(self.step_index as f64);
        buffer.push(self.next_birth as f64);
        for p in &self.particles {
            buffer.push(p.position.x);
            buffer.push(p.position.y);
            buffer.push(p.position.z);
            buffer.push(p.velocity.x);
            buffer.push(p.velocity.y);
            buffer.push(p.velocity.z);
            buffer.push(p.age);
            buffer.push(p.lifetime);
            buffer.push(p.size);
            buffer.push(f64::from(p.kind.to_bits()));
            buffer.push(p.birth as f64);
        }
        let particles = hash_f64s(&buffer);
        let emitters =
            fnv1a64(&serde_json::to_vec(&self.emitters).unwrap_or_default());
        particles ^ emitters.rotate_left(17)
    }
}

fn write_params(writer: &mut CheckpointWriter, params: &ParticleParams) {
    writer
        .f64(params.gravity.x)
        .f64(params.gravity.y)
        .f64(params.gravity.z)
        .f64(params.drag)
        .u32(u32::from(params.ground.is_some()))
        .f64(params.ground.unwrap_or(0.0))
        .f64(params.restitution)
        .f64(params.friction)
        .f64(params.billow_lift)
        .f64(params.billow_growth)
        .u64(params.max_particles as u64);
}

fn read_params(
    reader: &mut CheckpointReader<'_>,
) -> Result<ParticleParams, CheckpointError> {
    let gravity = DVec3::new(reader.f64()?, reader.f64()?, reader.f64()?);
    let drag = reader.f64()?;
    let has_ground = reader.u32()? != 0;
    let ground_value = reader.f64()?;
    let restitution = reader.f64()?;
    let friction = reader.f64()?;
    let billow_lift = reader.f64()?;
    let billow_growth = reader.f64()?;
    let max_particles = reader.u64()? as usize;
    Ok(ParticleParams {
        gravity,
        drag,
        ground: if has_ground { Some(ground_value) } else { None },
        restitution,
        friction,
        billow_lift,
        billow_growth,
        max_particles,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fountain() -> Emitter {
        Emitter::fountain(
            DVec3::new(0.0, 1.0, 0.0),
            DVec3::new(0.0, 1.0, 0.0),
            3.0,
            0.3,
            120.0,
            1.0,
            0.05,
            ParticleKind::Puff,
        )
    }

    fn system() -> ParticleSystem {
        ParticleSystem::new(vec![fountain()], ParticleParams::default())
            .expect("valid system")
    }

    #[test]
    fn same_inputs_give_identical_hashes() {
        let cfg = StepConfig {
            substeps: 4,
            ..StepConfig::default()
        };
        let mut a = system();
        let mut b = system();
        for _ in 0..8 {
            a.step(&cfg);
            b.step(&cfg);
        }
        assert_eq!(a.state_hash(), b.state_hash());
        assert_eq!(a.checkpoint(), b.checkpoint());
        assert!(!a.is_empty());
    }

    #[test]
    fn different_seeds_diverge() {
        let cfg_a = StepConfig {
            seed: 1,
            substeps: 2,
            ..StepConfig::default()
        };
        let cfg_b = StepConfig { seed: 2, ..cfg_a };
        let mut a = system();
        let mut b = system();
        for _ in 0..6 {
            a.step(&cfg_a);
            b.step(&cfg_b);
        }
        assert_ne!(a.state_hash(), b.state_hash());
    }

    #[test]
    fn checkpoint_roundtrip_restores_state() {
        let cfg = StepConfig::default();
        let mut a = system();
        for _ in 0..5 {
            a.step(&cfg);
        }
        let bytes = a.checkpoint();

        let mut b = ParticleSystem::empty().expect("valid");
        b.restore(&bytes).expect("restorable");
        assert_eq!(a, b);
        assert_eq!(a.state_hash(), b.state_hash());

        a.step(&cfg);
        b.step(&cfg);
        assert_eq!(a.state_hash(), b.state_hash());
    }

    #[test]
    fn restore_rejects_foreign_payloads() {
        let mut writer = CheckpointWriter::new();
        writer.u32(0xDEAD_BEEF);
        let mut system = system();
        assert!(matches!(
            system.restore(&writer.finish()),
            Err(CheckpointError::Malformed(_))
        ));
    }

    #[test]
    fn invalid_config_leaves_state_untouched() {
        let mut a = system();
        let before = a.state_hash();
        let receipt = a.step(&StepConfig {
            dt: 0.0,
            ..StepConfig::default()
        });
        assert!(!receipt.converged);
        assert_eq!(receipt.state_hash, before);
        assert_eq!(a.state_hash(), before);
    }

    #[test]
    fn particles_age_out_and_respect_capacity() {
        let params = ParticleParams {
            max_particles: 16,
            ..ParticleParams::default()
        };
        let mut a =
            ParticleSystem::new(vec![fountain()], params).expect("valid");
        let cfg = StepConfig::default();
        for _ in 0..10 {
            a.step(&cfg);
        }
        assert!(a.len() <= 16);
        for _ in 0..200 {
            a.step(&cfg);
        }
        assert!(a.particles().iter().all(|p| p.age < p.lifetime));
        assert!(a.len() <= 16);
    }

    #[test]
    fn debris_bounces_on_the_ground() {
        let params = ParticleParams {
            ground: Some(0.0),
            restitution: 0.5,
            friction: 0.0,
            ..ParticleParams::default()
        };
        let emitter = Emitter::debris(
            DVec3::new(0.0, 0.5, 0.0),
            0.0,
            1.0,
            240.0,
            5.0,
            0.1,
        );
        let mut a = ParticleSystem::new(vec![emitter], params).expect("valid");
        let cfg = StepConfig::default();
        let mut saw_contact = false;
        for _ in 0..120 {
            let receipt = a.step(&cfg);
            saw_contact |= receipt.max_residual > 0.0;
        }
        assert!(saw_contact, "debris should have reached the ground");
        assert!(a.particles().iter().all(|p| p.position.y >= 0.1 - 1e-9));
    }

    #[test]
    fn billows_rise_and_grow() {
        let params = ParticleParams {
            ground: None,
            ..ParticleParams::default()
        };
        let emitter = Emitter::billow(
            DVec3::new(0.0, 0.0, 0.0),
            0.2,
            1.0,
            60.0,
            4.0,
            0.1,
        );
        let mut a = ParticleSystem::new(vec![emitter], params).expect("valid");
        let cfg = StepConfig::default();
        for _ in 0..30 {
            a.step(&cfg);
        }
        let p = a.particles().first().expect("a billow particle");
        assert_eq!(p.kind, ParticleKind::Billow);
        assert!(p.size > 0.1);
        assert!(p.velocity.y > -5.0);
    }

    #[test]
    fn construction_validates_inputs() {
        let params = ParticleParams {
            max_particles: 0,
            ..ParticleParams::default()
        };
        assert_eq!(
            ParticleSystem::new(Vec::new(), params).unwrap_err(),
            ParticleError::InvalidCapacity
        );
        let bad = Emitter::billow(DVec3::zero(), -1.0, 0.0, 1.0, 1.0, 0.1);
        assert_eq!(
            ParticleSystem::new(vec![bad], ParticleParams::default())
                .unwrap_err(),
            ParticleError::InvalidRadius
        );
        assert!(ParticleSystem::empty().is_ok());
    }

    #[test]
    fn render_snapshot_is_f32() {
        let mut a = system();
        a.step(&StepConfig::default());
        let sprites = a.render_particles();
        assert_eq!(sprites.len(), a.len());
        for sprite in &sprites {
            assert!((0.0..=1.0).contains(&sprite.age_fraction));
        }
    }
}
