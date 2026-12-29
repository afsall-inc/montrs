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

use crate::{
    AgentSubcommand, ChangelogSubcommand, IgnoreSubcommand, PrdocSubcommand,
    RulesSubcommand,
};

pub async fn run(subcommand: AgentSubcommand) -> anyhow::Result<String> {
    let mut output = String::new();
    match subcommand {
        AgentSubcommand::Rules { subcommand } => match subcommand {
            RulesSubcommand::Setup => {
                let cwd = std::env::current_dir()?;
                let manager = montrs_agent::AgentManager::new(cwd);
                let result = manager.setup_ide_rules()?;
                Ok(result)
            }
            RulesSubcommand::Export { format } => {
                let cwd = std::env::current_dir()?;
                let manager = montrs_agent::AgentManager::new(cwd);
                match format.as_str() {
                    "trae" => {
                        manager.export_rules_for_trae()?;
                        Ok("Exported rules to .trae/rules/".to_string())
                    }
                    "cursor" => {
                        manager.export_rules_for_cursor()?;
                        Ok("Exported rules to .cursorrules".to_string())
                    }
                    "opencode" => {
                        manager.export_rules_for_opencode()?;
                        Ok("Exported rules to .opencode/rules/".to_string())
                    }
                    _ => Err(anyhow::anyhow!(
                        "Unknown format '{}'. Supported: trae, cursor, \
                         opencode",
                        format
                    )),
                }
            }
            RulesSubcommand::List => {
                let cwd = std::env::current_dir()?;
                let manager = montrs_agent::AgentManager::new(cwd);
                let rules_dir = manager.agent_dir().join("rules");
                if !rules_dir.exists() {
                    return Ok("No rules found. Run `montrs agent rules \
                               setup` first."
                        .to_string());
                }
                output.push_str("Available rule sets in .agent/rules/:\n");
                for entry in std::fs::read_dir(&rules_dir)? {
                    let entry = entry?;
                    if entry.path().extension().and_then(|s| s.to_str())
                        == Some("md")
                    {
                        let name = entry
                            .path()
                            .file_name()
                            .unwrap()
                            .to_string_lossy()
                            .to_string();
                        output.push_str(&format!("  - {}\n", name));
                    }
                }
                Ok(output)
            }
        },
        AgentSubcommand::Check { path, json } => {
            let cwd = std::env::current_dir()?;
            let manager = montrs_agent::AgentManager::new(cwd);
            let snapshot = manager.generate_snapshot("montrs-project")?;
            let violations = manager.check_invariants(&snapshot)?;

            if json {
                let json_violations: Vec<serde_json::Value> = violations
                    .iter()
                    .map(|v| serde_json::json!({ "violation": v }))
                    .collect();
                Ok(serde_json::to_string_pretty(&json_violations)?)
            } else {
                output.push_str(&format!(
                    "Checking MontRS invariants at {}...\n",
                    path
                ));
                if violations.is_empty() {
                    output.push_str("No invariant violations found.\n");
                } else {
                    output.push_str("Invariant violations found:\n");
                    for violation in violations {
                        output.push_str(&format!("  - {}\n", violation));
                    }
                }
                Ok(output)
            }
        }
        AgentSubcommand::Doctor { package, json } => {
            let cwd = std::env::current_dir()?;
            let manager = montrs_agent::AgentManager::new(cwd);
            let diagnostics = manager.run_doctor(package.as_deref())?;

            if json {
                let json_diag: Vec<serde_json::Value> = diagnostics
                    .iter()
                    .map(|d| serde_json::json!({ "report": d }))
                    .collect();
                Ok(serde_json::to_string_pretty(&json_diag)?)
            } else {
                if let Some(ref pkg) = package {
                    output.push_str(&format!(
                        "Running agent doctor for package {}...\n",
                        pkg
                    ));
                } else {
                    output.push_str(
                        "Running agent doctor for the entire project...\n",
                    );
                }
                for report in diagnostics {
                    output.push_str(&format!("  {}\n", report));
                }
                Ok(output)
            }
        }
        AgentSubcommand::Diff { path } => {
            output.push_str("### Agent Diagnostic Report\n");
            output.push_str(&format!("Target: {}\n", path));

            let error_content = std::fs::read_to_string(&path)?;
            output.push_str(&format!(
                "\n#### Error Context\n```\n{}\n```\n",
                error_content
            ));

            output.push_str("\n#### LLM Workflow Instructions\n");
            output.push_str(
                "1. **Analyze**: Examine the error above and identify the \
                 root cause in the source code.\n",
            );
            output.push_str(
                "2. **Locate**: Find the exact file and line range where the \
                 fix should be applied.\n",
            );
            output.push_str(
                "3. **Draft**: Create a minimal, atomic diff that fixes the \
                 error while maintaining MontRS invariants.\n",
            );
            output.push_str(
                "4. **Verify**: Ensure the fix doesn't introduce new \
                 structural issues (use `agent check`).\n",
            );

            Ok(output)
        }
        AgentSubcommand::ListErrors { status, json } => {
            let cwd = std::env::current_dir()?;
            let manager = montrs_agent::AgentManager::new(cwd);
            let tracking = manager.load_tracking()?;

            let filtered_errors: Vec<_> = tracking
                .errors
                .into_iter()
                .filter(|e| {
                    if let Some(s) = &status {
                        e.status.to_string().to_lowercase() == s.to_lowercase()
                    } else {
                        true
                    }
                })
                .collect();

            if json {
                Ok(serde_json::to_string_pretty(&filtered_errors)?)
            } else {
                output.push_str("### Agent Error Tracking\n\n");
                if filtered_errors.is_empty() {
                    output.push_str("No errors tracked yet.\n");
                } else {
                    output.push_str(
                        "| ID | Package | File | Line | Level | Status | \
                         Message |\n",
                    );
                    output.push_str(
                        "| --- | --- | --- | --- | --- | --- | --- |\n",
                    );
                    for error in filtered_errors {
                        output.push_str(&format!(
                            "| {} | {} | {} | {} | {} | {} | {} |\n",
                            error.id,
                            error.package.unwrap_or_else(|| "-".to_string()),
                            error.file,
                            error.line,
                            error.level,
                            error.status,
                            error.message
                        ));
                    }
                }
                Ok(output)
            }
        }
        AgentSubcommand::Resolve { id, message } => {
            let cwd = std::env::current_dir()?;
            let manager = montrs_agent::AgentManager::new(cwd);
            let fix_msg =
                message.unwrap_or_else(|| "Resolved via CLI".to_string());
            let diff = manager.generate_diff();
            manager.resolve_error(&id, fix_msg, diff)?;
            Ok(format!("Error {} resolved.", id))
        }
        AgentSubcommand::Snapshot { format } => {
            let cwd = std::env::current_dir()?;
            let manager = montrs_agent::AgentManager::new(cwd);
            let app_name = std::fs::read_to_string("montrs.toml")
                .ok()
                .and_then(|c| toml::from_str::<toml::Value>(&c).ok())
                .and_then(|v| {
                    v.get("project")
                        .and_then(|p| p.get("name"))
                        .and_then(|n| n.as_str())
                        .map(|s| s.to_string())
                })
                .unwrap_or_else(|| "app".to_string());
            let snapshot = manager.generate_snapshot(&app_name)?;
            manager.write_snapshot(&snapshot, &format)?;
            Ok(format!("Snapshot written to .agent/agent.{}", format))
        }
        AgentSubcommand::Context {
            json,
            eval,
            max_tokens,
            max_unverified_tokens,
        } => {
            let cwd = std::env::current_dir()?;
            if eval || max_unverified_tokens.is_some() {
                let report = montrs_agent::context_eval::run_eval(&cwd);
                if let Some(limit) = max_tokens
                    && report.total_context_tokens > limit
                {
                    return Err(anyhow::anyhow!(
                        "Agent context budget exceeded: {} tokens > {} limit",
                        report.total_context_tokens,
                        limit
                    ));
                }
                if let Some(limit) = max_unverified_tokens
                    && report.unverified_context_tokens > limit
                {
                    return Err(anyhow::anyhow!(
                        "Agent context unverified budget exceeded: {} tokens \
                         > {} limit",
                        report.unverified_context_tokens,
                        limit
                    ));
                }
                if eval {
                    if json {
                        return Ok(serde_json::to_string_pretty(&report)?);
                    }
                    output.push_str(&format!(
                        "Executable rule probes: {}/{}\n\n",
                        report.executable_probes, report.total_probes
                    ));
                    for probe in &report.probes {
                        let mark = if probe.executable { "ok" } else { "FAIL" };
                        output.push_str(&format!(
                            "- [{mark}] {} ({}): {}\n",
                            probe.id, probe.source, probe.claim
                        ));
                    }
                    output.push_str(&format!(
                        "\nVerified source tokens: ~{} of ~{} total\n",
                        report.verified_source_tokens,
                        report.total_context_tokens
                    ));
                    output.push_str(&format!(
                        "Unverified context tokens: ~{}\n",
                        report.unverified_context_tokens
                    ));
                    return Ok(output);
                }
            }
            let report = montrs_agent::context::scan_context(&cwd);
            if let Some(limit) = max_tokens
                && report.total_approx_tokens > limit
            {
                return Err(anyhow::anyhow!(
                    "Agent context budget exceeded: {} tokens > {} limit",
                    report.total_approx_tokens,
                    limit
                ));
            }
            if json {
                return Ok(serde_json::to_string_pretty(&report)?);
            }
            output.push_str(&format!(
                "Agent-facing text: {} files, {} lines, ~{} tokens\n\n",
                report.units.len(),
                report.total_lines,
                report.total_approx_tokens
            ));
            output.push_str("| Category | Files | Approx. tokens |\n");
            output.push_str("| --- | --- | --- |\n");
            for (category, count, tokens) in report.by_category() {
                output.push_str(&format!(
                    "| {category:?} | {count} | {tokens} |\n"
                ));
            }
            output.push_str("\nTop files:\n");
            let mut units = report.units.clone();
            units.sort_by_key(|unit| std::cmp::Reverse(unit.approx_tokens));
            for unit in units.iter().take(15) {
                output.push_str(&format!(
                    "- {} (`{:?}`): ~{} tokens\n",
                    unit.path, unit.category, unit.approx_tokens
                ));
            }
            Ok(output)
        }
        AgentSubcommand::Skills { name, run, inputs } => {
            use montrs_agent::skills::{
                ProcessRunner, SkillStep, discover_skills_report, run_skill,
            };
            let cwd = std::env::current_dir()?;
            let (discovered, errors) = discover_skills_report(&cwd);
            for (path, error) in &errors {
                eprintln!("Invalid skill {}: {error}", path.display());
            }
            if let Some(skill_name) = name {
                let skill =
                    discovered.iter().find(|s| s.skill.name == skill_name);
                if let Some(s) = skill {
                    if run {
                        let mut answers = std::collections::HashMap::new();
                        for pair in inputs {
                            if let Some((key, value)) = pair.split_once('=') {
                                answers
                                    .insert(key.to_string(), value.to_string());
                            } else {
                                return Err(anyhow::anyhow!(
                                    "invalid --input `{pair}`: expected \
                                     KEY=VALUE"
                                ));
                            }
                        }
                        let outcome =
                            run_skill(s, &cwd, &ProcessRunner, &answers);
                        for line in &outcome.log {
                            output.push_str(&format!("- {line}\n"));
                        }
                        for input in &outcome.needs_input {
                            output.push_str(&format!("? input: {input}\n"));
                        }
                        for failure in &outcome.failures {
                            output.push_str(&format!("x {failure}\n"));
                        }
                        if !outcome.passed() {
                            return Err(anyhow::anyhow!(
                                "skill `{}` failed",
                                s.skill.name
                            ));
                        }
                        output.push_str(&format!(
                            "Skill `{}` passed.\n",
                            s.skill.name
                        ));
                    } else {
                        output.push_str(&format!(
                            "### Skill: {}\n\n{}\n\n**Steps:**\n",
                            s.skill.name, s.skill.description
                        ));
                        for (i, step) in s.steps.iter().enumerate() {
                            let line = match step {
                                SkillStep::Ask { id, prompt } => {
                                    format!("ask `{id}`: {prompt}")
                                }
                                SkillStep::Command {
                                    name,
                                    args,
                                    expect_exit,
                                    cwd,
                                } => format!(
                                    "command `{} {}` (exit {}){}",
                                    name,
                                    args.join(" "),
                                    expect_exit,
                                    cwd.as_deref()
                                        .map(|d| format!(" in `{d}`"))
                                        .unwrap_or_default()
                                ),
                                SkillStep::Check { path, contains } => {
                                    format!(
                                        "check `{path}` contains `{contains}`"
                                    )
                                }
                                SkillStep::Note { text } => {
                                    format!("note: {text}")
                                }
                            };
                            output.push_str(&format!("{}. {line}\n", i + 1));
                        }
                        if !s.skill.requires.is_empty() {
                            output.push_str("\n**Requires:**\n");
                            for req in &s.skill.requires {
                                output.push_str(&format!("  - {req}\n"));
                            }
                        }
                    }
                } else {
                    output.push_str(&format!(
                        "Skill '{}' not found.\n",
                        skill_name
                    ));
                }
            } else if run {
                return Err(anyhow::anyhow!(
                    "`--run` requires `--name <skill>`"
                ));
            } else {
                output.push_str("### Available Skills\n\n");
                if discovered.is_empty() {
                    output.push_str(
                        "No skills found. Add <name>.toml files under \
                         packages/<pkg>/skills/.\n",
                    );
                } else {
                    for s in &discovered {
                        output.push_str(&format!(
                            "- **{}** (v{}): {}\n",
                            s.skill.name, s.skill.version, s.skill.description
                        ));
                    }
                }
            }
            Ok(output)
        }
        AgentSubcommand::Prdoc { subcommand } => {
            run_changelogger_prdoc(subcommand).await
        }
        AgentSubcommand::Changelog { subcommand } => {
            run_changelogger_changelog(subcommand).await
        }
        AgentSubcommand::Ignore { subcommand } => match subcommand {
            IgnoreSubcommand::Setup => {
                let cwd = std::env::current_dir()?;
                montrs_agentignore::AgentIgnore::create_from_gitignore(&cwd)
                    .map_err(|e| anyhow::anyhow!("{}", e))?;
                Ok(".agentignore created from .gitignore and default patterns."
                    .to_string())
            }
            IgnoreSubcommand::Check { path } => {
                let cwd = std::env::current_dir()?;
                let ignored =
                    montrs_agentignore::AgentIgnore::check_path(&cwd, &path)
                        .map_err(|e| anyhow::anyhow!("{}", e))?;
                Ok(if ignored {
                    format!("'{path}' is ignored by .agentignore")
                } else {
                    format!("'{path}' is NOT ignored by .agentignore")
                })
            }
            IgnoreSubcommand::Export { format } => {
                let cwd = std::env::current_dir()?;
                let result = montrs_agentignore::AgentIgnore::export_for_ide(
                    &cwd, &format,
                )
                .map_err(|e| anyhow::anyhow!("{}", e))?;
                Ok(result)
            }
        },
        AgentSubcommand::Deps { json } => {
            let cwd = std::env::current_dir()?;
            let violations = check_dependency_layers(&cwd)?;
            if json {
                Ok(serde_json::to_string_pretty(&violations)?)
            } else if violations.is_empty() {
                Ok("All packages comply with declared layer dependencies."
                    .to_string())
            } else {
                let mut out =
                    "Dependency layer violations found:\n".to_string();
                for v in &violations {
                    out.push_str(&format!("  - {}\n", v));
                }
                Ok(out)
            }
        }
    }
}

/// Check that all packages comply with their declared dependency layers.
///
/// Reads `[package.metadata.montrs]` from each `packages/*/Cargo.toml` and
/// verifies that dependencies only target packages at the same or lower layer.
fn check_dependency_layers(
    root: &std::path::Path,
) -> anyhow::Result<Vec<String>> {
    let mut violations = Vec::new();
    let packages_dir = root.join("packages");
    if !packages_dir.exists() {
        return Ok(violations);
    }

    // First pass: collect layer info for all packages
    let mut layers: std::collections::HashMap<String, u32> =
        std::collections::HashMap::new();
    let mut cargo_files: Vec<std::path::PathBuf> = Vec::new();

    for entry in std::fs::read_dir(&packages_dir)? {
        let entry = entry?;
        let cargo_toml = entry.path().join("Cargo.toml");
        if cargo_toml.exists() {
            let content = std::fs::read_to_string(&cargo_toml)?;
            let doc: toml::Value = toml::from_str(&content)?;
            let pkg_name = doc
                .get("package")
                .and_then(|p| p.get("name"))
                .and_then(|n| n.as_str())
                .map(|s| s.to_string());
            let layer = doc
                .get("package")
                .and_then(|p| p.get("metadata"))
                .and_then(|m| m.get("montrs"))
                .and_then(|m| m.get("layer"))
                .and_then(|l| l.as_str())
                .and_then(|s| s.parse::<u32>().ok());

            if let (Some(name), Some(layer)) = (pkg_name, layer) {
                layers.insert(name, layer);
                cargo_files.push(cargo_toml);
            }
        }
    }

    // Second pass: check each package's dependencies
    for cargo_toml in &cargo_files {
        let content = std::fs::read_to_string(cargo_toml)?;
        let doc: toml::Value = toml::from_str(&content)?;
        let pkg_name = doc
            .get("package")
            .and_then(|p| p.get("name"))
            .and_then(|n| n.as_str())
            .unwrap_or("unknown");
        let pkg_layer = doc
            .get("package")
            .and_then(|p| p.get("metadata"))
            .and_then(|m| m.get("montrs"))
            .and_then(|m| m.get("layer"))
            .and_then(|l| l.as_str())
            .and_then(|s| s.parse::<u32>().ok())
            .unwrap_or(0);

        // Check all path dependencies (montrs-* packages)
        if let Some(deps) = doc.get("dependencies").and_then(|d| d.as_table()) {
            for (dep_name, _dep_value) in deps {
                if dep_name.starts_with("montrs-")
                    && let Some(dep_layer) = layers.get(dep_name)
                    && *dep_layer > pkg_layer
                {
                    violations.push(format!(
                        "{} (layer {}) depends on {} (layer {}) — layer \
                         violation",
                        pkg_name, pkg_layer, dep_name, dep_layer
                    ));
                }
            }
        }

        // Also check dev-dependencies
        if let Some(deps) =
            doc.get("dev-dependencies").and_then(|d| d.as_table())
        {
            for (dep_name, _dep_value) in deps {
                if dep_name.starts_with("montrs-")
                    && let Some(dep_layer) = layers.get(dep_name)
                    && *dep_layer > pkg_layer
                {
                    violations.push(format!(
                        "{} (layer {}) dev-depends on {} (layer {}) — layer \
                         violation",
                        pkg_name, pkg_layer, dep_name, dep_layer
                    ));
                }
            }
        }
    }

    Ok(violations)
}

/// Delegate prdoc subcommands to the changelogger CLI.
async fn run_changelogger_prdoc(
    subcommand: PrdocSubcommand,
) -> anyhow::Result<String> {
    match subcommand {
        PrdocSubcommand::Show { path } => {
            let output = std::process::Command::new("changelogger")
                .args(["prdoc", "show", &path])
                .output()?;
            if output.status.success() {
                Ok(String::from_utf8_lossy(&output.stdout).to_string())
            } else {
                Err(anyhow::anyhow!(
                    "changelogger failed: {}",
                    String::from_utf8_lossy(&output.stderr)
                ))
            }
        }
        PrdocSubcommand::Validate { path, branch } => {
            let mut cmd = std::process::Command::new("changelogger");
            cmd.args(["prdoc", "validate"]);
            if let Some(ref b) = branch {
                cmd.args(["--branch", b]);
            }
            cmd.arg(&path);
            let output = cmd.output()?;
            if output.status.success() {
                Ok(String::from_utf8_lossy(&output.stdout).to_string())
            } else {
                Err(anyhow::anyhow!(
                    "changelogger failed: {}",
                    String::from_utf8_lossy(&output.stderr)
                ))
            }
        }
        PrdocSubcommand::Generate { pr, force, .. } => {
            let pr_number = pr.ok_or_else(|| {
                anyhow::anyhow!("--pr is required for generation")
            })?;
            let mut cmd = std::process::Command::new("changelogger");
            cmd.args(["prdoc", "generate", "--pr", &pr_number.to_string()]);
            if force {
                cmd.arg("--force");
            }
            let output = cmd.output()?;
            if output.status.success() {
                Ok(String::from_utf8_lossy(&output.stdout).to_string())
            } else {
                Err(anyhow::anyhow!(
                    "changelogger failed: {}",
                    String::from_utf8_lossy(&output.stderr)
                ))
            }
        }
    }
}

/// Delegate changelog subcommands to the changelogger CLI.
async fn run_changelogger_changelog(
    subcommand: ChangelogSubcommand,
) -> anyhow::Result<String> {
    match subcommand {
        ChangelogSubcommand::Generate { from, to, output } => {
            let mut cmd = std::process::Command::new("changelogger");
            cmd.args(["changelog", "generate"]);
            if let Some(f) = from {
                cmd.args(["--from", &f]);
            }
            if let Some(t) = to {
                cmd.args(["--to", &t]);
            }
            cmd.args(["--output", &output]);
            let result = cmd.output()?;
            if result.status.success() {
                Ok(String::from_utf8_lossy(&result.stdout).to_string())
            } else {
                Err(anyhow::anyhow!(
                    "changelogger failed: {}",
                    String::from_utf8_lossy(&result.stderr)
                ))
            }
        }
        ChangelogSubcommand::Bump {
            current,
            from,
            dry_run,
        } => {
            let mut cmd = std::process::Command::new("changelogger");
            cmd.args(["changelog", "bump"]);
            if let Some(c) = current {
                cmd.args(["--current", &c]);
            }
            if let Some(f) = from {
                cmd.args(["--from", &f]);
            }
            if dry_run {
                cmd.arg("--dry-run");
            }
            let result = cmd.output()?;
            if result.status.success() {
                Ok(String::from_utf8_lossy(&result.stdout).to_string())
            } else {
                Err(anyhow::anyhow!(
                    "changelogger failed: {}",
                    String::from_utf8_lossy(&result.stderr)
                ))
            }
        }
        ChangelogSubcommand::Verify { from } => {
            let mut cmd = std::process::Command::new("changelogger");
            cmd.args(["changelog", "verify"]);
            if let Some(f) = from {
                cmd.args(["--from", &f]);
            }
            let result = cmd.output()?;
            if result.status.success() {
                Ok(String::from_utf8_lossy(&result.stdout).to_string())
            } else {
                Err(anyhow::anyhow!(
                    "changelogger failed: {}",
                    String::from_utf8_lossy(&result.stderr)
                ))
            }
        }
    }
}
