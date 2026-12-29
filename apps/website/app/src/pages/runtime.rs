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
pub fn Runtime() -> impl IntoView {
    view! {
        <div class="page-container py-12">
            <PageHeader
                eyebrow="Execution"
                title="Runtime"
                lead="A general-purpose Rust runtime with typed ops, pluggable extensions, an async event loop, resource tables, and memory-efficient value representations."
            />

            <div class="mb-10 grid gap-3 sm:grid-cols-2 lg:grid-cols-3">
                {[
                    ("Typed ops", "OpDecl registers sync or async operations, with optional JSON input, addressed by OpId or name."),
                    ("Extensions", "RuntimeExtension bundles ops, dependency ordering, and per-extension state init."),
                    ("Event loop", "A tokio-based event loop manages async tasks with task IDs."),
                    ("Resource table", "Typed handles are addressed by ResourceId and stored in shared OpState."),
                    ("Memory", "Arena bump allocation, TaggedValue NaN-boxing, BitField packing, and RomData."),
                    ("Permissions", "Per-op capability gates and worker pools for isolated execution."),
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
                <DocSection id="start" title="Create and initialize a runtime">
                    <CodePanel
                        title="runtime.rs"
                        html=highlight_rust(RUNTIME_SNIPPET)
                        copy=RUNTIME_SNIPPET.to_string()
                    />
                </DocSection>

                <DocSection id="extensions" title="Registering an extension">
                    <p>
                        "An extension groups ops and initializes its own state in the runtime's "
                        <span class="font-mono text-xs text-foreground">"OpState"</span>
                        ". Extensions start in dependency order and stop in reverse order."
                    </p>
                    <CodePanel
                        title="extension.rs"
                        html=highlight_rust(RUNTIME_EXT_SNIPPET)
                        copy=RUNTIME_EXT_SNIPPET.to_string()
                    />
                    <p>
                        "Inside an op, access shared state with "
                        <span class="font-mono text-xs text-foreground">"state.get::<MyType>()"</span>
                        " and "
                        <span class="font-mono text-xs text-foreground">"state.get_mut::<EventLoop>()"</span>
                        ". Spawn async work with "
                        <span class="font-mono text-xs text-foreground">"runtime.event_loop.spawn(\"name\", future)"</span>
                        "."
                    </p>
                </DocSection>

                <DocSection id="api" title="API overview">
                    <CommandTable rows=&[
                        ("MontrsRuntime", "Main runtime: new, init, shutdown, op_count, extension_count."),
                        ("RuntimeOptions", "Extensions, module loader, max_tasks, and arena_size (with Default)."),
                        ("OpDecl / OpFn", "new_sync, new_async, new_sync_with_input, new_async_with_input."),
                        ("OpState / TypeMap", "One value per type; put, get, get_mut."),
                        ("RuntimeExtension", "builder(name).ops(...).init_state(...).build()."),
                        ("EventLoop", "Tokio-based async task management with task IDs."),
                        ("ResourceTable", "Typed handles addressed by ResourceId."),
                        ("Permissions", "Per-op capability gates for the runtime."),
                        ("CodeCache / ModuleLoader", "Module graph, compiled code cache, and module loading."),
                        ("WorkerPool", "Worker bootstrap options and pooled workers."),
                        ("Arena / TaggedValue / BitField / RomData", "Bump allocation and compact 64-bit value representations."),
                        ("montrs_ext", "Built-in ops: montrs.ping, montrs.resource_count, montrs.sleep_ms."),
                    ] />
                </DocSection>

                <DocSection id="ext" title="Built-in MontRS extension">
                    <p>
                        "The "
                        <span class="font-mono text-xs text-foreground">"montrs_ext"</span>
                        " module registers three ops useful for health checks and tests:"
                    </p>
                    <CommandTable rows=&[
                        ("montrs.ping", "Health check returning a pong payload."),
                        ("montrs.resource_count", "Count of resources in the shared resource table."),
                        ("montrs.sleep_ms", "Async sleep used for scheduling tests."),
                    ] />
                    <p>
                        "Explore the "
                        <a href="/packages" class="font-medium text-primary hover:underline">"package catalog"</a>
                        " for "
                        <span class="font-mono text-xs text-foreground">"montrs-runtime"</span>
                        " or read the full "
                        <a href="/docs#runtime" class="font-medium text-primary hover:underline">"documentation"</a>
                        "."
                    </p>
                </DocSection>
            </div>
        </div>
    }
}
