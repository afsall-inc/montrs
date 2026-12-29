// بِسْمِ اللَّهِ الرَّحْمَنِ الرَّحِيم
// This file is part of montrs.
// Copyright (C) 2026-Present Afsall Inc.
// SPDX-License-Identifier: Apache-2.0 OR MIT

use crate::{
    components::{CodePanel, CommandTable, DocSection, PageHeader},
    content::*,
    highlight::highlight_rust,
};
use leptos::prelude::*;

#[component]
pub fn Router() -> impl IntoView {
    view! {
        <div class="page-container py-12">
            <PageHeader
                eyebrow="Routing"
                title="Router"
                lead="A typed, file-free router built on Leptos. Routes are types, layouts compose from plates, and data loading happens before paint."
            />

            <div class="mb-10 grid gap-3 sm:grid-cols-3">
                {[
                    ("Typed routes", "Routes are Rust types — params, loaders, actions, and views are checked at compile time."),
                    ("Nested layouts", "Plates compose route trees and dependencies; layouts reuse parent shells."),
                    ("RouterOutlet", "One component renders the active route and keeps the address bar in sync."),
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
                <DocSection id="unified-route" title="The unified Route trait">
                    <p>
                        "Instead of separate loaders, actions, and views, MontRS bundles everything about a URL path into one "
                        <span class="font-mono text-xs text-foreground">"Route"</span>
                        " implementation:"
                    </p>
                    <CodePanel
                        title="core::Route"
                        html=highlight_rust(ROUTE_TRAIT_SNIPPET)
                        copy=ROUTE_TRAIT_SNIPPET.to_string()
                    />
                    <p>
                        "Generate a complete route scaffold with:"
                    </p>
                    <CodePanel
                        title="terminal"
                        html=highlight_rust("montrs generate route \"/users/:id\" --plate user")
                        copy="montrs generate route \"/users/:id\" --plate user".to_string()
                    />
                </DocSection>

                <DocSection id="params" title="RouteParams: type-safe parameters">
                    <p>"Each route defines its own parameter struct, deserialized from the URL."</p>
                    <CodePanel
                        title="params.rs"
                        html=highlight_rust(PARAMS_SNIPPET)
                        copy=PARAMS_SNIPPET.to_string()
                    />
                </DocSection>

                <DocSection id="loader" title="RouteLoader: read-only data fetching">
                    <p>
                        "A loader is idempotent and read-only. It receives the request context and typed params, and returns the data needed to render the route."
                    </p>
                    <CodePanel
                        title="loader.rs"
                        html=highlight_rust(LOADER_SNIPPET)
                        copy=LOADER_SNIPPET.to_string()
                    />
                </DocSection>

                <DocSection id="action" title="RouteAction: mutations">
                    <p>
                        "Actions handle POST, PUT, and DELETE. Input and output types are explicit, so agents and tests can inspect the contract."
                    </p>
                    <CodePanel
                        title="action.rs"
                        html=highlight_rust(ACTION_SNIPPET)
                        copy=ACTION_SNIPPET.to_string()
                    />
                </DocSection>

                <DocSection id="view" title="RouteView: rendering">
                    <CodePanel
                        title="view.rs"
                        html=highlight_rust(VIEW_SNIPPET)
                        copy=VIEW_SNIPPET.to_string()
                    />
                </DocSection>

                <DocSection id="registration" title="Registration in Plates">
                    <p>
                        "Routes are registered by a "
                        <span class="font-mono text-xs text-foreground">"Plate"</span>
                        ". A plate is a feature module that owns a slice of the app and declares its dependencies:"
                    </p>
                    <CodePanel
                        title="routes.rs"
                        html=highlight_rust(ROUTER_SNIPPET)
                        copy=ROUTER_SNIPPET.to_string()
                    />
                    <CodePanel
                        title="lib.rs"
                        html=highlight_rust(APPSPEC_SNIPPET)
                        copy=APPSPEC_SNIPPET.to_string()
                    />
                </DocSection>

                <DocSection id="lifecycle" title="Request lifecycle">
                    <ol class="space-y-2">
                        <li>"1. Match — the Router resolves the URL to a route."</li>
                        <li>"2. Parse — RouteParams are extracted and validated."</li>
                        <li>"3. Execute — RouteLoader runs for GET; RouteAction runs for mutations."</li>
                        <li>"4. Render — RouteView paints the result with Leptos components."</li>
                    </ol>
                    <p>
                        "Because every stage is part of the same Route type, "
                        <span class="font-mono text-xs text-foreground">".agent/agent.json"</span>
                        " can expose the full route contract to tooling."
                    </p>
                </DocSection>

                <DocSection id="commands" title="Route-related commands">
                    <CommandTable rows=&[
                        ("montrs generate plate <name>", "Generate a new Plate."),
                        ("montrs generate route <path> --plate <name>", "Generate a unified Route and register it in a Plate."),
                        ("montrs generate haptics [--name] [--target]", "Generate a haptics provider scaffold."),
                    ] />
                    <p>
                        "Continue with the "
                        <a href="/foundations" class="font-medium text-primary hover:underline">"Foundations"</a>
                        " guide or the full "
                        <a href="/docs#routes" class="font-medium text-primary hover:underline">"documentation"</a>
                        "."
                    </p>
                </DocSection>
            </div>
        </div>
    }
}
