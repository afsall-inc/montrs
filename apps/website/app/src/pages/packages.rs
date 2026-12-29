// بِسْمِ اللَّهِ الرَّحْمَنِ الرَّحِيم
// This file is part of montrs.
// Copyright (C) 2026-Present Afsall Inc.
// SPDX-License-Identifier: Apache-2.0 OR MIT

use crate::components::{Glyph, Icon, PageHeader};
use leptos::prelude::*;

const GROUPS: &[&str] = &[
    "All",
    "Core",
    "Experience",
    "Full-stack",
    "Runtime",
    "Tooling",
    "Modeling",
    "Testing",
];

const PACKAGES: &[(&str, &str, &str)] = &[
    // Core
    (
        "app-abi",
        "Stable C ABI + export_app! for the hot-swappable app dylib",
        "Core",
    ),
    (
        "build",
        "Build pipeline facade — re-exports core, watch, and serve",
        "Core",
    ),
    ("build-core", "BuildPipeline trait and BuildConfig", "Core"),
    (
        "build-serve",
        "Dev server with axum static file serving",
        "Core",
    ),
    (
        "build-watch",
        "File watcher with debounced rebuilds",
        "Core",
    ),
    (
        "cli",
        "The montrs binary — scaffold, serve, build, test, agent tooling",
        "Core",
    ),
    (
        "core",
        "Plate, Route, AppSpec, AgentError — foundational traits",
        "Core",
    ),
    (
        "dev-hotpatch",
        "Rust hot-patching foundation (capture, link, jump tables)",
        "Core",
    ),
    (
        "dev-shell",
        "Generic dev shell hosting a hot-swappable app dylib",
        "Core",
    ),
    (
        "env",
        "Environment variable parsing, .env loading, Tera templates",
        "Core",
    ),
    (
        "hot-reload",
        "view! hot reload — macro diffing and markup patches",
        "Core",
    ),
    ("hotpatch", "App-facing hot-patch runtime: serve!", "Core"),
    ("metadata", "montrs.toml single source of truth", "Core"),
    (
        "montrs",
        "Facade crate — re-exports the framework behind features",
        "Core",
    ),
    ("platform", "Target enum and PlatformAdapter trait", "Core"),
    (
        "runner",
        "Custom task runner configured from montrs.toml",
        "Core",
    ),
    ("utils", "Generic pure helper functions", "Core"),
    ("validator", "Derive-based compile-time validation", "Core"),
    // Experience
    ("haptics", "Cross-platform haptic feedback", "Experience"),
    (
        "hotkeys-core",
        "Platform-independent shortcut parsing and matching",
        "Experience",
    ),
    (
        "hotkeys-web",
        "Browser keyboard shortcut adapter",
        "Experience",
    ),
    (
        "i18n",
        "Internationalization with macros, plurals, and scoping",
        "Experience",
    ),
    (
        "icons",
        "Lucide icon components — 1600+ icons",
        "Experience",
    ),
    (
        "image-core",
        "Validated, deterministic image request specs",
        "Experience",
    ),
    (
        "image-optimizer",
        "Bounded server-side image optimization policy",
        "Experience",
    ),
    (
        "motion",
        "Springs, tweens, keyframes, gestures, SVG/CSS animation",
        "Experience",
    ),
    (
        "table-core",
        "Headless table state and row models with stable IDs",
        "Experience",
    ),
    (
        "ui",
        "shadcn-inspired component library, themes, and toaster",
        "Experience",
    ),
    // Full-stack
    (
        "auth",
        "Email/password, OAuth, 2FA, sessions, RBAC, API keys",
        "Full-stack",
    ),
    (
        "desktop",
        "Native desktop shell — wry webview or winit + wgpu",
        "Full-stack",
    ),
    (
        "mobile",
        "Mobile platform adapter for Android and iOS",
        "Full-stack",
    ),
    (
        "orm",
        "SQL-first, backend-agnostic database abstraction",
        "Full-stack",
    ),
    (
        "proxy",
        "Reverse proxy routing <slug>.localhost to local ports",
        "Full-stack",
    ),
    (
        "renderer",
        "Renderer trait + geometry primitives (wgpu / tiny-skia)",
        "Full-stack",
    ),
    (
        "services",
        "Service supervisor — daemons, ready checks, retry, cron",
        "Full-stack",
    ),
    (
        "web",
        "Web platform adapter for browser/WASM targets",
        "Full-stack",
    ),
    // Runtime
    (
        "command",
        "Typed command registry with deterministic prefix search",
        "Runtime",
    ),
    (
        "content",
        "Typed Markdown content collections with deterministic ordering",
        "Runtime",
    ),
    (
        "log",
        "Structured log store with retention, streaming, and rotation",
        "Runtime",
    ),
    (
        "runtime",
        "Native runtime with ops, event loop, memory, and permissions",
        "Runtime",
    ),
    (
        "state",
        "Deterministic stores, selectors, and typed state machines",
        "Runtime",
    ),
    // Tooling
    (
        "agent",
        "Agent sidecar — snapshots, error tracking, tools, PR docs",
        "Tooling",
    ),
    (
        "agentignore",
        ".agentignore patterns and IDE export",
        "Tooling",
    ),
    ("bench", "Statistical benchmarking utilities", "Tooling"),
    ("deps", "Dependency freshness checking", "Tooling"),
    ("fmt", "Formatter for Rust and view! macros", "Tooling"),
    ("lockfile", "Deterministic tool version locking", "Tooling"),
    (
        "plugin",
        "Tool plugin system (asdf/vfox-compatible)",
        "Tooling",
    ),
    (
        "registry",
        "Tool registry — baked and floating tool definitions",
        "Tooling",
    ),
    (
        "shell",
        "Shell integration and shims (bash/zsh/fish/pwsh)",
        "Tooling",
    ),
    (
        "sigstore",
        "GitHub attestation, cosign, and SLSA verification",
        "Tooling",
    ),
    ("tool", "Tool version manager with six backends", "Tooling"),
    // Modeling
    (
        "montrs-3d",
        "Standalone wgpu 3D renderer scaffold",
        "Modeling",
    ),
    (
        "montrs-cad",
        "2D profiles, extrusion, DXF/SVG, STEP, revolve",
        "Modeling",
    ),
    (
        "montrs-fluid",
        "CPU particle and fluid simulation",
        "Modeling",
    ),
    (
        "montrs-lang",
        "Declarative pipe language for montrs-modeling",
        "Modeling",
    ),
    (
        "montrs-modeling",
        "Polyhedral B-Rep mesh, primitives, booleans, export",
        "Modeling",
    ),
    (
        "montrs-print",
        "3D-print analysis, DFM checks, STL/OBJ/GLB/3MF export",
        "Modeling",
    ),
    (
        "montrs-showcase",
        "3D demos and static site data generator",
        "Modeling",
    ),
    (
        "montrs-wasm",
        "WASM bindings for the modeling, language, CAD, and print stack",
        "Modeling",
    ),
    // Testing
    (
        "test",
        "Deterministic TestRuntime, fixtures, fluent assertions, E2E",
        "Testing",
    ),
];

fn crate_name(dir: &str) -> String {
    if dir.starts_with("montrs") {
        dir.to_string()
    } else {
        format!("montrs-{dir}")
    }
}

#[component]
pub fn Packages() -> impl IntoView {
    let query = RwSignal::new(String::new());
    let group = RwSignal::new("All".to_string());

    let filtered = move || {
        let q = query.get().to_lowercase();
        let g = group.get();
        PACKAGES
            .iter()
            .copied()
            .filter(|(dir, role, grp)| {
                let name = crate_name(dir);
                (g == "All" || *grp == g)
                    && (q.is_empty()
                        || name.contains(&q)
                        || role.to_lowercase().contains(&q))
            })
            .collect::<Vec<_>>()
    };

    let total = PACKAGES.len();

    view! {
        <div class="page-container py-12">
            <PageHeader
                eyebrow="Workspace"
                title="Packages"
                lead=format!(
                    "The {} crates that make up MontRS — from foundational traits and build tooling to the UI kit and the 3D geometry stack.",
                    total
                )
            />

            <div class="mb-6 flex flex-col gap-3 lg:flex-row lg:items-center lg:justify-between">
                <div class="relative w-full max-w-sm">
                    <span class="pointer-events-none absolute left-3 top-1/2 -translate-y-1/2 text-muted-foreground">
                        <Icon icon=Glyph::Search class="h-4 w-4" />
                    </span>
                    <input
                        type="search"
                        placeholder="Search packages..."
                        prop:value=move || query.get()
                        on:input=move |ev| query.set(event_target_value(&ev))
                        class="h-10 w-full rounded-md border border-border bg-card pl-9 pr-3 text-sm text-foreground placeholder:text-muted-foreground focus:border-ring focus:outline-none"
                    />
                </div>
                <div class="flex flex-wrap gap-2">
                    {GROUPS
                        .iter()
                        .map(|g| {
                            let value = g.to_string();
                            let set_value = value.clone();
                            let set_group = group;
                            view! {
                                <button
                                    type="button"
                                    class=move || {
                                        let base = "rounded-full border px-3 py-1.5 text-xs font-medium transition-colors";
                                        if set_group.get() == value {
                                            format!("{base} border-primary bg-primary/10 text-primary")
                                        } else {
                                            format!("{base} border-border text-muted-foreground hover:bg-accent hover:text-foreground")
                                        }
                                    }
                                    on:click=move |_| set_group.set(set_value.clone())
                                >
                                    {*g}
                                </button>
                            }
                        })
                        .collect::<Vec<_>>()}
                </div>
            </div>

            <p class="mb-4 text-xs text-muted-foreground">
                "Showing " {move || filtered().len()} " of " {total} " packages"
            </p>

            <div class="grid grid-cols-1 gap-3 sm:grid-cols-2 lg:grid-cols-3">
                <For
                    each=filtered
                    key=|p| p.0
                    children=move |(dir, role, grp)| {
                        let name = crate_name(dir);
                        let href = format!(
                            "https://github.com/afsall-inc/montrs/tree/main/packages/{}",
                            dir
                        );
                        view! {
                            <div class="showcase-card flex flex-col p-4">
                                <div class="flex items-start justify-between gap-2">
                                    <span class="font-mono text-sm font-medium text-primary">
                                        {name}
                                    </span>
                                    <span class="rounded-full border border-border px-2 py-0.5 text-[10px] text-muted-foreground">
                                        {grp}
                                    </span>
                                </div>
                                <p class="mt-2 flex-1 text-sm leading-6 text-muted-foreground">
                                    {role}
                                </p>
                                <a
                                    href=href
                                    target="_blank"
                                    rel="noopener noreferrer"
                                    class="mt-3 inline-flex items-center gap-1 text-xs font-medium text-muted-foreground transition-colors hover:text-foreground"
                                >
                                    "Source"
                                    <Icon icon=Glyph::External class="h-3 w-3" />
                                </a>
                            </div>
                        }
                    }
                />
            </div>
        </div>
    }
}
