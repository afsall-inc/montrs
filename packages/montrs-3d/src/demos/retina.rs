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

//! The thirteen built-in demo scenes, each inspired by a short or benchmark
//! scene from the retina renderer (see `THIRD_PARTY_NOTICES.md`).
//!
//! All geometry is generated procedurally in world space with a handful of
//! primitives, so the demos need no external assets and stay fully
//! deterministic. Units are metres and +Y is up.

use super::{DemoId, builder::SceneBuilder};
use crate::{
    camera::Camera,
    scene::{Light, Material},
};
use montrs_math::{Rgb, Vec3};

const TAU: f32 = core::f32::consts::TAU;

fn v(x: f32, y: f32, z: f32) -> Vec3 {
    Vec3::new(x, y, z)
}

fn cam(eye: Vec3, target: Vec3, fov_deg: f32) -> Camera {
    Camera {
        position: eye,
        target,
        up: v(0.0, 1.0, 0.0),
        fov_y_radians: fov_deg.to_radians(),
        aspect: 1.5,
        aperture: 0.0,
        focus_distance: 1.0,
    }
}

fn area(
    b: &mut SceneBuilder,
    center: Vec3,
    u: Vec3,
    w: Vec3,
    radiance: [f32; 3],
) {
    b.light(Light::Area {
        position: center,
        u,
        v: w,
        radiance: Rgb::new(radiance[0], radiance[1], radiance[2]),
    });
}

fn point(b: &mut SceneBuilder, position: Vec3, intensity: [f32; 3]) {
    b.light(Light::Point {
        position,
        intensity: Rgb::new(intensity[0], intensity[1], intensity[2]),
    });
}

/// Area light facing straight down (for ceilings and softboxes).
fn area_down(
    b: &mut SceneBuilder,
    center: Vec3,
    half_x: f32,
    half_z: f32,
    radiance: [f32; 3],
) {
    area(
        b,
        center,
        v(half_x, 0.0, 0.0),
        v(0.0, 0.0, half_z),
        radiance,
    );
}

/// Emissive ceiling panel plus its matching area light.
fn ceiling_light(
    b: &mut SceneBuilder,
    center: Vec3,
    half_x: f32,
    half_z: f32,
    radiance: [f32; 3],
    mat: u32,
) {
    b.panel(center, v(half_x, 0.0, 0.0), v(0.0, 0.0, half_z), mat);
    area_down(b, center, half_x, half_z, radiance);
}

/// Area light facing +Z (a window on the back wall).
fn area_plus_z(
    b: &mut SceneBuilder,
    center: Vec3,
    half_x: f32,
    half_y: f32,
    radiance: [f32; 3],
) {
    area(
        b,
        center,
        v(half_x, 0.0, 0.0),
        v(0.0, half_y, 0.0),
        radiance,
    );
}

/// Area light facing -Z (a key light in front of the subject).
fn area_minus_z(
    b: &mut SceneBuilder,
    center: Vec3,
    half_x: f32,
    half_y: f32,
    radiance: [f32; 3],
) {
    area(
        b,
        center,
        v(0.0, half_y, 0.0),
        v(half_x, 0.0, 0.0),
        radiance,
    );
}

/// Area light facing +X (a window on the left wall).
fn area_plus_x(
    b: &mut SceneBuilder,
    center: Vec3,
    half_y: f32,
    half_z: f32,
    radiance: [f32; 3],
) {
    area(
        b,
        center,
        v(0.0, half_y, 0.0),
        v(0.0, 0.0, half_z),
        radiance,
    );
}

/// Build the scene for `id` and return its default camera.
pub fn build_scene(id: DemoId, b: &mut SceneBuilder) -> Camera {
    match id {
        DemoId::Vela => vela(b),
        DemoId::Espejos => espejos(b),
        DemoId::EspejosCurvos => espejos_curvos(b),
        DemoId::Feria => feria(b),
        DemoId::Pelo => pelo(b),
        DemoId::PeloFino => pelo_fino(b),
        DemoId::Prueba => prueba(b),
        DemoId::Ruidos => ruidos(b),
        DemoId::Texturas => texturas(b),
        DemoId::Camaleon => camaleon(b),
        DemoId::Galeria => galeria(b),
        DemoId::Patron => patron(b),
        DemoId::Sala => sala(b),
    }
}

/// A single lit candle in a dark room: the "Lumbre" short.
fn vela(b: &mut SceneBuilder) -> Camera {
    let wood = b.diffuse([0.32, 0.19, 0.10], 0.6);
    let wall = b.diffuse([0.30, 0.26, 0.22], 0.9);
    let wax = b.varnish([0.96, 0.88, 0.68], 0.35, 0.45);
    let wick = b.diffuse([0.05, 0.04, 0.03], 0.9);
    let flame = b.emissive([14.0, 6.0, 1.4]);
    let core = b.emissive([30.0, 22.0, 9.0]);
    let brass = b.metal([0.85, 0.65, 0.3], 0.25);

    b.floor(0.0, -3.0, 3.0, -3.0, 3.0, wood);
    b.box_min_max(v(-3.0, 0.0, -2.2), v(3.0, 3.0, -2.05), wall);
    // Brass holder with a small ring.
    b.cylinder(v(0.0, 0.0, 0.0), v(0.0, 0.06, 0.0), 0.34, brass);
    b.torus(v(0.0, 0.09, 0.0), v(0.0, 1.0, 0.0), 0.26, 0.025, brass);
    // Candle body with a melted rim.
    b.cylinder(v(0.0, 0.06, 0.0), v(0.0, 0.92, 0.0), 0.13, wax);
    b.torus(v(0.0, 0.92, 0.0), v(0.0, 1.0, 0.0), 0.115, 0.03, wax);
    b.frustum(v(0.0, 0.92, 0.0), v(0.0, 1.02, 0.0), 0.012, 0.006, 6, wick);
    // Flame: outer teardrop and a bright core.
    b.cone(v(0.0, 1.0, 0.0), v(0.0, 1.24, 0.0), 0.042, flame);
    b.ellipsoid(v(0.0, 1.06, 0.0), v(0.026, 0.055, 0.026), core);
    // The key light sits just above the flame so the candle body, holder and
    // table read clearly; a dim cool fill from the camera side keeps the
    // shadow side from crushing to black.
    point(b, v(0.0, 1.42, 0.0), [4.2, 2.3, 0.85]);
    point(b, v(1.9, 1.5, 2.4), [0.42, 0.36, 0.30]);
    b.environment([0.006, 0.007, 0.010]);
    cam(v(1.7, 1.15, 2.7), v(0.0, 0.72, 0.0), 34.0)
}

/// Three floor materials (mirror, semi-polished, brushed metal), a chrome ball
/// and striped balls crossing the frame: the "espejos" short.
fn espejos(b: &mut SceneBuilder) -> Camera {
    let mirror = b.metal([0.92, 0.94, 0.97], 0.02);
    let semi = b.metal([0.80, 0.82, 0.86], 0.22);
    let brushed = b.brushed_metal([0.68, 0.66, 0.62], 0.42, 0.7);
    let wall = b.diffuse([0.18, 0.19, 0.22], 0.9);
    let chrome = b.metal([0.96, 0.96, 0.98], 0.03);
    let red = b.glossy([0.85, 0.12, 0.10], 0.25, 1.5);
    let white = b.glossy([0.92, 0.92, 0.90], 0.25, 1.5);
    let panel = b.emissive([6.0, 6.0, 6.2]);

    b.floor(0.0, -3.0, -0.7, -3.0, 3.0, mirror);
    b.floor(0.0, -0.7, 0.7, -3.0, 3.0, semi);
    b.floor(0.0, 0.7, 3.0, -3.0, 3.0, brushed);
    b.box_min_max(v(-3.0, 0.0, -2.4), v(3.0, 3.0, -2.25), wall);
    b.sphere(v(-0.9, 0.6, -1.1), 0.6, chrome);
    b.sphere_bands(v(-0.35, 0.32, 0.75), 0.32, &[red, white]);
    b.sphere_bands(v(0.55, 0.32, 0.35), 0.32, &[white, red]);
    b.sphere_bands(v(1.35, 0.32, 0.9), 0.32, &[red, white]);
    ceiling_light(b, v(0.0, 2.6, 0.2), 1.5, 1.0, [5.0, 5.0, 5.2], panel);
    b.environment([0.05, 0.06, 0.08]);
    cam(v(0.0, 1.45, 3.7), v(0.0, 0.55, -0.5), 42.0)
}

/// Chrome ball, solid glass ball, thin glass sheet and varnished ball on a
/// mirror floor: the curved variant of "espejos".
fn espejos_curvos(b: &mut SceneBuilder) -> Camera {
    let mirror = b.metal([0.92, 0.94, 0.97], 0.02);
    let wall = b.diffuse([0.15, 0.17, 0.21], 0.9);
    let chrome = b.metal([0.96, 0.96, 0.98], 0.02);
    let glass = b.glass(1.5);
    let varnish = b.varnish([0.75, 0.16, 0.12], 0.20, 0.9);
    let sheet = b.thin_glass(1.5);
    let bubble = b.iridescent([0.9, 0.9, 0.95], 0.05, 430.0);
    let panel = b.emissive([5.5, 5.5, 5.8]);
    let red = b.glossy([0.85, 0.12, 0.10], 0.25, 1.5);
    let white = b.glossy([0.92, 0.92, 0.90], 0.25, 1.5);

    b.floor(0.0, -3.0, 3.0, -3.0, 3.0, mirror);
    b.box_min_max(v(-3.0, 0.0, -2.4), v(3.0, 3.0, -2.25), wall);
    b.sphere(v(-1.45, 0.55, -0.55), 0.55, chrome);
    b.sphere(v(-0.35, 0.5, 0.1), 0.5, glass);
    // A zero-thickness pane: a slab's side faces would read as a black edge.
    b.panel(
        v(0.46, 0.58, 0.0),
        v(0.0, 0.58, 0.0),
        v(0.0, 0.0, 0.55),
        sheet,
    );
    b.sphere(v(1.35, 0.5, -0.25), 0.5, varnish);
    b.sphere(v(0.1, 0.22, -1.25), 0.22, bubble);
    b.sphere_bands(v(-0.1, 0.25, -1.3), 0.25, &[red, white]);
    ceiling_light(b, v(0.0, 2.7, 0.3), 1.5, 1.0, [5.0, 5.0, 5.2], panel);
    b.environment([0.06, 0.07, 0.09]);
    cam(v(0.0, 1.3, 3.9), v(0.0, 0.5, -0.1), 42.0)
}

/// A carousel-like "fair" with a ring of warm bulbs, glossy riders and a
/// glass finial: the "feria" benchmark short.
fn feria(b: &mut SceneBuilder) -> Camera {
    let floor_mat = b.glossy([0.08, 0.10, 0.16], 0.25, 1.5);
    let gold = b.metal([0.95, 0.72, 0.28], 0.18);
    let red = b.diffuse([0.78, 0.14, 0.10], 0.5);
    let cream = b.diffuse([0.92, 0.86, 0.72], 0.6);
    let blue = b.glossy([0.10, 0.28, 0.75], 0.15, 1.5);
    let bulb = b.emissive([16.0, 10.0, 4.0]);
    let glass = b.glass(1.5);
    let panel = b.emissive([4.0, 4.2, 5.0]);

    b.floor(0.0, -8.0, 8.0, -8.0, 8.0, floor_mat);
    b.cylinder(v(0.0, 0.0, 0.0), v(0.0, 2.4, 0.0), 0.26, gold);
    b.cone(v(0.0, 2.4, 0.0), v(0.0, 3.5, 0.0), 2.3, red);
    b.torus(v(0.0, 2.42, 0.0), v(0.0, 1.0, 0.0), 2.25, 0.07, cream);
    b.sphere(v(0.0, 3.75, 0.0), 0.28, glass);
    b.frustum(v(0.0, 3.5, 0.0), v(0.0, 4.05, 0.0), 0.05, 0.02, 10, gold);
    let count = 10u32;
    for k in 0..count {
        let a = k as f32 / count as f32 * TAU;
        let p = v(a.cos() * 2.05, 0.0, a.sin() * 2.05);
        b.cylinder(p, v(p.x, 2.4, p.z), 0.045, gold);
        b.sphere(v(p.x, 2.32, p.z), 0.085, bulb);
        let rider = if k % 2 == 0 { red } else { blue };
        b.ellipsoid(v(p.x, 1.25, p.z), v(0.16, 0.24, 0.16), rider);
        b.cylinder(v(p.x, 0.9, p.z), v(p.x, 1.0, p.z), 0.14, cream);
    }
    ceiling_light(b, v(0.0, 6.4, 0.0), 2.4, 2.4, [3.0, 3.1, 3.6], panel);
    b.environment([0.02, 0.03, 0.06]);
    cam(v(0.0, 2.4, 7.0), v(0.0, 1.7, 0.0), 46.0)
}

/// Three brushes of curved fibers lit from the front and behind: the "pelo"
/// short.
fn pelo(b: &mut SceneBuilder) -> Camera {
    let table = b.diffuse([0.20, 0.17, 0.15], 0.8);
    let base = b.diffuse([0.12, 0.08, 0.06], 0.7);
    let hair = b.material(
        Material {
            base_color: Rgb::new(0.34, 0.20, 0.11),
            roughness: 0.22,
            ..Material::default()
        }
        .with_sheen(0.4, 0.4, Rgb::new(0.6, 0.42, 0.24)),
    );
    let hair_tip = b.material(
        Material {
            base_color: Rgb::new(0.62, 0.42, 0.24),
            roughness: 0.18,
            ..Material::default()
        }
        .with_sheen(0.5, 0.35, Rgb::new(0.8, 0.62, 0.4)),
    );

    b.floor(0.0, -3.0, 3.0, -3.0, 3.0, table);
    for (brush, center) in [-0.9_f32, 0.0, 0.9].into_iter().enumerate() {
        let c = v(center, 0.0, 0.0);
        b.cylinder(c, c + v(0.0, 0.14, 0.0), 0.17, base);
        let mat = if brush == 1 { hair_tip } else { hair };
        let count = 26u32;
        for k in 0..count {
            let a = k as f32 * 2.399_963;
            let r = ((k as f32 + 0.5) / count as f32).sqrt() * 0.72;
            let dir = v(a.cos() * r * 0.55, 0.92, a.sin() * r * 0.55);
            let origin = c
                + v(0.0, 0.13, 0.0)
                + v(a.cos() * r * 0.12, 0.0, a.sin() * r * 0.12);
            let lean = match brush {
                0 => 0.10,
                1 => -0.05,
                _ => 0.16,
            };
            b.strand(origin, dir, 0.42, v(lean, -0.05, 0.02), 0.014, mat);
        }
    }
    area_minus_z(b, v(0.0, 1.8, 2.2), 0.8, 0.5, [2.2, 2.1, 2.0]);
    area_plus_z(b, v(0.0, 1.6, -1.8), 0.9, 0.4, [3.5, 3.2, 2.8]);
    b.environment([0.015, 0.014, 0.014]);
    cam(v(0.0, 0.72, 2.6), v(0.0, 0.34, 0.0), 36.0)
}

/// A fuzzy sphere covered in 320 fine strands: the "fine fur" look.
fn pelo_fino(b: &mut SceneBuilder) -> Camera {
    let core = b.diffuse([0.86, 0.80, 0.70], 0.85);
    let fur = b.material(
        Material {
            base_color: Rgb::new(0.93, 0.88, 0.78),
            roughness: 0.28,
            ..Material::default()
        }
        .with_sheen(0.6, 0.5, Rgb::new(0.98, 0.94, 0.86))
        .with_fuzz(0.25, 0.5),
    );
    let fur_tip = b.material(
        Material {
            base_color: Rgb::new(0.99, 0.95, 0.88),
            roughness: 0.22,
            ..Material::default()
        }
        .with_sheen(0.7, 0.45, Rgb::new(1.0, 0.97, 0.9)),
    );
    let floor_mat = b.diffuse([0.22, 0.20, 0.19], 0.8);

    b.floor(0.0, -3.0, 3.0, -3.0, 3.0, floor_mat);
    let center = v(0.0, 0.78, 0.0);
    let core_r = 0.5;
    b.sphere(center, core_r, core);
    let count = 320u32;
    for k in 0..count {
        let y = 1.0 - 2.0 * (k as f32 + 0.5) / count as f32;
        let r = (1.0 - y * y).max(0.0).sqrt();
        let a = k as f32 * 2.399_963;
        let dir = v(a.cos() * r, y, a.sin() * r);
        let origin = center + dir * (core_r - 0.01);
        let mat = if k % 3 == 0 { fur_tip } else { fur };
        b.strand(origin, dir, 0.20, v(0.0, -0.10, 0.0), 0.009, mat);
    }
    area_plus_z(b, v(0.0, 1.6, -1.9), 0.9, 0.6, [4.0, 3.8, 3.4]);
    area_minus_z(b, v(0.0, 1.6, 2.2), 0.7, 0.5, [1.8, 1.8, 1.8]);
    b.environment([0.02, 0.02, 0.022]);
    cam(v(0.0, 0.86, 2.5), v(0.0, 0.74, 0.0), 36.0)
}

/// A 3 x 3 grid of material sample spheres: the "prueba" test scene.
fn prueba(b: &mut SceneBuilder) -> Camera {
    let floor_mat = b.diffuse([0.42, 0.42, 0.44], 0.7);
    let wall = b.diffuse([0.30, 0.31, 0.34], 0.9);
    let red = b.diffuse([0.80, 0.12, 0.10], 0.85);
    let green = b.diffuse([0.12, 0.62, 0.20], 0.85);
    let blue = b.diffuse([0.12, 0.25, 0.80], 0.85);
    let gold = b.metal([1.0, 0.78, 0.34], 0.10);
    let copper = b.metal([0.95, 0.56, 0.38], 0.25);
    let silver = b.metal([0.95, 0.95, 0.97], 0.05);
    let glass = b.glass(1.5);
    let frosted = b.glossy([0.85, 0.90, 0.95], 0.30, 1.5);
    let mirror = b.metal([0.98, 0.98, 0.99], 0.02);

    b.floor(0.0, -3.0, 3.0, -3.0, 3.0, floor_mat);
    b.box_min_max(v(-3.0, 0.0, -2.2), v(3.0, 3.0, -2.05), wall);
    let rows = [
        [red, green, blue],
        [gold, copper, silver],
        [glass, frosted, mirror],
    ];
    for (row, set) in rows.iter().enumerate() {
        for (col, mat) in set.iter().enumerate() {
            let x = (col as f32 - 1.0) * 0.95;
            let z = (row as f32 - 1.0) * 0.85 - 0.2;
            b.sphere(v(x, 0.35, z), 0.35, *mat);
        }
    }
    area_down(b, v(0.0, 2.8, 0.0), 1.6, 1.2, [6.0, 6.0, 6.2]);
    area_plus_z(b, v(0.0, 1.6, -2.0), 1.2, 0.6, [2.0, 2.0, 2.1]);
    b.environment([0.02, 0.02, 0.025]);
    cam(v(0.0, 1.6, 3.3), v(0.0, 0.45, -0.2), 42.0)
}

/// Small diagnostic room with a glowing window, glossy floor and mixed
/// objects: the "ruidos" noise-diagnostic scenes.
fn ruidos(b: &mut SceneBuilder) -> Camera {
    let floor_mat = b.glossy([0.34, 0.35, 0.38], 0.16, 1.5);
    let wall = b.diffuse([0.55, 0.54, 0.52], 0.9);
    let red = b.diffuse([0.78, 0.14, 0.10], 0.85);
    let white = b.glossy([0.90, 0.90, 0.92], 0.05, 1.5);
    let dark = b.metal([0.30, 0.31, 0.34], 0.35);
    let window = b.emissive([10.0, 9.0, 7.5]);

    b.floor(0.0, -4.0, 4.0, -4.0, 4.0, floor_mat);
    b.box_min_max(v(-3.0, 0.0, -2.2), v(3.0, 3.2, -2.05), wall);
    b.box_min_max(v(-3.1, 0.0, -2.2), v(-3.0, 3.2, 2.0), wall);
    b.box_min_max(v(3.0, 0.0, -2.2), v(3.1, 3.2, 2.0), wall);
    b.panel(
        v(0.0, 1.75, -2.03),
        v(0.95, 0.0, 0.0),
        v(0.0, 0.6, 0.0),
        window,
    );
    area_plus_z(b, v(0.0, 1.75, -2.02), 0.95, 0.6, [9.0, 8.2, 6.8]);
    b.sphere(v(-0.65, 0.33, 0.2), 0.33, red);
    b.sphere(v(0.1, 0.36, -0.25), 0.36, white);
    b.box_center(v(0.95, 0.25, 0.15), v(0.25, 0.25, 0.25), dark);
    b.environment([0.008, 0.009, 0.012]);
    cam(v(0.0, 1.25, 3.3), v(0.0, 0.65, -0.5), 40.0)
}

/// Still life of enamel, brass and silk: the "texturas" short.
fn texturas(b: &mut SceneBuilder) -> Camera {
    let table = b.diffuse([0.24, 0.16, 0.10], 0.7);
    let wall = b.diffuse([0.20, 0.22, 0.26], 0.9);
    let enamel = b.varnish([0.93, 0.95, 0.97], 0.10, 0.9);
    let enamel_dark = b.varnish([0.10, 0.16, 0.22], 0.10, 0.9);
    let brass = b.brushed_metal([0.86, 0.66, 0.30], 0.22, 0.5);
    let silk = b.fabric([0.74, 0.16, 0.24]);

    b.floor(0.0, -3.0, 3.0, -3.0, 3.0, table);
    b.box_min_max(v(-3.0, 0.0, -2.2), v(3.0, 3.0, -2.05), wall);
    // Enamel teapot.
    b.ellipsoid(v(-0.45, 0.44, -0.25), v(0.42, 0.40, 0.42), enamel);
    b.ellipsoid(v(-0.45, 0.86, -0.25), v(0.18, 0.09, 0.18), enamel);
    b.sphere(v(-0.45, 0.97, -0.25), 0.06, enamel_dark);
    b.cone(v(-0.10, 0.48, -0.25), v(0.28, 0.72, -0.25), 0.09, enamel);
    b.torus(v(-0.88, 0.46, -0.25), v(0.0, 0.0, 1.0), 0.20, 0.035, enamel);
    // Brass tray and candlestick.
    b.cylinder(v(0.72, 0.0, 0.35), v(0.72, 0.035, 0.35), 0.52, brass);
    b.torus(v(0.72, 0.045, 0.35), v(0.0, 1.0, 0.0), 0.50, 0.03, brass);
    b.cylinder(v(0.95, 0.05, 0.55), v(0.95, 0.42, 0.55), 0.035, brass);
    b.sphere(v(0.95, 0.20, 0.55), 0.07, brass);
    b.cylinder(v(0.95, 0.42, 0.55), v(0.95, 0.45, 0.55), 0.12, brass);
    // Silk cloth draped on the table.
    b.cloth(
        v(0.1, 0.07, 0.85),
        v(0.85, 0.0, 0.0),
        v(0.0, 0.0, 0.45),
        0.05,
        silk,
    );
    area_down(b, v(0.0, 2.5, 0.2), 1.4, 1.0, [4.5, 4.5, 4.7]);
    area_plus_z(b, v(-0.8, 1.5, -1.9), 0.8, 0.5, [2.5, 2.3, 2.0]);
    b.environment([0.02, 0.02, 0.025]);
    cam(v(1.35, 1.05, 2.85), v(0.0, 0.45, -0.05), 40.0)
}

/// A stylised chameleon on a branch: the "camaleon" short.
fn camaleon(b: &mut SceneBuilder) -> Camera {
    let branch_mat = b.diffuse([0.26, 0.17, 0.10], 0.8);
    let leaf = b.diffuse([0.14, 0.42, 0.16], 0.75);
    let skin = b.glossy([0.16, 0.62, 0.26], 0.35, 1.45);
    let skin_dark = b.diffuse([0.08, 0.34, 0.16], 0.6);
    let belly = b.diffuse([0.72, 0.82, 0.38], 0.7);
    let eye_white = b.glossy([0.95, 0.93, 0.85], 0.10, 1.5);
    let eye_black = b.glossy([0.02, 0.02, 0.03], 0.05, 1.5);
    let backdrop = b.diffuse([0.12, 0.20, 0.26], 0.9);
    let ground = b.diffuse([0.18, 0.24, 0.18], 0.9);

    b.floor(0.0, -4.0, 4.0, -4.0, 4.0, ground);
    b.box_min_max(v(-4.0, 0.0, -2.6), v(4.0, 3.6, -2.45), backdrop);
    // Branch and twig with two leaves.
    b.cylinder(v(-1.4, 0.52, -0.05), v(1.3, 0.68, 0.05), 0.075, branch_mat);
    b.cylinder(v(0.45, 0.58, 0.02), v(0.95, 1.02, 0.22), 0.035, branch_mat);
    b.ellipsoid(v(0.98, 1.08, 0.24), v(0.16, 0.03, 0.08), leaf);
    b.ellipsoid(v(0.86, 1.0, 0.36), v(0.14, 0.03, 0.07), leaf);
    // Body, belly and head.
    b.ellipsoid(v(0.0, 0.92, 0.0), v(0.50, 0.34, 0.30), skin);
    b.ellipsoid(v(0.05, 0.78, 0.05), v(0.38, 0.20, 0.24), belly);
    b.ellipsoid(v(0.52, 0.98, 0.0), v(0.25, 0.22, 0.20), skin);
    b.ellipsoid(v(0.46, 1.14, 0.0), v(0.16, 0.10, 0.08), skin_dark);
    b.cone(v(0.70, 0.94, 0.0), v(0.94, 0.90, 0.0), 0.13, skin);
    // Turret eyes.
    for z in [-0.17_f32, 0.17_f32] {
        b.sphere(v(0.55, 1.04, z), 0.105, skin);
        b.sphere(v(0.585, 1.05, z * 1.12), 0.072, eye_white);
        b.sphere(v(0.615, 1.055, z * 1.22), 0.034, eye_black);
    }
    // Curled tail as a shrinking spiral.
    let turns = 16u32;
    for k in 0..turns {
        let t = k as f32 / turns as f32;
        let angle = 1.2 + t * 4.6;
        let radius = 0.30 * (1.0 - 0.62 * t);
        let cx = -0.58 - radius * angle.sin() * 0.85;
        let cy = 0.84 + radius * angle.cos() * 0.85 - 0.10 * t;
        let r = 0.085 * (1.0 - 0.55 * t);
        b.sphere(v(cx, cy, 0.0), r, skin);
    }
    // Legs gripping the branch.
    let legs = [
        (v(0.28, 0.72, 0.18), v(0.24, 0.66, 0.10)),
        (v(0.28, 0.72, -0.18), v(0.24, 0.66, -0.10)),
        (v(-0.28, 0.72, 0.18), v(-0.36, 0.60, 0.10)),
        (v(-0.28, 0.72, -0.18), v(-0.36, 0.60, -0.10)),
    ];
    for (from, to) in legs {
        b.cylinder(from, to, 0.055, skin);
    }
    area_down(b, v(0.0, 2.9, 0.4), 1.4, 1.0, [4.5, 4.4, 4.2]);
    area_minus_z(b, v(-1.2, 1.6, 2.2), 0.9, 0.6, [1.6, 1.9, 1.6]);
    b.environment([0.02, 0.025, 0.03]);
    cam(v(0.15, 1.2, 2.75), v(0.05, 0.9, 0.0), 38.0)
}

/// A small gallery room with framed art, a pedestal and track lighting: the
/// "galeria" benchmark scene.
fn galeria(b: &mut SceneBuilder) -> Camera {
    let floor_mat = b.diffuse([0.46, 0.36, 0.24], 0.55);
    let wall = b.diffuse([0.78, 0.77, 0.74], 0.9);
    let ceil = b.diffuse([0.72, 0.72, 0.74], 0.9);
    let frame = b.brushed_metal([0.12, 0.10, 0.08], 0.45, 0.6);
    let red = b.glossy([0.72, 0.14, 0.10], 0.25, 1.5);
    let blue = b.glossy([0.10, 0.24, 0.62], 0.25, 1.5);
    let green = b.glossy([0.14, 0.46, 0.24], 0.25, 1.5);
    let pedestal = b.diffuse([0.86, 0.86, 0.84], 0.6);
    let gold = b.metal([0.98, 0.76, 0.32], 0.12);
    let glass = b.glass(1.5);
    let panel = b.emissive([5.0, 5.0, 5.1]);

    b.floor(0.0, -4.0, 4.0, -4.0, 4.0, floor_mat);
    b.box_min_max(v(-4.0, 0.0, -2.6), v(4.0, 4.0, -2.45), wall);
    b.box_min_max(v(-4.1, 0.0, -2.6), v(-4.0, 4.0, 3.0), wall);
    b.box_min_max(v(4.0, 0.0, -2.6), v(4.1, 4.0, 3.0), wall);
    b.box_min_max(v(-4.0, 4.0, -2.6), v(4.0, 4.1, 3.0), ceil);
    let arts = [red, blue, green];
    for (i, art) in arts.iter().enumerate() {
        let x = (i as f32 - 1.0) * 1.45;
        b.box_min_max(
            v(x - 0.55, 1.05, -2.44),
            v(x + 0.55, 2.35, -2.38),
            frame,
        );
        b.quad(
            v(x - 0.48, 1.12, -2.37),
            v(x + 0.48, 1.12, -2.37),
            v(x + 0.48, 2.28, -2.37),
            v(x - 0.48, 2.28, -2.37),
            *art,
        );
    }
    b.box_min_max(v(-0.28, 0.0, -0.55), v(0.28, 1.0, 0.0), pedestal);
    b.sphere(v(0.0, 1.3, -0.27), 0.28, gold);
    b.sphere(v(-0.9, 0.2, 0.2), 0.2, glass);
    ceiling_light(b, v(0.0, 3.6, -1.2), 2.2, 0.25, [3.2, 3.2, 3.3], panel);
    point(b, v(-1.4, 2.9, 0.6), [2.0, 1.9, 1.7]);
    point(b, v(1.4, 2.9, 0.6), [2.0, 1.9, 1.7]);
    b.environment([0.02, 0.02, 0.025]);
    cam(v(0.0, 1.65, 4.4), v(0.0, 1.35, -1.2), 46.0)
}

/// An 8 x 8 glossy checkerboard floor in front of a striped wall: the
/// "patron" benchmark scene.
fn patron(b: &mut SceneBuilder) -> Camera {
    let white = b.glossy([0.88, 0.88, 0.86], 0.22, 1.5);
    let black = b.glossy([0.06, 0.06, 0.08], 0.22, 1.5);
    let wall_a = b.diffuse([0.62, 0.20, 0.16], 0.8);
    let wall_b = b.diffuse([0.86, 0.82, 0.72], 0.8);
    let gold = b.metal([0.98, 0.76, 0.32], 0.10);
    let glass = b.glass(1.5);
    let panel = b.emissive([4.0, 4.0, 4.1]);

    let tile = 0.6_f32;
    for ix in 0..8 {
        for iz in 0..8 {
            let x0 = (ix as f32 - 4.0) * tile;
            let z0 = (iz as f32 - 4.0) * tile;
            let mat = if (ix + iz) % 2 == 0 { white } else { black };
            b.floor(0.0, x0, x0 + tile, z0, z0 + tile, mat);
        }
    }
    for i in 0..16 {
        let x0 = (i as f32 - 8.0) * 0.5;
        let mat = if i % 2 == 0 { wall_a } else { wall_b };
        b.quad(
            v(x0, 0.0, -2.45),
            v(x0 + 0.5, 0.0, -2.45),
            v(x0 + 0.5, 3.2, -2.45),
            v(x0, 3.2, -2.45),
            mat,
        );
    }
    b.sphere(v(-0.75, 0.4, -0.2), 0.4, gold);
    b.sphere(v(0.65, 0.42, 0.1), 0.42, glass);
    ceiling_light(b, v(0.0, 3.4, 0.2), 1.8, 1.4, [4.5, 4.5, 4.7], panel);
    b.environment([0.015, 0.016, 0.02]);
    cam(v(0.0, 1.55, 3.8), v(0.0, 0.5, -0.6), 44.0)
}

/// A living room with a sofa, coffee table, rug, window and floor lamp: the
/// "sala" benchmark scene.
fn sala(b: &mut SceneBuilder) -> Camera {
    let floor_mat = b.diffuse([0.42, 0.30, 0.18], 0.6);
    let wall = b.diffuse([0.80, 0.78, 0.72], 0.9);
    let ceil = b.diffuse([0.84, 0.84, 0.82], 0.9);
    let fabric = b.fabric([0.14, 0.36, 0.40]);
    let cushion = b.fabric([0.72, 0.42, 0.20]);
    let rug = b.fabric([0.42, 0.12, 0.14]);
    let wood = b.diffuse([0.30, 0.18, 0.10], 0.5);
    let lamp = b.metal([0.85, 0.70, 0.40], 0.3);
    let shade = b.glossy([0.92, 0.86, 0.70], 0.4, 1.45);
    let bulb = b.emissive([20.0, 14.0, 7.0]);
    let window = b.emissive([7.0, 8.0, 10.0]);

    b.floor(0.0, -3.0, 3.0, -2.4, 2.4, floor_mat);
    b.box_min_max(v(-3.0, 0.0, -2.5), v(3.0, 3.0, -2.4), wall);
    b.box_min_max(v(-3.1, 0.0, -2.4), v(-3.0, 3.0, 2.4), wall);
    b.box_min_max(v(3.0, 0.0, -2.4), v(3.1, 3.0, 2.4), wall);
    b.box_min_max(v(-3.0, 3.0, -2.4), v(3.0, 3.1, 2.4), ceil);
    b.panel(
        v(-2.98, 1.7, -0.6),
        v(0.0, 0.55, 0.0),
        v(0.0, 0.0, 0.9),
        window,
    );
    area_plus_x(b, v(-2.97, 1.7, -0.6), 0.55, 0.9, [6.5, 7.2, 8.5]);
    b.floor(0.01, -1.9, 1.9, -1.2, 1.4, rug);
    // Sofa against the back wall.
    b.box_min_max(v(-1.7, 0.0, -2.35), v(1.5, 0.42, -1.45), fabric);
    b.box_min_max(v(-1.7, 0.42, -2.35), v(1.5, 1.05, -2.05), fabric);
    b.box_min_max(v(-1.95, 0.0, -2.35), v(-1.7, 0.72, -1.35), fabric);
    b.box_min_max(v(1.5, 0.0, -2.35), v(1.75, 0.72, -1.35), fabric);
    b.box_min_max(v(-1.45, 0.42, -1.95), v(-0.55, 0.58, -1.55), cushion);
    b.box_min_max(v(-0.35, 0.42, -1.95), v(0.55, 0.58, -1.55), cushion);
    b.box_min_max(v(0.75, 0.42, -1.95), v(1.35, 0.58, -1.55), cushion);
    // Coffee table.
    b.box_min_max(v(-0.75, 0.40, -0.85), v(0.75, 0.45, -0.25), wood);
    for (x, z) in [
        (-0.65_f32, -0.78_f32),
        (0.65, -0.78),
        (-0.65, -0.32),
        (0.65, -0.32),
    ] {
        b.box_min_max(
            v(x - 0.04, 0.0, z - 0.04),
            v(x + 0.04, 0.40, z + 0.04),
            wood,
        );
    }
    // Floor lamp in the corner; the bulb hangs just under the shade.
    b.cylinder(v(2.2, 0.0, -1.9), v(2.2, 0.04, -1.9), 0.22, lamp);
    b.cylinder(v(2.2, 0.04, -1.9), v(2.2, 1.55, -1.9), 0.025, lamp);
    b.frustum(
        v(2.2, 1.55, -1.9),
        v(2.2, 1.95, -1.9),
        0.34,
        0.18,
        16,
        shade,
    );
    b.sphere(v(2.2, 1.50, -1.9), 0.09, bulb);
    point(b, v(2.2, 1.50, -1.9), [6.0, 4.2, 2.2]);
    b.environment([0.01, 0.012, 0.016]);
    cam(v(1.9, 1.55, 2.2), v(-0.3, 0.75, -1.0), 52.0)
}
