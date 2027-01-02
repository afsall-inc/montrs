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

//! Rigid bodies: pose, velocities, mass properties and sleeping state.
//!
//! A body owns its shape and its mass properties. `position` is the world
//! position of the *body origin*; `linear_velocity` is the velocity of the
//! centre of mass. When the shape's centre of mass is not the origin (a
//! convex hull or a mesh, for instance), [`RigidBody::integrate`] keeps the
//! two consistent by moving the centre of mass and re-deriving the origin.
//!
//! Static and kinematic bodies have infinite mass: their inverse mass and
//! inverse inertia are exactly zero, so they never react to impulses.

use crate::{
    contact::geom::Aabb,
    core::{CheckpointError, CheckpointReader, CheckpointWriter},
    rigid::{error::RigidError, shape::Shape},
};
use montrs_math::{DMat3, DQuat, DVec3};

/// How a body participates in the simulation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BodyKind {
    /// Moved by forces and impulses.
    Dynamic,
    /// Never moves.
    Static,
    /// Moved by the caller; pushes dynamic bodies but is not pushed back.
    Kinematic,
}

impl BodyKind {
    fn to_bits(self) -> u32 {
        match self {
            BodyKind::Dynamic => 0,
            BodyKind::Static => 1,
            BodyKind::Kinematic => 2,
        }
    }

    fn from_bits(bits: u32) -> Option<Self> {
        match bits {
            0 => Some(BodyKind::Dynamic),
            1 => Some(BodyKind::Static),
            2 => Some(BodyKind::Kinematic),
            _ => None,
        }
    }
}

/// One rigid body.
#[derive(Clone, Debug, PartialEq)]
pub struct RigidBody {
    /// World position of the body origin.
    pub position: DVec3,
    /// World orientation of the body.
    pub rotation: DQuat,
    /// Linear velocity of the centre of mass.
    pub linear_velocity: DVec3,
    /// Angular velocity in world space.
    pub angular_velocity: DVec3,
    /// Collision shape in the body frame.
    pub shape: Shape,
    /// Participation mode.
    pub kind: BodyKind,
    /// Density used to derive the mass properties.
    pub density: f64,
    /// Total mass.
    pub mass: f64,
    /// Inverse mass; zero for static and kinematic bodies.
    pub inv_mass: f64,
    /// Inertia tensor about the centre of mass, in the body frame.
    pub local_inertia: DMat3,
    /// Inverse of [`RigidBody::local_inertia`].
    pub inv_local_inertia: DMat3,
    /// Centre of mass in the body frame.
    pub local_com: DVec3,
    /// Coulomb friction coefficient.
    pub friction: f64,
    /// Restitution coefficient in `[0, 1]`.
    pub restitution: f64,
    /// Linear damping, in reciprocal seconds.
    pub linear_damping: f64,
    /// Angular damping, in reciprocal seconds.
    pub angular_damping: f64,
    /// Multiplier applied to the world gravity for this body.
    pub gravity_scale: f64,
    /// Whether the body may fall asleep.
    pub can_sleep: bool,
    /// Whether the body is currently asleep.
    pub sleeping: bool,
    /// Time the body has been below the sleep thresholds.
    pub sleep_timer: f64,
    /// Island index assigned by the last step; `u32::MAX` when unassigned.
    pub island: u32,
    /// Whether continuous collision detection is applied to this body.
    pub ccd: bool,
}

impl RigidBody {
    /// Build a body from a shape, a participation mode and a density.
    ///
    /// Returns an error when the density is not positive or the shape has no
    /// usable mass properties.
    pub fn new(
        shape: Shape,
        kind: BodyKind,
        density: f64,
    ) -> Result<Self, RigidError> {
        if !(density.is_finite() && density > 0.0) {
            return Err(RigidError::InvalidMass { what: "density" });
        }
        let props =
            shape
                .mass_properties(density)
                .ok_or(RigidError::InvalidMass {
                    what: "shape mass properties",
                })?;
        let dynamic = kind == BodyKind::Dynamic;
        let inertia = props.inertia;
        let inv_local_inertia = if dynamic {
            inertia.try_inverse().ok_or(RigidError::InvalidMass {
                what: "singular inertia tensor",
            })?
        } else {
            DMat3::from_cols(DVec3::zero(), DVec3::zero(), DVec3::zero())
        };
        Ok(Self {
            position: DVec3::zero(),
            rotation: DQuat::identity(),
            linear_velocity: DVec3::zero(),
            angular_velocity: DVec3::zero(),
            shape,
            kind,
            density,
            mass: props.mass,
            inv_mass: if dynamic { 1.0 / props.mass } else { 0.0 },
            local_inertia: inertia,
            inv_local_inertia,
            local_com: props.center_of_mass,
            friction: 0.5,
            restitution: 0.0,
            linear_damping: 0.0,
            angular_damping: 0.0,
            gravity_scale: 1.0,
            can_sleep: true,
            sleeping: false,
            sleep_timer: 0.0,
            island: u32::MAX,
            ccd: false,
        })
    }

    /// Set the pose and return the body, for builder-style construction.
    pub fn with_pose(mut self, position: DVec3, rotation: DQuat) -> Self {
        self.position = position;
        self.rotation =
            rotation.try_normalize().unwrap_or_else(DQuat::identity);
        self
    }

    /// Set both velocities and return the body.
    pub fn with_velocity(mut self, linear: DVec3, angular: DVec3) -> Self {
        self.linear_velocity = linear;
        self.angular_velocity = angular;
        self
    }

    /// Set the friction and restitution coefficients and return the body.
    pub fn with_material(mut self, friction: f64, restitution: f64) -> Self {
        self.friction = friction;
        self.restitution = restitution;
        self
    }

    /// Rescale the mass properties so the total mass becomes `mass`.
    pub fn set_mass(&mut self, mass: f64) -> Result<(), RigidError> {
        if !(mass.is_finite() && mass > 0.0) {
            return Err(RigidError::InvalidMass { what: "mass" });
        }
        if self.mass <= 0.0 {
            return Err(RigidError::InvalidMass {
                what: "current mass",
            });
        }
        let scale = mass / self.mass;
        self.mass = mass;
        self.local_inertia = scale_matrix(&self.local_inertia, scale);
        self.inv_local_inertia =
            scale_matrix(&self.inv_local_inertia, 1.0 / scale);
        if self.kind == BodyKind::Dynamic {
            self.inv_mass = 1.0 / mass;
        }
        Ok(())
    }

    /// `true` when the body reacts to impulses.
    pub fn is_dynamic(&self) -> bool {
        self.kind == BodyKind::Dynamic
    }

    /// `true` when the body never moves on its own.
    pub fn is_static(&self) -> bool {
        self.kind == BodyKind::Static
    }

    /// World-space centre of mass.
    pub fn world_com(&self) -> DVec3 {
        self.position + self.rotation.rotate(self.local_com)
    }

    /// Rotation matrix of the body.
    pub fn rotation_matrix(&self) -> DMat3 {
        self.rotation.to_matrix3()
    }

    /// Inverse inertia tensor in world space.
    pub fn inv_world_inertia(&self) -> DMat3 {
        let r = self.rotation_matrix();
        r.mul_mat3(self.inv_local_inertia).mul_mat3(r.transpose())
    }

    /// Velocity of the world-space point `point` attached to the body.
    pub fn velocity_at(&self, point: DVec3) -> DVec3 {
        self.linear_velocity
            + self.angular_velocity.cross(point - self.world_com())
    }

    /// World-space bounds of the posed shape.
    pub fn aabb(&self) -> Aabb {
        self.shape.aabb(self.rotation, self.position)
    }

    /// Apply an impulse at a world-space point.
    pub fn apply_impulse(&mut self, point: DVec3, impulse: DVec3) {
        if self.inv_mass == 0.0 {
            return;
        }
        self.linear_velocity += impulse * self.inv_mass;
        let r = point - self.world_com();
        self.angular_velocity += self.inv_world_inertia() * r.cross(impulse);
    }

    /// Apply an angular impulse in world space.
    pub fn apply_angular_impulse(&mut self, impulse: DVec3) {
        if self.inv_mass == 0.0 {
            return;
        }
        self.angular_velocity += self.inv_world_inertia() * impulse;
    }

    /// Accumulate gravity and damping into the velocities.
    pub fn integrate_forces(&mut self, gravity: DVec3, dt: f64) {
        if !self.is_dynamic() || self.sleeping {
            return;
        }
        self.linear_velocity += gravity * (self.gravity_scale * dt);
        let linear = 1.0 / (1.0 + self.linear_damping * dt);
        let angular = 1.0 / (1.0 + self.angular_damping * dt);
        self.linear_velocity *= linear;
        self.angular_velocity *= angular;
    }

    /// Advance the pose by `dt` using the current velocities.
    ///
    /// Kinematic bodies move with their velocities too; static bodies do not
    /// move at all.
    pub fn integrate(&mut self, dt: f64) {
        if self.kind == BodyKind::Static || self.sleeping {
            return;
        }
        let com = self.world_com();
        let new_com = com + self.linear_velocity * dt;
        let w = self.angular_velocity;
        let delta = DQuat::from_xyzw(w.x, w.y, w.z, 0.0)
            .mul_quat(self.rotation)
            .try_normalize()
            .unwrap_or_else(DQuat::identity);
        let blended = DQuat::from_xyzw(
            self.rotation.x + delta.x * 0.5 * dt,
            self.rotation.y + delta.y * 0.5 * dt,
            self.rotation.z + delta.z * 0.5 * dt,
            self.rotation.w + delta.w * 0.5 * dt,
        );
        self.rotation = blended.try_normalize().unwrap_or_else(DQuat::identity);
        self.position = new_com - self.rotation.rotate(self.local_com);
    }

    /// Wake the body up.
    pub fn wake(&mut self) {
        self.sleeping = false;
        self.sleep_timer = 0.0;
    }

    /// Append the body to a checkpoint.
    pub fn write(&self, writer: &mut CheckpointWriter) {
        write_vec(writer, self.position);
        writer
            .f64(self.rotation.x)
            .f64(self.rotation.y)
            .f64(self.rotation.z)
            .f64(self.rotation.w);
        write_vec(writer, self.linear_velocity);
        write_vec(writer, self.angular_velocity);
        self.shape.write(writer);
        writer.u32(self.kind.to_bits());
        writer.f64(self.density).f64(self.mass).f64(self.inv_mass);
        write_matrix(writer, &self.local_inertia);
        write_matrix(writer, &self.inv_local_inertia);
        write_vec(writer, self.local_com);
        writer
            .f64(self.friction)
            .f64(self.restitution)
            .f64(self.linear_damping)
            .f64(self.angular_damping)
            .f64(self.gravity_scale)
            .u32(u32::from(self.can_sleep))
            .u32(u32::from(self.sleeping))
            .f64(self.sleep_timer)
            .u32(self.island)
            .u32(u32::from(self.ccd));
    }

    /// Read a body written by [`RigidBody::write`].
    pub fn read(
        reader: &mut CheckpointReader<'_>,
    ) -> Result<Self, CheckpointError> {
        let position = read_vec(reader)?;
        let rotation = DQuat::from_xyzw(
            reader.f64()?,
            reader.f64()?,
            reader.f64()?,
            reader.f64()?,
        );
        let linear_velocity = read_vec(reader)?;
        let angular_velocity = read_vec(reader)?;
        let shape = Shape::read(reader)?;
        let kind = BodyKind::from_bits(reader.u32()?)
            .ok_or(CheckpointError::Malformed("body kind"))?;
        let density = reader.f64()?;
        let mass = reader.f64()?;
        let inv_mass = reader.f64()?;
        let local_inertia = read_matrix(reader)?;
        let inv_local_inertia = read_matrix(reader)?;
        let local_com = read_vec(reader)?;
        let friction = reader.f64()?;
        let restitution = reader.f64()?;
        let linear_damping = reader.f64()?;
        let angular_damping = reader.f64()?;
        let gravity_scale = reader.f64()?;
        let can_sleep = reader.u32()? != 0;
        let sleeping = reader.u32()? != 0;
        let sleep_timer = reader.f64()?;
        let island = reader.u32()?;
        let ccd = reader.u32()? != 0;
        Ok(Self {
            position,
            rotation,
            linear_velocity,
            angular_velocity,
            shape,
            kind,
            density,
            mass,
            inv_mass,
            local_inertia,
            inv_local_inertia,
            local_com,
            friction,
            restitution,
            linear_damping,
            angular_damping,
            gravity_scale,
            can_sleep,
            sleeping,
            sleep_timer,
            island,
            ccd,
        })
    }

    /// Append the dynamic state of the body to `out`, for hashing.
    pub fn hash_into(&self, out: &mut Vec<f64>) {
        out.extend_from_slice(&[
            self.position.x,
            self.position.y,
            self.position.z,
            self.rotation.x,
            self.rotation.y,
            self.rotation.z,
            self.rotation.w,
            self.linear_velocity.x,
            self.linear_velocity.y,
            self.linear_velocity.z,
            self.angular_velocity.x,
            self.angular_velocity.y,
            self.angular_velocity.z,
            self.sleep_timer,
        ]);
        out.push(if self.sleeping { 1.0 } else { 0.0 });
        out.push(f64::from(self.island));
    }
}

fn scale_matrix(matrix: &DMat3, scale: f64) -> DMat3 {
    DMat3::from_cols(
        matrix.cols[0] * scale,
        matrix.cols[1] * scale,
        matrix.cols[2] * scale,
    )
}

fn write_vec(writer: &mut CheckpointWriter, v: DVec3) {
    writer.f64(v.x).f64(v.y).f64(v.z);
}

fn read_vec(
    reader: &mut CheckpointReader<'_>,
) -> Result<DVec3, CheckpointError> {
    Ok(DVec3::new(reader.f64()?, reader.f64()?, reader.f64()?))
}

fn write_matrix(writer: &mut CheckpointWriter, matrix: &DMat3) {
    for column in &matrix.cols {
        write_vec(writer, *column);
    }
}

fn read_matrix(
    reader: &mut CheckpointReader<'_>,
) -> Result<DMat3, CheckpointError> {
    Ok(DMat3::from_cols(
        read_vec(reader)?,
        read_vec(reader)?,
        read_vec(reader)?,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn body() -> RigidBody {
        RigidBody::new(
            Shape::box_shape(DVec3::splat(0.5)).unwrap(),
            BodyKind::Dynamic,
            1.0,
        )
        .unwrap()
    }

    #[test]
    fn mass_properties_follow_the_shape() {
        let body = body();
        assert!((body.mass - 1.0).abs() < 1e-12);
        assert!((body.inv_mass - 1.0).abs() < 1e-12);
        assert!(body.inv_local_inertia.determinant() > 0.0);
        assert!(
            RigidBody::new(Shape::sphere(1.0).unwrap(), BodyKind::Dynamic, 0.0)
                .is_err()
        );
        assert!(
            RigidBody::new(
                Shape::sphere(1.0).unwrap(),
                BodyKind::Dynamic,
                f64::NAN
            )
            .is_err()
        );
    }

    #[test]
    fn static_bodies_ignore_impulses() {
        let mut body =
            RigidBody::new(Shape::sphere(1.0).unwrap(), BodyKind::Static, 1.0)
                .unwrap();
        assert_eq!(body.inv_mass, 0.0);
        body.apply_impulse(
            DVec3::new(1.0, 0.0, 0.0),
            DVec3::new(1.0, 2.0, 3.0),
        );
        assert_eq!(body.linear_velocity, DVec3::zero());
        assert_eq!(body.angular_velocity, DVec3::zero());
        let before = body.position;
        body.linear_velocity = DVec3::new(1.0, 0.0, 0.0);
        body.integrate(1.0);
        assert_eq!(body.position, before);
    }

    #[test]
    fn impulses_change_linear_and_angular_velocity() {
        let mut body = body();
        // An off-centre impulse spins the body up.
        body.apply_impulse(
            DVec3::new(0.5, 0.0, 0.0),
            DVec3::new(0.0, 1.0, 0.0),
        );
        assert!((body.linear_velocity.y - 1.0).abs() < 1e-12);
        assert!(body.angular_velocity.length() > 0.0);
        let v = body.velocity_at(DVec3::new(0.5, 0.0, 0.0));
        assert!(v.y > 1.0);
    }

    #[test]
    fn integration_moves_the_centre_of_mass() {
        let mut body = body();
        body.linear_velocity = DVec3::new(1.0, 0.0, 0.0);
        body.integrate(0.5);
        assert!((body.position.x - 0.5).abs() < 1e-12);
        body.rotation = DQuat::from_axis_angle(DVec3::new(0.0, 1.0, 0.0), 0.3);
        let before = body.rotation;
        body.angular_velocity = DVec3::new(0.0, 1.0, 0.0);
        body.integrate(0.1);
        assert!(body.rotation.dot(before).abs() < 1.0);
        assert!((body.rotation.length() - 1.0).abs() < 1e-12);
    }

    #[test]
    fn set_mass_rescales_inertia() {
        let mut body = body();
        let before = body.local_inertia.cols[0].x;
        body.set_mass(2.0).unwrap();
        assert!((body.mass - 2.0).abs() < 1e-12);
        assert!((body.local_inertia.cols[0].x - before * 2.0).abs() < 1e-12);
        assert!(body.set_mass(0.0).is_err());
    }

    #[test]
    fn checkpoint_roundtrip_is_exact() {
        let mut body =
            body().with_pose(DVec3::new(1.0, 2.0, 3.0), DQuat::identity());
        body.linear_velocity = DVec3::new(0.1, -0.2, 0.3);
        body.sleeping = true;
        body.island = 4;
        let mut writer = CheckpointWriter::new();
        body.write(&mut writer);
        let payload = writer.finish();
        let mut reader = CheckpointReader::open(&payload).unwrap();
        let restored = RigidBody::read(&mut reader).unwrap();
        assert_eq!(restored, body);
        assert!(reader.is_empty());
    }

    #[test]
    fn hash_covers_the_dynamic_state() {
        let a = body();
        let mut b = body();
        b.linear_velocity = DVec3::new(1.0, 0.0, 0.0);
        let mut ha = Vec::new();
        let mut hb = Vec::new();
        a.hash_into(&mut ha);
        b.hash_into(&mut hb);
        assert_ne!(ha, hb);
    }
}
