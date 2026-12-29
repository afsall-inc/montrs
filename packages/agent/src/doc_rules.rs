// بِسْمِ اللَّهِ الرَّحْمَنِ الرَّحِيم
// This file is part of montrs.
// Copyright (C) 2026-Present Afsall Inc.
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Executable checks for documentation that must stay in sync with code.
//!
//! Large docs are context cost. Where a doc mirrors machine-readable data we
//! enforce the mirror instead of trusting prose:
//!
//! - `docs/architecture/packages.md` must list every workspace package with its
//!   Cargo layer and a non-empty responsibility;
//! - `docs/testing/index.md` must document every non-default `montrs-test`
//!   feature, and every documented feature must exist.

use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

fn str_at<'a>(value: &'a toml::Value, keys: &[&str]) -> Option<&'a str> {
    let mut current = value;
    for key in keys {
        current = current.get(*key)?;
    }
    current.as_str()
}

struct PackageDocInfo {
    layer: Option<u8>,
}

fn workspace_packages(root: &Path) -> BTreeMap<String, PackageDocInfo> {
    let mut packages = BTreeMap::new();
    let packages_dir = root.join("packages");
    let Ok(entries) = std::fs::read_dir(&packages_dir) else {
        return packages;
    };
    for entry in entries.flatten() {
        let cargo_path = entry.path().join("Cargo.toml");
        if !cargo_path.is_file() {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&cargo_path) else {
            continue;
        };
        let Ok(value) = toml::from_str::<toml::Value>(&text) else {
            continue;
        };
        let Some(name) = str_at(&value, &["package", "name"]) else {
            continue;
        };
        let layer = str_at(&value, &["package", "metadata", "montrs", "layer"])
            .and_then(|raw| raw.parse::<u8>().ok());
        packages.insert(name.to_string(), PackageDocInfo { layer });
    }
    packages
}

/// Check `docs/architecture/packages.md` package table against Cargo metadata.
pub fn check_package_matrix(root: &Path) -> Vec<String> {
    let packages = workspace_packages(root);
    if packages.is_empty() {
        return Vec::new();
    }
    let mut violations = Vec::new();
    let doc_path = root.join("docs/architecture/packages.md");
    let doc = match std::fs::read_to_string(&doc_path) {
        Ok(doc) => doc,
        Err(error) => {
            return vec![format!(
                "Failed to read docs/architecture/packages.md: {error}"
            )];
        }
    };

    let mut documented: BTreeMap<String, (u8, String)> = BTreeMap::new();
    for line in doc.lines() {
        let trimmed = line.trim();
        if !trimmed.starts_with('|') {
            continue;
        }
        let cells: Vec<&str> = trimmed
            .trim_matches('|')
            .split('|')
            .map(str::trim)
            .collect();
        if cells.len() < 3 {
            continue;
        }
        if !(cells[0].starts_with('`') && cells[0].ends_with('`')) {
            continue;
        }
        let name = cells[0].trim_matches('`').trim();
        if !name.starts_with("montrs") {
            continue;
        }
        match cells[1].parse::<u8>() {
            Ok(layer) => {
                documented
                    .insert(name.to_string(), (layer, cells[2].to_string()));
            }
            Err(_) => violations.push(format!(
                "Malformed package table row for '{name}': layer '{}' is not \
                 a number.",
                cells[1]
            )),
        }
    }

    for (name, info) in &packages {
        match documented.get(name) {
            None => violations.push(format!(
                "Package '{name}' is not documented in \
                 docs/architecture/packages.md package table."
            )),
            Some((doc_layer, responsibility)) => {
                if let Some(layer) = info.layer
                    && *doc_layer != layer
                {
                    violations.push(format!(
                        "Package '{name}' is listed at layer {doc_layer} in \
                         docs/architecture/packages.md but Cargo metadata \
                         says layer {layer}."
                    ));
                }
                if responsibility.trim().is_empty() {
                    violations.push(format!(
                        "Package '{name}' has an empty responsibility in \
                         docs/architecture/packages.md."
                    ));
                }
            }
        }
    }
    for name in documented.keys() {
        if !packages.contains_key(name) {
            violations.push(format!(
                "docs/architecture/packages.md lists '{name}', which is not a \
                 workspace package."
            ));
        }
    }
    violations
}

/// Check `docs/testing/index.md` feature table against `montrs-test` features.
pub fn check_testing_features(root: &Path) -> Vec<String> {
    let manifest_path = root.join("packages/test/Cargo.toml");
    if !manifest_path.is_file() {
        return Vec::new();
    }
    let Ok(text) = std::fs::read_to_string(&manifest_path) else {
        return vec![format!("Failed to read {}.", manifest_path.display())];
    };
    let Ok(value) = toml::from_str::<toml::Value>(&text) else {
        return vec![format!("Failed to parse {}.", manifest_path.display())];
    };
    let features: BTreeSet<String> = value
        .get("features")
        .and_then(|features| features.as_table())
        .map(|table| {
            table
                .keys()
                .filter(|key| key.as_str() != "default")
                .cloned()
                .collect()
        })
        .unwrap_or_default();

    let doc_path = root.join("docs/testing/index.md");
    let doc = match std::fs::read_to_string(&doc_path) {
        Ok(doc) => doc,
        Err(error) => {
            return vec![format!(
                "Failed to read docs/testing/index.md: {error}"
            )];
        }
    };
    let mut documented = BTreeSet::new();
    let mut in_feature_table = false;
    for line in doc.lines() {
        let trimmed = line.trim();
        if !in_feature_table {
            if trimmed.starts_with("| Feature |") {
                in_feature_table = true;
            }
            continue;
        }
        if !trimmed.starts_with('|') {
            break;
        }
        let first = trimmed
            .trim_matches('|')
            .split('|')
            .next()
            .unwrap_or("")
            .trim();
        if let Some(name) = first
            .strip_prefix('`')
            .and_then(|cell| cell.strip_suffix('`'))
        {
            documented.insert(name.to_string());
        }
    }

    let mut violations = Vec::new();
    for feature in &features {
        if !documented.contains(feature) {
            violations.push(format!(
                "Feature '{feature}' of montrs-test is not documented in the \
                 docs/testing/index.md feature table."
            ));
        }
    }
    for feature in &documented {
        if !features.contains(feature) {
            violations.push(format!(
                "docs/testing/index.md documents feature '{feature}', but \
                 montrs-test does not define it."
            ));
        }
    }
    violations
}

/// Run every documentation consistency check.
pub fn check(root: &Path) -> Vec<String> {
    let mut violations = check_package_matrix(root);
    violations.extend(check_testing_features(root));
    violations
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(root: &Path, path: &str, content: &str) {
        let path = root.join(path);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        std::fs::write(path, content).unwrap();
    }

    fn package_cargo(name: &str, layer: &str) -> String {
        format!(
            "[package]\nname = \"{name}\"\nversion = \"0.1.0\"\ndescription = \
             \"test package\"\n\n[package.metadata.montrs]\nlayer = \
             \"{layer}\"\nallowed_deps = []\n"
        )
    }

    #[test]
    fn package_matrix_must_match_workspace() {
        let dir = tempfile::tempdir().unwrap();
        write(
            dir.path(),
            "packages/core/Cargo.toml",
            &package_cargo("montrs-core", "0"),
        );
        write(
            dir.path(),
            "docs/architecture/packages.md",
            "| Package | Layer | Responsibility |\n|---|---|---|\n| \
             `montrs-core` | 0 | Core traits |\n",
        );
        assert_eq!(check_package_matrix(dir.path()), Vec::<String>::new());

        write(
            dir.path(),
            "docs/architecture/packages.md",
            "| Package | Layer | Responsibility |\n|---|---|---|\n| \
             `montrs-core` | 1 | |\n| `montrs-ghost` | 0 | Stale |\n",
        );
        let violations = check_package_matrix(dir.path());
        assert!(
            violations
                .iter()
                .any(|v| v.contains("layer 1") && v.contains("layer 0"))
        );
        assert!(
            violations
                .iter()
                .any(|v| v.contains("empty responsibility"))
        );
        assert!(violations.iter().any(
            |v| v.contains("montrs-ghost") && v.contains("not a workspace")
        ));
    }

    #[test]
    fn testing_features_must_match_docs() {
        let dir = tempfile::tempdir().unwrap();
        write(
            dir.path(),
            "packages/test/Cargo.toml",
            "[package]\nname = \"montrs-test\"\nversion = \
             \"0.1.0\"\ndescription = \"test package\"\n\n[features]\ndefault \
             = []\nhttp = []\nfuzz = []\n",
        );
        write(
            dir.path(),
            "docs/testing/index.md",
            "| Feature | Adds | What it tests |\n|---|---|---|\n| `http` | \
             client | requests |\n\nAfter the table.\n",
        );
        let violations = check_testing_features(dir.path());
        assert!(
            violations
                .iter()
                .any(|v| v.contains("fuzz") && v.contains("not documented"))
        );

        write(
            dir.path(),
            "docs/testing/index.md",
            "| Feature | Adds | What it tests |\n|---|---|---|\n| `http` | \
             client | requests |\n| `fuzz` | proptest | fuzzing |\n| `ghost` \
             | nothing | stale |\n\nAfter the table.\n",
        );
        let violations = check_testing_features(dir.path());
        assert_eq!(violations.len(), 1);
        assert!(
            violations[0].contains("ghost")
                && violations[0].contains("does not define")
        );
    }
}
