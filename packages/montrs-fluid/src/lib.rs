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

//! `montrs-fluid` — the deterministic CPU fluid stack of MontRS
//! (Apache-2.0 / MIT).
//!
//! Everything in this crate is pure Rust, single threaded and free of GPU,
//! FFI, wall-clock and unseeded randomness: the same inputs always produce
//! bit-identical state, on every run and on every platform.
//!
//! # Families
//!
//! | Module | Purpose |
//! |--------|---------|
//! | [`liquid`] | APIC particle/grid liquid with cut-cell solids, viscosity, surface tension and thin-sheet handling |
//! | [`surface`] | anisotropic surface reconstruction, wet plates/films/shells, liquid skin, whitewater, wakes and wetmaps |
//! | [`impact`] | two-way solid/fluid coupling against analytic and sphere/box colliders |
//! | [`ocean`] | multi-cascade FFT ocean, interactive waves, coastal/shallow-water handling, slope filtering, foam/optics descriptors |
//! | [`river`] | rivulets with contact-angle hysteresis and coalescence, watershed/hydraulics/rapids helpers |
//! | [`pyro`] | staggered MAC Navier–Stokes with dust, plume, electric arcs, cryo, embers and frost |
//! | [`drape`] | relaxation pass for settling fluid-derived surfaces, plus the shared collider types |
//!
//! # Determinism contract
//!
//! Every solver implements [`core::Solver`]: a fixed-step
//! [`core::StepConfig`], a per-step [`core::Receipt`], versioned and
//! checksummed checkpoints and a bit-exact state hash. See
//! `docs/invariants.md` for the package rules.
//!
//! # Degenerate input
//!
//! No public entry point panics. Degenerate parameters, empty grids and
//! malformed checkpoints return [`error::FluidError`].

#![forbid(unsafe_code)]

pub mod core;
pub mod drape;
pub mod error;
pub mod field;
pub mod impact;
pub mod kernel;
pub mod liquid;
pub mod mac;
pub mod ocean;
pub mod pyro;
pub mod river;
pub mod sparse;
pub mod surface;

pub use core::{
    CHECKPOINT_VERSION, CheckpointError, CheckpointReader, CheckpointWriter,
    ConfigError, Receipt, Solver, StepConfig, fnv1a64, hash_f64s, hash_u64s,
};
pub use error::{FluidError, FluidResult};
pub use field::{ScalarField2, ScalarField3};
pub use kernel::{Stencil1, TrilinearWeights};
pub use mac::MacGrid;
pub use sparse::{SolveStats, SparseBuilder, SparseSymmetric};
