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

//! `montrs clean` - reclaim disk space from build artifacts.
//!
//! A MontRS workspace accumulates more than one `target/` directory: the
//! workspace root, every app/template that is checked independently, and
//! standalone codegen crates. `cargo clean` only removes the one it is run in,
//! which is why a repository can report tens of gigabytes long after a clean.
//!
//! This command reports every artifact directory it knows about and removes
//! them together, so `montrs clean --all` is the single entry point for
//! reclaiming disk space.

use anyhow::{Context, Result};
use std::path::{Path, PathBuf};
use walkdir::WalkDir;

/// One directory that `clean` can remove.
#[derive(Debug, Clone, PartialEq, Eq)]
struct ArtifactDir {
    /// Absolute path to the directory.
    path: PathBuf,
    /// Short label shown in the report.
    label: String,
}

impl ArtifactDir {
    fn new(root: &Path, path: PathBuf, label: impl Into<String>) -> Self {
        let path = if path.is_absolute() {
            path
        } else {
            root.join(path)
        };
        Self {
            path,
            label: label.into(),
        }
    }
}

/// Total size of all files under `path`, in bytes. Missing paths are `0`.
fn dir_size(path: &Path) -> u64 {
    WalkDir::new(path)
        .into_iter()
        .flatten()
        .filter(|entry| entry.file_type().is_file())
        .filter_map(|entry| entry.metadata().ok())
        .map(|meta| meta.len())
        .sum()
}

/// Format a byte count as a human-readable size.
fn human(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{value:.2} {}", UNITS[unit])
    }
}

/// The workspace target directory, honouring `CARGO_TARGET_DIR`.
fn workspace_target(root: &Path) -> PathBuf {
    resolve_workspace_target(root, std::env::var_os("CARGO_TARGET_DIR"))
}

/// Resolve the target directory from an explicit `CARGO_TARGET_DIR` value.
///
/// Split out from [`workspace_target`] so tests never mutate process-global
/// environment state (which would race with other tests).
fn resolve_workspace_target(
    root: &Path,
    cargo_target_dir: Option<std::ffi::OsString>,
) -> PathBuf {
    cargo_target_dir
        .map(PathBuf::from)
        .map(|p| if p.is_absolute() { p } else { root.join(p) })
        .unwrap_or_else(|| root.join("target"))
}

/// Discover nested target directories that `cargo clean` in the workspace root
/// does not touch.
///
/// - `<apps|templates|examples>/<name>/target`
/// - `<packages>/<name>/codegen/target` (standalone codegen crates)
fn nested_targets(root: &Path) -> Vec<ArtifactDir> {
    let mut dirs = Vec::new();

    for base_name in ["apps", "templates", "examples"] {
        let base = root.join(base_name);
        let Ok(entries) = std::fs::read_dir(&base) else {
            continue;
        };
        let mut children: Vec<_> = entries.flatten().collect();
        children.sort_by_key(|e| e.file_name());
        for child in children {
            let target = child.path().join("target");
            if target.is_dir() {
                let name = child.file_name();
                let label =
                    format!("{base_name}/{}/target", name.to_string_lossy());
                dirs.push(ArtifactDir::new(root, target, label));
            }
        }
    }

    let packages = root.join("packages");
    if let Ok(entries) = std::fs::read_dir(&packages) {
        let mut children: Vec<_> = entries.flatten().collect();
        children.sort_by_key(|e| e.file_name());
        for child in children {
            let target = child.path().join("codegen").join("target");
            if target.is_dir() {
                let name = child.file_name();
                let label = format!(
                    "packages/{}/codegen/target",
                    name.to_string_lossy()
                );
                dirs.push(ArtifactDir::new(root, target, label));
            }
        }
    }

    dirs
}

/// Remove `path` recursively. Missing paths are a no-op.
fn remove_dir(path: &Path) -> Result<()> {
    if !path.exists() {
        return Ok(());
    }
    std::fs::remove_dir_all(path)
        .with_context(|| format!("failed to remove {}", path.display()))
}

/// `montrs clean [--all] [--dry-run]`.
///
/// Without `--all`, removes the workspace target directory (the one
/// `cargo clean` would remove). With `--all`, also removes nested targets in
/// `apps/`, `templates/`, `examples/`, and standalone codegen crates.
///
/// @agent-tool Reclaim disk space by removing every build-artifact directory
/// in the project. Use `--dry-run` first to report sizes without deleting.
pub fn run(all: bool, dry_run: bool) -> Result<()> {
    let root =
        std::env::current_dir().context("cannot read current directory")?;
    let mut dirs = vec![ArtifactDir::new(
        &root,
        workspace_target(&root),
        "workspace target",
    )];
    if all {
        dirs.extend(nested_targets(&root));
    }

    let mut total = 0u64;
    let mut existing = Vec::new();
    for dir in &dirs {
        if !dir.path.is_dir() {
            continue;
        }
        let size = dir_size(&dir.path);
        total += size;
        existing.push((dir, size));
    }

    if existing.is_empty() {
        println!("Nothing to clean - no build artifacts found.");
        return Ok(());
    }

    let verb = if dry_run { "Would remove" } else { "Removing" };
    println!("{verb} build artifacts:");
    for (dir, size) in &existing {
        println!("  {:<40} {:>10}", dir.label, human(*size));
    }
    println!("Total: {}", human(total));

    if dry_run {
        println!("Dry run - nothing was deleted.");
        return Ok(());
    }

    for (dir, _) in &existing {
        remove_dir(&dir.path)?;
    }

    println!("Freed {}", human(total));
    if !all {
        println!(
            "Tip: `montrs clean --all` also removes nested app/template \
             targets."
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn human_formats_units() {
        assert_eq!(human(0), "0 B");
        assert_eq!(human(1024), "1.00 KB");
        assert_eq!(human(1024 * 1024), "1.00 MB");
        assert_eq!(human(3 * 1024 * 1024 * 1024), "3.00 GB");
    }

    #[test]
    fn dir_size_counts_nested_files() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let nested = tmp.path().join("a").join("b");
        std::fs::create_dir_all(&nested).expect("mkdir");
        std::fs::write(nested.join("one.bin"), vec![0u8; 100]).expect("write");
        std::fs::write(tmp.path().join("two.bin"), vec![0u8; 50])
            .expect("write");
        assert_eq!(dir_size(tmp.path()), 150);
    }

    #[test]
    fn dir_size_missing_is_zero() {
        assert_eq!(dir_size(Path::new("definitely-not-here-12345")), 0);
    }

    #[test]
    fn nested_targets_finds_apps_and_codegen() {
        let tmp = tempfile::tempdir().expect("tempdir");
        std::fs::create_dir_all(tmp.path().join("apps/site/target"))
            .expect("mkdir");
        std::fs::create_dir_all(tmp.path().join("templates/todo/target"))
            .expect("mkdir");
        std::fs::create_dir_all(
            tmp.path().join("packages/icons/codegen/target"),
        )
        .expect("mkdir");
        // A `target` file (not a directory) must be ignored.
        std::fs::create_dir_all(tmp.path().join("apps/other")).expect("mkdir");
        std::fs::write(tmp.path().join("apps/other/target"), b"x")
            .expect("write");

        let labels: Vec<String> = nested_targets(tmp.path())
            .into_iter()
            .map(|d| d.label)
            .collect();
        assert_eq!(
            labels,
            vec![
                "apps/site/target".to_string(),
                "templates/todo/target".to_string(),
                "packages/icons/codegen/target".to_string(),
            ]
        );
    }

    #[test]
    fn workspace_target_honours_env() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let resolved = resolve_workspace_target(
            tmp.path(),
            Some(std::ffi::OsString::from("custom-target")),
        );
        assert_eq!(resolved, tmp.path().join("custom-target"));

        let absolute = tmp.path().join("absolute-target");
        let resolved = resolve_workspace_target(
            tmp.path(),
            Some(absolute.clone().into_os_string()),
        );
        assert_eq!(resolved, absolute);

        assert_eq!(
            resolve_workspace_target(tmp.path(), None),
            tmp.path().join("target")
        );
    }
}
