// بِسْمِ اللَّهِ الرَّحْمَنِ الرَّحِيم
// This file is part of montrs.
// Copyright (C) 2026-Present Afsall Inc.
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Typed, executable agent skills.
//!
//! A skill is a manifest of typed steps. Free-form instructions are replaced
//! by two executable step kinds: `command` (run a program and assert its exit
//! code) and `check` (assert a file exists and contains a marker). `ask`
//! declares required input, and `note` carries only non-executable context.

use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    process::Command,
};

/// A skill loaded from a `skill.toml` manifest.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SkillManifest {
    pub skill: SkillMeta,
    #[serde(default, rename = "step")]
    pub steps: Vec<SkillStep>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SkillMeta {
    pub name: String,
    pub version: String,
    pub description: String,
    pub author: String,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub requires: Vec<String>,
}

/// One executable step in a skill.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
pub enum SkillStep {
    /// Ask the caller for a named input value.
    Ask { id: String, prompt: String },
    /// Run a program with arguments and require the given exit code.
    Command {
        name: String,
        #[serde(default)]
        args: Vec<String>,
        #[serde(default)]
        expect_exit: i32,
        #[serde(default)]
        cwd: Option<String>,
    },
    /// Assert a file exists and contains a literal marker.
    Check { path: String, contains: String },
    /// Non-executable context shown to the caller.
    Note { text: String },
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SkillError {
    #[error("skill name must not be empty")]
    EmptyName,
    #[error("skill description must not be empty")]
    EmptyDescription,
    #[error("skill must define at least one step")]
    NoSteps,
    #[error("duplicate ask id `{0}`")]
    DuplicateAskId(String),
    #[error("step {0} has an empty field `{1}`")]
    EmptyField(usize, &'static str),
    #[error("failed to read skill manifest: {0}")]
    Io(String),
    #[error("invalid skill manifest: {0}")]
    Parse(String),
    #[error(
        "skill file `{file}.toml` declares name `{name}`; file and skill \
         names must match"
    )]
    NameMismatch { file: String, name: String },
}

impl SkillManifest {
    pub fn validate(&self) -> Result<(), SkillError> {
        if self.skill.name.trim().is_empty() {
            return Err(SkillError::EmptyName);
        }
        if self.skill.description.trim().is_empty() {
            return Err(SkillError::EmptyDescription);
        }
        if self.steps.is_empty() {
            return Err(SkillError::NoSteps);
        }
        let mut ids = HashSet::new();
        for (i, step) in self.steps.iter().enumerate() {
            match step {
                SkillStep::Ask { id, prompt } => {
                    if id.trim().is_empty() {
                        return Err(SkillError::EmptyField(i, "id"));
                    }
                    if prompt.trim().is_empty() {
                        return Err(SkillError::EmptyField(i, "prompt"));
                    }
                    if !ids.insert(id.clone()) {
                        return Err(SkillError::DuplicateAskId(id.clone()));
                    }
                }
                SkillStep::Command { name, .. } => {
                    if name.trim().is_empty() {
                        return Err(SkillError::EmptyField(i, "name"));
                    }
                }
                SkillStep::Check { path, contains } => {
                    if path.trim().is_empty() {
                        return Err(SkillError::EmptyField(i, "path"));
                    }
                    if contains.is_empty() {
                        return Err(SkillError::EmptyField(i, "contains"));
                    }
                }
                SkillStep::Note { text } => {
                    if text.trim().is_empty() {
                        return Err(SkillError::EmptyField(i, "text"));
                    }
                }
            }
        }
        Ok(())
    }
}

/// Result of running one command step.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandOutput {
    pub code: i32,
    pub stdout: String,
    pub stderr: String,
}

/// Abstraction over process execution so skills can be tested hermetically.
pub trait CommandRunner {
    fn run(
        &self,
        program: &str,
        args: &[String],
        cwd: &Path,
    ) -> Result<CommandOutput, String>;
}

/// Runs real processes.
pub struct ProcessRunner;

impl CommandRunner for ProcessRunner {
    fn run(
        &self,
        program: &str,
        args: &[String],
        cwd: &Path,
    ) -> Result<CommandOutput, String> {
        let output = Command::new(program)
            .args(args)
            .current_dir(cwd)
            .output()
            .map_err(|e| format!("failed to run `{program}`: {e}"))?;
        Ok(CommandOutput {
            code: output.status.code().unwrap_or(-1),
            stdout: String::from_utf8_lossy(&output.stdout).to_string(),
            stderr: String::from_utf8_lossy(&output.stderr).to_string(),
        })
    }
}

/// Executes a skill against a project root.
pub fn run_skill(
    manifest: &SkillManifest,
    root: &Path,
    runner: &dyn CommandRunner,
    inputs: &std::collections::HashMap<String, String>,
) -> SkillOutcome {
    let mut outcome = SkillOutcome::default();
    for (index, step) in manifest.steps.iter().enumerate() {
        match step {
            SkillStep::Ask { id, prompt } => {
                if let Some(value) = inputs.get(id) {
                    outcome.log.push(format!("ask {id}: {value}"));
                } else {
                    outcome.needs_input.push(format!("{id}: {prompt}"));
                }
            }
            SkillStep::Command {
                name,
                args,
                expect_exit,
                cwd,
            } => {
                let dir = cwd
                    .as_deref()
                    .map(|p| root.join(p))
                    .unwrap_or_else(|| root.to_path_buf());
                match runner.run(name, args, &dir) {
                    Ok(output) if output.code == *expect_exit => {
                        outcome.log.push(format!(
                            "command `{} {}` exited {}",
                            name,
                            args.join(" "),
                            output.code
                        ));
                    }
                    Ok(output) => outcome.failures.push(format!(
                        "step {index}: `{} {}` exited {} (expected {})",
                        name,
                        args.join(" "),
                        output.code,
                        expect_exit
                    )),
                    Err(error) => {
                        outcome.failures.push(format!("step {index}: {error}"));
                    }
                }
            }
            SkillStep::Check { path, contains } => {
                let target = root.join(path);
                match std::fs::read_to_string(&target) {
                    Ok(text) if text.contains(contains) => {
                        outcome
                            .log
                            .push(format!("check {path}: found `{contains}`"));
                    }
                    Ok(_) => outcome.failures.push(format!(
                        "step {index}: `{path}` does not contain `{contains}`"
                    )),
                    Err(error) => outcome.failures.push(format!(
                        "step {index}: failed to read `{path}`: {error}"
                    )),
                }
            }
            SkillStep::Note { text } => {
                outcome.log.push(format!("note: {text}"));
            }
        }
    }
    outcome
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SkillOutcome {
    pub log: Vec<String>,
    pub needs_input: Vec<String>,
    pub failures: Vec<String>,
}

impl SkillOutcome {
    pub fn passed(&self) -> bool {
        self.failures.is_empty()
    }
}

/// Parse and validate one manifest from TOML text.
pub fn parse_skill(content: &str) -> Result<SkillManifest, SkillError> {
    let manifest: SkillManifest = toml::from_str(content)
        .map_err(|e| SkillError::Parse(e.to_string()))?;
    manifest.validate()?;
    Ok(manifest)
}

/// Load and validate one skill manifest file.
///
/// The file stem must match the declared skill name so `foo.toml` cannot
/// silently define a differently named skill.
pub fn load_skill(path: &Path) -> Result<SkillManifest, SkillError> {
    let content = std::fs::read_to_string(path)
        .map_err(|e| SkillError::Io(format!("{}: {e}", path.display())))?;
    let manifest = parse_skill(&content)?;
    if let Some(stem) = path.file_stem().and_then(|stem| stem.to_str())
        && stem != manifest.skill.name
    {
        return Err(SkillError::NameMismatch {
            file: stem.to_string(),
            name: manifest.skill.name,
        });
    }
    Ok(manifest)
}

/// Discover all skills from `packages/<pkg>/skills/*.toml`, skipping invalid
/// ones.
pub fn discover_skills(root_path: &Path) -> Vec<SkillManifest> {
    discover_skills_report(root_path).0
}

/// Discover skills and collect `(path, error)` entries for invalid manifests.
///
/// Skills are co-located with the package they configure: `packages/<pkg>/
/// skills/<name>.toml`.
pub fn discover_skills_report(
    root_path: &Path,
) -> (Vec<SkillManifest>, Vec<(PathBuf, SkillError)>) {
    let packages_dir = root_path.join("packages");
    let mut skills = Vec::new();
    let mut errors = Vec::new();
    if !packages_dir.exists() {
        return (skills, errors);
    }
    let mut packages: Vec<PathBuf> = std::fs::read_dir(&packages_dir)
        .map(|entries| {
            entries
                .flatten()
                .filter(|entry| entry.path().is_dir())
                .map(|entry| entry.path())
                .collect()
        })
        .unwrap_or_default();
    packages.sort();
    for package in packages {
        let skills_dir = package.join("skills");
        if !skills_dir.is_dir() {
            continue;
        }
        let mut manifests: Vec<PathBuf> = std::fs::read_dir(&skills_dir)
            .map(|entries| {
                entries
                    .flatten()
                    .map(|entry| entry.path())
                    .filter(|path| {
                        path.is_file()
                            && path.extension().is_some_and(|ext| ext == "toml")
                    })
                    .collect()
            })
            .unwrap_or_default();
        manifests.sort();
        for manifest_path in manifests {
            match load_skill(&manifest_path) {
                Ok(skill) => skills.push(skill),
                Err(error) => errors.push((manifest_path, error)),
            }
        }
    }
    (skills, errors)
}

/// Convert discovered skills into the tools.json format.
pub fn skills_to_tools_json(
    skills: &[SkillManifest],
) -> Vec<serde_json::Value> {
    skills
        .iter()
        .map(|s| {
            serde_json::json!({
                "name": format!("skill_{}", s.skill.name.replace('-', "_")),
                "description": s.skill.description,
                "parameters": {
                    "type": "object",
                    "properties": {
                        "steps": {
                            "type": "array",
                            "items": { "type": "object" },
                            "description": "Typed executable steps for this skill"
                        }
                    }
                },
                "skill_meta": {
                    "name": s.skill.name,
                    "version": s.skill.version,
                    "tags": s.skill.tags,
                    "requires": s.skill.requires,
                    "steps": s.steps,
                }
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    struct FakeRunner {
        calls: std::cell::RefCell<Vec<(String, Vec<String>)>>,
        code: i32,
    }

    impl CommandRunner for FakeRunner {
        fn run(
            &self,
            program: &str,
            args: &[String],
            _cwd: &Path,
        ) -> Result<CommandOutput, String> {
            self.calls
                .borrow_mut()
                .push((program.to_string(), args.to_vec()));
            Ok(CommandOutput {
                code: self.code,
                stdout: String::new(),
                stderr: String::new(),
            })
        }
    }

    const SRC: &str = r#"
[skill]
name = "demo"
version = "1.0.0"
description = "Demo skill"
author = "MontRS"
tags = ["demo"]
requires = ["montrs.test"]

[[step]]
kind = "ask"
id = "scope"
prompt = "What are we checking?"

[[step]]
kind = "command"
name = "montrs"
args = ["test"]
expect_exit = 0

[[step]]
kind = "check"
path = "Cargo.toml"
contains = "name"
"#;

    #[test]
    fn parses_typed_steps() {
        let skill = parse_skill(SRC).unwrap();
        assert_eq!(skill.steps.len(), 3);
        assert!(matches!(skill.steps[0], SkillStep::Ask { .. }));
        assert!(matches!(skill.steps[1], SkillStep::Command { .. }));
        assert!(matches!(skill.steps[2], SkillStep::Check { .. }));
    }

    #[test]
    fn rejects_duplicate_ask_ids_and_empty_steps() {
        let duplicate = r#"
[skill]
name = "x"
version = "1"
description = "x"
author = "a"
[[step]]
kind = "ask"
id = "q"
prompt = "one"
[[step]]
kind = "ask"
id = "q"
prompt = "two"
"#;
        assert_eq!(
            parse_skill(duplicate).unwrap_err(),
            SkillError::DuplicateAskId("q".to_string())
        );
        let empty = r#"
[skill]
name = "x"
version = "1"
description = "x"
author = "a"
"#;
        assert_eq!(parse_skill(empty).unwrap_err(), SkillError::NoSteps);
    }

    #[test]
    fn repository_skills_are_valid() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let (skills, errors) = discover_skills_report(&root);
        assert!(errors.is_empty(), "invalid skills: {errors:?}");
        let names: std::collections::BTreeSet<&str> =
            skills.iter().map(|s| s.skill.name.as_str()).collect();
        assert_eq!(
            names,
            std::collections::BTreeSet::from([
                "database-setup",
                "deployment",
                "haptics-setup",
                "testing",
            ])
        );
    }

    #[test]
    fn rejects_skill_file_name_mismatch() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("other.toml");
        std::fs::write(&path, SRC).unwrap();
        assert_eq!(
            load_skill(&path).unwrap_err(),
            SkillError::NameMismatch {
                file: "other".to_string(),
                name: "demo".to_string(),
            }
        );
    }

    #[test]
    fn runs_command_check_and_tracks_missing_input() {
        let skill = parse_skill(SRC).unwrap();
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let runner = FakeRunner {
            calls: std::cell::RefCell::new(Vec::new()),
            code: 0,
        };
        let outcome = run_skill(&skill, root, &runner, &HashMap::new());
        assert!(outcome.passed());
        assert_eq!(outcome.needs_input.len(), 1);
        assert_eq!(runner.calls.borrow().len(), 1);

        let failing = FakeRunner {
            calls: std::cell::RefCell::new(Vec::new()),
            code: 7,
        };
        let outcome = run_skill(&skill, root, &failing, &HashMap::new());
        assert!(!outcome.passed());
        assert!(outcome.failures[0].contains("exited 7"));
    }
}
