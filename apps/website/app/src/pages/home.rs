// بِسْمِ اللَّهِ الرَّحْمَنِ الرَّحِيم
// This file is part of montrs.
// Copyright (C) 2026-Present Afsall Inc.
// SPDX-License-Identifier: Apache-2.0 OR MIT

use crate::{
    components::{CodePanel, Glyph, Icon, NavLink},
    demos_data::{DEMOS, DemoData},
    highlight::{escape_html, highlight_rust},
};
use leptos::prelude::*;

const QUICKSTART: &str = "# install the MontRS CLI
cargo install --git https://github.com/afsall-inc/montrs \
                          --package montrs-cli

# create a project
montrs new my-app \
                          --template default
cd my-app
montrs i        # install \
                          tools (Tailwind, wasm-bindgen, wasm32)
montrs serve    \
                          # http://127.0.0.1:3000";

const APPSPEC_SNIPPET: &str = "pub fn build_spec() -> AppSpec<MyConfig> {
    let mut spec = AppSpec::new(MyConfig, MyEnv)
        .with_target(Target::Web)
        .with_plate(WebsitePlate);
    WebsitePlate.register_routes(&mut spec.router);
    spec
}";

const FEATURES: &[(Glyph, &str, &str)] = &[
    (
        Glyph::Cpu,
        "Deterministic by construction",
        "Hermetic runtimes, typed errors, and an in-process TestRuntime make \
         behavior repeatable across dev, CI, and agents.",
    ),
    (
        Glyph::Route,
        "Unified routes",
        "A route bundles params, loader, action, and view in one type. Plates \
         compose features and register themselves.",
    ),
    (
        Glyph::Bot,
        "Agent-readable projects",
        "Every CLI run maintains .agent/agent.json, tools, invariants, and \
         tracked errors. MCP tools expose the same context.",
    ),
    (
        Glyph::Layers,
        "One AppSpec, every target",
        "Web SSR + WASM hydration, native desktop, and mobile shells share \
         the same application description.",
    ),
    (
        Glyph::Cube,
        "3D modeling built in",
        "A pure-Rust geometry stack: polyhedral meshing, booleans, pipe \
         language, CAD import/export, and print preparation.",
    ),
    (
        Glyph::Wrench,
        "Zero-Node toolchain",
        "One montrs binary manages Tailwind, wasm-bindgen, the wasm32 target, \
         formatting, tasks, and benchmarks.",
    ),
];

const GROUPS: &[(&str, &[(&str, &str)])] = &[
    (
        "Core & build",
        &[
            ("montrs-core", "Plate, Route, AppSpec, AgentError"),
            ("montrs-build", "Build pipeline facade"),
            ("montrs-cli", "The montrs binary"),
            ("montrs-metadata", "montrs.toml as source of truth"),
            ("montrs-platform", "Target and PlatformAdapter"),
        ],
    ),
    (
        "Full-stack",
        &[
            ("montrs-orm", "SQL-first database abstraction"),
            ("montrs-auth", "Sessions, OAuth, 2FA, RBAC"),
            ("montrs-services", "Daemons, ready checks, retry, cron"),
            ("montrs-proxy", "Local reverse proxy"),
            ("montrs-renderer", "wgpu + tiny-skia renderer"),
        ],
    ),
    (
        "Experience",
        &[
            ("montrs-ui", "Components, themes, toaster"),
            ("montrs-icons", "Lucide icon components"),
            ("montrs-motion", "Springs, tweens, gestures"),
            ("montrs-i18n", "Translations, plurals, scoping"),
            ("montrs-table-core", "Headless tables with stable IDs"),
        ],
    ),
    (
        "Runtime & agent",
        &[
            ("montrs-runtime", "Ops, event loop, memory, permissions"),
            ("montrs-state", "Deterministic stores and machines"),
            ("montrs-agent", "Snapshots, errors, tools, PR docs"),
            ("montrs-test", "TestRuntime, fixtures, assertions"),
            ("montrs-showcase", "The 3D demos on this site"),
        ],
    ),
];

fn demo_card(demo: &'static DemoData) -> impl IntoView {
    view! {
        <a
            href="/demos"
            class="showcase-card group flex flex-col overflow-hidden"
        >
            <div class="flex aspect-[3/2] items-center justify-center border-b border-border/60 bg-[radial-gradient(circle_at_50%_25%,rgba(59,130,246,0.16),transparent_65%)] p-3">
                <img
                    src=demo.preview
                    alt=format!("{} preview", demo.title)
                    class="h-full w-full object-contain"
                    loading="lazy"
                    decoding="async"
                />
            </div>
            <div class="p-4">
                <div class="flex items-center justify-between gap-2">
                    <p class="font-semibold">{demo.title}</p>
                    <span class="rounded-full border border-border px-2 py-0.5 text-[10px] uppercase tracking-wide text-muted-foreground">
                        {demo.category}
                    </span>
                </div>
                <p class="mt-1 font-mono text-xs text-primary">{demo.id}</p>
                <p class="mt-2 text-xs text-muted-foreground">
                    {demo.vertices} " verts · " {demo.faces} " faces · "
                    {format!("{:.2}", demo.volume)} " volume"
                </p>
            </div>
        </a>
    }
}

#[component]
pub fn Home() -> impl IntoView {
    let previews: Vec<&'static DemoData> =
        ["flange_plate", "pipe_tee", "pedestal_bowl"]
            .iter()
            .filter_map(|id| DEMOS.iter().find(|d| d.id == *id))
            .collect();

    view! {
        <div>
            <section class="relative overflow-hidden">
                <div class="hero-glow" aria-hidden="true"></div>
                <div class="page-container relative grid items-center gap-12 py-16 lg:grid-cols-[1.05fr_0.95fr] lg:py-24">
                    <div>
                        <div class="pill">
                            <span class="h-1.5 w-1.5 rounded-full bg-primary" />
                            "v0.1.0 · Web · Desktop · Mobile"
                        </div>
                        <h1 class="mt-5 text-4xl font-bold leading-tight tracking-tight sm:text-5xl">
                            "The deterministic full-stack framework for "
                            <span class="text-gradient">"Rust"</span>
                            "."
                        </h1>
                        <p class="mt-5 max-w-xl text-base leading-7 text-muted-foreground">
                            "One AppSpec describes your app. Plates compose features. Routes bundle params, loaders, actions, and views. The same project ships to web, desktop, and mobile — with an agent-readable snapshot maintained on every CLI run."
                        </p>
                        <div class="mt-8 flex flex-wrap items-center gap-3">
                            <NavLink
                                href="/docs"
                                class="inline-flex items-center gap-2 rounded-md bg-primary px-5 py-2.5 text-sm font-semibold text-primary-foreground transition-colors hover:bg-primary/90"
                            >
                                "Read the docs"
                                <Icon icon=Glyph::ArrowRight class="h-4 w-4" />
                            </NavLink>
                            <NavLink
                                href="/demos"
                                class="inline-flex items-center gap-2 rounded-md border border-border px-5 py-2.5 text-sm font-semibold transition-colors hover:bg-accent"
                            >
                                "3D demos"
                            </NavLink>
                            <a
                                href="https://github.com/afsall-inc/montrs"
                                target="_blank"
                                rel="noopener noreferrer"
                                class="inline-flex items-center gap-2 px-2 py-2.5 text-sm font-medium text-muted-foreground transition-colors hover:text-foreground"
                            >
                                <Icon icon=Glyph::GitBranch class="h-4 w-4" />
                                "GitHub"
                            </a>
                        </div>
                        <p class="mt-6 text-xs text-muted-foreground">
                            "No Node.js · No package.json · One binary manages the toolchain"
                        </p>
                    </div>

                    <div class="min-w-0">
                        <CodePanel
                            title="quickstart"
                            html=escape_html(QUICKSTART)
                            copy=QUICKSTART.to_string()
                        />
                        <div class="mt-4 grid grid-cols-3 gap-3 text-center">
                            {[
                                ("61", "packages"),
                                ("3", "targets"),
                                ("1", "AppSpec"),
                            ]
                                .into_iter()
                                .map(|(value, label)| {
                                    view! {
                                        <div class="rounded-xl border border-border/70 bg-card/60 px-3 py-3">
                                            <p class="text-2xl font-bold tracking-tight text-foreground">
                                                {value}
                                            </p>
                                            <p class="mt-0.5 text-xs text-muted-foreground">
                                                {label}
                                            </p>
                                        </div>
                                    }
                                })
                                .collect::<Vec<_>>()}
                        </div>
                    </div>
                </div>
            </section>

            <section class="border-y border-border/60 bg-card/30">
                <div class="page-container py-14">
                    <div class="max-w-2xl">
                        <p class="text-xs font-semibold uppercase tracking-wide text-primary">
                            "Why MontRS"
                        </p>
                        <h2 class="mt-2 text-2xl font-bold tracking-tight">
                            "Framework ergonomics with systems-level control"
                        </h2>
                    </div>
                    <div class="mt-8 grid gap-4 sm:grid-cols-2 lg:grid-cols-3">
                        {FEATURES
                            .iter()
                            .map(|(icon, title, desc)| {
                                view! {
                                    <div class="showcase-card p-5">
                                        <Icon icon=*icon class="h-5 w-5 text-primary" />
                                        <h3 class="mt-3 font-semibold text-foreground">
                                            {*title}
                                        </h3>
                                        <p class="mt-2 text-sm leading-6 text-muted-foreground">
                                            {*desc}
                                        </p>
                                    </div>
                                }
                            })
                            .collect::<Vec<_>>()}
                    </div>
                </div>
            </section>

            <section class="page-container py-16">
                <div class="grid gap-10 lg:grid-cols-[1fr_1fr] lg:items-center">
                    <div>
                        <p class="text-xs font-semibold uppercase tracking-wide text-primary">
                            "One AppSpec, every target"
                        </p>
                        <h2 class="mt-2 text-2xl font-bold tracking-tight">
                            "Your application is data before it is UI"
                        </h2>
                        <p class="mt-3 text-sm leading-7 text-muted-foreground">
                            "An AppSpec wires the config, target, plates, and router together. Because it is a plain Rust value, you can build it, inspect it, serialize it, and run it in tests without booting a server."
                        </p>
                        <ul class="mt-5 space-y-3 text-sm text-muted-foreground">
                            {[
                                "Plates own routes and declare dependencies; register_routes keeps the wiring explicit.",
                                "Routes bundle URL params, loaders, actions, and views — no stringly-typed glue.",
                                "RouterOutlet renders the active route and keeps the address bar in sync.",
                                "The CLI exports the same structure to .agent/agent.json for agents and tooling.",
                            ]
                                .into_iter()
                                .map(|item| {
                                    view! {
                                        <li class="flex gap-2.5">
                                            <span class="mt-2 h-1.5 w-1.5 shrink-0 rounded-full bg-primary" />
                                            <span>{item}</span>
                                        </li>
                                    }
                                })
                                .collect::<Vec<_>>()}
                        </ul>
                        <a
                            href="/docs#routes"
                            class="mt-6 inline-flex items-center gap-1.5 text-sm font-medium text-primary hover:underline"
                        >
                            "Router & plate guide"
                            <Icon icon=Glyph::ArrowRight class="h-3.5 w-3.5" />
                        </a>
                    </div>
                    <CodePanel
                        title="lib.rs"
                        html=highlight_rust(APPSPEC_SNIPPET)
                        copy=APPSPEC_SNIPPET.to_string()
                    />
                </div>
            </section>

            <section class="border-y border-border/60 bg-card/30">
                <div class="page-container py-16">
                    <div class="flex flex-wrap items-end justify-between gap-4">
                        <div>
                            <p class="text-xs font-semibold uppercase tracking-wide text-primary">
                                "3D modeling"
                            </p>
                            <h2 class="mt-2 text-2xl font-bold tracking-tight">
                                "Geometry, CAD, and print prep in pure Rust"
                            </h2>
                            <p class="mt-2 max-w-2xl text-sm text-muted-foreground">
                                "Scripts in the MontRS pipe language build meshes with booleans, bevels, revolves, and sections — then analyse and export them as STL, GLB, OBJ, 3MF, or STEP."
                            </p>
                        </div>
                        <NavLink
                            href="/demos"
                            class="inline-flex items-center gap-1.5 rounded-md border border-border px-4 py-2 text-sm font-medium transition-colors hover:bg-accent"
                        >
                            "All 8 demos"
                            <Icon icon=Glyph::ArrowRight class="h-4 w-4" />
                        </NavLink>
                    </div>
                    <div class="mt-8 grid gap-5 md:grid-cols-3">
                        {previews.into_iter().map(demo_card).collect::<Vec<_>>()}
                    </div>
                </div>
            </section>

            <section class="page-container py-16">
                <div class="flex flex-wrap items-end justify-between gap-4">
                    <div>
                        <p class="text-xs font-semibold uppercase tracking-wide text-primary">
                            "Workspace"
                        </p>
                        <h2 class="mt-2 text-2xl font-bold tracking-tight">
                            "Everything in the box"
                        </h2>
                        <p class="mt-2 max-w-2xl text-sm text-muted-foreground">
                            "61 crates, each owning one concern. Enable what you need through the facade or depend on packages directly."
                        </p>
                    </div>
                    <NavLink
                        href="/packages"
                        class="inline-flex items-center gap-1.5 rounded-md border border-border px-4 py-2 text-sm font-medium transition-colors hover:bg-accent"
                    >
                        "Package catalog"
                        <Icon icon=Glyph::ArrowRight class="h-4 w-4" />
                    </NavLink>
                </div>
                <div class="mt-8 grid gap-6 sm:grid-cols-2 lg:grid-cols-4">
                    {GROUPS
                        .iter()
                        .map(|(title, items)| {
                            view! {
                                <div class="rounded-xl border border-border/70 bg-card/50 p-5">
                                    <h3 class="text-sm font-semibold text-foreground">
                                        {*title}
                                    </h3>
                                    <ul class="mt-3 space-y-2.5">
                                        {items
                                            .iter()
                                            .map(|(name, role)| {
                                                view! {
                                                    <li>
                                                        <p class="font-mono text-xs text-primary">
                                                            {*name}
                                                        </p>
                                                        <p class="text-xs leading-5 text-muted-foreground">
                                                            {*role}
                                                        </p>
                                                    </li>
                                                }
                                            })
                                            .collect::<Vec<_>>()}
                                    </ul>
                                </div>
                            }
                        })
                        .collect::<Vec<_>>()}
                </div>
            </section>

            <section class="border-y border-border/60 bg-card/30">
                <div class="page-container py-16">
                    <div class="mx-auto max-w-3xl text-center">
                        <p class="icons-sidebar-heading">
                            "Backed by the community"
                        </p>
                        <h2 class="mt-2 text-2xl font-bold tracking-tight sm:text-3xl">
                            "Sponsors"
                        </h2>
                        <p class="mt-3 text-sm leading-7 text-muted-foreground">
                            "MontRS is free and MIT/Apache-2.0 licensed. Sponsors keep the framework growing and the builds fast."
                        </p>
                    </div>
                    <div class="mx-auto mt-10 max-w-3xl">
                        <div class="relative overflow-hidden rounded-2xl border border-primary/30 bg-gradient-to-br from-primary/12 via-card/60 to-card/60 p-5 shadow-lg">
                            <div class="flex items-center justify-between gap-3">
                                <span class="inline-flex items-center gap-1.5 rounded-full border border-primary/40 bg-primary/10 px-2.5 py-0.5 text-[10px] font-semibold uppercase tracking-wide text-primary">
                                    <Icon icon=Glyph::Crown class="h-3 w-3" />
                                    "Legendary"
                                </span>
                                <Icon icon=Glyph::Flame class="h-6 w-6 text-primary/80" />
                            </div>
                            <div class="mt-3 flex items-center gap-3">
                                <span class="flex h-11 w-11 shrink-0 items-center justify-center rounded-xl bg-primary/15 text-primary">
                                    <Icon icon=Glyph::Building class="h-6 w-6" />
                                </span>
                                <div class="min-w-0">
                                    <p class="text-lg font-semibold">"Afsall Inc."</p>
                                    <p class="text-sm text-muted-foreground">
                                        "Title sponsor — building MontRS end to end."
                                    </p>
                                </div>
                            </div>
                        </div>

                        <p class="mt-6 flex items-center gap-1.5 text-[10px] font-semibold uppercase tracking-wide text-muted-foreground">
                            <Icon icon=Glyph::Gem class="h-3 w-3" />
                            "Partners"
                        </p>
                        <div class="mt-3 grid grid-cols-2 gap-3 sm:grid-cols-3">
                            {[
                                ("Leptos", Glyph::Atom),
                                ("Tailwind", Glyph::Wind),
                                ("shadcn", Glyph::Blocks),
                                ("OpenCode", Glyph::Terminal),
                            ]
                                .into_iter()
                                .map(|(name, glyph)| {
                                    view! {
                                        <div class="sponsor-card flex h-20 items-center justify-center gap-2 rounded-xl border border-border/60 bg-card/60 px-3 text-center font-mono text-xs text-muted-foreground shadow-md backdrop-blur-sm">
                                            <Icon icon=glyph class="h-4 w-4 text-primary/70" />
                                            {name}
                                        </div>
                                    }
                                })
                                .collect::<Vec<_>>()}
                            <a
                                href="https://github.com/sponsors/afsall-inc"
                                target="_blank"
                                rel="noopener noreferrer"
                                class="sponsor-card flex h-20 items-center justify-center gap-2 rounded-xl border border-dashed border-border px-3 text-center font-mono text-xs text-muted-foreground transition-colors hover:border-primary/50 hover:text-foreground"
                            >
                                <Icon icon=Glyph::Sparkles class="h-4 w-4 text-primary/70" />
                                "Your org"
                            </a>
                        </div>

                        <div class="mt-6 flex justify-center">
                            <a
                                href="https://github.com/sponsors/afsall-inc"
                                target="_blank"
                                rel="noopener noreferrer"
                                class="inline-flex h-10 items-center gap-2 rounded-md border border-border px-4 text-sm font-medium transition-colors hover:bg-accent"
                            >
                                <Icon icon=Glyph::Heart class="h-4 w-4 text-primary" />
                                "Become a sponsor"
                            </a>
                        </div>
                    </div>
                </div>
            </section>

            <section class="page-container pb-8">
                <div class="relative overflow-hidden rounded-2xl border border-border/70 bg-card/60 p-8 sm:p-10">
                    <div class="glow-orange" aria-hidden="true"></div>
                    <div class="relative max-w-2xl">
                        <h2 class="text-2xl font-bold tracking-tight">
                            "Start building"
                        </h2>
                        <p class="mt-2 text-sm leading-7 text-muted-foreground">
                            "Scaffold a project, read the guide, or inspect the package catalog. Everything in this site — including the 3D previews — is generated from the same workspace you can browse on GitHub."
                        </p>
                        <div class="mt-6 flex flex-wrap gap-3">
                            <a
                                href="/docs#quickstart"
                                class="inline-flex items-center gap-2 rounded-md bg-primary px-5 py-2.5 text-sm font-semibold text-primary-foreground transition-colors hover:bg-primary/90"
                            >
                                "Quickstart"
                                <Icon icon=Glyph::ArrowRight class="h-4 w-4" />
                            </a>
                            <NavLink
                                href="/packages"
                                class="inline-flex items-center gap-2 rounded-md border border-border px-5 py-2.5 text-sm font-semibold transition-colors hover:bg-accent"
                            >
                                "Browse packages"
                            </NavLink>
                        </div>
                    </div>
                </div>
            </section>
        </div>
    }
}
