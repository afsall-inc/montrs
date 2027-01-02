# Build Package — Agent Guide

## Overview
`montrs-build` is the whole MontRS build system in one crate: the pipeline
trait and config (`core`), the file watcher (`watch`), the dev server
(`serve`), and the concrete `Pipeline` at the crate root.

## Key Concepts
- **Pipeline**: the concrete build pipeline that implements `BuildPipeline`.
- **Pipeline::from_root()**: creates a pipeline from a project root directory.
- **build_all()**: runs all build steps in order.
- **WatchOptions / watch_paths_with()**: debounced watching with the built-in
  ignore list (`target`, `.git`, `node_modules`, `.agent`, …).
- **ServeConfig / serve_static() / serve_fallback_with_shutdown()**: static dev
  serving and the fallback page shown while the first build is running.

## Agent Usage
- Use `montrs_build::Pipeline` to build a MontRS project.
- Use `montrs_build::run_cargo()` to run cargo commands.
- Use `montrs_build::run_tailwind()` to process Tailwind CSS.
- Use `montrs_build::reload::LiveReload` for the browser reload socket.

## Local Invariants
Read `docs/invariants.md` before modifying.
