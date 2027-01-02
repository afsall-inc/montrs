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

//! Drape: the relaxation pass that settles fluid-derived surfaces, plus the
//! analytic collider vocabulary shared by the liquid, impact, surface and pyro
//! modules.
//!
//! Two things live here:
//!
//! 1. [`collider`] — [`Collider`], [`Kinematic`] and the [`AnalyticCollider`]
//!    trait: the signed-distance description of solids that the cut-cell
//!    apertures, the particle collision pass and the two-way coupling all
//!    evaluate.
//! 2. [`relax`] — [`DrapeField`], a height field relaxed towards a smooth,
//!    penetration-free surface, one fixed-order pass at a time.
//!
//! Everything is deterministic: colliders are visited in index order, nodes in
//! row-major order, and no pass depends on wall-clock time or randomness.

pub mod collider;
pub mod relax;

pub use collider::{
    AnalyticCollider, Collider, Kinematic, combined_signed_distance,
    nearest_collider,
};
pub use relax::{CONTACT_TOLERANCE, DrapeConfig, DrapeField, DrapeStats};
