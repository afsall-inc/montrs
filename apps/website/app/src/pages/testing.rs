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
pub fn Testing() -> impl IntoView {
    view! {
        <div class="page-container py-12">
            <PageHeader
                eyebrow="Validation"
                title="Testing"
                lead="Hermetic, deterministic, and isolated tests. The same runtime that renders your app drives loaders and actions in-process, so integration tests never need a live server."
            />

            <div class="mb-10 grid gap-4 md:grid-cols-3">
                {[
                    ("Unit", "Fluent assertions, spies, mocks, and table-driven tests.", "montrs test"),
                    ("Integration", "TestRuntime and fixtures drive the real request path in-process.", "run_fixture_test"),
                    ("End-to-end", "Playwright browser tests orchestrated by the CLI.", "montrs e2e"),
                ]
                    .into_iter()
                    .map(|(title, desc, cmd)| {
                        view! {
                            <div class="showcase-card p-5">
                                <p class="font-semibold text-foreground">{title}</p>
                                <p class="mt-2 text-sm leading-6 text-muted-foreground">{desc}</p>
                                <code class="mt-3 block rounded-md border border-border/60 bg-muted/40 px-3 py-2 font-mono text-xs text-foreground">
                                    {cmd}
                                </code>
                            </div>
                        }
                    })
                    .collect::<Vec<_>>()}
            </div>

            <div class="max-w-4xl">
                <DocSection id="unit" title="Unit testing">
                    <p>
                        "Use the fluent "
                        <span class="font-mono text-xs text-foreground">"expect"</span>
                        " helper for readable failures and negation, or standard Rust asserts:"
                    </p>
                    <CodePanel
                        title="tests/totals.rs"
                        html=highlight_rust(TEST_SNIPPET)
                        copy=TEST_SNIPPET.to_string()
                    />
                    <p>"Table-driven tests keep parameterized cases compact:"</p>
                    <CodePanel
                        title="tests/addition.rs"
                        html=highlight_rust(TABLE_TEST_SNIPPET)
                        copy=TABLE_TEST_SNIPPET.to_string()
                    />
                    <p>
                        "Spies and mocks are available from "
                        <span class="font-mono text-xs text-foreground">"montrs_test::unit::{Spy, Mock}"</span>
                        " for interaction checks."
                    </p>
                </DocSection>

                <DocSection id="integration" title="Integration testing & fixtures">
                    <p>
                        "Fixtures automate setup and teardown for databases, filesystems, or environment state. "
                        <span class="font-mono text-xs text-foreground">"run_fixture_test"</span>
                        " guarantees cleanup even when an assertion fails."
                    </p>
                    <CodePanel
                        title="tests/db.rs"
                        html=highlight_rust(FIXTURE_SNIPPET)
                        copy=FIXTURE_SNIPPET.to_string()
                    />
                    <p>
                        "Use "
                        <span class="font-mono text-xs text-foreground">"TestEnv"</span>
                        " to isolate environment variables without touching the host process."
                    </p>
                </DocSection>

                <DocSection id="e2e" title="End-to-end testing">
                    <p>
                        "E2E tests use "
                        <span class="font-mono text-xs text-foreground">"MontrsDriver"</span>
                        ", a Playwright wrapper that launches a browser and resolves routes against your app's base URL. Enable the "
                        <span class="font-mono text-xs text-foreground">"e2e"</span>
                        " feature on "
                        <span class="font-mono text-xs text-foreground">"montrs-test"</span>
                        "."
                    </p>
                    <CodePanel
                        title="e2e/home.rs"
                        html=highlight_rust(E2E_SNIPPET)
                        copy=E2E_SNIPPET.to_string()
                    />
                    <p>
                        "Running "
                        <span class="font-mono text-xs text-foreground">"montrs e2e"</span>
                        " builds the app, starts the dev server, runs the Playwright suite against it, and shuts the server down. Configure "
                        <span class="font-mono text-xs text-foreground">"[e2e]"</span>
                        " in montrs.toml or override with "
                        <span class="font-mono text-xs text-foreground">"MONTRS_E2E_BROWSER"</span>
                        ", "
                        <span class="font-mono text-xs text-foreground">"MONTRS_E2E_HEADLESS"</span>
                        ", and "
                        <span class="font-mono text-xs text-foreground">"MONTRS_SITE_URL"</span>
                        "."
                    </p>
                </DocSection>

                <DocSection id="commands" title="Commands & reports">
                    <CommandTable rows=&[
                        ("montrs test", "Run cargo tests for app, client, and server."),
                        ("montrs test --report junit --output test-results.xml", "Emit JUnit results for CI."),
                        ("montrs test --report json --output results.json", "Emit a JSON report."),
                        ("montrs test <filter> -j <n>", "Filter tests by name and set parallelism."),
                        ("montrs e2e --browser firefox --headless", "Run Playwright tests in a specific browser."),
                        ("montrs bench --iterations 100 --warmup 10", "Run benchmarks with JSON or weight output."),
                        ("cargo test -p <package>", "Run tests for a single package directly."),
                    ] />
                    <p>
                        "See the "
                        <a href="/cli" class="font-medium text-primary hover:underline">"CLI reference"</a>
                        " for all commands and the "
                        <a href="/docs#testing" class="font-medium text-primary hover:underline">"guide"</a>
                        " for the full testing philosophy."
                    </p>
                </DocSection>
            </div>
        </div>
    }
}
