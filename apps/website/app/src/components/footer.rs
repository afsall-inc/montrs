// بِسْمِ اللَّهِ الرَّحْمَنِ الرَّحِيم
// This file is part of montrs.
// Copyright (C) 2026-Present Afsall Inc.
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Site footer.

use leptos::prelude::*;

const LINKS: &[(&str, &[(&str, &str)])] = &[
    (
        "Product",
        &[
            ("Documentation", "/docs"),
            ("Packages", "/packages"),
            ("3D Demos", "/demos"),
            ("Templates", "/templates"),
        ],
    ),
    (
        "Guides",
        &[
            ("Foundations", "/foundations"),
            ("Router", "/router"),
            ("CLI", "/cli"),
            ("Testing", "/testing"),
            ("Runtime", "/runtime"),
        ],
    ),
    (
        "More",
        &[
            ("AI Kit & MCP", "/ai"),
            ("Auth", "/auth"),
            ("3D & CAD", "/modeling"),
            ("UI & Experience", "/ui"),
        ],
    ),
];

#[component]
pub fn SiteFooter() -> impl IntoView {
    view! {
        <footer class="mt-20 border-t border-border/70">
            <div class="page-container grid gap-10 py-12 md:grid-cols-[1.4fr_2fr]">
                <div>
                    <div class="flex items-center gap-2 text-base font-bold">
                        <img
                            src="/logo-64.png"
                            alt="MontRS logo"
                            class="h-6 w-6 rounded"
                        />
                        "MontRS"
                    </div>
                    <p class="mt-3 max-w-sm text-sm leading-6 text-muted-foreground">
                        "The deterministic, full-stack framework for Rust. Web, desktop, and mobile from one AppSpec."
                    </p>
                    <p class="mt-4 text-xs text-muted-foreground">
                        "Apache-2.0 OR MIT · © 2026-Present Afsall Inc."
                    </p>
                </div>
                <div class="grid grid-cols-2 gap-8 sm:grid-cols-3">
                    {LINKS
                        .iter()
                        .map(|(title, links)| {
                            view! {
                                <div>
                                    <p class="text-xs font-semibold uppercase tracking-wide text-foreground">
                                        {*title}
                                    </p>
                                    <ul class="mt-3 space-y-2 text-sm">
                                        {links
                                            .iter()
                                            .map(|(label, href)| {
                                                view! {
                                                    <li>
                                                        <a
                                                            href=*href
                                                            class="text-muted-foreground transition-colors hover:text-foreground"
                                                        >
                                                            {*label}
                                                        </a>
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
            </div>
            <div class="border-t border-border/60">
                <div class="page-container flex flex-wrap items-center justify-between gap-2 py-4 text-xs text-muted-foreground">
                    <span>"Built with MontRS."</span>
                    <a
                        href="https://github.com/afsall-inc/montrs"
                        target="_blank"
                        rel="noopener noreferrer"
                        class="hover:text-foreground"
                    >
                        "github.com/afsall-inc/montrs"
                    </a>
                </div>
            </div>
        </footer>
    }
}
