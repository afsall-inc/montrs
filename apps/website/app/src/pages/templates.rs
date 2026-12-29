// بِسْمِ اللَّهِ الرَّحْمَنِ الرَّحِيم
// This file is part of montrs.
// Copyright (C) 2026-Present Afsall Inc.
// SPDX-License-Identifier: Apache-2.0 OR MIT

use crate::{
    components::{DocSection, PageHeader},
    copy::CopyButton,
};
use leptos::prelude::*;

const TEMPLATES: &[(&str, &str, &str, &str)] = &[
    (
        "default",
        "Single-app web + e2e",
        "montrs new my-app",
        "The recommended starting point: a reactive SSR web app with tests, \
         Tailwind, and dark mode out of the box.",
    ),
    (
        "saas",
        "Full SaaS layout",
        "montrs new my-app --template saas",
        "Auth-ready structure with users, organizations, and billing \
         scaffolding.",
    ),
    (
        "todo",
        "The classic TodoPlate",
        "montrs new my-app --template todo",
        "A working CRUD app demonstrating Plates, Routes, and the ORM.",
    ),
    (
        "api",
        "Headless API service",
        "montrs new my-api --template api",
        "A minimal axum server with health checks and structured logging.",
    ),
    (
        "desktop",
        "Desktop shell",
        "montrs new my-app --template desktop",
        "A winit/wgpu desktop window driven by the same AppSpec.",
    ),
    (
        "mobile",
        "Mobile shells",
        "montrs new my-app --template mobile",
        "Android and iOS shells sharing the same application model.",
    ),
    (
        "monorepo",
        "Workspace with multiple apps",
        "montrs new my-app --template monorepo",
        "Shared packages and multiple apps in one workspace.",
    ),
];

#[component]
pub fn Templates() -> impl IntoView {
    view! {
        <div class="page-container py-12">
            <PageHeader
                eyebrow="Scaffolding"
                title="Templates"
                lead="Start from a pre-configured workspace with one command. Every template includes Tailwind, dark mode, tests, and the montrs task runner wired up in montrs.toml."
            />

            <div class="grid grid-cols-1 gap-4 md:grid-cols-2">
                {TEMPLATES
                    .iter()
                    .map(|(name, tag, cmd, desc)| {
                        view! {
                            <div class="showcase-card p-5">
                                <div class="flex items-center justify-between gap-2">
                                    <span class="font-mono text-sm font-medium text-primary">
                                        {*name}
                                    </span>
                                    <span class="rounded-full border border-border px-2 py-0.5 text-[10px] text-muted-foreground">
                                        {*tag}
                                    </span>
                                </div>
                                <p class="mt-2 text-sm leading-6 text-muted-foreground">
                                    {*desc}
                                </p>
                                <div class="terminal mt-4 flex items-center justify-between gap-3 px-3 py-2 text-xs">
                                    <span class="truncate">
                                        <span class="terminal-prompt">"$"</span>
                                        " "{*cmd}
                                    </span>
                                    <CopyButton text=cmd.to_string() label="Copy" />
                                </div>
                            </div>
                        }
                    })
                    .collect::<Vec<_>>()}
            </div>

            <div class="mt-12 max-w-4xl">
                <DocSection id="whats-included" title="What every template includes">
                    <ul class="space-y-2">
                        {[
                            "Reactive SSR with Leptos, WASM hydration, and dark mode",
                            "Tailwind v4 pre-wired to the MontRS design tokens",
                            "Deterministic TestRuntime + Playwright E2E scaffold",
                            "Built-in task runner driven by montrs.toml",
                            "Favicons, assets pipeline, and hot reload included",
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
                    <p>
                        "The "
                        <span class="font-mono text-xs text-foreground">"templates/prdoc"</span>
                        " and "
                        <span class="font-mono text-xs text-foreground">"templates/changelog"</span>
                        " directories provide fragments for PRDoc and changelog generation rather than app scaffolds."
                    </p>
                    <p>
                        "After scaffolding, read the "
                        <a href="/foundations" class="font-medium text-primary hover:underline">"Foundations"</a>
                        " guide or run "
                        <span class="font-mono text-xs text-foreground">"montrs serve"</span>
                        "."
                    </p>
                </DocSection>
            </div>
        </div>
    }
}
