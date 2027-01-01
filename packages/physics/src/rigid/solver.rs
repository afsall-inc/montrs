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

//! Constraint solver: projected Gauss-Seidel over contact and joint rows.
//!
//! The solver works at the velocity level. Every constraint is expressed as a
//! row that constrains one scalar of the relative velocity between two bodies
//! along a direction:
//!
//! ```text
//! (v_b(point_b) - v_a(point_a)) . direction == bias
//! ```
//!
//! Rows carry accumulated impulses and impulse bounds, so contacts (`lambda
//! >= 0`) and joints (bounded or free) share the same iteration loop. Contacts
//! > add two friction rows per point whose bounds follow the current normal
//! > impulse, which is the usual Coulomb pyramid approximation.
//!
//! # Approximations
//!
//! - Friction is a two-tangent pyramid, not a cone.
//! - Penetration is resolved with a Baumgarte velocity bias plus a slop, not
//!   with a separate position solve (no split impulse).
//! - Sleeping bodies are treated as immovable for the duration of a step.

use crate::{contact::Manifold, rigid::body::RigidBody};
use montrs_math::{DMat3, DVec3};

/// Tuning parameters of the constraint solver.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SolverParams {
    /// Fraction of the penetration above `slop` removed per step.
    pub baumgarte: f64,
    /// Penetration left untouched so resting contacts stay stable.
    pub slop: f64,
    /// Largest separating velocity the positional bias may request.
    pub max_bias_velocity: f64,
    /// Approach speed below which restitution is ignored.
    pub restitution_threshold: f64,
    /// Whether accumulated impulses from the previous step are reused.
    pub warm_starting: bool,
    /// Whether friction rows are solved.
    pub friction: bool,
    /// Whether restitution is applied.
    pub restitution: bool,
    /// Residual below which a step counts as converged.
    pub tolerance: f64,
}

impl Default for SolverParams {
    fn default() -> Self {
        Self {
            baumgarte: 0.2,
            slop: 0.005,
            max_bias_velocity: 5.0,
            restitution_threshold: 1.0,
            warm_starting: true,
            friction: true,
            restitution: true,
            tolerance: 1e-3,
        }
    }
}

impl SolverParams {
    /// `true` when every field is finite and non-negative.
    pub fn is_valid(&self) -> bool {
        self.baumgarte.is_finite()
            && self.slop.is_finite()
            && self.max_bias_velocity.is_finite()
            && self.restitution_threshold.is_finite()
            && self.tolerance.is_finite()
            && self.baumgarte >= 0.0
            && self.slop >= 0.0
            && self.max_bias_velocity >= 0.0
            && self.restitution_threshold >= 0.0
            && self.tolerance >= 0.0
    }
}

/// Per-body quantities cached for one solve.
///
/// Sleeping, static and kinematic bodies report a zero inverse mass, so the
/// solver never moves them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SolverBody {
    /// Inverse mass; zero for immovable bodies.
    pub inv_mass: f64,
    /// Inverse inertia tensor in world space.
    pub inv_inertia: DMat3,
    /// Centre of mass in world space.
    pub com: DVec3,
}

impl SolverBody {
    /// Cache the solver view of `body`.
    pub fn from_body(body: &RigidBody) -> Self {
        if body.sleeping || !body.is_dynamic() {
            return Self {
                inv_mass: 0.0,
                inv_inertia: DMat3::from_cols(
                    DVec3::zero(),
                    DVec3::zero(),
                    DVec3::zero(),
                ),
                com: body.world_com(),
            };
        }
        Self {
            inv_mass: body.inv_mass,
            inv_inertia: body.inv_world_inertia(),
            com: body.world_com(),
        }
    }

    /// `true` when the body cannot be moved by the solver.
    pub fn is_immutable(&self) -> bool {
        self.inv_mass == 0.0
    }
}

/// Cache every body for a solve.
pub fn build_solver_bodies(bodies: &[RigidBody]) -> Vec<SolverBody> {
    bodies.iter().map(SolverBody::from_body).collect()
}

/// Effective mass of a linear row along `dir`.
pub fn linear_effective_mass(
    a: &SolverBody,
    b: &SolverBody,
    ra: DVec3,
    rb: DVec3,
    dir: DVec3,
) -> f64 {
    let ra_cross = ra.cross(dir);
    let rb_cross = rb.cross(dir);
    let denom = a.inv_mass
        + b.inv_mass
        + ra_cross.dot(a.inv_inertia * ra_cross)
        + rb_cross.dot(b.inv_inertia * rb_cross);
    if denom > 0.0 && denom.is_finite() {
        1.0 / denom
    } else {
        0.0
    }
}

/// Effective mass of an angular row along `dir`.
pub fn angular_effective_mass(
    a: &SolverBody,
    b: &SolverBody,
    dir: DVec3,
) -> f64 {
    let denom = dir.dot(a.inv_inertia * dir) + dir.dot(b.inv_inertia * dir);
    if denom > 0.0 && denom.is_finite() {
        1.0 / denom
    } else {
        0.0
    }
}

/// One scalar constraint row.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Row {
    /// Index of the first body.
    pub body_a: usize,
    /// Index of the second body.
    pub body_b: usize,
    /// Lever arm of body A, relative to its centre of mass.
    pub ra: DVec3,
    /// Lever arm of body B, relative to its centre of mass.
    pub rb: DVec3,
    /// Unit direction of the constrained velocity.
    pub direction: DVec3,
    /// `true` when the row constrains angular velocity instead of linear.
    pub angular: bool,
    /// Effective mass; zero when the row cannot be solved.
    pub mass: f64,
    /// Target relative velocity along `direction`.
    pub bias: f64,
    /// Accumulated impulse.
    pub lambda: f64,
    /// Smallest allowed accumulated impulse.
    pub lower: f64,
    /// Largest allowed accumulated impulse.
    pub upper: f64,
}

impl Row {
    /// Unbounded linear row.
    pub fn linear(
        body_a: usize,
        body_b: usize,
        ra: DVec3,
        rb: DVec3,
        direction: DVec3,
        mass: f64,
        bias: f64,
    ) -> Self {
        Self {
            body_a,
            body_b,
            ra,
            rb,
            direction,
            angular: false,
            mass,
            bias,
            lambda: 0.0,
            lower: f64::NEG_INFINITY,
            upper: f64::INFINITY,
        }
    }

    /// Unbounded angular row.
    pub fn angular(
        body_a: usize,
        body_b: usize,
        direction: DVec3,
        mass: f64,
        bias: f64,
    ) -> Self {
        Self {
            body_a,
            body_b,
            ra: DVec3::zero(),
            rb: DVec3::zero(),
            direction,
            angular: true,
            mass,
            bias,
            lambda: 0.0,
            lower: f64::NEG_INFINITY,
            upper: f64::INFINITY,
        }
    }

    /// Restrict the accumulated impulse to `[lower, upper]`.
    pub fn with_bounds(mut self, lower: f64, upper: f64) -> Self {
        self.lower = lower;
        self.upper = upper;
        self
    }

    fn relative_velocity(&self, bodies: &[RigidBody]) -> f64 {
        let (a, b) = (&bodies[self.body_a], &bodies[self.body_b]);
        if self.angular {
            (b.angular_velocity - a.angular_velocity).dot(self.direction)
        } else {
            let va = a.linear_velocity + a.angular_velocity.cross(self.ra);
            let vb = b.linear_velocity + b.angular_velocity.cross(self.rb);
            (vb - va).dot(self.direction)
        }
    }

    fn apply(
        &self,
        bodies: &mut [RigidBody],
        cache: &[SolverBody],
        lambda: f64,
    ) {
        if self.body_a == self.body_b {
            return;
        }
        let impulse = self.direction * lambda;
        let (a, b) = pair_mut(bodies, self.body_a, self.body_b);
        if self.angular {
            a.angular_velocity -= cache[self.body_a].inv_inertia * impulse;
            b.angular_velocity += cache[self.body_b].inv_inertia * impulse;
        } else {
            a.linear_velocity -= impulse * cache[self.body_a].inv_mass;
            a.angular_velocity -=
                cache[self.body_a].inv_inertia * self.ra.cross(impulse);
            b.linear_velocity += impulse * cache[self.body_b].inv_mass;
            b.angular_velocity +=
                cache[self.body_b].inv_inertia * self.rb.cross(impulse);
        }
    }

    /// Largest violation of the row after the last iteration.
    fn residual(&self, bodies: &[RigidBody]) -> f64 {
        let current = self.relative_velocity(bodies);
        if self.lambda <= self.lower && current < self.bias {
            // The row is at its bound and still wants to push further.
            return 0.0;
        }
        if self.lambda >= self.upper && current > self.bias {
            return 0.0;
        }
        (self.bias - current).abs()
    }
}

/// Split a slice into two distinct mutable elements; `a` and `b` must differ.
fn pair_mut(
    bodies: &mut [RigidBody],
    a: usize,
    b: usize,
) -> (&mut RigidBody, &mut RigidBody) {
    if a < b {
        let (left, right) = bodies.split_at_mut(b);
        (&mut left[a], &mut right[0])
    } else {
        let (left, right) = bodies.split_at_mut(a);
        (&mut right[0], &mut left[b])
    }
}

/// Solve a set of rows with projected Gauss-Seidel.
///
/// Returns the largest residual left after the last iteration. Rows with a
/// zero effective mass, or between two immovable bodies, are skipped.
pub fn solve_rows(
    bodies: &mut [RigidBody],
    cache: &[SolverBody],
    rows: &mut [Row],
    iterations: u32,
) -> f64 {
    for row in rows.iter() {
        if row.mass <= 0.0 {
            continue;
        }
        if cache[row.body_a].is_immutable() && cache[row.body_b].is_immutable()
        {
            continue;
        }
        if row.lambda != 0.0 {
            row.apply(bodies, cache, row.lambda);
        }
    }
    for _ in 0..iterations {
        for row in rows.iter_mut() {
            if row.mass <= 0.0 {
                continue;
            }
            if cache[row.body_a].is_immutable()
                && cache[row.body_b].is_immutable()
            {
                continue;
            }
            let current = row.relative_velocity(bodies);
            let delta = row.mass * (row.bias - current);
            let updated = (row.lambda + delta).clamp(row.lower, row.upper);
            let applied = updated - row.lambda;
            if applied != 0.0 {
                row.apply(bodies, cache, applied);
                row.lambda = updated;
            }
        }
    }
    rows.iter()
        .filter(|row| row.mass > 0.0)
        .fold(0.0_f64, |acc, row| acc.max(row.residual(bodies)))
}

struct ContactRow {
    manifold: usize,
    point: usize,
    body_a: usize,
    body_b: usize,
    ra: DVec3,
    rb: DVec3,
    normal: DVec3,
    tangents: [DVec3; 2],
    normal_mass: f64,
    tangent_mass: [f64; 2],
    target: f64,
    friction: f64,
    normal_impulse: f64,
    tangent_impulses: [f64; 2],
}

impl ContactRow {
    fn relative_velocity(&self, bodies: &[RigidBody], dir: DVec3) -> f64 {
        let (a, b) = (&bodies[self.body_a], &bodies[self.body_b]);
        let va = a.linear_velocity + a.angular_velocity.cross(self.ra);
        let vb = b.linear_velocity + b.angular_velocity.cross(self.rb);
        (vb - va).dot(dir)
    }

    fn apply(
        &self,
        bodies: &mut [RigidBody],
        cache: &[SolverBody],
        impulse: DVec3,
    ) {
        if self.body_a == self.body_b {
            return;
        }
        let (a, b) = pair_mut(bodies, self.body_a, self.body_b);
        a.linear_velocity -= impulse * cache[self.body_a].inv_mass;
        a.angular_velocity -=
            cache[self.body_a].inv_inertia * self.ra.cross(impulse);
        b.linear_velocity += impulse * cache[self.body_b].inv_mass;
        b.angular_velocity +=
            cache[self.body_b].inv_inertia * self.rb.cross(impulse);
    }
}

/// Solve every contact point of every manifold.
///
/// Impulses are warm started from (and written back to) the manifold points,
/// so a resting stack converges in a couple of steps. Returns the largest
/// normal-velocity violation left after the last iteration.
pub fn solve_contacts(
    bodies: &mut [RigidBody],
    cache: &[SolverBody],
    manifolds: &mut [Manifold],
    iterations: u32,
    dt: f64,
    params: &SolverParams,
) -> f64 {
    let mut rows: Vec<ContactRow> = Vec::new();
    let dt = if dt.is_finite() && dt > 0.0 { dt } else { 1.0 };

    for (manifold_index, manifold) in manifolds.iter().enumerate() {
        let a = manifold.body_a as usize;
        let b = manifold.body_b as usize;
        if a >= bodies.len() || b >= bodies.len() || a == b {
            continue;
        }
        let (ca, cb) = (&cache[a], &cache[b]);
        if ca.is_immutable() && cb.is_immutable() {
            continue;
        }
        let (t1, t2) = manifold.tangent_frame();
        for (point_index, point) in manifold.points.iter().enumerate() {
            let ra = point.position - ca.com;
            let rb = point.position - cb.com;
            let normal = manifold.normal;
            let normal_mass = linear_effective_mass(ca, cb, ra, rb, normal);
            if normal_mass <= 0.0 {
                continue;
            }
            let tangent_mass = [
                linear_effective_mass(ca, cb, ra, rb, t1),
                linear_effective_mass(ca, cb, ra, rb, t2),
            ];
            let approach = {
                let (ba, bb) = (&bodies[a], &bodies[b]);
                let va = ba.linear_velocity + ba.angular_velocity.cross(ra);
                let vb = bb.linear_velocity + bb.angular_velocity.cross(rb);
                (vb - va).dot(normal)
            };

            let bounce = if params.restitution
                && point.restitution > 0.0
                && !point.pinched
                && approach < -params.restitution_threshold
            {
                -point.restitution * approach
            } else {
                0.0
            };
            let bias = if point.pinched {
                0.0
            } else {
                ((point.depth - params.slop).max(0.0) * params.baumgarte / dt)
                    .min(params.max_bias_velocity)
            };
            rows.push(ContactRow {
                manifold: manifold_index,
                point: point_index,
                body_a: a,
                body_b: b,
                ra,
                rb,
                normal,
                tangents: [t1, t2],
                normal_mass,
                tangent_mass,
                target: bias + bounce,
                friction: if params.friction {
                    point.friction.max(0.0)
                } else {
                    0.0
                },
                normal_impulse: if params.warm_starting {
                    point.normal_impulse.max(0.0)
                } else {
                    0.0
                },
                tangent_impulses: if params.warm_starting {
                    point.tangent_impulses
                } else {
                    [0.0; 2]
                },
            });
        }
    }

    // Warm start.
    for row in &rows {
        if row.normal_impulse == 0.0 && row.tangent_impulses == [0.0; 2] {
            continue;
        }
        let impulse = row.normal * row.normal_impulse
            + row.tangents[0] * row.tangent_impulses[0]
            + row.tangents[1] * row.tangent_impulses[1];
        row.apply(bodies, cache, impulse);
    }

    for _ in 0..iterations {
        for row in rows.iter_mut() {
            let limit = row.friction * row.normal_impulse;
            for axis in 0..2 {
                if row.tangent_mass[axis] <= 0.0 {
                    continue;
                }
                let dir = row.tangents[axis];
                let current = row.relative_velocity(bodies, dir);
                let delta = -row.tangent_mass[axis] * current;
                let updated =
                    (row.tangent_impulses[axis] + delta).clamp(-limit, limit);
                let applied = updated - row.tangent_impulses[axis];
                if applied != 0.0 {
                    row.apply(bodies, cache, dir * applied);
                    row.tangent_impulses[axis] = updated;
                }
            }
            let current = row.relative_velocity(bodies, row.normal);
            let delta = row.normal_mass * (row.target - current);
            let updated = (row.normal_impulse + delta).max(0.0);
            let applied = updated - row.normal_impulse;
            if applied != 0.0 {
                row.apply(bodies, cache, row.normal * applied);
                row.normal_impulse = updated;
            }
        }
    }

    let residual = rows.iter().fold(0.0_f64, |acc, row| {
        let current = row.relative_velocity(bodies, row.normal);
        acc.max((row.target - current).max(0.0))
    });

    for row in &rows {
        if let Some(point) = manifolds
            .get_mut(row.manifold)
            .and_then(|manifold| manifold.points.get_mut(row.point))
        {
            point.normal_impulse = row.normal_impulse;
            point.tangent_impulses = row.tangent_impulses;
        }
    }

    residual
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        contact::Manifold,
        rigid::{body::BodyKind, shape::Shape},
    };
    use montrs_math::DQuat;

    fn sphere(radius: f64, position: DVec3, velocity: DVec3) -> RigidBody {
        RigidBody::new(Shape::sphere(radius).unwrap(), BodyKind::Dynamic, 1.0)
            .unwrap()
            .with_pose(position, DQuat::identity())
            .with_velocity(velocity, DVec3::zero())
    }

    fn ground() -> RigidBody {
        RigidBody::new(
            Shape::box_shape(DVec3::new(10.0, 1.0, 10.0)).unwrap(),
            BodyKind::Static,
            1.0,
        )
        .unwrap()
        .with_pose(DVec3::new(0.0, -1.0, 0.0), DQuat::identity())
    }

    fn manifold(
        a: u32,
        b: u32,
        normal: DVec3,
        position: DVec3,
        depth: f64,
    ) -> Manifold {
        let mut m = Manifold::new(a, b, normal).unwrap();
        m.add_point(position, depth, 0);
        m
    }

    #[test]
    fn params_validate() {
        assert!(SolverParams::default().is_valid());
        let bad = SolverParams {
            baumgarte: f64::NAN,
            ..SolverParams::default()
        };
        assert!(!bad.is_valid());
        let negative = SolverParams {
            slop: -1.0,
            ..SolverParams::default()
        };
        assert!(!negative.is_valid());
    }

    #[test]
    fn immovable_bodies_are_cached_as_such() {
        let cache = build_solver_bodies(&[
            ground(),
            sphere(1.0, DVec3::zero(), DVec3::zero()),
        ]);
        assert!(cache[0].is_immutable());
        assert!(!cache[1].is_immutable());
        assert!(
            linear_effective_mass(
                &cache[0],
                &cache[0],
                DVec3::zero(),
                DVec3::zero(),
                DVec3::new(0.0, 1.0, 0.0)
            ) == 0.0
        );
    }

    #[test]
    fn contact_stops_an_approaching_sphere() {
        let mut bodies = vec![
            ground(),
            sphere(1.0, DVec3::new(0.0, 0.9, 0.0), DVec3::new(0.0, -2.0, 0.0)),
        ];
        let cache = build_solver_bodies(&bodies);
        let mut manifolds = vec![manifold(
            0,
            1,
            DVec3::new(0.0, 1.0, 0.0),
            DVec3::new(0.0, 0.0, 0.0),
            0.1,
        )];
        let params = SolverParams {
            restitution: false,
            ..SolverParams::default()
        };
        let residual = solve_contacts(
            &mut bodies,
            &cache,
            &mut manifolds,
            16,
            1.0 / 60.0,
            &params,
        );
        assert!(
            bodies[1].linear_velocity.y > -0.5,
            "{}",
            bodies[1].linear_velocity.y
        );
        assert!(manifolds[0].points[0].normal_impulse > 0.0);
        assert!(residual.is_finite());
    }

    #[test]
    fn restitution_bounces_back() {
        let mut bodies = vec![
            ground(),
            sphere(1.0, DVec3::new(0.0, 0.9, 0.0), DVec3::new(0.0, -4.0, 0.0)),
        ];
        let cache = build_solver_bodies(&bodies);
        let mut manifolds = vec![manifold(
            0,
            1,
            DVec3::new(0.0, 1.0, 0.0),
            DVec3::new(0.0, 0.0, 0.0),
            0.1,
        )];
        manifolds[0].points[0].restitution = 0.5;
        let params = SolverParams {
            baumgarte: 0.0,
            ..SolverParams::default()
        };
        solve_contacts(
            &mut bodies,
            &cache,
            &mut manifolds,
            16,
            1.0 / 60.0,
            &params,
        );
        assert!(
            bodies[1].linear_velocity.y > 0.5,
            "{}",
            bodies[1].linear_velocity.y
        );
    }

    #[test]
    fn friction_removes_tangential_velocity() {
        // The sphere slides while pressing down, so the normal impulse is
        // non-zero and Coulomb friction can act on the contact.
        let mut bodies = vec![
            ground(),
            sphere(1.0, DVec3::new(0.0, 0.9, 0.0), DVec3::new(1.0, -1.0, 0.0)),
        ];
        let cache = build_solver_bodies(&bodies);
        let mut manifolds = vec![manifold(
            0,
            1,
            DVec3::new(0.0, 1.0, 0.0),
            DVec3::new(0.0, 0.0, 0.0),
            0.1,
        )];
        manifolds[0].points[0].friction = 1.0;
        let params = SolverParams {
            baumgarte: 0.0,
            ..SolverParams::default()
        };
        solve_contacts(
            &mut bodies,
            &cache,
            &mut manifolds,
            16,
            1.0 / 60.0,
            &params,
        );
        // Friction removes part of the linear slide; the rest becomes spin,
        // so the contact-point tangential velocity is driven to zero.
        assert!(
            bodies[1].linear_velocity.x < 0.8,
            "vx {}",
            bodies[1].linear_velocity.x
        );
        let contact = DVec3::new(0.0, 0.0, 0.0);
        let r = contact - DVec3::new(0.0, 0.9, 0.0);
        let point_velocity =
            bodies[1].linear_velocity + bodies[1].angular_velocity.cross(r);
        assert!(
            point_velocity.x.abs() < 0.05,
            "contact slip {}",
            point_velocity.x
        );
    }

    #[test]
    fn rows_drive_relative_velocity_to_the_bias() {
        let mut bodies = vec![
            sphere(1.0, DVec3::zero(), DVec3::new(0.0, -1.0, 0.0)),
            sphere(1.0, DVec3::new(0.0, 3.0, 0.0), DVec3::new(0.0, 2.0, 0.0)),
        ];
        let cache = build_solver_bodies(&bodies);
        let dir = DVec3::new(0.0, 1.0, 0.0);
        let mass = linear_effective_mass(
            &cache[0],
            &cache[1],
            DVec3::zero(),
            DVec3::zero(),
            dir,
        );
        let mut rows = vec![Row::linear(
            0,
            1,
            DVec3::zero(),
            DVec3::zero(),
            dir,
            mass,
            0.0,
        )];
        let residual = solve_rows(&mut bodies, &cache, &mut rows, 8);
        assert!(residual < 1e-9, "residual {residual}");
        assert!(
            (bodies[1].linear_velocity.y - bodies[0].linear_velocity.y).abs()
                < 1e-9
        );
    }

    #[test]
    fn bounded_rows_respect_their_limits() {
        let mut bodies = vec![
            sphere(1.0, DVec3::zero(), DVec3::zero()),
            sphere(1.0, DVec3::new(0.0, 3.0, 0.0), DVec3::new(0.0, -5.0, 0.0)),
        ];
        let cache = build_solver_bodies(&bodies);
        let dir = DVec3::new(0.0, 1.0, 0.0);
        let mass = linear_effective_mass(
            &cache[0],
            &cache[1],
            DVec3::zero(),
            DVec3::zero(),
            dir,
        );
        let mut rows = vec![
            Row::linear(0, 1, DVec3::zero(), DVec3::zero(), dir, mass, 0.0)
                .with_bounds(0.0, 0.5),
        ];
        solve_rows(&mut bodies, &cache, &mut rows, 8);
        assert!(rows[0].lambda <= 0.5 + 1e-12);
        assert!(rows[0].lambda > 0.0);
    }

    #[test]
    fn solving_is_deterministic() {
        let build = || {
            let mut bodies = vec![
                ground(),
                sphere(
                    1.0,
                    DVec3::new(0.1, 0.9, 0.2),
                    DVec3::new(0.3, -2.0, -0.1),
                ),
            ];
            let cache = build_solver_bodies(&bodies);
            let mut manifolds = vec![manifold(
                0,
                1,
                DVec3::new(0.0, 1.0, 0.0),
                DVec3::new(0.0, 0.0, 0.0),
                0.1,
            )];
            manifolds[0].points[0].friction = 0.8;
            manifolds[0].points[0].restitution = 0.3;
            solve_contacts(
                &mut bodies,
                &cache,
                &mut manifolds,
                12,
                1.0 / 60.0,
                &SolverParams::default(),
            );
            bodies[1].linear_velocity
        };
        assert_eq!(build(), build());
    }

    #[test]
    fn degenerate_manifolds_are_skipped() {
        let mut bodies = vec![ground()];
        let cache = build_solver_bodies(&bodies);
        let mut manifolds = vec![manifold(
            0,
            7,
            DVec3::new(0.0, 1.0, 0.0),
            DVec3::zero(),
            0.1,
        )];
        let residual = solve_contacts(
            &mut bodies,
            &cache,
            &mut manifolds,
            4,
            1.0 / 60.0,
            &SolverParams::default(),
        );
        assert_eq!(residual, 0.0);
    }
}
