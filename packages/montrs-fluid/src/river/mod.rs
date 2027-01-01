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

//! Rivulets and river flow: droplets and thin sheets over a height field with
//! contact-angle hysteresis and coalescence, plus hydraulics, D8 watershed
//! routing and rapids descriptors.
//!
//! | Submodule | Purpose |
//! |-----------|---------|
//! | [`rivulet`] | [`RivuletWorld`] solver: droplets, film sheet, hysteresis, coalescence |
//! | [`flow`] | Manning/Froude/Reynolds helpers, stream power, watershed routing, rapids classification |
//!
//! Everything is deterministic: droplets are visited in index order, faces and
//! grid nodes in row-major order, and watershed routing uses a fixed neighbour
//! order with linear-index tie-breaking.

pub mod flow;
pub mod rivulet;

pub use flow::{
    RapidsClass, RapidsDescriptor, flow_accumulation, froude, hydraulic_radius,
    manning_velocity, rapids_descriptor, reynolds, steepest_descent,
    stream_power, trace_channel, watershed_basins,
};
pub use rivulet::{
    RivuletDroplet, RivuletParams, RivuletStats, RivuletWorld, droplet_radius,
};
