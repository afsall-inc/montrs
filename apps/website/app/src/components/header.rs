// بِسْمِ اللَّهِ الرَّحْمَنِ الرَّحِيم
// This file is part of montrs.
// Copyright (C) 2026-Present Afsall Inc.
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Site header with primary navigation.

use crate::components::{Glyph, Icon, NavLink};
use leptos::prelude::*;

const NAV: &[(&str, &str)] = &[
    ("Home", "/"),
    ("Docs", "/docs"),
    ("Packages", "/packages"),
    ("Demos", "/demos"),
];

#[component]
pub fn SiteHeader() -> impl IntoView {
    let mobile_open = RwSignal::new(false);
    view! {
        <header class="sticky top-0 z-50 border-b border-border/70 bg-background/80 backdrop-blur-xl">
            <div class="page-container flex h-14 items-center gap-3">
                <NavLink
                    href="/"
                    class="flex shrink-0 items-center gap-2 text-base font-bold"
                >
                    <img
                        src="/logo-64.png"
                        alt="MontRS logo"
                        class="h-6 w-6 rounded"
                    />
                    "MontRS"
                </NavLink>

                <nav
                    class="site-nav hidden items-center gap-1 text-sm md:flex"
                    aria-label="Main"
                >
                    {NAV.iter()
                        .map(|(label, href)| {
                            view! {
                                <NavLink
                                    href=*href
                                    class="rounded-md px-3 py-1.5 text-muted-foreground transition-colors hover:bg-accent hover:text-foreground"
                                >
                                    {*label}
                                </NavLink>
                            }
                        })
                        .collect::<Vec<_>>()}
                </nav>

                <div class="ml-auto flex items-center gap-2">
                    <span class="hidden rounded-full border border-border px-2.5 py-1 font-mono text-[11px] text-muted-foreground sm:inline-flex">
                        "v0.1.0"
                    </span>
                    <a
                        href="https://github.com/afsall-inc/montrs"
                        target="_blank"
                        rel="noopener noreferrer"
                        class="hidden h-8 items-center gap-1.5 rounded-md border border-border px-3 text-xs font-medium text-muted-foreground transition-colors hover:bg-accent hover:text-foreground sm:inline-flex"
                    >
                        <Icon icon=Glyph::GitBranch class="h-3.5 w-3.5" />
                        "GitHub"
                    </a>
                    <button
                        type="button"
                        class="inline-flex h-8 w-8 items-center justify-center rounded-md border border-border text-muted-foreground md:hidden"
                        aria-label="Toggle navigation"
                        on:click=move |_| {
                            mobile_open.update(|open| *open = !*open);
                        }
                    >
                        <Icon icon=Glyph::Menu class="h-4 w-4" />
                    </button>
                </div>
            </div>

            <Show when=move || mobile_open.get()>
                <nav
                    class="border-t border-border/70 bg-background md:hidden"
                    aria-label="Mobile"
                >
                    <div class="page-container flex flex-col py-2">
                        {NAV.iter()
                            .map(|(label, href)| {
                                view! {
                                    <a
                                        href=*href
                                        class="rounded-md px-3 py-2 text-sm text-muted-foreground hover:bg-accent hover:text-foreground"
                                        on:click=move |_| mobile_open.set(false)
                                    >
                                        {*label}
                                    </a>
                                }
                            })
                            .collect::<Vec<_>>()}
                    </div>
                </nav>
            </Show>
        </header>
    }
}
