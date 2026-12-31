# MontRS Facade Package — Agent Guide

## Overview
`montrs` is the facade crate for the entire MontRS framework. It re-exports all public APIs from sub-packages and provides convenience re-exports.

## Key Concepts
- **prelude module**: Convenience re-exports of commonly used types.
- **Feature Flags**: Each sub-package is feature-gated (e.g., `cli`, `ui`, `orm`, `icons`).
- **Binary Target**: The `montrs` CLI binary is built when the `cli` feature is enabled.
- **Default Feature Set**: `full` enables every light package; heavy or target-specific
  packages (`ui`, `icons`, `motion`, `renderer`, `desktop`, `mobile`, `three-d`, `fluid`,
  `i18n`, `web`, `auth`) stay opt-in.

## Agent Usage
- Use `montrs::prelude::*` for quick access to common types.
- Enable features selectively: `montrs = { features = ["cli", "ui"] }`.
- Primary module aliases: `montrs::core`, `montrs::platform`, `montrs::agent`, `montrs::cli`, `montrs::command`, `montrs::state`, `montrs::modeling`, `montrs::env`, `montrs::log`, `montrs::utils`.
- Feature-gated modules mirror the package names; the facade contains no logic.

## Local Invariants
Read `docs/invariants.md` before modifying.