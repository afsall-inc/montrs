بِسْمِ اللَّهِ الرَّحْمَنِ الرَّحِيم

<p align="center">
  <img src="assets/logo.png" alt="MontRS logo" width="220" />
</p>

<h1 align="center">MontRS: The Most Comprehensive Full-Stack Framework</h1>

MontRS is a Rust-native, trait-driven framework for building cross-platform applications. It provides a unified, deterministic environment for web, desktop, and mobile, powered by the performance of Leptos and the type safety of Rust. **MontRS is The Leptos Framework**


## Philosophy

MontRS exists because building complex applications requires more than just a UI library. It requires a **predictable architecture**.
- **Determinism**: The same input should always produce the same output, whether in production or testing.
- **Trait-Driven Boundaries**: Features are encapsulated in Plates with explicit interfaces.
- **Agent-first**: Built-in metadata and structured snapshots make MontRS applications natively understandable by agents.

---

## Live Development Loop

MontRS ships a fast dev loop with three levels of live updates:

- **CSS & assets** — instant, no recompile.
- **`view!` hot reload** — markup edits patch the live DOM in place; structure,
  text, and styling update without a rebuild.
- **Rust hot-patching** *(experimental)* — edit real Rust logic and see it in the
  running app **without a restart**: the server keeps running (same PID,
  in-flight state preserved) while a thin-linked patch is applied through a jump
  table at a render cutover.

Rust hot-patching is opt-in:

```toml
[serve]
hotpatch = true
```

Applications need no hot-patch code — they serve through one macro:

```rust
montrs_hotpatch::serve!(spec.router, || view! { <Shell /> });
```

See the [Hot Reload & Hot Patching guide](docs/tooling/hot-reload.md) for the
internals and the current limits (tip crate only).

---

## The Golden Path

The "Golden Path" is the recommended workflow for building robust MontRS applications:

1.  **Scaffold**: Start with `montrs new <app-name>` to get a pre-configured workspace.
2.  **Define**: Use `#[derive(Validator)]` to define your data models and validation rules.
3.  **Implement**: Build features as `Plate`s. Define unified `Route`s that bundle your Loader, Action, and View.
4.  **Verify**: Use the `TestRuntime` for in-process, deterministic testing of your entire application spec.
5.  **Ship**: Deploy to your target (Web, Server, or Desktop) using `montrs build`.

---

## How to Think in MontRS

- **Everything is a Trait**: If you want to change behavior (ORM, Auth, Rendering), you implement a trait.
- **Unified Routes**: A single struct defines the path, parameters, data fetching, and visual representation for a URL.
- **The AppSpec is Truth**: Your entire application is defined by a serializable `AppSpec`, making it portable and inspectable.
- **No Magic**: We prefer explicit registration over reflection or global state.

---

## Minimal Example

```rust
use montrs::prelude::*;

#[derive(Validator, Serialize, Deserialize)]
struct Greeting {
    #[validator(min_len = 3)]
    name: String,
}

struct HelloPlate;

impl Plate<AppConfig> for HelloPlate {
    fn register_routes(&self, router: &mut Router<AppConfig>) {
        router.register(HelloRoute);
    }
}

struct HelloRoute;

impl Route<AppConfig> for HelloRoute {
    type Params = EmptyParams;
    type Loader = HelloLoader;
    type Action = EmptyAction;
    type View = HelloView;

    fn path() -> &'static str { "/hello" }
    fn loader(&self) -> Self::Loader { HelloLoader }
    fn action(&self) -> Self::Action { EmptyAction }
    fn view(&self) -> Self::View { HelloView }
}
```

---

## Installing from Source (Local Development)

Since MontRS is not yet published on [crates.io](https://crates.io), you'll need to build and install from source for local development.

### Prerequisites

- **Rust toolchain**: Install via [rustup](https://rustup.rs/). MontRS pins a specific nightly version in `rust-toolchain.toml` — it will be installed automatically on first build.
- **WASM target**: Required for web builds.
  ```bash
  rustup target add wasm32-unknown-unknown
  ```

### 1. Clone the Repository

```bash
git clone https://github.com/afsall-inc/montrs.git
cd montrs
```

### 2. Build the CLI

```bash
cargo build --package montrs-cli
```

The binary will be at `target/debug/montrs` (or `target/debug/montrs.exe` on Windows).

### 3. Install the CLI (Optional)

To make `montrs` available globally:

```bash
cargo install --path packages/cli
```

Alternatively, use `cargo run` from the project root:

```bash
cargo run --package montrs-cli -- <subcommand>
```

### 4. Verify

```bash
cargo run --package montrs-cli -- --help
```

### Development Workflow

Use the `montrs` CLI for common development tasks:

```bash
montrs fmt          # format all Rust and view! code
montrs test         # run all tests
montrs bench        # run performance benchmarks
montrs serve        # start the dev server with hot-reload
#   Rust hot-patching is opt-in: `[serve] hotpatch = true` in montrs.toml
montrs build        # build for production
montrs watch        # watch for changes and rebuild automatically
montrs agent check  # run agent-level diagnostics
montrs agent doctor # full health check
```

For linting, use `cargo clippy` directly:

```bash
cargo clippy --workspace -- -D warnings
```

> **Note for Framework Contributors**: If you're working on MontRS itself, run `montrs agent doctor` after building to verify the environment is healthy.

---

## Documentation for Every Audience

### 1. Application Developers
*People building apps **with** MontRS.*
- [First 30 Minutes](docs/getting-started/first-30-minutes.md): **Start here!** Your first onboarding experience.
- [Introduction](docs/getting-started/introduction.md): Your first 10 minutes.
- [The Golden Path](docs/getting-started/golden-path.md): How to build the right way.
- [Common Mistakes](docs/guides/common-mistakes.md): Avoid frequent pitfalls and architectural anti-patterns.
- [Desktop](docs/platforms/desktop.md) & [Mobile](docs/platforms/mobile.md): Native shells around the same client bundle.
- [Deployment](docs/community/deployment.md): Targets, the deploy manifest, and container images.

### 2. Framework Contributors
*People working **on** MontRS itself.*
- [Architecture Overview](docs/architecture/overview.md): How the engine works.
- [Package Boundaries](docs/architecture/packages.md): Responsibility of each crate.
- [Invariants & Philosophy](docs/architecture/philosophy.md): The rules we don't break.

### 3. Agents
*Machine-readable context for models.*
- [Agent-first design](docs/agent/agent-first.md): Principles of machine-readability.
- [Agent Usage Guide](packages/agent/README.md): How to use `agent.json` and `tools.json`.
- [Spec Snapshot](docs/agent/spec.md): Understanding the machine-readable project state.
- [Skills System](docs/agent/skills.md): Composable, reusable agent capabilities with multi-step workflows.
- [PRDoc](docs/contributor/prdoc.md): Structured PR documentation for agent review.
- **Metadata Markers**: Look for `@agent-tool`, `@agent-skill`, and `AgentError` implementations in the source.

---

## Project Structure

53 workspace packages. Each links to its README.

| Package | Purpose |
| :--- | :--- |
| [agent](packages/agent/README.md) | Sidecar: snapshots, error tracking, tool curation, PRDoc. |
| [agentignore](packages/agentignore/README.md) | `.agentignore` patterns with IDE-specific export. |
| [app-abi](packages/app-abi/README.md) | Stable C ABI + `export_app!` for the hot-swappable app dylib. |
| [auth](packages/auth/README.md) | Authentication (email/password, OAuth, 2FA, sessions, RBAC). |
| [bench](packages/bench/README.md) | Statistical benchmarking. |
| [build](packages/build/README.md) | Build pipeline facade (re-exports build-core, build-watch, build-serve). |
| [build-core](packages/build-core/README.md) | `BuildPipeline` trait and `BuildConfig`. |
| [build-serve](packages/build-serve/README.md) | Dev server (axum static file serving). |
| [build-watch](packages/build-watch/README.md) | File watcher with debounced rebuild (notify). |
| [cli](packages/cli/README.md) | Binary entrypoint (`montrs`), delegates to core and agent. |
| [command](packages/command/README.md) | Typed command registry with deterministic prefix search. |
| [content](packages/content/README.md) | Typed Markdown collections with deterministic ordering. |
| [core](packages/core/README.md) | Foundational traits (Plate, Route, AppSpec, AgentError). |
| [deps](packages/deps/README.md) | Dependency freshness checking. |
| [desktop](packages/desktop/README.md) | Desktop shell (wry webview or winit + wgpu). |
| [dev-hotpatch](packages/dev-hotpatch/README.md) | Rust hot-patching tooling (capture, link, jump tables). |
| [dev-shell](packages/dev-shell/README.md) | Generic dev shell hosting a hot-swappable app dylib. |
| [env](packages/env/README.md) | Environment parsing, `.env` loading, Tera templates. |
| [fmt](packages/fmt/README.md) | Formatter for Rust and `view!` macros. |
| [haptics](packages/haptics/README.md) | Cross-platform haptic feedback. |
| [hot-reload](packages/hot-reload/README.md) | `view!` hot reload: macro diffing to markup patches. |
| [hotkeys-core](packages/hotkeys-core/README.md) | Platform-independent shortcut parsing and matching. |
| [hotkeys-web](packages/hotkeys-web/README.md) | Browser/WASM hotkey adapter for Leptos. |
| [hotpatch](packages/hotpatch/README.md) | App-facing hot-patch facade (`serve!`). |
| [i18n](packages/i18n/README.md) | Internationalization with macros, plurals, and scoping. |
| [icons](packages/icons/README.md) | 1600+ Lucide icons plus eight extra collections. |
| [image-core](packages/image-core/README.md) | Validated, serializable image request specs. |
| [image-optimizer](packages/image-optimizer/README.md) | Bounded server-side image optimization policy. |
| [lockfile](packages/lockfile/README.md) | Deterministic tool version locking. |
| [log](packages/log/README.md) | Structured log store with retention and streaming. |
| [metadata](packages/metadata/README.md) | `montrs.toml` single source of truth. |
| [mobile](packages/mobile/README.md) | Mobile platform adapter (Android/iOS shells). |
| [montrs](packages/montrs/README.md) | Facade crate re-exporting the framework. |
| [montrs-3d](packages/montrs-3d/README.md) | Standalone wgpu 30 renderer for 3D scenes. |
| [montrs-fluid](packages/montrs-fluid/README.md) | Particle dynamics and fluid simulation primitives. |
| [motion](packages/motion/README.md) | Springs, tweens, keyframes, gestures, SVG/CSS animation. |
| [orm](packages/orm/README.md) | SQL-first, backend-agnostic database abstraction. |
| [platform](packages/platform/README.md) | `Target` enum and `PlatformAdapter` trait. |
| [plugin](packages/plugin/README.md) | Tool plugin system (asdf/vfox-compatible). |
| [proxy](packages/proxy/README.md) | Reverse proxy routing `<slug>.localhost` to ports. |
| [registry](packages/registry/README.md) | Tool registry (baked + floating). |
| [renderer](packages/renderer/README.md) | Renderer trait and geometry (wgpu / tiny-skia backends). |
| [runner](packages/runner/README.md) | Custom task runner configuration. |
| [runtime](packages/runtime/README.md) | Native Rust runtime (ops, permissions, memory). |
| [services](packages/services/README.md) | Service supervisor: daemons, ready checks, retries, cron. |
| [shell](packages/shell/README.md) | Shell integration (bash/zsh/fish/pwsh) and shims. |
| [sigstore](packages/sigstore/README.md) | GitHub attestation, cosign, SLSA verification. |
| [state](packages/state/README.md) | Stores, selectors, typed state machines, time travel. |
| [table-core](packages/table-core/README.md) | Headless table state and row models. |
| [test](packages/test/README.md) | Deterministic `TestRuntime`, fixtures, E2E orchestration. |
| [tool](packages/tool/README.md) | Tool version manager (six backends). |
| [ui](packages/ui/README.md) | shadcn-inspired components, themes, toaster. |
| [utils](packages/utils/README.md) | Generic pure functions. |
| [validator](packages/validator/README.md) | Proc-macro validation (`#[derive(Validator)]`). |
| [web](packages/web/README.md) | Web platform adapter (WASM browser bindings). |

---

## License

MontRS is dual-licensed under [Apache-2.0](LICENSE-APACHE) and [MIT](LICENSE-MIT).
