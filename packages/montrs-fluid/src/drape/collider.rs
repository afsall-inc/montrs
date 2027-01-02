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

//! Analytic colliders: closed-form signed-distance solids with an optional
//! rigid motion.
//!
//! The distance is negative inside the solid and positive outside; the surface
//! is the zero level set. Every shape is a pure function of the query point,
//! so evaluating a collider never changes the simulation state.

use crate::{
    core::{CheckpointError, CheckpointReader, CheckpointWriter},
    error::{FluidError, FluidResult},
};
use montrs_math::{DMat3, DVec3};

/// A solid described by a closed-form signed distance function.
///
/// Implement this for custom solids; the built-in shapes are [`Collider`] and
/// [`Kinematic`].
pub trait AnalyticCollider {
    /// Signed distance from `p` to the surface (negative inside).
    fn signed_distance(&self, p: DVec3) -> f64;

    /// Velocity of the solid at `p`. Stationary solids return zero.
    fn surface_velocity(&self, _p: DVec3) -> DVec3 {
        DVec3::zero()
    }

    /// Outward unit normal at `p`, estimated by central differences of
    /// [`AnalyticCollider::signed_distance`].
    ///
    /// Degenerate gradients (inside a flat region, non-finite distance) return
    /// the zero vector rather than panicking.
    fn normal(&self, p: DVec3) -> DVec3 {
        let e = 1e-4_f64.max(1e-6 * p.length());
        let dx = self.signed_distance(DVec3::new(p.x + e, p.y, p.z))
            - self.signed_distance(DVec3::new(p.x - e, p.y, p.z));
        let dy = self.signed_distance(DVec3::new(p.x, p.y + e, p.z))
            - self.signed_distance(DVec3::new(p.x, p.y - e, p.z));
        let dz = self.signed_distance(DVec3::new(p.x, p.y, p.z + e))
            - self.signed_distance(DVec3::new(p.x, p.y, p.z - e));
        DVec3::new(dx, dy, dz).normalize_or_zero()
    }
}

/// The built-in collider shapes.
#[derive(Clone, Debug, PartialEq)]
pub enum Collider {
    /// Solid half-space `{ p : (p - point) . normal <= 0 }`.
    HalfSpace {
        /// A point on the boundary plane.
        point: DVec3,
        /// Outward unit normal.
        normal: DVec3,
    },
    /// Solid ball.
    Sphere {
        /// Centre.
        center: DVec3,
        /// Radius, strictly positive.
        radius: f64,
    },
    /// Solid box, axis aligned or oriented.
    Box {
        /// Centre.
        center: DVec3,
        /// Half extents along the local axes, strictly positive.
        half_extents: DVec3,
        /// World-to-local rotation.
        to_local: DMat3,
    },
}

impl Collider {
    /// Build a half-space. Errors when the normal is zero or any input is not
    /// finite.
    pub fn half_space(point: DVec3, normal: DVec3) -> FluidResult<Self> {
        if !point.is_finite() || !normal.is_finite() {
            return Err(FluidError::invalid(
                "collider",
                "half-space point and normal must be finite",
            ));
        }
        let n = normal.try_normalize().ok_or(FluidError::invalid(
            "normal",
            "half-space normal must be non-zero",
        ))?;
        Ok(Self::HalfSpace { point, normal: n })
    }

    /// Build a sphere. Errors when the radius is not finite and positive.
    pub fn sphere(center: DVec3, radius: f64) -> FluidResult<Self> {
        if !center.is_finite() || !radius.is_finite() || radius <= 0.0 {
            return Err(FluidError::invalid(
                "radius",
                "sphere centre must be finite and radius finite and positive",
            ));
        }
        Ok(Self::Sphere { center, radius })
    }

    /// Build an axis-aligned box. Errors on non-finite or non-positive half
    /// extents.
    pub fn axis_box(center: DVec3, half_extents: DVec3) -> FluidResult<Self> {
        Self::oriented_box(center, half_extents, DMat3::identity())
    }

    /// Build a box whose local axes are the columns of `rotation`.
    ///
    /// Errors when the rotation is not finite or not invertible.
    pub fn oriented_box(
        center: DVec3,
        half_extents: DVec3,
        rotation: DMat3,
    ) -> FluidResult<Self> {
        if !center.is_finite() || !half_extents.is_finite() {
            return Err(FluidError::invalid(
                "collider",
                "box inputs must be finite",
            ));
        }
        if half_extents.x <= 0.0
            || half_extents.y <= 0.0
            || half_extents.z <= 0.0
        {
            return Err(FluidError::invalid(
                "half_extents",
                "every box half extent must be strictly positive",
            ));
        }
        if rotation.try_inverse().is_none() {
            return Err(FluidError::invalid(
                "rotation",
                "box rotation must be invertible",
            ));
        }
        Ok(Self::Box {
            center,
            half_extents,
            to_local: rotation.transpose(),
        })
    }

    /// Translate the shape by `delta`.
    pub fn translate(&mut self, delta: DVec3) {
        match self {
            Self::HalfSpace { point, .. } => *point += delta,
            Self::Sphere { center, .. } => *center += delta,
            Self::Box { center, .. } => *center += delta,
        }
    }

    /// Signed distance from `p`; negative inside the solid.
    pub fn distance(&self, p: DVec3) -> f64 {
        match self {
            Self::HalfSpace { point, normal } => (p - *point).dot(*normal),
            Self::Sphere { center, radius } => (p - *center).length() - *radius,
            Self::Box {
                center,
                half_extents,
                to_local,
            } => {
                let local = *to_local * (p - *center);
                let q = DVec3::new(
                    local.x.abs() - half_extents.x,
                    local.y.abs() - half_extents.y,
                    local.z.abs() - half_extents.z,
                );
                let outside =
                    DVec3::new(q.x.max(0.0), q.y.max(0.0), q.z.max(0.0))
                        .length();
                let inside = q.x.max(q.y).max(q.z).min(0.0);
                outside + inside
            }
        }
    }

    /// Outward unit normal at `p`; the zero vector when it is undefined.
    pub fn outward_normal(&self, p: DVec3) -> DVec3 {
        match self {
            Self::HalfSpace { normal, .. } => *normal,
            Self::Sphere { center, .. } => (p - *center).normalize_or_zero(),
            Self::Box {
                center,
                half_extents,
                to_local,
            } => {
                let local = *to_local * (p - *center);
                let q = DVec3::new(
                    local.x.abs() - half_extents.x,
                    local.y.abs() - half_extents.y,
                    local.z.abs() - half_extents.z,
                );
                let deepest = q.x.max(q.y).max(q.z);
                let local_normal = if deepest <= 0.0 {
                    // Inside: leave through the nearest face.
                    if deepest == q.x {
                        DVec3::new(local.x.signum(), 0.0, 0.0)
                    } else if deepest == q.y {
                        DVec3::new(0.0, local.y.signum(), 0.0)
                    } else {
                        DVec3::new(0.0, 0.0, local.z.signum())
                    }
                } else {
                    DVec3::new(
                        q.x.max(0.0) * local.x.signum(),
                        q.y.max(0.0) * local.y.signum(),
                        q.z.max(0.0) * local.z.signum(),
                    )
                    .normalize_or_zero()
                };
                to_local.transpose() * local_normal
            }
        }
    }

    /// Append the shape to a checkpoint payload.
    pub fn write(&self, writer: &mut CheckpointWriter) {
        match self {
            Self::HalfSpace { point, normal } => {
                writer.u8(0).f64(point.x).f64(point.y).f64(point.z);
                writer.f64(normal.x).f64(normal.y).f64(normal.z);
            }
            Self::Sphere { center, radius } => {
                writer
                    .u8(1)
                    .f64(center.x)
                    .f64(center.y)
                    .f64(center.z)
                    .f64(*radius);
            }
            Self::Box {
                center,
                half_extents,
                to_local,
            } => {
                writer.u8(2).f64(center.x).f64(center.y).f64(center.z);
                writer
                    .f64(half_extents.x)
                    .f64(half_extents.y)
                    .f64(half_extents.z);
                for col in to_local.cols {
                    writer.f64(col.x).f64(col.y).f64(col.z);
                }
            }
        }
    }

    /// Decode a shape previously written by [`Collider::write`].
    pub fn read(
        reader: &mut CheckpointReader<'_>,
    ) -> Result<Self, CheckpointError> {
        let tag = reader.u8()?;
        let vec =
            |r: &mut CheckpointReader<'_>| -> Result<DVec3, CheckpointError> {
                Ok(DVec3::new(r.f64()?, r.f64()?, r.f64()?))
            };
        match tag {
            0 => {
                let point = vec(reader)?;
                let normal = vec(reader)?;
                Self::half_space(point, normal).map_err(|_| {
                    CheckpointError::Malformed(
                        "half-space collider is degenerate",
                    )
                })
            }
            1 => {
                let center = vec(reader)?;
                let radius = reader.f64()?;
                Self::sphere(center, radius).map_err(|_| {
                    CheckpointError::Malformed("sphere collider is degenerate")
                })
            }
            2 => {
                let center = vec(reader)?;
                let half_extents = vec(reader)?;
                let c0 = vec(reader)?;
                let c1 = vec(reader)?;
                let c2 = vec(reader)?;
                Self::oriented_box(
                    center,
                    half_extents,
                    DMat3::from_cols(c0, c1, c2),
                )
                .map_err(|_| {
                    CheckpointError::Malformed("box collider is degenerate")
                })
            }
            _ => Err(CheckpointError::Malformed("unknown collider tag")),
        }
    }
}

impl AnalyticCollider for Collider {
    fn signed_distance(&self, p: DVec3) -> f64 {
        self.distance(p)
    }

    fn normal(&self, p: DVec3) -> DVec3 {
        self.outward_normal(p)
    }
}

/// A collider with a rigid motion attached: the solid boundary of a moving
/// body, as seen by the fluid.
#[derive(Clone, Debug, PartialEq)]
pub struct Kinematic {
    /// The shape, positioned in world space.
    pub shape: Collider,
    /// Linear velocity of the pivot.
    pub linear_velocity: DVec3,
    /// Angular velocity about the pivot.
    pub angular_velocity: DVec3,
    /// Point the angular velocity rotates about.
    pub pivot: DVec3,
}

impl Kinematic {
    /// A stationary collider whose pivot is the shape's reference point.
    pub fn stationary(shape: Collider) -> Self {
        let pivot = match &shape {
            Collider::HalfSpace { point, .. } => *point,
            Collider::Sphere { center, .. } => *center,
            Collider::Box { center, .. } => *center,
        };
        Self {
            shape,
            linear_velocity: DVec3::zero(),
            angular_velocity: DVec3::zero(),
            pivot,
        }
    }

    /// Velocity of the solid at `p` (linear plus rotational).
    pub fn velocity_at(&self, p: DVec3) -> DVec3 {
        self.linear_velocity + self.angular_velocity.cross(p - self.pivot)
    }

    /// Move the shape and its pivot by `delta`.
    pub fn translate(&mut self, delta: DVec3) {
        self.shape.translate(delta);
        self.pivot += delta;
    }

    /// Append to a checkpoint payload.
    pub fn write(&self, writer: &mut CheckpointWriter) {
        self.shape.write(writer);
        writer
            .f64(self.linear_velocity.x)
            .f64(self.linear_velocity.y)
            .f64(self.linear_velocity.z);
        writer
            .f64(self.angular_velocity.x)
            .f64(self.angular_velocity.y)
            .f64(self.angular_velocity.z);
        writer.f64(self.pivot.x).f64(self.pivot.y).f64(self.pivot.z);
    }

    /// Decode a collider previously written by [`Kinematic::write`].
    pub fn read(
        reader: &mut CheckpointReader<'_>,
    ) -> Result<Self, CheckpointError> {
        let shape = Collider::read(reader)?;
        let vec =
            |r: &mut CheckpointReader<'_>| -> Result<DVec3, CheckpointError> {
                Ok(DVec3::new(r.f64()?, r.f64()?, r.f64()?))
            };
        let linear_velocity = vec(reader)?;
        let angular_velocity = vec(reader)?;
        let pivot = vec(reader)?;
        Ok(Self {
            shape,
            linear_velocity,
            angular_velocity,
            pivot,
        })
    }
}

impl AnalyticCollider for Kinematic {
    fn signed_distance(&self, p: DVec3) -> f64 {
        self.shape.distance(p)
    }

    fn surface_velocity(&self, p: DVec3) -> DVec3 {
        self.velocity_at(p)
    }

    fn normal(&self, p: DVec3) -> DVec3 {
        self.shape.outward_normal(p)
    }
}

/// Index of the collider with the smallest signed distance at `p`, together
/// with that distance. Returns `None` for an empty collider list or when
/// every distance is non-finite.
pub fn nearest_collider(
    colliders: &[Kinematic],
    p: DVec3,
) -> Option<(usize, f64)> {
    let mut best: Option<(usize, f64)> = None;
    for (index, collider) in colliders.iter().enumerate() {
        let d = collider.shape.distance(p);
        if !d.is_finite() {
            continue;
        }
        match best {
            Some((_, current)) if current <= d => {}
            _ => best = Some((index, d)),
        }
    }
    best
}

/// Smallest signed distance over `colliders`; `f64::INFINITY` when the list is
/// empty.
pub fn combined_signed_distance(colliders: &[Kinematic], p: DVec3) -> f64 {
    match nearest_collider(colliders, p) {
        Some((_, d)) => d,
        None => f64::INFINITY,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn construction_rejects_degenerate_input() {
        assert!(Collider::half_space(DVec3::zero(), DVec3::zero()).is_err());
        assert!(
            Collider::half_space(DVec3::zero(), DVec3::new(f64::NAN, 0.0, 0.0))
                .is_err()
        );
        assert!(Collider::sphere(DVec3::zero(), 0.0).is_err());
        assert!(Collider::sphere(DVec3::zero(), -1.0).is_err());
        assert!(
            Collider::axis_box(DVec3::zero(), DVec3::new(1.0, 0.0, 1.0))
                .is_err()
        );
        let singular = DMat3::from_cols(
            DVec3::new(1.0, 0.0, 0.0),
            DVec3::zero(),
            DVec3::new(0.0, 0.0, 1.0),
        );
        assert!(
            Collider::oriented_box(DVec3::zero(), DVec3::splat(1.0), singular)
                .is_err()
        );
    }

    #[test]
    fn signed_distances_are_correct() {
        let half =
            Collider::half_space(DVec3::zero(), DVec3::new(0.0, 2.0, 0.0))
                .unwrap();
        assert!((half.distance(DVec3::new(0.0, 3.0, 0.0)) - 3.0).abs() < 1e-12);
        assert!(half.distance(DVec3::new(0.0, -1.0, 0.0)) < 0.0);

        let sphere = Collider::sphere(DVec3::new(1.0, 1.0, 1.0), 2.0).unwrap();
        assert!(
            (sphere.distance(DVec3::new(1.0, 1.0, 4.0)) - 1.0).abs() < 1e-12
        );
        assert!(sphere.distance(DVec3::new(1.0, 1.0, 1.0)) < 0.0);

        let cube =
            Collider::axis_box(DVec3::zero(), DVec3::splat(1.0)).unwrap();
        assert!((cube.distance(DVec3::new(2.0, 0.0, 0.0)) - 1.0).abs() < 1e-12);
        assert!((cube.distance(DVec3::new(0.0, 0.0, 0.0)) + 1.0).abs() < 1e-12);
        assert!(
            (cube.distance(DVec3::new(2.0, 2.0, 2.0)) - 3.0f64.sqrt()).abs()
                < 1e-12
        );
    }

    #[test]
    fn normals_point_outwards() {
        let sphere = Collider::sphere(DVec3::zero(), 1.0).unwrap();
        let n = sphere.outward_normal(DVec3::new(0.0, 0.0, 2.0));
        assert!((n.z - 1.0).abs() < 1e-12);

        let cube =
            Collider::axis_box(DVec3::zero(), DVec3::splat(1.0)).unwrap();
        assert_eq!(
            cube.outward_normal(DVec3::new(3.0, 0.0, 0.0)),
            DVec3::new(1.0, 0.0, 0.0)
        );
        assert_eq!(
            cube.outward_normal(DVec3::new(0.5, 0.0, 0.0)),
            DVec3::new(1.0, 0.0, 0.0)
        );
    }

    #[test]
    fn numeric_normal_matches_analytic_one() {
        let cube =
            Collider::axis_box(DVec3::zero(), DVec3::splat(1.0)).unwrap();
        let p = DVec3::new(2.0, 0.4, -0.3);
        let numeric = AnalyticCollider::normal(&cube, p);
        let analytic = cube.outward_normal(p);
        assert!((numeric.x - analytic.x).abs() < 1e-6);
        assert!((numeric.y - analytic.y).abs() < 1e-6);
    }

    #[test]
    fn oriented_box_matches_rotated_query() {
        let angle = std::f64::consts::FRAC_PI_2;
        let rotation = DMat3::from_cols(
            DVec3::new(angle.cos(), angle.sin(), 0.0),
            DVec3::new(-angle.sin(), angle.cos(), 0.0),
            DVec3::new(0.0, 0.0, 1.0),
        );
        let oriented = Collider::oriented_box(
            DVec3::zero(),
            DVec3::new(2.0, 1.0, 1.0),
            rotation,
        )
        .unwrap();
        // The long axis now points along +y.
        assert!(
            (oriented.distance(DVec3::new(0.0, 3.0, 0.0)) - 1.0).abs() < 1e-12
        );
    }

    #[test]
    fn kinematic_velocity_includes_rotation() {
        let shape = Collider::sphere(DVec3::zero(), 1.0).unwrap();
        let mut body = Kinematic::stationary(shape);
        body.linear_velocity = DVec3::new(1.0, 0.0, 0.0);
        body.angular_velocity = DVec3::new(0.0, 0.0, 1.0);
        let v = body.velocity_at(DVec3::new(1.0, 0.0, 0.0));
        assert!((v.x - 1.0).abs() < 1e-12);
        assert!((v.y - 1.0).abs() < 1e-12);
        let cancelled = body.velocity_at(DVec3::new(0.0, 1.0, 0.0));
        assert!(cancelled.length() < 1e-12);
        body.translate(DVec3::new(0.0, 0.0, 5.0));
        assert!(
            (body.shape.distance(DVec3::new(0.0, 0.0, 5.0)) + 1.0).abs()
                < 1e-12
        );
    }

    #[test]
    fn nearest_collider_picks_the_closest() {
        let colliders = vec![
            Kinematic::stationary(
                Collider::sphere(DVec3::new(10.0, 0.0, 0.0), 1.0).unwrap(),
            ),
            Kinematic::stationary(
                Collider::sphere(DVec3::zero(), 1.0).unwrap(),
            ),
        ];
        let (index, distance) =
            nearest_collider(&colliders, DVec3::new(0.0, 2.0, 0.0)).unwrap();
        assert_eq!(index, 1);
        assert!((distance - 1.0).abs() < 1e-12);
        assert!(nearest_collider(&[], DVec3::zero()).is_none());
        assert_eq!(combined_signed_distance(&[], DVec3::zero()), f64::INFINITY);
    }

    #[test]
    fn checkpoint_roundtrip() {
        let colliders = vec![
            Kinematic::stationary(
                Collider::half_space(DVec3::zero(), DVec3::new(0.0, 1.0, 0.0))
                    .unwrap(),
            ),
            Kinematic::stationary(
                Collider::sphere(DVec3::new(1.0, 2.0, 3.0), 0.5).unwrap(),
            ),
            Kinematic::stationary(
                Collider::axis_box(
                    DVec3::new(1.0, 0.0, 0.0),
                    DVec3::splat(2.0),
                )
                .unwrap(),
            ),
        ];
        let mut writer = CheckpointWriter::new();
        for collider in &colliders {
            collider.write(&mut writer);
        }
        let payload = writer.finish();
        let mut reader = CheckpointReader::open(&payload).unwrap();
        for collider in &colliders {
            let decoded = Kinematic::read(&mut reader).unwrap();
            assert_eq!(&decoded, collider);
        }
        reader.finish().unwrap();
    }

    #[test]
    fn unknown_tag_is_rejected() {
        let mut writer = CheckpointWriter::new();
        writer.u8(9);
        let payload = writer.finish();
        let mut reader = CheckpointReader::open(&payload).unwrap();
        assert!(Collider::read(&mut reader).is_err());
    }
}
