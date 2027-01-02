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

//! Simulation-backed demo scenes.
//!
//! Each demo runs a deterministic solver from `montrs-physics` or
//! `montrs-fluid` for a fixed number of steps and then turns the resulting
//! state (cloth vertices, glass shards, hair rods, tree segments, MPM
//! particles, sand heights, soft-body cells, liquid particles, ocean heights,
//! smoke voxels, particle sprites) into ordinary `RenderScene` geometry. That
//! keeps the demos backend-agnostic: the CPU reference path tracer renders
//! them exactly like the retina scenes.
//!
//! Every scene uses fixed seeds and fixed step counts, so a build is a pure
//! function of the [`SimId`].

use super::{builder::SceneBuilder, render_scene};
use crate::{
    camera::Camera,
    error::{Error, Result},
    image::FrameBuffer,
    scene::{Light, Material, RenderScene},
};
use montrs_fluid::{
    ScalarField2,
    core::{Solver as FluidSolver, StepConfig as FluidStepConfig},
    drape::{Collider as DrapeCollider, DrapeConfig, DrapeField, Kinematic},
    liquid::{LiquidParams, LiquidWorld},
    ocean::{OceanConfig, OceanWorld},
    pyro::{PyroParams, PyroWorld},
};
use montrs_math::{DVec2, DVec3, Rgb, Vec3};
use montrs_physics::{
    cloth::{ClothMesh, Collider as ClothCollider, XpbdCloth, XpbdParams},
    contact::ConvexSolid,
    core::{Solver as PhysicsSolver, StepConfig as PhysicsStepConfig},
    fracture::{GlassParams, shatter_glass},
    hair::{CosseratRod, HairParams, HairSystem},
    mpm::{MpmMaterial, MpmParams, MpmSystem},
    organic::{RenderTree, Species, Tree, TreeParams, TreeWind, WindParams},
    particles::{Emitter, ParticleKind, ParticleParams, ParticleSystem},
    sand::{SandParams, SandSystem},
    soft::{SoftParams, SoftSystem},
};

const PI: f32 = core::f32::consts::PI;
const TAU: f32 = core::f32::consts::TAU;

/// Identifier of one simulation-backed demo scene.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SimId {
    /// Pinned XPBD cloth draped over a sphere and the floor.
    Cloth,
    /// Heightfield drape relaxed over a sphere collider.
    Drape,
    /// A shattered glass pane with flying shards.
    Shatter,
    /// A brush of Cosserat hair rods under gravity.
    Hair,
    /// An oak tree bent by wind.
    Tree,
    /// An MPM snow block collapsing onto the floor.
    Snow,
    /// A sand pile with water ripples.
    Sand,
    /// A wobbling soft body (FCM hyperelastic block).
    Soft,
    /// A particle liquid block splashing onto a sphere.
    Liquid,
    /// A multi-cascade FFT ocean surface.
    Ocean,
    /// A burning fuel bed with rising smoke (pyro voxels).
    Fire,
    /// Fountain, billow, puff and debris particle emitters.
    Particles,
}

impl SimId {
    /// Every simulation demo, in catalogue order.
    pub const ALL: [SimId; 12] = [
        SimId::Cloth,
        SimId::Drape,
        SimId::Shatter,
        SimId::Hair,
        SimId::Tree,
        SimId::Snow,
        SimId::Sand,
        SimId::Soft,
        SimId::Liquid,
        SimId::Ocean,
        SimId::Fire,
        SimId::Particles,
    ];

    /// URL- and file-system-safe identifier.
    pub fn slug(self) -> &'static str {
        match self {
            SimId::Cloth => "cloth",
            SimId::Drape => "drape",
            SimId::Shatter => "shatter",
            SimId::Hair => "hair-sim",
            SimId::Tree => "tree",
            SimId::Snow => "snow",
            SimId::Sand => "sand",
            SimId::Soft => "soft",
            SimId::Liquid => "liquid",
            SimId::Ocean => "ocean",
            SimId::Fire => "fire",
            SimId::Particles => "particles",
        }
    }

    /// Human-readable title.
    pub fn title(self) -> &'static str {
        match self {
            SimId::Cloth => "Draped Cloth",
            SimId::Drape => "Relaxed Drape",
            SimId::Shatter => "Shattered Glass",
            SimId::Hair => "Hair Strands",
            SimId::Tree => "Wind-Blown Tree",
            SimId::Snow => "Collapsing Snow",
            SimId::Sand => "Sand and Water",
            SimId::Soft => "Jelly Block",
            SimId::Liquid => "Liquid Splash",
            SimId::Ocean => "Ocean Surface",
            SimId::Fire => "Fire and Smoke",
            SimId::Particles => "Particle Emitters",
        }
    }

    /// Short category label.
    pub fn category(self) -> &'static str {
        match self {
            SimId::Cloth | SimId::Drape | SimId::Hair | SimId::Soft => "Solids",
            SimId::Shatter => "Fracture",
            SimId::Tree | SimId::Snow | SimId::Sand => "Nature",
            SimId::Liquid | SimId::Ocean | SimId::Fire | SimId::Particles => {
                "Fluids"
            }
        }
    }

    /// One-line description.
    pub fn summary(self) -> &'static str {
        match self {
            SimId::Cloth => {
                "XPBD cloth pinned at the top, falling over a brass sphere \
                 onto the floor."
            }
            SimId::Drape => {
                "A heightfield relaxed over a sphere into a smooth dome."
            }
            SimId::Shatter => {
                "A thin glass pane fractured by an off-centre impact."
            }
            SimId::Hair => "A brush of Cosserat rods bending under gravity.",
            SimId::Tree => {
                "An oak grown by the procedural tree model, bent by wind."
            }
            SimId::Snow => "An MPM snow block collapsing onto the floor.",
            SimId::Sand => {
                "A sand pile avalanching to its angle of repose, with water."
            }
            SimId::Soft => {
                "A hyperelastic soft-body block wobbling after a push."
            }
            SimId::Liquid => {
                "A particle liquid block splashing over a metal sphere."
            }
            SimId::Ocean => {
                "A multi-cascade FFT ocean surface under a low sun."
            }
            SimId::Fire => "An ignited fuel bed with rising hot smoke.",
            SimId::Particles => {
                "Fountain, billow, puff and debris emitters in one scene."
            }
        }
    }

    /// Look up a simulation demo by its slug.
    pub fn from_slug(slug: &str) -> Option<SimId> {
        Self::ALL.into_iter().find(|id| id.slug() == slug)
    }
}

/// Catalogue entry for one simulation demo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SimInfo {
    /// Demo identifier.
    pub id: SimId,
    /// URL- and file-safe slug.
    pub slug: &'static str,
    /// Human-readable title.
    pub title: &'static str,
    /// Category label.
    pub category: &'static str,
    /// One-line description.
    pub summary: &'static str,
}

/// All simulation demos as catalogue entries.
pub fn sim_catalog() -> Vec<SimInfo> {
    SimId::ALL
        .into_iter()
        .map(|id| SimInfo {
            id,
            slug: id.slug(),
            title: id.title(),
            category: id.category(),
            summary: id.summary(),
        })
        .collect()
}

/// A built simulation demo: the render scene and its default camera.
#[derive(Clone, Debug)]
pub struct SimScene {
    /// Demo identifier.
    pub id: SimId,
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

fn v(x: f32, y: f32, z: f32) -> Vec3 {
    Vec3::new(x, y, z)
}

fn to_v3(p: DVec3) -> Vec3 {
    Vec3::new(p.x as f32, p.y as f32, p.z as f32)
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

fn point(b: &mut SceneBuilder, position: Vec3, intensity: [f32; 3]) {
    b.light(Light::Point {
        position,
        intensity: Rgb::new(intensity[0], intensity[1], intensity[2]),
    });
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

fn sun(b: &mut SceneBuilder, direction: Vec3, radiance: [f32; 3]) {
    b.light(Light::Distant {
        direction,
        radiance: Rgb::new(radiance[0], radiance[1], radiance[2]),
        angular_radius: 0.01,
    });
}

fn scene_error(what: &str, err: impl core::fmt::Display) -> Error {
    Error::invalid_scene(format!("{what}: {err}"))
}

/// Low-poly UV sphere used for particle sprites and droplets.
fn low_sphere(
    b: &mut SceneBuilder,
    center: Vec3,
    radius: f32,
    mat: u32,
    segments: u32,
    rings: u32,
) {
    let point = |theta: f32, phi: f32| {
        Vec3::new(
            center.x + radius * theta.sin() * phi.cos(),
            center.y + radius * theta.cos(),
            center.z + radius * theta.sin() * phi.sin(),
        )
    };
    for i in 0..rings {
        let t1 = i as f32 / rings as f32 * PI;
        let t2 = (i + 1) as f32 / rings as f32 * PI;
        for j in 0..segments {
            let p1 = j as f32 / segments as f32 * TAU;
            let p2 = (j + 1) as f32 / segments as f32 * TAU;
            let a = point(t1, p1);
            let bb = point(t2, p1);
            let c = point(t2, p2);
            let d = point(t1, p2);
            if i + 1 < rings {
                b.triangle(a, bb, c, mat);
            }
            if i > 0 {
                b.triangle(a, c, d, mat);
            }
        }
    }
}

/// XPBD cloth pinned at the top, falling over a sphere and the floor.
fn sim_cloth() -> Result<(SceneBuilder, Camera)> {
    let mut b = SceneBuilder::new();
    let nx = 13usize;
    let ny = 13usize;
    let spacing = 0.11;
    let mut mesh = ClothMesh::grid(nx, ny, spacing, 0.02)
        .map_err(|e| scene_error("cloth mesh", e))?;
    for i in 0..nx {
        mesh.set_pinned(i as u32, true, 0.02)
            .map_err(|e| scene_error("cloth pin", e))?;
    }
    let params = XpbdParams {
        damping: 0.6,
        ..XpbdParams::default()
    };
    let mut cloth =
        XpbdCloth::new(mesh, params).map_err(|e| scene_error("cloth", e))?;
    cloth
        .add_collider(ClothCollider::Sphere {
            center: DVec3::new(0.66, -0.5, 0.15),
            radius: 0.3,
        })
        .map_err(|e| scene_error("cloth collider", e))?;
    cloth
        .add_collider(ClothCollider::Plane {
            point: DVec3::new(0.0, -1.32, 0.0),
            normal: DVec3::new(0.0, 1.0, 0.0),
        })
        .map_err(|e| scene_error("cloth collider", e))?;
    let config = PhysicsStepConfig {
        dt: 1.0 / 60.0,
        substeps: 4,
        solver_iterations: 6,
        seed: 0,
    };
    for _ in 0..50 {
        let _ = cloth.step(&config);
    }
    let positions = cloth.positions();
    let tris = cloth.mesh().triangles().to_vec();
    let mat = b.fabric([0.72, 0.12, 0.16]);
    for t in &tris {
        let a = to_v3(positions[t[0] as usize]);
        let c = to_v3(positions[t[1] as usize]);
        let d = to_v3(positions[t[2] as usize]);
        b.triangle(a, c, d, mat);
    }
    let floor = b.diffuse([0.32, 0.3, 0.28], 0.8);
    b.floor(-1.32, -2.0, 2.5, -2.0, 2.0, floor);
    let brass = b.metal([0.85, 0.72, 0.5], 0.25);
    b.sphere(v(0.66, -0.5, 0.15), 0.3, brass);
    b.environment([0.05, 0.055, 0.07]);
    point(&mut b, v(1.6, 1.5, 2.2), [45.0, 42.0, 38.0]);
    area(
        &mut b,
        v(0.7, 0.9, -1.5),
        v(1.2, 0.0, 0.0),
        v(0.0, 0.8, 0.0),
        [4.0, 4.5, 5.0],
    );
    let camera = cam(v(0.66, -0.3, 2.5), v(0.66, -0.72, 0.0), 42.0);
    Ok((b, camera))
}

/// Heightfield relaxed over a sphere into a smooth dome.
fn sim_drape() -> Result<(SceneBuilder, Camera)> {
    let mut b = SceneBuilder::new();
    let n = 33usize;
    let h = 0.06;
    let mut heights = ScalarField2::new(n, n, h, DVec2::zero())
        .map_err(|e| scene_error("drape field", e))?;
    heights.fill(0.15);
    let mut field = DrapeField::new(heights, DrapeConfig::default())
        .map_err(|e| scene_error("drape", e))?;
    let sphere = DrapeCollider::sphere(DVec3::new(0.96, 0.96, 0.0), 0.55)
        .map_err(|e| scene_error("drape collider", e))?;
    field.set_colliders(vec![Kinematic::stationary(sphere)]);
    for i in 0..n {
        field.set_pinned(i, 0, true);
        field.set_pinned(i, n - 1, true);
        field.set_pinned(0, i, true);
        field.set_pinned(n - 1, i, true);
    }
    field.relax(80).map_err(|e| scene_error("drape relax", e))?;
    let mat = b.fabric([0.15, 0.35, 0.62]);
    let world = |i: usize, j: usize| -> Vec3 {
        let p = field.node_position(i, j).unwrap_or(DVec3::zero());
        Vec3::new(p.x as f32, p.z as f32, p.y as f32)
    };
    for j in 0..n - 1 {
        for i in 0..n - 1 {
            let p00 = world(i, j);
            let p10 = world(i + 1, j);
            let p11 = world(i + 1, j + 1);
            let p01 = world(i, j + 1);
            b.quad(p00, p10, p11, p01, mat);
        }
    }
    let floor = b.diffuse([0.3, 0.29, 0.27], 0.85);
    b.floor(0.0, -1.0, 3.0, -1.0, 3.0, floor);
    let sphere_mat = b.glossy([0.82, 0.26, 0.18], 0.18, 1.5);
    b.sphere(v(0.96, 0.0, 0.96), 0.55, sphere_mat);
    b.environment([0.06, 0.065, 0.08]);
    point(&mut b, v(2.4, 2.6, 2.8), [60.0, 56.0, 50.0]);
    area(
        &mut b,
        v(0.96, 2.2, 0.96),
        v(1.4, 0.0, 0.0),
        v(0.0, 0.0, 1.4),
        [3.0, 3.2, 3.6],
    );
    let camera = cam(v(1.0, 1.1, 3.3), v(0.96, 0.3, 0.96), 40.0);
    Ok((b, camera))
}

/// A thin glass pane shattered by an off-centre impact.
fn sim_shatter() -> Result<(SceneBuilder, Camera)> {
    let mut b = SceneBuilder::new();
    let solid = ConvexSolid::from_box(DVec3::new(0.7, 0.9, 0.03))
        .map_err(|e| scene_error("glass pane", e))?;
    let impact = DVec3::new(0.12, -0.18, 0.01);
    let params = GlassParams {
        radial_cracks: 10,
        ring_cracks: 4,
        seed: 11,
        ..GlassParams::default()
    };
    let shatter = shatter_glass(&solid, impact, &params)
        .map_err(|e| scene_error("shatter", e))?;
    let glass = b.thin_glass(1.5);
    for frag in &shatter.fragments {
        let dir = frag.centroid - DVec3::new(0.12, -0.18, 0.0);
        let radial = dir.try_normalize().unwrap_or(DVec3::new(0.0, 0.0, 1.0));
        let push = radial * (0.06 + 0.28 * dir.length().min(0.6))
            + DVec3::new(0.0, -0.03, 0.12);
        let vertices = &frag.solid.vertices;
        for t in &frag.solid.triangles {
            let a = to_v3(vertices[t[0] as usize] + push);
            let c = to_v3(vertices[t[1] as usize] + push);
            let d = to_v3(vertices[t[2] as usize] + push);
            b.triangle(a, c, d, glass);
        }
    }
    let frame = b.metal([0.2, 0.2, 0.22], 0.35);
    b.box_min_max(v(-0.76, -0.96, -0.06), v(-0.7, 0.96, 0.04), frame);
    b.box_min_max(v(0.7, -0.96, -0.06), v(0.76, 0.96, 0.04), frame);
    b.box_min_max(v(-0.76, 0.9, -0.06), v(0.76, 0.96, 0.04), frame);
    b.box_min_max(v(-0.76, -0.96, -0.06), v(0.76, -0.9, 0.04), frame);
    let wall = b.diffuse([0.1, 0.11, 0.14], 0.9);
    b.panel(v(0.0, 0.0, -0.5), v(1.6, 0.0, 0.0), v(0.0, 1.4, 0.0), wall);
    let floor = b.diffuse([0.18, 0.18, 0.2], 0.7);
    b.floor(-0.96, -2.0, 2.0, -1.0, 2.0, floor);
    b.environment([0.02, 0.024, 0.03]);
    area(
        &mut b,
        v(0.0, 0.1, -0.4),
        v(1.0, 0.0, 0.0),
        v(0.0, 0.9, 0.0),
        [6.0, 4.2, 2.4],
    );
    point(&mut b, v(1.6, 1.3, 1.8), [40.0, 44.0, 52.0]);
    point(&mut b, v(-1.5, -0.4, 1.2), [18.0, 22.0, 30.0]);
    let camera = cam(v(0.0, 0.0, 2.5), v(0.0, 0.0, 0.0), 40.0);
    Ok((b, camera))
}

/// A brush of Cosserat hair rods bending under gravity.
fn sim_hair() -> Result<(SceneBuilder, Camera)> {
    let mut b = SceneBuilder::new();
    let mut rods = Vec::new();
    for k in 0..14 {
        let x = 0.06 + k as f64 * 0.035;
        let root = DVec3::new(x, 0.0, 0.0);
        let dir = DVec3::new(
            0.3 + 0.12 * (k as f64 * 1.7).sin(),
            1.0,
            0.12 * (k as f64 * 0.9).cos(),
        );
        let rod =
            CosseratRod::straight(root, dir, 0.07, 8, 0.004, 0.0006, 0.002)
                .map_err(|e| scene_error("hair rod", e))?;
        rods.push(rod);
    }
    let mut hair = HairSystem::new(rods, HairParams::default())
        .map_err(|e| scene_error("hair", e))?;
    let config = PhysicsStepConfig {
        dt: 1.0 / 60.0,
        substeps: 2,
        solver_iterations: 8,
        seed: 0,
    };
    for _ in 0..40 {
        let _ = hair.step(&config);
    }
    let mat = b.material(Material {
        base_color: Rgb::new(0.24, 0.13, 0.06),
        roughness: 0.4,
        sheen_weight: 0.5,
        sheen_roughness: 0.4,
        ..Material::default()
    });
    for rod in hair.rods() {
        let pos = rod.positions();
        let rad = rod.radius();
        for k in 0..pos.len() - 1 {
            b.frustum(
                to_v3(pos[k]),
                to_v3(pos[k + 1]),
                rad[k] as f32,
                rad[k + 1] as f32,
                5,
                mat,
            );
        }
    }
    let base = b.metal([0.75, 0.62, 0.42], 0.3);
    b.box_min_max(v(-0.1, -0.08, -0.18), v(0.68, -0.01, 0.18), base);
    let floor = b.diffuse([0.22, 0.21, 0.2], 0.8);
    b.floor(-0.08, -2.0, 2.5, -2.0, 2.0, floor);
    b.environment([0.04, 0.045, 0.055]);
    point(&mut b, v(1.4, 1.1, 1.5), [36.0, 32.0, 28.0]);
    area(
        &mut b,
        v(0.3, 0.5, -1.0),
        v(0.9, 0.0, 0.0),
        v(0.0, 0.6, 0.0),
        [7.0, 6.0, 4.5],
    );
    let camera = cam(v(0.32, 0.42, 0.95), v(0.32, 0.28, 0.0), 38.0);
    Ok((b, camera))
}

/// An oak tree grown by the procedural tree model, bent by wind.
fn sim_tree() -> Result<(SceneBuilder, Camera)> {
    let mut b = SceneBuilder::new();
    let params = TreeParams {
        growth_steps: 4,
        max_nodes: 360,
        leaves_per_tip: 3,
        ..Species::Oak.params()
    };
    let tree =
        Tree::generate(params, 21).map_err(|e| scene_error("tree", e))?;
    let mut wind = TreeWind::new(tree, WindParams::default())
        .map_err(|e| scene_error("tree wind", e))?;
    let config = PhysicsStepConfig {
        dt: 1.0 / 30.0,
        substeps: 1,
        solver_iterations: 6,
        seed: 0,
    };
    for _ in 0..24 {
        let _ = wind.step(&config);
    }
    let render = RenderTree::from_wind(wind.tree(), &wind);
    let bark = b.diffuse([0.24, 0.17, 0.11], 0.85);
    let leaf = b.diffuse([0.16, 0.42, 0.14], 0.7);
    for seg in render.segments() {
        b.frustum(
            to_v3(seg.start),
            to_v3(seg.end),
            seg.radius_start as f32,
            seg.radius_end as f32,
            6,
            bark,
        );
    }
    for leaf_ in render.leaves().iter().take(420) {
        let c = to_v3(leaf_.position);
        let n = to_v3(leaf_.normal)
            .try_normalize()
            .unwrap_or(v(0.0, 1.0, 0.0));
        let helper = if n.x.abs() < 0.9 {
            v(1.0, 0.0, 0.0)
        } else {
            v(0.0, 0.0, 1.0)
        };
        let u = n.cross(helper).try_normalize().unwrap_or(helper);
        let w = n.cross(u);
        let s = (leaf_.size as f32).max(0.02) * 0.8;
        b.quad(
            c - u * s - w * s,
            c + u * s - w * s,
            c + u * s + w * s,
            c - u * s + w * s,
            leaf,
        );
    }
    let floor = b.diffuse([0.2, 0.3, 0.16], 0.9);
    let height = render.height().max(1.0) as f32;
    b.floor(0.0, -12.0, 12.0, -12.0, 12.0, floor);
    b.environment([0.42, 0.55, 0.72]);
    sun(&mut b, v(-0.4, -1.0, -0.3), [2.4, 2.1, 1.7]);
    let camera = cam(
        v(height * 0.5, height * 0.55, height * 1.7),
        v(0.0, height * 0.55, 0.0),
        42.0,
    );
    Ok((b, camera))
}

/// An MPM snow block collapsing onto the floor.
fn sim_snow() -> Result<(SceneBuilder, Camera)> {
    let mut b = SceneBuilder::new();
    let params = MpmParams {
        origin: DVec3::zero(),
        cell_size: 0.1,
        resolution: [8, 8, 8],
        ..MpmParams::default()
    };
    let material = MpmMaterial::Snow {
        youngs_modulus: 2.0e4,
        poisson_ratio: 0.25,
        compression_limit: 0.15,
        stretch_limit: 0.05,
    };
    let mut snow = MpmSystem::fill_box(
        DVec3::new(0.18, 0.35, 0.18),
        DVec3::new(0.62, 0.72, 0.62),
        220,
        material,
        400.0,
        params,
        9,
    )
    .map_err(|e| scene_error("mpm snow", e))?;
    let config = PhysicsStepConfig {
        dt: 1.0 / 60.0,
        substeps: 2,
        solver_iterations: 8,
        seed: 0,
    };
    for _ in 0..30 {
        let _ = snow.step(&config);
    }
    let mat = b.diffuse([0.86, 0.9, 0.95], 0.6);
    for p in snow.particles() {
        let c = to_v3(p.position);
        if c.is_finite() {
            b.box_center(c, Vec3::splat(0.022), mat);
        }
    }
    let floor = b.diffuse([0.18, 0.24, 0.34], 0.75);
    b.floor(0.0, -1.5, 2.5, -1.5, 2.5, floor);
    b.environment([0.08, 0.1, 0.14]);
    point(&mut b, v(1.4, 1.5, 1.6), [34.0, 38.0, 46.0]);
    area(
        &mut b,
        v(0.4, 1.4, 0.4),
        v(0.7, 0.0, 0.0),
        v(0.0, 0.0, 0.7),
        [5.0, 5.5, 6.5],
    );
    let camera = cam(v(0.55, 0.5, 1.35), v(0.4, 0.28, 0.4), 40.0);
    Ok((b, camera))
}

/// A sand pile avalanching to its angle of repose, with water ripples.
fn sim_sand() -> Result<(SceneBuilder, Camera)> {
    let mut b = SceneBuilder::new();
    let params = SandParams {
        resolution: [28, 28],
        cell_size: 0.05,
        ..SandParams::default()
    };
    let mut sand =
        SandSystem::new(params).map_err(|e| scene_error("sand", e))?;
    sand.add_sand([0.7, 0.7], 0.32, 0.26)
        .map_err(|e| scene_error("sand pile", e))?;
    sand.add_sand([0.95, 0.62], 0.22, 0.14)
        .map_err(|e| scene_error("sand pile", e))?;
    sand.add_water([0.45, 0.85], 0.16, 0.05)
        .map_err(|e| scene_error("sand water", e))?;
    sand.seed_ripples(0.01, 5);
    let config = PhysicsStepConfig {
        dt: 1.0 / 60.0,
        substeps: 1,
        solver_iterations: 8,
        seed: 0,
    };
    for _ in 0..40 {
        let _ = sand.step(&config);
    }
    let surface = sand.surface();
    let n = 28usize;
    let h = 0.05f32;
    let height = |i: usize, j: usize| -> f32 { surface[i * n + j] as f32 };
    let sand_mat = b.diffuse([0.78, 0.64, 0.42], 0.9);
    for i in 0..n - 1 {
        for j in 0..n - 1 {
            let x0 = (i as f32 + 0.5) * h;
            let x1 = x0 + h;
            let z0 = (j as f32 + 0.5) * h;
            let z1 = z0 + h;
            let a = v(x0, height(i, j), z0);
            let bb = v(x1, height(i + 1, j), z0);
            let c = v(x1, height(i + 1, j + 1), z1);
            let d = v(x0, height(i, j + 1), z1);
            b.quad(a, bb, c, d, sand_mat);
        }
    }
    let base = b.diffuse([0.24, 0.22, 0.2], 0.8);
    b.box_min_max(v(0.0, -0.08, 0.0), v(n as f32 * h, 0.0, n as f32 * h), base);
    let water = b.glossy([0.1, 0.28, 0.42], 0.04, 1.33);
    b.panel(
        v(n as f32 * h * 0.5, 0.045, n as f32 * h * 0.5),
        v(n as f32 * h * 0.5, 0.0, 0.0),
        v(0.0, 0.0, n as f32 * h * 0.5),
        water,
    );
    b.environment([0.12, 0.14, 0.18]);
    sun(&mut b, v(-0.5, -1.0, -0.4), [2.6, 2.2, 1.8]);
    point(&mut b, v(2.4, 2.0, 2.4), [30.0, 26.0, 20.0]);
    let camera = cam(v(1.5, 0.8, 2.0), v(0.7, 0.08, 0.7), 40.0);
    Ok((b, camera))
}

/// A hyperelastic soft-body block wobbling after a push.
fn sim_soft() -> Result<(SceneBuilder, Camera)> {
    let mut b = SceneBuilder::new();
    let params = SoftParams {
        resolution: [4, 4, 4],
        cell_size: 0.09,
        youngs_modulus: 5.0e4,
        poisson_ratio: 0.3,
        damping: 0.8,
        ..SoftParams::default()
    };
    let [nx, ny, nz] = params.resolution;
    let mut soft =
        SoftSystem::new(params).map_err(|e| scene_error("soft body", e))?;
    soft.pin_bottom().map_err(|e| scene_error("soft pin", e))?;
    for i in 0..=nx {
        for k in 0..=nz {
            let node = soft.node_index(i, ny, k);
            let _ = soft.set_node_velocity(node, DVec3::new(1.4, 0.0, 0.0));
        }
    }
    let config = PhysicsStepConfig {
        dt: 1.0 / 60.0,
        substeps: 4,
        solver_iterations: 4,
        seed: 0,
    };
    for _ in 0..12 {
        let _ = soft.step(&config);
    }
    let positions = soft.positions();
    let occ = soft.occupancy();
    let mat = b.material(
        Material {
            base_color: Rgb::new(0.82, 0.12, 0.14),
            roughness: 0.14,
            ior: 1.42,
            ..Material::default()
        }
        .with_coat(0.6, 0.03),
    );
    for i in 0..nx {
        for j in 0..ny {
            for k in 0..nz {
                if occ[soft.cell_index(i, j, k)] <= 0.0 {
                    continue;
                }
                let node = |di: usize, dj: usize, dk: usize| -> Vec3 {
                    to_v3(positions[soft.node_index(i + di, j + dj, k + dk)])
                };
                let p000 = node(0, 0, 0);
                let p100 = node(1, 0, 0);
                let p110 = node(1, 1, 0);
                let p010 = node(0, 1, 0);
                let p001 = node(0, 0, 1);
                let p101 = node(1, 0, 1);
                let p111 = node(1, 1, 1);
                let p011 = node(0, 1, 1);
                b.quad(p000, p100, p110, p010, mat);
                b.quad(p001, p011, p111, p101, mat);
                b.quad(p000, p010, p011, p001, mat);
                b.quad(p100, p101, p111, p110, mat);
                b.quad(p000, p001, p101, p100, mat);
                b.quad(p010, p110, p111, p011, mat);
            }
        }
    }
    let floor = b.diffuse([0.26, 0.25, 0.24], 0.7);
    b.floor(0.0, -1.0, 1.5, -1.0, 1.5, floor);
    b.environment([0.05, 0.055, 0.07]);
    point(&mut b, v(0.9, 0.8, 1.1), [18.0, 17.0, 16.0]);
    area(
        &mut b,
        v(0.18, 0.75, 0.18),
        v(0.35, 0.0, 0.0),
        v(0.0, 0.0, 0.35),
        [5.0, 5.2, 5.8],
    );
    let camera = cam(v(0.72, 0.42, 0.98), v(0.18, 0.2, 0.18), 40.0);
    Ok((b, camera))
}

/// A particle liquid block splashing over a metal sphere.
fn sim_liquid() -> Result<(SceneBuilder, Camera)> {
    let mut b = SceneBuilder::new();
    let params = LiquidParams {
        particle_radius: 0.2,
        surface_tension: 0.02,
        kinematic_viscosity: 0.01,
        ..LiquidParams::default()
    };
    let mut liquid = LiquidWorld::new(10, 10, 10, 0.5, DVec3::zero(), params)
        .map_err(|e| scene_error("liquid", e))?;
    liquid.set_colliders(vec![Kinematic::stationary(
        DrapeCollider::sphere(DVec3::new(2.0, 0.6, 2.0), 0.5)
            .map_err(|e| scene_error("liquid collider", e))?,
    )]);
    liquid
        .add_block(
            DVec3::new(1.55, 1.35, 1.55),
            DVec3::new(2.45, 2.25, 2.45),
            0.36,
        )
        .map_err(|e| scene_error("liquid block", e))?;
    let config = FluidStepConfig {
        dt: 1.0 / 60.0,
        substeps: 1,
        solver_iterations: 10,
        seed: 0,
    };
    for _ in 0..30 {
        let _ = liquid
            .step(&config)
            .map_err(|e| scene_error("liquid step", e))?;
    }
    let water = b.tinted_glass([0.5, 0.74, 0.92], 1.33);
    for p in liquid.positions() {
        let c = to_v3(*p);
        if c.is_finite() {
            low_sphere(&mut b, c, 0.19, water, 6, 4);
        }
    }
    let floor = b.diffuse([0.16, 0.17, 0.2], 0.6);
    b.floor(0.0, -1.0, 5.0, -1.0, 5.0, floor);
    let steel = b.metal([0.82, 0.84, 0.88], 0.18);
    b.sphere(v(2.0, 0.6, 2.0), 0.5, steel);
    b.environment([0.06, 0.07, 0.09]);
    point(&mut b, v(3.6, 3.2, 3.8), [55.0, 52.0, 48.0]);
    area(
        &mut b,
        v(2.0, 3.6, 2.0),
        v(1.2, 0.0, 0.0),
        v(0.0, 0.0, 1.2),
        [4.0, 4.4, 5.0],
    );
    let camera = cam(v(2.0, 1.55, 5.0), v(2.0, 0.95, 2.0), 40.0);
    Ok((b, camera))
}

/// A multi-cascade FFT ocean surface under a low sun.
fn sim_ocean() -> Result<(SceneBuilder, Camera)> {
    let mut b = SceneBuilder::new();
    let mut ocean = OceanWorld::new(OceanConfig::default())
        .map_err(|e| scene_error("ocean", e))?;
    let config = FluidStepConfig {
        dt: 1.0 / 30.0,
        substeps: 1,
        solver_iterations: 4,
        seed: 0,
    };
    for _ in 0..30 {
        let _ = ocean
            .step(&config)
            .map_err(|e| scene_error("ocean step", e))?;
    }
    let n = 48usize;
    let size = 24.0f32;
    let water = b.material(Material {
        base_color: Rgb::new(0.04, 0.16, 0.26),
        roughness: 0.03,
        ior: 1.333,
        ..Material::default()
    });
    let vertex = |i: usize, j: usize| -> Vec3 {
        let x = (i as f32 / n as f32 - 0.5) * size;
        let z = (j as f32 / n as f32 - 0.5) * size;
        let h = ocean.height_at(DVec2::new(x as f64, z as f64)) as f32;
        v(x, h, z)
    };
    for j in 0..n {
        for i in 0..n {
            b.quad(
                vertex(i, j),
                vertex(i + 1, j),
                vertex(i + 1, j + 1),
                vertex(i, j + 1),
                water,
            );
        }
    }
    b.environment([0.5, 0.64, 0.82]);
    sun(&mut b, v(0.25, -0.35, -1.0), [3.2, 2.8, 2.2]);
    point(&mut b, v(-6.0, 7.0, -10.0), [80.0, 70.0, 55.0]);
    let camera = cam(v(0.0, 1.5, 12.5), v(0.0, 0.15, 0.0), 45.0);
    Ok((b, camera))
}

/// An ignited fuel bed with rising hot smoke (pyro voxels).
fn sim_fire() -> Result<(SceneBuilder, Camera)> {
    let mut b = SceneBuilder::new();
    let h = 0.35f64;
    let params = PyroParams::default();
    let ignition = params.ignition_temperature;
    let mut pyro = PyroWorld::new(12, 18, 12, h, DVec3::zero(), params)
        .map_err(|e| scene_error("pyro", e))?;
    let base = pyro.grid().cell_center(6, 2, 6);
    pyro.add_fuel(base, 1.1, 3.0)
        .map_err(|e| scene_error("pyro fuel", e))?;
    pyro.ignite(base, 0.7)
        .map_err(|e| scene_error("pyro ignite", e))?;
    let config = FluidStepConfig {
        dt: 1.0 / 30.0,
        substeps: 1,
        solver_iterations: 10,
        seed: 0,
    };
    for _ in 0..10 {
        let _ = pyro
            .step(&config)
            .map_err(|e| scene_error("pyro step", e))?;
    }
    let hot = b.emissive([9.0, 3.4, 0.8]);
    let ember = b.emissive([3.0, 1.1, 0.3]);
    let smoke = b.diffuse([0.14, 0.13, 0.12], 0.95);
    let half = (h * 0.52) as f32;
    let mut emitted = 0usize;
    for k in 0..pyro.smoke().nz() {
        for j in 0..pyro.smoke().ny() {
            for i in 0..pyro.smoke().nx() {
                let density = pyro.smoke().get(i, j, k).unwrap_or(0.0);
                let temp = pyro.temperature().get(i, j, k).unwrap_or(0.0);
                let burning = temp > ignition + 150.0;
                let warm = temp > ignition + 25.0;
                if density < 0.02 && !warm {
                    continue;
                }
                if emitted >= 900 {
                    break;
                }
                let center = to_v3(pyro.grid().cell_center(i, j, k));
                let mat = if burning {
                    hot
                } else if warm {
                    ember
                } else {
                    smoke
                };
                b.box_center(center, Vec3::splat(half), mat);
                emitted += 1;
            }
        }
    }
    let floor = b.diffuse([0.08, 0.08, 0.09], 0.8);
    b.floor(0.0, -3.0, 7.0, -3.0, 7.0, floor);
    let fuel_bed = b.metal([0.12, 0.1, 0.09], 0.6);
    b.box_min_max(v(1.2, 0.0, 1.2), v(3.0, 0.22, 3.0), fuel_bed);
    b.environment([0.01, 0.012, 0.018]);
    point(&mut b, v(2.1, 1.4, 2.1), [26.0, 10.0, 3.0]);
    point(&mut b, v(4.5, 3.5, 4.5), [10.0, 11.0, 14.0]);
    let camera = cam(v(2.1, 2.1, 6.4), v(2.1, 1.5, 2.1), 40.0);
    Ok((b, camera))
}

/// Fountain, billow, puff and debris emitters in one scene.
fn sim_particles() -> Result<(SceneBuilder, Camera)> {
    let mut b = SceneBuilder::new();
    let emitters = vec![
        Emitter::fountain(
            DVec3::new(-0.9, 0.1, 0.0),
            DVec3::new(0.0, 1.0, 0.0),
            3.6,
            0.35,
            40.0,
            1.4,
            0.05,
            ParticleKind::Debris,
        ),
        Emitter::billow(DVec3::new(0.7, 0.3, -0.3), 0.25, 0.9, 12.0, 2.5, 0.28),
        Emitter::puff_jet(
            DVec3::new(0.0, 0.4, 0.6),
            DVec3::new(0.2, 1.0, -0.4),
            2.2,
            0.25,
            0.5,
            8,
            1.2,
            0.16,
        ),
        Emitter::debris(DVec3::new(1.1, 0.6, 0.4), 0.2, 1.4, 18.0, 1.6, 0.05),
    ];
    let params = ParticleParams {
        max_particles: 600,
        ..ParticleParams::default()
    };
    let mut system = ParticleSystem::new(emitters, params)
        .map_err(|e| scene_error("particles", e))?;
    let config = PhysicsStepConfig {
        dt: 1.0 / 60.0,
        substeps: 1,
        solver_iterations: 4,
        seed: 0,
    };
    for _ in 0..40 {
        let _ = system.step(&config);
    }
    let billow_mat = b.diffuse([0.78, 0.8, 0.82], 0.9);
    let puff_mat = b.diffuse([0.9, 0.88, 0.85], 0.8);
    let debris_mat = b.glossy([0.75, 0.35, 0.12], 0.3, 1.5);
    for p in system.render_particles().iter().take(320) {
        let mat = match p.kind {
            ParticleKind::Billow => billow_mat,
            ParticleKind::Puff => puff_mat,
            ParticleKind::Debris => debris_mat,
        };
        let size = p.size.max(0.012);
        low_sphere(&mut b, p.position, size, mat, 6, 4);
    }
    let floor = b.diffuse([0.2, 0.21, 0.24], 0.75);
    b.floor(0.0, -3.0, 3.5, -2.5, 2.5, floor);
    b.environment([0.06, 0.065, 0.08]);
    point(&mut b, v(1.8, 2.0, 2.2), [42.0, 40.0, 36.0]);
    area(
        &mut b,
        v(0.0, 2.4, -0.4),
        v(1.2, 0.0, 0.0),
        v(0.0, 0.0, 0.8),
        [4.0, 4.2, 4.6],
    );
    let camera = cam(v(0.1, 1.1, 3.6), v(0.1, 0.85, 0.0), 42.0);
    Ok((b, camera))
}

/// Build the scene and default camera for simulation demo `id`.
pub fn build_sim(id: SimId) -> Result<SimScene> {
    let (builder, camera) = match id {
        SimId::Cloth => sim_cloth()?,
        SimId::Drape => sim_drape()?,
        SimId::Shatter => sim_shatter()?,
        SimId::Hair => sim_hair()?,
        SimId::Tree => sim_tree()?,
        SimId::Snow => sim_snow()?,
        SimId::Sand => sim_sand()?,
        SimId::Soft => sim_soft()?,
        SimId::Liquid => sim_liquid()?,
        SimId::Ocean => sim_ocean()?,
        SimId::Fire => sim_fire()?,
        SimId::Particles => sim_particles()?,
    };
    let scene = builder.finish()?;
    Ok(SimScene {
        id,
        scene,
        camera,
        width: 960,
        height: 640,
        samples: 64,
    })
}

/// Build simulation demo `id` and render a preview at `width x height`.
pub fn render_sim_preview(
    id: SimId,
    width: usize,
    height: usize,
    samples: u32,
) -> Result<FrameBuffer> {
    let demo = build_sim(id)?;
    render_scene(&demo.scene, &demo.camera, width, height, samples)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sim_catalog_lists_unique_demos() {
        let list = sim_catalog();
        assert_eq!(list.len(), SimId::ALL.len());
        let mut slugs: Vec<&str> = list.iter().map(|info| info.slug).collect();
        slugs.sort_unstable();
        slugs.dedup();
        assert_eq!(slugs.len(), list.len());
        for info in &list {
            assert!(!info.title.is_empty());
            assert!(!info.category.is_empty());
            assert!(!info.summary.is_empty());
            assert_eq!(SimId::from_slug(info.slug), Some(info.id));
            assert!(!info.id.slug().is_empty());
            assert!(!info.id.title().is_empty());
            assert!(!info.id.category().is_empty());
            assert!(!info.id.summary().is_empty());
        }
        assert_eq!(SimId::from_slug("does-not-exist"), None);
    }

    #[test]
    fn every_sim_builds_a_valid_scene() {
        for id in SimId::ALL {
            let demo =
                build_sim(id).unwrap_or_else(|e| panic!("{}: {e}", id.slug()));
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
    fn sim_previews_render_visible_light() {
        for id in SimId::ALL {
            let frame = render_sim_preview(id, 24, 16, 1)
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
    fn sim_build_is_deterministic() {
        for id in [SimId::Cloth, SimId::Shatter, SimId::Fire] {
            let a = render_sim_preview(id, 20, 14, 1).expect("render a");
            let b = render_sim_preview(id, 20, 14, 1).expect("render b");
            assert_eq!(
                a.hash(),
                b.hash(),
                "{} is not deterministic",
                id.slug()
            );
            assert_eq!(a, b);
        }
    }
}
