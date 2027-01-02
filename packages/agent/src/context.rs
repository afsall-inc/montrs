// بِسْمِ اللَّهِ الرَّحْمَنِ الرَّحِيم
// This file is part of montrs.
// Copyright (C) 2026-Present Afsall Inc.
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Inventory of agent-facing text so it can be measured, budgeted, and
//! replaced by executable types, lints, and tests.

use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize,
)]
#[serde(rename_all = "kebab-case")]
pub enum ContextCategory {
    AgentsMd,
    Rules,
    Skills,
    AgentDocs,
    ArchitectureDocs,
    PackageDocs,
    Documentation,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContextUnit {
    pub path: String,
    pub category: ContextCategory,
    pub bytes: usize,
    pub lines: usize,
    pub approx_tokens: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ContextReport {
    pub units: Vec<ContextUnit>,
    pub total_bytes: usize,
    pub total_lines: usize,
    pub total_approx_tokens: usize,
}

impl ContextReport {
    pub fn by_category(&self) -> Vec<(ContextCategory, usize, usize)> {
        let mut totals: std::collections::BTreeMap<
            ContextCategory,
            (usize, usize),
        > = std::collections::BTreeMap::new();
        for unit in &self.units {
            let entry = totals.entry(unit.category).or_insert((0, 0));
            entry.0 += 1;
            entry.1 += unit.approx_tokens;
        }
        totals
            .into_iter()
            .map(|(category, (count, tokens))| (category, count, tokens))
            .collect()
    }
}

fn relative_path(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/")
}

fn is_skill(relative: &str) -> bool {
    relative.starts_with("packages/")
        && relative.contains("/skills/")
        && relative.ends_with(".toml")
}

fn classify(relative: &str) -> ContextCategory {
    if relative == "AGENTS.md" {
        ContextCategory::AgentsMd
    } else if relative.starts_with(".agent/rules/")
        || relative.starts_with(".trae/rules/")
    {
        ContextCategory::Rules
    } else if is_skill(relative) {
        ContextCategory::Skills
    } else if relative.starts_with("docs/agent/") {
        ContextCategory::AgentDocs
    } else if relative.starts_with("docs/architecture/") {
        ContextCategory::ArchitectureDocs
    } else if relative.starts_with("packages/")
        && (relative.ends_with("/docs/invariants.md")
            || relative.ends_with("/docs/agent-guide.md"))
    {
        ContextCategory::PackageDocs
    } else {
        ContextCategory::Documentation
    }
}

fn include(relative: &str) -> bool {
    if relative == "AGENTS.md" {
        return true;
    }
    if relative.starts_with(".agent/rules/") && relative.ends_with(".md") {
        return true;
    }
    if relative.starts_with(".trae/rules/") && relative.ends_with(".md") {
        return true;
    }
    if is_skill(relative) {
        return true;
    }
    if relative.starts_with("docs/") && relative.ends_with(".md") {
        return true;
    }
    if relative.starts_with("packages/")
        && (relative.ends_with("/docs/invariants.md")
            || relative.ends_with("/docs/agent-guide.md"))
    {
        return true;
    }
    false
}

/// Count files and approximate tokens (`ceil(chars / 4)`) for every
/// agent-facing text source under `root`.
pub fn scan_context(root: &Path) -> ContextReport {
    let mut units = Vec::new();
    let walker =
        walkdir::WalkDir::new(root)
            .into_iter()
            .filter_entry(|entry| {
                let name = entry.file_name().to_string_lossy();
                !matches!(name.as_ref(), "target" | ".git" | "node_modules")
            });
    for entry in walker.flatten() {
        if !entry.file_type().is_file() {
            continue;
        }
        let path = entry.path();
        let relative = relative_path(root, path);
        if !include(&relative) {
            continue;
        }
        let Ok(content) = std::fs::read_to_string(path) else {
            continue;
        };
        let chars = content.chars().count();
        let approx_tokens = chars.div_ceil(4);
        units.push(ContextUnit {
            path: relative.clone(),
            category: classify(&relative),
            bytes: content.len(),
            lines: content.lines().count(),
            approx_tokens,
        });
    }
    units.sort_by(|a, b| a.path.cmp(&b.path));
    let total_bytes = units.iter().map(|u| u.bytes).sum();
    let total_lines = units.iter().map(|u| u.lines).sum();
    let total_approx_tokens = units.iter().map(|u| u.approx_tokens).sum();
    ContextReport {
        units,
        total_bytes,
        total_lines,
        total_approx_tokens,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn discovers_and_classifies_agent_text() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::create_dir_all(root.join(".agent/rules")).unwrap();
        std::fs::create_dir_all(root.join(".trae/rules")).unwrap();
        std::fs::create_dir_all(root.join("packages/demo/skills")).unwrap();
        std::fs::create_dir_all(root.join("docs/agent")).unwrap();
        std::fs::create_dir_all(root.join("docs/architecture")).unwrap();
        std::fs::create_dir_all(root.join("packages/demo/docs")).unwrap();
        std::fs::write(root.join("AGENTS.md"), "hello world\n").unwrap();
        std::fs::write(root.join(".agent/rules/app.md"), "rule\n").unwrap();
        std::fs::write(root.join(".trae/rules/app.md"), "rule\n").unwrap();
        std::fs::write(
            root.join("packages/demo/skills/demo.toml"),
            "[skill]\n",
        )
        .unwrap();
        std::fs::write(root.join("docs/agent/a.md"), "agent\n").unwrap();
        std::fs::write(root.join("docs/architecture/a.md"), "arch\n").unwrap();
        std::fs::write(
            root.join("packages/demo/docs/invariants.md"),
            "invariant\n",
        )
        .unwrap();
        std::fs::write(root.join("README.md"), "ignored\n").unwrap();

        let report = scan_context(root);
        assert_eq!(
            report.units.len(),
            7,
            "units: {:?}",
            report.units.iter().map(|u| &u.path).collect::<Vec<_>>()
        );
        assert_eq!(report.total_lines, 7);
        assert!(report.total_approx_tokens > 0);
        assert_eq!(
            report
                .units
                .iter()
                .find(|u| u.path == "AGENTS.md")
                .unwrap()
                .category,
            ContextCategory::AgentsMd
        );
        assert_eq!(
            report
                .units
                .iter()
                .find(|u| u.path == "packages/demo/skills/demo.toml")
                .unwrap()
                .category,
            ContextCategory::Skills
        );
    }
}
