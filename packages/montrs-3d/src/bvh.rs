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

//! Bounding volume hierarchy: deterministic SAH build, CPU traversal and a
//! flattened layout for GPU compute traversal.

use montrs_math::{Scalar, Vec3, Vec4};

/// A single triangle with a material slot.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Triangle {
    /// First vertex.
    pub v0: Vec3,
    /// Second vertex.
    pub v1: Vec3,
    /// Third vertex.
    pub v2: Vec3,
    /// Index into the scene's material table.
    pub material: u32,
}

impl Triangle {
    /// Build a triangle.
    pub const fn new(v0: Vec3, v1: Vec3, v2: Vec3, material: u32) -> Self {
        Self {
            v0,
            v1,
            v2,
            material,
        }
    }

    /// Geometric normal (not normalised when the triangle is degenerate).
    pub fn geometric_normal(&self) -> Vec3 {
        (self.v1 - self.v0).cross(self.v2 - self.v0)
    }

    /// Unit geometric normal; `None` for degenerate triangles.
    pub fn unit_normal(&self) -> Option<Vec3> {
        self.geometric_normal().try_normalize()
    }

    /// Area of the triangle.
    pub fn area(&self) -> f32 {
        0.5 * self.geometric_normal().length()
    }

    /// Centroid.
    pub fn centroid(&self) -> Vec3 {
        (self.v0 + self.v1 + self.v2) / 3.0
    }

    /// Axis-aligned bounds.
    pub fn bounds(&self) -> Aabb {
        Aabb::empty()
            .union_point(self.v0)
            .union_point(self.v1)
            .union_point(self.v2)
    }

    /// Möller-Trumbore intersection. Returns `(t, u, v)`.
    pub fn intersect(
        &self,
        origin: Vec3,
        dir: Vec3,
        t_min: f32,
        t_max: f32,
    ) -> Option<(f32, f32, f32)> {
        let e1 = self.v1 - self.v0;
        let e2 = self.v2 - self.v0;
        let p = dir.cross(e2);
        let det = e1.dot(p);
        if det.abs() < 1e-12 {
            return None;
        }
        let inv_det = 1.0 / det;
        let tvec = origin - self.v0;
        let u = tvec.dot(p) * inv_det;
        if !(0.0..=1.0).contains(&u) {
            return None;
        }
        let q = tvec.cross(e1);
        let v = dir.dot(q) * inv_det;
        if v < 0.0 || u + v > 1.0 {
            return None;
        }
        let t = e2.dot(q) * inv_det;
        if t >= t_min && t <= t_max {
            Some((t, u, v))
        } else {
            None
        }
    }
}

/// Axis-aligned bounding box.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Aabb {
    /// Minimum corner.
    pub min: Vec3,
    /// Maximum corner.
    pub max: Vec3,
}

impl Aabb {
    /// An inverted box that unions to anything.
    pub fn empty() -> Self {
        Self {
            min: Vec3::new(f32::INFINITY, f32::INFINITY, f32::INFINITY),
            max: Vec3::new(
                f32::NEG_INFINITY,
                f32::NEG_INFINITY,
                f32::NEG_INFINITY,
            ),
        }
    }

    /// A box from two corners, normalised so `min <= max`.
    pub fn new(a: Vec3, b: Vec3) -> Self {
        Self {
            min: Vec3::new(a.x.min_of(b.x), a.y.min_of(b.y), a.z.min_of(b.z)),
            max: Vec3::new(a.x.max_of(b.x), a.y.max_of(b.y), a.z.max_of(b.z)),
        }
    }

    /// `true` when the box contains no volume.
    pub fn is_empty(&self) -> bool {
        self.min.x > self.max.x
            || self.min.y > self.max.y
            || self.min.z > self.max.z
    }

    /// Union with a point.
    pub fn union_point(self, p: Vec3) -> Self {
        Self {
            min: self.min.min_components(p),
            max: self.max.max_components(p),
        }
    }

    /// Union with another box.
    pub fn union(self, other: Self) -> Self {
        Self {
            min: self.min.min_components(other.min),
            max: self.max.max_components(other.max),
        }
    }

    /// Box grown by `amount` on every side.
    pub fn expand(self, amount: f32) -> Self {
        let d = Vec3::splat(amount);
        Self {
            min: self.min - d,
            max: self.max + d,
        }
    }

    /// Centre of the box.
    pub fn center(&self) -> Vec3 {
        (self.min + self.max) * 0.5
    }

    /// Extent along each axis.
    pub fn extent(&self) -> Vec3 {
        self.max - self.min
    }

    /// Surface area (zero for an empty box).
    pub fn surface_area(&self) -> f32 {
        if self.is_empty() {
            return 0.0;
        }
        let e = self.extent();
        2.0 * (e.x * e.y + e.y * e.z + e.z * e.x)
    }

    /// Slab test. Returns the entry distance, or `None` when the ray misses.
    pub fn intersect(
        &self,
        origin: Vec3,
        inv_dir: Vec3,
        t_min: f32,
        t_max: f32,
    ) -> Option<f32> {
        let mut t0 = t_min;
        let mut t1 = t_max;
        for axis in 0..3 {
            let o = [origin.x, origin.y, origin.z][axis];
            let d = [inv_dir.x, inv_dir.y, inv_dir.z][axis];
            let lo = [self.min.x, self.min.y, self.min.z][axis];
            let hi = [self.max.x, self.max.y, self.max.z][axis];
            let (mut near, mut far) = ((lo - o) * d, (hi - o) * d);
            if near > far {
                core::mem::swap(&mut near, &mut far);
            }
            t0 = t0.max_of(near);
            t1 = t1.min_of(far);
            if t0 > t1 {
                return None;
            }
        }
        Some(t0)
    }
}

/// One BVH node.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BvhNode {
    /// Bounds of everything below this node.
    pub bounds: Aabb,
    /// Left child index for inner nodes, first primitive slot for leaves.
    pub left_or_first: u32,
    /// Number of primitives in a leaf; zero for inner nodes.
    pub count: u32,
}

impl BvhNode {
    /// `true` when the node is a leaf.
    pub fn is_leaf(&self) -> bool {
        self.count > 0
    }
}

/// Build and traversal statistics.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BvhStats {
    /// Total nodes.
    pub nodes: usize,
    /// Leaf nodes.
    pub leaves: usize,
    /// Deepest leaf.
    pub max_depth: usize,
    /// Largest primitive count in a leaf.
    pub max_leaf_size: usize,
}

const LEAF_SIZE: usize = 4;
const BINS: usize = 16;

/// A binary BVH over a triangle list.
#[derive(Clone, Debug, Default)]
pub struct Bvh {
    nodes: Vec<BvhNode>,
    /// Triangle indices, reordered so each leaf owns a contiguous range.
    primitives: Vec<u32>,
}

impl Bvh {
    /// Build a BVH with binned SAH partitioning.
    ///
    /// The build is deterministic: ties are broken by primitive index, so the
    /// same triangle list always produces the same tree.
    pub fn build(triangles: &[Triangle]) -> Self {
        let mut indices: Vec<u32> = (0..triangles.len() as u32).collect();
        let mut nodes: Vec<BvhNode> =
            Vec::with_capacity(triangles.len() * 2 + 1);
        if triangles.is_empty() {
            nodes.push(BvhNode {
                bounds: Aabb::empty(),
                left_or_first: 0,
                count: 0,
            });
            return Self {
                nodes,
                primitives: indices,
            };
        }
        // Explicit stack of (node index, range start, range end, depth).
        nodes.push(BvhNode {
            bounds: Aabb::empty(),
            left_or_first: 0,
            count: 0,
        });
        let mut stack = vec![(0usize, 0usize, indices.len(), 0usize)];
        while let Some((node_index, start, end, depth)) = stack.pop() {
            let mut bounds = Aabb::empty();
            let mut centroid_bounds = Aabb::empty();
            for &i in &indices[start..end] {
                let tri = &triangles[i as usize];
                bounds = bounds.union(tri.bounds());
                centroid_bounds = centroid_bounds.union_point(tri.centroid());
            }
            let count = end - start;
            if count <= LEAF_SIZE || depth >= 48 {
                nodes[node_index] = BvhNode {
                    bounds,
                    left_or_first: start as u32,
                    count: count as u32,
                };
                continue;
            }
            let split = match best_split(
                triangles,
                &indices[start..end],
                centroid_bounds,
            ) {
                Some(split) => split,
                None => {
                    nodes[node_index] = BvhNode {
                        bounds,
                        left_or_first: start as u32,
                        count: count as u32,
                    };
                    continue;
                }
            };
            // Deterministic partition around the chosen bin boundary.
            let mut mid = start;
            let mut i = start;
            while i < end {
                let tri = &triangles[indices[i] as usize];
                let key =
                    axis_value(centroid_bounds, split.axis, tri.centroid());
                if key < split.position {
                    indices.swap(mid, i);
                    mid += 1;
                }
                i += 1;
            }
            if mid == start || mid == end {
                // Degenerate split: fall back to a median split.
                mid = start + count / 2;
            }
            let left = nodes.len();
            nodes.push(BvhNode {
                bounds: Aabb::empty(),
                left_or_first: 0,
                count: 0,
            });
            let right = nodes.len();
            nodes.push(BvhNode {
                bounds: Aabb::empty(),
                left_or_first: 0,
                count: 0,
            });
            nodes[node_index] = BvhNode {
                bounds,
                left_or_first: left as u32,
                count: 0,
            };
            stack.push((left, start, mid, depth + 1));
            stack.push((right, mid, end, depth + 1));
        }
        Self {
            nodes,
            primitives: indices,
        }
    }

    /// Nodes in depth-first order.
    pub fn nodes(&self) -> &[BvhNode] {
        &self.nodes
    }

    /// Reordered primitive indices.
    pub fn primitives(&self) -> &[u32] {
        &self.primitives
    }

    /// Root bounds.
    pub fn bounds(&self) -> Aabb {
        self.nodes
            .first()
            .map(|n| n.bounds)
            .unwrap_or_else(Aabb::empty)
    }

    /// Build statistics.
    pub fn stats(&self) -> BvhStats {
        let mut stats = BvhStats {
            nodes: self.nodes.len(),
            leaves: 0,
            max_depth: 0,
            max_leaf_size: 0,
        };
        let mut stack = vec![(0usize, 0usize)];
        while let Some((index, depth)) = stack.pop() {
            let Some(node) = self.nodes.get(index) else {
                continue;
            };
            if node.is_leaf() {
                stats.leaves += 1;
                stats.max_depth = stats.max_depth.max(depth);
                stats.max_leaf_size =
                    stats.max_leaf_size.max(node.count as usize);
            } else {
                let left = node.left_or_first as usize;
                stack.push((left, depth + 1));
                stack.push((left + 1, depth + 1));
            }
        }
        stats
    }

    /// Closest hit along a ray.
    pub fn intersect(
        &self,
        triangles: &[Triangle],
        origin: Vec3,
        dir: Vec3,
        t_min: f32,
        t_max: f32,
    ) -> Option<Hit> {
        if self.nodes.is_empty() || !dir.is_finite() || !origin.is_finite() {
            return None;
        }
        let inv_dir = Vec3::new(
            safe_inverse(dir.x),
            safe_inverse(dir.y),
            safe_inverse(dir.z),
        );
        let mut best: Option<Hit> = None;
        let mut closest = t_max;
        let mut stack = [0u32; 64];
        let mut sp = 0usize;
        stack[0] = 0;
        sp += 1;
        while sp > 0 {
            sp -= 1;
            let node = &self.nodes[stack[sp] as usize];
            if node
                .bounds
                .intersect(origin, inv_dir, t_min, closest)
                .is_none()
            {
                continue;
            }
            if node.is_leaf() {
                let first = node.left_or_first as usize;
                for &prim in
                    &self.primitives[first..first + node.count as usize]
                {
                    let tri = &triangles[prim as usize];
                    if let Some((t, u, v)) =
                        tri.intersect(origin, dir, t_min, closest)
                    {
                        closest = t;
                        best = Some(Hit {
                            t,
                            u,
                            v,
                            triangle: prim,
                            material: tri.material,
                        });
                    }
                }
            } else {
                let left = node.left_or_first as usize;
                if left + 1 < self.nodes.len() && sp + 1 < stack.len() {
                    stack[sp] = left as u32;
                    stack[sp + 1] = (left + 1) as u32;
                    sp += 2;
                }
            }
        }
        best
    }

    /// Any-hit query used for shadow rays.
    pub fn occluded(
        &self,
        triangles: &[Triangle],
        origin: Vec3,
        dir: Vec3,
        t_min: f32,
        t_max: f32,
    ) -> bool {
        if self.nodes.is_empty() || !dir.is_finite() || !origin.is_finite() {
            return false;
        }
        let inv_dir = Vec3::new(
            safe_inverse(dir.x),
            safe_inverse(dir.y),
            safe_inverse(dir.z),
        );
        let mut stack = [0u32; 64];
        let mut sp = 1usize;
        stack[0] = 0;
        while sp > 0 {
            sp -= 1;
            let node = &self.nodes[stack[sp] as usize];
            if node
                .bounds
                .intersect(origin, inv_dir, t_min, t_max)
                .is_none()
            {
                continue;
            }
            if node.is_leaf() {
                let first = node.left_or_first as usize;
                for &prim in
                    &self.primitives[first..first + node.count as usize]
                {
                    if triangles[prim as usize]
                        .intersect(origin, dir, t_min, t_max)
                        .is_some()
                    {
                        return true;
                    }
                }
            } else {
                let left = node.left_or_first as usize;
                if left + 1 < self.nodes.len() && sp + 1 < stack.len() {
                    stack[sp] = left as u32;
                    stack[sp + 1] = (left + 1) as u32;
                    sp += 2;
                }
            }
        }
        false
    }

    /// Flatten into GPU-friendly arrays.
    pub fn flatten(&self) -> FlattenedBvh {
        let nodes = self
            .nodes
            .iter()
            .map(|n| FlatNode {
                min: [n.bounds.min.x, n.bounds.min.y, n.bounds.min.z],
                max: [n.bounds.max.x, n.bounds.max.y, n.bounds.max.z],
                left_or_first: n.left_or_first,
                count: n.count,
            })
            .collect();
        FlattenedBvh {
            nodes,
            primitives: self.primitives.clone(),
        }
    }
}

fn safe_inverse(value: f32) -> f32 {
    if value.abs() < 1e-20 {
        if value.is_sign_negative() {
            -1e20
        } else {
            1e20
        }
    } else {
        1.0 / value
    }
}

fn axis_value(bounds: Aabb, axis: usize, p: Vec3) -> f32 {
    let lo = [bounds.min.x, bounds.min.y, bounds.min.z][axis];
    let hi = [bounds.max.x, bounds.max.y, bounds.max.z][axis];
    let v = [p.x, p.y, p.z][axis];
    if hi > lo { (v - lo) / (hi - lo) } else { 0.0 }
}

struct Split {
    axis: usize,
    position: f32,
}

fn best_split(
    triangles: &[Triangle],
    indices: &[u32],
    centroid_bounds: Aabb,
) -> Option<Split> {
    let mut best_cost = f32::INFINITY;
    let mut best: Option<Split> = None;
    for axis in 0..3 {
        let extent = [
            centroid_bounds.extent().x,
            centroid_bounds.extent().y,
            centroid_bounds.extent().z,
        ][axis];
        if extent <= 0.0 {
            continue;
        }
        let mut bin_bounds = [Aabb::empty(); BINS];
        let mut bin_counts = [0u32; BINS];
        for &i in indices {
            let tri = &triangles[i as usize];
            let key = axis_value(centroid_bounds, axis, tri.centroid());
            let bin = ((key * BINS as f32) as usize).min(BINS - 1);
            bin_bounds[bin] = bin_bounds[bin].union(tri.bounds());
            bin_counts[bin] += 1;
        }
        let mut left_area = [0.0f32; BINS];
        let mut left_count = [0u32; BINS];
        let mut bounds = Aabb::empty();
        let mut count = 0u32;
        for i in 0..BINS {
            bounds = bounds.union(bin_bounds[i]);
            count += bin_counts[i];
            left_area[i] = bounds.surface_area();
            left_count[i] = count;
        }
        bounds = Aabb::empty();
        count = 0;
        for i in (0..BINS).rev() {
            bounds = bounds.union(bin_bounds[i]);
            count += bin_counts[i];
            let left = left_count[i];
            if left == 0 || count == 0 {
                continue;
            }
            let cost = left_area[i] * left as f32
                + bounds.surface_area() * count as f32;
            if cost < best_cost {
                best_cost = cost;
                best = Some(Split {
                    axis,
                    position: (i + 1) as f32 / BINS as f32,
                });
            }
        }
    }
    best
}

/// A ray hit.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hit {
    /// Distance along the ray.
    pub t: f32,
    /// Barycentric coordinate of the second vertex.
    pub u: f32,
    /// Barycentric coordinate of the third vertex.
    pub v: f32,
    /// Triangle index in the original list.
    pub triangle: u32,
    /// Material slot of the triangle.
    pub material: u32,
}

/// Node layout used by the compute traversal.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FlatNode {
    /// Minimum corner.
    pub min: [f32; 3],
    /// Maximum corner.
    pub max: [f32; 3],
    /// Left child index or first primitive.
    pub left_or_first: u32,
    /// Primitive count (zero for inner nodes).
    pub count: u32,
}

impl FlatNode {
    /// Pack into a `Vec4` pair plus two scalars, matching the WGSL layout.
    pub fn pack(&self) -> (Vec4, Vec4) {
        (
            Vec4::new(
                self.min[0],
                self.min[1],
                self.min[2],
                f32::from_bits(self.left_or_first),
            ),
            Vec4::new(
                self.max[0],
                self.max[1],
                self.max[2],
                f32::from_bits(self.count),
            ),
        )
    }
}

/// Flattened BVH ready for upload.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FlattenedBvh {
    /// Nodes in depth-first order.
    pub nodes: Vec<FlatNode>,
    /// Primitive indices.
    pub primitives: Vec<u32>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn quad() -> Vec<Triangle> {
        vec![
            Triangle::new(
                Vec3::new(-1.0, -1.0, 0.0),
                Vec3::new(1.0, -1.0, 0.0),
                Vec3::new(1.0, 1.0, 0.0),
                0,
            ),
            Triangle::new(
                Vec3::new(-1.0, -1.0, 0.0),
                Vec3::new(1.0, 1.0, 0.0),
                Vec3::new(-1.0, 1.0, 0.0),
                0,
            ),
        ]
    }

    fn grid(n: u32) -> Vec<Triangle> {
        let mut out = Vec::new();
        for iy in 0..n {
            for ix in 0..n {
                let x0 = ix as f32;
                let y0 = iy as f32;
                let x1 = x0 + 1.0;
                let y1 = y0 + 1.0;
                out.push(Triangle::new(
                    Vec3::new(x0, y0, 0.0),
                    Vec3::new(x1, y0, 0.0),
                    Vec3::new(x1, y1, 0.0),
                    0,
                ));
                out.push(Triangle::new(
                    Vec3::new(x0, y0, 0.0),
                    Vec3::new(x1, y1, 0.0),
                    Vec3::new(x0, y1, 0.0),
                    0,
                ));
            }
        }
        out
    }

    #[test]
    fn aabb_basics() {
        let a = Aabb::new(Vec3::new(1.0, 2.0, 3.0), Vec3::new(-1.0, 0.0, 1.0));
        assert_eq!(a.min, Vec3::new(-1.0, 0.0, 1.0));
        assert_eq!(a.max, Vec3::new(1.0, 2.0, 3.0));
        assert!(!a.is_empty());
        assert!(Aabb::empty().is_empty());
        assert!(
            (a.surface_area() - 2.0 * (2.0 * 2.0 + 2.0 * 2.0 + 2.0 * 2.0))
                .abs()
                < 1e-5
        );
        assert_eq!(a.center(), Vec3::new(0.0, 1.0, 2.0));
        assert!(a.expand(1.0).min.x <= a.min.x);
    }

    #[test]
    fn triangle_intersection() {
        let tri = quad()[0];
        let hit = tri.intersect(
            Vec3::new(0.0, 0.0, 1.0),
            Vec3::new(0.0, 0.0, -1.0),
            0.0,
            10.0,
        );
        let (t, u, v) = hit.expect("ray hits");
        assert!((t - 1.0).abs() < 1e-5);
        assert!(u >= 0.0 && v >= 0.0 && u + v <= 1.0);
        assert!(
            tri.intersect(
                Vec3::new(5.0, 5.0, 1.0),
                Vec3::new(0.0, 0.0, -1.0),
                0.0,
                10.0
            )
            .is_none()
        );
        assert!(
            tri.intersect(
                Vec3::new(0.0, 0.0, 1.0),
                Vec3::new(0.0, 1.0, 0.0),
                0.0,
                10.0
            )
            .is_none()
        );
    }

    #[test]
    fn degenerate_triangle_has_no_normal() {
        let tri = Triangle::new(Vec3::zero(), Vec3::zero(), Vec3::zero(), 0);
        assert!(tri.unit_normal().is_none());
        assert_eq!(tri.area(), 0.0);
    }

    #[test]
    fn empty_bvh_is_safe() {
        let bvh = Bvh::build(&[]);
        assert_eq!(bvh.nodes().len(), 1);
        assert!(
            bvh.intersect(
                &[],
                Vec3::zero(),
                Vec3::new(0.0, 0.0, -1.0),
                0.0,
                1.0
            )
            .is_none()
        );
        assert!(!bvh.occluded(
            &[],
            Vec3::zero(),
            Vec3::new(0.0, 0.0, -1.0),
            0.0,
            1.0
        ));
        assert!(bvh.bounds().is_empty());
    }

    #[test]
    fn build_is_deterministic_and_covers_all_primitives() {
        let tris = grid(8);
        let a = Bvh::build(&tris);
        let b = Bvh::build(&tris);
        assert_eq!(a.nodes(), b.nodes());
        assert_eq!(a.primitives(), b.primitives());
        let mut seen: Vec<u32> = a.primitives().to_vec();
        seen.sort_unstable();
        assert_eq!(seen, (0..tris.len() as u32).collect::<Vec<_>>());
        let stats = a.stats();
        assert!(stats.leaves > 0);
        assert!(stats.max_leaf_size <= 4);
    }

    #[test]
    fn closest_hit_matches_brute_force() {
        let tris = grid(6);
        let bvh = Bvh::build(&tris);
        let origin = Vec3::new(2.5, 2.5, 5.0);
        for dx in [-3.0f32, 0.0, 1.5] {
            for dy in [-2.0f32, 0.0, 2.5] {
                let dir = Vec3::new(dx, dy, -5.0).try_normalize().unwrap();
                let hit = bvh.intersect(&tris, origin, dir, 1e-4, 1e3);
                let mut brute: Option<(f32, u32)> = None;
                for (i, tri) in tris.iter().enumerate() {
                    if let Some((t, _, _)) =
                        tri.intersect(origin, dir, 1e-4, 1e3)
                        && brute.map(|(bt, _)| t < bt).unwrap_or(true)
                    {
                        brute = Some((t, i as u32));
                    }
                }
                match (hit, brute) {
                    (Some(h), Some((t, _))) => {
                        assert!((h.t - t).abs() < 1e-4);
                        // Shared edges can be hit by either triangle at the
                        // same distance, so only the distance is compared.
                        assert!((h.triangle as usize) < tris.len());
                    }
                    (None, None) => {}
                    other => panic!("mismatch: {other:?}"),
                }
            }
        }
    }

    #[test]
    fn occlusion_matches_intersection() {
        let tris = quad();
        let bvh = Bvh::build(&tris);
        let origin = Vec3::new(0.0, 0.0, 1.0);
        let down = Vec3::new(0.0, 0.0, -1.0);
        assert!(bvh.occluded(&tris, origin, down, 1e-4, 10.0));
        assert!(!bvh.occluded(&tris, origin, down, 1e-4, 0.5));
        let sideways = Vec3::new(1.0, 0.0, 0.0);
        assert!(!bvh.occluded(&tris, origin, sideways, 1e-4, 10.0));
    }

    #[test]
    fn flatten_roundtrips_counts() {
        let tris = grid(4);
        let bvh = Bvh::build(&tris);
        let flat = bvh.flatten();
        assert_eq!(flat.nodes.len(), bvh.nodes().len());
        assert_eq!(flat.primitives, bvh.primitives());
        let (a, b) = flat.nodes[0].pack();
        assert!(a.w.is_finite() && b.w.is_finite());
    }

    #[test]
    fn non_finite_rays_are_rejected() {
        let tris = quad();
        let bvh = Bvh::build(&tris);
        assert!(
            bvh.intersect(
                &tris,
                Vec3::new(f32::NAN, 0.0, 1.0),
                Vec3::new(0.0, 0.0, -1.0),
                0.0,
                1.0
            )
            .is_none()
        );
        assert!(!bvh.occluded(
            &tris,
            Vec3::zero(),
            Vec3::new(0.0, f32::NAN, -1.0),
            0.0,
            1.0
        ));
    }
}
