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

//! Rigid-body dynamics: shapes, bodies, narrowphase, constraint solver, joints,
//! continuous collision detection and raycast vehicles.
//!
//! The module is a deterministic, allocation-friendly rewrite of the classic
//! impulse-based rigid-body pipeline:
//!
//! | Submodule | Role |
//! |---|---|
//! | [`shape`] | Collision shapes, support mapping, bounds, mass properties, ray casts |
//! | [`body`] | Pose, velocities, mass properties, sleeping |
//! | [`broadphase`] | Sweep-and-prune pair generation |
//! | [`gjk`] | GJK distance and EPA penetration on support mappings |
//! | [`clip`] | Box/box SAT and reference-face clipping |
//! | [`narrowphase`] | Contact manifolds for every shape pair |
//! | [`solver`] | Projected Gauss-Seidel constraint rows with warm starting |
//! | [`joint`] | Ball, hinge, slider, fixed, distance and breakable joints |
//! | [`ccd`] | Conservative advancement against tunnelling |
//! | [`vehicle`] | Raycast suspension and tyre friction |
//! | [`world`] | The [`World`] simulation and its [`crate::core::Solver`] impl |
//!
//! # Conventions
//!
//! - Contact normals always point from body A towards body B.
//! - `RigidBody::position` is the body origin; `linear_velocity` is the
//!   velocity of the centre of mass.
//! - Capsules and cylinders are aligned with the local `Y` axis.
//!
//! # Determinism
//!
//! No wall clock, no threads, no hash-map iteration and no unseeded
//! randomness. Every ordered collection is sorted by an explicit key before it
//! influences the simulation, so a replay from the same checkpoint reproduces
//! the same state hash bit for bit.

pub mod body;
pub mod broadphase;
pub mod clip;
pub mod error;
pub mod gjk;
pub mod narrowphase;
pub mod shape;
pub mod solver;

pub use body::{BodyKind, RigidBody};
pub use broadphase::{CandidatePair, sweep_and_prune};
pub use error::RigidError;
pub use shape::{Shape, ShapeHit};
pub use solver::SolverParams;
