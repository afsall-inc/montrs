# Agent Guide: montrs-hotpatch

## Core Concepts
The whole dev hot-patch stack in one crate.

### Modules
- `abi` — the stable C ABI (`MontrsAppVtable`, `MontrsRequest`,
  `MontrsResponse`, `MontrsBytes`, `ABI_VERSION`, `ENTRY_SYMBOL`), the
  `export_app!` macro, and the `state` registry for stores that survive a
  reload. Dependency-free.
- `tooling` — the wire protocol (`DevserverMsg` / `ClientMsg`), rustc/link
  capture, fat/patch linking, jump tables, symbol indexing, the dev hub
  (`server::HotPatchServer`), and the native client (`client::connect`).
- `reload` (feature `reload`) — `ViewPatcher`: `view!` diffing and markup
  patches, plus the conservative view-only classifier.
- `shell` (feature `shell`) — `serve(addr, dylib)`: the generic HTTP shell that
  hosts a hot-swappable app dylib; the `montrs-dev-shell` binary.
- Crate root — the app-facing `serve!` macro, `cutover`, `cutover_key`, and
  `install_client_from_env`.

### Features
`reload` and `shell` are dev-server-only and off by default so an app `cdylib`
stays light. The CLI enables both.

## Agent Usage
- Apps: `montrs_hotpatch::serve!(router, || view! { <Shell /> })` and, for dylib
  mode, `montrs_hotpatch::export_app!(spec, || view! { <Shell /> })`.
- Dev server: `montrs_hotpatch::tooling::server::HotPatchServer::start(port)`,
  `montrs_hotpatch::tooling::build_wasm_patch(&request)`,
  `montrs_hotpatch::reload::ViewPatcher::new(roots, workspace_root)`.

## Important Rules
- The `serve!` macro must expand `subsecond::call` in the *calling* crate.
- Never make `abi` depend on anything; the shell refuses an `ABI_VERSION`
  mismatch.

## Local Invariants
Read `docs/invariants.md` before modifying.
