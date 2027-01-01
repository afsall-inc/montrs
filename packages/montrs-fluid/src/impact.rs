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

//! Two-way solid/fluid coupling.
//!
//! An [`ImpactWorld`] owns a [`LiquidWorld`] and a set of rigid
//! [`ImpactBody`] values. Each substep:
//!
//! 1. the body poses and velocities are published to the liquid as
//!    [`Kinematic`] colliders, so the cut-cell apertures and the particle
//!    contact pass see the moving solids;
//! 2. [`ImpactWorld::couple`] exchanges impulses between every particle that
//!    overlaps a body and that body — the particle gains momentum, the body
//!    loses it, linear and angular;
//! 3. the liquid advances one substep;
//! 4. the bodies integrate their motion.
//!
//! Contacts are resolved sequentially in index order (particle-major), which
//! makes the result deterministic; the trade is that the solver is a
//! Gauss–Seidel pass rather than a fully coupled implicit solve.

use crate::{
    core::{
        CheckpointError, CheckpointReader, CheckpointWriter, Receipt, Solver,
        StepConfig, hash_combine, hash_f64s, hash_u64s,
    },
    drape::{Collider, Kinematic},
    error::{FluidError, FluidResult},
    liquid::LiquidWorld,
};
use montrs_math::{DMat3, DVec3};

/// A rigid body driven by fluid contact.
#[derive(Clone, Debug, PartialEq)]
pub struct ImpactBody {
    shape: Collider,
    pivot: DVec3,
    velocity: DVec3,
    angular_velocity: DVec3,
    mass: f64,
    inertia: f64,
    gravity: DVec3,
    rotation: DMat3,
}

impl ImpactBody {
    /// Build a body from a shape, a mass and a scalar moment of inertia.
    ///
    /// Errors when the mass or inertia is not finite and positive, or when
    /// the shape is degenerate.
    pub fn new(shape: Collider, mass: f64, inertia: f64) -> FluidResult<Self> {
        if !mass.is_finite() || mass <= 0.0 {
            return Err(FluidError::invalid(
                "mass",
                "body mass must be finite and positive",
            ));
        }
        if !inertia.is_finite() || inertia <= 0.0 {
            return Err(FluidError::invalid(
                "inertia",
                "body inertia must be finite and positive",
            ));
        }
        let pivot = match &shape {
            Collider::HalfSpace { point, .. } => *point,
            Collider::Sphere { center, .. } => *center,
            Collider::Box { center, .. } => *center,
        };
        Ok(Self {
            shape,
            pivot,
            velocity: DVec3::zero(),
            angular_velocity: DVec3::zero(),
            mass,
            inertia,
            gravity: DVec3::zero(),
            rotation: DMat3::identity(),
        })
    }

    /// Set the body gravity and return the body.
    pub fn with_gravity(mut self, gravity: DVec3) -> Self {
        self.gravity = gravity;
        self
    }

    /// Set the linear velocity.
    pub fn set_velocity(&mut self, velocity: DVec3) {
        self.velocity = velocity;
    }

    /// Set the angular velocity about the pivot.
    pub fn set_angular_velocity(&mut self, angular_velocity: DVec3) {
        self.angular_velocity = angular_velocity;
    }

    /// The current shape, in world space.
    pub fn shape(&self) -> &Collider {
        &self.shape
    }

    /// The pivot the angular motion rotates about.
    pub fn pivot(&self) -> DVec3 {
        self.pivot
    }

    /// Linear velocity.
    pub fn velocity(&self) -> DVec3 {
        self.velocity
    }

    /// Angular velocity.
    pub fn angular_velocity(&self) -> DVec3 {
        self.angular_velocity
    }

    /// Body mass.
    pub fn mass(&self) -> f64 {
        self.mass
    }

    /// Scalar moment of inertia.
    pub fn inertia(&self) -> f64 {
        self.inertia
    }

    /// The collider as the liquid sees it, pose and velocity included.
    pub fn kinematic(&self) -> Kinematic {
        Kinematic {
            shape: self.shape.clone(),
            linear_velocity: self.velocity,
            angular_velocity: self.angular_velocity,
            pivot: self.pivot,
        }
    }

    /// Velocity of the body at `p`.
    pub fn velocity_at(&self, p: DVec3) -> DVec3 {
        self.velocity + self.angular_velocity.cross(p - self.pivot)
    }

    /// Remove momentum `impulse` from the body at `point`.
    pub fn apply_impulse(&mut self, point: DVec3, impulse: DVec3) {
        self.velocity -= impulse / self.mass;
        self.angular_velocity -=
            (point - self.pivot).cross(impulse) / self.inertia;
    }

    /// Advance the body by `dt`: gravity, translation and rotation.
    pub fn integrate(&mut self, dt: f64) {
        if !dt.is_finite() {
            return;
        }
        self.velocity += self.gravity * dt;
        let delta = self.velocity * dt;
        self.pivot += delta;
        self.shape.translate(delta);

        let rotation_vector = self.angular_velocity * dt;
        let angle = rotation_vector.length();
        if !angle.is_finite() || angle <= 0.0 {
            return;
        }
        let axis = rotation_vector / angle;
        let step_rotation = rodrigues(axis, angle);
        self.rotation = orthonormalize(self.rotation.mul_mat3(step_rotation));
        apply_rotation(&mut self.shape, self.rotation);
    }

    /// Bit-exact hash of the body state.
    pub fn state_hash(&self) -> u64 {
        let mut scalars = Vec::with_capacity(18);
        scalars.extend_from_slice(&[
            self.pivot.x,
            self.pivot.y,
            self.pivot.z,
            self.velocity.x,
            self.velocity.y,
            self.velocity.z,
            self.angular_velocity.x,
            self.angular_velocity.y,
            self.angular_velocity.z,
            self.mass,
            self.inertia,
        ]);
        for column in self.rotation.cols {
            scalars.extend_from_slice(&[column.x, column.y, column.z]);
        }
        hash_f64s(&scalars)
    }
}

/// Rotation of `angle` radians about the unit vector `axis`.
fn rodrigues(axis: DVec3, angle: f64) -> DMat3 {
    let (s, c) = (angle.sin(), angle.cos());
    let t = 1.0 - c;
    DMat3::from_cols(
        DVec3::new(
            c + axis.x * axis.x * t,
            axis.x * axis.y * t + axis.z * s,
            axis.x * axis.z * t - axis.y * s,
        ),
        DVec3::new(
            axis.y * axis.x * t - axis.z * s,
            c + axis.y * axis.y * t,
            axis.y * axis.z * t + axis.x * s,
        ),
        DVec3::new(
            axis.z * axis.x * t + axis.y * s,
            axis.z * axis.y * t - axis.x * s,
            c + axis.z * axis.z * t,
        ),
    )
}

/// Re-orthonormalise the columns of `m`; returns the identity when the matrix
/// has collapsed.
fn orthonormalize(m: DMat3) -> DMat3 {
    let Some(c0) = m.cols[0].try_normalize() else {
        return DMat3::identity();
    };
    let c1 = m.cols[1] - c0 * m.cols[1].dot(c0);
    let Some(c1) = c1.try_normalize() else {
        return DMat3::identity();
    };
    let c2 = c0.cross(c1);
    DMat3::from_cols(c0, c1, c2)
}

fn apply_rotation(shape: &mut Collider, rotation: DMat3) {
    match shape {
        Collider::HalfSpace { normal, .. } => {
            if let Some(n) = (rotation * *normal).try_normalize() {
                *normal = n;
            }
        }
        Collider::Sphere { .. } => {}
        Collider::Box { to_local, .. } => *to_local = rotation.transpose(),
    }
}

/// Result of one [`ImpactWorld::couple`] call.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ImpactStats {
    /// Number of contacts that exchanged momentum.
    pub contacts: usize,
    /// Largest single impulse.
    pub max_impulse: f64,
    /// Sum of the impulse magnitudes.
    pub total_impulse: f64,
}

/// A liquid simulation coupled to rigid bodies.
#[derive(Clone, Debug)]
pub struct ImpactWorld {
    liquid: LiquidWorld,
    bodies: Vec<ImpactBody>,
    step: u64,
}

impl ImpactWorld {
    /// Couple `liquid` to `bodies`.
    pub fn new(liquid: LiquidWorld, bodies: Vec<ImpactBody>) -> Self {
        Self {
            liquid,
            bodies,
            step: 0,
        }
    }

    /// The liquid simulation.
    pub fn liquid(&self) -> &LiquidWorld {
        &self.liquid
    }

    /// Mutable access to the liquid simulation.
    pub fn liquid_mut(&mut self) -> &mut LiquidWorld {
        &mut self.liquid
    }

    /// The coupled bodies.
    pub fn bodies(&self) -> &[ImpactBody] {
        &self.bodies
    }

    /// Mutable access to the coupled bodies.
    pub fn bodies_mut(&mut self) -> &mut Vec<ImpactBody> {
        &mut self.bodies
    }

    /// Publish the current body poses to the liquid as colliders.
    pub fn sync_colliders(&mut self) {
        let colliders = self.bodies.iter().map(ImpactBody::kinematic).collect();
        self.liquid.set_colliders(colliders);
    }

    /// Exchange momentum between overlapping particles and bodies.
    ///
    /// A particle that overlaps a body and is approaching it receives an
    /// impulse along the contact normal; the same impulse is removed from the
    /// body. The effective mass includes the rotational term, so a spinning
    /// body responds correctly to off-centre hits.
    pub fn couple(&mut self) -> ImpactStats {
        let params = self.liquid.params();
        let radius = params.particle_radius;
        let particle_mass = params.particle_mass;
        let restitution = params.restitution;
        let positions = self.liquid.positions().to_vec();
        let mut stats = ImpactStats::default();

        for (index, position) in positions.iter().enumerate() {
            if !position.is_finite() {
                continue;
            }
            for body in self.bodies.iter_mut() {
                let distance = body.shape.distance(*position);
                if distance >= radius {
                    continue;
                }
                let normal = body.shape.outward_normal(*position);
                if normal.length_squared() <= 0.0 {
                    continue;
                }
                let relative = self.liquid.velocities()[index]
                    - body.velocity_at(*position);
                let vn = relative.dot(normal);
                if !vn.is_finite() || vn >= 0.0 {
                    continue;
                }
                let arm = (*position - body.pivot).cross(normal);
                let inv_mass = 1.0 / particle_mass
                    + 1.0 / body.mass
                    + arm.length_squared() / body.inertia;
                let magnitude = -(1.0 + restitution) * vn / inv_mass;
                if !magnitude.is_finite() || magnitude <= 0.0 {
                    continue;
                }
                let impulse = normal * magnitude;
                self.liquid.velocities_mut()[index] += impulse / particle_mass;
                body.apply_impulse(*position, impulse);
                stats.contacts += 1;
                stats.max_impulse = stats.max_impulse.max(magnitude);
                stats.total_impulse += magnitude;
            }
        }
        stats
    }
}

impl Solver for ImpactWorld {
    fn step(&mut self, config: &StepConfig) -> FluidResult<Receipt> {
        let sub_dt = config.checked_substep_dt()?;
        let mut max_residual: f64 = 0.0;
        let mut iterations = 0u32;
        let mut converged = true;
        for _ in 0..config.substeps {
            self.sync_colliders();
            self.couple();
            let sub_config = StepConfig {
                dt: sub_dt,
                substeps: 1,
                solver_iterations: config.solver_iterations,
                seed: config.seed,
            };
            let receipt = self.liquid.step(&sub_config)?;
            max_residual = max_residual.max(receipt.max_residual);
            iterations = iterations.saturating_add(receipt.iterations);
            converged = converged && receipt.converged;
            for body in self.bodies.iter_mut() {
                body.integrate(sub_dt);
            }
        }
        self.step += 1;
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
        let liquid = self.liquid.checkpoint();
        let mut writer = CheckpointWriter::new();
        writer.usize(liquid.len()).bytes(&liquid).u64(self.step);
        writer.usize(self.bodies.len());
        for body in &self.bodies {
            body.shape.write(&mut writer);
            writer
                .f64(body.pivot.x)
                .f64(body.pivot.y)
                .f64(body.pivot.z)
                .f64(body.velocity.x)
                .f64(body.velocity.y)
                .f64(body.velocity.z)
                .f64(body.angular_velocity.x)
                .f64(body.angular_velocity.y)
                .f64(body.angular_velocity.z)
                .f64(body.mass)
                .f64(body.inertia)
                .f64(body.gravity.x)
                .f64(body.gravity.y)
                .f64(body.gravity.z);
            for column in body.rotation.cols {
                writer.f64(column.x).f64(column.y).f64(column.z);
            }
        }
        writer.finish()
    }

    fn restore(&mut self, bytes: &[u8]) -> Result<(), CheckpointError> {
        let mut reader = CheckpointReader::open(bytes)?;
        let liquid_len = reader.usize()?;
        let liquid_bytes = reader.take(liquid_len)?.to_vec();
        self.liquid.restore(&liquid_bytes)?;
        let step = reader.u64()?;
        let count = reader.usize()?;
        let mut bodies = Vec::with_capacity(count.min(1024));
        for _ in 0..count {
            let shape = Collider::read(&mut reader)?;
            let pivot = DVec3::new(reader.f64()?, reader.f64()?, reader.f64()?);
            let velocity =
                DVec3::new(reader.f64()?, reader.f64()?, reader.f64()?);
            let angular_velocity =
                DVec3::new(reader.f64()?, reader.f64()?, reader.f64()?);
            let mass = reader.f64()?;
            let inertia = reader.f64()?;
            let gravity =
                DVec3::new(reader.f64()?, reader.f64()?, reader.f64()?);
            let mut body =
                ImpactBody::new(shape, mass, inertia).map_err(|_| {
                    CheckpointError::Malformed("impact body is degenerate")
                })?;
            body.pivot = pivot;
            body.velocity = velocity;
            body.angular_velocity = angular_velocity;
            body.gravity = gravity;
            let c0 = DVec3::new(reader.f64()?, reader.f64()?, reader.f64()?);
            let c1 = DVec3::new(reader.f64()?, reader.f64()?, reader.f64()?);
            let c2 = DVec3::new(reader.f64()?, reader.f64()?, reader.f64()?);
            body.rotation = DMat3::from_cols(c0, c1, c2);
            bodies.push(body);
        }
        reader.finish()?;
        self.bodies = bodies;
        self.step = step;
        Ok(())
    }

    fn state_hash(&self) -> u64 {
        let mut hash = self.liquid.state_hash();
        for body in &self.bodies {
            hash = hash_combine(hash, body.state_hash());
        }
        hash_combine(hash, hash_u64s(&[self.step, self.bodies.len() as u64]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::liquid::LiquidParams;

    fn world() -> ImpactWorld {
        let liquid = LiquidWorld::new(
            8,
            8,
            8,
            1.0,
            DVec3::zero(),
            LiquidParams::default(),
        )
        .unwrap();
        ImpactWorld::new(liquid, Vec::new())
    }

    #[test]
    fn body_construction_is_validated() {
        let shape = Collider::sphere(DVec3::zero(), 1.0).unwrap();
        assert!(ImpactBody::new(shape.clone(), 0.0, 1.0).is_err());
        assert!(ImpactBody::new(shape.clone(), 1.0, -1.0).is_err());
        assert!(ImpactBody::new(shape, 1.0, 1.0).is_ok());
    }

    #[test]
    fn impulses_move_a_free_body() {
        let mut body = ImpactBody::new(
            Collider::sphere(DVec3::zero(), 1.0).unwrap(),
            2.0,
            1.0,
        )
        .unwrap();
        body.apply_impulse(
            DVec3::new(1.0, 0.0, 0.0),
            DVec3::new(0.0, 2.0, 0.0),
        );
        assert!((body.velocity().y + 1.0).abs() < 1e-12);
        assert!(body.angular_velocity().length() > 0.0);
    }

    #[test]
    fn body_integration_translates_and_rotates() {
        let shape =
            Collider::axis_box(DVec3::zero(), DVec3::splat(1.0)).unwrap();
        let mut body = ImpactBody::new(shape, 1.0, 1.0).unwrap();
        body.set_velocity(DVec3::new(1.0, 0.0, 0.0));
        body.set_angular_velocity(DVec3::new(0.0, 0.0, 1.0));
        body.integrate(0.5);
        assert!((body.pivot().x - 0.5).abs() < 1e-12);
        // The box rotated about its pivot, so a corner that was inside the
        // unrotated box is now outside the rotated one.
        let query = body.pivot() + DVec3::new(0.9, 0.9, 0.0);
        let rotated = body.shape().distance(query);
        assert!(rotated > 0.0);
    }

    #[test]
    fn coupling_transfers_momentum_both_ways() {
        let mut world = world();
        world.liquid_mut().set_colliders(Vec::new());
        let body = ImpactBody::new(
            Collider::sphere(DVec3::new(4.0, 4.0, 4.0), 1.0).unwrap(),
            1.0,
            1.0,
        )
        .unwrap();
        world.bodies_mut().push(body);
        world
            .liquid_mut()
            .add_particle(DVec3::new(4.0, 5.1, 4.0), DVec3::new(0.0, -3.0, 0.0))
            .unwrap();
        let stats = world.couple();
        assert_eq!(stats.contacts, 1);
        assert!(stats.max_impulse > 0.0);
        // The particle bounced upwards and the body was pushed downwards.
        assert!(world.liquid().velocities()[0].y > -3.0);
        assert!(world.bodies()[0].velocity().y < 0.0);
    }

    #[test]
    fn step_is_deterministic_and_checkpoints() {
        let build = || {
            let mut w = world();
            let body = ImpactBody::new(
                Collider::sphere(DVec3::new(4.0, 2.0, 4.0), 1.0).unwrap(),
                2.0,
                1.0,
            )
            .unwrap()
            .with_gravity(DVec3::new(0.0, -9.81, 0.0));
            w.bodies_mut().push(body);
            w.liquid_mut()
                .add_block(
                    DVec3::new(3.0, 4.0, 3.0),
                    DVec3::new(5.0, 6.0, 5.0),
                    0.5,
                )
                .unwrap();
            w
        };
        let config = StepConfig {
            dt: 1.0 / 60.0,
            substeps: 2,
            solver_iterations: 10,
            ..StepConfig::default()
        };
        let mut a = build();
        let mut b = build();
        let ra = a.step(&config).unwrap();
        let rb = b.step(&config).unwrap();
        assert_eq!(ra.state_hash, rb.state_hash);
        assert_eq!(a.state_hash(), b.state_hash());

        let payload = a.checkpoint();
        let mut restored = build();
        restored.restore(&payload).unwrap();
        assert_eq!(restored.state_hash(), a.state_hash());

        let mut broken = payload.clone();
        let last = broken.len() - 1;
        broken[last] ^= 0xFF;
        assert!(build().restore(&broken).is_err());
    }

    #[test]
    fn a_resting_liquid_does_not_push_a_static_body() {
        let mut world = world();
        world.bodies_mut().push(
            ImpactBody::new(
                Collider::sphere(DVec3::new(4.0, 4.0, 4.0), 1.0).unwrap(),
                1.0,
                1.0,
            )
            .unwrap(),
        );
        world
            .liquid_mut()
            .add_particle(DVec3::new(4.0, 4.9, 4.0), DVec3::zero())
            .unwrap();
        let stats = world.couple();
        assert_eq!(stats.contacts, 0);
        assert_eq!(world.bodies()[0].velocity(), DVec3::zero());
    }

    #[test]
    fn empty_world_steps() {
        let mut world = world();
        let receipt = world.step(&StepConfig::default()).unwrap();
        assert_eq!(receipt.step, 1);
    }
}
