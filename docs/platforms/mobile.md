# Mobile

Mobile apps reuse the web client bundle inside a native webview shell
(`montrs-mobile`). `montrs build --target mobile` cross-compiles the project for
a Rust target triple; packaging into an APK/IPA still needs the platform
toolchain (Android NDK or Xcode).

## Create

```bash
montrs new my-app --template mobile
```

## Build

```bash
rustup target add aarch64-linux-android
MONTRS_MOBILE_TARGET=aarch64-linux-android montrs build --target mobile
```

The build runs the normal client build and then:

```bash
cargo build --target aarch64-linux-android --release
```

Without `MONTRS_MOBILE_TARGET`, `mobile` is **skipped with a note** instead of
failing, so `--target all` still works on a machine without an SDK. The deploy
manifest records the triple:

```json
"mobile": { "triple": "aarch64-linux-android", "profile": "release" }
```

## Run

The template serves `target/site` on an ephemeral loopback port and opens a
webview on it, which keeps absolute asset paths working. Without a build it
opens the dev server.

| Variable | Default | Purpose |
| :--- | :--- | :--- |
| `MONTRS_MOBILE_TARGET` | unset | Rust target triple for cross-compilation |
| `MONTRS_SITE_ROOT` | `target/site` | Built site to serve |
| `MONTRS_MOBILE_URL` | `http://127.0.0.1:3000` | Fallback dev-server URL |

## API

| Item | Purpose |
| :--- | :--- |
| `run_webview(title, html)` | Webview rendering an HTML string |
| `run_webview_at(title, url)` | Webview loading a URL |
| `run_native(title)` | `winit` window with no webview (`native` feature) |
| `MobileAdapter` | `PlatformAdapter` implementation for mobile targets |

## Limits

- No APK/IPA packaging step: `cargo build --target <triple>` produces the
  binary; wrapping it in a platform project is still manual.
- `run_webview*` on a mobile target expects the platform's webview runtime to be
  present; on desktop hosts it uses the desktop webview (handy for UI checks).
