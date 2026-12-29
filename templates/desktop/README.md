# MontRS Desktop Template

Native desktop app using `montrs-desktop` (wry webview).

```bash
montrs build            # client bundle + native shell
montrs run              # opens a window on the built site
```

The shell serves `target/site` on an ephemeral loopback port so absolute asset
paths (`/pkg/front_bg.wasm`) work inside the webview. With no build present it
opens the dev server instead (`MONTRS_DESKTOP_URL`, default
`http://127.0.0.1:3000`).

| Variable | Default | Purpose |
| :--- | :--- | :--- |
| `MONTRS_SITE_ROOT` | `target/site` | Built site to serve |
| `MONTRS_DESKTOP_URL` | `http://127.0.0.1:3000` | Fallback dev-server URL |
