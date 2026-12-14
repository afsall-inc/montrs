use leptos::prelude::*;
use montrs_ui::{components::card::Card, prelude::*};

/// Testing overview: the three pillars (unit, integration, E2E) and the
/// MontRS-specific tooling that makes each one deterministic.
#[component]
pub fn Testing() -> impl IntoView {
    let unit_snippet = r#"use montrs_test::unit::expect;

#[test]
fn totals_are_deterministic() {
    expect(1 + 1).to_equal(2);
    expect(vec![1, 2, 3]).to_contain(&2);
}"#;

    let runtime_snippet = r#"use montrs_test::integration::TestRuntime;

let mut runtime = TestRuntime::new(spec);
let response = runtime.call_loader("users", ()).await?;

assert_eq!(response.status, 200);"#;

    let pillars = [
        (
            "Unit",
            "Fast, isolated tests with fluent assertions, spies, and \
             table-driven cases.",
            "cargo test",
        ),
        (
            "Integration",
            "Drive Loaders and Actions through TestRuntime - no server, no \
             network.",
            "montrs test",
        ),
        (
            "End-to-end",
            "Real browsers through Playwright, orchestrated by the CLI.",
            "montrs e2e",
        ),
    ];

    view! {
        <div class="page-container py-12">
            <div class="mb-10">
                <p class="text-sm font-medium text-primary">
                    "Testing"
                </p>
                <h1 class="mt-2 text-3xl font-bold tracking-tight">
                    "Deterministic tests for a deterministic framework"
                </h1>
                <p class="mt-3 max-w-2xl text-muted-foreground">
                    "MontRS tests are hermetic, deterministic, and isolated. The same runtime
                    that renders your app drives your Loaders and Actions in-process, so
                    integration tests never need a live server."
                </p>
            </div>
            <div class="grid gap-4 md:grid-cols-3">
                {pillars.into_iter().map(|(title, desc, cmd)| view! {
                    <Card>
                        <div class="p-6">
                            <h2 class="text-lg font-semibold">{title}</h2>
                            <p class="mt-2 text-sm text-muted-foreground">{desc}</p>
                            <code class="mt-4 block rounded-md border bg-muted/40 px-3 py-2 font-mono text-xs">
                                {cmd}
                            </code>
                        </div>
                    </Card>
                }).collect_view()}
            </div>
            <div class="mt-10 grid gap-6 lg:grid-cols-2">
                <section>
                    <h2 class="text-xl font-semibold">
                        "Fluent assertions"
                    </h2>
                    <p class="mt-2 text-sm text-muted-foreground">
                        "Readable failures, negation, and no custom macros."
                    </p>
                    <pre class="mt-4 overflow-x-auto rounded-xl border bg-muted/40 p-4 text-xs leading-relaxed">
                        <code>
                            {unit_snippet}
                        </code>
                    </pre>
                </section>
                <section>
                    <h2 class="text-xl font-semibold">
                        "In-process Loader tests"
                    </h2>
                    <p class="mt-2 text-sm text-muted-foreground">
                        "TestRuntime runs the real request path without binding a port."
                    </p>
                    <pre class="mt-4 overflow-x-auto rounded-xl border bg-muted/40 p-4 text-xs leading-relaxed">
                        <code>
                            {runtime_snippet}
                        </code>
                    </pre>
                </section>
            </div>
            <div class="mt-10 rounded-xl border bg-muted/20 p-6">
                <h2 class="text-lg font-semibold">
                    "Reporting"
                </h2>
                <p class="mt-2 text-sm text-muted-foreground">
                    "The CLI emits human, JSON, or JUnit reports for CI."
                </p>
                <div class="mt-4 flex flex-wrap gap-2 font-mono text-xs">
                    <code class="rounded-md border bg-background px-2.5 py-1.5">
                        "montrs test"
                    </code>
                    <code class="rounded-md border bg-background px-2.5 py-1.5">
                        "montrs test --report junit --output test-results.xml"
                    </code>
                    <code class="rounded-md border bg-background px-2.5 py-1.5">
                        "montrs bench"
                    </code>
                </div>
            </div>
            <p class="mt-8 text-sm text-muted-foreground">
                "Read the full guide in "
                <a href="/docs" class="font-medium text-primary hover:underline">
                    "the docs"
                </a>
                ", or explore "
                <a href="/cli" class="font-medium text-primary hover:underline">
                    "the CLI"
                </a>
                "."
            </p>
        </div>
    }
}
