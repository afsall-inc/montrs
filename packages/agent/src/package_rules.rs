// بِسْمِ اللَّهِ الرَّحْمَنِ الرَّحِيم
// This file is part of montrs.
// Copyright (C) 2026-Present Afsall Inc.
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Executable package-boundary rules derived from Cargo metadata.
//!
//! Package prose invariants describe dependency boundaries, but prose is not a
//! gate. This module enforces the machine-readable form directly:
//!
//! - every package declares `[package.metadata.montrs]` with a layer and
//!   `allowed_deps`;
//! - every normal dependency on another `montrs-*` workspace crate is listed in
//!   `allowed_deps`;
//! - every entry in `allowed_deps` names an existing workspace package.

use serde::Deserialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

const MAX_LAYER: u8 = 3;

#[derive(Debug, Deserialize)]
struct CargoManifest {
    package: PackageSection,
    #[serde(default)]
    dependencies: BTreeMap<String, toml::Value>,
}

#[derive(Debug, Deserialize)]
struct PackageSection {
    name: String,
    metadata: Option<PackageMetadata>,
}

#[derive(Debug, Deserialize)]
struct PackageMetadata {
    montrs: Option<MontrsMetadata>,
}

#[derive(Debug, Deserialize)]
struct MontrsMetadata {
    layer: Option<String>,
    allowed_deps: Option<Vec<String>>,
}

/// Check every workspace package under `root/packages`.
///
/// Returns actionable violation strings; an empty vector means all package
/// boundaries are machine-enforced and consistent.
pub fn check(root: &Path) -> Vec<String> {
    let packages_dir = root.join("packages");
    if !packages_dir.is_dir() {
        return Vec::new();
    }
    let mut package_dirs: Vec<_> = std::fs::read_dir(&packages_dir)
        .map(|entries| {
            entries
                .flatten()
                .filter(|entry| entry.path().is_dir())
                .map(|entry| entry.path())
                .filter(|path| path.join("Cargo.toml").is_file())
                .collect()
        })
        .unwrap_or_default();
    package_dirs.sort();

    let mut manifests = Vec::new();
    let mut violations = Vec::new();
    for dir in &package_dirs {
        let manifest_path = dir.join("Cargo.toml");
        match std::fs::read_to_string(&manifest_path)
            .map_err(|error| error.to_string())
            .and_then(|text| {
                toml::from_str::<CargoManifest>(&text)
                    .map_err(|error| error.to_string())
            }) {
            Ok(manifest) => manifests.push(manifest),
            Err(error) => violations.push(format!(
                "Failed to read package manifest `{}`: {error}",
                manifest_path.display()
            )),
        }
    }

    let workspace_crates: BTreeSet<String> =
        manifests.iter().map(|m| m.package.name.clone()).collect();

    for manifest in &manifests {
        let name = &manifest.package.name;
        let Some(montrs) = manifest
            .package
            .metadata
            .as_ref()
            .and_then(|metadata| metadata.montrs.as_ref())
        else {
            violations.push(format!(
                "Package '{name}' is missing [package.metadata.montrs]."
            ));
            continue;
        };

        match montrs.layer.as_deref() {
            None => violations.push(format!(
                "Package '{name}' is missing layer metadata (expected \
                 0-{MAX_LAYER})."
            )),
            Some(raw) => match raw.parse::<u8>() {
                Ok(layer) if layer <= MAX_LAYER => {}
                _ => violations.push(format!(
                    "Package '{name}' has invalid layer '{raw}' (expected \
                     0-{MAX_LAYER})."
                )),
            },
        }

        let Some(allowed_deps) = &montrs.allowed_deps else {
            violations.push(format!(
                "Package '{name}' is missing allowed_deps metadata."
            ));
            continue;
        };
        let allowed: BTreeSet<&str> =
            allowed_deps.iter().map(String::as_str).collect();

        for allowed_name in &allowed {
            if !workspace_crates.contains(*allowed_name) {
                violations.push(format!(
                    "Package '{name}' allows '{allowed_name}', which is not a \
                     workspace package."
                ));
            }
        }

        let mut dependencies: Vec<&String> = manifest
            .dependencies
            .keys()
            .filter(|dep| dep.starts_with("montrs-"))
            .collect();
        dependencies.sort();
        for dep in dependencies {
            if !allowed.contains(dep.as_str()) {
                violations.push(format!(
                    "Package '{name}' depends on '{dep}' which is not in \
                     allowed_deps; add it to \
                     [package.metadata.montrs].allowed_deps or remove the \
                     dependency."
                ));
            }
        }
    }

    violations
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_package(root: &Path, dir: &str, cargo: &str) {
        let path = root.join("packages").join(dir);
        std::fs::create_dir_all(&path).unwrap();
        std::fs::write(path.join("Cargo.toml"), cargo).unwrap();
    }

    #[test]
    fn accepts_declared_allowed_dependency() {
        let dir = tempfile::tempdir().unwrap();
        write_package(
            dir.path(),
            "core",
            r#"[package]
name = "montrs-core"
version = "0.1.0"
[package.metadata.montrs]
layer = "0"
allowed_deps = []
"#,
        );
        write_package(
            dir.path(),
            "app",
            r#"[package]
name = "montrs-app"
version = "0.1.0"
[package.metadata.montrs]
layer = "1"
allowed_deps = ["montrs-core"]
[dependencies]
montrs-core = { path = "../core" }
"#,
        );
        assert_eq!(check(dir.path()), Vec::<String>::new());
    }

    #[test]
    fn rejects_undeclared_and_stale_dependencies() {
        let dir = tempfile::tempdir().unwrap();
        write_package(
            dir.path(),
            "core",
            r#"[package]
name = "montrs-core"
version = "0.1.0"
[package.metadata.montrs]
layer = "0"
allowed_deps = ["montrs-ghost"]
"#,
        );
        write_package(
            dir.path(),
            "app",
            r#"[package]
name = "montrs-app"
version = "0.1.0"
[package.metadata.montrs]
layer = "1"
allowed_deps = []
[dependencies]
montrs-core = { path = "../core" }
"#,
        );
        let violations = check(dir.path());
        assert!(violations.iter().any(
            |v| v.contains("montrs-ghost") && v.contains("not a workspace")
        ));
        assert!(
            violations
                .iter()
                .any(|v| v.contains("depends on 'montrs-core'")
                    && v.contains("allowed_deps"))
        );
    }

    #[test]
    fn rejects_missing_or_invalid_metadata() {
        let dir = tempfile::tempdir().unwrap();
        write_package(
            dir.path(),
            "missing",
            "[package]\nname = \"montrs-missing\"\nversion = \"0.1.0\"\n",
        );
        write_package(
            dir.path(),
            "bad-layer",
            r#"[package]
name = "montrs-bad-layer"
version = "0.1.0"
[package.metadata.montrs]
layer = "9"
allowed_deps = []
"#,
        );
        let violations = check(dir.path());
        assert!(
            violations
                .iter()
                .any(|v| v.contains("missing [package.metadata.montrs]"))
        );
        assert!(violations.iter().any(|v| v.contains("invalid layer '9'")));
    }
}
