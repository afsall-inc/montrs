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

//! Deterministic bounding volume hierarchy over triangles and points.
//!
//! The tree is built with a binned surface-area heuristic on a fixed bucket
//! count, falling back to a median split when the heuristic cannot separate
//! the primitives. Every decision (axis choice, bucket boundaries, partition
//! order, traversal order) is a pure function of the input array, so the same
//! primitives always produce the same tree and the same query results.
//!
//! Query results are returned in a canonical order (by distance then
//! primitive id, or by primitive id alone) so callers can hash them.

use crate::contact::{
    geom::{Aabb, closest_point_on_triangle},
    predicates::{Tolerance, ray_triangle},
};
use montrs_math::DVec3;

/// Maximum number of primitives stored in a leaf.
pub const LEAF_LIMIT: usize = 4;
/// Number of SAH buckets used when splitting an interior node.
pub const SAH_BUCKETS: usize = 16;
/// Depth after which the builder falls back to median splits, which bounds
/// the recursion depth and keeps the build stack-safe.
pub const MAX_SAH_DEPTH: u32 = 32;

/// Geometry stored for one primitive.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PrimShape {
    /// A triangle, wound counter-clockwise when seen from outside.
    Triangle([DVec3; 3]),
    /// A sphere-like point with an explicit radius.
    Point {
        /// Centre of the point.
        center: DVec3,
        /// Radius used by overlap and ray queries.
        radius: f64,
    },
}

/// One primitive handed to [`Bvh::build`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BvhPrim {
    /// Conservative bounds of the primitive.
    pub aabb: Aabb,
    /// Geometry of the primitive.
    pub shape: PrimShape,
}

impl BvhPrim {
    /// Primitive for a triangle.
    pub fn triangle(tri: [DVec3; 3]) -> Self {
        Self {
            aabb: Aabb::from_points(&tri),
            shape: PrimShape::Triangle(tri),
        }
    }

    /// Primitive for a point with a radius.
    pub fn point(center: DVec3, radius: f64) -> Self {
        let radius = if radius.is_finite() && radius > 0.0 {
            radius
        } else {
            0.0
        };
        Self {
            aabb: Aabb::from_point(center).expanded(radius),
            shape: PrimShape::Point { center, radius },
        }
    }
}

/// Nearest ray hit.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RayHit {
    /// Index of the primitive that was hit.
    pub prim: u32,
    /// Parameter along the ray direction.
    pub t: f64,
    /// Hit position.
    pub point: DVec3,
    /// Surface normal at the hit (triangle normal, or the direction from the
    /// point centre to the hit).
    pub normal: DVec3,
}

/// Result of [`Bvh::closest_point`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClosestPoint {
    /// Index of the closest primitive.
    pub prim: u32,
    /// Closest position on that primitive.
    pub point: DVec3,
    /// Distance from the query point.
    pub distance: f64,
    /// Barycentric coordinates on the triangle (zeros for point primitives).
    pub barycentric: [f64; 3],
}

#[derive(Clone, Copy, Debug)]
enum NodeKind {
    Leaf { start: u32, count: u32 },
    Inner { left: u32, right: u32 },
}

#[derive(Clone, Copy, Debug)]
struct Node {
    aabb: Aabb,
    kind: NodeKind,
}

/// A bounding volume hierarchy.
#[derive(Clone, Debug, Default)]
pub struct Bvh {
    nodes: Vec<Node>,
    /// Primitive ids in leaf order; leaves index into this permutation.
    order: Vec<u32>,
    prims: Vec<BvhPrim>,
    root: Option<u32>,
}

impl Bvh {
    /// Build a hierarchy over `prims`. An empty input yields an empty tree.
    pub fn build(prims: Vec<BvhPrim>) -> Self {
        let mut order: Vec<u32> = (0..prims.len() as u32).collect();
        let mut nodes = Vec::new();
        let root = if prims.is_empty() {
            None
        } else {
            Some(build_node(
                &prims,
                &mut order,
                0,
                prims.len(),
                &mut nodes,
                0,
            ))
        };
        Self {
            nodes,
            order,
            prims,
            root,
        }
    }

    /// Build a hierarchy over a triangle list.
    pub fn from_triangles(triangles: &[[DVec3; 3]]) -> Self {
        Self::build(triangles.iter().map(|t| BvhPrim::triangle(*t)).collect())
    }

    /// Number of primitives in the tree.
    pub fn len(&self) -> usize {
        self.prims.len()
    }

    /// `true` when the tree holds no primitives.
    pub fn is_empty(&self) -> bool {
        self.prims.is_empty()
    }

    /// Number of nodes, including leaves.
    pub fn node_count(&self) -> usize {
        self.nodes.len()
    }

    /// Bounds of the whole tree.
    pub fn bounds(&self) -> Aabb {
        match self.root {
            Some(root) => self.nodes[root as usize].aabb,
            None => Aabb::empty(),
        }
    }

    /// Primitives of the tree, in input order.
    pub fn primitives(&self) -> &[BvhPrim] {
        &self.prims
    }

    /// Nearest hit of a ray within `max_t`; `dir` need not be normalized.
    pub fn ray_cast(
        &self,
        origin: DVec3,
        dir: DVec3,
        max_t: f64,
    ) -> Option<RayHit> {
        let tol = Tolerance::default();
        let mut best: Option<RayHit> = None;
        let mut stack = Vec::new();
        self.push_root(&mut stack);
        while let Some(node_index) = stack.pop() {
            let node = self.nodes[node_index as usize];
            let limit = best.map_or(max_t, |hit| hit.t);
            if node.aabb.ray_entry(origin, dir, limit).is_none() {
                continue;
            }
            match node.kind {
                NodeKind::Leaf { start, count } => {
                    for slot in start..start + count {
                        let id = self.order[slot as usize];
                        if let Some(hit) = ray_prim(
                            &self.prims[id as usize],
                            id,
                            origin,
                            dir,
                            limit,
                            &tol,
                        ) {
                            let better = match best {
                                None => true,
                                Some(current) => {
                                    hit.t < current.t
                                        || (hit.t == current.t
                                            && hit.prim < current.prim)
                                }
                            };
                            if better {
                                best = Some(hit);
                            }
                        }
                    }
                }
                NodeKind::Inner { left, right } => {
                    stack.push(right);
                    stack.push(left);
                }
            }
        }
        best
    }

    /// Ids of every primitive whose bounds overlap `aabb`, sorted ascending.
    pub fn overlap_aabb(&self, aabb: &Aabb) -> Vec<u32> {
        let mut out = Vec::new();
        let mut stack = Vec::new();
        self.push_root(&mut stack);
        while let Some(node_index) = stack.pop() {
            let node = self.nodes[node_index as usize];
            if !node.aabb.overlaps(aabb) {
                continue;
            }
            match node.kind {
                NodeKind::Leaf { start, count } => {
                    for slot in start..start + count {
                        let id = self.order[slot as usize];
                        if self.prims[id as usize].aabb.overlaps(aabb) {
                            out.push(id);
                        }
                    }
                }
                NodeKind::Inner { left, right } => {
                    stack.push(right);
                    stack.push(left);
                }
            }
        }
        out.sort_unstable();
        out.dedup();
        out
    }

    /// Ids of every primitive within `radius` of `center`, sorted ascending.
    pub fn overlap_sphere(&self, center: DVec3, radius: f64) -> Vec<u32> {
        let radius = if radius.is_finite() && radius > 0.0 {
            radius
        } else {
            0.0
        };
        let query = Aabb::from_point(center).expanded(radius);
        let mut out = Vec::new();
        let mut stack = Vec::new();
        self.push_root(&mut stack);
        while let Some(node_index) = stack.pop() {
            let node = self.nodes[node_index as usize];
            if !node.aabb.overlaps(&query)
                || node.aabb.distance_squared(center) > radius * radius
            {
                continue;
            }
            match node.kind {
                NodeKind::Leaf { start, count } => {
                    for slot in start..start + count {
                        let id = self.order[slot as usize];
                        let prim = &self.prims[id as usize];
                        let hit = match prim.shape {
                            PrimShape::Triangle(tri) => {
                                let closest =
                                    closest_point_on_triangle(center, tri);
                                (closest.point - center).length_squared()
                                    <= radius * radius
                            }
                            PrimShape::Point {
                                center: c,
                                radius: r,
                            } => (c - center).length() <= radius + r,
                        };
                        if hit {
                            out.push(id);
                        }
                    }
                }
                NodeKind::Inner { left, right } => {
                    stack.push(right);
                    stack.push(left);
                }
            }
        }
        out.sort_unstable();
        out.dedup();
        out
    }

    /// Closest point on any primitive within `max_distance` of `point`.
    ///
    /// Ties are broken by the smallest primitive id so the result is stable.
    pub fn closest_point(
        &self,
        point: DVec3,
        max_distance: f64,
    ) -> Option<ClosestPoint> {
        let mut best: Option<ClosestPoint> = None;
        let mut best_sq = if max_distance.is_finite() && max_distance > 0.0 {
            max_distance * max_distance
        } else {
            f64::INFINITY
        };
        let mut stack = Vec::new();
        self.push_root(&mut stack);
        while let Some(node_index) = stack.pop() {
            let node = self.nodes[node_index as usize];
            if node.aabb.distance_squared(point) > best_sq {
                continue;
            }
            match node.kind {
                NodeKind::Leaf { start, count } => {
                    for slot in start..start + count {
                        let id = self.order[slot as usize];
                        let candidate = match self.prims[id as usize].shape {
                            PrimShape::Triangle(tri) => {
                                let closest =
                                    closest_point_on_triangle(point, tri);
                                ClosestPoint {
                                    prim: id,
                                    point: closest.point,
                                    distance: 0.0,
                                    barycentric: closest.barycentric,
                                }
                            }
                            PrimShape::Point { center, radius } => {
                                ClosestPoint {
                                    prim: id,
                                    point: center,
                                    distance: ((center - point).length()
                                        - radius)
                                        .max(0.0),
                                    barycentric: [0.0; 3],
                                }
                            }
                        };
                        let d = (candidate.point - point).length_squared();
                        let better = match &best {
                            None => true,
                            Some(current) => {
                                d < best_sq
                                    || (d == best_sq
                                        && candidate.prim < current.prim)
                            }
                        };
                        if better {
                            best_sq = d;
                            best = Some(ClosestPoint {
                                distance: d.sqrt(),
                                ..candidate
                            });
                        }
                    }
                }
                NodeKind::Inner { left, right } => {
                    // Visit the nearer child first so the far one is pruned.
                    let (near, far) = {
                        let a = self.nodes[left as usize]
                            .aabb
                            .distance_squared(point);
                        let b = self.nodes[right as usize]
                            .aabb
                            .distance_squared(point);
                        if a <= b { (left, right) } else { (right, left) }
                    };
                    stack.push(far);
                    stack.push(near);
                }
            }
        }
        best
    }

    fn push_root(&self, stack: &mut Vec<u32>) {
        if let Some(root) = self.root {
            stack.push(root);
        }
    }
}

fn ray_prim(
    prim: &BvhPrim,
    id: u32,
    origin: DVec3,
    dir: DVec3,
    max_t: f64,
    tol: &Tolerance,
) -> Option<RayHit> {
    match prim.shape {
        PrimShape::Triangle(tri) => {
            let hit = ray_triangle(origin, dir, tri, tol)?;
            if hit.t > max_t {
                return None;
            }
            Some(RayHit {
                prim: id,
                t: hit.t,
                point: origin + dir * hit.t,
                normal: hit.normal,
            })
        }
        PrimShape::Point { center, radius } => {
            // Solve |origin + t * dir - center|^2 = radius^2.
            let oc = origin - center;
            let a = dir.length_squared();
            if a == 0.0 || !a.is_finite() {
                return None;
            }
            let half_b = oc.dot(dir);
            let c = oc.length_squared() - radius * radius;
            let disc = half_b * half_b - a * c;
            if !disc.is_finite() || disc < 0.0 {
                return None;
            }
            let root = disc.sqrt();
            let mut t = (-half_b - root) / a;
            if t < 0.0 {
                // Starting inside the sphere: report the exit point.
                t = (-half_b + root) / a;
            }
            if !t.is_finite() || t < 0.0 || t > max_t {
                return None;
            }
            let point = origin + dir * t;
            let offset = point - center;
            Some(RayHit {
                prim: id,
                t,
                point,
                normal: offset.try_normalize().unwrap_or_else(DVec3::zero),
            })
        }
    }
}

fn build_node(
    prims: &[BvhPrim],
    order: &mut [u32],
    start: usize,
    end: usize,
    nodes: &mut Vec<Node>,
    depth: u32,
) -> u32 {
    let index = nodes.len() as u32;
    let mut bounds = Aabb::empty();
    for id in &order[start..end] {
        bounds = bounds.union(&prims[*id as usize].aabb);
    }
    nodes.push(Node {
        aabb: bounds,
        kind: NodeKind::Leaf {
            start: start as u32,
            count: (end - start) as u32,
        },
    });
    let count = end - start;
    if count <= LEAF_LIMIT {
        return index;
    }

    let mut centroid_bounds = Aabb::empty();
    for id in &order[start..end] {
        centroid_bounds = centroid_bounds
            .union(&Aabb::from_point(prims[*id as usize].aabb.center()));
    }
    let extent = centroid_bounds.max - centroid_bounds.min;
    let extents = extent.to_array();
    let mut axis = 0usize;
    for candidate in 1..3 {
        if extents[candidate] > extents[axis] {
            axis = candidate;
        }
    }

    let split = if depth < MAX_SAH_DEPTH
        && extents[axis] > 0.0
        && extents[axis].is_finite()
    {
        sah_split(
            prims,
            order,
            start,
            end,
            axis,
            centroid_bounds.min.to_array()[axis],
            extents[axis],
        )
    } else {
        None
    };

    let mid = match split {
        Some(mid) => mid,
        None => median_split(prims, order, start, end, axis),
    };
    if mid <= start || mid >= end {
        // Cannot split any further (all primitives coincide): keep the leaf.
        return index;
    }
    let left = build_node(prims, order, start, mid, nodes, depth + 1);
    let right = build_node(prims, order, mid, end, nodes, depth + 1);
    nodes[index as usize].kind = NodeKind::Inner { left, right };
    index
}

fn median_split(
    prims: &[BvhPrim],
    order: &mut [u32],
    start: usize,
    end: usize,
    axis: usize,
) -> usize {
    let key = |id: u32| prims[id as usize].aabb.center().to_array()[axis];
    order[start..end]
        .sort_by(|a, b| key(*a).total_cmp(&key(*b)).then(a.cmp(b)));
    start + (end - start) / 2
}

/// Binned SAH split. Returns the index in `order` that starts the right
/// child, or `None` when no bucket boundary separates the primitives.
fn sah_split(
    prims: &[BvhPrim],
    order: &mut [u32],
    start: usize,
    end: usize,
    axis: usize,
    origin: f64,
    extent: f64,
) -> Option<usize> {
    let mut bucket_bounds = [Aabb::empty(); SAH_BUCKETS];
    let mut counts = [0usize; SAH_BUCKETS];
    let mut bucket_of = Vec::with_capacity(end - start);
    for id in &order[start..end] {
        let centre = prims[*id as usize].aabb.center().to_array()[axis];
        let normalized = (centre - origin) / extent;
        let bucket =
            ((normalized * SAH_BUCKETS as f64) as usize).min(SAH_BUCKETS - 1);
        bucket_of.push(bucket);
        counts[bucket] += 1;
        bucket_bounds[bucket] =
            bucket_bounds[bucket].union(&prims[*id as usize].aabb);
    }

    let mut best_cost = f64::INFINITY;
    let mut best_split = 0usize;
    for split in 1..SAH_BUCKETS {
        let mut left = Aabb::empty();
        let mut right = Aabb::empty();
        let mut left_count = 0usize;
        let mut right_count = 0usize;
        for bucket in 0..split {
            left = left.union(&bucket_bounds[bucket]);
            left_count += counts[bucket];
        }
        for bucket in split..SAH_BUCKETS {
            right = right.union(&bucket_bounds[bucket]);
            right_count += counts[bucket];
        }
        if left_count == 0 || right_count == 0 {
            continue;
        }
        let cost = left.surface_area() * left_count as f64
            + right.surface_area() * right_count as f64;
        if cost < best_cost {
            best_cost = cost;
            best_split = split;
        }
    }
    if best_split == 0 {
        return None;
    }

    // Stable partition: preserves the relative order of the input range.
    let mut left_ids = Vec::with_capacity(end - start);
    let mut right_ids = Vec::with_capacity(end - start);
    for (offset, id) in order[start..end].iter().enumerate() {
        if bucket_of[offset] < best_split {
            left_ids.push(*id);
        } else {
            right_ids.push(*id);
        }
    }
    if left_ids.is_empty() || right_ids.is_empty() {
        return None;
    }
    let mid = start + left_ids.len();
    order[start..mid].copy_from_slice(&left_ids);
    order[mid..end].copy_from_slice(&right_ids);
    Some(mid)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grid_triangles(n: usize) -> Vec<[DVec3; 3]> {
        let mut out = Vec::new();
        for i in 0..n {
            for j in 0..n {
                let x = i as f64;
                let y = j as f64;
                out.push([
                    DVec3::new(x, y, 0.0),
                    DVec3::new(x + 1.0, y, 0.0),
                    DVec3::new(x, y + 1.0, 0.0),
                ]);
                out.push([
                    DVec3::new(x + 1.0, y, 0.0),
                    DVec3::new(x + 1.0, y + 1.0, 0.0),
                    DVec3::new(x, y + 1.0, 0.0),
                ]);
            }
        }
        out
    }

    #[test]
    fn empty_tree_answers_nothing() {
        let bvh = Bvh::build(Vec::new());
        assert!(bvh.is_empty());
        assert_eq!(bvh.node_count(), 0);
        assert!(bvh.bounds().is_empty());
        assert!(
            bvh.ray_cast(DVec3::zero(), DVec3::new(0.0, 0.0, -1.0), 10.0)
                .is_none()
        );
        assert!(bvh.overlap_sphere(DVec3::zero(), 1.0).is_empty());
        assert!(bvh.closest_point(DVec3::zero(), 1.0).is_none());
    }

    #[test]
    fn build_is_deterministic() {
        let tris = grid_triangles(6);
        let a = Bvh::from_triangles(&tris);
        let b = Bvh::from_triangles(&tris);
        assert_eq!(a.node_count(), b.node_count());
        assert_eq!(a.order, b.order);
        assert!(a.node_count() > 1);
    }

    #[test]
    fn ray_cast_finds_nearest_triangle() {
        let tris = grid_triangles(4);
        let bvh = Bvh::from_triangles(&tris);
        let hit = bvh
            .ray_cast(
                DVec3::new(0.5, 0.5, 5.0),
                DVec3::new(0.0, 0.0, -1.0),
                100.0,
            )
            .expect("hit");
        assert!((hit.t - 5.0).abs() < 1e-9);
        assert!(hit.normal.z > 0.9);
        assert!(
            bvh.ray_cast(
                DVec3::new(-5.0, -5.0, 5.0),
                DVec3::new(0.0, 0.0, -1.0),
                100.0
            )
            .is_none()
        );
    }

    #[test]
    fn overlap_queries_are_sorted_and_unique() {
        let tris = grid_triangles(4);
        let bvh = Bvh::from_triangles(&tris);
        let ids = bvh.overlap_sphere(DVec3::new(0.5, 0.5, 0.0), 0.6);
        assert!(!ids.is_empty());
        let mut sorted = ids.clone();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(ids, sorted);

        let box_ids = bvh.overlap_aabb(&Aabb {
            min: DVec3::new(0.0, 0.0, -1.0),
            max: DVec3::new(1.0, 1.0, 1.0),
        });
        assert!(!box_ids.is_empty());
        assert!(box_ids.windows(2).all(|w| w[0] < w[1]));
    }

    #[test]
    fn closest_point_matches_brute_force() {
        let tris = grid_triangles(5);
        let bvh = Bvh::from_triangles(&tris);
        let query = DVec3::new(2.3, 1.7, 1.0);
        let hit = bvh.closest_point(query, 10.0).expect("hit");
        let mut best = f64::INFINITY;
        for tri in &tris {
            let p = closest_point_on_triangle(query, *tri).point;
            best = best.min((p - query).length());
        }
        assert!((hit.distance - best).abs() < 1e-12);
        assert!((hit.point.z).abs() < 1e-12);
    }

    #[test]
    fn point_primitives_work() {
        let prims = vec![
            BvhPrim::point(DVec3::new(0.0, 0.0, 0.0), 0.5),
            BvhPrim::point(DVec3::new(5.0, 0.0, 0.0), 0.5),
        ];
        let bvh = Bvh::build(prims);
        assert_eq!(bvh.overlap_sphere(DVec3::new(0.4, 0.0, 0.0), 0.2), vec![0]);
        let hit = bvh
            .ray_cast(
                DVec3::new(0.0, 0.0, 5.0),
                DVec3::new(0.0, 0.0, -1.0),
                10.0,
            )
            .expect("hit");
        assert_eq!(hit.prim, 0);
        assert!((hit.t - 4.5).abs() < 1e-9);
        // A negative radius is clamped to zero instead of panicking.
        let bad = Bvh::build(vec![BvhPrim::point(DVec3::zero(), -1.0)]);
        assert_eq!(bad.len(), 1);
    }
}
