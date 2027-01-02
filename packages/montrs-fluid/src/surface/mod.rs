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

//! Fluid surface reconstruction and everything that hangs off the surface:
//! anisotropic level sets, wet plates and shells, liquid skin, whitewater,
//! wakes and wetmaps.
//!
//! | Submodule | Purpose |
//! |-----------|---------|
//! | [`surfacer`] | anisotropic level-set reconstruction from particles |
//! | [`wet`] | wet plates, films, shells and wetmaps |
//! | [`whitewater`] | spray, foam, bubbles and surface wakes |
//! | [`spill`] | film spill-off plus liquid skin and web helpers |
//!
//! Every routine here is a pure function of its inputs plus an explicit seed
//! where randomness is involved, so the same inputs always reproduce the same
//! surface.

pub mod spill;
pub mod surfacer;
pub mod wet;
pub mod whitewater;

pub use spill::{
    SpillConfig, SpillField, SpillStats, liquid_skin_edges, mean_edge_length,
    web_stretch,
};
pub use surfacer::{SurfacerConfig, anisotropic_level_set};
pub use wet::{WetConfig, WetPlate, WetStats, shell_mask, wetmap_from_film};
pub use whitewater::{
    WakeField, Whitewater, WhitewaterConfig, WhitewaterKind,
    WhitewaterParticle, WhitewaterStats,
};
