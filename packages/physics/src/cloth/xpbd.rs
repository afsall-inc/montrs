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

//! XPBD cloth: distance, shear and dihedral bend constraints, long-range
//! attachments, plasticity, aerodynamic drag and lift, tearing and fraying,
//! self-collision, tailoring seams and wrinkle helpers.
//!
//! The solver is a small-step XPBD integrator: every substep predicts
//! positions, projects the constraints with compliance-weighted
//! corrections and derives velocities from the position change. All
//! iteration order is fixed by the constraint arrays, so a run is a pure
//! function of the initial state and the [`StepConfig`].
//!
//! ```
//! use montrs_physics::{
//!     cloth::{ClothMesh, XpbdCloth, XpbdParams},
//!     core::{Solver, StepConfig},
//! };
//!
//! let mut mesh = ClothMesh::grid(6, 6, 0.05, 0.01).unwrap();
//! for i in 0..6 {
//!     mesh.set_pinned(i as u32, true, 0.01).unwrap();
//! }
//! let mut cloth = XpbdCloth::new(mesh, XpbdParams::default()).unwrap();
//! let receipt = cloth.step(&StepConfig::default());
//! assert!(receipt.state_hash != 0);
//! ```

use crate::{
    cloth::{
        collide::Collider,
        mesh::{ClothError, ClothMesh},
    },
    core::{
        CheckpointError, CheckpointReader, CheckpointWriter, Receipt, Solver,
        StepConfig, hash_f64s,
    },
    spatial::SpatialHash,
};
use montrs_math::{DVec3, Vec3};

/// Magic word stamped into XPBD cloth checkpoints.
const XPBD_MAGIC: u32 = 0x5850_4244;

/// Kinds of distance-like constraint the solver understands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConstraintKind {
    /// Structural edge of the triangle mesh.
    Stretch,
    /// Diagonal across two adjacent triangles (shear resistance).
    Shear,
    /// Tailoring seam stitched between two vertices.
    Seam,
}

impl ConstraintKind {
    fn to_bits(self) -> u32 {
        match self {
            ConstraintKind::Stretch => 0,
            ConstraintKind::Shear => 1,
            ConstraintKind::Seam => 2,
        }
    }

    fn from_bits(bits: u32) -> Option<Self> {
        match bits {
            0 => Some(ConstraintKind::Stretch),
            1 => Some(ConstraintKind::Shear),
            2 => Some(ConstraintKind::Seam),
            _ => None,
        }
    }
}

/// A distance-like constraint between two vertices.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DistanceConstraint {
    /// First vertex.
    pub a: u32,
    /// Second vertex.
    pub b: u32,
    /// Current rest length in metres (plasticity may change it).
    pub rest: f64,
    /// Rest length at construction time.
    pub rest_original: f64,
    /// Effective compliance in metres per newton.
    pub compliance: f64,
    /// Compliance before any fraying.
    pub base_compliance: f64,
    /// Accumulated fray amount; `0` while the constraint is intact.
    pub fray: f64,
    /// What the constraint resists.
    pub kind: ConstraintKind,
    /// `false` once the constraint has been torn.
    pub active: bool,
}

/// A dihedral bending constraint across an interior edge.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BendConstraint {
    /// First edge vertex.
    pub a: u32,
    /// Second edge vertex.
    pub b: u32,
    /// Opposite vertex of the first triangle.
    pub c: u32,
    /// Opposite vertex of the second triangle.
    pub d: u32,
    /// Rest dihedral angle in radians.
    pub rest_angle: f64,
    /// Compliance in radian-metres per newton.
    pub compliance: f64,
    /// `false` once the constraint has been disabled.
    pub active: bool,
}

/// A unilateral long-range attachment: a vertex may not move further than
/// `max_distance` from a fixed anchor.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LongRangeAttachment {
    /// Constrained vertex.
    pub particle: u32,
    /// Fixed anchor point.
    pub anchor: DVec3,
    /// Maximum allowed distance in metres.
    pub max_distance: f64,
}

/// Aerodynamic parameters.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AeroParams {
    /// Air density in kilograms per cubic metre.
    pub air_density: f64,
    /// Normal drag coefficient.
    pub drag_coefficient: f64,
    /// Lift coefficient.
    pub lift_coefficient: f64,
    /// Wind velocity in metres per second.
    pub wind: DVec3,
}

impl Default for AeroParams {
    fn default() -> Self {
        Self {
            air_density: 1.2,
            drag_coefficient: 1.0,
            lift_coefficient: 0.4,
            wind: DVec3::zero(),
        }
    }
}

/// Plasticity parameters for stretch and shear constraints.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlasticityParams {
    /// Strain beyond which rest lengths start to flow.
    pub yield_strain: f64,
    /// Fraction of the excess strain that becomes permanent per step;
    /// `0` disables plasticity.
    pub rate: f64,
    /// Largest permanent change of a rest length, as a fraction.
    pub max_plastic_strain: f64,
}

impl Default for PlasticityParams {
    fn default() -> Self {
        Self {
            yield_strain: 0.05,
            rate: 0.0,
            max_plastic_strain: 0.4,
        }
    }
}

/// Tearing and fraying parameters.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TearParams {
    /// Whether constraints may fray and tear at all.
    pub enabled: bool,
    /// Strain above which a constraint starts to fray (weaken).
    pub fray_strain: f64,
    /// Strain above which a constraint tears (is removed).
    pub tear_strain: f64,
    /// How quickly fraying accumulates.
    pub fray_rate: f64,
}

impl Default for TearParams {
    fn default() -> Self {
        Self {
            enabled: false,
            fray_strain: 0.6,
            tear_strain: 1.2,
            fray_rate: 2.0,
        }
    }
}

/// Integration parameters of [`XpbdCloth`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct XpbdParams {
    /// Gravity acceleration in metres per second squared.
    pub gravity: DVec3,
    /// Velocity damping in reciprocal seconds.
    pub damping: f64,
    /// Compliance of structural edges.
    pub stretch_compliance: f64,
    /// Compliance of shear diagonals.
    pub shear_compliance: f64,
    /// Compliance of dihedral bending.
    pub bend_compliance: f64,
    /// Compliance of tailoring seams.
    pub seam_compliance: f64,
    /// Compliance of long-range attachments.
    pub lra_compliance: f64,
    /// Self-collision thickness in metres.
    pub thickness: f64,
    /// Whether self-collision is resolved.
    pub self_collision: bool,
    /// Tangential velocity removed on collider contact, in `[0, 1]`.
    pub collider_friction: f64,
    /// Aerodynamics.
    pub aero: AeroParams,
    /// Plasticity.
    pub plasticity: PlasticityParams,
    /// Tearing and fraying.
    pub tearing: TearParams,
    /// Velocity clamp in metres per second; keeps blow-ups bounded.
    pub max_speed: f64,
    /// Residual below which a step reports convergence.
    pub tolerance: f64,
}

impl Default for XpbdParams {
    fn default() -> Self {
        Self {
            gravity: DVec3::new(0.0, -9.81, 0.0),
            damping: 0.2,
            stretch_compliance: 0.0,
            shear_compliance: 1.0e-5,
            bend_compliance: 1.0e-3,
            seam_compliance: 0.0,
            lra_compliance: 0.0,
            thickness: 0.01,
            self_collision: false,
            collider_friction: 0.3,
            aero: AeroParams::default(),
            plasticity: PlasticityParams::default(),
            tearing: TearParams::default(),
            max_speed: 200.0,
            tolerance: 0.05,
        }
    }
}

impl XpbdParams {
    /// Validate every field.
    pub fn validate(&self) -> Result<(), ClothError> {
        let finite = self.gravity.is_finite()
            && self.damping.is_finite()
            && self.stretch_compliance.is_finite()
            && self.shear_compliance.is_finite()
            && self.bend_compliance.is_finite()
            && self.seam_compliance.is_finite()
            && self.lra_compliance.is_finite()
            && self.thickness.is_finite()
            && self.collider_friction.is_finite()
            && self.max_speed.is_finite()
            && self.tolerance.is_finite()
            && self.aero.air_density.is_finite()
            && self.aero.drag_coefficient.is_finite()
            && self.aero.lift_coefficient.is_finite()
            && self.aero.wind.is_finite()
            && self.plasticity.yield_strain.is_finite()
            && self.plasticity.rate.is_finite()
            && self.plasticity.max_plastic_strain.is_finite()
            && self.tearing.fray_strain.is_finite()
            && self.tearing.tear_strain.is_finite()
            && self.tearing.fray_rate.is_finite();
        if !finite {
            return Err(ClothError::InvalidParams);
        }
        let ranged = self.damping >= 0.0
            && self.stretch_compliance >= 0.0
            && self.shear_compliance >= 0.0
            && self.bend_compliance >= 0.0
            && self.seam_compliance >= 0.0
            && self.lra_compliance >= 0.0
            && self.thickness >= 0.0
            && (0.0..=1.0).contains(&self.collider_friction)
            && self.max_speed > 0.0
            && self.tolerance >= 0.0
            && self.aero.air_density >= 0.0
            && self.aero.drag_coefficient >= 0.0
            && self.aero.lift_coefficient >= 0.0
            && self.plasticity.yield_strain >= 0.0
            && (0.0..=1.0).contains(&self.plasticity.rate)
            && self.plasticity.max_plastic_strain >= 0.0
            && self.tearing.fray_strain >= 0.0
            && self.tearing.tear_strain >= self.tearing.fray_strain
            && self.tearing.fray_rate >= 0.0;
        if !ranged {
            return Err(ClothError::InvalidParams);
        }
        Ok(())
    }
}

/// Dihedral angle between the two triangles sharing edge `a`-`b`, with the
/// gradients with respect to the four vertices.
///
/// Returns `None` when the edge or either triangle is degenerate. The
/// gradients sum to zero, so the constraint is translation invariant.
pub fn dihedral_angle_gradient(
    a: DVec3,
    b: DVec3,
    c: DVec3,
    d: DVec3,
) -> Option<(f64, [DVec3; 4])> {
    let e = b - a;
    let e_len_sq = e.length_squared();
    if !e_len_sq.is_finite() || e_len_sq < 1.0e-18 {
        return None;
    }
    let n1 = e.cross(c - a);
    let n2 = (d - a).cross(e);
    let n1_sq = n1.length_squared();
    let n2_sq = n2.length_squared();
    if n1_sq < 1.0e-18 || n2_sq < 1.0e-18 {
        return None;
    }
    let e_len = e_len_sq.sqrt();
    let e_hat = e / e_len;
    let scale = (n1_sq.sqrt() * n2_sq.sqrt()).max(1.0e-300);
    let cos = n1.dot(n2) / scale;
    let sin = n1.cross(n2).dot(e_hat) / scale;
    let angle = sin.atan2(cos);
    let g_c = n1 * (-e_len / n1_sq);
    let g_d = n2 * (-e_len / n2_sq);
    let alpha = (c - b).dot(e) / e_len_sq;
    let beta = (d - b).dot(e) / e_len_sq;
    let g_a = g_c * alpha + g_d * beta;
    let g_b = DVec3::zero() - g_a - g_c - g_d;
    if !angle.is_finite()
        || !g_a.is_finite()
        || !g_b.is_finite()
        || !g_c.is_finite()
        || !g_d.is_finite()
    {
        return None;
    }
    Some((angle, [g_a, g_b, g_c, g_d]))
}

/// Wrap an angle into `(-pi, pi]`.
fn wrap_angle(angle: f64) -> f64 {
    let tau = std::f64::consts::TAU;
    let mut wrapped = angle % tau;
    if wrapped > std::f64::consts::PI {
        wrapped -= tau;
    } else if wrapped <= -std::f64::consts::PI {
        wrapped += tau;
    }
    wrapped
}

/// XPBD cloth solver.
#[derive(Clone, Debug)]
pub struct XpbdCloth {
    mesh: ClothMesh,
    params: XpbdParams,
    positions: Vec<DVec3>,
    previous: Vec<DVec3>,
    velocities: Vec<DVec3>,
    inv_mass: Vec<f64>,
    distance: Vec<DistanceConstraint>,
    bends: Vec<BendConstraint>,
    lras: Vec<LongRangeAttachment>,
    colliders: Vec<Collider>,
    lambdas: Vec<f64>,
    bend_lambdas: Vec<f64>,
    step_index: u64,
}

impl XpbdCloth {
    /// Build a solver from a rest mesh and parameters.
    pub fn new(
        mesh: ClothMesh,
        params: XpbdParams,
    ) -> Result<Self, ClothError> {
        params.validate()?;
        let positions = mesh.positions().to_vec();
        let inv_mass = mesh.inv_mass().to_vec();
        let rest = mesh.positions();

        // Classify every triangle edge once. An interior edge whose opposite
        // vertices straddle the edge is a quad diagonal and acts as a shear
        // spring; an interior edge with both opposite vertices on the same
        // side is a fold line between two quads and gets a bend constraint.
        let opposites = mesh.edge_opposites();
        let mut opposite_cursor = 0usize;
        let mut distance = Vec::new();
        let mut bends = Vec::new();
        for edge in mesh.edges() {
            let (a, b) = (edge[0], edge[1]);
            let pa = rest[a as usize];
            let pb = rest[b as usize];
            let e = pb - pa;
            let e_len_sq = e.length_squared();
            let rest_len = e_len_sq.sqrt();
            while opposite_cursor < opposites.len()
                && [opposites[opposite_cursor].a, opposites[opposite_cursor].b]
                    < [a, b]
            {
                opposite_cursor += 1;
            }
            let opposite = opposites
                .get(opposite_cursor)
                .filter(|op| op.a == a && op.b == b)
                .copied();
            let mut kind = ConstraintKind::Stretch;
            if let Some(op) = opposite {
                let c = rest[op.c as usize];
                let d = rest[op.d as usize];
                // A quad diagonal is longer than every other edge of the two
                // triangles it splits; a fold line between quads is not.
                let longest_other = [
                    (pa - c).length_squared(),
                    (pb - c).length_squared(),
                    (pa - d).length_squared(),
                    (pb - d).length_squared(),
                ]
                .into_iter()
                .fold(0.0_f64, f64::max);
                if e_len_sq > longest_other {
                    kind = ConstraintKind::Shear;
                } else {
                    let rest_angle = dihedral_angle_gradient(pa, pb, c, d)
                        .map(|(angle, _)| angle)
                        .unwrap_or(0.0);
                    bends.push(BendConstraint {
                        a,
                        b,
                        c: op.c,
                        d: op.d,
                        rest_angle,
                        compliance: params.bend_compliance,
                        active: true,
                    });
                }
            }
            let compliance = if kind == ConstraintKind::Shear {
                params.shear_compliance
            } else {
                params.stretch_compliance
            };
            distance.push(DistanceConstraint {
                a,
                b,
                rest: rest_len,
                rest_original: rest_len,
                compliance,
                base_compliance: compliance,
                fray: 0.0,
                kind,
                active: true,
            });
        }

        let vertex_count = positions.len();
        Ok(Self {
            mesh,
            params,
            positions,
            previous: Vec::new(),
            velocities: vec![DVec3::zero(); vertex_count],
            inv_mass,
            lambdas: vec![0.0; distance.len()],
            bend_lambdas: vec![0.0; bends.len()],
            distance,
            bends,
            lras: Vec::new(),
            colliders: Vec::new(),
            step_index: 0,
        })
    }

    /// Integration parameters.
    pub fn params(&self) -> &XpbdParams {
        &self.params
    }

    /// Replace the integration parameters.
    pub fn set_params(&mut self, params: XpbdParams) -> Result<(), ClothError> {
        params.validate()?;
        self.params = params;
        Ok(())
    }

    /// Rest mesh the solver was built from.
    pub fn mesh(&self) -> &ClothMesh {
        &self.mesh
    }

    /// Current vertex positions.
    pub fn positions(&self) -> &[DVec3] {
        &self.positions
    }

    /// Current vertex velocities.
    pub fn velocities(&self) -> &[DVec3] {
        &self.velocities
    }

    /// Mutable vertex positions, for posing the cloth before a step.
    pub fn positions_mut(&mut self) -> &mut [DVec3] {
        &mut self.positions
    }

    /// Move one vertex, validating the index and the position.
    pub fn set_position(
        &mut self,
        index: u32,
        position: DVec3,
    ) -> Result<(), ClothError> {
        if !position.is_finite() {
            return Err(ClothError::InvalidParams);
        }
        let slot = self
            .positions
            .get_mut(index as usize)
            .ok_or(ClothError::BadVertex(index))?;
        *slot = position;
        Ok(())
    }

    /// Set the velocity of one vertex.
    pub fn set_velocity(
        &mut self,
        index: u32,
        velocity: DVec3,
    ) -> Result<(), ClothError> {
        if !velocity.is_finite() {
            return Err(ClothError::InvalidParams);
        }
        let slot = self
            .velocities
            .get_mut(index as usize)
            .ok_or(ClothError::BadVertex(index))?;
        *slot = velocity;
        Ok(())
    }

    /// Pin or unpin a vertex for this solve.
    pub fn set_pinned(
        &mut self,
        index: u32,
        pinned: bool,
        mass: f64,
    ) -> Result<(), ClothError> {
        let slot = self
            .inv_mass
            .get_mut(index as usize)
            .ok_or(ClothError::BadVertex(index))?;
        if pinned {
            *slot = 0.0;
            self.velocities[index as usize] = DVec3::zero();
        } else {
            if !mass.is_finite() || mass <= 0.0 {
                return Err(ClothError::InvalidMassValue);
            }
            *slot = 1.0 / mass;
        }
        Ok(())
    }

    /// Distance, shear and seam constraints.
    pub fn constraints(&self) -> &[DistanceConstraint] {
        &self.distance
    }

    /// Dihedral bending constraints.
    pub fn bend_constraints(&self) -> &[BendConstraint] {
        &self.bends
    }

    /// Long-range attachments.
    pub fn long_range_attachments(&self) -> &[LongRangeAttachment] {
        &self.lras
    }

    /// Number of constraints that have been torn away.
    pub fn torn_constraints(&self) -> usize {
        self.distance.iter().filter(|c| !c.active).count()
    }

    /// Number of constraints that are fraying.
    pub fn frayed_constraints(&self) -> usize {
        self.distance.iter().filter(|c| c.fray > 0.0).count()
    }

    /// Number of outer steps performed so far.
    pub fn step_index(&self) -> u64 {
        self.step_index
    }

    /// Render-boundary snapshot of the vertex positions in `f32`.
    pub fn render_positions(&self) -> Vec<Vec3> {
        self.positions.iter().map(|p| p.to_f32()).collect()
    }

    /// Total kinetic energy in joules.
    pub fn kinetic_energy(&self) -> f64 {
        self.positions
            .iter()
            .zip(&self.velocities)
            .zip(&self.inv_mass)
            .map(|((_, v), w)| {
                if *w > 0.0 {
                    0.5 * v.length_squared() / *w
                } else {
                    0.0
                }
            })
            .sum()
    }

    /// Largest relative stretch over the active structural constraints.
    pub fn max_stretch(&self) -> f64 {
        self.distance
            .iter()
            .filter(|c| c.active && c.kind != ConstraintKind::Seam)
            .map(|c| {
                let len = (self.positions[c.a as usize]
                    - self.positions[c.b as usize])
                    .length();
                if c.rest > 0.0 {
                    (len - c.rest) / c.rest
                } else {
                    0.0
                }
            })
            .fold(0.0, f64::max)
    }

    /// Stitch a seam between two vertices.
    ///
    /// `rest` is the seam's rest length; `0` sews the vertices together.
    pub fn add_seam(
        &mut self,
        a: u32,
        b: u32,
        rest: f64,
    ) -> Result<u32, ClothError> {
        let count = self.positions.len() as u32;
        if a == b || a >= count || b >= count || !rest.is_finite() || rest < 0.0
        {
            return Err(ClothError::InvalidSeam);
        }
        self.distance.push(DistanceConstraint {
            a,
            b,
            rest,
            rest_original: rest,
            compliance: self.params.seam_compliance,
            base_compliance: self.params.seam_compliance,
            fray: 0.0,
            kind: ConstraintKind::Seam,
            active: true,
        });
        self.lambdas.push(0.0);
        Ok((self.distance.len() - 1) as u32)
    }

    /// Constrain a vertex to stay within `max_distance` of a fixed anchor.
    pub fn add_long_range_attachment(
        &mut self,
        particle: u32,
        anchor: DVec3,
        max_distance: f64,
    ) -> Result<(), ClothError> {
        if (particle as usize) >= self.positions.len()
            || !anchor.is_finite()
            || !max_distance.is_finite()
            || max_distance < 0.0
        {
            return Err(ClothError::InvalidParams);
        }
        self.lras.push(LongRangeAttachment {
            particle,
            anchor,
            max_distance,
        });
        Ok(())
    }

    /// Add an analytic collider.
    pub fn add_collider(
        &mut self,
        collider: Collider,
    ) -> Result<(), ClothError> {
        collider.validate()?;
        self.colliders.push(collider);
        Ok(())
    }

    /// Remove every collider.
    pub fn clear_colliders(&mut self) {
        self.colliders.clear();
    }

    fn apply_aero(&mut self, dt: f64) {
        let aero = self.params.aero;
        if aero.air_density <= 0.0
            || (aero.drag_coefficient == 0.0 && aero.lift_coefficient == 0.0)
        {
            return;
        }
        let mut delta = vec![DVec3::zero(); self.positions.len()];
        for tri in self.mesh.triangles() {
            let (i, j, k) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
            let (xi, xj, xk) =
                (self.positions[i], self.positions[j], self.positions[k]);
            let velocity =
                (self.velocities[i] + self.velocities[j] + self.velocities[k])
                    / 3.0;
            let raw_normal = (xj - xi).cross(xk - xi);
            let Some(normal) = raw_normal.try_normalize() else {
                continue;
            };
            let area = 0.5 * raw_normal.length();
            let relative = aero.wind - velocity;
            let speed = relative.length();
            if speed <= 0.0 {
                continue;
            }
            let normal_speed = relative.dot(normal);
            let tangential_speed = (relative - normal * normal_speed).length();
            let drag = 0.5
                * aero.air_density
                * aero.drag_coefficient
                * area
                * speed
                * normal_speed;
            let lift = aero.air_density
                * aero.lift_coefficient
                * area
                * tangential_speed
                * normal_speed;
            let impulse = normal * ((drag + lift) * dt / 3.0);
            for &index in &[i, j, k] {
                if self.inv_mass[index] > 0.0 {
                    delta[index] += impulse * self.inv_mass[index];
                }
            }
        }
        for (velocity, add) in self.velocities.iter_mut().zip(&delta) {
            *velocity += *add;
        }
    }

    fn solve_distance(&mut self, dt: f64) {
        let inv_dt_sq = 1.0 / (dt * dt);
        for index in 0..self.distance.len() {
            let constraint = self.distance[index];
            if !constraint.active {
                continue;
            }
            let (ia, ib) = (constraint.a as usize, constraint.b as usize);
            let (wa, wb) = (self.inv_mass[ia], self.inv_mass[ib]);
            let w = wa + wb;
            if w <= 0.0 {
                continue;
            }
            let delta = self.positions[ia] - self.positions[ib];
            let len = delta.length();
            if !len.is_finite() || len <= 1.0e-12 {
                continue;
            }
            let direction = delta / len;
            let violation = len - constraint.rest;
            let alpha = constraint.compliance * inv_dt_sq;
            let dlambda =
                (-violation - alpha * self.lambdas[index]) / (w + alpha);
            self.lambdas[index] += dlambda;
            self.positions[ia] += direction * (wa * dlambda);
            self.positions[ib] -= direction * (wb * dlambda);
        }
    }

    fn solve_bend(&mut self, dt: f64) {
        let inv_dt_sq = 1.0 / (dt * dt);
        for index in 0..self.bends.len() {
            let constraint = self.bends[index];
            if !constraint.active {
                continue;
            }
            let (ia, ib, ic, id) = (
                constraint.a as usize,
                constraint.b as usize,
                constraint.c as usize,
                constraint.d as usize,
            );
            let Some((angle, grads)) = dihedral_angle_gradient(
                self.positions[ia],
                self.positions[ib],
                self.positions[ic],
                self.positions[id],
            ) else {
                continue;
            };
            let violation = wrap_angle(angle - constraint.rest_angle);
            let weights = [
                self.inv_mass[ia],
                self.inv_mass[ib],
                self.inv_mass[ic],
                self.inv_mass[id],
            ];
            let mut denom = 0.0;
            for g in 0..4 {
                denom += weights[g] * grads[g].length_squared();
            }
            if denom <= 0.0 {
                continue;
            }
            let alpha = constraint.compliance * inv_dt_sq;
            let mut dlambda = (-violation - alpha * self.bend_lambdas[index])
                / (denom + alpha);
            // Near a full fold (|angle| -> pi) the dihedral angle has a
            // maximum, so a single linearised step can jump across it and
            // chatter. Cap the correction to half the hinge edge length so
            // the fold is approached but never overshot.
            let hinge = (self.positions[ib] - self.positions[ia]).length();
            let mut gain = 0.0_f64;
            for g in 0..4 {
                gain = gain.max(grads[g].length() * weights[g]);
            }
            if gain > 0.0 {
                let cap = 0.5 * hinge / gain;
                dlambda = dlambda.clamp(-cap, cap);
            }
            self.bend_lambdas[index] += dlambda;
            for (g, slot) in [ia, ib, ic, id].into_iter().enumerate() {
                self.positions[slot] += grads[g] * (weights[g] * dlambda);
            }
        }
    }

    fn solve_lra(&mut self, dt: f64) {
        let alpha = self.params.lra_compliance / (dt * dt);
        for lra in &self.lras {
            let index = lra.particle as usize;
            let w = self.inv_mass[index];
            if w <= 0.0 {
                continue;
            }
            let delta = self.positions[index] - lra.anchor;
            let len = delta.length();
            if !len.is_finite() || len <= lra.max_distance || len <= 1.0e-12 {
                continue;
            }
            let direction = delta / len;
            let violation = len - lra.max_distance;
            let dlambda = -violation / (w + alpha);
            self.positions[index] += direction * (w * dlambda);
        }
    }

    fn solve_colliders(&mut self) -> f64 {
        let thickness = self.params.thickness;
        let friction = self.params.collider_friction;
        let mut worst = 0.0_f64;
        for index in 0..self.positions.len() {
            if self.inv_mass[index] <= 0.0 {
                continue;
            }
            for collider in &self.colliders {
                let Some((distance, normal)) =
                    collider.signed_distance(self.positions[index])
                else {
                    continue;
                };
                if distance >= thickness {
                    continue;
                }
                let penetration = thickness - distance;
                worst = worst.max(penetration);
                let mut position = self.positions[index] + normal * penetration;
                let travel = position - self.previous[index];
                let normal_travel = travel.dot(normal);
                let tangential = travel - normal * normal_travel;
                position -= tangential * friction;
                self.positions[index] = position;
            }
        }
        worst
    }

    fn solve_self_collision(&mut self, hash: &SpatialHash) -> f64 {
        let thickness = self.params.thickness;
        if thickness <= 0.0 {
            return 0.0;
        }
        let rest = self.mesh.positions();
        let exclusion = (1.5 * thickness) * (1.5 * thickness);
        let mut pairs: Vec<(u32, u32)> = Vec::new();
        hash.pairs(&self.positions, thickness, |i, j, _| pairs.push((i, j)));
        let mut worst = 0.0_f64;
        for &(i, j) in &pairs {
            let (ia, ib) = (i as usize, j as usize);
            if (rest[ia] - rest[ib]).length_squared() <= exclusion {
                continue;
            }
            let delta = self.positions[ia] - self.positions[ib];
            let len = delta.length();
            if !len.is_finite() || len <= 1.0e-12 {
                continue;
            }
            let penetration = thickness - len;
            if penetration <= 0.0 {
                continue;
            }
            let (wa, wb) = (self.inv_mass[ia], self.inv_mass[ib]);
            let w = wa + wb;
            if w <= 0.0 {
                continue;
            }
            let direction = delta / len;
            self.positions[ia] += direction * (penetration * wa / w);
            self.positions[ib] -= direction * (penetration * wb / w);
            worst = worst.max(penetration);
        }
        worst
    }

    fn residual(&self) -> f64 {
        let mut worst = 0.0_f64;
        for constraint in &self.distance {
            if !constraint.active {
                continue;
            }
            let len = (self.positions[constraint.a as usize]
                - self.positions[constraint.b as usize])
                .length();
            if len.is_finite() {
                worst = worst.max((len - constraint.rest).abs());
            } else {
                return f64::INFINITY;
            }
        }
        worst
    }

    fn apply_plasticity_and_tearing(&mut self) {
        let tearing = self.params.tearing;
        let plasticity = self.params.plasticity;
        for index in 0..self.distance.len() {
            let constraint = self.distance[index];
            if !constraint.active || constraint.rest <= 0.0 {
                continue;
            }
            let len = (self.positions[constraint.a as usize]
                - self.positions[constraint.b as usize])
                .length();
            if !len.is_finite() {
                continue;
            }
            let strain = (len - constraint.rest) / constraint.rest;
            if tearing.enabled {
                if strain > tearing.tear_strain {
                    self.distance[index].active = false;
                    continue;
                }
                if strain > tearing.fray_strain {
                    let fray = self.distance[index].fray
                        + tearing.fray_rate * (strain - tearing.fray_strain);
                    let base = self.distance[index].base_compliance;
                    self.distance[index].fray = fray;
                    self.distance[index].compliance = base * (1.0 + fray);
                }
            }
            if plasticity.rate > 0.0
                && constraint.kind != ConstraintKind::Seam
                && constraint.rest_original > 0.0
                && strain.abs() > plasticity.yield_strain
            {
                let excess = strain.abs() - plasticity.yield_strain;
                let sign = if strain > 0.0 { 1.0 } else { -1.0 };
                let target =
                    constraint.rest * (1.0 + sign * excess * plasticity.rate);
                let low = constraint.rest_original
                    * (1.0 - plasticity.max_plastic_strain);
                let high = constraint.rest_original
                    * (1.0 + plasticity.max_plastic_strain);
                self.distance[index].rest = target.clamp(low, high);
            }
        }
    }

    fn sanitize(&mut self) {
        let finite = self.positions.iter().all(|p| p.is_finite())
            && self.velocities.iter().all(|v| v.is_finite());
        if finite {
            return;
        }
        // Recover deterministically: fall back to the rest pose and stop.
        self.positions = self.mesh.positions().to_vec();
        self.velocities = vec![DVec3::zero(); self.positions.len()];
        self.previous = self.positions.clone();
    }

    fn substep(&mut self, dt: f64, iterations: u32) -> f64 {
        self.apply_aero(dt);
        for index in 0..self.positions.len() {
            self.previous[index] = self.positions[index];
            if self.inv_mass[index] <= 0.0 {
                continue;
            }
            let mut velocity = self.velocities[index];
            velocity += self.params.gravity * dt;
            velocity *= 1.0 / (1.0 + self.params.damping * dt);
            self.velocities[index] = velocity;
            self.positions[index] += velocity * dt;
        }

        self.lambdas.fill(0.0);
        self.bend_lambdas.fill(0.0);
        let hash = if self.params.self_collision {
            let cell = (self.params.thickness * 2.0).max(1.0e-6);
            SpatialHash::build(cell, &self.positions)
        } else {
            None
        };
        let mut contact_penetration = 0.0_f64;
        for _ in 0..iterations.max(1) {
            self.solve_distance(dt);
            self.solve_bend(dt);
            self.solve_lra(dt);
            contact_penetration =
                contact_penetration.max(self.solve_colliders());
            if let Some(hash) = &hash {
                contact_penetration =
                    contact_penetration.max(self.solve_self_collision(hash));
            }
        }

        let max_speed = self.params.max_speed;
        for index in 0..self.positions.len() {
            if self.inv_mass[index] <= 0.0 {
                self.velocities[index] = DVec3::zero();
                continue;
            }
            let mut velocity =
                (self.positions[index] - self.previous[index]) / dt;
            let speed = velocity.length();
            if speed > max_speed {
                velocity *= max_speed / speed;
            }
            self.velocities[index] = velocity;
        }
        self.apply_plasticity_and_tearing();
        self.sanitize();
        self.residual().max(contact_penetration)
    }
}

impl Solver for XpbdCloth {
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
        if self.previous.len() != self.positions.len() {
            self.previous = self.positions.clone();
        }
        let substeps = config.substeps.max(1);
        let dt = config.substep_dt();
        let mut residual = 0.0_f64;
        for _ in 0..substeps {
            residual = residual.max(self.substep(dt, config.solver_iterations));
        }
        self.step_index = step + 1;
        let converged =
            residual.is_finite() && residual <= self.params.tolerance;
        Receipt::new(
            step,
            config.dt,
            residual,
            substeps.saturating_mul(config.solver_iterations.max(1)),
            converged,
            self.state_hash(),
        )
    }

    fn checkpoint(&self) -> Vec<u8> {
        let mut writer = CheckpointWriter::new();
        writer.u32(XPBD_MAGIC);
        write_params(&mut writer, &self.params);
        writer.u64(self.step_index);

        writer.u32(self.mesh.vertex_count() as u32);
        for (position, inv_mass) in
            self.mesh.positions().iter().zip(self.mesh.inv_mass())
        {
            write_vec3(&mut writer, *position);
            writer.f64(*inv_mass);
        }
        writer.u32(self.mesh.triangle_count() as u32);
        for tri in self.mesh.triangles() {
            writer.u32(tri[0]).u32(tri[1]).u32(tri[2]);
        }
        writer.u32(self.positions.len() as u32);
        for (position, velocity) in self.positions.iter().zip(&self.velocities)
        {
            write_vec3(&mut writer, *position);
            write_vec3(&mut writer, *velocity);
        }
        writer.u32(self.distance.len() as u32);
        for constraint in &self.distance {
            writer
                .u32(constraint.a)
                .u32(constraint.b)
                .f64(constraint.rest)
                .f64(constraint.rest_original)
                .f64(constraint.compliance)
                .f64(constraint.base_compliance)
                .f64(constraint.fray)
                .u32(constraint.kind.to_bits())
                .u32(u32::from(constraint.active));
        }
        writer.u32(self.bends.len() as u32);
        for bend in &self.bends {
            writer
                .u32(bend.a)
                .u32(bend.b)
                .u32(bend.c)
                .u32(bend.d)
                .f64(bend.rest_angle)
                .f64(bend.compliance)
                .u32(u32::from(bend.active));
        }
        writer.u32(self.lras.len() as u32);
        for lra in &self.lras {
            writer.u32(lra.particle);
            write_vec3(&mut writer, lra.anchor);
            writer.f64(lra.max_distance);
        }
        writer.u32(self.colliders.len() as u32);
        for collider in &self.colliders {
            match collider {
                Collider::Plane { point, normal } => {
                    writer.u32(0);
                    write_vec3(&mut writer, *point);
                    write_vec3(&mut writer, *normal);
                }
                Collider::Sphere { center, radius } => {
                    writer.u32(1);
                    write_vec3(&mut writer, *center);
                    writer.f64(*radius);
                }
            }
        }
        writer.finish()
    }

    fn restore(&mut self, bytes: &[u8]) -> Result<(), CheckpointError> {
        let mut reader = CheckpointReader::open(bytes)?;
        if reader.u32()? != XPBD_MAGIC {
            return Err(CheckpointError::Malformed(
                "not an XPBD cloth payload",
            ));
        }
        let params = read_params(&mut reader)?;
        params
            .validate()
            .map_err(|_| CheckpointError::Malformed("bad cloth parameters"))?;
        let step_index = reader.u64()?;

        let vertex_count = reader.u32()? as usize;
        if vertex_count == 0 || vertex_count > MAX_CHECKPOINT_ITEMS {
            return Err(CheckpointError::Malformed("bad vertex count"));
        }
        let mut mesh_positions = Vec::with_capacity(vertex_count);
        let mut mesh_inv_mass = Vec::with_capacity(vertex_count);
        for _ in 0..vertex_count {
            mesh_positions.push(read_vec3(&mut reader)?);
            mesh_inv_mass.push(reader.f64()?);
        }
        let triangle_count = reader.u32()? as usize;
        if triangle_count == 0 || triangle_count > MAX_CHECKPOINT_ITEMS {
            return Err(CheckpointError::Malformed("bad triangle count"));
        }
        let mut triangles = Vec::with_capacity(triangle_count);
        for _ in 0..triangle_count {
            triangles.push([reader.u32()?, reader.u32()?, reader.u32()?]);
        }
        let mesh =
            ClothMesh::from_parts(mesh_positions, triangles, mesh_inv_mass)
                .map_err(|_| CheckpointError::Malformed("bad cloth mesh"))?;

        let dynamic_count = reader.u32()? as usize;
        if dynamic_count != vertex_count {
            return Err(CheckpointError::Malformed("state/mesh size mismatch"));
        }
        let mut positions = Vec::with_capacity(dynamic_count);
        let mut velocities = Vec::with_capacity(dynamic_count);
        for _ in 0..dynamic_count {
            let position = read_vec3(&mut reader)?;
            let velocity = read_vec3(&mut reader)?;
            if !position.is_finite() || !velocity.is_finite() {
                return Err(CheckpointError::Malformed("non-finite vertex"));
            }
            positions.push(position);
            velocities.push(velocity);
        }

        let distance_count = reader.u32()? as usize;
        if distance_count > MAX_CHECKPOINT_ITEMS {
            return Err(CheckpointError::Malformed("bad constraint count"));
        }
        let mut distance = Vec::with_capacity(distance_count);
        for _ in 0..distance_count {
            let a = reader.u32()?;
            let b = reader.u32()?;
            let rest = reader.f64()?;
            let rest_original = reader.f64()?;
            let compliance = reader.f64()?;
            let base_compliance = reader.f64()?;
            let fray = reader.f64()?;
            let kind = ConstraintKind::from_bits(reader.u32()?)
                .ok_or(CheckpointError::Malformed("bad constraint kind"))?;
            let active = reader.u32()? != 0;
            if a as usize >= vertex_count
                || b as usize >= vertex_count
                || !rest.is_finite()
                || !compliance.is_finite()
            {
                return Err(CheckpointError::Malformed("bad constraint"));
            }
            distance.push(DistanceConstraint {
                a,
                b,
                rest,
                rest_original,
                compliance,
                base_compliance,
                fray,
                kind,
                active,
            });
        }

        let bend_count = reader.u32()? as usize;
        if bend_count > MAX_CHECKPOINT_ITEMS {
            return Err(CheckpointError::Malformed("bad bend count"));
        }
        let mut bends = Vec::with_capacity(bend_count);
        for _ in 0..bend_count {
            let a = reader.u32()?;
            let b = reader.u32()?;
            let c = reader.u32()?;
            let d = reader.u32()?;
            let rest_angle = reader.f64()?;
            let compliance = reader.f64()?;
            let active = reader.u32()? != 0;
            if [a, b, c, d].iter().any(|&v| v as usize >= vertex_count)
                || !rest_angle.is_finite()
                || !compliance.is_finite()
            {
                return Err(CheckpointError::Malformed("bad bend constraint"));
            }
            bends.push(BendConstraint {
                a,
                b,
                c,
                d,
                rest_angle,
                compliance,
                active,
            });
        }

        let lra_count = reader.u32()? as usize;
        if lra_count > MAX_CHECKPOINT_ITEMS {
            return Err(CheckpointError::Malformed("bad attachment count"));
        }
        let mut lras = Vec::with_capacity(lra_count);
        for _ in 0..lra_count {
            let particle = reader.u32()?;
            let anchor = read_vec3(&mut reader)?;
            let max_distance = reader.f64()?;
            if particle as usize >= vertex_count
                || !anchor.is_finite()
                || !max_distance.is_finite()
            {
                return Err(CheckpointError::Malformed("bad attachment"));
            }
            lras.push(LongRangeAttachment {
                particle,
                anchor,
                max_distance,
            });
        }

        let collider_count = reader.u32()? as usize;
        if collider_count > MAX_CHECKPOINT_ITEMS {
            return Err(CheckpointError::Malformed("bad collider count"));
        }
        let mut colliders = Vec::with_capacity(collider_count);
        for _ in 0..collider_count {
            let collider = match reader.u32()? {
                0 => Collider::Plane {
                    point: read_vec3(&mut reader)?,
                    normal: read_vec3(&mut reader)?,
                },
                1 => Collider::Sphere {
                    center: read_vec3(&mut reader)?,
                    radius: reader.f64()?,
                },
                _ => return Err(CheckpointError::Malformed("bad collider")),
            };
            collider
                .validate()
                .map_err(|_| CheckpointError::Malformed("bad collider"))?;
            colliders.push(collider);
        }

        if !reader.is_empty() {
            return Err(CheckpointError::Malformed("trailing bytes"));
        }

        let inv_mass = mesh.inv_mass().to_vec();
        self.mesh = mesh;
        self.params = params;
        self.step_index = step_index;
        self.previous = positions.clone();
        self.positions = positions;
        self.velocities = velocities;
        self.inv_mass = inv_mass;
        self.lambdas = vec![0.0; distance.len()];
        self.bend_lambdas = vec![0.0; bends.len()];
        self.distance = distance;
        self.bends = bends;
        self.lras = lras;
        self.colliders = colliders;
        Ok(())
    }

    fn state_hash(&self) -> u64 {
        let mut buffer = Vec::with_capacity(self.positions.len() * 6 + 8);
        buffer.push(self.step_index as f64);
        for (position, velocity) in self.positions.iter().zip(&self.velocities)
        {
            buffer.extend_from_slice(&position.to_array());
            buffer.extend_from_slice(&velocity.to_array());
        }
        for constraint in &self.distance {
            buffer.push(constraint.rest);
            buffer.push(constraint.compliance);
            buffer.push(f64::from(u32::from(constraint.active)));
        }
        hash_f64s(&buffer)
    }
}

/// Upper bound on any array length read from a checkpoint.
const MAX_CHECKPOINT_ITEMS: usize = 4_000_000;

fn write_vec3(writer: &mut CheckpointWriter, value: DVec3) {
    writer.f64(value.x).f64(value.y).f64(value.z);
}

fn read_vec3(
    reader: &mut CheckpointReader<'_>,
) -> Result<DVec3, CheckpointError> {
    Ok(DVec3::new(reader.f64()?, reader.f64()?, reader.f64()?))
}

fn write_params(writer: &mut CheckpointWriter, params: &XpbdParams) {
    write_vec3(writer, params.gravity);
    writer
        .f64(params.damping)
        .f64(params.stretch_compliance)
        .f64(params.shear_compliance)
        .f64(params.bend_compliance)
        .f64(params.seam_compliance)
        .f64(params.lra_compliance)
        .f64(params.thickness)
        .u32(u32::from(params.self_collision))
        .f64(params.collider_friction)
        .f64(params.aero.air_density)
        .f64(params.aero.drag_coefficient)
        .f64(params.aero.lift_coefficient);
    write_vec3(writer, params.aero.wind);
    writer
        .f64(params.plasticity.yield_strain)
        .f64(params.plasticity.rate)
        .f64(params.plasticity.max_plastic_strain)
        .u32(u32::from(params.tearing.enabled))
        .f64(params.tearing.fray_strain)
        .f64(params.tearing.tear_strain)
        .f64(params.tearing.fray_rate)
        .f64(params.max_speed)
        .f64(params.tolerance);
}

fn read_params(
    reader: &mut CheckpointReader<'_>,
) -> Result<XpbdParams, CheckpointError> {
    let gravity = read_vec3(reader)?;
    let damping = reader.f64()?;
    let stretch_compliance = reader.f64()?;
    let shear_compliance = reader.f64()?;
    let bend_compliance = reader.f64()?;
    let seam_compliance = reader.f64()?;
    let lra_compliance = reader.f64()?;
    let thickness = reader.f64()?;
    let self_collision = reader.u32()? != 0;
    let collider_friction = reader.f64()?;
    let air_density = reader.f64()?;
    let drag_coefficient = reader.f64()?;
    let lift_coefficient = reader.f64()?;
    let wind = read_vec3(reader)?;
    let yield_strain = reader.f64()?;
    let rate = reader.f64()?;
    let max_plastic_strain = reader.f64()?;
    let tearing_enabled = reader.u32()? != 0;
    let fray_strain = reader.f64()?;
    let tear_strain = reader.f64()?;
    let fray_rate = reader.f64()?;
    let max_speed = reader.f64()?;
    let tolerance = reader.f64()?;
    Ok(XpbdParams {
        gravity,
        damping,
        stretch_compliance,
        shear_compliance,
        bend_compliance,
        seam_compliance,
        lra_compliance,
        thickness,
        self_collision,
        collider_friction,
        aero: AeroParams {
            air_density,
            drag_coefficient,
            lift_coefficient,
            wind,
        },
        plasticity: PlasticityParams {
            yield_strain,
            rate,
            max_plastic_strain,
        },
        tearing: TearParams {
            enabled: tearing_enabled,
            fray_strain,
            tear_strain,
            fray_rate,
        },
        max_speed,
        tolerance,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hanging_cloth(params: XpbdParams) -> XpbdCloth {
        let mut mesh = ClothMesh::grid(5, 5, 0.05, 0.01).expect("valid grid");
        for i in 0..5 {
            mesh.set_pinned(i, true, 0.01).expect("in range");
        }
        XpbdCloth::new(mesh, params).expect("valid params")
    }

    fn config() -> StepConfig {
        StepConfig {
            dt: 1.0 / 60.0,
            substeps: 2,
            solver_iterations: 4,
            seed: 0,
        }
    }

    #[test]
    fn construction_builds_expected_constraints() {
        let cloth = hanging_cloth(XpbdParams::default());
        // 4x4 quads: 40 edges, 16 shear diagonals.
        assert_eq!(cloth.constraints().len(), 56);
        assert_eq!(cloth.bend_constraints().len(), 24);
        assert!(cloth.positions().iter().all(|p| p.is_finite()));
    }

    #[test]
    fn invalid_parameters_are_rejected() {
        let mesh = ClothMesh::grid(3, 3, 0.05, 0.01).expect("valid");
        let params = XpbdParams {
            stretch_compliance: -1.0,
            ..XpbdParams::default()
        };
        assert_eq!(
            XpbdCloth::new(mesh.clone(), params).unwrap_err(),
            ClothError::InvalidParams
        );
        let params = XpbdParams {
            collider_friction: 2.0,
            ..XpbdParams::default()
        };
        assert!(XpbdCloth::new(mesh, params).is_err());
    }

    #[test]
    fn same_inputs_give_identical_hashes() {
        let mut a = hanging_cloth(XpbdParams::default());
        let mut b = hanging_cloth(XpbdParams::default());
        for _ in 0..10 {
            a.step(&config());
            b.step(&config());
        }
        assert_eq!(a.state_hash(), b.state_hash());
        assert_eq!(a.checkpoint(), b.checkpoint());
        let rest = a.mesh().positions()[24];
        assert!(
            (a.positions()[24] - rest).length() > 1.0e-6,
            "the cloth did not move"
        );
    }

    #[test]
    fn checkpoint_roundtrip_restores_state() {
        let mut a = hanging_cloth(XpbdParams::default());
        a.add_seam(0, 20, 0.01).expect("valid seam");
        a.add_long_range_attachment(24, DVec3::zero(), 0.5)
            .expect("valid");
        a.add_collider(Collider::Plane {
            point: DVec3::new(0.0, -1.0, 0.0),
            normal: DVec3::new(0.0, 1.0, 0.0),
        })
        .expect("valid");
        for _ in 0..5 {
            a.step(&config());
        }
        let bytes = a.checkpoint();

        let mut b = hanging_cloth(XpbdParams::default());
        b.restore(&bytes).expect("restorable");
        assert_eq!(a.state_hash(), b.state_hash());
        assert_eq!(a.positions(), b.positions());
        assert_eq!(a.constraints().len(), b.constraints().len());
        a.step(&config());
        b.step(&config());
        assert_eq!(a.state_hash(), b.state_hash());
    }

    #[test]
    fn restore_rejects_foreign_and_corrupt_payloads() {
        let mut cloth = hanging_cloth(XpbdParams::default());
        let mut writer = CheckpointWriter::new();
        writer.u32(0xDEAD_BEEF);
        assert!(matches!(
            cloth.restore(&writer.finish()),
            Err(CheckpointError::Malformed(_))
        ));
        let good = cloth.checkpoint();
        assert!(matches!(
            cloth.restore(&good[..good.len() - 4]),
            Err(CheckpointError::Truncated)
        ));
    }

    #[test]
    fn invalid_config_leaves_state_untouched() {
        let mut cloth = hanging_cloth(XpbdParams::default());
        let before = cloth.state_hash();
        let receipt = cloth.step(&StepConfig {
            dt: 0.0,
            ..StepConfig::default()
        });
        assert!(!receipt.converged);
        assert_eq!(cloth.state_hash(), before);
    }

    #[test]
    fn pinned_vertices_never_move() {
        let mut cloth = hanging_cloth(XpbdParams::default());
        let pinned = cloth.positions()[0];
        for _ in 0..10 {
            cloth.step(&config());
        }
        assert_eq!(cloth.positions()[0], pinned);
        assert_eq!(cloth.velocities()[0], DVec3::zero());
    }

    #[test]
    fn seams_pull_vertices_together() {
        let mut cloth = hanging_cloth(XpbdParams::default());
        let before = (cloth.positions()[1] - cloth.positions()[20]).length();
        cloth.add_seam(1, 20, 0.0).expect("valid seam");
        for _ in 0..40 {
            cloth.step(&config());
        }
        let after = (cloth.positions()[1] - cloth.positions()[20]).length();
        assert!(
            after < before * 0.5,
            "seam did not pull: {before} -> {after}"
        );
    }

    #[test]
    fn long_range_attachment_limits_travel() {
        let mut cloth = hanging_cloth(XpbdParams::default());
        let anchor = cloth.positions()[24];
        cloth
            .add_long_range_attachment(24, anchor, 0.05)
            .expect("valid");
        for _ in 0..30 {
            cloth.step(&config());
        }
        let travelled = (cloth.positions()[24] - anchor).length();
        assert!(travelled <= 0.05 + 1.0e-3, "travelled {travelled}");
    }

    #[test]
    fn collider_keeps_the_sheet_above_the_plane() {
        let mut cloth = hanging_cloth(XpbdParams::default());
        cloth
            .add_collider(Collider::Plane {
                point: DVec3::new(0.0, -0.2, 0.0),
                normal: DVec3::new(0.0, 1.0, 0.0),
            })
            .expect("valid");
        for _ in 0..60 {
            cloth.step(&config());
        }
        for position in cloth.positions() {
            assert!(
                position.y >= -0.2 + cloth.params().thickness - 1.0e-6,
                "penetrated: {position:?}"
            );
        }
    }

    #[test]
    fn tearing_removes_overstretched_constraints() {
        let params = XpbdParams {
            tearing: TearParams {
                enabled: true,
                fray_strain: 0.05,
                tear_strain: 0.1,
                fray_rate: 1.0,
            },
            ..XpbdParams::default()
        };
        let mut cloth = hanging_cloth(params);
        // Stretch the free corner far beyond the tear strain.
        let corner = (cloth.positions().len() - 1) as u32;
        let pulled =
            cloth.positions()[corner as usize] + DVec3::new(0.0, -0.5, 0.0);
        cloth.set_position(corner, pulled).expect("valid");
        cloth.step(&config());
        assert!(cloth.torn_constraints() > 0);
    }

    #[test]
    fn plasticity_lengthens_rest_lengths() {
        let params = XpbdParams {
            plasticity: PlasticityParams {
                yield_strain: 0.001,
                rate: 0.5,
                max_plastic_strain: 0.5,
            },
            stretch_compliance: 1.0e-3,
            ..XpbdParams::default()
        };
        let mut cloth = hanging_cloth(params);
        let before: Vec<f64> =
            cloth.constraints().iter().map(|c| c.rest).collect();
        for _ in 0..10 {
            cloth.step(&config());
        }
        let changed = cloth
            .constraints()
            .iter()
            .zip(&before)
            .filter(|(c, original)| (c.rest - **original).abs() > 1.0e-9)
            .count();
        assert!(changed > 0, "no rest length changed");
    }

    #[test]
    fn wind_pushes_the_sheet_downwind() {
        let params = XpbdParams {
            aero: AeroParams {
                wind: DVec3::new(8.0, 0.0, 0.0),
                ..AeroParams::default()
            },
            ..XpbdParams::default()
        };
        let mut cloth = hanging_cloth(params);
        let before = cloth.positions()[24];
        for _ in 0..30 {
            cloth.step(&config());
        }
        assert!(
            cloth.positions()[24].x > before.x,
            "wind had no effect: {:?}",
            cloth.positions()[24]
        );
    }

    #[test]
    fn self_collision_separates_overlapping_sheets() {
        let params = XpbdParams {
            self_collision: true,
            thickness: 0.02,
            ..XpbdParams::default()
        };
        let mut cloth = hanging_cloth(params);
        // Fold the free row onto the pinned row.
        let count = cloth.positions().len();
        for index in 20..count {
            let folded =
                cloth.positions()[index - 20] + DVec3::new(0.0, 0.0, 0.001);
            cloth.set_position(index as u32, folded).expect("valid");
        }
        for _ in 0..5 {
            cloth.step(&config());
        }
        let separated = (cloth.positions()[20] - cloth.positions()[0]).length();
        assert!(
            separated > 0.005,
            "self-collision did not separate: {separated}"
        );
    }

    #[test]
    fn dihedral_gradient_matches_finite_differences() {
        let a = DVec3::new(0.0, 0.0, 0.0);
        let b = DVec3::new(1.0, 0.1, 0.0);
        let c = DVec3::new(0.2, 0.9, 0.3);
        let d = DVec3::new(0.1, -0.8, -0.2);
        let (_, grads) = dihedral_angle_gradient(a, b, c, d).expect("valid");
        let points = [a, b, c, d];
        let eps = 1.0e-6;
        for index in 0..points.len() {
            for axis in 0..3 {
                let mut upper = points;
                upper[index] = shift(points[index], axis, eps);
                let mut lower = points;
                lower[index] = shift(points[index], axis, -eps);
                let angle_plus = dihedral_angle_gradient(
                    upper[0], upper[1], upper[2], upper[3],
                )
                .map(|(angle, _)| angle)
                .expect("valid");
                let angle_minus = dihedral_angle_gradient(
                    lower[0], lower[1], lower[2], lower[3],
                )
                .map(|(angle, _)| angle)
                .expect("valid");
                let numeric = (angle_plus - angle_minus) / (2.0 * eps);
                let analytic = grads[index].to_array()[axis];
                assert!(
                    (numeric - analytic).abs() < 1.0e-5,
                    "vertex {index} axis {axis}: {numeric} vs {analytic}"
                );
            }
        }
    }

    fn shift(point: DVec3, axis: usize, amount: f64) -> DVec3 {
        let mut array = point.to_array();
        array[axis] += amount;
        DVec3::from_array(array)
    }

    #[test]
    fn degenerate_bend_input_returns_none() {
        let a = DVec3::zero();
        assert!(dihedral_angle_gradient(a, a, a, a).is_none());
        assert!(
            dihedral_angle_gradient(
                a,
                DVec3::new(1.0, 0.0, 0.0),
                DVec3::new(2.0, 0.0, 0.0),
                DVec3::new(0.0, 1.0, 0.0)
            )
            .is_none()
        );
    }

    #[test]
    fn flat_sheet_has_zero_rest_angle() {
        let mesh = ClothMesh::grid(3, 3, 0.1, 0.01).expect("valid");
        let cloth = XpbdCloth::new(mesh, XpbdParams::default()).expect("valid");
        assert!(
            cloth
                .bend_constraints()
                .iter()
                .all(|b| b.rest_angle.abs() < 1e-12)
        );
    }
}
