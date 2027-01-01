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

//! Contact kernel: BVH queries, exact predicates, manifolds, untangling and
//! pinch handling.
//!
//! This module is the shared geometric core of the solid solvers. It has no
//! state of its own and never touches a wall clock, a thread or a hash map, so
//! every function is a pure, reproducible function of its inputs.
//!
//! # Layout
//!
//! | Submodule | Role |
//! |---|---|
//! | [`geom`] | Axis-aligned boxes, rays, planes, closest-point queries |
//! | [`predicates`] | Orientation / segment-triangle predicates and the tolerance policy |
//! | [`bvh`] | Deterministic bounding volume hierarchy and its queries |
//! | [`mesh`] | Indexed triangle meshes |
//! | [`solid`] | Convex solids, mass properties and plane cuts |
//! | [`manifold`] | Contact manifolds, warm starting, untangling, pinches |
//!
//! # Tolerance policy
//!
//! Predicates are evaluated in `f64` with plain determinant formulas, and a
//! determinant within `absolute + relative * scale` of zero is reported as
//! [`predicates::Side::Zero`], meaning *degenerate*. Callers must handle
//! `Zero` explicitly and must never assume an orientation. See
//! [`predicates`] for the full policy.
//!
//! # Ordering
//!
//! Every query returns its results in a canonical order (by primitive id, or
//! by distance then primitive id), so callers can hash query results and get
//! identical values on every platform.

pub mod bvh;
pub mod geom;
pub mod manifold;
pub mod mesh;
pub mod predicates;
pub mod solid;

pub use bvh::{Bvh, BvhPrim, ClosestPoint, PrimShape, RayHit};
pub use geom::{Aabb, Plane, Ray, TrianglePoint};
pub use manifold::{
    ContactPoint, Manifold, Pinch, UntanglePolicy, UntangleReport,
    detect_pinches, feature_id, soften_pinches,
};
pub use mesh::TriMesh;
pub use predicates::{Side, Tolerance};
pub use solid::{ConvexSolid, Cut, MassProperties};

/// Errors produced by the contact kernel.
///
/// Every fallible entry point in this module returns one of these instead of
/// panicking, so degenerate input is always explicit.
#[derive(Clone, Debug, PartialEq, thiserror::Error)]
pub enum ContactError {
    /// A geometric value was `NaN` or infinite.
    #[error("{what} is not finite")]
    NonFinite {
        /// Human-readable name of the offending value.
        what: &'static str,
    },
    /// A triangle index pointed past the end of the vertex array.
    #[error("index {index} is out of range for {count} vertices")]
    IndexOutOfRange {
        /// The offending index.
        index: u32,
        /// Number of vertices available.
        count: usize,
    },
    /// A convex hull needs at least four distinct points.
    #[error("a convex solid needs at least four distinct points")]
    TooFewPoints,
    /// The point set is larger than [`solid::MAX_HULL_POINTS`].
    #[error("point set is too large for the hull builder")]
    TooManyPoints,
    /// The points are coplanar or otherwise enclose no volume.
    #[error("the point set does not enclose a volume")]
    DegenerateHull,
    /// An extent (radius, half extent, half height) was zero or negative.
    #[error("{what} must be positive")]
    NonPositiveExtent {
        /// Human-readable name of the offending extent.
        what: &'static str,
    },
    /// A density or mass was zero, negative or non-finite.
    #[error("{what} must be finite and positive")]
    NonPositive {
        /// Human-readable name of the offending value.
        what: &'static str,
    },
}

#[cfg(test)]
mod tests {
    use super::*;
    use montrs_math::DVec3;

    #[test]
    fn errors_display_their_context() {
        let err = ContactError::NonFinite {
            what: "mesh vertex",
        };
        assert_eq!(err.to_string(), "mesh vertex is not finite");
        let err = ContactError::IndexOutOfRange { index: 4, count: 2 };
        assert_eq!(err.to_string(), "index 4 is out of range for 2 vertices");
        let err = ContactError::NonPositiveExtent { what: "radius" };
        assert_eq!(err.to_string(), "radius must be positive");
        assert!(ContactError::TooFewPoints.to_string().contains("four"));
    }

    #[test]
    fn re_exports_are_usable_together() {
        let tol = Tolerance::default();
        let solid = ConvexSolid::from_box(DVec3::splat(0.5)).expect("box");
        let mesh =
            TriMesh::new(solid.vertices.clone(), solid.triangles.clone())
                .expect("mesh");
        let bvh = mesh.bvh();
        assert_eq!(bvh.len(), solid.triangles.len());

        let hit = bvh
            .ray_cast(
                DVec3::new(0.0, 0.0, 5.0),
                DVec3::new(0.0, 0.0, -1.0),
                10.0,
            )
            .expect("ray hit");
        assert!((hit.t - 4.5).abs() < 1e-9);

        let plane =
            Plane::from_point_normal(DVec3::zero(), DVec3::new(0.0, 0.0, 1.0))
                .unwrap();
        assert!(plane.signed_distance(DVec3::new(0.0, 0.0, 2.0)) > 0.0);
        assert_eq!(tol.classify(0.0, 1.0), Side::Zero);

        let mut manifold =
            Manifold::new(0, 1, DVec3::new(0.0, 1.0, 0.0)).expect("manifold");
        manifold.add_point(DVec3::zero(), 0.01, 0);
        let report = manifold.untangle(&UntanglePolicy::default());
        assert_eq!(report.clamped, 0);
        assert!(feature_id(0, 1, 0) != 0);
        assert!(detect_pinches(&[manifold], 0.1, 0.9).is_empty());
    }

    #[test]
    fn solid_cut_uses_the_shared_error_type() {
        let err = ConvexSolid::from_points(&[DVec3::zero(); 4]).unwrap_err();
        assert!(matches!(err, ContactError::TooFewPoints));
    }
}
