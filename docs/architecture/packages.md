# Package Boundaries & Responsibilities

MontRS is a layered workspace. Each package's layer, allowed dependencies, and
responsibility live in its `Cargo.toml` under `[package.metadata.montrs]` and
`package.description`; those values are the source of truth.

## Rules

- A package may depend only on packages at the same layer or lower.
- Normal dependencies on `montrs-*` crates must be listed in `allowed_deps`.
- Every package has local invariants at `packages/<name>/docs/invariants.md`.

`montrs agent check` enforces metadata, dependency, layer, and package-matrix
consistency. `montrs agent context --eval` proves these rules with
compliant/violating fixtures.

## Package Matrix

| Package | Layer | Responsibility |
|---|---|---|
| `montrs-core` | 0 | Foundational traits, routing engine, and AppSpec definitions for MontRS |
| `montrs-platform` | 0 | Platform abstraction for MontRS — Target enum, PlatformAdapter trait, and per-platform shells |
| `montrs-runtime` | 0 | MontRS runtime — general-purpose Rust runtime with ops, extensions, resource table, and event loop |
| `montrs-validator` | 0 | Declarative validation and metadata generation via proc-macros |
| `montrs-agentignore` | 1 | Agent-first .agentignore patterns |
| `montrs-content` | 1 | Deterministic typed Markdown content collections for MontRS |
| `montrs-i18n` | 1 | MontRS internationalization — reactive translations for MontRS applications |
| `montrs-image-core` | 1 | Validated, deterministic image specifications for MontRS |
| `montrs-metadata` | 1 | MontRS metadata — abstract all project metadata into montrs.toml, replacing cargo-leptos metadata |
| `montrs-math` | 1 | Shared deterministic math — vectors, quaternions, matrices, sampling, noise, dense linear algebra, exact time, colour - Apache-2.0 / MIT |
| `montrs-modeling` | 1 | Polyhedral B-Rep mesh, invariants, primitives, and modeling operations - Apache-2.0 / MIT |
| `montrs-utils` | 1 | Generic pure helper functions for MontRS |
| `montrs-agent` | 2 | Agent-first snapshots, error tracking, context audits, and executable skills |
| `montrs-auth` | 2 | Comprehensive authentication system for MontRS |
| `montrs-bench` | 2 | Professional-grade benchmarking utilities for MontRS |
| `montrs-build` | 2 | MontRS build pipeline — pipeline trait and config, file watcher, and dev server |
| `montrs-cache` | 2 | Content-addressed incremental cache for MontRS build steps and tasks |
| `montrs-cad` | 2 | 2D profiles, extrusion, and CAD export helpers built on montrs-modeling - Apache-2.0 / MIT |
| `montrs-command` | 2 | Typed command registry and deterministic search for MontRS |
| `montrs-deps` | 2 | MontRS dependency management — [deps] section processing |
| `montrs-env` | 2 | MontRS environment variable manager |
| `montrs-fluid` | 2 | Small particle dynamics for fluid and general simulations |
| `montrs-fmt` | 2 | A specialized formatter for MontRS projects, supporting view! macros and non-doc comments. |
| `montrs-haptics` | 2 | Cross-platform haptic feedback for web, desktop, and mobile |
| `montrs-hotkeys-core` | 2 | Platform-independent keyboard shortcut parsing and matching for MontRS |
| `montrs-hotkeys-web` | 2 | Browser keyboard shortcut adapter for MontRS |
| `montrs-hotpatch` | 2 | MontRS dev hot-patch stack — C ABI, patch tooling, dev shell, view patches, and the app-facing `serve!` runtime |
| `montrs-icons` | 2 | Lucide icons for MontRS applications — 1600+ icons with category-based features |
| `montrs-image-optimizer` | 2 | Bounded server-side image optimization for MontRS |
| `montrs-lang` | 2 | Declarative pipe language for montrs-modeling - Apache-2.0 / MIT |
| `montrs-lockfile` | 2 | MontRS lockfile — deterministic tool version locking |
| `montrs-log` | 2 | MontRS log store — structured log capture, streaming, and retention |
| `montrs-motion` | 2 | Animation library for MontRS — spring physics, tweening, gestures, SVG, and video |
| `montrs-orm` | 2 | SQL-first, backend-agnostic database abstraction for MontRS |
| `montrs-physics` | 2 | Deterministic simulation — rigid bodies, contacts, fracture, cloth, hair, MPM, soft bodies, particles, sand, trees - Apache-2.0 / MIT |
| `montrs-scene` | 2 | Scene graph, cameras, lights, materials, and asset formats (glTF/GLB, quantized meshes) - Apache-2.0 / MIT |
| `montrs-plugin` | 2 | MontRS plugin system — asdf-compatible tool plugins |
| `montrs-print` | 2 | 3D-print preparation and mesh export (STL/OBJ, analysis) built on montrs-modeling — Apache-2.0 / MIT |
| `montrs-registry` | 2 | MontRS tool registry — tool metadata for version management |
| `montrs-runner` | 2 | MontRS task runner |
| `montrs-scm` | 2 | Minimal, deterministic git change detection for MontRS |
| `montrs-services` | 2 | MontRS service supervisor — daemon management with DX |
| `montrs-shell` | 2 | MontRS shell integration — activation, shims, completions |
| `montrs-showcase` | 2 | 3D modeling demos built with MontRS and a static site data generator - Apache-2.0 / MIT |
| `montrs-sigstore` | 2 | Signature verification for MontRS — cosign, SLSA, GitHub attestations |
| `montrs-state` | 2 | Deterministic stores and typed state machines for MontRS applications |
| `montrs-table-core` | 2 | Headless, serializable table state and row models for MontRS |
| `montrs-test` | 2 | Deterministic in-process test fabric, fixtures, and E2E drivers |
| `montrs-test-macros` | 2 | Procedural macros for the MontRS deterministic test fabric |
| `montrs-tool` | 2 | MontRS tool version manager |
| `montrs-ui` | 2 | UI component library for MontRS — Tailwind CSS macros, theming, and component system |
| `montrs-wasm` | 2 | WASM bindings for montrs-modeling / montrs-print — Apache-2.0 / MIT |
| `montrs` | 3 | The main entry point for the MontRS framework. |
| `montrs-3d` | 3 | Pure-Rust 3D renderer: deterministic CPU reference path tracer, PBR materials, à-trous denoiser, light baking, optional wgpu/Vulkan GPU backend, 13 retina-style and 12 simulation-backed demos - Apache-2.0 / MIT |
| `montrs-cli` | 3 | MontRS command-line orchestrator for scaffolding, build, serve, and agent tasks |
| `montrs-desktop` | 3 | Desktop shell for MontRS — webview (wry) or native (winit + wgpu) |
| `montrs-film` | 3 | Deterministic film layer — timeline, non-linear editing, grade, QA, audio, character rigs - Apache-2.0 / MIT |
| `montrs-mobile` | 3 | Mobile shell for MontRS — Android and iOS |
| `montrs-proxy` | 3 | MontRS reverse proxy — local development proxy with TLS |
| `montrs-renderer` | 3 | Cross-platform rendering engine for MontRS — wgpu GPU backend + tiny-skia CPU fallback |
| `montrs-web` | 3 | Web platform adapter for MontRS — PlatformAdapter for browser/WASM targets |