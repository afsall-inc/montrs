# MontRS Mobile Template

Native mobile app using `montrs-mobile` (wry webview).

```bash
rustup target add aarch64-linux-android
export MONTRS_MOBILE_TARGET=aarch64-linux-android
montrs build --target mobile
```

`montrs build --target mobile` builds the client bundle, then cross-compiles
this crate for `MONTRS_MOBILE_TARGET`. Packaging (APK/IPA) still needs the
platform tooling: the Android NDK or Xcode.

At runtime the shell serves `target/site` on an ephemeral loopback port so
absolute asset paths (`/pkg/front_bg.wasm`) work inside the webview. With no
build present it opens the dev server instead (`MONTRS_MOBILE_URL`, default
`http://127.0.0.1:3000`).

| Variable | Default | Purpose |
| :--- | :--- | :--- |
| `MONTRS_MOBILE_TARGET` | unset | Rust target triple for cross-compilation |
| `MONTRS_SITE_ROOT` | `target/site` | Built site to serve |
| `MONTRS_MOBILE_URL` | `http://127.0.0.1:3000` | Fallback dev-server URL |
