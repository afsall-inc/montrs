// بِسْمِ اللَّهِ الرَّحْمَنِ الرَّحِيم
// This file is part of montrs.
// Copyright (C) 2026-Present Afsall Inc.
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Site header with primary navigation, UI and Framework dropdowns, and the
//! theme cycle button.

use crate::components::{Glyph, Icon, NavLink};
use leptos::prelude::*;
use montrs_ui::prelude::*;

const NAV: &[(&str, &str)] = &[("Packages", "/packages"), ("Demos", "/demos")];

const UI_LINKS: &[(&str, &str, &str)] = &[
    (
        "Overview",
        "/ui",
        "Components, blocks, icons, motion, and themes",
    ),
    (
        "Components",
        "/ui/components",
        "91 shadcn-inspired components with live demos",
    ),
    (
        "Blocks",
        "/ui/blocks",
        "Pre-built sections from real MontRS Plates",
    ),
    (
        "Icons",
        "/ui/icons",
        "22,000+ icons across 9 collections, searchable",
    ),
    (
        "Motion",
        "/ui/motion",
        "Springs, tweens, keyframes, and gestures",
    ),
    (
        "Themes",
        "/ui/themes",
        "Theme presets, custom primaries, and radius control",
    ),
    (
        "Backgrounds",
        "/ui/backgrounds",
        "Dot grids, glows, grids, and gradients",
    ),
];

const FRAMEWORK_LINKS: &[(&str, &str, &str)] = &[
    (
        "Foundations",
        "/foundations",
        "AppSpec, plates, and the project contract",
    ),
    ("Router", "/router", "Unified routes, loaders, and actions"),
    ("CLI", "/cli", "Commands, flags, and CI order"),
    ("Testing", "/testing", "Unit, integration, and E2E tests"),
    ("Runtime", "/runtime", "Ops, extensions, and event loop"),
    ("AI Kit & MCP", "/ai", "Snapshots, errors, and MCP tools"),
    ("Auth", "/auth", "Sessions, OAuth, 2FA, and RBAC"),
    (
        "3D & CAD",
        "/modeling",
        "Pipe language, booleans, and exports",
    ),
    (
        "UI & Experience",
        "/ui",
        "Components, icons, motion, and i18n",
    ),
    (
        "Templates",
        "/templates",
        "Project scaffolds for every target",
    ),
];

#[component]
fn NavMenu(
    label: &'static str,
    links: &'static [(&'static str, &'static str, &'static str)],
) -> impl IntoView {
    let open = RwSignal::new(false);
    view! {
        <div class="relative">
            <button
                type="button"
                class="inline-flex items-center gap-1 rounded-md px-3 py-1.5 text-muted-foreground transition-colors hover:bg-accent hover:text-foreground"
                aria-haspopup="true"
                aria-expanded=move || open.get().to_string()
                on:click=move |_| open.update(|o| *o = !*o)
            >
                {label}
                <Icon icon=Glyph::ChevronDown class="h-3.5 w-3.5" />
            </button>
            <Show when=move || open.get()>
                <div
                    class="fixed inset-0 z-40"
                    on:click=move |_| open.set(false)
                ></div>
                <div class="absolute left-0 top-full z-50 mt-2 w-[min(36rem,calc(100vw-2rem))] rounded-xl border border-border bg-popover p-2 shadow-xl">
                    <div class="grid grid-cols-2 gap-1">
                        {links
                            .iter()
                            .map(|(label, href, desc)| {
                                view! {
                                    <div on:click=move |_| open.set(false)>
                                        <NavLink
                                            href=*href
                                            class="block rounded-lg px-3 py-2 transition-colors hover:bg-accent"
                                        >
                                            <span class="block text-sm font-medium text-foreground">
                                                {*label}
                                            </span>
                                            <span class="mt-0.5 block text-xs text-muted-foreground">
                                                {*desc}
                                            </span>
                                        </NavLink>
                                    </div>
                                }
                            })
                            .collect::<Vec<_>>()}
                    </div>
                </div>
            </Show>
        </div>
    }
}

#[component]
pub fn SiteHeader() -> impl IntoView {
    let mobile_open = RwSignal::new(false);
    let theme = use_theme();

    let theme_label = move || match theme.get() {
        ThemeMode::Light => "Light",
        ThemeMode::Dark => "Dark",
        ThemeMode::System => "System",
    };
    let cycle_theme = move |_| {
        theme.update(|t| {
            *t = match t {
                ThemeMode::System => ThemeMode::Light,
                ThemeMode::Light => ThemeMode::Dark,
                ThemeMode::Dark => ThemeMode::System,
            }
        });
    };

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
                    class="site-nav hidden items-center gap-0.5 text-sm md:flex"
                    aria-label="Main"
                >
                    <NavMenu label="UI" links=UI_LINKS />
                    <NavLink
                        href="/docs"
                        class="rounded-md px-3 py-1.5 text-muted-foreground transition-colors hover:bg-accent hover:text-foreground"
                    >
                        "Docs"
                    </NavLink>
                    <NavMenu label="Framework" links=FRAMEWORK_LINKS />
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
                    <span class="hidden rounded-full border border-border px-2.5 py-1 font-mono text-[11px] text-muted-foreground lg:inline-flex">
                        "v0.1.0"
                    </span>
                    <button
                        type="button"
                        class="inline-flex h-8 w-8 items-center justify-center rounded-md border border-border text-muted-foreground transition-colors hover:bg-accent hover:text-foreground"
                        aria-label=move || {
                            format!("Theme: {} (click to cycle)", theme_label())
                        }
                        title=move || {
                            format!("Theme: {} (click to cycle)", theme_label())
                        }
                        on:click=cycle_theme
                    >
                        {move || match theme.get() {
                            ThemeMode::Light => {
                                view! { <Icon icon=Glyph::Sun class="h-4 w-4" /> }
                                    .into_any()
                            }
                            ThemeMode::Dark => {
                                view! { <Icon icon=Glyph::Moon class="h-4 w-4" /> }
                                    .into_any()
                            }
                            ThemeMode::System => {
                                view! { <Icon icon=Glyph::Monitor class="h-4 w-4" /> }
                                    .into_any()
                            }
                        }}
                    </button>
                    <GithubStars />
                    <button
                        type="button"
                        class="inline-flex h-8 w-8 items-center justify-center rounded-md border border-border text-muted-foreground md:hidden"
                        aria-label="Toggle navigation"
                        on:click=move |_| {
                            mobile_open.update(|open| *open = !*open);
                        }
                    >
                        <Show
                            when=move || mobile_open.get()
                            fallback=|| {
                                view! { <Icon icon=Glyph::Menu class="h-4 w-4" /> }
                            }
                        >
                            <Icon icon=Glyph::Close class="h-4 w-4" />
                        </Show>
                    </button>
                </div>
            </div>

            <Show when=move || mobile_open.get()>
                <nav
                    class="max-h-[calc(100vh-3.5rem)] overflow-y-auto border-t border-border/70 bg-background md:hidden"
                    aria-label="Mobile"
                >
                    <div class="page-container flex flex-col py-2">
                        {[
                            ("Home", "/"),
                            ("Docs", "/docs"),
                            ("Packages", "/packages"),
                            ("Demos", "/demos"),
                        ]
                            .into_iter()
                            .map(|(label, href)| {
                                view! {
                                    <a
                                        href=href
                                        class="rounded-md px-3 py-2 text-sm text-muted-foreground hover:bg-accent hover:text-foreground"
                                        on:click=move |_| mobile_open.set(false)
                                    >
                                        {label}
                                    </a>
                                }
                            })
                            .collect::<Vec<_>>()}
                        <p class="px-3 pb-1 pt-3 text-[11px] font-semibold uppercase tracking-wide text-muted-foreground">
                            "UI"
                        </p>
                        <div class="grid grid-cols-2 gap-1">
                            {UI_LINKS
                                .iter()
                                .map(|(label, href, _)| {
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
                        <p class="px-3 pb-1 pt-3 text-[11px] font-semibold uppercase tracking-wide text-muted-foreground">
                            "Framework"
                        </p>
                        <div class="grid grid-cols-2 gap-1">
                            {FRAMEWORK_LINKS
                                .iter()
                                .map(|(label, href, _)| {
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
                    </div>
                </nav>
            </Show>
        </header>
    }
}

/// GitHub Star badge with a live star count fetched from the GitHub API
/// (client-side only; renders a plain "Star" link while SSR / fetching).
#[component]
fn GithubStars() -> impl IntoView {
    const REPO: &str = "https://github.com/afsall-inc/montrs";
    #[allow(dead_code)] // only referenced in the wasm32 fetch block
    const API: &str = "https://api.github.com/repos/afsall-inc/montrs";
    let stars = RwSignal::new(None::<u32>);

    #[cfg(target_arch = "wasm32")]
    {
        let fetched = RwSignal::new(false);
        let s = stars;
        Effect::new(move |_| {
            if fetched.get_untracked() {
                return;
            }
            fetched.set(true);
            // Show a cached count immediately so a rate-limited first load
            // still displays the last known value.
            if let Some(window) = web_sys::window()
                && let Ok(Some(raw)) = window.local_storage()
                && let Ok(Some(cached)) = raw.get_item("montrs-stars")
                && let Ok(n) = cached.parse::<u32>()
            {
                s.set(Some(n));
            }
            leptos::task::spawn_local(async move {
                use wasm_bindgen::JsCast;
                use wasm_bindgen_futures::JsFuture;
                let Some(window) = web_sys::window() else {
                    return;
                };
                let Ok(resp) = JsFuture::from(window.fetch_with_str(API)).await
                else {
                    return;
                };
                let Ok(resp) = resp.dyn_into::<web_sys::Response>() else {
                    return;
                };
                if !resp.ok() {
                    return; // rate-limited / transient - keep cached value
                }
                let Ok(text) = resp.text() else {
                    return;
                };
                let Ok(text) = JsFuture::from(text).await else {
                    return;
                };
                let Some(text) = text.as_string() else {
                    return;
                };
                let Ok(json) = serde_json::from_str::<serde_json::Value>(&text)
                else {
                    return;
                };
                let n = json
                    .get("stargazers_count")
                    .and_then(|v| v.as_u64())
                    .unwrap_or(0) as u32;
                if n > 0 {
                    s.set(Some(n));
                    if let Ok(Some(storage)) = window.local_storage() {
                        let _ =
                            storage.set_item("montrs-stars", &n.to_string());
                    }
                }
            });
        });
    }

    let label = move || match stars.get() {
        Some(n) if n > 0 => format!("Star - {}", format_count(n)),
        _ => "Star".to_string(),
    };

    view! {
        <a
            href=REPO
            target="_blank"
            rel="noopener noreferrer"
            class="hidden h-8 items-center gap-1.5 rounded-md border border-border px-2.5 text-xs font-medium text-muted-foreground transition-colors hover:bg-accent hover:text-foreground sm:inline-flex"
            aria-label="Star MontRS on GitHub"
        >
            <Icon icon=Glyph::Star class="h-3.5 w-3.5" />
            {label}
        </a>
    }
}

fn format_count(n: u32) -> String {
    if n >= 1_000 {
        let k = n as f64 / 1_000.0;
        if k >= 10.0 {
            format!("{:.0}k", k)
        } else {
            format!("{:.1}k", k)
        }
    } else {
        n.to_string()
    }
}
