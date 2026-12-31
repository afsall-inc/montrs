# MontRS Hotpatch

The dev hot-patch stack: the app-facing `serve!` cutover, the stable C ABI the
dev shell loads, the capture/link/patch tooling, `view!` patch generation, and
the generic dylib-hosting shell.

Apps need no hot-patch code of their own. Serve through the `serve!` macro; it
installs the native patch client and wraps the root render in a `subsecond`
cutover. A no-op in release builds, and active only when `montrs serve` exposes
a hot-patch socket.

```rust
montrs_hotpatch::serve!(
    spec.router,
    || view! { <Shell /> }
)
.unwrap();
```

For dylib mode (`[serve] hotpatch = true`), export the C entry from the app
library:

```rust
#[cfg(not(target_arch = "wasm32"))]
montrs_hotpatch::export_app!(
    build_spec(),
    || view! { <Shell /> }
);
```

| Module | Feature | What it is |
|---|---|---|
| `abi` | — | Stable C ABI, `export_app!`, reload-safe `state` registry |
| `tooling` | — | Capture, fat/patch linking, jump tables, dev hub, native client |
| `reload` | `reload` | `view!` diffing and markup patches |
| `shell` | `shell` | Generic HTTP shell; builds the `montrs-dev-shell` binary |

Enable it with `[serve] hotpatch = true` in `montrs.toml`. See
[docs/tooling/hot-reload.md](../../docs/tooling/hot-reload.md).
