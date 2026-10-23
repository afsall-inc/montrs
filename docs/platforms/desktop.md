# Desktop

MontRS ships desktop apps as a **native shell around the same client bundle**
the web build produces. `montrs-desktop` provides the webview (`wry`) and an
optional native window (`winit` + `wgpu` via `montrs-renderer`).

## Create

```bash
montrs new my-app --template desktop
```

The template is a single binary crate:

```rust
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let url = "http://127.0.0.1:3000"; // or serve target/site on loopback
    montrs_desktop::run_webview_at("MontRS", url)?;
    Ok(())
}
```

## Build

```bash
montrs build --target desktop
```

This runs the normal SSR/client build (`target/site`) and then builds the
project's own binary. The deploy manifest records it:

```json
"desktop": {
  "binary": "/abs/path/target/release/my-app",
  "profile": "release",
  "site_root": "/abs/path/target/site"
}
```

## Run

```bash
cargo run --release
```

The template serves `target/site` on an ephemeral loopback port and opens a
window on it, so absolute asset paths (`/pkg/front_bg.wasm`) resolve exactly as
they do on the web. Without a build it opens the dev server from `montrs serve`.

| Variable | Default | Purpose |
| :--- | :--- | :--- |
| `MONTRS_SITE_ROOT` | `target/site` | Built site to serve |
| `MONTRS_DESKTOP_URL` | `http://127.0.0.1:3000` | Fallback dev-server URL |

## API

| Item | Purpose |
| :--- | :--- |
| `run_webview(title, html)` | Window rendering an HTML string |
| `run_webview_at(title, url)` | Window loading a URL |
| `run_native(title)` | `winit` + `wgpu` window with no webview (`native` feature) |
| `DesktopAdapter` | `PlatformAdapter` implementation for `Target::Desktop` |

Both webview entrypoints create the window inside winit's `resumed` callback:
`wry` 0.43 has no event loop of its own, so the shell owns one.
