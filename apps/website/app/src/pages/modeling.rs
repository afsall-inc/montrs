// بِسْمِ اللَّهِ الرَّحْمَنِ الرَّحِيم
// This file is part of montrs.
// Copyright (C) 2026-Present Afsall Inc.
// SPDX-License-Identifier: Apache-2.0 OR MIT

use crate::{
    components::{CodePanel, CommandTable, DocSection, PageHeader},
    content::*,
    highlight::highlight_pipe,
};
use leptos::prelude::*;

#[component]
pub fn Modeling() -> impl IntoView {
    view! {
        <div class="page-container py-12">
            <PageHeader
                eyebrow="Geometry"
                title="3D & CAD"
                lead="A pure-Rust geometry stack alongside the framework: a polyhedral mesh kernel with booleans, a declarative pipe language, CAD helpers, print preparation, and WASM bindings."
            />

            <div class="mb-10 grid gap-3 sm:grid-cols-2 lg:grid-cols-3">
                {[
                    ("Polyhedral kernel", "Double-precision meshes, primitives, booleans, selectors, extrude, bevel, solidify, sections."),
                    ("Pipe language", "Scriptable modeling: primitives, cuts/unions, transforms, asserts, sections, conditionals."),
                    ("CAD interchange", "2D profiles, extrusion, revolve, DXF/SVG I/O, and STEP AP214 faceted B-Rep."),
                    ("Print preparation", "Print analysis, DFM checks, and STL/OBJ/GLB/3MF export."),
                    ("WASM bindings", "eval_pipe, transactional sessions, export, DFM, and CAD bridges for the browser."),
                    ("Demos", "Eight generated models with scripts, stats, and interactive WebGL previews, plus a procedural pelican-on-bike 3D video scene."),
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
                <DocSection id="stack" title="Package stack">
                    <CommandTable rows=&[
                        ("montrs-modeling", "Mesh data model, primitives, booleans, selectors, extrude/bevel/solidify, repair, preview, export."),
                        ("montrs-lang", "Pipe language: primitives, cuts/unions, transforms, sections, asserts, conditionals."),
                        ("montrs-cad", "2D profiles, extrusion, revolve, DXF/SVG I/O, STEP AP214 faceted B-Rep."),
                        ("montrs-print", "Print analysis, DFM report, STL/OBJ/GLB/3MF export."),
                        ("montrs-wasm", "wasm-bindgen bindings: eval_pipe, sessions, export, DFM, CAD bridges."),
                        ("montrs-showcase", "The demo models and website data generator."),
                    ] />
                </DocSection>

                <DocSection id="pipe" title="The pipe language">
                    <p>
                        "Build models by chaining primitives and operations. Named variables can be reused as boolean tools:"
                    </p>
                    <CodePanel
                        title="flange.pipe"
                        html=highlight_pipe(PIPE_SNIPPET)
                        copy=PIPE_SNIPPET.to_string()
                    />
                    <CommandTable rows=&[
                        ("Primitives", "box(x, y, z), cyl(radius, height[, segments]), sphere(radius[, lon, lat]), tetra()."),
                        ("Booleans", "cut(tool), union(tool), intersect(tool) where tool is a primitive call or part name."),
                        ("Transforms", "translate(x, y, z), scale(s | sx, sy, sz), rotate(axis, degrees), mirror(axis), array(count, dx, dy, dz)."),
                        ("Features", "extrude(selector, depth), bevel(selector, width), solidify(thickness), delete(selector)."),
                        ("Selectors", "all, top, bottom, front, back, left, right, sides, or an op id."),
                        ("Contracts", "assert metric op value, \"message\" with volume, faces, verts, size_x/y/z."),
                        ("Outputs", "section(part, value[, axis]) and if/else blocks."),
                    ] />
                </DocSection>

                <DocSection id="export" title="Analysis & export">
                    <CommandTable rows=&[
                        ("STL", "Binary and ASCII writers with optional axis/unit conversion."),
                        ("OBJ", "Wavefront OBJ writer with optional face selection."),
                        ("GLB", "glTF 2.0 binary with normals, materials, and decal-anchor extras."),
                        ("3MF", "Store-only OPC ZIP package with the 3D model part."),
                        ("STEP", "STEP AP214 faceted B-Rep export and import."),
                        ("DFM", "Build-plate fit, thin-feature checks, overhang area, and watertightness."),
                    ] />
                    <p>
                        "See "
                        <a href="/demos" class="font-medium text-primary hover:underline">"the live 3D demos"</a>
                        " for complete scripts, stats, and live 3D previews, or the "
                        <a href="/docs#modeling" class="font-medium text-primary hover:underline">"guide section"</a>
                        "."
                    </p>
                </DocSection>
            </div>
        </div>
    }
}
