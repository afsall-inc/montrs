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

//! Cloth simulation: two solvers sharing one rest-mesh description.
//!
//! - [`XpbdCloth`] is a small-step XPBD solver with distance, shear and
//!   dihedral bend constraints, long-range attachments, plasticity,
//!   aerodynamic drag and lift, tearing and fraying, self-collision and
//!   tailoring seams.
//! - [`AvbdCloth`] is an augmented vertex block descent solver with barrier
//!   contact, augmented-Lagrangian Coulomb friction, conservative or
//!   BDF2-stable time stepping, self-contact, seams, inflatable chambers and
//!   triangle-mesh continuous collision detection.
//!
//! Both implement [`crate::core::Solver`], so they advance in fixed steps,
//! hash deterministically and checkpoint losslessly.

mod collide;
mod mesh;
mod xpbd;

pub use collide::{
    Collider, TriangleContact, TriangleMeshCollider, closest_point_on_triangle,
    point_triangle_toi,
};
pub use mesh::{ClothError, ClothMesh, EdgeOpposite};
pub use xpbd::{
    AeroParams, BendConstraint, ConstraintKind, DistanceConstraint,
    LongRangeAttachment, PlasticityParams, TearParams, XpbdCloth, XpbdParams,
    dihedral_angle_gradient,
};
