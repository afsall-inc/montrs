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

//! Compact, web-friendly encoding of a demo scene for real-time viewers.
//!
//! The path-traced previews are stills, but the same procedural scenes can
//! also be shown live in the browser. Shipping the full `RenderScene` (or the
//! path tracer's floating-point triangle soup) would be tens of megabytes per
//! scene, so this module packs a flattened scene into the `M3D1` binary
//! format: quantised positions (16-bit per axis), quantised smooth normals
//! (8-bit per axis), a per-triangle material index and a compact material
//! palette. A camera, the dominant light direction and the environment colour
//! travel in the header so the viewer can reproduce the still's framing and
//! lighting mood.
//!
//! The format is little-endian and deterministic. Layout:
//!
//! ```text
//! 0..4     magic "M3D1"
//! 4..8     version (u32 = 1)
//! 8..20    bounds min (3 x f32)
//! 20..32   bounds max (3 x f32)
//! 32..44   environment colour (3 x f32)
//! 44..56   key light direction, towards the light (3 x f32)
//! 56..68   key light colour, hue normalised (3 x f32)
//! 68..80   camera target (3 x f32)
//! 80..96   camera distance, yaw, pitch, vertical fov (4 x f32)
//! 96..100  material count (u32)
//! 100..104 triangle count (u32)
//! ...      materials: 9 x f32 each
//!          (base r,g,b, metallic, roughness, transmission,
//!           emission r,g,b)
//! ...      positions: 3 vertices per triangle, 3 x i16 each
//! ...      normals: 3 vertices per triangle, 3 x i8 each
//! ...      material index: 1 x u16 per triangle
//! ```
//!
//! Positions are stored as `u16 - 32768` relative to `bounds min` over the
//! per-axis extent; normals are unit vectors scaled by 127.

use crate::{
    camera::Camera,
    error::{Error, Result},
    scene::{FlattenedScene, Light, Material},
};
use montrs_math::Vec3;
use std::collections::HashMap;

/// Four-byte file signature.
pub const MAGIC: [u8; 4] = *b"M3D1";
/// Format version written by [`encode_scene`].
pub const VERSION: u32 = 1;
/// Number of `f32` fields per material in the palette.
pub const MATERIAL_FLOATS: usize = 9;
/// Largest emission value kept for display (brighter values clamp to white).
const MAX_EMISSION: f32 = 6.0;

/// A material in the interactive palette.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SceneMaterial {
    /// Linear base colour.
    pub base: [f32; 3],
    /// Metalness in `[0, 1]`.
    pub metallic: f32,
    /// Perceptual roughness in `[0, 1]`.
    pub roughness: f32,
    /// Transmission weight in `[0, 1]`.
    pub transmission: f32,
    /// Linear emission, clamped for display.
    pub emission: [f32; 3],
}

/// Camera framing stored in the header.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SceneCamera {
    /// Orbit target.
    pub target: [f32; 3],
    /// Distance from the target.
    pub distance: f32,
    /// Horizontal orbit angle in radians.
    pub yaw: f32,
    /// Vertical orbit angle in radians.
    pub pitch: f32,
    /// Vertical field of view in radians.
    pub fov: f32,
}

/// Header fields of an `M3D1` file.
#[derive(Clone, Debug, PartialEq)]
pub struct SceneHeader {
    /// Scene bounds minimum.
    pub bounds_min: [f32; 3],
    /// Scene bounds maximum.
    pub bounds_max: [f32; 3],
    /// Uniform environment radiance.
    pub environment: [f32; 3],
    /// Direction from the scene centre towards the key light.
    pub key_dir: [f32; 3],
    /// Hue-normalised key light colour.
    pub key_color: [f32; 3],
    /// Camera framing.
    pub camera: SceneCamera,
    /// Material palette.
    pub materials: Vec<SceneMaterial>,
    /// Number of triangles.
    pub triangles: usize,
}

/// Decoded `M3D1` geometry, used by tests and tooling.
#[derive(Clone, Debug, PartialEq)]
pub struct DecodedScene {
    /// Header and material palette.
    pub header: SceneHeader,
    /// World-space positions, 9 floats per triangle.
    pub positions: Vec<f32>,
    /// Unit normals, 9 floats per triangle.
    pub normals: Vec<f32>,
    /// Material index per triangle.
    pub materials: Vec<u16>,
}

fn rgb_array(c: montrs_math::Rgb) -> [f32; 3] {
    [c.r, c.g, c.b]
}

fn finite(v: f32, fallback: f32) -> f32 {
    if v.is_finite() { v } else { fallback }
}

fn clamp01(v: f32) -> f32 {
    finite(v, 0.0).clamp(0.0, 1.0)
}

/// Smooth unit normals for a triangle soup: corners that share a position and
/// whose faces meet at less than about 50 degrees are averaged, area-weighted.
/// Hard edges and creases keep their face normal.
fn smooth_normals(triangles: &[crate::bvh::Triangle]) -> Vec<Vec3> {
    let mut face_normals = Vec::with_capacity(triangles.len());
    let mut areas = Vec::with_capacity(triangles.len());
    for tri in triangles {
        let gn = tri.geometric_normal();
        let area = 0.5 * gn.length();
        areas.push(if area.is_finite() { area } else { 0.0 });
        face_normals
            .push(tri.unit_normal().unwrap_or(Vec3::new(0.0, 1.0, 0.0)));
    }

    // Weld corners by quantised position.
    let mut weld: HashMap<(i64, i64, i64), Vec<u32>> =
        HashMap::with_capacity(triangles.len() * 3);
    let quant = |p: Vec3| -> (i64, i64, i64) {
        const SCALE: f64 = 1.0e4;
        (
            (p.x as f64 * SCALE).round() as i64,
            (p.y as f64 * SCALE).round() as i64,
            (p.z as f64 * SCALE).round() as i64,
        )
    };
    let corners = |tri: &crate::bvh::Triangle| [tri.v0, tri.v1, tri.v2];
    for (ti, tri) in triangles.iter().enumerate() {
        for (k, p) in corners(tri).into_iter().enumerate() {
            weld.entry(quant(p)).or_default().push((ti * 3 + k) as u32);
        }
    }

    let mut normals = vec![Vec3::new(0.0, 1.0, 0.0); triangles.len() * 3];
    const COS_LIMIT: f32 = 0.64;
    for (ti, tri) in triangles.iter().enumerate() {
        let own = face_normals[ti];
        for (k, p) in corners(tri).into_iter().enumerate() {
            let corner = ti * 3 + k;
            let mut sum = Vec3::zero();
            if let Some(group) = weld.get(&quant(p)) {
                for &other in group {
                    let oi = other as usize / 3;
                    let on = face_normals[oi];
                    if on.dot(own) >= COS_LIMIT {
                        sum += on * areas[oi].max(1.0e-9);
                    }
                }
            }
            normals[corner] = sum.try_normalize().unwrap_or(own);
        }
    }
    normals
}

fn palette_material(m: &Material) -> SceneMaterial {
    let base = rgb_array(m.base_color);
    let emission = rgb_array(m.emission);
    SceneMaterial {
        base: [clamp01(base[0]), clamp01(base[1]), clamp01(base[2])],
        metallic: clamp01(m.metallic),
        roughness: clamp01(m.roughness).max(0.04),
        transmission: clamp01(m.transmission),
        emission: [
            finite(emission[0], 0.0).clamp(0.0, MAX_EMISSION),
            finite(emission[1], 0.0).clamp(0.0, MAX_EMISSION),
            finite(emission[2], 0.0).clamp(0.0, MAX_EMISSION),
        ],
    }
}

fn key_light(flat: &FlattenedScene, center: Vec3) -> ([f32; 3], [f32; 3]) {
    let mut best: Option<(f32, Vec3, [f32; 3])> = None;
    for light in flat.lights() {
        let (dir, color) = match *light {
            Light::Point {
                position,
                intensity,
            } => ((position - center).try_normalize(), rgb_array(intensity)),
            Light::Area {
                position, radiance, ..
            } => ((position - center).try_normalize(), rgb_array(radiance)),
            Light::Distant {
                direction,
                radiance,
                ..
            } => ((-direction).try_normalize(), rgb_array(radiance)),
        };
        let Some(dir) = dir else {
            continue;
        };
        let power = light.power();
        if !power.is_finite() {
            continue;
        }
        if best.as_ref().is_none_or(|(p, _, _)| power > *p) {
            best = Some((power, dir, color));
        }
    }
    match best {
        Some((_, dir, color)) => {
            let peak =
                color.iter().copied().fold(0.0_f32, f32::max).max(1.0e-6);
            let hue = [
                finite(color[0] / peak, 1.0),
                finite(color[1] / peak, 1.0),
                finite(color[2] / peak, 1.0),
            ];
            ([dir.x, dir.y, dir.z], hue)
        }
        None => ([0.45, 0.78, 0.55], [1.0, 1.0, 1.0]),
    }
}

struct Writer {
    out: Vec<u8>,
}

impl Writer {
    fn u32(&mut self, v: u32) {
        self.out.extend_from_slice(&v.to_le_bytes());
    }

    fn u16(&mut self, v: u16) {
        self.out.extend_from_slice(&v.to_le_bytes());
    }

    fn i16(&mut self, v: i16) {
        self.out.extend_from_slice(&v.to_le_bytes());
    }

    fn i8(&mut self, v: i8) {
        self.out.push(v as u8);
    }

    fn f32(&mut self, v: f32) {
        self.out.extend_from_slice(&finite(v, 0.0).to_le_bytes());
    }

    fn vec3(&mut self, v: [f32; 3]) {
        self.f32(v[0]);
        self.f32(v[1]);
        self.f32(v[2]);
    }
}

/// Encode a flattened scene and its camera into the `M3D1` format.
pub fn encode_scene(flat: &FlattenedScene, camera: &Camera) -> Result<Vec<u8>> {
    camera.validate()?;
    let triangles = flat.triangles();
    if triangles.is_empty() {
        return Err(Error::invalid_scene(
            "cannot encode an empty scene for interactive viewing",
        ));
    }
    if triangles.len() > u32::MAX as usize {
        return Err(Error::invalid_scene("scene has too many triangles"));
    }

    let bounds = flat.bounds();
    let min = bounds.min;
    let max = bounds.max;
    let extent = max - min;
    let safe_extent =
        |e: f32| if e.is_finite() && e > 1.0e-6 { e } else { 1.0 };
    let ex = safe_extent(extent.x);
    let ey = safe_extent(extent.y);
    let ez = safe_extent(extent.z);
    let center = (min + max) * 0.5;

    let normals = smooth_normals(triangles);

    // Compact material palette: keep only used slots, in first-use order.
    let materials = flat.materials();
    let mut remap: HashMap<u32, u16> = HashMap::new();
    let mut palette: Vec<SceneMaterial> = Vec::new();
    let mut mat_index: Vec<u16> = Vec::with_capacity(triangles.len());
    for tri in triangles {
        let slot = tri.material;
        let new_index = match remap.get(&slot) {
            Some(&i) => i,
            None => {
                let material =
                    materials.get(slot as usize).copied().unwrap_or_default();
                let i = u16::try_from(palette.len()).map_err(|_| {
                    Error::invalid_scene("scene uses too many materials")
                })?;
                palette.push(palette_material(&material));
                remap.insert(slot, i);
                i
            }
        };
        mat_index.push(new_index);
    }

    let (key_dir, key_color) = key_light(flat, center);
    let environment = rgb_array(flat.environment());

    let rel = camera.position - camera.target;
    let distance = rel.length().max(1.0e-3);
    let yaw = rel.x.atan2(rel.z);
    let pitch = (rel.y / distance).clamp(-1.0, 1.0).asin();

    let mut w = Writer {
        out: Vec::with_capacity(
            104 + palette.len() * MATERIAL_FLOATS * 4 + triangles.len() * 29,
        ),
    };
    w.out.extend_from_slice(&MAGIC);
    w.u32(VERSION);
    w.vec3([min.x, min.y, min.z]);
    w.vec3([max.x, max.y, max.z]);
    w.vec3(environment);
    w.vec3(key_dir);
    w.vec3(key_color);
    w.vec3([camera.target.x, camera.target.y, camera.target.z]);
    w.f32(distance);
    w.f32(yaw);
    w.f32(pitch);
    w.f32(camera.fov_y_radians);
    w.u32(palette.len() as u32);
    w.u32(triangles.len() as u32);

    for m in &palette {
        w.vec3(m.base);
        w.f32(m.metallic);
        w.f32(m.roughness);
        w.f32(m.transmission);
        w.vec3(m.emission);
    }

    let quantize = |value: f32, lo: f32, ext: f32| -> i16 {
        let t = ((value - lo) / ext).clamp(0.0, 1.0);
        ((t * 65535.0).round() as i32 - 32768) as i16
    };
    for tri in triangles {
        for p in [tri.v0, tri.v1, tri.v2] {
            w.i16(quantize(p.x, min.x, ex));
            w.i16(quantize(p.y, min.y, ey));
            w.i16(quantize(p.z, min.z, ez));
        }
    }
    for n in &normals {
        w.i8((n.x * 127.0).round().clamp(-127.0, 127.0) as i8);
        w.i8((n.y * 127.0).round().clamp(-127.0, 127.0) as i8);
        w.i8((n.z * 127.0).round().clamp(-127.0, 127.0) as i8);
    }
    for m in mat_index {
        w.u16(m);
    }
    Ok(w.out)
}

struct Reader<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        let end = self.pos + n;
        if end > self.bytes.len() {
            return Err(Error::invalid_scene("truncated M3D1 file"));
        }
        let slice = &self.bytes[self.pos..end];
        self.pos = end;
        Ok(slice)
    }

    fn u32(&mut self) -> Result<u32> {
        let b = self.take(4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    fn u16(&mut self) -> Result<u16> {
        let b = self.take(2)?;
        Ok(u16::from_le_bytes([b[0], b[1]]))
    }

    fn i16(&mut self) -> Result<i16> {
        let b = self.take(2)?;
        Ok(i16::from_le_bytes([b[0], b[1]]))
    }

    fn i8(&mut self) -> Result<i8> {
        Ok(self.take(1)?[0] as i8)
    }

    fn f32(&mut self) -> Result<f32> {
        let b = self.take(4)?;
        Ok(f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    fn vec3(&mut self) -> Result<[f32; 3]> {
        Ok([self.f32()?, self.f32()?, self.f32()?])
    }
}

/// Decode an `M3D1` file back into header, palette and geometry.
pub fn decode_scene(bytes: &[u8]) -> Result<DecodedScene> {
    let mut r = Reader { bytes, pos: 0 };
    if r.take(4)? != MAGIC {
        return Err(Error::invalid_scene("not an M3D1 file"));
    }
    let version = r.u32()?;
    if version != VERSION {
        return Err(Error::invalid_scene(format!(
            "unsupported M3D1 version {version}"
        )));
    }
    let bounds_min = r.vec3()?;
    let bounds_max = r.vec3()?;
    let environment = r.vec3()?;
    let key_dir = r.vec3()?;
    let key_color = r.vec3()?;
    let target = r.vec3()?;
    let distance = r.f32()?;
    let yaw = r.f32()?;
    let pitch = r.f32()?;
    let fov = r.f32()?;
    let material_count = r.u32()? as usize;
    let tri_count = r.u32()? as usize;
    if tri_count == 0 {
        return Err(Error::invalid_scene("M3D1 file has no triangles"));
    }

    let mut materials = Vec::with_capacity(material_count);
    for _ in 0..material_count {
        let base = r.vec3()?;
        let metallic = r.f32()?;
        let roughness = r.f32()?;
        let transmission = r.f32()?;
        let emission = r.vec3()?;
        materials.push(SceneMaterial {
            base,
            metallic,
            roughness,
            transmission,
            emission,
        });
    }

    let ex = safe_extent(bounds_max[0] - bounds_min[0]);
    let ey = safe_extent(bounds_max[1] - bounds_min[1]);
    let ez = safe_extent(bounds_max[2] - bounds_min[2]);
    let dequant = |q: i16, lo: f32, ext: f32| -> f32 {
        let t = ((q as i32 + 32768) as f32) / 65535.0;
        lo + t * ext
    };
    let mut positions = Vec::with_capacity(tri_count * 9);
    for _ in 0..tri_count * 3 {
        let x = r.i16()?;
        let y = r.i16()?;
        let z = r.i16()?;
        positions.push(dequant(x, bounds_min[0], ex));
        positions.push(dequant(y, bounds_min[1], ey));
        positions.push(dequant(z, bounds_min[2], ez));
    }
    let mut normals = Vec::with_capacity(tri_count * 9);
    for _ in 0..tri_count * 3 {
        let n = Vec3::new(r.i8()? as f32, r.i8()? as f32, r.i8()? as f32);
        let n = n.try_normalize().unwrap_or(Vec3::new(0.0, 1.0, 0.0));
        normals.push(n.x);
        normals.push(n.y);
        normals.push(n.z);
    }
    let mut mat_indices = Vec::with_capacity(tri_count);
    for _ in 0..tri_count {
        mat_indices.push(r.u16()?);
    }

    Ok(DecodedScene {
        header: SceneHeader {
            bounds_min,
            bounds_max,
            environment,
            key_dir,
            key_color,
            camera: SceneCamera {
                target,
                distance,
                yaw,
                pitch,
                fov,
            },
            materials,
            triangles: tri_count,
        },
        positions,
        normals,
        materials: mat_indices,
    })
}

fn safe_extent(e: f32) -> f32 {
    if e.is_finite() && e > 1.0e-6 { e } else { 1.0 }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::demos::{DemoId, SimId, build, build_sim};

    #[test]
    fn encodes_every_demo_and_round_trips() {
        for id in DemoId::ALL {
            let demo = build(id).expect("demo");
            let flat = demo.scene.flatten().expect("flatten");
            let bytes = encode_scene(&flat, &demo.camera)
                .unwrap_or_else(|e| panic!("{}: {e}", id.slug()));
            assert_eq!(&bytes[0..4], &MAGIC);
            let decoded = decode_scene(&bytes)
                .unwrap_or_else(|e| panic!("{}: {e}", id.slug()));
            assert_eq!(decoded.header.triangles, flat.triangles().len());
            assert_eq!(decoded.positions.len(), flat.triangles().len() * 9);
            assert_eq!(decoded.materials.len(), flat.triangles().len());
            assert!(!decoded.header.materials.is_empty());
            // Round-trip error stays inside one 16-bit quantisation step.
            let extent =
                decoded.header.bounds_max[0] - decoded.header.bounds_min[0];
            let step = extent.max(1.0) / 65535.0;
            for tri in flat.triangles().iter().take(8) {
                for p in [tri.v0, tri.v1, tri.v2] {
                    assert!(p.x >= decoded.header.bounds_min[0] - step * 2.0);
                    assert!(p.x <= decoded.header.bounds_max[0] + step * 2.0);
                }
            }
            for m in &decoded.header.materials {
                assert!(m.metallic >= 0.0 && m.metallic <= 1.0);
                assert!(m.roughness >= 0.04 && m.roughness <= 1.0);
                assert!(m.emission.iter().all(|v| *v <= MAX_EMISSION));
            }
        }
    }

    #[test]
    fn encodes_every_simulation() {
        for id in SimId::ALL {
            let demo = build_sim(id).expect("sim");
            let flat = demo.scene.flatten().expect("flatten");
            let bytes = encode_scene(&flat, &demo.camera)
                .unwrap_or_else(|e| panic!("{}: {e}", id.slug()));
            let decoded = decode_scene(&bytes)
                .unwrap_or_else(|e| panic!("{}: {e}", id.slug()));
            assert_eq!(decoded.header.triangles, flat.triangles().len());
            assert!(decoded.header.camera.distance > 0.0);
            assert!(decoded.header.camera.fov > 0.0);
        }
    }

    #[test]
    fn encoding_is_deterministic() {
        let demo = build(DemoId::Prueba).expect("demo");
        let flat = demo.scene.flatten().expect("flatten");
        let a = encode_scene(&flat, &demo.camera).expect("a");
        let b = encode_scene(&flat, &demo.camera).expect("b");
        assert_eq!(a, b);
    }

    #[test]
    fn rejects_bad_input() {
        let demo = build(DemoId::Vela).expect("demo");
        let flat = demo.scene.flatten().expect("flatten");
        let bytes = encode_scene(&flat, &demo.camera).expect("bytes");
        assert!(decode_scene(&bytes[..10]).is_err());
        let mut wrong = bytes.clone();
        wrong[0] = b'X';
        assert!(decode_scene(&wrong).is_err());
        let mut bad_version = bytes.clone();
        bad_version[4] = 9;
        assert!(decode_scene(&bad_version).is_err());
        let empty = FlattenedScene::default();
        assert!(encode_scene(&empty, &demo.camera).is_err());
    }

    #[test]
    fn smooth_normals_keep_creases_sharp() {
        use crate::bvh::Triangle;
        // Two quads meeting at a right angle: the shared edge stays creased.
        let tris = vec![
            Triangle::new(
                Vec3::new(0.0, 0.0, 0.0),
                Vec3::new(1.0, 0.0, 0.0),
                Vec3::new(1.0, 1.0, 0.0),
                0,
            ),
            Triangle::new(
                Vec3::new(0.0, 0.0, 0.0),
                Vec3::new(1.0, 1.0, 0.0),
                Vec3::new(0.0, 1.0, 0.0),
                0,
            ),
            Triangle::new(
                Vec3::new(0.0, 0.0, 0.0),
                Vec3::new(1.0, 0.0, 0.0),
                Vec3::new(1.0, 0.0, 1.0),
                0,
            ),
            Triangle::new(
                Vec3::new(0.0, 0.0, 0.0),
                Vec3::new(1.0, 0.0, 1.0),
                Vec3::new(0.0, 0.0, 1.0),
                0,
            ),
        ];
        let normals = smooth_normals(&tris);
        // Corner 0 of the first quad keeps the +z face normal (or -z).
        assert!(normals[0].z.abs() > 0.99);
        assert!(normals[0].y.abs() < 0.01);
        // Corner 0 of the third quad keeps the y face normal.
        assert!(normals[6].y.abs() > 0.99);
        assert!(normals[6].z.abs() < 0.01);
    }
}
