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

//! `montrs-scene` - scene graph, cameras, lights, materials and asset
//! formats for the MontRS 3D stack (Apache-2.0 / MIT).
//!
//! `montrs-scene` is the data layer of the 3D stack: it owns what a scene
//! *is* (nodes, transforms, cameras, lights, materials, meshes, textures,
//! rigs) and how it is stored (glTF/GLB, quantized meshes, texture blobs).
//! It never touches a GPU; `montrs-3d` renders it.
//!
//! # Conventions
//!
//! - Right-handed, `-Z` forward, `+Y` up, metres. Clip-space depth is
//!   `[0, 1]` (the convention used by `montrs_math::Matrix4::perspective`).
//! - Scene-graph transforms are `f64`; mesh and texture payloads are `f32`
//!   or 8-bit, because that is what asset containers store.
//! - Every collection iterates in a deterministic order: node ids ascend,
//!   children keep insertion order, name maps are `BTreeMap`s.
//! - Nothing in this crate panics on degenerate input: fallible operations
//!   return `Option` or a `thiserror` error.
//!
//! See `docs/invariants.md` for the package rules.

pub mod camera;
pub mod checksum;
pub mod codec;
pub mod gltf;
pub mod light;
pub mod material;
pub mod mesh;
pub mod node;
pub mod pattern;
pub mod rig;
pub mod scene;
pub mod texture;

pub use camera::{Camera, CameraId};
pub use light::{Light, LightId};
pub use material::{Material, MaterialId, MaterialLibrary};
pub use mesh::{Mesh, MeshId};
pub use montrs_math as math;
pub use node::{Node, NodeArena, NodeAttachments, NodeId};
pub use pattern::{PatternDescriptor, PatternKind};
pub use rig::{AnimationClip, Skin, SkinId};
pub use scene::{Scene, SceneError};
pub use texture::{Texture, TextureId};
