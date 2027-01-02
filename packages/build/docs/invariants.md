# Build Package Invariants

## 1. Responsibility
`montrs-build` is the MontRS build system. It owns the `BuildPipeline` trait
and configuration (`core`), the debounced file watcher and live-reload socket
(`watch`), the static dev server and "compiling…" fallback page (`serve`), and
the concrete `Pipeline` struct that implements `core::BuildPipeline`.

## 2. Invariants
- **Module boundaries**: `core` holds only configuration types and the trait —
  no cargo invocation, no HTTP, no file watching. `watch` and `serve` depend on
  `core`'s trait, never on the concrete `Pipeline`.
- **Concrete Pipeline**: the `Pipeline` struct lives at the crate root, not in
  `core`.
- **Root re-exports**: everything `core`, `watch`, and `serve` export is
  re-exported at the crate root, so consumers never need to name a module.
- **CI Order**: tasks must follow the CI order: fmt → clippy → test → build.

## 3. Boundary Definitions
- **In-Scope**: build orchestration, cargo invocation, tailwind processing,
  asset copying, file watching, dev-server HTTP serving.
- **Out-of-Scope**: SSR rendering, wasm-bindgen invocation details owned by the
  app, application-facing APIs.

## 4. Agent Guidelines
- Use `Pipeline::from_root()` to construct the pipeline.
- Always call `build_all()` for a full build.
- Add a new build stage as a `BuildStep` variant plus a `BuildPipeline` method;
  keep the implementation in `pipeline.rs`.
