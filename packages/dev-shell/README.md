# montrs-dev-shell

Generic dev shell that hosts a hot-swappable application dylib.

The shell knows nothing about the app: it loads a `cdylib` built against
`montrs-app-abi`, reads the vtable, and calls it. `montrs serve` rebuilds the
library on change and asks the shell to swap it in place, so the process (and
its state) survives Rust edits.

## Behaviour

- `LoadedApp::load(path)` loads a dylib and reads its ABI entry point.
- Old libraries are intentionally never unloaded (Windows cannot safely unload
  code that may still be executing) and are kept alive for the shell's lifetime.
- An ABI version mismatch is rejected instead of calling through a stale vtable.

See `docs/tooling/hot-reload.md` for the end-to-end flow.
