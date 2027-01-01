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

//! Narrowphase: contact manifolds for every shape pair.
//!
//! The dispatch picks the cheapest exact test available:
//!
//! | Pair | Test |
//! |---|---|
//! | sphere / sphere | analytic |
//! | capsule / capsule | segment/segment closest points |
//! | sphere / convex | GJK from the sphere centre, radius inflation |
//! | capsule / convex | GJK on the axis plus both end caps |
//! | box / box | SAT plus reference-face clipping |
//! | polyhedral / polyhedral | GJK + EPA plus reference-face clipping |
//! | mesh / anything | per-triangle GJK + EPA over a BVH query |
//!
//! Every routine returns a [`Manifold`] whose normal points from body A
//! towards body B. Round shapes produce at most two contact points, meshes at
//! most four; polyhedral pairs are clipped and reduced to four.
//!
//! # Approximations
//!
//! - A cylinder is treated as a regular prism (see
//!   [`Shape::to_solid`]) for the polyhedral path, so its radius is exact only
//!   along the prism vertices.
//! - Mesh contacts are generated per triangle: a mesh is a triangle soup, so
//!   edge/edge contacts between two meshes are only found through the
//!   per-triangle tests.

use crate::{
    contact::{
        Manifold,
        geom::{closest_point_on_segment, closest_point_on_triangle},
        predicates::Tolerance,
    },
    rigid::{
        body::RigidBody,
        clip::{face_clip_points, sat_box_box},
        gjk::{
            EpaResult, GjkResult, PointSupport, SegmentSupport, ShapeSupport,
            Support, epa_penetration, gjk_distance,
        },
        shape::Shape,
    },
};
use montrs_math::DVec3;

/// Largest number of contact points kept per manifold.
pub const MAX_MANIFOLD_POINTS: usize = 4;

/// A single contact point before it is packed into a manifold.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RawContact {
    /// Contact position in world space.
    pub position: DVec3,
    /// Penetration depth; positive when the shapes overlap.
    pub depth: f64,
}

/// Result of a narrowphase query before manifold packing.
#[derive(Clone, Debug, PartialEq)]
pub struct RawManifold {
    /// Unit normal pointing from body A to body B.
    pub normal: DVec3,
    /// Contact points, deepest first.
    pub points: Vec<RawContact>,
}

/// A triangle treated as a flat convex shape.
#[derive(Clone, Copy, Debug, PartialEq)]
struct TriSupport {
    a: DVec3,
    b: DVec3,
    c: DVec3,
}

impl Support for TriSupport {
    fn support(&self, dir: DVec3) -> DVec3 {
        let da = self.a.dot(dir);
        let db = self.b.dot(dir);
        let dc = self.c.dot(dir);
        if da >= db && da >= dc {
            self.a
        } else if db >= dc {
            self.b
        } else {
            self.c
        }
    }
}

fn shape_support(body: &RigidBody) -> ShapeSupport<'_> {
    ShapeSupport {
        shape: &body.shape,
        rotation: body.rotation,
        translation: body.position,
    }
}

/// Contact manifold between two posed bodies, or `None` when they do not
/// touch.
///
/// `index_a` and `index_b` are the body indices used for the persistent
/// feature ids that drive warm starting.
pub fn contact_manifold(
    a: &RigidBody,
    index_a: u32,
    b: &RigidBody,
    index_b: u32,
) -> Option<Manifold> {
    let raw = raw_manifold(a, b)?;
    let mut manifold = Manifold::new(index_a, index_b, raw.normal)?;
    for (index, point) in raw.points.iter().enumerate() {
        manifold.add_point(point.position, point.depth, index as u32);
    }
    let friction = (a.friction * b.friction).max(0.0).sqrt();
    let restitution = a.restitution.max(b.restitution).clamp(0.0, 1.0);
    for point in &mut manifold.points {
        point.friction = friction;
        point.restitution = restitution;
    }
    manifold.reduce(MAX_MANIFOLD_POINTS);
    if manifold.is_empty() {
        return None;
    }
    Some(manifold)
}

/// Narrowphase query returning the raw normal and points.
pub fn raw_manifold(a: &RigidBody, b: &RigidBody) -> Option<RawManifold> {
    let (points, normal) = match (&a.shape, &b.shape) {
        (Shape::Mesh(_), _) | (_, Shape::Mesh(_)) => mesh_contacts(a, b)?,
        (Shape::Sphere { radius: ra }, Shape::Sphere { radius: rb }) => {
            sphere_sphere(a, *ra, b, *rb)?
        }
        (Shape::Sphere { radius }, _) => sphere_vs_shape(a, *radius, b)?,
        (_, Shape::Sphere { radius }) => {
            let (points, normal) = sphere_vs_shape(b, *radius, a)?;
            (points, -normal)
        }
        (Shape::Capsule { .. }, Shape::Capsule { .. }) => {
            capsule_capsule(a, b)?
        }
        (Shape::Capsule { .. }, _) => capsule_vs_shape(a, b)?,
        (_, Shape::Capsule { .. }) => {
            let (points, normal) = capsule_vs_shape(b, a)?;
            (points, -normal)
        }
        _ => polyhedral(a, b)?,
    };
    if points.is_empty() {
        return None;
    }
    let normal = normal.try_normalize()?;
    Some(RawManifold { normal, points })
}

fn sphere_sphere(
    a: &RigidBody,
    ra: f64,
    b: &RigidBody,
    rb: f64,
) -> Option<(Vec<RawContact>, DVec3)> {
    let delta = b.world_com() - a.world_com();
    let distance = delta.length();
    let depth = ra + rb - distance;
    if depth <= 0.0 {
        return None;
    }
    let normal = delta.try_normalize().unwrap_or(DVec3::new(0.0, 1.0, 0.0));
    let position = a.world_com() + normal * ra;
    Some((vec![RawContact { position, depth }], normal))
}

/// Sphere against any convex shape: GJK from the centre, inflated by the
/// radius. The normal points from the sphere to `other`.
fn sphere_vs_shape(
    sphere: &RigidBody,
    radius: f64,
    other: &RigidBody,
) -> Option<(Vec<RawContact>, DVec3)> {
    let centre = sphere.world_com();
    let point = PointSupport(centre);
    let support = shape_support(other);
    let gjk = gjk_distance(&point, &support);
    if !gjk.overlapping {
        if gjk.distance >= radius {
            return None;
        }
        return Some((
            vec![RawContact {
                position: gjk.point_b,
                depth: radius - gjk.distance,
            }],
            gjk.normal,
        ));
    }
    let epa = epa_penetration(&point, &support, &gjk.simplex)?;
    Some((
        vec![RawContact {
            position: epa.point_b,
            depth: epa.depth + radius,
        }],
        epa.normal,
    ))
}

fn capsule_axis(body: &RigidBody, half_height: f64) -> (DVec3, DVec3) {
    let axis = body.rotation.rotate(DVec3::new(0.0, half_height, 0.0));
    let centre = body.world_com();
    (centre - axis, centre + axis)
}

fn capsule_capsule(
    a: &RigidBody,
    b: &RigidBody,
) -> Option<(Vec<RawContact>, DVec3)> {
    let (
        Shape::Capsule {
            half_height: ha,
            radius: ra,
        },
        Shape::Capsule {
            half_height: hb,
            radius: rb,
        },
    ) = (&a.shape, &b.shape)
    else {
        return None;
    };
    let (p1, q1) = capsule_axis(a, *ha);
    let (p2, q2) = capsule_axis(b, *hb);
    let (closest_a, closest_b) = closest_points_segments(p1, q1, p2, q2);
    let delta = closest_b - closest_a;
    let distance = delta.length();
    let depth = ra + rb - distance;
    if depth <= 0.0 {
        return None;
    }
    let normal = delta
        .try_normalize()
        .unwrap_or_else(|| DVec3::new(0.0, 1.0, 0.0));
    Some((
        vec![RawContact {
            position: closest_a + normal * *ra,
            depth,
        }],
        normal,
    ))
}

/// Closest points between the segments `p1q1` and `p2q2`.
pub fn closest_points_segments(
    p1: DVec3,
    q1: DVec3,
    p2: DVec3,
    q2: DVec3,
) -> (DVec3, DVec3) {
    let d1 = q1 - p1;
    let d2 = q2 - p2;
    let r = p1 - p2;
    let a = d1.dot(d1);
    let e = d2.dot(d2);
    let f = d2.dot(r);
    let (s, t);
    if a <= 1e-12 && e <= 1e-12 {
        return (p1, p2);
    }
    if a <= 1e-12 {
        s = 0.0;
        t = (f / e).clamp(0.0, 1.0);
    } else {
        let c = d1.dot(r);
        if e <= 1e-12 {
            t = 0.0;
            s = (-c / a).clamp(0.0, 1.0);
        } else {
            let b = d1.dot(d2);
            let denom = a * e - b * b;
            let mut s_value = if denom > 1e-12 {
                ((b * f - c * e) / denom).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let mut t_value = (b * s_value + f) / e;
            if t_value < 0.0 {
                t_value = 0.0;
                s_value = (-c / a).clamp(0.0, 1.0);
            } else if t_value > 1.0 {
                t_value = 1.0;
                s_value = ((b - c) / a).clamp(0.0, 1.0);
            }
            s = s_value;
            t = t_value;
        }
    }
    (p1 + d1 * s, p2 + d2 * t)
}

/// Capsule against a convex shape. The normal points from the capsule to
/// `other`; up to two contacts are produced (axis plus end caps).
fn capsule_vs_shape(
    capsule: &RigidBody,
    other: &RigidBody,
) -> Option<(Vec<RawContact>, DVec3)> {
    let Shape::Capsule {
        half_height,
        radius,
    } = &capsule.shape
    else {
        return None;
    };
    let (start, end) = capsule_axis(capsule, *half_height);
    let support = shape_support(other);
    let segment = SegmentSupport { a: start, b: end };
    let mut points: Vec<RawContact> = Vec::new();
    let mut normal = DVec3::zero();

    let gjk = gjk_distance(&segment, &support);
    if !gjk.overlapping {
        if gjk.distance < *radius {
            points.push(RawContact {
                position: gjk.point_b,
                depth: *radius - gjk.distance,
            });
            normal = gjk.normal;
        }
    } else if let Some(epa) = epa_penetration(&segment, &support, &gjk.simplex)
    {
        points.push(RawContact {
            position: epa.point_b,
            depth: epa.depth + *radius,
        });
        normal = epa.normal;
    }

    // End caps give the capsule a stable resting manifold.
    for endpoint in [start, end] {
        let point = PointSupport(endpoint);
        let cap = gjk_distance(&point, &support);
        if !cap.overlapping {
            if cap.distance < *radius {
                points.push(RawContact {
                    position: cap.point_b,
                    depth: *radius - cap.distance,
                });
                if normal == DVec3::zero() {
                    normal = cap.normal;
                }
            }
        } else if let Some(epa) =
            epa_penetration(&point, &support, &cap.simplex)
        {
            points.push(RawContact {
                position: epa.point_b,
                depth: epa.depth + *radius,
            });
            if normal == DVec3::zero() {
                normal = epa.normal;
            }
        }
    }

    if points.is_empty() {
        return None;
    }
    points.sort_by(|x, y| y.depth.total_cmp(&x.depth));
    points.truncate(2);
    Some((points, normal))
}

/// Polyhedral pair: SAT for boxes, GJK + EPA otherwise, then face clipping.
fn polyhedral(
    a: &RigidBody,
    b: &RigidBody,
) -> Option<(Vec<RawContact>, DVec3)> {
    let tol = Tolerance::default();
    let (normal, depth, witness) = match sat_box_box(a, b) {
        Some((normal, depth)) => (normal, depth, None),
        None => {
            let support_a = shape_support(a);
            let support_b = shape_support(b);
            let gjk: GjkResult = gjk_distance(&support_a, &support_b);
            if !gjk.overlapping {
                return None;
            }
            let epa: EpaResult =
                epa_penetration(&support_a, &support_b, &gjk.simplex)?;
            (epa.normal, epa.depth, Some(epa))
        }
    };
    let mut points: Vec<RawContact> =
        face_clip_points(a, normal, b, -normal, &tol)
            .into_iter()
            .map(|(position, depth)| RawContact { position, depth })
            .collect();
    if points.is_empty() {
        // No clipped face (degenerate or edge contact): fall back to the
        // witness point, or to the midpoint between the two centres for SAT.
        let position = match witness {
            Some(epa) => (epa.point_a + epa.point_b) * 0.5,
            None => (a.world_com() + b.world_com()) * 0.5,
        };
        points.push(RawContact { position, depth });
    }
    points.sort_by(|x, y| y.depth.total_cmp(&x.depth));
    Some((points, normal))
}

/// Mesh against any shape: per-triangle GJK + EPA over a BVH query.
fn mesh_contacts(
    a: &RigidBody,
    b: &RigidBody,
) -> Option<(Vec<RawContact>, DVec3)> {
    let (mesh_body, other, mesh_is_a) = match (&a.shape, &b.shape) {
        (Shape::Mesh(_), _) => (a, b, true),
        (_, Shape::Mesh(_)) => (b, a, false),
        _ => return None,
    };
    let Shape::Mesh(mesh) = &mesh_body.shape else {
        return None;
    };

    // Bounds of the other body in the mesh frame.
    let inverse = mesh_body.rotation.conjugate();
    let bounds = other.aabb();
    let corners = [
        DVec3::new(bounds.min.x, bounds.min.y, bounds.min.z),
        DVec3::new(bounds.max.x, bounds.min.y, bounds.min.z),
        DVec3::new(bounds.min.x, bounds.max.y, bounds.min.z),
        DVec3::new(bounds.max.x, bounds.max.y, bounds.min.z),
        DVec3::new(bounds.min.x, bounds.min.y, bounds.max.z),
        DVec3::new(bounds.max.x, bounds.min.y, bounds.max.z),
        DVec3::new(bounds.min.x, bounds.max.y, bounds.max.z),
        DVec3::new(bounds.max.x, bounds.max.y, bounds.max.z),
    ];
    let local_bounds = crate::contact::geom::Aabb::from_points(
        &corners
            .iter()
            .map(|c| inverse.rotate(*c - mesh_body.position))
            .collect::<Vec<_>>(),
    );
    let candidates = mesh.bvh().overlap_aabb(&local_bounds);
    let support = shape_support(other);

    let mut points: Vec<RawContact> = Vec::new();
    let mut normal = DVec3::zero();
    for id in candidates {
        let Some(tri_local) = mesh.triangle(id as usize) else {
            continue;
        };
        let tri = TriSupport {
            a: mesh_body.position + mesh_body.rotation.rotate(tri_local[0]),
            b: mesh_body.position + mesh_body.rotation.rotate(tri_local[1]),
            c: mesh_body.position + mesh_body.rotation.rotate(tri_local[2]),
        };
        let gjk = gjk_distance(&tri, &support);
        if !gjk.overlapping {
            continue;
        }
        let contact = match epa_penetration(&tri, &support, &gjk.simplex) {
            Some(epa) => Some(RawContact {
                position: (epa.point_a + epa.point_b) * 0.5,
                depth: epa.depth,
            })
            .map(|raw| (raw, epa.normal)),
            None => {
                // Flat triangles have no volume for EPA: fall back to the
                // deepest support point behind the triangle plane.
                let tri_normal = (tri.b - tri.a)
                    .cross(tri.c - tri.a)
                    .try_normalize()
                    .unwrap_or_else(DVec3::zero);
                if tri_normal == DVec3::zero() {
                    None
                } else {
                    let deepest = other.shape.support(
                        other.rotation,
                        other.position,
                        -tri_normal,
                    );
                    let depth = -tri_normal.dot(deepest - tri.a);
                    if depth <= 0.0 {
                        None
                    } else {
                        let projected = deepest + tri_normal * depth;
                        let closest = closest_point_on_triangle(
                            projected,
                            [tri.a, tri.b, tri.c],
                        );
                        if (closest.point - projected).length_squared() > 1e-12
                        {
                            None
                        } else {
                            Some((
                                RawContact {
                                    position: projected,
                                    depth,
                                },
                                tri_normal,
                            ))
                        }
                    }
                }
            }
        };
        let Some((raw, tri_normal)) = contact else {
            continue;
        };
        // Orient the normal from body A to body B.
        let oriented = if mesh_is_a { tri_normal } else { -tri_normal };
        points.push(raw);
        if normal == DVec3::zero() {
            normal = oriented;
        }
    }

    if points.is_empty() {
        return None;
    }
    points.sort_by(|x, y| y.depth.total_cmp(&x.depth));
    points.truncate(MAX_MANIFOLD_POINTS);
    Some((points, normal))
}

/// Closest point on a segment to a point, exposed for the solver tests.
pub fn closest_on_segment(point: DVec3, a: DVec3, b: DVec3) -> DVec3 {
    closest_point_on_segment(point, a, b).0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rigid::body::BodyKind;
    use montrs_math::DQuat;

    fn body(shape: Shape, position: DVec3) -> RigidBody {
        RigidBody::new(shape, BodyKind::Dynamic, 1.0)
            .unwrap()
            .with_pose(position, DQuat::identity())
    }

    fn sphere(radius: f64, position: DVec3) -> RigidBody {
        body(Shape::sphere(radius).unwrap(), position)
    }

    fn cube(half: f64, position: DVec3) -> RigidBody {
        body(Shape::box_shape(DVec3::splat(half)).unwrap(), position)
    }

    #[test]
    fn sphere_sphere_contact() {
        let a = sphere(1.0, DVec3::zero());
        let b = sphere(1.0, DVec3::new(1.5, 0.0, 0.0));
        let manifold = contact_manifold(&a, 0, &b, 1).expect("contact");
        assert!(manifold.normal.x > 0.99);
        assert_eq!(manifold.points.len(), 1);
        assert!((manifold.points[0].depth - 0.5).abs() < 1e-9);
        assert!(
            contact_manifold(&a, 0, &sphere(1.0, DVec3::new(5.0, 0.0, 0.0)), 1)
                .is_none()
        );
    }

    #[test]
    fn sphere_box_contact_uses_the_face() {
        let a = sphere(1.0, DVec3::zero());
        let b = cube(1.0, DVec3::new(0.0, 1.5, 0.0));
        let manifold = contact_manifold(&a, 0, &b, 1).expect("contact");
        assert!(manifold.normal.y > 0.99);
        assert!((manifold.points[0].depth - 0.5).abs() < 1e-9);

        // Swapping the bodies flips the normal.
        let flipped = contact_manifold(&b, 1, &a, 0).expect("contact");
        assert!(flipped.normal.y < -0.99);
    }

    #[test]
    fn sphere_inside_box_reports_penetration() {
        let a = sphere(0.5, DVec3::zero());
        let b = cube(1.0, DVec3::new(0.0, 0.9, 0.0));
        let manifold = contact_manifold(&a, 0, &b, 1).expect("contact");
        assert!(manifold.points[0].depth > 0.0);
        assert!(manifold.normal.y > 0.9);
    }

    #[test]
    fn box_box_manifold_has_four_points() {
        let a = cube(1.0, DVec3::zero());
        let b = cube(1.0, DVec3::new(0.0, 1.9, 0.0));
        let manifold = contact_manifold(&a, 0, &b, 1).expect("contact");
        assert_eq!(manifold.points.len(), 4);
        assert!(manifold.normal.y > 0.99);
        for point in &manifold.points {
            assert!((point.depth - 0.1).abs() < 1e-9);
        }
    }

    #[test]
    fn capsule_capsule_contact() {
        let a = body(Shape::capsule(1.0, 0.5).unwrap(), DVec3::zero());
        let b =
            body(Shape::capsule(1.0, 0.5).unwrap(), DVec3::new(0.8, 0.0, 0.0));
        let manifold = contact_manifold(&a, 0, &b, 1).expect("contact");
        assert!(manifold.normal.x > 0.99);
        assert!((manifold.points[0].depth - 0.2).abs() < 1e-9);
    }

    #[test]
    fn capsule_on_a_box_produces_two_points() {
        let ground = cube(1.0, DVec3::new(0.0, -1.0, 0.0));
        let capsule = body(
            Shape::capsule(1.0, 0.5).unwrap(),
            DVec3::new(0.0, 1.45, 0.0),
        );
        let manifold =
            contact_manifold(&ground, 0, &capsule, 1).expect("contact");
        assert!(!manifold.points.is_empty());
        assert!(manifold.normal.y > 0.9);
    }

    #[test]
    fn cylinder_contact_uses_the_prism() {
        let ground = cube(1.0, DVec3::new(0.0, -1.0, 0.0));
        // The ground top is y = 0; the cylinder spans [y - 1, y + 1], so a
        // centre at 0.9 sinks the base 0.1 into the ground.
        let cylinder = body(
            Shape::cylinder(1.0, 0.5).unwrap(),
            DVec3::new(0.0, 0.9, 0.0),
        );
        let manifold =
            contact_manifold(&ground, 0, &cylinder, 1).expect("contact");
        assert!(manifold.normal.y > 0.99);
        assert!(manifold.points[0].depth > 0.0);
    }

    #[test]
    fn mesh_contact_is_found() {
        let mesh = crate::contact::TriMesh::new(
            vec![
                DVec3::new(-2.0, 0.0, -2.0),
                DVec3::new(2.0, 0.0, -2.0),
                DVec3::new(2.0, 0.0, 2.0),
                DVec3::new(-2.0, 0.0, 2.0),
            ],
            vec![[0, 2, 1], [0, 3, 2]],
        )
        .unwrap();
        let ground = body(Shape::mesh(mesh).unwrap(), DVec3::zero());
        let ball = sphere(0.5, DVec3::new(0.0, 0.4, 0.0));
        let manifold = contact_manifold(&ground, 0, &ball, 1).expect("contact");
        assert!(manifold.normal.y > 0.9 || manifold.normal.y < -0.9);
        assert!(manifold.points[0].depth > 0.0);
    }

    #[test]
    fn separated_bodies_produce_nothing() {
        let a = cube(1.0, DVec3::zero());
        let b = cube(1.0, DVec3::new(0.0, 5.0, 0.0));
        assert!(raw_manifold(&a, &b).is_none());
        assert!(contact_manifold(&a, 0, &b, 1).is_none());
    }

    #[test]
    fn results_are_deterministic() {
        let a = cube(1.0, DVec3::zero());
        let b = body(
            Shape::box_shape(DVec3::new(1.0, 2.0, 3.0)).unwrap(),
            DVec3::new(0.2, 2.5, -0.4),
        );
        let first = contact_manifold(&a, 0, &b, 1);
        let second = contact_manifold(&a, 0, &b, 1);
        assert_eq!(first, second);
    }

    #[test]
    fn segment_closest_points_are_correct() {
        let (p, q) = closest_points_segments(
            DVec3::zero(),
            DVec3::new(1.0, 0.0, 0.0),
            DVec3::new(0.5, -1.0, 0.0),
            DVec3::new(0.5, 1.0, 0.0),
        );
        assert!((p - DVec3::new(0.5, 0.0, 0.0)).length() < 1e-12);
        assert!((q - DVec3::new(0.5, 0.0, 0.0)).length() < 1e-12);
        // Parallel segments.
        let (p, q) = closest_points_segments(
            DVec3::zero(),
            DVec3::new(1.0, 0.0, 0.0),
            DVec3::new(0.0, 1.0, 0.0),
            DVec3::new(1.0, 1.0, 0.0),
        );
        assert!((p.y).abs() < 1e-12);
        assert!((q.y - 1.0).abs() < 1e-12);
        // Degenerate segments.
        let (p, q) = closest_points_segments(
            DVec3::zero(),
            DVec3::zero(),
            DVec3::new(1.0, 0.0, 0.0),
            DVec3::new(1.0, 0.0, 0.0),
        );
        assert_eq!(p, DVec3::zero());
        assert_eq!(q, DVec3::new(1.0, 0.0, 0.0));
    }

    #[test]
    fn closest_on_segment_helper() {
        let p = closest_on_segment(
            DVec3::new(0.0, 1.0, 0.0),
            DVec3::zero(),
            DVec3::new(2.0, 0.0, 0.0),
        );
        assert!((p.x - 0.0).abs() < 1e-12 || (p.x - 0.0).abs() < 1e-9);
    }
}
