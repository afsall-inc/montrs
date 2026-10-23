# Operating Profiles: Development & Production

MontRS defines two explicit execution modes that control developer tools, asset
caching, compilation profiles, and error surfacing:

1. **Development (`development` or `dev`)**
2. **Production (`production` or `prod`)**

---

## 1. Feature Matrix

| Capability | Development | Production |
|------------|-------------|------------|
| In-browser Dev Console & Overlay | Enabled | **Completely disabled** |
| Hot-reload WebSocket (`/_dioxus`) | Active on reload port | **Disabled** |
| Static Asset Cache (`/pkg/*`, `/main.css`) | `no-store, no-cache` | `public, max-age=31536000, immutable` |
| HTML Document Cache | `no-store, no-cache` | `no-cache` |
| Gzip Asset Compression | Enabled | Enabled |
| WASM Profile | `hot` (optimized with debug assertions) | `release` (fully optimized, zero dev markers) |
| SSR Binary | `debug` profile | `release` profile |

---

## 2. Resolving the Mode

MontRS determines the mode using the following precedence:

1. **CLI Invocation**:
   - `montrs serve` always forces `development`.
   - `montrs build` defaults to `production`. Pass `--dev` to force a development build.
2. **Environment Variable**: `MONTRS_MODE` (e.g. `MONTRS_MODE=production`).
3. **Configuration**: `montrs.toml [deploy] mode`.
4. **Binary Inference**: Release builds infer `production`; debug builds infer `development`.

### Setting via `montrs.toml`

```toml
[deploy]
mode = "production"
target = "ssr"
```

### Setting via Environment

```bash
# In your shell or CI/CD runner:
export MONTRS_MODE=production
```

---

## 3. Production Guardrail

To prevent accidentally shipping developer overlays, live-reload hooks, or
un-optimized code to end users, `montrs build` checks the resolved mode.

If `[deploy] mode = "development"` or `MONTRS_MODE=development`, `montrs build`
will refuse to run unless the `--dev` flag is supplied:

```bash
$ montrs build
Error: refusing to build in development mode: [deploy] mode = "development" (or MONTRS_MODE=development).
Pass `--dev` to build deliberately, or set mode = "production".
```

---

## 4. Deployment Targets

Alongside `mode`, MontRS declares *what artifacts* to produce:

| Target | Artifact | Status |
|--------|----------|--------|
| `ssr` | SSR binary + `target/site` client bundle | **Implemented** |
| `static` | Pre-rendered static site | Planned |
| `desktop` | Native desktop app | Planned |
| `mobile` | Native mobile app | Planned |

### Target Grammar

`[deploy] target` and its overrides accept three spellings:

```toml
[deploy]
target = "ssr"                    # one target
target = ["ssr", "desktop"]       # a subset (build order: ssr → static → desktop → mobile)
target = "all"                    # every target
```

The `MONTRS_TARGET` environment variable and the `--target` CLI flag use the
same grammar, as a single string:

```bash
export MONTRS_TARGET="ssr,desktop"   # comma-separated list
montrs build --target all            # every target
```

### Target Precedence

1. **CLI Flag**: `montrs build --target <spec>`
2. **Environment Variable**: `MONTRS_TARGET=<spec>`
3. **Configuration**: `montrs.toml [deploy] target`

The resolved list is deduplicated and always built in a deterministic order
(`ssr`, `static`, `desktop`, `mobile`), so the same config yields the same
build sequence on any machine.

### Skip Behavior

`ssr`, `desktop` and `mobile` have build steps; `static` (prerendering) is
declared but not implemented. Targets that cannot be built on the current host
are **skipped** with a note rather than failing — most commonly via
`target = "all"`, or `mobile` without a target triple:

```bash
$ montrs build --target all
Building in production mode
Skipping target "static": static prerendering is not implemented yet (use "ssr" and serve the site root).
Skipping target "mobile": set MONTRS_MOBILE_TARGET to a Rust target triple (e.g. aarch64-linux-android) to build it.
```

A build that resolves to **no** buildable target still errors.

`montrs serve` always runs the SSR server. If the configured target list is
anything other than `["ssr"]`, it warns and ignores the rest.

### Deploy Manifest

Every successful `montrs build` writes `.montrs/deploy/manifest.json` — a
machine-readable record of what was built, for deployment tooling (Docker
scripts, CI, the proxy package) to consume instead of guessing artifact paths:

```json
{
  "schema": 1,
  "mode": "production",
  "built": ["ssr"],
  "skipped": ["static", "desktop", "mobile"],
  "ssr": {
    "binary": "/abs/path/target/release/website-ssr",
    "profile": "release",
    "site_root": "/abs/path/target/site",
    "pkg_dir": "/abs/path/target/site/pkg",
    "package": "website"
  }
}
```
