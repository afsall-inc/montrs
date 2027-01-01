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

//! Emitter descriptions and the emitter monoid.
//!
//! Every emitter is a small, serialisable value object that owns its own
//! deterministic emission state (a rate credit or a burst timer). Emitters
//! compose with [`Emitter::combine`] (or `+`), which is associative and has
//! [`Emitter::Empty`] as its identity, so an effect can be assembled from
//! independent pieces without ordering surprises: leaves always emit in a
//! stable, flattened, depth-first order.
//!
//! Emission is a pure function of the emitter state, the substep duration and
//! the caller-supplied generator, so a seeded run reproduces bit-identically.

use crate::particles::{Particle, ParticleError, ParticleKind};
use montrs_math::{
    DVec2, DVec3, SplitMix64,
    sampling::{orthonormal_basis, uniform_cone, uniform_sphere},
};
use serde::{Deserialize, Serialize};

/// Maximum nesting depth accepted for [`Emitter::Combined`].
pub const MAX_EMITTER_DEPTH: usize = 16;

/// Upper bound on the number of particles one emitter may spawn in one
/// substep. Rate credits above this bound are clamped instead of being
/// carried forever, so a pathological rate cannot stall the simulation.
pub const MAX_EMISSIONS_PER_STEP: usize = 4096;

/// A composable particle source.
///
/// The enum is a monoid under [`Emitter::combine`]: [`Emitter::Empty`] is the
/// identity and combining is associative.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Emitter {
    /// Identity emitter: spawns nothing.
    Empty,
    /// Continuous point source emitting into a cone around `direction`.
    ///
    /// `spread` is the fraction of the full sphere covered by the cone
    /// (`0` = a single ray, `1` = every direction).
    Fountain {
        /// Emission position.
        position: DVec3,
        /// Preferred direction; normalised internally.
        direction: DVec3,
        /// Launch speed in metres per second.
        speed: f64,
        /// Cone coverage in `[0, 1]`.
        spread: f64,
        /// Particles spawned per second.
        rate: f64,
        /// Particle lifetime in seconds.
        lifetime: f64,
        /// Initial particle radius in metres.
        size: f64,
        /// Flavour of the spawned particles.
        kind: ParticleKind,
        /// Accumulated emission credit.
        #[serde(default)]
        credit: f64,
    },
    /// Rising, expanding smoke billow.
    Billow {
        /// Centre of the billow.
        position: DVec3,
        /// Radius of the spawn volume.
        radius: f64,
        /// Upward launch speed in metres per second.
        rise: f64,
        /// Particles spawned per second.
        rate: f64,
        /// Particle lifetime in seconds.
        lifetime: f64,
        /// Initial particle radius in metres.
        size: f64,
        /// Accumulated emission credit.
        #[serde(default)]
        credit: f64,
    },
    /// Bursts of puffs travelling along a direction.
    PuffJet {
        /// Jet origin.
        origin: DVec3,
        /// Jet direction; normalised internally.
        direction: DVec3,
        /// Launch speed in metres per second.
        speed: f64,
        /// Cone coverage in `[0, 1]`.
        spread: f64,
        /// Seconds between bursts.
        period: f64,
        /// Particles per burst.
        count: u32,
        /// Particle lifetime in seconds.
        lifetime: f64,
        /// Initial particle radius in metres.
        size: f64,
        /// Time accumulated since the previous burst.
        #[serde(default)]
        timer: f64,
    },
    /// Ballistic debris launched into the upper hemisphere.
    Debris {
        /// Centre of the spawn volume.
        position: DVec3,
        /// Radius of the spawn volume.
        radius: f64,
        /// Launch speed in metres per second.
        speed: f64,
        /// Particles spawned per second.
        rate: f64,
        /// Particle lifetime in seconds.
        lifetime: f64,
        /// Initial particle radius in metres.
        size: f64,
        /// Accumulated emission credit.
        #[serde(default)]
        credit: f64,
    },
    /// Composition of emitters, emitted in list order.
    Combined(Vec<Emitter>),
}

impl Emitter {
    /// The identity of the emitter monoid.
    pub const fn identity() -> Self {
        Emitter::Empty
    }

    /// Build a [`Emitter::Fountain`].
    #[allow(clippy::too_many_arguments)]
    pub fn fountain(
        position: DVec3,
        direction: DVec3,
        speed: f64,
        spread: f64,
        rate: f64,
        lifetime: f64,
        size: f64,
        kind: ParticleKind,
    ) -> Self {
        Emitter::Fountain {
            position,
            direction,
            speed,
            spread,
            rate,
            lifetime,
            size,
            kind,
            credit: 0.0,
        }
    }

    /// Build an [`Emitter::Billow`].
    pub fn billow(
        position: DVec3,
        radius: f64,
        rise: f64,
        rate: f64,
        lifetime: f64,
        size: f64,
    ) -> Self {
        Emitter::Billow {
            position,
            radius,
            rise,
            rate,
            lifetime,
            size,
            credit: 0.0,
        }
    }

    /// Build an [`Emitter::PuffJet`].
    #[allow(clippy::too_many_arguments)]
    pub fn puff_jet(
        origin: DVec3,
        direction: DVec3,
        speed: f64,
        spread: f64,
        period: f64,
        count: u32,
        lifetime: f64,
        size: f64,
    ) -> Self {
        Emitter::PuffJet {
            origin,
            direction,
            speed,
            spread,
            period,
            count,
            lifetime,
            size,
            timer: 0.0,
        }
    }

    /// Build an [`Emitter::Debris`].
    pub fn debris(
        position: DVec3,
        radius: f64,
        speed: f64,
        rate: f64,
        lifetime: f64,
        size: f64,
    ) -> Self {
        Emitter::Debris {
            position,
            radius,
            speed,
            rate,
            lifetime,
            size,
            credit: 0.0,
        }
    }

    /// `true` when this emitter is the monoid identity.
    pub fn is_identity(&self) -> bool {
        matches!(self, Emitter::Empty)
    }

    /// Flatten this emitter into its leaves, dropping identities and
    /// preserving depth-first, left-to-right order.
    pub fn canonical(self) -> Self {
        let mut leaves = Vec::new();
        self.collect(&mut leaves, 0);
        match leaves.len() {
            0 => Emitter::Empty,
            1 => leaves.pop().unwrap_or(Emitter::Empty),
            _ => Emitter::Combined(leaves),
        }
    }

    fn collect(self, out: &mut Vec<Emitter>, depth: usize) {
        match self {
            Emitter::Empty => {}
            Emitter::Combined(list) => {
                if depth >= MAX_EMITTER_DEPTH {
                    return;
                }
                for emitter in list {
                    emitter.collect(out, depth + 1);
                }
            }
            leaf => out.push(leaf),
        }
    }

    /// Number of non-identity leaves.
    pub fn leaf_count(&self) -> usize {
        match self {
            Emitter::Empty => 0,
            Emitter::Combined(list) => {
                list.iter().map(Emitter::leaf_count).sum()
            }
            _ => 1,
        }
    }

    /// Borrowed leaves in emission order.
    pub fn leaves(&self) -> Vec<&Emitter> {
        let mut out = Vec::new();
        self.walk(&mut out, 0);
        out
    }

    fn walk<'a>(&'a self, out: &mut Vec<&'a Emitter>, depth: usize) {
        match self {
            Emitter::Empty => {}
            Emitter::Combined(list) => {
                if depth >= MAX_EMITTER_DEPTH {
                    return;
                }
                for emitter in list {
                    emitter.walk(out, depth + 1);
                }
            }
            leaf => out.push(leaf),
        }
    }

    /// Monoid composition: `self` emits first, then `other`.
    pub fn combine(self, other: Self) -> Self {
        let mut leaves = Vec::new();
        self.collect(&mut leaves, 0);
        other.collect(&mut leaves, 0);
        match leaves.len() {
            0 => Emitter::Empty,
            1 => leaves.pop().unwrap_or(Emitter::Empty),
            _ => Emitter::Combined(leaves),
        }
    }

    /// Check every field for finiteness and range.
    pub fn validate(&self) -> Result<(), ParticleError> {
        self.validate_depth(0)
    }

    fn validate_depth(&self, depth: usize) -> Result<(), ParticleError> {
        match self {
            Emitter::Empty => Ok(()),
            Emitter::Combined(list) => {
                if depth >= MAX_EMITTER_DEPTH {
                    return Err(ParticleError::TooDeep);
                }
                for emitter in list {
                    emitter.validate_depth(depth + 1)?;
                }
                Ok(())
            }
            Emitter::Fountain {
                position,
                direction,
                speed,
                spread,
                rate,
                lifetime,
                size,
                credit,
                ..
            } => {
                check_point(*position)?;
                check_direction(*direction)?;
                check_non_negative(*speed, ParticleError::InvalidSpeed)?;
                check_spread(*spread)?;
                check_non_negative(*rate, ParticleError::InvalidRate)?;
                check_lifetime(*lifetime)?;
                check_non_negative(*size, ParticleError::InvalidSize)?;
                check_non_negative(*credit, ParticleError::InvalidRate)?;
                Ok(())
            }
            Emitter::Billow {
                position,
                radius,
                rise,
                rate,
                lifetime,
                size,
                credit,
            } => {
                check_point(*position)?;
                check_non_negative(*radius, ParticleError::InvalidRadius)?;
                check_non_negative(*rise, ParticleError::InvalidSpeed)?;
                check_non_negative(*rate, ParticleError::InvalidRate)?;
                check_lifetime(*lifetime)?;
                check_non_negative(*size, ParticleError::InvalidSize)?;
                check_non_negative(*credit, ParticleError::InvalidRate)?;
                Ok(())
            }
            Emitter::PuffJet {
                origin,
                direction,
                speed,
                spread,
                period,
                count,
                lifetime,
                size,
                timer,
            } => {
                check_point(*origin)?;
                check_direction(*direction)?;
                check_non_negative(*speed, ParticleError::InvalidSpeed)?;
                check_spread(*spread)?;
                if !period.is_finite() || *period <= 0.0 {
                    return Err(ParticleError::InvalidPeriod);
                }
                if *count == 0 {
                    return Err(ParticleError::InvalidCount);
                }
                check_lifetime(*lifetime)?;
                check_non_negative(*size, ParticleError::InvalidSize)?;
                check_non_negative(*timer, ParticleError::InvalidPeriod)?;
                Ok(())
            }
            Emitter::Debris {
                position,
                radius,
                speed,
                rate,
                lifetime,
                size,
                credit,
            } => {
                check_point(*position)?;
                check_non_negative(*radius, ParticleError::InvalidRadius)?;
                check_non_negative(*speed, ParticleError::InvalidSpeed)?;
                check_non_negative(*rate, ParticleError::InvalidRate)?;
                check_lifetime(*lifetime)?;
                check_non_negative(*size, ParticleError::InvalidSize)?;
                check_non_negative(*credit, ParticleError::InvalidRate)?;
                Ok(())
            }
        }
    }

    /// Advance the emitter by `dt` seconds, appending new particles to `out`.
    ///
    /// `rng` must be seeded by the caller; `next_birth` is the monotonic
    /// birth counter shared by the owning system.
    pub(crate) fn emit(
        &mut self,
        dt: f64,
        rng: &mut SplitMix64,
        next_birth: &mut u64,
        out: &mut Vec<Particle>,
    ) {
        match self {
            Emitter::Empty => {}
            Emitter::Combined(list) => {
                for emitter in list.iter_mut() {
                    emitter.emit(dt, rng, next_birth, out);
                }
            }
            Emitter::Fountain {
                position,
                direction,
                speed,
                spread,
                rate,
                lifetime,
                size,
                kind,
                credit,
            } => {
                let budget = spend(credit, *rate * dt);
                for _ in 0..budget {
                    let dir = jitter_direction(*direction, *spread, rng);
                    let launch = *speed * (0.75 + 0.5 * rng.next_f64());
                    spawn(
                        out,
                        next_birth,
                        *position,
                        dir * launch,
                        *lifetime,
                        *size,
                        *kind,
                    );
                }
            }
            Emitter::Billow {
                position,
                radius,
                rise,
                rate,
                lifetime,
                size,
                credit,
            } => {
                let budget = spend(credit, *rate * dt);
                for _ in 0..budget {
                    let offset = uniform_sphere(DVec2::new(
                        rng.next_f64(),
                        rng.next_f64(),
                    )) * (*radius * rng.next_f64().cbrt());
                    let velocity = DVec3::new(
                        (rng.next_f64() - 0.5) * 0.2 * *rise,
                        *rise * (0.6 + 0.8 * rng.next_f64()),
                        (rng.next_f64() - 0.5) * 0.2 * *rise,
                    );
                    spawn(
                        out,
                        next_birth,
                        *position + offset,
                        velocity,
                        *lifetime,
                        *size,
                        ParticleKind::Billow,
                    );
                }
            }
            Emitter::PuffJet {
                origin,
                direction,
                speed,
                spread,
                period,
                count,
                lifetime,
                size,
                timer,
            } => {
                *timer += dt;
                let mut bursts = 0usize;
                while *timer >= *period && bursts < MAX_EMISSIONS_PER_STEP {
                    *timer -= *period;
                    bursts += 1;
                    for _ in 0..*count {
                        let dir = jitter_direction(*direction, *spread, rng);
                        let launch = *speed * (0.8 + 0.4 * rng.next_f64());
                        spawn(
                            out,
                            next_birth,
                            *origin,
                            dir * launch,
                            *lifetime,
                            *size,
                            ParticleKind::Puff,
                        );
                    }
                }
                if *timer > *period {
                    *timer = *period;
                }
            }
            Emitter::Debris {
                position,
                radius,
                speed,
                rate,
                lifetime,
                size,
                credit,
            } => {
                let budget = spend(credit, *rate * dt);
                for _ in 0..budget {
                    let dir =
                        jitter_direction(DVec3::new(0.0, 1.0, 0.0), 0.5, rng);
                    let launch = *speed * (0.4 + 0.6 * rng.next_f64());
                    let offset = dir * (*radius * rng.next_f64());
                    spawn(
                        out,
                        next_birth,
                        *position + offset,
                        dir * launch,
                        *lifetime,
                        *size,
                        ParticleKind::Debris,
                    );
                }
            }
        }
    }
}

impl core::ops::Add for Emitter {
    type Output = Emitter;

    fn add(self, rhs: Self) -> Self::Output {
        self.combine(rhs)
    }
}

fn spend(credit: &mut f64, amount: f64) -> usize {
    if !amount.is_finite() || amount <= 0.0 {
        return 0;
    }
    *credit += amount;
    let whole = credit.floor();
    let budget = if whole >= MAX_EMISSIONS_PER_STEP as f64 {
        MAX_EMISSIONS_PER_STEP
    } else {
        whole.max(0.0) as usize
    };
    *credit -= budget as f64;
    if *credit > MAX_EMISSIONS_PER_STEP as f64 {
        *credit = MAX_EMISSIONS_PER_STEP as f64;
    }
    budget
}

#[allow(clippy::too_many_arguments)]
fn spawn(
    out: &mut Vec<Particle>,
    next_birth: &mut u64,
    position: DVec3,
    velocity: DVec3,
    lifetime: f64,
    size: f64,
    kind: ParticleKind,
) {
    out.push(Particle {
        position,
        velocity,
        age: 0.0,
        lifetime,
        size,
        kind,
        birth: *next_birth,
    });
    *next_birth = next_birth.wrapping_add(1);
}

fn jitter_direction(
    direction: DVec3,
    spread: f64,
    rng: &mut SplitMix64,
) -> DVec3 {
    let base = direction
        .try_normalize()
        .unwrap_or(DVec3::new(0.0, 1.0, 0.0));
    let coverage = spread.clamp(0.0, 1.0);
    let cos_max = 1.0 - 2.0 * coverage;
    let local =
        uniform_cone(DVec2::new(rng.next_f64(), rng.next_f64()), cos_max);
    let (tangent, bitangent) = orthonormal_basis(base);
    (tangent * local.x + bitangent * local.y + base * local.z)
        .try_normalize()
        .unwrap_or(base)
}

fn check_point(value: DVec3) -> Result<(), ParticleError> {
    if value.is_finite() {
        Ok(())
    } else {
        Err(ParticleError::InvalidPosition)
    }
}

fn check_direction(value: DVec3) -> Result<(), ParticleError> {
    if value.is_finite() && value.length_squared() > 0.0 {
        Ok(())
    } else {
        Err(ParticleError::InvalidDirection)
    }
}

fn check_non_negative(
    value: f64,
    error: ParticleError,
) -> Result<(), ParticleError> {
    if value.is_finite() && value >= 0.0 {
        Ok(())
    } else {
        Err(error)
    }
}

fn check_spread(value: f64) -> Result<(), ParticleError> {
    if value.is_finite() && (0.0..=1.0).contains(&value) {
        Ok(())
    } else {
        Err(ParticleError::InvalidSpread)
    }
}

fn check_lifetime(value: f64) -> Result<(), ParticleError> {
    if value.is_finite() && value > 0.0 {
        Ok(())
    } else {
        Err(ParticleError::InvalidLifetime)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn leaf(tag: f64) -> Emitter {
        Emitter::debris(DVec3::new(tag, 0.0, 0.0), 0.1, 1.0, 1.0, 1.0, 0.1)
    }

    #[test]
    fn combine_is_a_monoid() {
        let a = leaf(0.0);
        let b = leaf(1.0);
        let c = leaf(2.0);

        assert_eq!(Emitter::identity().combine(a.clone()), a.clone());
        assert_eq!(a.clone().combine(Emitter::identity()), a.clone());

        let left = a.clone().combine(b.clone()).combine(c.clone());
        let right = a.clone().combine(b.clone().combine(c.clone()));
        assert_eq!(left, right);
        assert_eq!(left.leaf_count(), 3);
    }

    #[test]
    fn combine_flattens_nested_combinations() {
        let nested = Emitter::Combined(vec![
            Emitter::Combined(vec![leaf(0.0), Emitter::Empty]),
            leaf(1.0),
        ]);
        let flat = leaf(0.0).combine(leaf(1.0));
        assert_eq!(nested.canonical(), flat);
        assert_eq!(flat.leaf_count(), 2);
        assert!(Emitter::Empty.canonical().is_identity());
    }

    #[test]
    fn add_operator_matches_combine() {
        let a = leaf(0.0);
        let b = leaf(1.0);
        assert_eq!(a.clone() + b.clone(), a.clone().combine(b));
    }

    #[test]
    fn validation_rejects_degenerate_emitters() {
        let zero_dir = Emitter::fountain(
            DVec3::zero(),
            DVec3::zero(),
            1.0,
            0.0,
            1.0,
            1.0,
            0.1,
            ParticleKind::Puff,
        );
        assert_eq!(zero_dir.validate(), Err(ParticleError::InvalidDirection));

        let bad_rate = Emitter::billow(DVec3::zero(), 0.0, 0.0, -1.0, 1.0, 0.1);
        assert_eq!(bad_rate.validate(), Err(ParticleError::InvalidRate));

        let bad_period = Emitter::puff_jet(
            DVec3::zero(),
            DVec3::new(0.0, 1.0, 0.0),
            1.0,
            0.1,
            0.0,
            4,
            1.0,
            0.1,
        );
        assert_eq!(bad_period.validate(), Err(ParticleError::InvalidPeriod));

        let deep = {
            let mut e = leaf(0.0);
            for _ in 0..(MAX_EMITTER_DEPTH + 2) {
                e = Emitter::Combined(vec![e]);
            }
            e
        };
        assert_eq!(deep.validate(), Err(ParticleError::TooDeep));
    }

    #[test]
    fn emission_is_rate_limited_and_deterministic() {
        let mut a = Emitter::fountain(
            DVec3::zero(),
            DVec3::new(0.0, 1.0, 0.0),
            2.0,
            0.25,
            30.0,
            2.0,
            0.1,
            ParticleKind::Puff,
        );
        let mut b = a.clone();
        let mut ra = SplitMix64::new(11);
        let mut rb = SplitMix64::new(11);
        let mut na = 0u64;
        let mut nb = 0u64;
        let mut out_a = Vec::new();
        let mut out_b = Vec::new();
        for _ in 0..10 {
            a.emit(1.0 / 60.0, &mut ra, &mut na, &mut out_a);
            b.emit(1.0 / 60.0, &mut rb, &mut nb, &mut out_b);
        }
        assert_eq!(out_a.len(), 5);
        assert_eq!(out_a, out_b);
        assert!(out_a.iter().all(|p| p.velocity.y > 0.0));
    }

    #[test]
    fn puff_jet_bursts_on_period() {
        let mut jet = Emitter::puff_jet(
            DVec3::zero(),
            DVec3::new(1.0, 0.0, 0.0),
            3.0,
            0.1,
            0.25,
            4,
            1.0,
            0.05,
        );
        let mut rng = SplitMix64::new(3);
        let mut birth = 0u64;
        let mut out = Vec::new();
        // 23 substeps of 1/60 s is 0.383 s: past the first period, short of
        // the second.
        for _ in 0..23 {
            jet.emit(1.0 / 60.0, &mut rng, &mut birth, &mut out);
        }
        assert_eq!(out.len(), 4);
        // 0.767 s in total: bursts start every 0.25 s, so three so far.
        for _ in 0..23 {
            jet.emit(1.0 / 60.0, &mut rng, &mut birth, &mut out);
        }
        assert_eq!(out.len(), 12);
        assert!(out.iter().all(|p| p.kind == ParticleKind::Puff));
        assert!(out.iter().all(|p| p.velocity.x > 0.0));
    }

    #[test]
    fn rate_credit_is_clamped() {
        let mut credit = 0.0;
        let budget = spend(&mut credit, 1.0e9);
        assert_eq!(budget, MAX_EMISSIONS_PER_STEP);
        assert!(credit <= MAX_EMISSIONS_PER_STEP as f64);
        let mut negative = 0.0;
        assert_eq!(spend(&mut negative, -5.0), 0);
        let mut nan = 0.0;
        assert_eq!(spend(&mut nan, f64::NAN), 0);
    }
}
