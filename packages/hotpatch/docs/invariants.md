# Hotpatch Package Invariants

## 1. Responsibility
`montrs-hotpatch` is the whole dev hot-patch stack: the application-facing
`serve!` cutover and client bootstrap, the stable C ABI (`abi`), the
capture/link/patch tooling and dev hub (`tooling`), `view!` patch generation
(`reload`, feature-gated), and the generic dylib-hosting shell (`shell`,
feature-gated, shipped as the `montrs-dev-shell` binary).

## 2. Invariants
- **Zero app-facing hot-patch code**: apps serve through `serve!`; they must not
  reference `subsecond` or the client directly.
- **No-op outside the dev server**: in release builds the cutover runs the
  closure unchanged, and the client starts only when the dev server exposes a
  socket (`MONTRS_HOTPATCH_ADDR`). The macro is safe to keep in shipped code.
- **Tip-crate expansion**: the macro must expand `subsecond::call` in the
  *calling* crate so the cutover's monomorphized code lands in the tip crate's
  objects — otherwise the patch cannot contain it and the redirect never hits.
- **Dependency boundary**: the only workspace dependency is `montrs-core`.
- **Light app libraries**: `abi` has no dependencies of its own, and the
  `reload`/`shell` modules are behind non-default features, so an app `cdylib`
  never pulls the parser stack or the HTTP server.
- **C types only**: everything crossing the `abi` boundary is `#[repr(C)]` and
  FFI-safe; any layout or semantic change bumps `ABI_VERSION` and the shell
  refuses a mismatch.
- **Externally tagged protocol**: `DevserverMsg`/`ClientMsg` serialize with
  external tagging so a populated `subsecond_types::AddressMap` round-trips and
  Leptos's devtools client accepts the payload. Never re-introduce internal
  tagging.
- **Direct symbol addresses**: the fat link and the patch link must disable
  incremental linking (`/INCREMENTAL:NO`); an ILT thunk for `main` breaks the
  rebase that `subsecond::apply_patch` performs.
- **Listener never restarts**: reloading swaps the loaded app; the shell's HTTP
  listener and in-flight connections are never dropped, and old libraries are
  leaked rather than unloaded (Windows cannot safely unload a loaded DLL).
- **Best-effort capture**: a wrapper or capture failure must never break a
  user's build.

## 3. Boundary Definitions
- **In-Scope**: `serve!`, the cutover helper, the client bootstrap, the opt-in
  probe, the C ABI, capture/link/patch tooling, the dev hub, `view!` patch
  generation, the dev shell.
- **Out-of-Scope**: build orchestration, file watching, app-facing rendering
  APIs (those live in `montrs-core`).

## 4. Agent Guidelines
- Keep the `serve!` macro body minimal; anything hidden behind a helper function
  lands in this crate and is not patchable.
- `install_client_from_env` is idempotent and best-effort.
- `build_patch` is the single entrypoint for producing a patch; the shims are the
  only place tip objects can be captured (rustc deletes them after linking).
- Keep wire types in `tooling/mod.rs`/`tooling/server.rs`; keep linker argument
  assembly pure and unit-tested.
- `export_app!` expands in the app crate and references `montrs-core` at the
  call site; do not make `abi` depend on it.
