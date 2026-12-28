// بِسْمِ اللَّهِ الرَّحْمَنِ الرَّحِيم
// This file is part of montrs.
// Copyright (C) 2026-Present Afsall Inc.
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Small presentational building blocks shared by the website pages.

use crate::copy::CopyButton;
use leptos::prelude::*;

#[derive(Clone, Copy)]
pub enum Glyph {
    Menu,
    Close,
    ArrowRight,
    Copy,
    Check,
    Terminal,
    Book,
    Package,
    Cube,
    Cpu,
    Route,
    Flask,
    Bot,
    Layers,
    Shield,
    Search,
    ChevronRight,
    External,
    Sparkles,
    GitBranch,
    Blocks,
    Wrench,
    Code,
    Sun,
    Moon,
    Monitor,
    ChevronDown,
    Star,
    Crown,
    Flame,
    Building,
    Gem,
    Heart,
    Wind,
    Atom,
}

impl Glyph {
    pub fn svg(self) -> &'static str {
        match self {
            Glyph::Menu => "<path d=\"M4 6h16M4 12h16M4 18h16\"/>",
            Glyph::Close => "<path d=\"M6 6l12 12M18 6L6 18\"/>",
            Glyph::ArrowRight => "<path d=\"M5 12h14M13 6l6 6-6 6\"/>",
            Glyph::Copy => {
                "<rect x=\"9\" y=\"9\" width=\"11\" height=\"11\" \
                 rx=\"2\"/><path d=\"M5 15V5a2 2 0 0 1 2-2h10\"/>"
            }
            Glyph::Check => "<path d=\"M5 13l4 4L19 7\"/>",
            Glyph::Terminal => "<path d=\"M4 17l6-5-6-5M12 19h8\"/>",
            Glyph::Book => {
                "<path d=\"M4 5a2 2 0 0 1 2-2h13v16H6a2 2 0 0 0-2 \
                 2V5z\"/><path d=\"M8 7h7M8 11h7\"/>"
            }
            Glyph::Package => {
                "<path d=\"M12 3l8 4.5v9L12 21l-8-4.5v-9L12 3z\"/><path d=\"M4 \
                 7.5l8 4.5 8-4.5M12 12v9\"/>"
            }
            Glyph::Cube => {
                "<path d=\"M12 3l8 4.5v9L12 21l-8-4.5v-9L12 3z\"/><path \
                 d=\"M12 12l8-4.5M12 12L4 7.5M12 12v9\"/>"
            }
            Glyph::Cpu => {
                "<rect x=\"6\" y=\"6\" width=\"12\" height=\"12\" \
                 rx=\"2\"/><path d=\"M9 2v4M15 2v4M9 18v4M15 18v4M2 9h4M2 \
                 15h4M18 9h4M18 15h4\"/>"
            }
            Glyph::Route => {
                "<circle cx=\"6\" cy=\"19\" r=\"2\"/><circle cx=\"18\" \
                 cy=\"5\" r=\"2\"/><path d=\"M8 19h6a4 4 0 0 0 0-8H9a4 4 0 0 1 \
                 0-8h7\"/>"
            }
            Glyph::Flask => {
                "<path d=\"M9 3h6M10 3v6l-5 9a2 2 0 0 0 2 3h10a2 2 0 0 0 \
                 2-3l-5-9V3\"/><path d=\"M8 15h8\"/>"
            }
            Glyph::Bot => {
                "<rect x=\"4\" y=\"8\" width=\"16\" height=\"12\" \
                 rx=\"2\"/><path d=\"M12 8V4M8 4h8\"/><circle cx=\"9\" \
                 cy=\"14\" r=\"1\"/><circle cx=\"15\" cy=\"14\" r=\"1\"/>"
            }
            Glyph::Layers => {
                "<path d=\"M12 3l9 5-9 5-9-5 9-5z\"/><path d=\"M3 13l9 5 \
                 9-5\"/>"
            }
            Glyph::Shield => {
                "<path d=\"M12 3l7 3v6c0 4-3 7-7 9-4-2-7-5-7-9V6l7-3z\"/><path \
                 d=\"M9 12l2 2 4-4\"/>"
            }
            Glyph::Search => {
                "<circle cx=\"11\" cy=\"11\" r=\"7\"/><path d=\"M20 20l-4-4\"/>"
            }
            Glyph::ChevronRight => "<path d=\"M9 6l6 6-6 6\"/>",
            Glyph::External => {
                "<path d=\"M14 4h6v6M20 4l-9 9M10 6H6a2 2 0 0 0-2 2v10a2 2 0 0 \
                 0 2 2h10a2 2 0 0 0 2-2v-4\"/>"
            }
            Glyph::Sparkles => {
                "<path d=\"M12 3l1.8 4.6L18 9l-4.2 1.4L12 15l-1.8-4.6L6 \
                 9l4.2-1.4L12 3z\"/><path d=\"M19 15l.9 2.1L22 18l-2.1.9L19 \
                 21l-.9-2.1L16 18l2.1-.9L19 15z\"/>"
            }
            Glyph::GitBranch => {
                "<circle cx=\"6\" cy=\"5\" r=\"2\"/><circle cx=\"6\" cy=\"19\" \
                 r=\"2\"/><circle cx=\"18\" cy=\"7\" r=\"2\"/><path d=\"M6 \
                 7v10M18 9c0 4-6 3-12 6\"/>"
            }
            Glyph::Blocks => {
                "<rect x=\"3\" y=\"3\" width=\"7\" height=\"7\" \
                 rx=\"1\"/><rect x=\"14\" y=\"3\" width=\"7\" height=\"7\" \
                 rx=\"1\"/><rect x=\"3\" y=\"14\" width=\"7\" height=\"7\" \
                 rx=\"1\"/><rect x=\"14\" y=\"14\" width=\"7\" height=\"7\" \
                 rx=\"1\"/>"
            }
            Glyph::Wrench => {
                "<path d=\"M14.7 6.3a4 4 0 0 0-5.4 5.4L3 18l3 3 6.3-6.3a4 4 0 \
                 0 0 5.4-5.4l-2.6 2.6-2.4-.6-.6-2.4 2.6-2.6z\"/>"
            }
            Glyph::Code => "<path d=\"M8 6l-6 6 6 6M16 6l6 6-6 6\"/>",
            Glyph::Sun => {
                "<circle cx=\"12\" cy=\"12\" r=\"4\"/><path d=\"M12 2v2M12 \
                 20v2M4.93 4.93l1.41 1.41M17.66 17.66l1.41 1.41M2 12h2M20 \
                 12h2M4.93 19.07l1.41-1.41M17.66 6.34l1.41-1.41\"/>"
            }
            Glyph::Moon => {
                "<path d=\"M21 12.8A9 9 0 1 1 11.2 3 7 7 0 0 0 21 12.8z\"/>"
            }
            Glyph::Monitor => {
                "<rect x=\"3\" y=\"4\" width=\"18\" height=\"12\" \
                 rx=\"2\"/><path d=\"M8 20h8M12 16v4\"/>"
            }
            Glyph::ChevronDown => "<path d=\"M6 9l6 6 6-6\"/>",
            Glyph::Star => {
                "<path d=\"M12 3l2.9 5.9 6.5.9-4.7 4.6 1.1 6.5L12 17.8 6.2 \
                 20.9l1.1-6.5L2.6 9.8l6.5-.9L12 3z\"/>"
            }
            Glyph::Crown => {
                "<path d=\"M3 7l4.5 4L12 4l4.5 7L21 7l-2 12H5L3 7z\"/>"
            }
            Glyph::Flame => {
                "<path d=\"M12 3c1 3 5 4.5 5 9a5 5 0 0 1-10 0c0-2 1-3 2-4 0 \
                 1.5 1 2 2 2 0-3 1-5 1-7z\"/>"
            }
            Glyph::Building => {
                "<path d=\"M4 21V5a2 2 0 0 1 2-2h8a2 2 0 0 1 2 2v16M16 9h3a1 1 \
                 0 0 1 1 1v11M8 7h4M8 11h4M8 15h4M2 21h20\"/>"
            }
            Glyph::Gem => {
                "<path d=\"M6 3h12l4 6-10 12L2 9l4-6z\"/><path d=\"M2 9h20\"/>"
            }
            Glyph::Heart => {
                "<path d=\"M20.8 4.6a5.5 5.5 0 0 0-7.8 0L12 5.6l-1-1a5.5 5.5 0 \
                 0 0-7.8 7.8l1 1L12 21l7.8-7.6 1-1a5.5 5.5 0 0 0 0-7.8z\"/>"
            }
            Glyph::Wind => {
                "<path d=\"M3 8h11a3 3 0 1 0-3-3M3 12h15a3 3 0 1 1-3 3M3 \
                 16h7a3 3 0 1 1-3 3\"/>"
            }
            Glyph::Atom => {
                "<circle cx=\"12\" cy=\"12\" r=\"1\"/><ellipse cx=\"12\" \
                 cy=\"12\" rx=\"10\" ry=\"4\"/><ellipse cx=\"12\" cy=\"12\" \
                 rx=\"10\" ry=\"4\" transform=\"rotate(60 12 12)\"/><ellipse \
                 cx=\"12\" cy=\"12\" rx=\"10\" ry=\"4\" transform=\"rotate(120 \
                 12 12)\"/>"
            }
        }
    }
}

#[component]
pub fn Icon(
    icon: Glyph,
    #[prop(into, optional)] class: String,
) -> impl IntoView {
    let class = format!("h-4 w-4 shrink-0 {class}");
    view! {
        <svg
            xmlns="http://www.w3.org/2000/svg"
            viewBox="0 0 24 24"
            fill="none"
            stroke="currentColor"
            stroke-width="1.8"
            stroke-linecap="round"
            stroke-linejoin="round"
            class=class
            aria-hidden="true"
            inner_html=icon.svg()
        />
    }
}

#[component]
pub fn CodePanel(
    #[prop(into)] title: String,
    #[prop(into)] html: String,
    #[prop(into, optional)] copy: String,
) -> impl IntoView {
    let has_copy = !copy.is_empty();
    view! {
        <div class="code-window">
            <div class="code-window-bar">
                <span class="traffic-light traffic-light-red" />
                <span class="traffic-light traffic-light-yellow" />
                <span class="traffic-light traffic-light-green" />
                <span class="code-window-tab">{title}</span>
                {has_copy
                    .then(|| {
                        view! {
                            <span class="ml-auto">
                                <CopyButton text=copy.clone() label="Copy" />
                            </span>
                        }
                    })}
            </div>
            <pre class="code-window-body text-left" inner_html=html />
        </div>
    }
}

#[component]
pub fn PageHeader(
    #[prop(into)] eyebrow: String,
    #[prop(into)] title: String,
    #[prop(into)] lead: String,
) -> impl IntoView {
    view! {
        <header class="mb-10">
            <div class="pill mb-4">
                <span class="h-1.5 w-1.5 rounded-full bg-primary" />
                {eyebrow}
            </div>
            <h1 class="text-3xl font-bold tracking-tight sm:text-4xl">
                {title}
            </h1>
            <p class="mt-3 max-w-3xl text-base leading-7 text-muted-foreground">
                {lead}
            </p>
        </header>
    }
}

#[component]
pub fn DocSection(
    id: &'static str,
    title: &'static str,
    children: Children,
) -> impl IntoView {
    view! {
        <section
            id=id
            class="scroll-mt-24 border-t border-border/60 py-10 first:border-t-0 first:pt-0"
        >
            <h2 class="text-2xl font-bold tracking-tight">{title}</h2>
            <div class="mt-4 space-y-4 text-sm leading-7 text-muted-foreground">
                {children()}
            </div>
        </section>
    }
}

#[component]
pub fn CommandTable(
    rows: &'static [(&'static str, &'static str)],
) -> impl IntoView {
    view! {
        <div class="overflow-x-auto rounded-xl border border-border">
            <table class="w-full min-w-[520px] text-left text-sm">
                <tbody>
                    {rows
                        .iter()
                        .map(|(cmd, desc)| {
                            view! {
                                <tr class="border-b border-border/60 last:border-b-0">
                                    <td class="w-64 whitespace-nowrap px-4 py-2.5 align-top font-mono text-xs text-foreground">
                                        {*cmd}
                                    </td>
                                    <td class="px-4 py-2.5 align-top text-muted-foreground">
                                        {*desc}
                                    </td>
                                </tr>
                            }
                        })
                        .collect::<Vec<_>>()}
                </tbody>
            </table>
        </div>
    }
}
