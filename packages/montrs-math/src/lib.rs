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

//! `montrs-math` - shared deterministic math for the MontRS 3D stack
//! (Apache-2.0 / MIT).
//!
//! One math vocabulary for every MontRS package that needs vectors,
//! rotations, sampling, noise, dense linear algebra, exact time or colour.
//! The crate has no MontRS dependencies, so it compiles unchanged for native
//! targets and `wasm32-unknown-unknown`.
//!
//! # Determinism
//!
//! - No wall clock and no unseeded randomness anywhere in this crate.
//! - Every sampler and noise function is seeded and reproducible.
//! - `f64` is used wherever exactness matters (dense solves, predicates,
//!   exact time).
//! - Fallible operations return `Option`/`Result`; nothing here panics on
//!   degenerate input.
//!
//! See `docs/invariants.md` for the package rules.

pub mod color;
pub mod eig;
pub mod linalg;
pub mod mat;
pub mod noise;
pub mod quat;
pub mod rng;
pub mod sampling;
pub mod scalar;
pub mod time;
pub mod vec;

pub use color::{Rgb, Rgba};
pub use eig::{Eigen, Svd};
pub use linalg::{Lu, Matrix, Qr};
pub use mat::{
    DMat3, DMat4, DTransform, Mat3, Mat4, Matrix3, Matrix4, Transform,
    Transform32,
};
pub use quat::{DQuat, Quat, Quaternion};
pub use rng::{Pcg32, SplitMix64};
pub use scalar::{Scalar, clamp, lerp, remap, saturate, smoothstep};
pub use time::{Ease, FrameRate, Nanos, Rational};
pub use vec::{
    DVec2, DVec3, DVec4, Vec2, Vec3, Vec4, Vector2, Vector3, Vector4,
};
