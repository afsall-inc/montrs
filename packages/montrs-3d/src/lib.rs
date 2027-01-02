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

//! `montrs-3d` - the MontRS 3D engine (Apache-2.0 / MIT).
//!
//! One engine, three execution modes:
//!
//! - **Browser** — WASM + WebGPU (WebGL2 fallback): real-time PBR, then
//!   progressive path tracing with a software BVH in compute.
//! - **Native** — wgpu on Vulkan/Metal/DX12: full-quality path tracing and
//!   long-running renders.
//! - **Hybrid** — native bakes lighting into a portable artifact the browser
//!   plays back, and can stream progressive tiles to a browser live.
//!
//! The same scene description, material model and deterministic sampling
//! drive every mode. A slow, exact [`backend::CpuReference`] backend is always
//! compiled in and is the source of truth for tests and golden images.
//!
//! See `docs/invariants.md` for the package rules.

pub mod backend;
pub mod bake;
pub mod bvh;
pub mod camera;
pub mod demos;
pub mod denoise;
pub mod error;
#[cfg(feature = "gpu")]
pub mod gpu;
#[cfg(feature = "gpu")]
pub mod gpu_raster;
pub mod image;
pub mod interactive;
pub mod layout;
pub mod mode;
pub mod pathtrace;
pub mod scene;
pub mod shaders;
pub mod surface;

pub use bake::{BakeArtifact, BakeConfig, BakePatch, LightmapBaker};
pub use bvh::{Aabb, Bvh, Triangle};
pub use camera::{Camera, Ray};
pub use demos::{DemoId, DemoInfo, DemoScene, SimId, SimInfo, SimScene};
pub use error::{Error, Result};
pub use image::{FrameBuffer, LinearRgba};
pub use mode::{Backend, Mode, QualityTier};
pub use montrs_math as math;
pub use pathtrace::{PathTraceConfig, PathTracer, Tile};
pub use scene::{Material, Mesh, RenderScene};
pub use surface::{Bsdf, StandardSurface};
