// بِسْمِ اللَّهِ الرَّحْمَنِ الرَّحِيم
// This file is part of montrs.
// Copyright (C) 2026-Present Afsall Inc.
// SPDX-License-Identifier: Apache-2.0 OR MIT

use crate::{
    components::{CodePanel, PageHeader},
    highlight::{escape_html, highlight_pipe, highlight_rust},
};
use leptos::prelude::*;

const TOC: &[(&str, &str)] = &[
    ("overview", "Overview"),
    ("quickstart", "Quickstart"),
    ("config", "Project & config"),
    ("routes", "Plates & routes"),
    ("cli", "CLI"),
    ("testing", "Testing"),
    ("runtime", "Runtime"),
    ("agent", "AI kit & MCP"),
    ("modeling", "3D & CAD"),
    ("ui", "UI & experience"),
    ("packages", "Packages"),
    ("deploy", "Build & deploy"),
    ("contributing", "Contributing"),
];

const QUICKSTART_CMDS: &str =
    "# 1. create a project from a template
montrs new my-app --template default

# \
     2. install the tools the project needs
cd my-app
montrs i              # alias \
     for: montrs install

# 3. start the dev server (http://127.0.0.1:3000)
montrs serve

# 4. build for production
montrs build --release";

const PROJECT_TREE: &str = "my-app/
├── Cargo.toml
├── montrs.toml          # project, serve, deploy, tasks, tools
├── style/main.css       # Tailwind v4 entry
├── src/
│   ├── lib.rs           # AppConfig + build_spec()
│   ├── routes.rs        # view_route! + Plate
│   └── pages/
└── .agent/              # agent.json, tools.json, errorfiles/, rules/";

const MONTRS_TOML: &str = "[project]
name = \"my-app\"
version = \"0.1.0\"

[serve]
site-addr = \"127.0.0.1:3000\"
reload-port = 3001
site-root = \"target/site\"
output-name = \"front\"

[deploy]
mode = \"production\"
target = \"ssr\"

[tasks]
dev = \"montrs serve\"
build = \"montrs build\"
test = \"montrs test\"
fmt = \"montrs fmt\"";

const APPSPEC_SNIPPET: &str = "use montrs_core::{AppConfig, AppSpec, Target};

pub fn build_spec() -> AppSpec<MyConfig> {
    let mut spec = AppSpec::new(MyConfig, MyEnv)
        .with_target(Target::Web)
        .with_plate(WebsitePlate);
    WebsitePlate.register_routes(&mut spec.router);
    spec
}";

const ROUTER_SNIPPET: &str = "use montrs_core::{Plate, Router, view_route};

view_route! { HomeRoute, \"/\", HomeView }
view_route! { UserRoute, \"/users/:id\", UserView }

pub struct AppPlate;

impl<C: AppConfig + 'static> Plate<C> for AppPlate {
    fn name(&self) -> &'static str { \"app\" }

    fn register_routes(&self, router: &mut Router<C>) {
        router.register(HomeRoute);
        router.register(UserRoute);
    }
}

// In the app shell:
// <RouterOutlet::<MyConfig>() />";

const ROUTE_TRAIT_SNIPPET: &str = "pub trait Route<C: AppConfig>: Send + Sync \
                                   + 'static {
    type Params: RouteParams;
    type Loader: RouteLoader<Self::Params, C>;
    type Action: RouteAction<Self::Params, C>;
    type View: RouteView;

    fn path() -> &'static str;
    fn loader(&self) -> Self::Loader;
    fn action(&self) -> Self::Action;
    fn view(&self) -> Self::View;
}";

const TEST_SNIPPET: &str = "use montrs_test::unit::expect;

#[test]
fn totals_are_deterministic() {
    expect(1 + 1).to_equal(2);
    expect(vec![1, 2, 3]).to_contain(&2);
    expect(true).to_be_true();
    expect(1).not().to_equal(2);
}";

const RUNTIME_SNIPPET: &str = "use montrs_runtime::{MontrsRuntime, \
                               RuntimeOptions};

let mut rt = MontrsRuntime::new(RuntimeOptions::default())?;
rt.init()?;
println!(\"ops: {}, extensions: {}\", rt.op_count(), rt.extension_count());";

const PIPE_SNIPPET: &str = "bore = cyl(0.5, 1.0, 32)
bolt = cyl(0.25, 1.0, 24) | translate(1.4, 0.5, 0)
flange = box(4.0, 2.0, 0.4) | cut(bore) | cut(bolt)";

const CI_COMMANDS: &str = "cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
montrs test
montrs build --release";

#[component]
fn Section(
    id: &'static str,
    title: &'static str,
    children: Children,
) -> impl IntoView {
    view! {
        <section id=id class="scroll-mt-24 border-t border-border/60 py-10 first:border-t-0 first:pt-0">
            <h2 class="text-2xl font-bold tracking-tight">{title}</h2>
            <div class="mt-4 space-y-4 text-sm leading-7 text-muted-foreground">
                {children()}
            </div>
        </section>
    }
}

#[component]
fn CommandTable(
    rows: &'static [(&'static str, &'static str)],
) -> impl IntoView {
    view! {
        <div class="overflow-x-auto rounded-xl border border-border">
            <table class="w-full min-w-[520px] text-left text-sm">
                <tbody>
                    {rows
                        .iter()
                        .map(|(cmd, desc)| {
                            view! {
                                <tr class="border-b border-border/60 last:border-b-0">
                                    <td class="w-64 whitespace-nowrap px-4 py-2.5 align-top font-mono text-xs text-foreground">
                                        {*cmd}
                                    </td>
                                    <td class="px-4 py-2.5 align-top text-muted-foreground">
                                        {*desc}
                                    </td>
                                </tr>
                            }
                        })
                        .collect::<Vec<_>>()}
                </tbody>
            </table>
        </div>
    }
}

#[component]
pub fn Docs() -> impl IntoView {
    let cli_everyday: &[(&str, &str)] = &[
        (
            "montrs new <name> [--template <t>]",
            "Scaffold a new project from a template.",
        ),
        (
            "montrs install | montrs i",
            "Install the toolchain (Tailwind, wasm-bindgen, wasm32 target).",
        ),
        (
            "montrs serve",
            "Dev server with view!/CSS hot reload; Rust hot-patch is opt-in.",
        ),
        (
            "montrs build [--target ssr|static|desktop|mobile|all]",
            "Production build; defaults to [deploy] target.",
        ),
        (
            "montrs add <item>",
            "Add a UI component, icon, theme, or library dependency.",
        ),
        (
            "montrs generate plate|route",
            "Generate a Plate or a unified Route (params, loader, action, \
             view).",
        ),
        ("montrs fmt [--check]", "Format Rust and view! code."),
        (
            "montrs test",
            "Run unit, integration, and E2E tests with optional reports.",
        ),
        (
            "montrs clean [--all] [--dry-run]",
            "Remove workspace (and nested app/template) targets.",
        ),
        ("montrs run <task>", "Run a custom task from montrs.toml."),
    ];
    let cli_agent: &[(&str, &str)] = &[
        (
            "montrs agent check",
            "Validate structural correctness and project invariants.",
        ),
        (
            "montrs agent doctor",
            "Assess project health and agent readiness.",
        ),
        (
            "montrs agent snapshot",
            "Regenerate .agent/agent.json from the workspace.",
        ),
        (
            "montrs agent list-errors | diff | resolve",
            "Inspect and resolve tracked error files.",
        ),
        (
            "montrs agent skills list",
            "List composable workflows from skills/<name>/skill.toml.",
        ),
        ("montrs mcp serve", "Serve MCP tools for agent tool calls."),
        (
            "montrs bench",
            "Run benchmarks (iterations, warmup, JSON export, weight \
             generation).",
        ),
        ("montrs e2e", "Run Playwright end-to-end tests."),
        (
            "montrs spec",
            "Print the machine-readable project specification.",
        ),
    ];

    view! {
        <div class="page-container py-12">
            <PageHeader
                eyebrow="Documentation"
                title="MontRS Guide"
                lead="Everything you need to build, test, and ship a MontRS application — from the AppSpec mental model to the CLI, testing runtime, agent kit, and 3D geometry stack."
            />

            <div class="mb-8 flex flex-wrap gap-2 lg:hidden">
                {TOC
                    .iter()
                    .map(|(id, label)| {
                        view! {
                            <a
                                href=format!("#{id}")
                                class="rounded-full border border-border px-3 py-1 text-xs text-muted-foreground hover:bg-accent hover:text-foreground"
                            >
                                {*label}
                            </a>
                        }
                    })
                    .collect::<Vec<_>>()}
            </div>

            <div class="grid gap-10 lg:grid-cols-[210px_minmax(0,1fr)]">
                <aside class="hidden lg:block">
                    <nav class="sticky top-24 space-y-1 text-sm" aria-label="On this page">
                        <p class="mb-2 text-xs font-semibold uppercase tracking-wide text-foreground">
                            "On this page"
                        </p>
                        {TOC
                            .iter()
                            .map(|(id, label)| {
                                view! {
                                    <a
                                        href=format!("#{id}")
                                        class="block rounded-md px-2 py-1.5 text-muted-foreground transition-colors hover:bg-accent hover:text-foreground"
                                    >
                                        {*label}
                                    </a>
                                }
                            })
                            .collect::<Vec<_>>()}
                    </nav>
                </aside>

                <div class="min-w-0">
                    <Section id="overview" title="Overview">
                        <p>
                            "MontRS is a deterministic, full-stack framework for Rust. An application is described by one "
                            <span class="font-mono text-xs text-foreground">"AppSpec"</span>
                            ", composed from "
                            <span class="font-mono text-xs text-foreground">"Plates"</span>
                            " (feature modules), and rendered through a typed router that bundles URL parameters, data loading, mutations, and views into a single unit."
                        </p>
                        <p>
                            "The same project targets the web (SSR + WASM hydration), desktop, and mobile. Every CLI interaction also maintains a machine-readable snapshot in "
                            <span class="font-mono text-xs text-foreground">".agent/"</span>
                            " so coding agents can inspect routes, packages, invariants, and tracked errors without guessing."
                        </p>
                        <div class="grid gap-3 sm:grid-cols-2">
                            {[
                                ("Plate", "A feature module that declares routes, dependencies, and lifecycle hooks."),
                                ("Route", "Params + Loader + Action + View, registered on a router."),
                                ("AppSpec", "The serializable description of an app: config, target, plates, router."),
                                ("AgentError", "Stable error codes with suggested fixes for humans and agents."),
                            ]
                                .into_iter()
                                .map(|(title, desc)| {
                                    view! {
                                        <div class="rounded-xl border border-border/70 bg-card/60 p-4">
                                            <p class="font-mono text-xs font-semibold text-primary">
                                                {title}
                                            </p>
                                            <p class="mt-1.5 text-sm leading-6 text-muted-foreground">
                                                {desc}
                                            </p>
                                        </div>
                                    }
                                })
                                .collect::<Vec<_>>()}
                        </div>
                    </Section>

                    <Section id="quickstart" title="Quickstart">
                        <p>
                            "Requirements: the Rust toolchain pinned in "
                            <span class="font-mono text-xs text-foreground">"rust-toolchain.toml"</span>
                            " (nightly, edition 2024). No Node.js, npm, or package manager is required — Tailwind CSS and wasm-bindgen are managed by the CLI."
                        </p>
                        <CodePanel
                            title="terminal"
                            html=escape_html(QUICKSTART_CMDS)
                            copy=QUICKSTART_CMDS.to_string()
                        />
                        <p>
                            <span class="font-mono text-xs text-foreground">"montrs install"</span>
                            " also ensures the "
                            <span class="font-mono text-xs text-foreground">"wasm32-unknown-unknown"</span>
                            " target is present and writes resolved tool versions to "
                            <span class="font-mono text-xs text-foreground">"montrs.lock"</span>
                            ". The shorthand "
                            <span class="font-mono text-xs text-foreground">"montrs i"</span>
                            " is equivalent."
                        </p>
                        <CodePanel
                            title="project layout"
                            html=escape_html(PROJECT_TREE)
                            copy=PROJECT_TREE.to_string()
                        />
                    </Section>

                    <Section id="config" title="Project & config">
                        <p>
                            <span class="font-mono text-xs text-foreground">"montrs.toml"</span>
                            " is the single source of truth for project metadata, dev-server settings, deployment targets, tasks, and managed tools."
                        </p>
                        <CodePanel
                            title="montrs.toml"
                            html=escape_html(MONTRS_TOML)
                            copy=MONTRS_TOML.to_string()
                        />
                        <div class="grid gap-3 sm:grid-cols-2">
                            {[
                                ("[project]", "Name and version used in snapshots and generated output."),
                                ("[serve]", "Dev server address, reload port, site root, package, output name, and assets directory."),
                                ("[deploy]", "Default build mode and target (ssr, static, desktop, mobile)."),
                                ("[tasks]", "Named commands executed by `montrs run <task>`."),
                                ("[tools]", "Managed external tools and versions installed by `montrs install`."),
                                ("[env]", "Environment variables injected into builds and the dev server."),
                            ]
                                .into_iter()
                                .map(|(key, desc)| {
                                    view! {
                                        <div class="rounded-lg border border-border/70 p-4">
                                            <p class="font-mono text-xs text-foreground">{key}</p>
                                            <p class="mt-1.5 text-sm leading-6 text-muted-foreground">
                                                {desc}
                                            </p>
                                        </div>
                                    }
                                })
                                .collect::<Vec<_>>()}
                        </div>
                        <p>
                            "The CLI keeps the project agent-readable in "
                            <span class="font-mono text-xs text-foreground">".agent/"</span>
                            ":"
                        </p>
                        <CommandTable rows=&[
                            (".agent/agent.json", "Project snapshot: packages, routes, tools, invariants."),
                            (".agent/tools.json", "CLI commands exposed as agent-callable tools."),
                            (".agent/errorfiles/", "Versioned error captures with suggested fixes."),
                            (".agent/rules/", "Persona rules for app developers and framework contributors."),
                        ] />
                    </Section>

                    <Section id="routes" title="Plates & routes">
                        <p>
                            "Routes are registered by Plates. A "
                            <span class="font-mono text-xs text-foreground">"Plate"</span>
                            " is a feature module that owns a slice of the app; the router renders the active route through "
                            <span class="font-mono text-xs text-foreground">"RouterOutlet"</span>
                            "."
                        </p>
                        <CodePanel
                            title="routes.rs"
                            html=highlight_rust(ROUTER_SNIPPET)
                            copy=ROUTER_SNIPPET.to_string()
                        />
                        <p>
                            "The unified "
                            <span class="font-mono text-xs text-foreground">"Route"</span>
                            " trait links everything about a URL path in one type:"
                        </p>
                        <CodePanel
                            title="core::Route"
                            html=highlight_rust(ROUTE_TRAIT_SNIPPET)
                            copy=ROUTE_TRAIT_SNIPPET.to_string()
                        />
                        <div class="rounded-xl border border-border/70 bg-card/60 p-5">
                            <p class="text-xs font-semibold uppercase tracking-wide text-foreground">
                                "Request lifecycle"
                            </p>
                            <ol class="mt-3 space-y-2 text-sm text-muted-foreground">
                                <li>"1. Match — the Router resolves the URL to a route."</li>
                                <li>"2. Parse — RouteParams are extracted and validated."</li>
                                <li>"3. Execute — RouteLoader runs for GET; RouteAction runs for mutations."</li>
                                <li>"4. Render — RouteView paints the result with Leptos components."</li>
                            </ol>
                        </div>
                        <CodePanel
                            title="lib.rs"
                            html=highlight_rust(APPSPEC_SNIPPET)
                            copy=APPSPEC_SNIPPET.to_string()
                        />
                    </Section>

                    <Section id="cli" title="CLI">
                        <p>
                            "One binary wires the whole toolchain. Run "
                            <span class="font-mono text-xs text-foreground">"montrs --help"</span>
                            " or a subcommand with "
                            <span class="font-mono text-xs text-foreground">"--help"</span>
                            " for the full flag list."
                        </p>
                        <CommandTable rows=cli_everyday />
                        <p class="pt-2 text-xs font-semibold uppercase tracking-wide text-foreground">
                            "Agent & quality"
                        </p>
                        <CommandTable rows=cli_agent />
                        <p>
                            "Recommended CI order:"
                        </p>
                        <CodePanel
                            title="ci"
                            html=escape_html(CI_COMMANDS)
                            copy=CI_COMMANDS.to_string()
                        />
                    </Section>

                    <Section id="testing" title="Testing">
                        <p>
                            "MontRS tests are hermetic, deterministic, and isolated. The same runtime that renders your app drives loaders and actions in-process, so integration tests never need a live server."
                        </p>
                        <div class="grid gap-3 sm:grid-cols-3">
                            {[
                                ("Unit", "Fluent assertions, spies, mocks, and table-driven tests."),
                                ("Integration", "TestRuntime + fixtures drive the real request path in-process."),
                                ("End-to-end", "Playwright browser tests orchestrated by `montrs e2e`."),
                            ]
                                .into_iter()
                                .map(|(title, desc)| {
                                    view! {
                                        <div class="rounded-xl border border-border/70 bg-card/60 p-4">
                                            <p class="font-semibold text-foreground">{title}</p>
                                            <p class="mt-1.5 text-sm leading-6 text-muted-foreground">
                                                {desc}
                                            </p>
                                        </div>
                                    }
                                })
                                .collect::<Vec<_>>()}
                        </div>
                        <CodePanel
                            title="tests/totals.rs"
                            html=highlight_rust(TEST_SNIPPET)
                            copy=TEST_SNIPPET.to_string()
                        />
                        <CommandTable rows=&[
                            ("montrs test", "Run the test suite; supports --report junit --output <file>."),
                            ("montrs test-pkgs", "Run tests package-by-package (reliable on Windows and for proc-macro crates)."),
                            ("montrs e2e", "Run Playwright end-to-end tests."),
                            ("montrs bench", "Run benchmarks with warmup, iterations, and JSON output."),
                        ] />
                    </Section>

                    <Section id="runtime" title="Runtime">
                        <p>
                            "montrs-runtime is a general-purpose Rust runtime with typed ops, extensions, an async event loop, resource tables, and memory-efficient value representations."
                        </p>
                        <CodePanel
                            title="runtime.rs"
                            html=highlight_rust(RUNTIME_SNIPPET)
                            copy=RUNTIME_SNIPPET.to_string()
                        />
                        <CommandTable rows=&[
                            ("MontrsRuntime", "Main runtime: extensions, ops, event loop, and lifecycle (new, init, shutdown)."),
                            ("RuntimeOptions", "Runtime configuration such as task and memory limits."),
                            ("OpDecl / OpFn", "Typed operation declarations — sync or async, JSON input optional."),
                            ("Permissions", "Per-op capability gates for the runtime."),
                            ("EventLoop", "tokio-based async task management with task IDs."),
                            ("CodeCache / ModuleLoader", "Module graph, compiled code cache, and module loading."),
                            ("ResourceTable", "Typed handles addressed by ResourceId."),
                            ("WorkerPool", "Worker bootstrap options and pooled workers."),
                            ("Arena / TaggedValue / BitField / RomData", "Bump allocation and compact 64-bit value representations."),
                            ("montrs_ext", "Built-in ops: montrs.ping, montrs.resource_count, montrs.sleep_ms."),
                        ] />
                    </Section>

                    <Section id="agent" title="AI kit & MCP">
                        <p>
                            "The agent kit is a sidecar: it does not run LLM inference. It captures project structure, errors, invariants, and curated tools in "
                            <span class="font-mono text-xs text-foreground">".agent/"</span>
                            ", then exposes them through CLI commands and an MCP server."
                        </p>
                        <CodePanel
                            title="agent loop"
                            html=escape_html("montrs agent list-errors   # check tracked errors\nmontrs agent doctor        # project health check\nmontrs agent check         # validate invariants\nmontrs agent snapshot      # regenerate .agent/agent.json\nmontrs mcp serve           # expose MCP tools")
                            copy="montrs agent list-errors\nmontrs agent doctor\nmontrs agent check\nmontrs agent snapshot\nmontrs mcp serve".to_string()
                        />
                        <p class="text-xs font-semibold uppercase tracking-wide text-foreground">
                            "MCP tools"
                        </p>
                        <CommandTable rows=&[
                            ("get_project_snapshot", "Return the current project specification from .agent/agent.json."),
                            ("agent_list_errors", "List active and resolved tracked errors."),
                            ("agent_diff", "Show the diagnostic diff for a tracked error."),
                            ("agent_check", "Run structural and invariant validation."),
                            ("list_router_structure", "Inspect registered routes and plates."),
                        ] />
                        <p>
                            "Conventions: annotate agent-callable functions with "
                            <span class="font-mono text-xs text-foreground">"@agent-tool"</span>
                            ", multi-step capabilities with "
                            <span class="font-mono text-xs text-foreground">"@agent-skill"</span>
                            ", implement "
                            <span class="font-mono text-xs text-foreground">"description()"</span>
                            " on every trait, and return typed "
                            <span class="font-mono text-xs text-foreground">"AgentError"</span>
                            " values with stable codes and suggested fixes."
                        </p>
                    </Section>

                    <Section id="modeling" title="3D & CAD">
                        <p>
                            "MontRS ships a pure-Rust geometry stack alongside the framework: a polyhedral mesh kernel with booleans, a declarative pipe language, CAD helpers, print preparation, and WASM bindings."
                        </p>
                        <CommandTable rows=&[
                            ("montrs-modeling", "Mesh data model, primitives, booleans, selectors, extrude/bevel/solidify, export."),
                            ("montrs-lang", "Pipe language: primitives, cuts/unions, transforms, sections, asserts, conditionals."),
                            ("montrs-cad", "2D profiles, extrusion, DXF/SVG I/O, STEP AP214 faceted B-Rep, revolve."),
                            ("montrs-print", "Print analysis, DFM checks, STL/OBJ/GLB/3MF export."),
                            ("montrs-wasm", "wasm-bindgen bindings: eval_pipe, sessions, export, DFM, CAD bridges."),
                            ("montrs-showcase", "The demo models behind the 3D Demos page."),
                        ] />
                        <CodePanel
                            title="flange.pipe"
                            html=highlight_pipe(PIPE_SNIPPET)
                            copy=PIPE_SNIPPET.to_string()
                        />
                        <p>
                            "Export a mesh to STL, GLB, OBJ, 3MF, or STEP from Rust or WASM; see "
                            <a href="/demos" class="font-medium text-primary hover:underline">
                                "the live 3D demos"
                            </a>
                            " for complete scripts, stats, and previews."
                        </p>
                    </Section>

                    <Section id="ui" title="UI & experience">
                        <p>
                            "The experience layer is a set of independent crates you can adopt a la carte:"
                        </p>
                        <CommandTable rows=&[
                            ("montrs-ui", "shadcn-inspired components, theme system, and toaster."),
                            ("montrs-icons", "Lucide icon components (1600+ icons) with category features."),
                            ("montrs-motion", "Springs, tweens, keyframes, gestures, and SVG/CSS animation."),
                            ("montrs-haptics / montrs-hotkeys-*", "Cross-platform haptics and keyboard shortcut handling."),
                            ("montrs-i18n", "Internationalization with macros, plurals, and scoping."),
                            ("montrs-table-core", "Headless table state and row models with stable IDs."),
                            ("montrs-command", "Typed command registry with deterministic prefix search."),
                            ("montrs-image-*", "Validated image requests and bounded server-side optimization."),
                        ] />
                        <p>
                            "Use "
                            <span class="font-mono text-xs text-foreground">"montrs add <component>"</span>
                            " to copy UI components, icons, themes, or library dependencies into an app."
                        </p>
                    </Section>

                    <Section id="packages" title="Packages">
                        <p>
                            "The workspace contains 61 crates arranged in layers: core traits and build tooling, experience packages, full-stack integrations, runtime utilities, tooling, the modeling stack, and testing."
                        </p>
                        <a
                            href="/packages"
                            class="inline-flex items-center gap-1.5 text-sm font-medium text-primary hover:underline"
                        >
                            "Browse the full package catalog"
                            " →"
                        </a>
                    </Section>

                    <Section id="deploy" title="Build & deploy">
                        <p>
                            "Select a target with "
                            <span class="font-mono text-xs text-foreground">"--target"</span>
                            ", which overrides "
                            <span class="font-mono text-xs text-foreground">"MONTRS_TARGET"</span>
                            ", which overrides "
                            <span class="font-mono text-xs text-foreground">"[deploy] target"</span>
                            "."
                        </p>
                        <CommandTable rows=&[
                            ("ssr", "Server-rendered HTML with WASM hydration (default for web apps)."),
                            ("static", "Static output in target/site."),
                            ("desktop", "Native desktop shell (wry webview or winit + wgpu)."),
                            ("mobile", "Android and iOS shells."),
                            ("all", "Build every configured target in one pass."),
                        ] />
                        <p>
                            "Production builds shrink the client bundle with "
                            <span class="font-mono text-xs text-foreground">"wasm-opt -Oz"</span>
                            " when available (override with "
                            <span class="font-mono text-xs text-foreground">"MONTRS_WASM_OPT"</span>
                            ") and always print the final client size. Dev builds skip this step to keep hot reloads fast."
                        </p>
                    </Section>

                    <Section id="contributing" title="Contributing">
                        <p>
                            "This repository is the MontRS framework itself. Start with "
                            <span class="font-mono text-xs text-foreground">"AGENTS.md"</span>
                            " for architecture, invariants, and developer commands, and follow the CI order before opening a change: fmt, clippy with "
                            <span class="font-mono text-xs text-foreground">"-D warnings"</span>
                            ", tests, and release build."
                        </p>
                        <p>
                            "Keep package invariants in "
                            <span class="font-mono text-xs text-foreground">"docs/invariants.md"</span>
                            " up to date, refresh the agent snapshot with "
                            <span class="font-mono text-xs text-foreground">"montrs agent snapshot"</span>
                            ", and document user-facing changes with PRDoc."
                        </p>
                        <p>
                            "License: Apache-2.0 OR MIT. Source, issues, and discussions live at "
                            <a
                                href="https://github.com/afsall-inc/montrs"
                                target="_blank"
                                rel="noopener noreferrer"
                                class="font-medium text-primary hover:underline"
                            >
                                "github.com/afsall-inc/montrs"
                            </a>
                            "."
                        </p>
                    </Section>
                </div>
            </div>
        </div>
    }
}
