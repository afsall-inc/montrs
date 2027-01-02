// This file is part of montrs.
// Copyright (C) 2026-Present Afsall Inc.
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Decoder for the `M3D1` interactive scene files exported by
//! `montrs-3d`'s `export_demo_scenes` example.
//!
//! The format is documented in `packages/montrs-3d/src/interactive.rs`.
//! Geometry arrives quantised (16-bit positions, 8-bit normals) with a
//! per-triangle material index; this module expands it into the vertex
//! attribute streams the WebGL shader consumes and splits translucent
//! triangles into a second draw batch.

/// One material from the scene palette.
#[derive(Clone, Copy, Debug, Default)]
pub struct SceneMaterial {
    pub base: [f32; 3],
    pub metallic: f32,
    pub roughness: f32,
    pub transmission: f32,
    pub emission: [f32; 3],
}

/// Expanded per-vertex attribute streams for one draw batch.
#[derive(Clone, Debug, Default)]
pub struct SceneBuffers {
    pub positions: Vec<f32>,
    pub normals: Vec<f32>,
    pub colors: Vec<f32>,
    pub emission: Vec<f32>,
    /// `[metallic, roughness, transmission]` per vertex.
    pub params: Vec<f32>,
}

impl SceneBuffers {
    pub fn is_empty(&self) -> bool {
        self.positions.is_empty()
    }

    pub fn vertex_count(&self) -> i32 {
        (self.positions.len() / 3) as i32
    }
}

/// A decoded scene file.
#[derive(Clone, Debug)]
pub struct SceneData {
    pub bounds_min: [f32; 3],
    pub bounds_max: [f32; 3],
    pub environment: [f32; 3],
    pub key_dir: [f32; 3],
    pub key_color: [f32; 3],
    pub cam_target: [f32; 3],
    pub cam_dist: f32,
    pub cam_yaw: f32,
    pub cam_pitch: f32,
    pub cam_fov: f32,
    pub opaque: SceneBuffers,
    pub glass: SceneBuffers,
    pub materials: Vec<SceneMaterial>,
}

struct Cursor<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Cursor<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], String> {
        let end = self.pos + n;
        if end > self.bytes.len() {
            return Err("truncated scene file".to_string());
        }
        let slice = &self.bytes[self.pos..end];
        self.pos = end;
        Ok(slice)
    }

    fn u32(&mut self) -> Result<u32, String> {
        let b = self.take(4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    fn u16(&mut self) -> Result<u16, String> {
        let b = self.take(2)?;
        Ok(u16::from_le_bytes([b[0], b[1]]))
    }

    fn i16(&mut self) -> Result<i16, String> {
        let b = self.take(2)?;
        Ok(i16::from_le_bytes([b[0], b[1]]))
    }

    fn i8(&mut self) -> Result<i8, String> {
        Ok(self.take(1)?[0] as i8)
    }

    fn f32(&mut self) -> Result<f32, String> {
        let b = self.take(4)?;
        Ok(f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    fn vec3(&mut self) -> Result<[f32; 3], String> {
        Ok([self.f32()?, self.f32()?, self.f32()?])
    }
}

fn safe_extent(e: f32) -> f32 {
    if e.is_finite() && e > 1.0e-6 { e } else { 1.0 }
}

/// Parse an `M3D1` byte buffer.
pub fn decode(bytes: &[u8]) -> Result<SceneData, String> {
    let mut c = Cursor { bytes, pos: 0 };
    if c.take(4)? != b"M3D1".as_slice() {
        return Err("not an M3D1 scene".to_string());
    }
    let version = c.u32()?;
    if version != 1 {
        return Err(format!("unsupported M3D1 version {version}"));
    }
    let bounds_min = c.vec3()?;
    let bounds_max = c.vec3()?;
    let environment = c.vec3()?;
    let key_dir = c.vec3()?;
    let key_color = c.vec3()?;
    let cam_target = c.vec3()?;
    let cam_dist = c.f32()?;
    let cam_yaw = c.f32()?;
    let cam_pitch = c.f32()?;
    let cam_fov = c.f32()?;
    let material_count = c.u32()? as usize;
    let tri_count = c.u32()? as usize;
    if tri_count == 0 || material_count == 0 {
        return Err("empty scene file".to_string());
    }
    if tri_count > 2_000_000 || material_count > 65_535 {
        return Err("scene file is unreasonably large".to_string());
    }

    let mut materials = Vec::with_capacity(material_count);
    for _ in 0..material_count {
        let base = c.vec3()?;
        let metallic = c.f32()?;
        let roughness = c.f32()?;
        let transmission = c.f32()?;
        let emission = c.vec3()?;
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
        let x = c.i16()?;
        let y = c.i16()?;
        let z = c.i16()?;
        positions.push(dequant(x, bounds_min[0], ex));
        positions.push(dequant(y, bounds_min[1], ey));
        positions.push(dequant(z, bounds_min[2], ez));
    }

    let mut normals = Vec::with_capacity(tri_count * 9);
    for _ in 0..tri_count * 3 {
        let mut n = [
            c.i8()? as f32 / 127.0,
            c.i8()? as f32 / 127.0,
            c.i8()? as f32 / 127.0,
        ];
        let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
        if len > 1.0e-4 {
            n = [n[0] / len, n[1] / len, n[2] / len];
        } else {
            n = [0.0, 1.0, 0.0];
        }
        normals.extend_from_slice(&n);
    }

    let mut mat_indices = Vec::with_capacity(tri_count);
    for _ in 0..tri_count {
        mat_indices.push(c.u16()?);
    }

    let mut opaque = SceneBuffers::default();
    let mut glass = SceneBuffers::default();
    for (ti, &slot) in mat_indices.iter().enumerate() {
        let m = materials.get(slot as usize).copied().unwrap_or_default();
        let target = if m.transmission > 0.2 {
            &mut glass
        } else {
            &mut opaque
        };
        let v = ti * 9;
        target.positions.extend_from_slice(&positions[v..v + 9]);
        target.normals.extend_from_slice(&normals[v..v + 9]);
        for _ in 0..3 {
            target.colors.extend_from_slice(&m.base);
            target.emission.extend_from_slice(&m.emission);
            target.params.extend_from_slice(&[
                m.metallic,
                m.roughness,
                m.transmission,
            ]);
        }
    }

    Ok(SceneData {
        bounds_min,
        bounds_max,
        environment,
        key_dir,
        key_color,
        cam_target,
        cam_dist,
        cam_yaw,
        cam_pitch,
        cam_fov,
        opaque,
        glass,
        materials,
    })
}
