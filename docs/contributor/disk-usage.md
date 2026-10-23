# Disk Usage

MontRS is a large Rust workspace (53 packages) plus a Leptos SSR site, WASM
targets, and several independent template crates. Build artifacts dominate the
repository's on-disk footprint, and they are not all under the workspace
`target/`.

## Where the space goes

| Location | What it is | Typical size |
|---|---|---|
| `target/debug/` | Unoptimized native artifacts (clippy, `cargo check`, dev server) | 20-30 GB |
| `target/release/` | Optimized native artifacts | 5-10 GB |
| `target/wasm32-unknown-unknown/` | WASM client (`hot` + `release` profiles) | 2-4 GB |
| `target/template-check/` | Temporary target used when validating templates | 1-2 GB |
| `apps/*/target/` | Site output and per-app targets | <1 GB |
| `templates/*/target/` | Nested targets from checking templates in place | 0.5-1 GB each |
| `packages/*/codegen/target/` | Standalone codegen crates | ~0.1 GB each |

`cargo clean` only removes the target directory of the workspace it runs in.
Nested targets survive it, which is why a repository can still report tens of
gigabytes after a "clean".

## Reclaiming space

```bash
montrs clean --all --dry-run   # report every artifact directory and its size
montrs clean --all             # remove them all
```

Without `--all`, only the workspace target directory is removed.

## Keeping it small

- **Share one target directory.** When checking a template, point Cargo at the
  workspace target instead of letting it create a second full dependency graph:
  `CARGO_TARGET_DIR=target/template-check cargo check --manifest-path ...`.
  Delete `target/template-check` when you are done.
- **Line-tables-only debuginfo.** `[profile.dev] debug = 1` (already set) keeps
  dev artifacts linkable and much smaller than full DWARF.
- **No incremental cache.** `.cargo/config.toml` sets
  `[build] incremental = false`; incremental artifacts for 53 crates grow by
  tens of gigabytes and are the single largest source of churn.
- **One optimized crate.** `[profile.dev.package.website]` sets
  `opt-level = 2` and `debug = "line-tables-only"` because the website rlib
  exceeds the MSVC archive limit at `opt-level = 0`.
- **WASM size.** The site bundle is checked by the build pipeline (see
  `docs/tooling/profiles.md`). Icon collection blobs are the largest single
  contributor; they are fetched as assets when `collections-fetch` is enabled
  instead of being embedded in the WASM binary.
