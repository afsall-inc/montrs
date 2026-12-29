# montrs-app-abi

Stable C ABI between the MontRS dev shell and a hot-swappable application
dylib.

`montrs serve` builds the app library as a `cdylib`; a generic shell
(`montrs-dev-shell`) loads it and calls through a vtable. On a change the
library is rebuilt and reloaded, so everything crossing this boundary is a
plain C type — no Rust or framework types — and the two sides can be rebuilt
independently.

## Contents

- `ABI_VERSION` — vtable layout version; the shell refuses a mismatch.
- `MontrsBytes` — `(ptr, len)` view over UTF-8 bytes owned by the dylib.
- `MontrsAppVtable` — function pointers the shell calls (init, view, render).
- `export_app!` — emits the `extern "C"` entry point an app dylib must expose.

## Stability

`ABI_VERSION` is bumped on any layout or semantic change. Bump it whenever you
touch a struct that crosses the boundary, and keep the shell and app built from
the same version.
