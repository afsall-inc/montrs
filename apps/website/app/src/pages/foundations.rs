// بِسْمِ اللَّهِ الرَّحْمَنِ الرَّحِيم
// This file is part of montrs.
// Copyright (C) 2026-Present Afsall Inc.
// SPDX-License-Identifier: Apache-2.0 OR MIT

use crate::{
    components::{CodePanel, CommandTable, DocSection, PageHeader},
    content::*,
    highlight::{escape_html, highlight_rust},
};
use leptos::prelude::*;

#[component]
pub fn Foundations() -> impl IntoView {
    view! {
        <div class="page-container py-12">
            <PageHeader
                eyebrow="Core model"
                title="Foundations"
                lead="Plates, routes, AppSpec, and the project contract that keep a MontRS application explicit, deterministic, and agent-readable."
            />

            <div class="mb-10 grid gap-3 sm:grid-cols-2 lg:grid-cols-4">
                {[
                    ("AppSpec", "The serializable description of an app: config, target, plates, and router."),
                    ("Plate", "A feature module that declares routes, dependencies, and lifecycle hooks."),
                    ("Route", "Params, loader, action, and view bundled into one type-safe unit."),
                    ("AgentError", "Stable error codes with suggested fixes for humans and agents."),
                ]
                    .into_iter()
                    .map(|(title, desc)| {
                        view! {
                            <div class="showcase-card p-5">
                                <p class="font-mono text-xs font-semibold text-primary">
                                    {title}
                                </p>
                                <p class="mt-2 text-sm leading-6 text-muted-foreground">
                                    {desc}
                                </p>
                            </div>
                        }
                    })
                    .collect::<Vec<_>>()}
            </div>

            <div class="max-w-4xl">
                <DocSection id="appspec" title="AppSpec: the application as data">
                    <p>
                        "An application is assembled from plain Rust values. "
                        <span class="font-mono text-xs text-foreground">"AppSpec"</span>
                        " wires the config, target, plates, and router together. Because it is a value, you can build it, inspect it, serialize it, and run it in tests without booting a server."
                    </p>
                    <CodePanel
                        title="lib.rs"
                        html=highlight_rust(APPSPEC_SNIPPET)
                        copy=APPSPEC_SNIPPET.to_string()
                    />
                    <p>
                        "The CLI derives "
                        <span class="font-mono text-xs text-foreground">".agent/agent.json"</span>
                        " from the same structure, so agents and tooling see exactly what the app registers."
                    </p>
                </DocSection>

                <DocSection id="quickstart" title="Project layout & quickstart">
                    <CodePanel
                        title="terminal"
                        html=escape_html(QUICKSTART_CMDS)
                        copy=QUICKSTART_CMDS.to_string()
                    />
                    <p>
                        <span class="font-mono text-xs text-foreground">"montrs install"</span>
                        " (or its shorthand "
                        <span class="font-mono text-xs text-foreground">"montrs i"</span>
                        ") ensures the "
                        <span class="font-mono text-xs text-foreground">"wasm32-unknown-unknown"</span>
                        " target is present and writes resolved tool versions to "
                        <span class="font-mono text-xs text-foreground">"montrs.lock"</span>
                        ". No Node.js toolchain is required."
                    </p>
                    <CodePanel
                        title="project layout"
                        html=escape_html(PROJECT_TREE)
                        copy=PROJECT_TREE.to_string()
                    />
                </DocSection>

                <DocSection id="config" title="montrs.toml & the .agent contract">
                    <p>
                        <span class="font-mono text-xs text-foreground">"montrs.toml"</span>
                        " is the single source of truth for project metadata, dev-server settings, deployment targets, tasks, and managed tools."
                    </p>
                    <CodePanel
                        title="montrs.toml"
                        html=escape_html(MONTRS_TOML)
                        copy=MONTRS_TOML.to_string()
                    />
                    <CommandTable rows=&[
                        ("[project]", "Name and version used in snapshots and generated output."),
                        ("[serve]", "Dev server address, reload port, site root, package, output name, and assets directory."),
                        ("[deploy]", "Default build mode and target (ssr, static, desktop, mobile)."),
                        ("[tasks]", "Named commands executed by `montrs run <task>`."),
                        ("[tools]", "Managed external tools and versions installed by `montrs install`."),
                        ("[env]", "Environment variables injected into builds and the dev server."),
                    ] />
                    <p>
                        "Every CLI interaction keeps the project agent-readable in "
                        <span class="font-mono text-xs text-foreground">".agent/"</span>
                        ":"
                    </p>
                    <CommandTable rows=&[
                        (".agent/agent.json", "Project snapshot: packages, routes, tools, invariants."),
                        (".agent/tools.json", "CLI commands exposed as agent-callable tools."),
                        (".agent/errorfiles/", "Versioned error captures with suggested fixes."),
                        (".agent/rules/", "Persona rules for app developers and framework contributors."),
                    ] />
                </DocSection>

                <DocSection id="principles" title="Design principles">
                    <ul class="space-y-2">
                        {[
                            "Explicit wiring — plates declare routes and dependencies in code; no hidden file-system conventions.",
                            "Determinism — the same AppSpec renders, loads, and tests identically in-process and in production.",
                            "Agent-readable — structure, invariants, and errors are exported to .agent/ for tooling.",
                            "Zero-Node toolchain — Tailwind CSS and wasm-bindgen are managed by the CLI.",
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
                </DocSection>

                <DocSection id="next" title="Next steps">
                    <div class="grid gap-3 sm:grid-cols-2">
                        {[
                            ("Router", "/router", "The unified Route trait, loaders, actions, and plates."),
                            ("CLI", "/cli", "Every command from scaffold to agent tooling."),
                            ("Testing", "/testing", "Unit, integration, and Playwright E2E."),
                            ("AI Kit & MCP", "/ai", "Snapshots, invariants, tracked errors, and MCP tools."),
                        ]
                            .into_iter()
                            .map(|(title, href, desc)| {
                                view! {
                                    <a
                                        href=href
                                        class="rounded-xl border border-border/70 bg-card/50 p-4 transition-colors hover:border-ring/50"
                                    >
                                        <p class="font-semibold text-foreground">{title}</p>
                                        <p class="mt-1 text-sm text-muted-foreground">{desc}</p>
                                    </a>
                                }
                            })
                            .collect::<Vec<_>>()}
                    </div>
                </DocSection>
            </div>
        </div>
    }
}
