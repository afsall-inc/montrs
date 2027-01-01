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

//! Contact manifolds: point/normal/depth constraints with persistent feature
//! ids for warm starting, penetration untangling and pinch handling.
//!
//! A manifold always points its normal from body A towards body B, and its
//! two bodies are identified by the caller (rigid bodies, shell fragments,
//! ...). Everything here is a pure function of its inputs; no state is kept
//! outside the manifold itself.

use crate::contact::predicates::Tolerance;
use montrs_math::{DVec3, sampling::orthonormal_basis};

/// Stable identifier for a contact feature.
///
/// The mix is an explicit integer hash so the same feature pair always
/// produces the same id on every platform.
pub fn feature_id(body_a: u32, body_b: u32, feature: u32) -> u32 {
    let mut h = 0x9E37_79B9_u32;
    for value in [body_a, body_b, feature] {
        h ^= value;
        h = h.wrapping_mul(0x85EB_CA6B);
        h ^= h >> 13;
    }
    h
}

/// One contact constraint point.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ContactPoint {
    /// Contact position in world space.
    pub position: DVec3,
    /// Unit normal pointing from body A to body B.
    pub normal: DVec3,
    /// Penetration depth; positive when the bodies overlap.
    pub depth: f64,
    /// Persistent feature id, used to match points across steps.
    pub id: u32,
    /// Accumulated normal impulse from the previous step (warm starting).
    pub normal_impulse: f64,
    /// Accumulated friction impulses along the manifold tangent frame.
    pub tangent_impulses: [f64; 2],
    /// Coulomb friction coefficient for this point.
    pub friction: f64,
    /// Restitution coefficient for this point.
    pub restitution: f64,
    /// `true` when the point is squeezed between two opposing contacts; the
    /// solver then applies no restitution and no positional bias.
    pub pinched: bool,
}

impl ContactPoint {
    /// Build a point with zeroed impulses.
    pub fn new(position: DVec3, normal: DVec3, depth: f64, id: u32) -> Self {
        Self {
            position,
            normal,
            depth,
            id,
            normal_impulse: 0.0,
            tangent_impulses: [0.0; 2],
            friction: 0.5,
            restitution: 0.0,
            pinched: false,
        }
    }
}

/// A set of contact points between two bodies.
#[derive(Clone, Debug, PartialEq)]
pub struct Manifold {
    /// Identifier of body A.
    pub body_a: u32,
    /// Identifier of body B.
    pub body_b: u32,
    /// Reference normal, pointing from A to B.
    pub normal: DVec3,
    /// Contact points.
    pub points: Vec<ContactPoint>,
}

impl Manifold {
    /// Build an empty manifold. Returns `None` when `normal` cannot be
    /// normalized.
    pub fn new(body_a: u32, body_b: u32, normal: DVec3) -> Option<Self> {
        let normal = normal.try_normalize()?;
        Some(Self {
            body_a,
            body_b,
            normal,
            points: Vec::new(),
        })
    }

    /// Canonical pair key, ordered so `(a, b)` and `(b, a)` coincide.
    pub fn key(&self) -> (u32, u32) {
        (self.body_a.min(self.body_b), self.body_a.max(self.body_b))
    }

    /// Append a point.
    pub fn push(&mut self, point: ContactPoint) -> &mut Self {
        self.points.push(point);
        self
    }

    /// Append a point built from position, depth and feature index.
    pub fn add_point(
        &mut self,
        position: DVec3,
        depth: f64,
        feature: u32,
    ) -> &mut Self {
        let id = feature_id(self.body_a, self.body_b, feature);
        self.points
            .push(ContactPoint::new(position, self.normal, depth, id));
        self
    }

    /// Orthonormal tangent frame of the reference normal.
    pub fn tangent_frame(&self) -> (DVec3, DVec3) {
        orthonormal_basis(self.normal)
    }

    /// `true` when the manifold carries no points.
    pub fn is_empty(&self) -> bool {
        self.points.is_empty()
    }

    /// Deepest penetration in the manifold; zero when empty.
    pub fn max_depth(&self) -> f64 {
        self.points.iter().fold(0.0, |acc, p| acc.max(p.depth))
    }

    /// Sum of the accumulated normal impulses.
    pub fn total_normal_impulse(&self) -> f64 {
        self.points.iter().map(|p| p.normal_impulse).sum()
    }

    /// Copy accumulated impulses from `previous` for every point whose
    /// feature id matches, or whose position is within `match_distance` of a
    /// previous point. Points without a match start at zero.
    pub fn warm_start(&mut self, previous: &Manifold, match_distance: f64) {
        let limit = match_distance * match_distance;
        for point in &mut self.points {
            let by_id = previous.points.iter().find(|p| p.id == point.id);
            let candidate = by_id.or_else(|| {
                previous
                    .points
                    .iter()
                    .filter(|p| {
                        (p.position - point.position).length_squared() <= limit
                    })
                    .min_by(|a, b| {
                        let da = (a.position - point.position).length_squared();
                        let db = (b.position - point.position).length_squared();
                        da.total_cmp(&db).then(a.id.cmp(&b.id))
                    })
            });
            if let Some(source) = candidate {
                point.normal_impulse = source.normal_impulse;
                point.tangent_impulses = source.tangent_impulses;
            } else {
                point.normal_impulse = 0.0;
                point.tangent_impulses = [0.0; 2];
            }
        }
    }

    /// Keep at most `max_points` points, preferring the deepest ones. The
    /// remaining points are re-ordered by id so the result is stable.
    pub fn reduce(&mut self, max_points: usize) {
        if max_points == 0 {
            self.points.clear();
            return;
        }
        if self.points.len() <= max_points {
            return;
        }
        self.points
            .sort_by(|a, b| b.depth.total_cmp(&a.depth).then(a.id.cmp(&b.id)));
        self.points.truncate(max_points);
        self.points.sort_by_key(|p| p.id);
    }

    /// Apply the penetration-recovery policy.
    ///
    /// Depths beyond `max_depth` are clamped (a tunnelling guard), and the
    /// excess over `slop` is partially pushed out along the normal. The
    /// manifold is modified in place; see [`UntangleReport`].
    pub fn untangle(&mut self, policy: &UntanglePolicy) -> UntangleReport {
        let mut report = UntangleReport::default();
        for point in &mut self.points {
            report.max_depth = report.max_depth.max(point.depth);
            if point.depth > policy.max_depth {
                point.depth = policy.max_depth;
                report.clamped += 1;
            }
            if point.depth > policy.slop {
                let excess = point.depth - policy.slop;
                let correction =
                    (excess * policy.recovery).min(policy.max_correction);
                point.position += point.normal * correction;
                point.depth -= correction;
                report.corrected += 1;
                report.recovered_depth += correction;
            }
        }
        report
    }
}

/// Penetration-recovery policy for [`Manifold::untangle`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UntanglePolicy {
    /// Penetration left untouched, so resting contacts stay stable.
    pub slop: f64,
    /// Depths above this are clamped before recovery.
    pub max_depth: f64,
    /// Fraction of the excess over `slop` recovered in one call, in `[0, 1]`.
    pub recovery: f64,
    /// Largest correction applied to a single point.
    pub max_correction: f64,
}

impl Default for UntanglePolicy {
    fn default() -> Self {
        Self {
            slop: 0.005,
            max_depth: 0.25,
            recovery: 0.2,
            max_correction: 0.05,
        }
    }
}

impl UntanglePolicy {
    /// `true` when every field is finite, non-negative and `recovery` does
    /// not exceed one.
    pub fn is_valid(&self) -> bool {
        self.slop.is_finite()
            && self.max_depth.is_finite()
            && self.recovery.is_finite()
            && self.max_correction.is_finite()
            && self.slop >= 0.0
            && self.max_depth >= 0.0
            && self.max_correction >= 0.0
            && self.recovery >= 0.0
            && self.recovery <= 1.0
    }
}

/// What [`Manifold::untangle`] did.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct UntangleReport {
    /// Number of points whose depth was clamped to `max_depth`.
    pub clamped: usize,
    /// Number of points that were pushed out.
    pub corrected: usize,
    /// Total depth recovered.
    pub recovered_depth: f64,
    /// Deepest penetration seen before recovery.
    pub max_depth: f64,
}

/// A pair of opposing contacts squeezing the same region.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pinch {
    /// Index of the first manifold.
    pub manifold_a: usize,
    /// Index of the point in the first manifold.
    pub index_a: usize,
    /// Index of the second manifold.
    pub manifold_b: usize,
    /// Index of the point in the second manifold.
    pub index_b: usize,
    /// Midpoint of the two contact positions.
    pub point: DVec3,
    /// How opposed the two normals are, in `[cos_threshold, 1]`.
    pub squeeze: f64,
}

/// Find contacts that squeeze a shared body from opposite sides.
///
/// Two points pinch when their manifolds share a body, their normals oppose
/// (`dot <= -cos_threshold`) and their positions are within `distance`.
/// Results are returned in a deterministic order.
pub fn detect_pinches(
    manifolds: &[Manifold],
    distance: f64,
    cos_threshold: f64,
) -> Vec<Pinch> {
    let limit = distance * distance;
    let mut out = Vec::new();
    for i in 0..manifolds.len() {
        for j in (i + 1)..manifolds.len() {
            let (a, b) = (&manifolds[i], &manifolds[j]);
            let shares_body = a.body_a == b.body_a
                || a.body_a == b.body_b
                || a.body_b == b.body_a
                || a.body_b == b.body_b;
            if !shares_body {
                continue;
            }
            for (ia, pa) in a.points.iter().enumerate() {
                for (ib, pb) in b.points.iter().enumerate() {
                    let dot = pa.normal.dot(pb.normal);
                    if dot > -cos_threshold {
                        continue;
                    }
                    if (pa.position - pb.position).length_squared() > limit {
                        continue;
                    }
                    out.push(Pinch {
                        manifold_a: i,
                        index_a: ia,
                        manifold_b: j,
                        index_b: ib,
                        point: (pa.position + pb.position) * 0.5,
                        squeeze: -dot,
                    });
                }
            }
        }
    }
    out
}

/// Apply the pinch policy: pinched points lose their restitution and are
/// flagged so the solver can drop their positional bias.
pub fn soften_pinches(manifolds: &mut [Manifold], pinches: &[Pinch]) {
    for pinch in pinches {
        for (manifold, index) in [
            (pinch.manifold_a, pinch.index_a),
            (pinch.manifold_b, pinch.index_b),
        ] {
            if let Some(point) = manifolds
                .get_mut(manifold)
                .and_then(|m| m.points.get_mut(index))
            {
                point.pinched = true;
                point.restitution = 0.0;
            }
        }
    }
}

/// Clip a convex polygon against the half space
/// `(p - plane_point) . plane_normal <= 0`.
///
/// Used by the face-clipping narrowphase. The result preserves the input
/// winding; a degenerate plane normal yields the input unchanged.
pub fn clip_polygon(
    points: &[DVec3],
    plane_point: DVec3,
    plane_normal: DVec3,
) -> Vec<DVec3> {
    let Some(normal) = plane_normal.try_normalize() else {
        return points.to_vec();
    };
    let mut out = Vec::with_capacity(points.len() + 2);
    for index in 0..points.len() {
        let current = points[index];
        let next = points[(index + 1) % points.len()];
        let d_current = normal.dot(current - plane_point);
        let d_next = normal.dot(next - plane_point);
        if d_current <= 0.0 {
            out.push(current);
        }
        if (d_current < 0.0 && d_next > 0.0)
            || (d_current > 0.0 && d_next < 0.0)
        {
            let t = d_current / (d_current - d_next);
            out.push(current + (next - current) * t);
        }
    }
    out
}

/// Tolerance used when comparing contact depths and positions.
pub const CONTACT_TOLERANCE: Tolerance = Tolerance {
    absolute: 1e-9,
    relative: 1e-9,
};

#[cfg(test)]
mod tests {
    use super::*;

    fn manifold() -> Manifold {
        let mut m =
            Manifold::new(1, 2, DVec3::new(0.0, 1.0, 0.0)).expect("normal");
        m.add_point(DVec3::new(0.0, 0.0, 0.0), 0.02, 0);
        m.add_point(DVec3::new(1.0, 0.0, 0.0), 0.05, 1);
        m
    }

    #[test]
    fn feature_ids_are_stable_and_distinct() {
        assert_eq!(feature_id(1, 2, 0), feature_id(1, 2, 0));
        assert_ne!(feature_id(1, 2, 0), feature_id(1, 2, 1));
        assert_ne!(feature_id(1, 2, 0), feature_id(2, 1, 0));
    }

    #[test]
    fn degenerate_normal_is_rejected() {
        assert!(Manifold::new(1, 2, DVec3::zero()).is_none());
        assert!(Manifold::new(1, 2, DVec3::new(f64::NAN, 0.0, 0.0)).is_none());
    }

    #[test]
    fn key_is_symmetric() {
        let a = Manifold::new(3, 1, DVec3::new(0.0, 1.0, 0.0)).unwrap();
        let b = Manifold::new(1, 3, DVec3::new(0.0, 1.0, 0.0)).unwrap();
        assert_eq!(a.key(), b.key());
        assert_eq!(a.key(), (1, 3));
    }

    #[test]
    fn warm_start_matches_by_id_then_position() {
        let mut previous = manifold();
        previous.points[0].normal_impulse = 3.0;
        previous.points[1].normal_impulse = 4.0;

        let mut next = manifold();
        next.warm_start(&previous, 0.1);
        assert_eq!(next.points[0].normal_impulse, 3.0);
        assert_eq!(next.points[1].normal_impulse, 4.0);

        // A new id at a known position still matches by proximity.
        let mut moved = manifold();
        moved.points[0].id = 999;
        moved.points[0].position = DVec3::new(0.01, 0.0, 0.0);
        moved.warm_start(&previous, 0.1);
        assert_eq!(moved.points[0].normal_impulse, 3.0);

        // A far away point starts cold.
        let mut cold = manifold();
        cold.points[0].id = 12345;
        cold.points[0].position = DVec3::new(50.0, 0.0, 0.0);
        cold.warm_start(&previous, 0.1);
        assert_eq!(cold.points[0].normal_impulse, 0.0);
    }

    #[test]
    fn reduce_keeps_the_deepest_points() {
        let mut m = Manifold::new(1, 2, DVec3::new(0.0, 1.0, 0.0)).unwrap();
        for (index, depth) in [0.01, 0.05, 0.03, 0.09].into_iter().enumerate() {
            m.add_point(
                DVec3::new(index as f64, 0.0, 0.0),
                depth,
                index as u32,
            );
        }
        m.reduce(2);
        assert_eq!(m.points.len(), 2);
        assert_eq!(m.max_depth(), 0.09);
        // Ordering is by id, so the result is stable.
        let mut ids: Vec<u32> = m.points.iter().map(|p| p.id).collect();
        ids.sort_unstable();
        assert_eq!(ids, m.points.iter().map(|p| p.id).collect::<Vec<_>>());
        m.reduce(0);
        assert!(m.is_empty());
    }

    #[test]
    fn untangle_clamps_and_recovers() {
        let policy = UntanglePolicy {
            slop: 0.01,
            max_depth: 0.1,
            recovery: 0.5,
            max_correction: 1.0,
        };
        assert!(policy.is_valid());
        let mut m = Manifold::new(1, 2, DVec3::new(0.0, 1.0, 0.0)).unwrap();
        m.add_point(DVec3::zero(), 0.5, 0);
        m.add_point(DVec3::new(1.0, 0.0, 0.0), 0.005, 1);
        let report = m.untangle(&policy);
        assert_eq!(report.clamped, 1);
        assert_eq!(report.corrected, 1);
        assert!(report.max_depth >= 0.5);
        assert!(m.points[0].depth < 0.1);
        assert!(m.points[0].position.y > 0.0);
        assert_eq!(m.points[1].depth, 0.005);

        let invalid = UntanglePolicy {
            recovery: 2.0,
            ..UntanglePolicy::default()
        };
        assert!(!invalid.is_valid());
    }

    #[test]
    fn pinch_detection_and_softening() {
        let mut a = Manifold::new(1, 2, DVec3::new(0.0, 1.0, 0.0)).unwrap();
        a.add_point(DVec3::zero(), 0.01, 0);
        a.points[0].restitution = 0.5;
        let mut b = Manifold::new(3, 1, DVec3::new(0.0, -1.0, 0.0)).unwrap();
        b.add_point(DVec3::new(0.01, 0.0, 0.0), 0.02, 0);
        b.points[0].restitution = 0.5;
        let mut c = Manifold::new(4, 5, DVec3::new(1.0, 0.0, 0.0)).unwrap();
        c.add_point(DVec3::zero(), 0.01, 0);

        let manifolds = vec![a, b, c];
        let pinches = detect_pinches(&manifolds, 0.1, 0.9);
        assert_eq!(pinches.len(), 1);
        assert!(pinches[0].squeeze > 0.9);

        let mut mutable = manifolds.clone();
        soften_pinches(&mut mutable, &pinches);
        assert!(mutable[0].points[0].pinched);
        assert_eq!(mutable[0].points[0].restitution, 0.0);
        assert!(mutable[1].points[0].pinched);
        assert!(!mutable[2].points[0].pinched);

        // Manifolds that share no body never pinch.
        assert!(
            detect_pinches(
                &[manifolds[0].clone(), manifolds[2].clone()],
                0.1,
                0.9
            )
            .is_empty()
        );
    }

    #[test]
    fn polygon_clipping_keeps_winding() {
        let square = [
            DVec3::new(-1.0, -1.0, 0.0),
            DVec3::new(1.0, -1.0, 0.0),
            DVec3::new(1.0, 1.0, 0.0),
            DVec3::new(-1.0, 1.0, 0.0),
        ];
        let clipped =
            clip_polygon(&square, DVec3::zero(), DVec3::new(1.0, 0.0, 0.0));
        assert_eq!(clipped.len(), 4);
        assert!(clipped.iter().all(|p| p.x <= 1e-12));
        let empty = clip_polygon(
            &square,
            DVec3::new(-5.0, 0.0, 0.0),
            DVec3::new(1.0, 0.0, 0.0),
        );
        assert!(empty.is_empty());
        let unchanged = clip_polygon(&square, DVec3::zero(), DVec3::zero());
        assert_eq!(unchanged.len(), 4);
    }
}
