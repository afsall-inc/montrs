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

#[component]
pub fn AiKit() -> impl IntoView {
    view! {
        <div class="page-container py-12">
            <PageHeader
                eyebrow="Agent sidecar"
                title="AI Kit & MCP"
                lead="The agent kit does not run LLM inference. It captures project structure, errors, invariants, and curated tools in .agent/, then exposes them through CLI commands and an MCP server."
            />

            <div class="mb-10 grid gap-3 sm:grid-cols-2 lg:grid-cols-4">
                {[
                    ("Snapshots", "agent.json records plates, routes, packages, tools, and invariants."),
                    ("Error tracking", "errorfiles/ stores versioned captures with suggested fixes."),
                    ("Rules & skills", "Persona rules and composable workflows live alongside the project."),
                    ("MCP server", "Five tools expose the project snapshot and diagnostics to agents."),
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
                <DocSection id="loop" title="The agent loop">
                    <p>
                        "Every CLI interaction keeps the snapshot current. Start a session by checking tracked errors and project health:"
                    </p>
                    <CodePanel
                        title="terminal"
                        html=escape_html(AGENT_LOOP_CMDS)
                        copy=AGENT_LOOP_CMDS.to_string()
                    />
                </DocSection>

                <DocSection id="files" title="The .agent directory">
                    <CommandTable rows=&[
                        (".agent/agent.json", "Project snapshot: plates, routes, tools, packages, and invariants."),
                        (".agent/tools.json", "CLI commands exposed as agent-callable functions."),
                        (".agent/errorfiles/", "Versioned error captures with suggested_fixes and error tracking."),
                        (".agent/rules/", "Persona rules for app developers and framework contributors."),
                    ] />
                </DocSection>

                <DocSection id="mcp" title="MCP server">
                    <p>
                        "Run "
                        <span class="font-mono text-xs text-foreground">"montrs mcp serve"</span>
                        " to expose the project to MCP clients. The server offers five tools:"
                    </p>
                    <CommandTable rows=&[
                        ("get_project_snapshot", "Return the current project specification from .agent/agent.json."),
                        ("agent_list_errors", "List active and resolved tracked errors."),
                        ("agent_diff", "Show the diagnostic diff for a tracked error."),
                        ("agent_check", "Run structural and invariant validation."),
                        ("list_router_structure", "Inspect registered routes and plates."),
                    ] />
                </DocSection>

                <DocSection id="conventions" title="Metadata conventions">
                    <CommandTable rows=&[
                        ("@agent-tool", "Comment on agent-callable functions."),
                        ("@agent-skill", "Comment on multi-step capability definitions."),
                        ("description()", "Required on every trait impl (Plate, Route, Loader, Action)."),
                        ("AgentError", "Stable error codes with suggested fixes for humans and agents."),
                    ] />
                    <p>
                        "Typed executable skills live in each package at "
                        <span class="font-mono text-xs text-foreground">"packages/<pkg>/skills/<name>.toml"</span>
                        " and are listed or run with "
                        <span class="font-mono text-xs text-foreground">"montrs agent skills"</span>
                        ". PR documents are validated, generated, and inspected with "
                        <span class="font-mono text-xs text-foreground">"montrs agent prdoc validate|generate|show"</span>
                        "."
                    </p>
                </DocSection>

                <DocSection id="commands" title="Agent commands">
                    <CommandTable rows=&[
                        ("montrs agent list-errors", "Check tracked errors."),
                        ("montrs agent diff", "Show the diagnostic diff for a tracked error."),
                        ("montrs agent check", "Validate structural correctness and project invariants."),
                        ("montrs agent doctor", "Full project health check."),
                        ("montrs agent snapshot", "Regenerate .agent/agent.json."),
                        ("montrs agent resolve", "Resolve a tracked error."),
                        ("montrs agent skills", "Inspect and run typed skills."),
                        ("montrs agent rules", "Manage persona rules."),
                        ("montrs agent deps", "Check dependency freshness."),
                        ("montrs mcp serve", "Serve MCP tools for agent tool calls."),
                    ] />
                    <p>
                        "Read the "
                        <a href="/cli" class="font-medium text-primary hover:underline">"CLI reference"</a>
                        " for flags and "
                        <a href="/foundations" class="font-medium text-primary hover:underline">"Foundations"</a>
                        " for the project contract."
                    </p>
                </DocSection>
            </div>
        </div>
    }
}
