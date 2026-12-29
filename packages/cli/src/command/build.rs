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

use montrs_build::{BuildPipeline, Pipeline};
use montrs_metadata::{DeployMode, DeployTarget, TargetSpec};
use std::path::Path;

/// Resolve the build mode.
///
/// Precedence: `--dev` flag > `MONTRS_MODE` env > `[deploy] mode` > production.
/// Returns `(mode, is_release)`.
fn resolve_build_mode(
    pipeline: &Pipeline,
    dev_flag: bool,
    release_flag: bool,
) -> anyhow::Result<(DeployMode, bool)> {
    if dev_flag && release_flag {
        anyhow::bail!("--dev and --release are mutually exclusive");
    }

    let mode = if dev_flag {
        DeployMode::Development
    } else if let Ok(value) = std::env::var("MONTRS_MODE") {
        DeployMode::parse(&value).ok_or_else(|| {
            anyhow::anyhow!(
                "invalid MONTRS_MODE {value:?}: expected development/dev or \
                 production/prod"
            )
        })?
    } else {
        pipeline.meta.deploy.mode
    };

    // A production build must not silently ship the dev overlay. Require an
    // explicit `--dev` to build in development mode.
    if mode == DeployMode::Development && !dev_flag {
        anyhow::bail!(
            "refusing to build in development mode: [deploy] mode = \
             \"development\" (or MONTRS_MODE=development). Pass `--dev` to \
             build deliberately, or set mode = \"production\"."
        );
    }

    let is_release = release_flag || mode == DeployMode::Production;
    Ok((mode, is_release))
}

/// Resolve which deploy targets to build.
///
/// Precedence: `--target` flag > `MONTRS_TARGET` env > `[deploy] target`.
/// Always returns a deduplicated, deterministically ordered list.
fn resolve_targets(
    flag: Option<&str>,
    configured: &TargetSpec,
) -> anyhow::Result<Vec<DeployTarget>> {
    let spec = if let Some(value) = flag {
        TargetSpec::parse(value)
            .ok_or_else(|| invalid_target_source("--target", value))?
    } else if let Ok(value) = std::env::var("MONTRS_TARGET")
        && !value.trim().is_empty()
    {
        TargetSpec::parse(&value)
            .ok_or_else(|| invalid_target_source("MONTRS_TARGET", &value))?
    } else {
        configured.clone()
    };
    Ok(spec.resolve())
}

/// Actionable error for an unparseable target list.
fn invalid_target_source(source: &str, value: &str) -> anyhow::Error {
    anyhow::anyhow!(
        "invalid {source} {value:?}: expected one of {}, a comma-separated \
         list of them, or \"all\"",
        DeployTarget::valid_names().join(", ")
    )
}

/// Emit `.montrs/deploy/manifest.json`, the machine-readable record of what
/// this build produced. Deployment tooling (Docker scripts, CI, the proxy
/// package) reads it instead of guessing artifact paths.
fn write_manifest(
    pipeline: &Pipeline,
    mode: DeployMode,
    built: &[DeployTarget],
    skipped: &[DeployTarget],
    mobile_triple: Option<&str>,
) -> anyhow::Result<()> {
    use serde_json::json;

    let dir = pipeline.project_root.join(".montrs").join("deploy");
    std::fs::create_dir_all(&dir)?;
    let profile = if pipeline.release { "release" } else { "debug" };
    let binary = pipeline.server_bin_path();
    let has = |target: DeployTarget| built.contains(&target);
    let shell_name = pipeline
        .meta
        .project
        .name
        .as_deref()
        .unwrap_or("app")
        .replace('-', "_");
    let mut shell =
        pipeline.workspace_target_dir.join(profile).join(shell_name);
    if cfg!(windows) {
        shell.set_extension("exe");
    }
    let manifest = json!({
        "schema": 1,
        "mode": mode.as_str(),
        "built": built.iter().map(|t| t.as_str()).collect::<Vec<_>>(),
        "skipped": skipped.iter().map(|t| t.as_str()).collect::<Vec<_>>(),
        "ssr": {
            "binary": binary.display().to_string(),
            "profile": profile,
            "site_root": pipeline.site_root.display().to_string(),
            "pkg_dir": pipeline.pkg_dir.display().to_string(),
            "package": pipeline.meta.serve.package,
        },
        "desktop": if has(DeployTarget::Desktop) {
            json!({
                "binary": shell.display().to_string(),
                "profile": profile,
                "site_root": pipeline.site_root.display().to_string(),
            })
        } else {
            serde_json::Value::Null
        },
        "mobile": if has(DeployTarget::Mobile) {
            json!({ "triple": mobile_triple, "profile": profile })
        } else {
            serde_json::Value::Null
        },
    });
    let path = dir.join("manifest.json");
    std::fs::write(&path, serde_json::to_string_pretty(&manifest)?)?;
    println!("Wrote {}", path.display());
    Ok(())
}

/// The mobile Rust target triple from `MONTRS_MOBILE_TARGET`, if set.
fn mobile_target() -> Option<String> {
    std::env::var("MONTRS_MOBILE_TARGET")
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

pub async fn run(dev: bool, target: Option<String>) -> anyhow::Result<()> {
    let mut pipeline = Pipeline::from_root(Path::new("."))?;
    let targets =
        resolve_targets(target.as_deref(), &pipeline.meta.deploy.target)?;
    let (mode, is_release) =
        resolve_build_mode(&pipeline, dev, crate::config::current_release())?;
    pipeline.release = is_release;
    println!("Building in {} mode", mode.as_str());
    crate::command::resolve_pipeline_bins(&mut pipeline);

    // Targets without a build step are skipped with a note so one config works
    // on every host: `static` needs prerendering, `mobile` needs a target
    // triple. A list that resolves to *no* buildable target is still an error.
    let mobile_triple = mobile_target();
    let mut built: Vec<DeployTarget> = Vec::new();
    let mut skipped: Vec<DeployTarget> = Vec::new();
    for t in &targets {
        match t {
            DeployTarget::Ssr | DeployTarget::Desktop => built.push(*t),
            DeployTarget::Mobile if mobile_triple.is_some() => built.push(*t),
            DeployTarget::Mobile => {
                skipped.push(*t);
                println!(
                    "Skipping target \"mobile\": set MONTRS_MOBILE_TARGET to \
                     a Rust target triple (e.g. aarch64-linux-android) to \
                     build it."
                );
            }
            DeployTarget::Static => {
                skipped.push(*t);
                println!(
                    "Skipping target \"static\": static prerendering is not \
                     implemented yet (use \"ssr\" and serve the site root)."
                );
            }
            DeployTarget::All => skipped.push(*t),
        }
    }
    if built.is_empty() {
        anyhow::bail!(
            "no buildable target in {:?}: use \"ssr\" or \"desktop\" (and set \
             MONTRS_MOBILE_TARGET for \"mobile\")",
            targets.iter().map(|t| t.as_str()).collect::<Vec<_>>()
        );
    }

    for t in &built {
        match t {
            DeployTarget::Ssr => pipeline.build_all()?,
            DeployTarget::Desktop => {
                pipeline.build_all()?;
                pipeline.build_native_shell()?;
            }
            DeployTarget::Mobile => {
                let triple = mobile_triple.as_deref().expect("checked above");
                pipeline.build_all()?;
                pipeline.build_mobile(triple)?;
            }
            // Unreachable: `built` only holds targets with a build step.
            other => {
                anyhow::bail!("target \"{}\" has no build step", other.as_str())
            }
        }
    }

    write_manifest(
        &pipeline,
        mode,
        &built,
        &skipped,
        mobile_triple.as_deref(),
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn target_flag_beats_config() {
        let configured = TargetSpec::One(DeployTarget::Desktop);
        let resolved =
            resolve_targets(Some("ssr"), &configured).expect("parses");
        assert_eq!(resolved, vec![DeployTarget::Ssr]);
    }

    #[test]
    fn target_flag_list_dedupes_and_sorts() {
        let configured = TargetSpec::default();
        let resolved = resolve_targets(Some("mobile,ssr,ssr"), &configured)
            .expect("parses");
        assert_eq!(resolved, vec![DeployTarget::Ssr, DeployTarget::Mobile]);
    }

    #[test]
    fn target_flag_all_expands() {
        let configured = TargetSpec::default();
        let resolved =
            resolve_targets(Some("all"), &configured).expect("parses");
        assert_eq!(resolved, DeployTarget::ALL.to_vec());
    }

    #[test]
    fn target_flag_invalid_is_actionable() {
        let configured = TargetSpec::default();
        let err = resolve_targets(Some("bogus"), &configured)
            .expect_err("rejects unknown target");
        let msg = err.to_string();
        assert!(msg.contains("--target"));
        assert!(msg.contains("ssr"));
        assert!(msg.contains("all"));
    }

    #[test]
    fn target_falls_back_to_config() {
        let configured =
            TargetSpec::Many(vec![DeployTarget::Desktop, DeployTarget::Ssr]);
        let resolved = resolve_targets(None, &configured).expect("parses");
        assert_eq!(resolved, vec![DeployTarget::Ssr, DeployTarget::Desktop]);
    }
}
