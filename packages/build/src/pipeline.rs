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

use crate::{copy_dir, run_cargo, run_tailwind};
use anyhow::{Result, anyhow};
use montrs_build_core::{BuildPipeline, find_workspace_target_dir};
use montrs_metadata::MontrsMetadata;
use std::{
    path::{Path, PathBuf},
    process::Command,
};

/// The MontRS build pipeline.
pub struct Pipeline {
    pub meta: MontrsMetadata,
    pub project_root: PathBuf,
    pub site_root: PathBuf,
    pub pkg_dir: PathBuf,
    pub server_bin_name: String,
    pub workspace_target_dir: PathBuf,
    /// Whether to build optimized (--release) artifacts.
    pub release: bool,
    /// Build both halves with `debug_assertions` + `LEPTOS_WATCH` so the
    /// hot-reload markers match between SSR and the WASM client (dev only).
    pub hot_reload: bool,
    /// Path to the Tailwind CSS binary (managed install override).
    pub tailwind_bin: Option<PathBuf>,
    /// Path to the wasm-bindgen binary (managed install override).
    pub wasm_bindgen_bin: Option<PathBuf>,
}

impl Pipeline {
    pub fn from_root(root: &Path) -> Result<Self> {
        let root = root.canonicalize()?;
        let meta = MontrsMetadata::from_file(root.join("montrs.toml"))?;
        let site_root = root.join(&meta.serve.site_root);
        let pkg_dir = site_root.join(&meta.serve.site_pkg_dir);
        let workspace_target = find_workspace_target_dir(&root)?;
        let release = meta.serve.release;
        let server_bin_name = meta
            .serve
            .package
            .as_deref()
            .unwrap_or("app")
            .replace('-', "_")
            + "-ssr";

        Ok(Self {
            meta,
            project_root: root.to_path_buf(),
            site_root,
            pkg_dir,
            server_bin_name,
            workspace_target_dir: workspace_target,
            release,
            hot_reload: false,
            tailwind_bin: None,
            wasm_bindgen_bin: None,
        })
    }

    /// Directory that cargo builds artifacts into for the current profile.
    fn profile_dir(&self) -> &'static str {
        if self.release { "release" } else { "debug" }
    }

    /// Path to the compiled SSR server binary, with `.exe` on Windows.
    pub fn server_bin_path(&self) -> PathBuf {
        let mut name = self.server_bin_name.clone();
        if cfg!(windows) && !name.ends_with(".exe") {
            name.push_str(".exe");
        }
        self.workspace_target_dir
            .join(self.profile_dir())
            .join(name)
    }

    /// Args for `cargo build` of the SSR server binary.
    ///
    /// Order matters: the `--features` value must immediately follow the
    /// `--features` flag, other flags come after.
    pub fn server_args(&self) -> Vec<String> {
        server_build_args(
            self.meta.serve.package.as_deref().unwrap_or("app"),
            &self.meta.serve.bin_features,
            self.meta.serve.bin_default_features,
            self.release,
        )
    }

    fn build_frontend_args(&self) -> Vec<String> {
        let pkg = self.meta.serve.package.as_deref().unwrap_or("app");
        frontend_build_args(
            pkg,
            &self.meta.serve.lib_features,
            self.meta.serve.lib_default_features,
            self.hot_reload,
        )
    }

    fn bundle_wasm(&self) -> Result<()> {
        std::fs::create_dir_all(&self.pkg_dir)?;

        let lib_name = self
            .meta
            .serve
            .package
            .as_deref()
            .unwrap_or("app")
            .replace('-', "_");

        // Matches the profile chosen in `frontend_build_args`: `hot` during
        // hot-reload dev builds, otherwise `release`.
        let wasm_profile = if self.hot_reload { "hot" } else { "release" };
        let wasm_target_dir = self
            .workspace_target_dir
            .join("wasm32-unknown-unknown")
            .join(wasm_profile);

        let wasm_file = wasm_target_dir.join(format!("{}.wasm", lib_name));

        if !wasm_file.exists() {
            return Err(anyhow!(
                "WASM file not found at {}. Did the wasm32-unknown-unknown \
                 build succeed?",
                wasm_file.display()
            ));
        }

        let mut cmd = match &self.wasm_bindgen_bin {
            Some(path) => Command::new(path),
            None => Command::new("wasm-bindgen"),
        };
        let output = cmd
            .arg("--target")
            .arg("web")
            .arg("--no-typescript")
            .arg("--out-dir")
            .arg(&self.pkg_dir)
            .arg("--out-name")
            .arg("front")
            .arg(&wasm_file)
            .output();

        // Streaming `wasm-bindgen` is mandatory: without the JS bindings shim
        // (`front.js`) the hydration bootstrap 404s and the app silently stays
        // static SSR — no clicks, no hover, no theme toggle. Never fall back to
        // copying the raw `.wasm`; fail loudly with an actionable message.
        match output {
            Ok(o) if o.status.success() => {
                println!(" wasm-bindgen completed successfully");
            }
            Ok(o) => {
                let stderr = String::from_utf8_lossy(&o.stderr);
                return Err(anyhow!(
                    "wasm-bindgen failed to process the WASM \
                     bundle.\n{}\nHint: run `montrs install` to install a \
                     wasm-bindgen CLI that matches the `wasm-bindgen` crate \
                     version used by the app (a version mismatch produces \
                     exactly this error).",
                    stderr.trim()
                ));
            }
            Err(e) => {
                return Err(anyhow!(
                    "could not run wasm-bindgen: {e}.\nHint: run `montrs \
                     install` to install wasm-bindgen."
                ));
            }
        }

        for artifact in ["front.js", "front_bg.wasm"] {
            let path = self.pkg_dir.join(artifact);
            if !path.exists() {
                return Err(anyhow!(
                    "wasm-bindgen reported success but did not produce {}",
                    path.display()
                ));
            }
        }

        // `--out-name front` produces `front.js` + `front_bg.wasm`. Remove any
        // stale `front.wasm` (a leftover from older raw-copy fallbacks) so the
        // browser never downloads the giant unprocessed build.
        let stale = self.pkg_dir.join("front.wasm");
        if stale.exists() {
            let _ = std::fs::remove_file(&stale);
        }

        // Production builds shrink the bundle with `wasm-opt` when it is on
        // PATH (or pointed at by `MONTRS_WASM_OPT`). Dev builds skip it: `-Oz`
        // takes seconds and hot reloads must stay fast.
        if !self.hot_reload {
            self.optimize_wasm();
        }
        self.report_wasm_size();

        Ok(())
    }

    /// Run `wasm-opt -Oz` over the bundled module, in place.
    ///
    /// Optional by design: a missing or incompatible `wasm-opt` only prints a
    /// hint and keeps the wasm-bindgen output, so a build never fails because
    /// of an optional size optimization.
    fn optimize_wasm(&self) {
        let wasm = self.pkg_dir.join("front_bg.wasm");
        if !wasm.exists() {
            return;
        }
        let bin = std::env::var_os("MONTRS_WASM_OPT")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("wasm-opt"));
        let before = file_size(&wasm);
        let tmp = self.pkg_dir.join("front_bg.opt.wasm");
        let output = Command::new(&bin)
            .arg("-Oz")
            .arg("--all-features")
            .arg("-o")
            .arg(&tmp)
            .arg(&wasm)
            .output();
        match output {
            Ok(o) if o.status.success() => match std::fs::rename(&tmp, &wasm) {
                Ok(()) => {
                    let after = file_size(&wasm);
                    println!(
                        " wasm-opt: {} -> {} ({})",
                        human_bytes(before),
                        human_bytes(after),
                        percent_saved(before, after)
                    );
                }
                Err(e) => {
                    let _ = std::fs::remove_file(&tmp);
                    println!(
                        " wasm-opt produced output but could not be moved \
                         into place: {e}"
                    );
                }
            },
            Ok(o) => {
                let _ = std::fs::remove_file(&tmp);
                let stderr = String::from_utf8_lossy(&o.stderr);
                println!(
                    " wasm-opt skipped (exit {}): {}",
                    o.status,
                    stderr.lines().next().unwrap_or("").trim()
                );
            }
            Err(_) => {
                println!(
                    " wasm-opt not found; keeping the unoptimized bundle. \
                     Install binaryen and put `wasm-opt` on PATH (or set \
                     MONTRS_WASM_OPT) to shrink it."
                );
            }
        }
    }

    /// Print the bundled client size so size regressions are visible in CI.
    fn report_wasm_size(&self) {
        let wasm = self.pkg_dir.join("front_bg.wasm");
        if wasm.exists() {
            println!(" Client bundle: {}", human_bytes(file_size(&wasm)));
        }
    }

    /// Build the project's own native binary — the desktop shell crate that
    /// embeds the webview. Site assets come from `build_all`, which the caller
    /// runs first.
    pub fn build_native_shell(&self) -> Result<()> {
        println!(" Building native shell...");
        let mut args = vec!["build".to_string()];
        if self.release {
            args.push("--release".to_string());
        }
        run_cargo(&args, false)?;
        let name = self
            .meta
            .project
            .name
            .as_deref()
            .unwrap_or("app")
            .replace('-', "_");
        let mut binary = self
            .workspace_target_dir
            .join(self.profile_dir())
            .join(name);
        if cfg!(windows) {
            binary.set_extension("exe");
        }
        if binary.exists() {
            println!(" Native shell: {}", binary.display());
        } else {
            println!(
                " Native shell built (binary not found at {}; the project may \
                 name its binary differently)",
                binary.display()
            );
        }
        Ok(())
    }

    /// Cross-compile the app for a mobile target triple.
    ///
    /// Requires the triple's Rust target and its platform toolchain (Android
    /// NDK / Xcode); a missing toolchain surfaces as a cargo error with the
    /// usual rustup hint.
    pub fn build_mobile(&self, triple: &str) -> Result<()> {
        println!(" Building mobile app for {triple}...");
        let mut args = vec![
            "build".to_string(),
            "--target".to_string(),
            triple.to_string(),
        ];
        if self.release {
            args.push("--release".to_string());
        }
        run_cargo(&args, false)?;
        println!(" Mobile app built for {triple}");
        Ok(())
    }
}

fn file_size(path: &Path) -> u64 {
    std::fs::metadata(path).map(|m| m.len()).unwrap_or(0)
}

/// Human-readable byte count (`12.2 MB`, `940 KB`, `512 B`).
fn human_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    let b = bytes as f64;
    if b >= MB {
        format!("{:.1} MB", b / MB)
    } else if b >= KB {
        format!("{:.0} KB", b / KB)
    } else {
        format!("{bytes} B")
    }
}

fn percent_saved(before: u64, after: u64) -> String {
    if before == 0 || after >= before {
        return "no change".to_string();
    }
    format!("-{:.0}%", (before - after) as f64 / before as f64 * 100.0)
}

impl BuildPipeline for Pipeline {
    fn build_server(&self) -> Result<()> {
        println!(" Building SSR server...");
        run_cargo(&self.server_args(), self.hot_reload)?;
        println!(" SSR server built successfully");
        Ok(())
    }

    fn build_frontend(&self) -> Result<()> {
        println!(" Building frontend (WASM)...");
        run_cargo(&self.build_frontend_args(), self.hot_reload)?;
        println!(" Bundling WASM with wasm-bindgen...");
        self.bundle_wasm()?;
        println!(" Frontend built successfully");
        Ok(())
    }

    fn process_tailwind(&self) -> Result<()> {
        if let Some(tw_input) = &self.meta.serve.tailwind_input_file {
            let input = self.project_root.join(tw_input);
            let output = self.site_root.join("main.css");
            if input.exists() {
                println!(" Processing Tailwind CSS...");
                std::fs::create_dir_all(&self.site_root)?;
                run_tailwind(self.tailwind_bin.as_deref(), &input, &output)?;
                println!(" Tailwind CSS processed");
            }
        }
        Ok(())
    }

    fn copy_assets(&self) -> Result<()> {
        if let Some(assets) = &self.meta.serve.assets_dir {
            let src = self.project_root.join(assets);
            if src.exists() {
                println!(" Copying assets...");
                copy_dir(&src, &self.site_root)?;
                println!(" Assets copied");
            }
        }
        Ok(())
    }

    fn generate_index_html(&self) -> Result<()> {
        let index_path = self.site_root.join("index.html");
        let project_name =
            self.meta.project.name.as_deref().unwrap_or("MontRS App");

        let html = format!(
            r#"<!DOCTYPE html>
<html lang="en">
<head>
    <meta charset="utf-8" />
    <meta name="viewport" content="width=device-width, initial-scale=1.0" />
    <title>{project_name}</title>
    <link rel="icon" type="image/svg+xml" href="/favicon.svg" />
    <link rel="icon" type="image/png" sizes="32x32" href="/favicon-32.png" />
    <link rel="apple-touch-icon" href="/favicon-180.png" />
    <link rel="stylesheet" href="/main.css" />
    <link rel="modulepreload" href="/pkg/front.js" />
    <script type="module">
        import init, {{ hydrate }} from '/pkg/front.js';
        init('/pkg/front_bg.wasm').then(() => hydrate());
    </script>
</head>
<body>
    <div id="app"></div>
</body>
</html>"#,
        );
        std::fs::write(&index_path, html)?;
        println!(" Generated index.html");
        Ok(())
    }

    fn build_all(&self) -> Result<()> {
        std::fs::create_dir_all(&self.site_root)?;
        std::fs::create_dir_all(&self.pkg_dir)?;

        // Build the WASM frontend first. It never touches the native server
        // binary, so a server link failure (e.g. the running `*-ssr.exe` is
        // locked on Windows) can no longer discard a freshly built client
        // bundle. The dev supervisor also stops the server before rebuilding,
        // but keeping the cheap, lock-free artifacts first makes the pipeline
        // resilient when called directly (e.g. `montrs build`).
        self.build_frontend()?;
        self.process_tailwind()?;
        self.copy_assets()?;
        self.generate_index_html()?;
        self.build_server()?;

        println!(" Build complete");
        Ok(())
    }

    /// Rebuild only the SSR server — the WASM client is already patched live
    /// by the `view!` hot-reload watcher, so it stays valid. This is the fast
    /// path for non-view `.rs` edits (server logic, comments, non-markup code).
    fn build_server_only(&self) -> Result<()> {
        std::fs::create_dir_all(&self.site_root)?;
        self.build_server()?;
        println!(" Server rebuilt (client unchanged)");
        Ok(())
    }

    fn metadata(&self) -> &MontrsMetadata {
        &self.meta
    }

    fn project_root(&self) -> &Path {
        &self.project_root
    }

    fn site_root(&self) -> &Path {
        &self.site_root
    }

    fn pkg_dir(&self) -> &Path {
        &self.pkg_dir
    }
}

/// Args for `cargo build` of the WASM frontend (hydrate client).
///
/// Order matters: the `--features` value must immediately follow the
/// `--features` flag; other flags come after.
fn frontend_build_args(
    pkg: &str,
    lib_features: &[String],
    lib_default_features: bool,
    hot_reload: bool,
) -> Vec<String> {
    let mut args = vec![
        "build".to_string(),
        "--target".to_string(),
        "wasm32-unknown-unknown".to_string(),
        "--package".to_string(),
        pkg.to_string(),
        "--features".to_string(),
    ];
    let features = if lib_features.is_empty() {
        "hydrate".to_string()
    } else {
        lib_features.join(",")
    };
    // `--features` value must immediately follow the `--features` flag.
    args.push(features);
    if !lib_default_features {
        args.push("--no-default-features".to_string());
    }
    // A debug (unoptimized) WASM client is unusably large and slow in the
    // browser, so the frontend is always built with optimization. In dev with
    // hot reload the `hot` profile keeps optimization but enables
    // `debug_assertions`, so the client emits the same hot-reload markers as
    // the SSR server.
    if hot_reload {
        args.push("--profile".to_string());
        args.push("hot".to_string());
    } else {
        args.push("--release".to_string());
    }
    args
}

/// Args for `cargo build` of the SSR server binary.
///
/// Order matters: the `--features` value must immediately follow the
/// `--features` flag; other flags come after.
fn server_build_args(
    pkg: &str,
    bin_features: &[String],
    bin_default_features: bool,
    release: bool,
) -> Vec<String> {
    let mut args = vec![
        "build".to_string(),
        "--package".to_string(),
        pkg.to_string(),
        "--features".to_string(),
    ];
    let features = if bin_features.is_empty() {
        "ssr".to_string()
    } else {
        bin_features.join(",")
    };
    // `--features` value must immediately follow the `--features` flag.
    args.push(features);
    if !bin_default_features {
        args.push("--no-default-features".to_string());
    }
    if release {
        args.push("--release".to_string());
    }
    args
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frontend_args_keep_features_flag_with_value() {
        let args = frontend_build_args("website", &[], true, false);
        let joined = args.join(" ");
        assert!(
            joined.contains("--features hydrate --release"),
            "unexpected frontend args: {joined}"
        );
        // The `--features` flag must be immediately followed by its value.
        let idx = args
            .iter()
            .position(|a| a == "--features")
            .expect("--features flag present");
        assert_eq!(args[idx + 1], "hydrate", "args: {joined}");
    }

    #[test]
    fn frontend_args_respect_configured_features() {
        let args = frontend_build_args(
            "website",
            &["hydrate".to_string(), "foo".to_string()],
            false,
            false,
        );
        let joined = args.join(" ");
        assert!(
            joined.contains(
                "--features hydrate,foo --no-default-features --release"
            ),
            "unexpected frontend args: {joined}"
        );
    }

    #[test]
    fn frontend_args_use_hot_profile_when_hot_reloading() {
        let args = frontend_build_args("website", &[], true, true);
        let joined = args.join(" ");
        assert!(
            joined.contains("--features hydrate --profile hot"),
            "unexpected frontend args: {joined}"
        );
        assert!(!joined.contains("--release"), "args: {joined}");
    }

    #[test]
    fn server_args_keep_features_flag_with_value() {
        let args = server_build_args("website", &[], true, false);
        let joined = args.join(" ");
        assert_eq!(
            joined, "build --package website --features ssr",
            "unexpected server args"
        );
        let idx = args
            .iter()
            .position(|a| a == "--features")
            .expect("--features flag present");
        assert_eq!(args[idx + 1], "ssr", "args: {joined}");
    }

    #[test]
    fn server_args_append_release_after_features() {
        let args = server_build_args("website", &[], true, true);
        let joined = args.join(" ");
        assert_eq!(
            joined, "build --package website --features ssr --release",
            "unexpected server args"
        );
        let idx = args
            .iter()
            .position(|a| a == "--features")
            .expect("--features flag present");
        assert_eq!(args[idx + 1], "ssr", "args: {joined}");
    }

    #[test]
    fn human_bytes_scales_by_unit() {
        assert_eq!(human_bytes(512), "512 B");
        assert_eq!(human_bytes(1024), "1 KB");
        assert_eq!(human_bytes(1536), "2 KB");
        assert_eq!(human_bytes(12 * 1024 * 1024), "12.0 MB");
    }

    #[test]
    fn percent_saved_reports_reduction_only() {
        assert_eq!(percent_saved(100, 75), "-25%");
        assert_eq!(percent_saved(100, 100), "no change");
        assert_eq!(percent_saved(0, 0), "no change");
    }
}
