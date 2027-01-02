// بِسْمِ اللَّهِ الرَّحْمَنِ الرَّحِيم
// This file is part of montrs.
// Copyright (C) 2026-Present Afsall Inc.
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Empirical evaluation of agent-facing rules.
//!
//! A prose rule earns its context budget only if we can show what happens
//! without it. Each probe pairs a rule stated in agent-facing text with two
//! fixtures:
//!
//! - a compliant fixture that must pass the executable check;
//! - a violating fixture that must fail the executable check.
//!
//! A probe is **enforced** when the compliant fixture passes and the violating
//! fixture is rejected. The report also measures how many context tokens live
//! in sources that have at least one enforced rule.

use crate::{
    context::scan_context, doc_rules, package_rules, skills::load_skill,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeSet,
    path::Path,
    sync::atomic::{AtomicU64, Ordering},
};

static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ProbeKind {
    PackageRules,
    PackageMatrix,
    TestingFeatures,
    Skills,
}

#[derive(Debug, Clone)]
pub struct FixtureFile {
    pub path: &'static str,
    pub content: String,
}

#[derive(Debug, Clone)]
pub struct RuleProbeSpec {
    pub id: &'static str,
    pub source: &'static str,
    pub claim: &'static str,
    pub kind: ProbeKind,
    pub compliant: Vec<FixtureFile>,
    pub violating: Vec<FixtureFile>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuleProbeResult {
    pub id: String,
    pub source: String,
    pub claim: String,
    pub compliant_passed: bool,
    pub violating_rejected: bool,
    pub executable: bool,
}

/// Result of evaluating all executable-rule probes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EvalReport {
    pub probes: Vec<RuleProbeResult>,
    pub executable_probes: usize,
    pub total_probes: usize,
    pub verified_sources: Vec<String>,
    pub verified_source_tokens: usize,
    pub total_context_tokens: usize,
    pub unverified_context_tokens: usize,
}

fn manifest(
    name: &str,
    layer: &str,
    allowed_deps: &[&str],
    deps: &[&str],
) -> String {
    let allowed = allowed_deps
        .iter()
        .map(|dep| format!("\"{dep}\""))
        .collect::<Vec<_>>()
        .join(", ");
    let mut out = format!(
        "[package]\nname = \"{name}\"\nversion = \"0.1.0\"\ndescription = \
         \"test package\"\n\n[package.metadata.montrs]\nlayer = \
         \"{layer}\"\nallowed_deps = [{allowed}]\n"
    );
    if !deps.is_empty() {
        out.push_str("\n[dependencies]\n");
        for dep in deps {
            let path = dep.strip_prefix("montrs-").unwrap_or(dep);
            out.push_str(&format!("{dep} = {{ path = \"../{path}\" }}\n"));
        }
    }
    out
}

fn fixture(path: &'static str, content: impl Into<String>) -> FixtureFile {
    FixtureFile {
        path,
        content: content.into(),
    }
}

const VALID_SKILL: &str = r#"[skill]
name = "demo"
version = "1.0.0"
description = "Demo skill"
author = "MontRS"

[[step]]
kind = "note"
text = "ok"
"#;

/// The typed task suite. Each probe is a minimal, hermetic reproduction of a
/// rule stated in agent-facing text.
pub fn probes() -> Vec<RuleProbeSpec> {
    let mut list = Vec::new();

    let platform = || {
        fixture(
            "packages/platform/Cargo.toml",
            manifest("montrs-platform", "0", &[], &[]),
        )
    };
    let core_compliant = fixture(
        "packages/core/Cargo.toml",
        manifest(
            "montrs-core",
            "0",
            &["montrs-platform"],
            &["montrs-platform"],
        ),
    );
    let core_violating = fixture(
        "packages/core/Cargo.toml",
        manifest(
            "montrs-core",
            "0",
            &["montrs-platform"],
            &["montrs-platform", "montrs-orm"],
        ),
    );

    list.push(RuleProbeSpec {
        id: "core-allowed-dependency",
        source: "packages/core/docs/invariants.md",
        claim: "Only montrs-platform is an allowed montrs-* dependency of core",
        kind: ProbeKind::PackageRules,
        compliant: vec![platform(), core_compliant],
        violating: vec![platform(), core_violating],
    });

    list.push(RuleProbeSpec {
        id: "platform-zero-dependencies",
        source: "packages/platform/docs/invariants.md",
        claim: "platform must not depend on any other montrs-* package",
        kind: ProbeKind::PackageRules,
        compliant: vec![platform()],
        violating: vec![fixture(
            "packages/platform/Cargo.toml",
            manifest("montrs-platform", "0", &[], &["montrs-core"]),
        )],
    });

    list.push(RuleProbeSpec {
        id: "package-metadata-required",
        source: "docs/agent/context-audit.md",
        claim: "every package declares layer and allowed_deps metadata",
        kind: ProbeKind::PackageRules,
        compliant: vec![platform()],
        violating: vec![fixture(
            "packages/platform/Cargo.toml",
            "[package]\nname = \"montrs-platform\"\nversion = \"0.1.0\"\n",
        )],
    });

    list.push(RuleProbeSpec {
        id: "allowed-deps-must-exist",
        source: "docs/agent/context-audit.md",
        claim: "allowed_deps entries must name real workspace packages",
        kind: ProbeKind::PackageRules,
        compliant: vec![platform()],
        violating: vec![fixture(
            "packages/platform/Cargo.toml",
            manifest("montrs-platform", "0", &["montrs-ghost"], &[]),
        )],
    });

    list.push(RuleProbeSpec {
        id: "package-description-required",
        source: "docs/agent/context-audit.md",
        claim: "every package declares a non-empty description",
        kind: ProbeKind::PackageRules,
        compliant: vec![platform()],
        violating: vec![fixture(
            "packages/platform/Cargo.toml",
            "[package]\nname = \"montrs-platform\"\nversion = \
             \"0.1.0\"\n\n[package.metadata.montrs]\nlayer = \
             \"0\"\nallowed_deps = []\n",
        )],
    });

    list.push(RuleProbeSpec {
        id: "layer-hierarchy",
        source: "docs/architecture/packages.md",
        claim: "a package may only depend on the same or a lower layer",
        kind: ProbeKind::PackageRules,
        compliant: vec![
            fixture(
                "packages/base/Cargo.toml",
                manifest("montrs-base", "1", &[], &[]),
            ),
            fixture(
                "packages/feature/Cargo.toml",
                manifest(
                    "montrs-feature",
                    "2",
                    &["montrs-base"],
                    &["montrs-base"],
                ),
            ),
        ],
        violating: vec![
            fixture(
                "packages/base/Cargo.toml",
                manifest("montrs-base", "2", &[], &[]),
            ),
            fixture(
                "packages/feature/Cargo.toml",
                manifest(
                    "montrs-feature",
                    "1",
                    &["montrs-base"],
                    &["montrs-base"],
                ),
            ),
        ],
    });

    let matrix_header = "| Package | Layer | Responsibility |\n|---|---|---|\n";
    let matrix_compliant = format!(
        "{matrix_header}| `montrs-platform` | 0 | Platform abstraction |\n"
    );
    let matrix_missing = matrix_header.to_string();
    let matrix_wrong_layer = format!(
        "{matrix_header}| `montrs-platform` | 2 | Platform abstraction |\n"
    );

    list.push(RuleProbeSpec {
        id: "package-matrix-complete",
        source: "docs/architecture/packages.md",
        claim: "every workspace package appears in the package matrix",
        kind: ProbeKind::PackageMatrix,
        compliant: vec![
            platform(),
            fixture("docs/architecture/packages.md", matrix_compliant.clone()),
        ],
        violating: vec![
            platform(),
            fixture("docs/architecture/packages.md", matrix_missing),
        ],
    });

    list.push(RuleProbeSpec {
        id: "package-matrix-layer-matches",
        source: "docs/architecture/packages.md",
        claim: "the package matrix layer matches Cargo metadata",
        kind: ProbeKind::PackageMatrix,
        compliant: vec![
            platform(),
            fixture("docs/architecture/packages.md", matrix_compliant),
        ],
        violating: vec![
            platform(),
            fixture("docs/architecture/packages.md", matrix_wrong_layer),
        ],
    });

    let test_manifest = "[package]\nname = \"montrs-test\"\nversion = \
                         \"0.1.0\"\ndescription = \"test \
                         package\"\n\n[features]\ndefault = []\nhttp = \
                         []\nfuzz = []\n";
    let testing_header = "| Feature | Adds | What it tests |\n|---|---|---|\n";
    let testing_compliant = format!(
        "{testing_header}| `http` | client | requests |\n| `fuzz` | proptest \
         | fuzzing |\n"
    );
    let testing_missing =
        format!("{testing_header}| `http` | client | requests |\n");
    let testing_stale = format!(
        "{testing_header}| `http` | client | requests |\n| `fuzz` | proptest \
         | fuzzing |\n| `ghost` | nothing | stale |\n"
    );

    list.push(RuleProbeSpec {
        id: "testing-features-documented",
        source: "docs/testing/index.md",
        claim: "every non-default montrs-test feature is documented",
        kind: ProbeKind::TestingFeatures,
        compliant: vec![
            fixture("packages/test/Cargo.toml", test_manifest),
            fixture("docs/testing/index.md", testing_compliant.clone()),
        ],
        violating: vec![
            fixture("packages/test/Cargo.toml", test_manifest),
            fixture("docs/testing/index.md", testing_missing),
        ],
    });

    list.push(RuleProbeSpec {
        id: "testing-doc-features-exist",
        source: "docs/testing/index.md",
        claim: "documented montrs-test features exist in Cargo metadata",
        kind: ProbeKind::TestingFeatures,
        compliant: vec![
            fixture("packages/test/Cargo.toml", test_manifest),
            fixture("docs/testing/index.md", testing_compliant),
        ],
        violating: vec![
            fixture("packages/test/Cargo.toml", test_manifest),
            fixture("docs/testing/index.md", testing_stale),
        ],
    });

    list.push(RuleProbeSpec {
        id: "skills-reject-unknown-fields",
        source: "docs/agent/skills.md",
        claim: "unknown fields are rejected",
        kind: ProbeKind::Skills,
        compliant: vec![fixture("packages/demo/skills/demo.toml", VALID_SKILL)],
        violating: vec![fixture(
            "packages/demo/skills/demo.toml",
            VALID_SKILL.replace(
                "author = \"MontRS\"",
                "author = \"MontRS\"\nextra = \"nope\"",
            ),
        )],
    });

    list.push(RuleProbeSpec {
        id: "skills-unique-ask-ids",
        source: "docs/agent/skills.md",
        claim: "ask ids must be unique",
        kind: ProbeKind::Skills,
        compliant: vec![fixture("packages/demo/skills/demo.toml", VALID_SKILL)],
        violating: vec![fixture(
            "packages/demo/skills/demo.toml",
            r#"[skill]
name = "demo"
version = "1.0.0"
description = "Demo skill"
author = "MontRS"

[[step]]
kind = "ask"
id = "q"
prompt = "one"

[[step]]
kind = "ask"
id = "q"
prompt = "two"
"#,
        )],
    });

    list.push(RuleProbeSpec {
        id: "skills-file-name-matches",
        source: "docs/agent/skills.md",
        claim: "the file stem must match the skill name",
        kind: ProbeKind::Skills,
        compliant: vec![fixture("packages/demo/skills/demo.toml", VALID_SKILL)],
        violating: vec![fixture(
            "packages/demo/skills/other.toml",
            VALID_SKILL,
        )],
    });

    list.push(RuleProbeSpec {
        id: "skills-require-steps",
        source: "docs/agent/skills.md",
        claim: "a skill must define at least one step",
        kind: ProbeKind::Skills,
        compliant: vec![fixture("packages/demo/skills/demo.toml", VALID_SKILL)],
        violating: vec![fixture(
            "packages/demo/skills/demo.toml",
            "[skill]\nname = \"demo\"\nversion = \"1.0.0\"\ndescription = \
             \"Demo skill\"\nauthor = \"MontRS\"\n",
        )],
    });

    list
}

fn write_fixture(root: &Path, files: &[FixtureFile]) -> bool {
    for file in files {
        let path = root.join(file.path);
        if let Some(parent) = path.parent()
            && std::fs::create_dir_all(parent).is_err()
        {
            return false;
        }
        if std::fs::write(path, &file.content).is_err() {
            return false;
        }
    }
    true
}

/// Returns true when every check in the fixture passes.
fn evaluate_fixture(kind: ProbeKind, files: &[FixtureFile]) -> bool {
    let dir = std::env::temp_dir().join(format!(
        "montrs-context-eval-{}-{}",
        std::process::id(),
        NEXT_TEMP.fetch_add(1, Ordering::Relaxed)
    ));
    if std::fs::create_dir_all(&dir).is_err() {
        return false;
    }
    if !write_fixture(&dir, files) {
        let _ = std::fs::remove_dir_all(&dir);
        return false;
    }
    let result = match kind {
        ProbeKind::PackageRules => package_rules::check(&dir).is_empty(),
        ProbeKind::PackageMatrix => {
            doc_rules::check_package_matrix(&dir).is_empty()
        }
        ProbeKind::TestingFeatures => {
            doc_rules::check_testing_features(&dir).is_empty()
        }
        ProbeKind::Skills => {
            let manifests: Vec<_> = files
                .iter()
                .filter(|file| file.path.ends_with(".toml"))
                .collect();
            !manifests.is_empty()
                && manifests
                    .iter()
                    .all(|file| load_skill(&dir.join(file.path)).is_ok())
        }
    };
    let _ = std::fs::remove_dir_all(&dir);
    result
}

/// Run every probe and measure context-token coverage of enforced sources.
pub fn run_eval(root: &Path) -> EvalReport {
    let mut results = Vec::new();
    for probe in probes() {
        let compliant_passed = evaluate_fixture(probe.kind, &probe.compliant);
        let violating_rejected =
            !evaluate_fixture(probe.kind, &probe.violating);
        results.push(RuleProbeResult {
            id: probe.id.to_string(),
            source: probe.source.to_string(),
            claim: probe.claim.to_string(),
            compliant_passed,
            violating_rejected,
            executable: compliant_passed && violating_rejected,
        });
    }

    let sources: BTreeSet<String> = results
        .iter()
        .filter(|result| result.executable)
        .map(|result| result.source.clone())
        .collect();
    let context = scan_context(root);
    let verified_source_tokens = context
        .units
        .iter()
        .filter(|unit| sources.contains(&unit.path))
        .map(|unit| unit.approx_tokens)
        .sum::<usize>();
    let total_context_tokens = context.total_approx_tokens;
    let executable_probes =
        results.iter().filter(|result| result.executable).count();

    EvalReport {
        total_probes: results.len(),
        executable_probes,
        probes: results,
        verified_sources: sources.into_iter().collect(),
        verified_source_tokens,
        total_context_tokens,
        unverified_context_tokens: total_context_tokens
            .saturating_sub(verified_source_tokens),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_probe_is_enforced_by_code() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let report = run_eval(&root);
        for probe in &report.probes {
            assert!(
                probe.compliant_passed,
                "compliant fixture failed for {}",
                probe.id
            );
            assert!(
                probe.violating_rejected,
                "violating fixture passed for {}",
                probe.id
            );
            assert!(probe.executable, "probe not executable: {}", probe.id);
        }
        assert_eq!(report.executable_probes, report.total_probes);
        assert!(
            report
                .verified_sources
                .contains(&"packages/core/docs/invariants.md".to_string())
        );
        assert!(
            report
                .verified_sources
                .contains(&"docs/agent/skills.md".to_string())
        );
        assert!(
            report
                .verified_sources
                .contains(&"docs/architecture/packages.md".to_string())
        );
        assert!(
            report
                .verified_sources
                .contains(&"docs/testing/index.md".to_string())
        );
        assert!(report.verified_source_tokens > 0);
        assert!(report.total_context_tokens >= report.verified_source_tokens);
    }
}
