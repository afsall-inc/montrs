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

//! Built-in, fully procedural demo scenes.
//!
//! Thirteen scenes inspired by the retina shorts and benchmark scenes
//! (candle, mirrors, fair, hair, fur, material samples, noise diagnostics,
//! still life, chameleon, gallery, pattern, room). Every scene is plain
//! `RenderScene` data built in world space from a few primitives, so it works
//! with every backend (CPU reference, GPU, baked or streamed) and is
//! reproducible bit for bit.
//!
//! On top of those, [`SimId`] lists the simulation-backed demos: each one
//! steps a deterministic solver from `montrs-physics` or `montrs-fluid` and
//! bakes the resulting state into the same `RenderScene` representation.

mod builder;
mod retina;
mod sim;

use crate::{
    backend::{CpuReference, RenderBackend},
    camera::Camera,
    error::Result,
    image::{Accumulation, FrameBuffer},
    pathtrace::PathTraceConfig,
    scene::RenderScene,
};
pub use builder::SceneBuilder;
pub use sim::{
    SimId, SimInfo, SimScene, build_sim, render_sim_preview, sim_catalog,
};

/// Identifier of one built-in demo scene.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DemoId {
    /// A single lit candle in a dark room ("Lumbre").
    Vela,
    /// Mirror, semi-polished and brushed floors with striped balls.
    Espejos,
    /// Chrome, glass, thin glass and varnished spheres on a mirror floor.
    EspejosCurvos,
    /// A carousel-like fair with warm bulbs and glossy riders.
    Feria,
    /// Three brushes of curved fibers, front and back lit.
    Pelo,
    /// A fuzzy sphere covered in fine fur strands.
    PeloFino,
    /// A 3 x 3 grid of material sample spheres.
    Prueba,
    /// A small diagnostic room with a glowing window.
    Ruidos,
    /// Still life of enamel, brass and silk.
    Texturas,
    /// A stylised chameleon on a branch.
    Camaleon,
    /// A gallery room with framed art and track lighting.
    Galeria,
    /// A glossy checkerboard floor in front of a striped wall.
    Patron,
    /// A living room with sofa, table, rug and lamp.
    Sala,
}

impl DemoId {
    /// Every demo, in catalogue order.
    pub const ALL: [DemoId; 13] = [
        DemoId::Vela,
        DemoId::Espejos,
        DemoId::EspejosCurvos,
        DemoId::Feria,
        DemoId::Pelo,
        DemoId::PeloFino,
        DemoId::Prueba,
        DemoId::Ruidos,
        DemoId::Texturas,
        DemoId::Camaleon,
        DemoId::Galeria,
        DemoId::Patron,
        DemoId::Sala,
    ];

    /// URL- and file-system-safe identifier.
    pub fn slug(self) -> &'static str {
        match self {
            DemoId::Vela => "vela",
            DemoId::Espejos => "espejos",
            DemoId::EspejosCurvos => "espejos-curvos",
            DemoId::Feria => "feria",
            DemoId::Pelo => "pelo",
            DemoId::PeloFino => "pelo-fino",
            DemoId::Prueba => "prueba",
            DemoId::Ruidos => "ruidos",
            DemoId::Texturas => "texturas",
            DemoId::Camaleon => "camaleon",
            DemoId::Galeria => "galeria",
            DemoId::Patron => "patron",
            DemoId::Sala => "sala",
        }
    }

    /// Human-readable title.
    pub fn title(self) -> &'static str {
        match self {
            DemoId::Vela => "Candle (Lumbre)",
            DemoId::Espejos => "Mirrors",
            DemoId::EspejosCurvos => "Curved Mirrors",
            DemoId::Feria => "Fair",
            DemoId::Pelo => "Hair Brushes",
            DemoId::PeloFino => "Fine Fur",
            DemoId::Prueba => "Material Samples",
            DemoId::Ruidos => "Window Light",
            DemoId::Texturas => "Enamel, Brass, Silk",
            DemoId::Camaleon => "Chameleon",
            DemoId::Galeria => "Gallery",
            DemoId::Patron => "Checker Pattern",
            DemoId::Sala => "Living Room",
        }
    }

    /// Short category label.
    pub fn category(self) -> &'static str {
        match self {
            DemoId::Vela
            | DemoId::Espejos
            | DemoId::EspejosCurvos
            | DemoId::Ruidos => "Reflections",
            DemoId::Feria | DemoId::Galeria | DemoId::Sala => "Interior",
            DemoId::Pelo | DemoId::PeloFino | DemoId::Camaleon => "Character",
            DemoId::Prueba | DemoId::Texturas => "Materials",
            DemoId::Patron => "Pattern",
        }
    }

    /// One-line description.
    pub fn summary(self) -> &'static str {
        match self {
            DemoId::Vela => {
                "A single lit candle in a dark room: wax, brass and a warm \
                 point light."
            }
            DemoId::Espejos => {
                "Mirror, semi-polished and brushed metal floors with chrome \
                 and striped balls."
            }
            DemoId::EspejosCurvos => {
                "Chrome, solid glass, thin glass and varnished spheres on a \
                 mirror floor."
            }
            DemoId::Feria => {
                "A carousel-like fair with warm bulbs, glossy riders and a \
                 glass finial."
            }
            DemoId::Pelo => {
                "Three brushes of curved fibers lit from the front and from \
                 behind."
            }
            DemoId::PeloFino => {
                "A fuzzy sphere covered in fine fur strands with rim lighting."
            }
            DemoId::Prueba => {
                "A 3 x 3 grid of material samples: diffuse, metal, glass and \
                 mirror."
            }
            DemoId::Ruidos => {
                "A small room with a glowing window, glossy floor and mixed \
                 objects."
            }
            DemoId::Texturas => {
                "A still life of enamel, brass and a draped silk cloth."
            }
            DemoId::Camaleon => {
                "A stylised chameleon with turret eyes and a curled tail on a \
                 branch."
            }
            DemoId::Galeria => {
                "A gallery room with framed art, a pedestal and track lighting."
            }
            DemoId::Patron => {
                "An 8 x 8 glossy checkerboard floor in front of a striped wall."
            }
            DemoId::Sala => {
                "A living room with sofa, coffee table, rug, window and floor \
                 lamp."
            }
        }
    }

    /// The retina short or benchmark scene this demo is modelled after.
    pub fn retina_source(self) -> &'static str {
        match self {
            DemoId::Vela => "retina corto: vela (Lumbre)",
            DemoId::Espejos => "retina corto: espejos",
            DemoId::EspejosCurvos => "retina corto: espejos (curvos)",
            DemoId::Feria => "retina corto: feria",
            DemoId::Pelo => "retina corto: pelo",
            DemoId::PeloFino => "retina corto: pelo (fino)",
            DemoId::Prueba => "retina corto: prueba",
            DemoId::Ruidos => "retina corto: ruidos (ventana)",
            DemoId::Texturas => "retina corto: texturas",
            DemoId::Camaleon => "retina corto: camaleon",
            DemoId::Galeria => "retina benchmark: galeria",
            DemoId::Patron => "retina benchmark: patron",
            DemoId::Sala => "retina benchmark: sala",
        }
    }

    /// Look up a demo by its slug.
    pub fn from_slug(slug: &str) -> Option<DemoId> {
        Self::ALL.into_iter().find(|id| id.slug() == slug)
    }
}

/// Catalogue entry for one demo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DemoInfo {
    /// Demo identifier.
    pub id: DemoId,
    /// URL- and file-safe slug.
    pub slug: &'static str,
    /// Human-readable title.
    pub title: &'static str,
    /// Category label.
    pub category: &'static str,
    /// One-line description.
    pub summary: &'static str,
    /// Attribution of the retina scene this demo is modelled after.
    pub retina_source: &'static str,
}

/// All demos as catalogue entries.
pub fn catalog() -> Vec<DemoInfo> {
    DemoId::ALL
        .into_iter()
        .map(|id| DemoInfo {
            id,
            slug: id.slug(),
            title: id.title(),
            category: id.category(),
            summary: id.summary(),
            retina_source: id.retina_source(),
        })
        .collect()
}

/// A built demo: the render scene and its default camera.
#[derive(Clone, Debug)]
pub struct DemoScene {
    /// Demo identifier.
    pub id: DemoId,
    /// Flattened-ready render scene.
    pub scene: RenderScene,
    /// Default camera (aspect 3:2).
    pub camera: Camera,
    /// Suggested preview width in pixels.
    pub width: usize,
    /// Suggested preview height in pixels.
    pub height: usize,
    /// Suggested sample count for a clean still.
    pub samples: u32,
}

/// Build the scene and default camera for `id`.
pub fn build(id: DemoId) -> Result<DemoScene> {
    let mut builder = SceneBuilder::new();
    let camera = retina::build_scene(id, &mut builder);
    let scene = builder.finish()?;
    Ok(DemoScene {
        id,
        scene,
        camera,
        width: 960,
        height: 640,
        samples: 64,
    })
}

/// Render `scene` from `camera` at `width x height` with `samples` samples per
/// pixel using the deterministic CPU reference backend.
pub fn render_scene(
    scene: &RenderScene,
    camera: &Camera,
    width: usize,
    height: usize,
    samples: u32,
) -> Result<FrameBuffer> {
    let mut camera = *camera;
    camera.aspect = width as f32 / height as f32;
    camera.validate()?;
    let config = PathTraceConfig {
        max_bounces: 6,
        min_bounces: 2,
        ..PathTraceConfig::default()
    };
    let mut backend = CpuReference::new(config);
    let mut accumulation = Accumulation::new(width, height)?;
    backend.accumulate(scene, &camera, &mut accumulation, samples.max(1))?;
    backend.resolve(&accumulation)
}

/// Build demo `id` and render a preview at `width x height`.
pub fn render_preview(
    id: DemoId,
    width: usize,
    height: usize,
    samples: u32,
) -> Result<FrameBuffer> {
    let demo = build(id)?;
    render_scene(&demo.scene, &demo.camera, width, height, samples)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_lists_thirteen_unique_demos() {
        let list = catalog();
        assert_eq!(list.len(), 13);
        let mut slugs: Vec<&str> = list.iter().map(|info| info.slug).collect();
        slugs.sort_unstable();
        slugs.dedup();
        assert_eq!(slugs.len(), 13);
        for info in &list {
            assert!(!info.title.is_empty());
            assert!(!info.category.is_empty());
            assert!(!info.summary.is_empty());
            assert!(!info.retina_source.is_empty());
            assert_eq!(DemoId::from_slug(info.slug), Some(info.id));
            assert!(!info.id.slug().is_empty());
            assert!(!info.id.title().is_empty());
            assert!(!info.id.category().is_empty());
            assert!(!info.id.summary().is_empty());
            assert!(!info.id.retina_source().is_empty());
        }
        assert_eq!(DemoId::from_slug("does-not-exist"), None);
    }

    #[test]
    fn every_demo_builds_a_valid_scene() {
        for id in DemoId::ALL {
            let demo =
                build(id).unwrap_or_else(|e| panic!("{}: {e}", id.slug()));
            assert!(!demo.scene.meshes().is_empty());
            assert!(!demo.scene.materials().is_empty());
            assert!(!demo.scene.instances().is_empty());
            let flat = demo
                .scene
                .flatten()
                .unwrap_or_else(|e| panic!("{}: {e}", id.slug()));
            assert!(
                flat.triangles().len() >= 32,
                "{} has only {} triangles",
                id.slug(),
                flat.triangles().len()
            );
            assert!(!flat.lights().is_empty(), "{} has no lights", id.slug());
            assert!(flat.materials().len() >= 2);
            demo.camera
                .validate()
                .unwrap_or_else(|e| panic!("{}: {e}", id.slug()));
            let bounds = flat.bounds();
            assert!(
                bounds.min.is_finite() && bounds.max.is_finite(),
                "{} has non-finite bounds",
                id.slug()
            );
            assert!(demo.width > 0 && demo.height > 0 && demo.samples > 0);
        }
    }

    #[test]
    fn previews_render_visible_light() {
        for id in DemoId::ALL {
            let frame = render_preview(id, 24, 16, 1)
                .unwrap_or_else(|e| panic!("{}: {e}", id.slug()));
            assert!(frame.is_finite(), "{} has non-finite pixels", id.slug());
            let pixels = frame.pixels();
            assert_eq!(pixels.len(), 24 * 16);
            let mean =
                pixels.iter().map(|p| (p.r + p.g + p.b) / 3.0).sum::<f32>()
                    / pixels.len() as f32;
            let lit = pixels
                .iter()
                .filter(|p| (p.r + p.g + p.b) / 3.0 > 1.0e-3)
                .count();
            assert!(
                lit >= 4 && mean > 1.0e-5,
                "{} preview is too dark (lit {lit}, mean {mean})",
                id.slug()
            );
        }
    }

    #[test]
    fn preview_render_is_deterministic() {
        let a = render_preview(DemoId::Prueba, 20, 14, 2).expect("render a");
        let b = render_preview(DemoId::Prueba, 20, 14, 2).expect("render b");
        assert_eq!(a.hash(), b.hash());
        assert_eq!(a, b);
    }

    #[test]
    fn render_scene_rejects_bad_targets() {
        let demo = build(DemoId::Vela).expect("demo");
        assert!(render_scene(&demo.scene, &demo.camera, 0, 16, 1).is_err());
    }
}
