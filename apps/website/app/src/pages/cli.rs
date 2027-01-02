// بِسْمِ اللَّهِ الرَّحْمَنِ الرَّحِيم
// This file is part of montrs.
// Copyright (C) 2026-Present Afsall Inc.
// SPDX-License-Identifier: Apache-2.0 OR MIT

use crate::{
    components::{CodePanel, CommandTable, DocSection, PageHeader},
    content::*,
    highlight::escape_html,
};
use leptos::prelude::*;

const GLOBAL_FLAGS: &[(&str, &str)] = &[
    ("--release", "Build artifacts in release mode."),
    ("--hot-reload", "Enable partial hot reloading."),
    (
        "--features <list>",
        "Features to use when compiling targets.",
    ),
    ("-v, -vv", "Increase logging verbosity."),
    ("--log <filter>", "Output logs from selected dependencies."),
];

#[component]
pub fn Cli() -> impl IntoView {
    view! {
        <div class="page-container py-12">
            <PageHeader
                eyebrow="Toolchain"
                title="CLI"
                lead="One binary wires the whole toolchain: scaffold, install, serve, build, and agent tooling — no Node, no package manager, no config sprawl."
            />

            <div class="mb-10 grid gap-3 sm:grid-cols-3">
                {[
                    ("Scaffold", "Start from a template with montrs new."),
                    ("Develop", "montrs serve runs the dev server with hot reload."),
                    ("Ship", "montrs build --release emits the production bundle."),
                ]
                    .into_iter()
                    .map(|(title, desc)| {
                        view! {
                            <div class="showcase-card p-5">
                                <p class="font-semibold text-foreground">{title}</p>
                                <p class="mt-2 text-sm leading-6 text-muted-foreground">{desc}</p>
                            </div>
                        }
                    })
                    .collect::<Vec<_>>()}
            </div>

            <div class="max-w-4xl">
                <DocSection id="quickstart" title="Quickstart">
                    <CodePanel
                        title="terminal"
                        html=escape_html(QUICKSTART_CMDS)
                        copy=QUICKSTART_CMDS.to_string()
                    />
                </DocSection>

                <DocSection id="commands" title="Command reference">
                    <p class="text-xs font-semibold uppercase tracking-wide text-foreground">
                        "Project & development"
                    </p>
                    <CommandTable rows=&[
                        ("montrs new <name> [--template <t>]", "Scaffold a new project from a template."),
                        ("montrs install | montrs i", "Install the toolchain: Tailwind CSS, wasm-bindgen, and the wasm32 target."),
                        ("montrs serve", "Dev server with view!/CSS hot reload and reload port."),
                        ("montrs watch", "Watch for changes and rebuild automatically."),
                        ("montrs build [--target <t>]", "Production build for ssr, static, desktop, mobile, or all."),
                        ("montrs run <task>", "Run a custom task defined in montrs.toml."),
                        ("montrs tasks", "List tasks defined in montrs.toml."),
                        ("montrs clean [--all] [--dry-run]", "Remove workspace and nested app/template targets."),
                        ("montrs add <item>", "Add a UI component, icon, theme, or library dependency."),
                        ("montrs generate plate|route|haptics", "Generate a Plate, a unified Route, or a haptics provider."),
                        ("montrs sketch <name> [--kind]", "Create a single-file explicit sketch of a Plate/Route/App."),
                        ("montrs expand <sketch.rs>", "Expand a sketch into a full project structure."),
                        ("montrs env list|set|unset|exec", "Manage environment variables from montrs.toml [env]."),
                        ("montrs lock", "Generate a lockfile for managed tool versions."),
                    ] />

                    <p class="pt-4 text-xs font-semibold uppercase tracking-wide text-foreground">
                        "Quality & testing"
                    </p>
                    <CommandTable rows=&[
                        ("montrs fmt [--check]", "Format Rust and view! code."),
                        ("montrs test [filter] [--report human|json|junit] [--output <file>]", "Run cargo tests for app, client, and server."),
                        ("montrs e2e [--browser <b>] [--headless]", "Start the server and run Playwright end-to-end tests."),
                        ("montrs bench [target]", "Benchmarks with iterations, warmup, filters, JSON output, and weight generation."),
                        ("montrs spec", "Print the machine-readable project specification."),
                    ] />

                    <p class="pt-4 text-xs font-semibold uppercase tracking-wide text-foreground">
                        "Agent & MCP"
                    </p>
                    <CommandTable rows=&[
                        ("montrs agent check", "Validate structural correctness and project invariants."),
                        ("montrs agent doctor", "Assess project health and agent readiness."),
                        ("montrs agent snapshot", "Regenerate .agent/agent.json from the workspace."),
                        ("montrs agent list-errors | diff | resolve", "Inspect and resolve tracked error files."),
                        ("montrs agent skills [--name <name>] [--run]", "Inspect or run typed executable skills."),
                        ("montrs agent rules", "Manage persona rules in .agent/rules/."),
                        ("montrs agent prdoc validate|generate|show", "Validate, generate, and inspect PR documents."),
                        ("montrs mcp serve", "Serve MCP tools for agent tool calls."),
                    ] />
                </DocSection>

                <DocSection id="flags" title="Global flags">
                    <CommandTable rows=GLOBAL_FLAGS />
                </DocSection>

                <DocSection id="ci" title="CI order">
                    <p>"The repository enforces the same order in CI:"</p>
                    <CodePanel
                        title="ci"
                        html=escape_html(CI_COMMANDS)
                        copy=CI_COMMANDS.to_string()
                    />
                    <p>
                        "For single-package checks, use Cargo directly, for example "
                        <span class="font-mono text-xs text-foreground">"cargo test -p montrs-core"</span>
                        " or "
                        <span class="font-mono text-xs text-foreground">"cargo clippy -p montrs-core -- -D warnings"</span>
                        "."
                    </p>
                </DocSection>

                <DocSection id="more" title="Related guides">
                    <div class="grid gap-3 sm:grid-cols-2">
                        {[
                            ("Testing", "/testing", "Unit, integration, and E2E workflows."),
                            ("AI Kit & MCP", "/ai", "Snapshots, invariants, and MCP tools."),
                            ("Foundations", "/foundations", "AppSpec, plates, and montrs.toml."),
                            ("Documentation", "/docs", "The complete framework guide."),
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
