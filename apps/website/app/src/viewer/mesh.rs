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

//! Procedural primitives for the website 3D viewer.
//!
//! Every generator returns interleaved triangle soup (`positions` + `normals`
//! in `f32`) plus a line-list wireframe so the viewer can upload the same
//! buffers to WebGL without any JavaScript glue.

use montrs_math::Vec3;

/// CPU-side mesh data ready for upload.
#[derive(Clone, Debug, Default)]
pub struct MeshData {
    /// Flat `[x, y, z, ...]` triangle positions.
    pub positions: Vec<f32>,
    /// Flat `[nx, ny, nz, ...]` per-vertex normals.
    pub normals: Vec<f32>,
}

impl MeshData {
    /// Build the line list that outlines every triangle edge.
    pub fn wire_positions(&self) -> Vec<f32> {
        let mut out = Vec::with_capacity(self.positions.len() * 2);
        for chunk in self.positions.chunks_exact(9) {
            let a = &chunk[0..3];
            let b = &chunk[3..6];
            let c = &chunk[6..9];
            out.extend_from_slice(a);
            out.extend_from_slice(b);
            out.extend_from_slice(b);
            out.extend_from_slice(c);
            out.extend_from_slice(c);
            out.extend_from_slice(a);
        }
        out
    }
}

fn push_tri(mesh: &mut MeshData, a: Vec3, b: Vec3, c: Vec3) {
    for v in [a, b, c] {
        mesh.positions.extend_from_slice(&[v.x, v.y, v.z]);
        mesh.normals.extend_from_slice(&[v.x, v.y, v.z]);
    }
}

/// UV sphere of unit radius.
pub fn make_sphere(segments: u32, rings: u32) -> MeshData {
    let mut mesh = MeshData::default();
    let point = |theta: f32, phi: f32| {
        Vec3::new(
            theta.sin() * phi.cos(),
            theta.cos(),
            theta.sin() * phi.sin(),
        )
    };
    for i in 0..rings {
        let t1 = (i as f32 / rings as f32) * core::f32::consts::PI;
        let t2 = ((i + 1) as f32 / rings as f32) * core::f32::consts::PI;
        for j in 0..segments {
            let p1 = (j as f32 / segments as f32) * core::f32::consts::TAU;
            let p2 =
                ((j + 1) as f32 / segments as f32) * core::f32::consts::TAU;
            let a = point(t1, p1);
            let b = point(t2, p1);
            let c = point(t2, p2);
            let d = point(t1, p2);
            if i + 1 < rings {
                push_tri(&mut mesh, a, b, c);
            }
            if i > 0 {
                push_tri(&mut mesh, a, c, d);
            }
        }
    }
    mesh
}

/// Unit cube centred on the origin (half-extent 0.5).
pub fn make_box() -> MeshData {
    let mut mesh = MeshData::default();
    let s = 0.5_f32;
    let mut face = |a: Vec3, b: Vec3, c: Vec3, d: Vec3, normal: Vec3| {
        for v in [a, b, c, a, c, d] {
            mesh.positions.extend_from_slice(&[v.x, v.y, v.z]);
            mesh.normals
                .extend_from_slice(&[normal.x, normal.y, normal.z]);
        }
    };
    let p = |x: f32, y: f32, z: f32| Vec3::new(x, y, z);
    face(
        p(-s, -s, s),
        p(s, -s, s),
        p(s, s, s),
        p(-s, s, s),
        p(0.0, 0.0, 1.0),
    );
    face(
        p(s, -s, -s),
        p(-s, -s, -s),
        p(-s, s, -s),
        p(s, s, -s),
        p(0.0, 0.0, -1.0),
    );
    face(
        p(-s, s, s),
        p(s, s, s),
        p(s, s, -s),
        p(-s, s, -s),
        p(0.0, 1.0, 0.0),
    );
    face(
        p(-s, -s, -s),
        p(s, -s, -s),
        p(s, -s, s),
        p(-s, -s, s),
        p(0.0, -1.0, 0.0),
    );
    face(
        p(s, -s, s),
        p(s, -s, -s),
        p(s, s, -s),
        p(s, s, s),
        p(1.0, 0.0, 0.0),
    );
    face(
        p(-s, -s, -s),
        p(-s, -s, s),
        p(-s, s, s),
        p(-s, s, -s),
        p(-1.0, 0.0, 0.0),
    );
    mesh
}

/// Unit-height cylinder (or cone when `r_top` is small) centred on the origin.
pub fn make_cylinder(segments: u32, r_top: f32, r_bottom: f32) -> MeshData {
    let mut mesh = MeshData::default();
    let mut push = |v: Vec3, n: Vec3| {
        mesh.positions.extend_from_slice(&[v.x, v.y, v.z]);
        mesh.normals.extend_from_slice(&[n.x, n.y, n.z]);
    };
    for i in 0..segments {
        let a1 = (i as f32 / segments as f32) * core::f32::consts::TAU;
        let a2 = ((i + 1) as f32 / segments as f32) * core::f32::consts::TAU;
        let (c1, s1) = (a1.cos(), a1.sin());
        let (c2, s2) = (a2.cos(), a2.sin());
        let t1 = Vec3::new(c1 * r_top, 0.5, s1 * r_top);
        let t2 = Vec3::new(c2 * r_top, 0.5, s2 * r_top);
        let b1 = Vec3::new(c1 * r_bottom, -0.5, s1 * r_bottom);
        let b2 = Vec3::new(c2 * r_bottom, -0.5, s2 * r_bottom);
        let slope = r_bottom - r_top;
        let n1 = Vec3::new(c1, slope, s1).normalize_or_zero();
        let n2 = Vec3::new(c2, slope, s2).normalize_or_zero();
        push(t1, n1);
        push(b1, n1);
        push(b2, n2);
        push(t1, n1);
        push(b2, n2);
        push(t2, n2);
        if r_top > 0.001 {
            push(Vec3::new(0.0, 0.5, 0.0), Vec3::new(0.0, 1.0, 0.0));
            push(t2, Vec3::new(0.0, 1.0, 0.0));
            push(t1, Vec3::new(0.0, 1.0, 0.0));
        }
        if r_bottom > 0.001 {
            push(Vec3::new(0.0, -0.5, 0.0), Vec3::new(0.0, -1.0, 0.0));
            push(b1, Vec3::new(0.0, -1.0, 0.0));
            push(b2, Vec3::new(0.0, -1.0, 0.0));
        }
    }
    mesh
}

/// Torus of major radius `major` and tube radius `minor` in the XY plane.
pub fn make_torus(
    major: f32,
    minor: f32,
    segments: u32,
    tube: u32,
) -> MeshData {
    let mut mesh = MeshData::default();
    let pt = |u: f32, v: f32| {
        let (cu, su) = (u.cos(), u.sin());
        let (cv, sv) = (v.cos(), v.sin());
        (
            Vec3::new(
                (major + minor * cv) * cu,
                (major + minor * cv) * su,
                minor * sv,
            ),
            Vec3::new(cv * cu, cv * su, sv),
        )
    };
    let mut push = |v: (Vec3, Vec3)| {
        mesh.positions.extend_from_slice(&[v.0.x, v.0.y, v.0.z]);
        mesh.normals.extend_from_slice(&[v.1.x, v.1.y, v.1.z]);
    };
    for i in 0..segments {
        let u1 = (i as f32 / segments as f32) * core::f32::consts::TAU;
        let u2 = ((i + 1) as f32 / segments as f32) * core::f32::consts::TAU;
        for j in 0..tube {
            let v1 = (j as f32 / tube as f32) * core::f32::consts::TAU;
            let v2 = ((j + 1) as f32 / tube as f32) * core::f32::consts::TAU;
            let a = pt(u1, v1);
            let b = pt(u1, v2);
            let c = pt(u2, v2);
            let d = pt(u2, v1);
            push(a);
            push(b);
            push(c);
            push(a);
            push(c);
            push(d);
        }
    }
    mesh
}

/// Horizontal ground grid centred at `center` with its plane at height `y`.
pub fn make_grid(center: Vec3, y: f32, size: f32, divisions: u32) -> Vec<f32> {
    let mut out = Vec::new();
    let half = size;
    let step = (size * 2.0) / divisions as f32;
    for i in 0..=divisions {
        let v = -half + i as f32 * step;
        out.extend_from_slice(&[
            center.x - half,
            y,
            center.z + v,
            center.x + half,
            y,
            center.z + v,
        ]);
        out.extend_from_slice(&[
            center.x + v,
            y,
            center.z - half,
            center.x + v,
            y,
            center.z + half,
        ]);
    }
    out
}
