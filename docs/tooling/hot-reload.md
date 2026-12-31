# Hot Reload and Hot Patching

MontRS has a live development loop. This page explains what each part does, how
to turn it on, how it works internally, and what its limits are.

## Hot reload vs hot patch

- **Hot reload** updates what the app *renders* or *looks like* while it runs
  (CSS/assets and `view!` markup). It needs no Rust recompile.
- **Hot patch** replaces the app's *compiled Rust code* in the running process.
  The app keeps running — no restart, no lost connection.

| | Hot reload (CSS / `view!`) | Rust hot reload |
|---|---|---|
| Changes | markup, attributes, text, styles | function bodies, branches, constants, logic |
| Mechanism | diff source → patch the DOM / swap CSS | rebuild the app library → swap it into the running shell |
| Cargo rebuild | no | yes (incremental) |
| Reaches | the browser DOM, across all crates | the app + its workspace crates |
| State | preserved | process and registered in-memory state preserved (see below) |
| Latency | instant (ms) | ~seconds |
| Status | **on by default with `montrs serve`** | **opt-in** |

## Turning on Rust hot reload

`view!` and CSS hot reload are always active during `montrs serve`/`montrs watch`.
Nothing to configure.

Rust hot reload is opt-in. Enable it in `montrs.toml`:

```toml
[serve]
hotpatch = true
```

or per session with:

```bash
MONTRS_HOTPATCH=1 montrs serve
```

## How it works (dylib swap)

The app library is the hot-reload boundary:

1. **Build as a dylib.** With hot reload on, the app library is built as a
   `cdylib` that exports `montrs_app_entry` (created by
   `montrs_hotpatch::export_app!`) behind a stable `repr(C)` vtable. Only plain C
   types cross the boundary.
2. **Host it.** A generic shell (`montrs_hotpatch::shell`, binary `montrs-dev-shell`) owns the HTTP listener and
   renders each request by calling into the dylib.
3. **Swap on change.** On an edit the CLI rebuilds the library, copies it to a
   fresh filename, and points the shell's reload file at it. The shell loads the
   new library and swaps the vtable atomically — the listener, and the browser
   connection, never restart. Old libraries are leaked (Windows cannot safely
   unload a loaded DLL), bounded by reloads in a session.

This covers edits in the app crate and its **workspace library crates**
(`lib.rs`, `packages/*`), because the whole library is rebuilt and swapped.

## How to write the app

The normal entry (used when hot reload is off) is unchanged:

```rust
montrs_hotpatch::serve!(spec.router, || leptos::prelude::view! { <Shell /> });
```

For hot reload, add the dylib entry to the app **library**:

```rust
#[cfg(not(target_arch = "wasm32"))]
montrs_hotpatch::export_app!(
    build_spec(),
    || leptos::prelude::view! { <Shell /> }
);
```

`export_app!` automatically connects to `montrs_hotpatch::abi::state`, which carries
registered in-memory stores across dylib swaps without needing any dedicated glue file.

To preserve in-memory state across reloads, simply register any long-lived store
anywhere in your app using `montrs_hotpatch::abi::state::register(name, load, save)`:

```rust
use montrs_hotpatch::abi::state;

state::register(
    "hits",
    || HITS.load(Ordering::Relaxed).to_le_bytes().to_vec(),
    |bytes| { /* restore */ },
);
```

## Project setup (already done in templates)

- `[profile.hot]` in the root `Cargo.toml` — the client profile (`release` plus
  `debug-assertions`), so the WASM client and the SSR server emit matching
  hot-reload markers.
- `.cargo/config.toml` pinning `LEPTOS_WATCH` — `leptos` reads it at compile
  time and cargo does not track it, so it must be constant.
- `montrs-hotpatch` as a dependency — the ABI, `export_app!`, and the `state`
  registry.
- The `montrs-dev-shell` binary (`cargo build -p montrs-hotpatch --features shell --bin montrs-dev-shell`), on `PATH` or next to the CLI.

## State across reloads

Each swapped-in library gets fresh globals, so any state the app kept **in
memory** would reset on a reload. MontRS preserves it: before swapping, the
shell asks the outgoing library for its state via `montrs_hotpatch::abi::state::export()`,
and after loading the new one, hands it back via `montrs_hotpatch::abi::state::import()`.

The registry serializes all registered stores into one framed blob, so the glue
is the same for every app. Import is best-effort: an unknown name or a blob that
no longer matches the new code is ignored, so a schema change falls back to
fresh state instead of failing the reload. This keeps sessions and warm caches
alive across edits — a reload becomes a continuation rather than a reset.

State that lives outside the process (a real database, Redis, files) is
unaffected and needs no registration.

## Limitations

- **Browser (WASM) Rust hot reload is not finished.** Client-side changes are
  covered by `view!`/CSS hot reload; Rust hot reload applies to the native dev
  server. The wasm patch path (jump tables, PIC thin link) is in progress.
- **Debug builds only.** This is a development feature and is never part of a
  production build.
- **State transfer is opt-in.** State kept in memory survives a reload only if
  it is registered with `montrs_hotpatch::abi::state::register`; unregistered globals reset.

## Environment variables

| Variable | Purpose |
|---|---|
| `MONTRS_HOTPATCH` | Enable Rust hot reload (same as `[serve] hotpatch`) |
| `MONTRS_HOTPATCH_WORKSPACE` | Also patch edits in workspace dependency crates (experimental; see below) |
| `MONTRS_RUSTFLAGS_EXTRA` | Extra rustc flags appended to the pipeline's base `RUSTFLAGS` |
| `MONTRS_APP_DYLIB` | App library path; set on the shell by `serve` |
| `MONTRS_RELOAD_FILE` | File whose contents name the current app library; the shell reloads when it changes |
| `MONTRS_DEV_SHELL_PATH` | Override the `montrs-dev-shell` binary path |

### Workspace crates (experimental)

By default a patch only redirects calls that were compiled into the app crate
(the tip). Edits inside `packages/*` change a dependency, but if its functions
were inlined into the tip the running binary still calls the old code.

Set `MONTRS_HOTPATCH_WORKSPACE=1` to include the changed crates' freshly
compiled objects in the patch. `montrs serve` then also adds
`-Zcross-crate-inline-threshold=never` to `RUSTFLAGS` (nightly-only, already the
pinned toolchain) so cross-crate calls stay as real calls and can be patched.
Costs: slower builds and no cross-crate inlining while the flag is on. Generic
instantiations that are monomorphised into the tip can still be unreachable —
treat this as best-effort, not a guarantee.

## Crates

Everything lives in `montrs-hotpatch`:

- `montrs_hotpatch::abi` — the stable C ABI, `export_app!`, and the `state`
  registry. Dependency-free, so an app `cdylib` stays light.
- `montrs_hotpatch::tooling` — capture/link/patch tooling and the dev hub; the
  base for the wasm path.
- `montrs_hotpatch::reload` (feature `reload`) — `view!` diffing and markup
  patches.
- `montrs_hotpatch::shell` (feature `shell`) — the generic shell: listener,
  loader, swap. Ships as the `montrs-dev-shell` binary.
- `montrs_hotpatch::serve!` — the app-facing cutover.

## Roadmap

- **WASM (browser) Rust hot reload remains unsupported.** Capture, object
  selection, patch linking, and broadcast wiring exist, but end-to-end patch
  application is not verified. The dev shell now proxies `/_dioxus` upgrades
  directly to the hotpatch hub rather than through the request-rendering ABI.
  Transport tests do not establish browser state preservation.
- **PIC compilation is a confirmed blocker.** Linking the website's captured
  WASM objects with the current shared-module flags fails with
  `R_WASM_TABLE_INDEX_SLEB` and `R_WASM_MEMORY_ADDR_SLEB` relocation errors
  requesting recompilation with PIC. Linker flags alone are insufficient.
- **Host compatibility still needs validation.** Captured objects reference
  pre-bindgen imports, while the browser loads the transformed `front_bg.wasm`.
  Patch generation must retain the running browser's baseline table rather than
  using the newly rebuilt bundle, resolve imports against that host, and avoid
  the full-page reload notifications currently sent after a rebuild.

## Troubleshooting

- **Hydration panic (`failed_to_cast_element`).** The SSR and WASM builds emitted
  different hot-reload markers. Ensure `.cargo/config.toml` pins `LEPTOS_WATCH`
  and that `[profile.hot]` exists; after changing either, a one-time
  `cargo clean -p leptos` is needed because cargo does not track the env var.
- **`montrs-dev-shell not found`.** Build it with
  `cargo build -p montrs-hotpatch --features shell --bin montrs-dev-shell`, or
  set `MONTRS_DEV_SHELL_PATH`.
- **`app cdylib not found`.** The app library must call
  `montrs_hotpatch::export_app!`; the dylib is named after the package
  (`<package>.dll`).
- **An edit didn't show up.** Check the shell log for `reloaded app dylib …`.
  Changes to the SSR bin/shell restart the server; changes to the app library
  reload in place.
