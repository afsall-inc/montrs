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

//! montrs-build: the MontRS build system.
//!
//! One crate with three modules plus the concrete pipeline:
//!
//! - [`core`] — the `BuildPipeline` trait and configuration types;
//! - [`watch`] — debounced file watching and the live-reload socket;
//! - [`serve`] — the static dev server and the "compiling…" fallback page;
//! - [`Pipeline`] — the concrete implementation of [`core::BuildPipeline`].
//!
//! Everything the three modules export is re-exported at the crate root, so
//! `montrs_build::{BuildPipeline, Pipeline, WatchOptions, ServeConfig}` all
//! resolve without naming a module.

pub mod core;
pub mod serve;
pub mod watch;

mod pipeline;

pub use core::*;
pub use pipeline::Pipeline;
pub use serve::*;
pub use watch::*;

/// Base RUSTFLAGS for every cargo invocation in the pipeline.
const BASE_RUSTFLAGS: &str = "--cfg erase_components";

/// Compose RUSTFLAGS from the pipeline base plus an optional caller extension.
///
/// The extension comes from `MONTRS_RUSTFLAGS_EXTRA`, which the hot-patch dev
/// loop uses to pass `-Zcross-crate-inline-threshold=never` so dependency-crate
/// edits stay patchable (see `docs/tooling/hot-reload.md`).
fn compose_rustflags(extra: Option<&str>) -> String {
    match extra.map(str::trim).filter(|e| !e.is_empty()) {
        Some(extra) => format!("{BASE_RUSTFLAGS} {extra}"),
        None => BASE_RUSTFLAGS.to_string(),
    }
}

/// Run a cargo command, streaming its output to the terminal while capturing
/// it.
///
/// Automatically sets RUSTFLAGS to enable Leptos `erase_components` for
/// reduced type-depth and faster compiles. On failure the full compiler
/// output is returned as the error message so the dev server can forward it
/// to the browser error overlay.
pub fn run_cargo(args: &[String], leptos_watch: bool) -> anyhow::Result<()> {
    use std::{
        io::{BufRead, BufReader},
        process::{Command, Stdio},
    };

    let extra = std::env::var("MONTRS_RUSTFLAGS_EXTRA").ok();
    let mut command = Command::new("cargo");
    command
        .env("RUSTFLAGS", compose_rustflags(extra.as_deref()))
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    // Enable Leptos hot-reload markers only when BOTH sides agree: the SSR
    // server (dev profile) and the WASM client (`hot` profile) are both built
    // with `debug_assertions`, so both emit the `<!--hot-reload|id|-->` markers
    // and hydration stays consistent. Setting this for only one side makes
    // `tachys` hydration panic (`failed_to_cast_*`).
    if leptos_watch {
        command.env("LEPTOS_WATCH", "1");
    }

    let mut child = command.spawn()?;

    let stdout = child.stdout.take().expect("piped stdout");
    let stderr = child.stderr.take().expect("piped stderr");

    let out_handle = std::thread::spawn(move || {
        let mut buf = String::new();
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            println!("{line}");
            buf.push_str(&line);
            buf.push('\n');
        }
        buf
    });
    let err_handle = std::thread::spawn(move || {
        let mut buf = String::new();
        for line in BufReader::new(stderr).lines().map_while(Result::ok) {
            eprintln!("{line}");
            buf.push_str(&line);
            buf.push('\n');
        }
        buf
    });

    let status = child.wait()?;
    let mut text = out_handle.join().unwrap_or_default();
    text.push_str(&err_handle.join().unwrap_or_default());

    if !status.success() {
        anyhow::bail!("{}", text.trim());
    }
    Ok(())
}

/// Run tailwindcss CLI on the input file to produce the output file.
/// `bin` is an optional path to the tailwindcss binary (e.g. a managed install).
pub fn run_tailwind(
    bin: Option<&std::path::Path>,
    input: &std::path::Path,
    output: &std::path::Path,
) -> anyhow::Result<()> {
    let mut cmd = match bin {
        Some(path) => std::process::Command::new(path),
        None => std::process::Command::new("tailwindcss"),
    };
    let status = cmd
        .arg("-i")
        .arg(input)
        .arg("-o")
        .arg(output)
        .stdout(std::process::Stdio::inherit())
        .stderr(std::process::Stdio::inherit())
        .status()?;
    if !status.success() {
        anyhow::bail!(
            "tailwindcss failed. Run `montrs install` to ensure it is \
             installed."
        );
    }
    Ok(())
}

/// Copy a directory recursively.
pub fn copy_dir(
    src: &std::path::Path,
    dst: &std::path::Path,
) -> anyhow::Result<()> {
    if src.exists() {
        fs_extra::dir::copy(
            src,
            dst,
            &fs_extra::dir::CopyOptions::new()
                .overwrite(true)
                .content_only(true),
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rustflags_default_to_base() {
        assert_eq!(compose_rustflags(None), BASE_RUSTFLAGS);
        assert_eq!(compose_rustflags(Some("   ")), BASE_RUSTFLAGS);
    }

    #[test]
    fn rustflags_append_extra() {
        assert_eq!(
            compose_rustflags(Some("-Zcross-crate-inline-threshold=never")),
            "--cfg erase_components -Zcross-crate-inline-threshold=never"
        );
    }
}
