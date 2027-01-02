// بِسْمِ اللَّهِ الرَّحْمَنِ الرَّحِيم
// This file is part of montrs.
// Copyright (C) 2026-Present Afsall Inc.
// SPDX-License-Identifier: Apache-2.0 OR MIT
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
// http://www.apache.org/licenses/LICENSE-2.0
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.
// Alternatively, this file is available under the MIT License:
// Permission is hereby granted, free of charge, to any person obtaining a copy
// of this software and associated documentation files (the "Software"), to deal
// in the Software without restriction, including without limitation the rights
// to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
// copies of the Software, and to permit persons to whom the Software is
// furnished to do so, subject to the following conditions:
// The above copyright notice and this permission notice shall be included in all
// copies or substantial portions of the Software.
// THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
// IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
// FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
// AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
// LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
// OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
// SOFTWARE.

use crate::{
    copy::CopyButton,
    demos_data::{DEMOS, DemoData, PELICAN},
    gallery_data::{GalleryItem, RETINA, SIM},
    highlight::{highlight_pipe, highlight_rust, strip_license},
};
use leptos::prelude::*;

fn render_gallery_card(item: &'static GalleryItem) -> impl IntoView {
    let title = item.title;
    let category = item.category;
    let summary = item.summary;
    let tag = item.tag;
    let preview = item.preview;
    let slug = item.slug;
    let mesh = format!(
        "/demos/meshes/{}",
        preview
            .trim_start_matches("/demos/")
            .replace(".png", ".m3d")
    );
    view! {
        <article class="showcase-card flex flex-col overflow-hidden">
            <div class="demo-viewer relative aspect-[3/2] overflow-hidden border-b border-border/60 bg-muted/30">
                <img
                    src=preview
                    alt=format!("{title} render")
                    class="demo-preview absolute inset-0 h-full w-full object-cover"
                    loading="lazy"
                    decoding="async"
                />
                <div
                    class="absolute inset-0"
                    data-3d-viewer="true"
                    data-scene="file"
                    data-src=mesh
                    data-slug=slug
                ></div>
            </div>
            <div class="flex flex-1 flex-col p-4">
                <div class="flex flex-wrap items-start justify-between gap-2">
                    <div>
                        <h3 class="text-base font-semibold">{title}</h3>
                        <p class="font-mono text-xs text-primary">{slug}</p>
                    </div>
                    <div class="flex items-center gap-1">
                        <span class="rounded-full border border-primary/40 bg-primary/10 px-2 py-0.5 text-[10px] uppercase tracking-wide text-primary">
                            "Live 3D"
                        </span>
                        <span class="rounded-full border border-border px-2 py-0.5 text-[10px] uppercase tracking-wide text-muted-foreground">
                            {category}
                        </span>
                    </div>
                </div>
                <p class="mt-2 text-sm text-muted-foreground">{summary}</p>
                <p class="mt-3 font-mono text-[11px] text-muted-foreground/80">
                    {tag}
                </p>
            </div>
        </article>
    }
}

fn format_bytes(bytes: usize) -> String {
    if bytes >= 1024 * 1024 {
        format!("{:.2} MB", bytes as f64 / (1024.0 * 1024.0))
    } else if bytes >= 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else {
        format!("{bytes} B")
    }
}

fn format_volume(volume: f64) -> String {
    if volume >= 100.0 {
        format!("{volume:.1}")
    } else {
        format!("{volume:.3}")
    }
}

fn stat_chip(label: &'static str, value: String) -> impl IntoView {
    view! {
        <span class="inline-flex items-baseline gap-1 rounded-md border border-border/60 bg-muted/40 px-2 py-1 font-mono">
            <span class="text-[10px] uppercase tracking-wide text-muted-foreground">
                {label}
            </span>
            <span class="text-foreground">{value}</span>
        </span>
    }
}

fn render_demo_card(demo: &'static DemoData) -> impl IntoView {
    let id = demo.id;
    let title = demo.title;
    let category = demo.category;
    let summary = demo.summary;
    let language = demo.language;
    let source = demo.source;
    let source_html = highlight_pipe(source);
    let preview = demo.preview;
    let vertices = demo.vertices;
    let faces = demo.faces;
    let volume = demo.volume;
    let stl_bytes = demo.stl_bytes;
    let glb_bytes = demo.glb_bytes;
    let step_bytes = demo.step_bytes;

    view! {
        <article class="showcase-card flex flex-col overflow-hidden">
            <div class="demo-viewer relative aspect-[3/2] overflow-hidden border-b border-border/60 bg-[radial-gradient(circle_at_50%_25%,rgba(59,130,246,0.16),transparent_65%)]">
                <img
                    src=preview
                    alt=format!("{} 3D preview", demo.title)
                    class="demo-preview absolute inset-0 h-full w-full object-contain p-3"
                    loading="lazy"
                    decoding="async"
                />
                <div
                    class="absolute inset-0"
                    data-3d-viewer="true"
                    data-src=format!("/demos/{}.json", id)
                ></div>
            </div>
            <div class="flex flex-1 flex-col p-5">
                <div class="flex flex-wrap items-start justify-between gap-2">
                    <div>
                        <h2 class="text-lg font-semibold">{title}</h2>
                        <p class="font-mono text-xs text-primary">{id}</p>
                    </div>
                    <span class="rounded-full border border-border px-2 py-0.5 text-[10px] uppercase tracking-wide text-muted-foreground">
                        {category}
                    </span>
                </div>
                <p class="mt-3 text-sm text-muted-foreground">{summary}</p>
                <div class="mt-4 flex flex-wrap gap-1.5 text-[11px]">
                    {stat_chip("verts", vertices.to_string())}
                    {stat_chip("faces", faces.to_string())}
                    {stat_chip("volume", format_volume(volume))}
                </div>
                <div class="mt-3 flex flex-wrap gap-1.5 text-[11px] text-muted-foreground">
                    <span class="rounded-md border border-border/60 px-2 py-1 font-mono">
                        "STL " {format_bytes(stl_bytes)}
                    </span>
                    <span class="rounded-md border border-border/60 px-2 py-1 font-mono">
                        "GLB " {format_bytes(glb_bytes)}
                    </span>
                    <span class="rounded-md border border-border/60 px-2 py-1 font-mono">
                        "STEP " {format_bytes(step_bytes)}
                    </span>
                </div>
                <div class="code-window mt-4">
                    <div class="code-window-bar">
                        <span class="traffic-light traffic-light-red" />
                        <span class="traffic-light traffic-light-yellow" />
                        <span class="traffic-light traffic-light-green" />
                        <span class="code-window-tab">{language}</span>
                        <span class="ml-auto">
                            <CopyButton text=source.to_string() label="Copy" />
                        </span>
                    </div>
                    <pre
                        class="code-window-body text-left text-[11px] leading-relaxed"
                        inner_html=source_html
                    />
                </div>
            </div>
        </article>
    }
}

fn render_pelican_card() -> impl IntoView {
    let code_tab = RwSignal::new("pipe".to_string());
    let pipe_source = PELICAN.pipe.to_string();
    let rust_source = strip_license(PELICAN.rust).to_string();
    let pipe_html = highlight_pipe(&pipe_source);
    let rust_html = highlight_rust(&rust_source);

    view! {
        <article class="showcase-card mb-10 overflow-hidden">
            <div class="demo-viewer relative aspect-video overflow-hidden border-b border-border/60 bg-[radial-gradient(circle_at_50%_25%,rgba(34,211,238,0.18),transparent_65%)]">
                <div class="viewer-fallback absolute inset-0 flex flex-col items-center justify-center gap-2 text-xs text-muted-foreground">
                    <span class="font-mono text-primary">"3D scene"</span>
                    <span>"Pelican riding a bike — loading WebGL…"</span>
                </div>
                <div
                    class="absolute inset-0"
                    data-3d-viewer="true"
                    data-scene="pelican"
                ></div>
            </div>
            <div class="flex flex-col gap-2 p-5">
                <div class="flex flex-wrap items-center justify-between gap-2">
                    <div>
                        <h2 class="text-xl font-semibold">"Pelican Riding a Bike"</h2>
                        <p class="font-mono text-xs text-primary">"pelican_on_bike"</p>
                    </div>
                    <span class="rounded-full border border-primary/40 bg-primary/10 px-2 py-0.5 text-[10px] uppercase tracking-wide text-primary">
                        "Interactive 3D video"
                    </span>
                </div>
                <p class="max-w-3xl text-sm text-muted-foreground">
                    "A procedurally animated 3D scene: a pelican pedals a bicycle with "
                    "spinning wheels, moving legs, a bobbing body, and a moving road. "
                    "Drag to orbit, right-drag to pan, wheel to zoom, or use arrows/WASD. "
                    "Press Record video to capture a WebM clip."
                </p>
                <div class="mt-3 flex flex-wrap items-center gap-2">
                    <button
                        type="button"
                        class=move || {
                            if code_tab.get() == "pipe" {
                                "rounded-md bg-primary px-3 py-1.5 text-xs font-semibold text-primary-foreground"
                            } else {
                                "rounded-md border border-border px-3 py-1.5 text-xs text-muted-foreground hover:bg-accent hover:text-foreground"
                            }
                        }
                        on:click=move |_| code_tab.set("pipe".to_string())
                    >"Pipe"</button>
                    <button
                        type="button"
                        class=move || {
                            if code_tab.get() == "rust" {
                                "rounded-md bg-primary px-3 py-1.5 text-xs font-semibold text-primary-foreground"
                            } else {
                                "rounded-md border border-border px-3 py-1.5 text-xs text-muted-foreground hover:bg-accent hover:text-foreground"
                            }
                        }
                        on:click=move |_| code_tab.set("rust".to_string())
                    >"MontRS Rust"</button>
                    <span class="text-[11px] text-muted-foreground">
                        "The animated viewer adds transforms; the code shows the static scene construction."
                    </span>
                </div>
                // Both panels stay in the DOM (and in the SSR HTML) so the code
                // is readable without hydration; the tab only toggles visibility.
                <div class=move || {
                    if code_tab.get() == "pipe" {
                        "code-window mt-3"
                    } else {
                        "hidden"
                    }
                }>
                    <div class="code-window-bar">
                        <span class="traffic-light traffic-light-red" />
                        <span class="traffic-light traffic-light-yellow" />
                        <span class="traffic-light traffic-light-green" />
                        <span class="code-window-tab">"Pipe"</span>
                        <span class="ml-auto">
                            <CopyButton text=pipe_source.clone() label="Copy" />
                        </span>
                    </div>
                    <pre class="code-window-body text-left text-[11px] leading-relaxed" inner_html=pipe_html.clone() />
                </div>
                <div class=move || {
                    if code_tab.get() == "rust" {
                        "code-window mt-3"
                    } else {
                        "hidden"
                    }
                }>
                    <div class="code-window-bar">
                        <span class="traffic-light traffic-light-red" />
                        <span class="traffic-light traffic-light-yellow" />
                        <span class="traffic-light traffic-light-green" />
                        <span class="code-window-tab">"Rust"</span>
                        <span class="ml-auto">
                            <CopyButton text=rust_source.clone() label="Copy" />
                        </span>
                    </div>
                    <pre class="code-window-body text-left text-[11px] leading-relaxed" inner_html=rust_html.clone() />
                </div>
            </div>
        </article>
    }
}

#[component]
pub fn Demos() -> impl IntoView {
    let filter = RwSignal::new("All".to_string());
    let groups = ["All", "Boolean", "Assembly", "Organic"];
    let cards = DEMOS
        .iter()
        .map(|demo| {
            let category = demo.category;
            let card = render_demo_card(demo);
            view! {
                <div class=move || {
                    let current = filter.get();
                    if current == "All" || current == category {
                        "flex"
                    } else {
                        "hidden"
                    }
                }>{card}</div>
            }
        })
        .collect::<Vec<_>>();

    view! {
        <div class="page-container py-12">
            <div class="mb-10">
                <div class="mb-3 inline-flex items-center gap-2 rounded-full border border-border px-3 py-1 text-[11px] text-muted-foreground">
                    <span class="h-1.5 w-1.5 rounded-full bg-primary" />
                    "Parametric 3D modeling demos"
                </div>
                <h1 class="text-3xl font-bold tracking-tight">"3D Demos"</h1>
                <p class="mt-3 max-w-3xl text-muted-foreground">
                    "Eight hard-surface, assembly, and organic modeling examples — "
                    "built, analysed, and exported with MontRS's pure-Rust geometry stack: "
                    <span class="font-mono text-xs text-foreground">
                        "montrs-lang"
                    </span>
                    ", "
                    <span class="font-mono text-xs text-foreground">
                        "montrs-modeling"
                    </span>
                    ", "
                    <span class="font-mono text-xs text-foreground">
                        "montrs-cad"
                    </span>
                    " and "
                    <span class="font-mono text-xs text-foreground">"montrs-print"</span>
                    "."
                </p>
                <p class="mt-2 max-w-3xl text-xs text-muted-foreground">
                    "Each preview is a live WebGL object you can orbit, pan, zoom, and spin. "
                    "Drag, use the mouse wheel, or focus the canvas and use arrows/WASD; the SVG "
                    "is only a no-WebGL fallback. Stats and export sizes are recomputed from the "
                    "geometry produced by the script shown on each card."
                </p>
                <p class="mt-2 max-w-3xl text-xs text-muted-foreground">
                    "The path-traced gallery below is interactive too: every card runs its scene "
                    "as a real-time 3D viewer with a turntable animation, Pause and Record video "
                    "(WebM) controls. The still image is the loading poster and the no-WebGL "
                    "fallback; drag to orbit, wheel to zoom, right-drag to pan."
                </p>
            </div>

            {render_pelican_card()}

            <section class="mb-14">
                <div class="mb-4 flex flex-wrap items-end justify-between gap-2">
                    <div>
                        <h2 class="text-2xl font-bold tracking-tight">
                            "Retina scenes, path traced in pure Rust"
                        </h2>
                        <p class="mt-2 max-w-3xl text-sm text-muted-foreground">
                            "Thirteen procedural scenes built from primitives: the live viewer "
                            "shades them in real time, while "
                            <span class="font-mono text-xs text-foreground">"montrs-3d"</span>
                            "'s CPU reference path tracer renders the poster still with coat, sheen, thin-film and anisotropic materials, hair and fur, mirrors and glass."
                        </p>
                    </div>
                    <span class="rounded-full border border-border px-3 py-1 text-[11px] text-muted-foreground">
                        "13 scenes"
                    </span>
                </div>
                <div class="grid grid-cols-1 gap-5 sm:grid-cols-2 lg:grid-cols-3">
                    {RETINA.iter().map(render_gallery_card).collect::<Vec<_>>()}
                </div>
            </section>

            <section class="mb-14">
                <div class="mb-4 flex flex-wrap items-end justify-between gap-2">
                    <div>
                        <h2 class="text-2xl font-bold tracking-tight">
                            "Physics and fluids, simulated in pure Rust"
                        </h2>
                        <p class="mt-2 max-w-3xl text-sm text-muted-foreground">
                            "Twelve deterministic solvers from "
                            <span class="font-mono text-xs text-foreground">"montrs-physics"</span>
                            " and "
                            <span class="font-mono text-xs text-foreground">"montrs-fluid"</span>
                            " — XPBD cloth, glass fracture, Cosserat hair, procedural trees, MPM snow, sand, soft bodies, particle liquid, FFT ocean, fire and smoke — shown as live orbitable 3D scenes with path-traced poster stills."
                        </p>
                    </div>
                    <span class="rounded-full border border-border px-3 py-1 text-[11px] text-muted-foreground">
                        "12 simulations"
                    </span>
                </div>
                <div class="grid grid-cols-1 gap-5 sm:grid-cols-2 lg:grid-cols-3">
                    {SIM.iter().map(render_gallery_card).collect::<Vec<_>>()}
                </div>
            </section>

            <div class="mb-6 flex flex-wrap gap-2">
                {groups
                    .into_iter()
                    .map(|g| {
                        let value = g.to_string();
                        let set_value = value.clone();
                        let set_filter = filter;
                        view! {
                            <button
                                type="button"
                                class=move || {
                                    let base = "rounded-full border px-4 py-1.5 text-sm font-medium transition-colors";
                                    if set_filter.get() == value {
                                        format!("{base} border-primary bg-primary/10 text-primary")
                                    } else {
                                        format!("{base} border-border text-muted-foreground hover:bg-accent hover:text-foreground")
                                    }
                                }
                                on:click=move |_| set_filter.set(set_value.clone())
                            >
                                {g}
                            </button>
                        }
                    })
                    .collect::<Vec<_>>()}
            </div>

            <div class="grid grid-cols-1 gap-5 lg:grid-cols-2">
                {cards}
            </div>

            <div class="mt-10 rounded-xl border border-border/60 bg-card/50 p-5 text-xs text-muted-foreground">
                <p>
                    "Each example is defined by a compact script or profile and runs through the same pipeline: "
                    <span class="font-mono text-foreground">"evaluate → mesh → analyse → export"</span>
                    " (STL, GLB, STEP). Try the pipeline from the "
                    <span class="font-mono text-foreground">"montrs-wasm"</span>
                    " bindings ("
                    <span class="font-mono text-foreground">"eval_pipe"</span>
                    ", "
                    <span class="font-mono text-foreground">"eval_pipe_export"</span>
                    ")."
                </p>
            </div>
        </div>
    }
}
