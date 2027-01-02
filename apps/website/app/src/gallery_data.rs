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

//! Static metadata for the `montrs-3d` demo gallery.
//!
//! The preview PNGs under `assets/demos/retina/` and `assets/demos/sim/` are
//! rendered by `cargo run --release -p montrs-3d --example render_demos`.
//! The titles and summaries mirror `montrs_3d::demos::{DemoId, SimId}`.

/// One gallery entry.
#[derive(Clone, Copy, Debug)]
pub struct GalleryItem {
    /// Slug used for the preview file name.
    pub slug: &'static str,
    /// Human-readable title.
    pub title: &'static str,
    /// Category label.
    pub category: &'static str,
    /// One-line description.
    pub summary: &'static str,
    /// Source attribution or solver label.
    pub tag: &'static str,
    /// Preview image URL.
    pub preview: &'static str,
}

/// Thirteen retina-inspired path-traced scenes.
pub const RETINA: &[GalleryItem] = &[
    GalleryItem {
        slug: "vela",
        title: "Candle (Lumbre)",
        category: "Reflections",
        summary: "A single lit candle in a dark room: wax, brass and a warm \
                  point light.",
        tag: "retina short: vela",
        preview: "/demos/retina/vela.png",
    },
    GalleryItem {
        slug: "espejos",
        title: "Mirrors",
        category: "Reflections",
        summary: "Mirror, semi-polished and brushed metal floors with chrome \
                  and striped balls.",
        tag: "retina short: espejos",
        preview: "/demos/retina/espejos.png",
    },
    GalleryItem {
        slug: "espejos-curvos",
        title: "Curved Mirrors",
        category: "Reflections",
        summary: "Chrome, solid glass, thin glass and varnished spheres on a \
                  mirror floor.",
        tag: "retina short: espejos (curvos)",
        preview: "/demos/retina/espejos-curvos.png",
    },
    GalleryItem {
        slug: "feria",
        title: "Fair",
        category: "Interior",
        summary: "A carousel-like fair with warm bulbs, glossy riders and a \
                  glass finial.",
        tag: "retina short: feria",
        preview: "/demos/retina/feria.png",
    },
    GalleryItem {
        slug: "pelo",
        title: "Hair Brushes",
        category: "Character",
        summary: "Three brushes of curved fibers lit from the front and from \
                  behind.",
        tag: "retina short: pelo",
        preview: "/demos/retina/pelo.png",
    },
    GalleryItem {
        slug: "pelo-fino",
        title: "Fine Fur",
        category: "Character",
        summary: "A fuzzy sphere covered in fine fur strands with rim \
                  lighting.",
        tag: "retina short: pelo (fino)",
        preview: "/demos/retina/pelo-fino.png",
    },
    GalleryItem {
        slug: "prueba",
        title: "Material Samples",
        category: "Materials",
        summary: "A 3 x 3 grid of material samples: diffuse, metal, glass and \
                  mirror.",
        tag: "retina short: prueba",
        preview: "/demos/retina/prueba.png",
    },
    GalleryItem {
        slug: "ruidos",
        title: "Window Light",
        category: "Reflections",
        summary: "A small room with a glowing window, glossy floor and mixed \
                  objects.",
        tag: "retina short: ruidos (ventana)",
        preview: "/demos/retina/ruidos.png",
    },
    GalleryItem {
        slug: "texturas",
        title: "Enamel, Brass, Silk",
        category: "Materials",
        summary: "A still life of enamel, brass and a draped silk cloth.",
        tag: "retina short: texturas",
        preview: "/demos/retina/texturas.png",
    },
    GalleryItem {
        slug: "camaleon",
        title: "Chameleon",
        category: "Character",
        summary: "A stylised chameleon with turret eyes and a curled tail on \
                  a branch.",
        tag: "retina short: camaleon",
        preview: "/demos/retina/camaleon.png",
    },
    GalleryItem {
        slug: "galeria",
        title: "Gallery",
        category: "Interior",
        summary: "A gallery room with framed art, a pedestal and track \
                  lighting.",
        tag: "retina benchmark: galeria",
        preview: "/demos/retina/galeria.png",
    },
    GalleryItem {
        slug: "patron",
        title: "Checker Pattern",
        category: "Pattern",
        summary: "An 8 x 8 glossy checkerboard floor in front of a striped \
                  wall.",
        tag: "retina benchmark: patron",
        preview: "/demos/retina/patron.png",
    },
    GalleryItem {
        slug: "sala",
        title: "Living Room",
        category: "Interior",
        summary: "A living room with sofa, coffee table, rug, window and \
                  floor lamp.",
        tag: "retina benchmark: sala",
        preview: "/demos/retina/sala.png",
    },
];

/// Twelve simulation-backed demos (physics, fluids, fracture, nature).
pub const SIM: &[GalleryItem] = &[
    GalleryItem {
        slug: "cloth",
        title: "Draped Cloth",
        category: "Solids",
        summary: "XPBD cloth pinned at the top, falling over a brass sphere \
                  onto the floor.",
        tag: "montrs-physics · XPBD cloth",
        preview: "/demos/sim/cloth.png",
    },
    GalleryItem {
        slug: "drape",
        title: "Relaxed Drape",
        category: "Solids",
        summary: "A heightfield relaxed over a sphere into a smooth dome.",
        tag: "montrs-fluid · drape relaxation",
        preview: "/demos/sim/drape.png",
    },
    GalleryItem {
        slug: "shatter",
        title: "Shattered Glass",
        category: "Fracture",
        summary: "A thin glass pane fractured by an off-centre impact.",
        tag: "montrs-physics · Voronoi glass",
        preview: "/demos/sim/shatter.png",
    },
    GalleryItem {
        slug: "hair-sim",
        title: "Hair Strands",
        category: "Solids",
        summary: "A brush of Cosserat rods bending under gravity.",
        tag: "montrs-physics · Cosserat hair",
        preview: "/demos/sim/hair-sim.png",
    },
    GalleryItem {
        slug: "tree",
        title: "Wind-Blown Tree",
        category: "Nature",
        summary: "An oak grown by the procedural tree model, bent by wind.",
        tag: "montrs-physics · procedural tree + wind",
        preview: "/demos/sim/tree.png",
    },
    GalleryItem {
        slug: "snow",
        title: "Collapsing Snow",
        category: "Nature",
        summary: "An MPM snow block collapsing onto the floor.",
        tag: "montrs-physics · MPM snow",
        preview: "/demos/sim/snow.png",
    },
    GalleryItem {
        slug: "sand",
        title: "Sand and Water",
        category: "Nature",
        summary: "A sand pile avalanching to its angle of repose, with water.",
        tag: "montrs-physics · shallow sand + water",
        preview: "/demos/sim/sand.png",
    },
    GalleryItem {
        slug: "soft",
        title: "Jelly Block",
        category: "Solids",
        summary: "A hyperelastic soft-body block wobbling after a push.",
        tag: "montrs-physics · FCM soft body",
        preview: "/demos/sim/soft.png",
    },
    GalleryItem {
        slug: "liquid",
        title: "Liquid Splash",
        category: "Fluids",
        summary: "A particle liquid block splashing over a metal sphere.",
        tag: "montrs-fluid · particle liquid",
        preview: "/demos/sim/liquid.png",
    },
    GalleryItem {
        slug: "ocean",
        title: "Ocean Surface",
        category: "Fluids",
        summary: "A multi-cascade FFT ocean surface under a low sun.",
        tag: "montrs-fluid · FFT ocean",
        preview: "/demos/sim/ocean.png",
    },
    GalleryItem {
        slug: "fire",
        title: "Fire and Smoke",
        category: "Fluids",
        summary: "An ignited fuel bed with rising hot smoke.",
        tag: "montrs-fluid · MAC-grid pyro",
        preview: "/demos/sim/fire.png",
    },
    GalleryItem {
        slug: "particles",
        title: "Particle Emitters",
        category: "Fluids",
        summary: "Fountain, billow, puff and debris emitters in one scene.",
        tag: "montrs-physics · particle emitters",
        preview: "/demos/sim/particles.png",
    },
];
