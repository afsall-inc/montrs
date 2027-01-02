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

pub mod add;
pub mod add_blocks;
pub mod add_registry;
pub mod agent;
#[cfg(feature = "auth")]
pub mod auth;
pub mod bench;
pub mod build;
pub mod clean;
pub mod dev_watch;
pub mod e2e;
pub mod env;
pub mod expand;
pub mod fmt;
pub mod generate;
pub mod install;
pub mod lock;
pub mod mcp;
pub mod new;
pub mod packs;
pub mod run;
pub mod serve;
pub mod serve_dylib;
pub mod services;
pub mod shell;
pub mod sketch;
pub mod spec;
pub mod test;
pub mod ui_init;
pub mod upgrade;
pub mod verify;
pub mod watch;

/// What kind of rebuild a source change triggered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RebuildKind {
    /// Non-`.rs` source or client-reachable `.rs` — full frontend + server.
    Full,
    /// Server-only `.rs` edit (`main.rs`, `src/bin/`, `server/`) — the WASM
    /// client never links these, so only the SSR binary is rebuilt.
    ServerOnly,
}

/// Whether a `.rs` file is compiled only into the SSR binary — never into the
/// WASM client. These are the `[[bin]]` entries and any `server/`/`bin/` tree;
/// the app `lib` and everything it transitively uses go into both, so they
/// force a frontend rebuild to keep hydration markers in sync.
pub fn is_server_only_rs(path: &Path) -> bool {
    let file = path.file_name().and_then(|n| n.to_str());
    if file == Some("main.rs") {
        return true;
    }
    path.components().any(|c| {
        let s = c.as_os_str().to_string_lossy();
        s == "bin" || s == "server"
    })
}

use montrs_build::Pipeline;
use std::path::Path;

/// Resolve managed tool binary paths from the install directory and
/// set them on the pipeline so the build doesn't depend on PATH.
pub fn resolve_pipeline_bins(pipeline: &mut Pipeline) {
    if let Some(path) = montrs_tool::managed_bin_path(
        "tailwindcss",
        "tailwindcss",
        Path::new("."),
    ) {
        pipeline.tailwind_bin = Some(path);
    }
    if let Some(path) = montrs_tool::managed_bin_path(
        "wasm-bindgen",
        "wasm-bindgen",
        Path::new("."),
    ) {
        pipeline.wasm_bindgen_bin = Some(path);
    }
}
