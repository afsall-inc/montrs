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

//! The `.mrsmesh` container: a versioned, checksummed, optionally quantized
//! and compressed blob for a [`Mesh`].
//!
//! The blob is a [`crate::codec`] container (magic, version, compression tag,
//! payload length, CRC-32) whose payload is a set of tagged sections. A
//! `META` section describes the mesh (name, counts, primitive groups, morph
//! targets); every attribute lives in its own optional section.
//!
//! Decoding is bounds-checked and never trusts the header: the mesh is
//! validated after it is rebuilt, so a hand-edited blob cannot produce a
//! structurally invalid [`Mesh`].

use super::{
    Mesh, MeshError, Topology,
    quantize::{
        OctahedralNormals, QuantizeError, QuantizedColors, QuantizedVec2,
        QuantizedVec3,
    },
};
use crate::{
    codec::{self, ByteReader, ByteWriter, Compression, ContainerError},
    material::MaterialId,
    rig::{MorphTarget, SkinWeights},
};
use montrs_math::{Rgba, Vec2, Vec3, Vec4};

/// Magic bytes of a `.mrsmesh` blob.
pub const MESH_CONTAINER_MAGIC: [u8; 8] = *b"MRSMESH\0";

/// Version written by [`encode_mesh`].
pub const MESH_CONTAINER_VERSION: u16 = 1;

/// Sentinel stored for a primitive group without a material.
const NO_MATERIAL: u32 = u32::MAX;

const SECTION_META: [u8; 4] = *b"META";
const SECTION_POSITIONS: [u8; 4] = *b"POSI";
const SECTION_NORMALS: [u8; 4] = *b"NORM";
const SECTION_TANGENTS: [u8; 4] = *b"TANG";
const SECTION_UV0: [u8; 4] = *b"UV0 ";
const SECTION_UV1: [u8; 4] = *b"UV1 ";
const SECTION_COLORS: [u8; 4] = *b"COLO";
const SECTION_SKIN: [u8; 4] = *b"SKIN";
const SECTION_INDICES: [u8; 4] = *b"INDI";
const SECTION_MORPHS: [u8; 4] = *b"MORP";

/// Flag bit: attribute sections hold quantized data.
const FLAG_QUANTIZED: u8 = 0b0000_0001;
/// Flag bit: the mesh carries skin weights.
const FLAG_SKINNED: u8 = 0b0000_0010;
/// Flag bit: a morph target carries positions.
const MORPH_POSITIONS: u8 = 0b0000_0001;
/// Flag bit: a morph target carries normals.
const MORPH_NORMALS: u8 = 0b0000_0010;
/// Flag bit: a morph target carries tangents.
const MORPH_TANGENTS: u8 = 0b0000_0100;

/// Errors produced by the mesh container.
#[derive(Clone, Debug, PartialEq, thiserror::Error)]
pub enum MeshContainerError {
    /// The container layer rejected the blob.
    #[error("mesh container error: {0}")]
    Container(#[from] ContainerError),
    /// The mesh is structurally invalid.
    #[error("mesh is invalid: {0}")]
    Mesh(#[from] MeshError),
    /// An attribute could not be quantized.
    #[error("mesh quantization failed: {0}")]
    Quantize(#[from] QuantizeError),
    /// The payload is structurally invalid.
    #[error("malformed mesh container: {0}")]
    Malformed(String),
}

/// Options for [`encode_mesh`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MeshContainerOptions {
    /// Compression applied to the payload.
    pub compression: Compression,
    /// Whether attributes are stored quantized.
    pub quantize: bool,
}

impl Default for MeshContainerOptions {
    fn default() -> Self {
        Self {
            compression: Compression::PackBits,
            quantize: true,
        }
    }
}

/// Parsed header of a `.mrsmesh` blob, with the counts from `META` when the
/// payload could be read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MeshContainerHeader {
    /// Format version.
    pub version: u16,
    /// Compression applied to the payload.
    pub compression: Compression,
    /// Stored payload length in bytes.
    pub payload_len: u32,
    /// CRC-32 of the stored payload.
    pub checksum: u32,
}

/// Parse only the outer header of a `.mrsmesh` blob.
pub fn read_mesh_header(
    bytes: &[u8],
) -> Result<MeshContainerHeader, MeshContainerError> {
    let header = codec::read_container_header(bytes, &MESH_CONTAINER_MAGIC)?;
    Ok(MeshContainerHeader {
        version: header.version,
        compression: header.compression,
        payload_len: header.payload_len,
        checksum: header.checksum,
    })
}

fn write_vec3s(writer: &mut ByteWriter, values: &[Vec3]) {
    for value in values {
        writer.f32(value.x);
        writer.f32(value.y);
        writer.f32(value.z);
    }
}

fn read_vec3s(
    reader: &mut ByteReader<'_>,
    count: usize,
) -> Result<Vec<Vec3>, ContainerError> {
    let mut out = Vec::with_capacity(count);
    for _ in 0..count {
        out.push(Vec3::new(reader.f32()?, reader.f32()?, reader.f32()?));
    }
    Ok(out)
}

fn write_vec2s(writer: &mut ByteWriter, values: &[Vec2]) {
    for value in values {
        writer.f32(value.x);
        writer.f32(value.y);
    }
}

fn read_vec2s(
    reader: &mut ByteReader<'_>,
    count: usize,
) -> Result<Vec<Vec2>, ContainerError> {
    let mut out = Vec::with_capacity(count);
    for _ in 0..count {
        out.push(Vec2::new(reader.f32()?, reader.f32()?));
    }
    Ok(out)
}

fn write_vec4s(writer: &mut ByteWriter, values: &[Vec4]) {
    for value in values {
        writer.f32(value.x);
        writer.f32(value.y);
        writer.f32(value.z);
        writer.f32(value.w);
    }
}

fn read_vec4s(
    reader: &mut ByteReader<'_>,
    count: usize,
) -> Result<Vec<Vec4>, ContainerError> {
    let mut out = Vec::with_capacity(count);
    for _ in 0..count {
        out.push(Vec4::new(
            reader.f32()?,
            reader.f32()?,
            reader.f32()?,
            reader.f32()?,
        ));
    }
    Ok(out)
}

fn write_colors(writer: &mut ByteWriter, values: &[Rgba]) {
    for value in values {
        writer.f32(value.r);
        writer.f32(value.g);
        writer.f32(value.b);
        writer.f32(value.a);
    }
}

fn read_colors(
    reader: &mut ByteReader<'_>,
    count: usize,
) -> Result<Vec<Rgba>, ContainerError> {
    let mut out = Vec::with_capacity(count);
    for _ in 0..count {
        out.push(Rgba::new(
            reader.f32()?,
            reader.f32()?,
            reader.f32()?,
            reader.f32()?,
        ));
    }
    Ok(out)
}

/// Encode a mesh into a `.mrsmesh` blob.
pub fn encode_mesh(
    mesh: &Mesh,
    options: &MeshContainerOptions,
) -> Result<Vec<u8>, MeshContainerError> {
    mesh.validate()?;
    let mut flags = 0u8;
    if options.quantize {
        flags |= FLAG_QUANTIZED;
    }
    if mesh.skin.is_some() {
        flags |= FLAG_SKINNED;
    }

    let mut meta = ByteWriter::new();
    meta.string(&mesh.name);
    meta.u8(flags);
    meta.u32(mesh.positions.len() as u32);
    meta.u32(mesh.indices.len() as u32);
    meta.u32(mesh.groups.len() as u32);
    for group in &mesh.groups {
        meta.u8(group.topology.tag());
        meta.u32(group.first_index);
        meta.u32(group.index_count);
        meta.u32(group.material.map(|id| id.0).unwrap_or(NO_MATERIAL));
    }
    meta.u32(mesh.morph_targets.len() as u32);
    for target in &mesh.morph_targets {
        meta.string(&target.name);
        meta.f32(target.default_weight);
        let mut target_flags = 0u8;
        if !target.positions.is_empty() {
            target_flags |= MORPH_POSITIONS;
        }
        if !target.normals.is_empty() {
            target_flags |= MORPH_NORMALS;
        }
        if !target.tangents.is_empty() {
            target_flags |= MORPH_TANGENTS;
        }
        meta.u8(target_flags);
    }

    let mut payload = ByteWriter::new();
    codec::write_section(&mut payload, &SECTION_META, meta.as_slice());

    if options.quantize {
        let mut positions = ByteWriter::new();
        if mesh.positions.is_empty() {
            write_vec3s(&mut positions, &[Vec3::zero(), Vec3::zero()]);
        } else {
            let quantized =
                QuantizedVec3::encode("positions", &mesh.positions)?;
            write_vec3s(&mut positions, &[quantized.min, quantized.extent]);
            for value in &quantized.data {
                positions.u16(*value);
            }
        }
        codec::write_section(
            &mut payload,
            &SECTION_POSITIONS,
            positions.as_slice(),
        );

        if !mesh.normals.is_empty() {
            let mut normals = ByteWriter::new();
            let encoded = OctahedralNormals::encode(&mesh.normals);
            for value in &encoded.data {
                normals.bytes(&value.to_le_bytes());
            }
            codec::write_section(
                &mut payload,
                &SECTION_NORMALS,
                normals.as_slice(),
            );
        }
        if !mesh.uvs.is_empty() {
            let mut uvs = ByteWriter::new();
            let quantized = QuantizedVec2::encode("uvs", &mesh.uvs)?;
            write_vec2s(&mut uvs, &[quantized.min, quantized.extent]);
            for value in &quantized.data {
                uvs.u16(*value);
            }
            codec::write_section(&mut payload, &SECTION_UV0, uvs.as_slice());
        }
        if !mesh.uv2.is_empty() {
            let mut uvs = ByteWriter::new();
            let quantized = QuantizedVec2::encode("uv2", &mesh.uv2)?;
            write_vec2s(&mut uvs, &[quantized.min, quantized.extent]);
            for value in &quantized.data {
                uvs.u16(*value);
            }
            codec::write_section(&mut payload, &SECTION_UV1, uvs.as_slice());
        }
        if !mesh.colors.is_empty() {
            let mut colors = ByteWriter::new();
            let quantized = QuantizedColors::encode(&mesh.colors);
            colors.bytes(&quantized.data);
            codec::write_section(
                &mut payload,
                &SECTION_COLORS,
                colors.as_slice(),
            );
        }
    } else {
        let mut positions = ByteWriter::new();
        write_vec3s(&mut positions, &mesh.positions);
        codec::write_section(
            &mut payload,
            &SECTION_POSITIONS,
            positions.as_slice(),
        );

        if !mesh.normals.is_empty() {
            let mut normals = ByteWriter::new();
            write_vec3s(&mut normals, &mesh.normals);
            codec::write_section(
                &mut payload,
                &SECTION_NORMALS,
                normals.as_slice(),
            );
        }
        if !mesh.uvs.is_empty() {
            let mut uvs = ByteWriter::new();
            write_vec2s(&mut uvs, &mesh.uvs);
            codec::write_section(&mut payload, &SECTION_UV0, uvs.as_slice());
        }
        if !mesh.uv2.is_empty() {
            let mut uvs = ByteWriter::new();
            write_vec2s(&mut uvs, &mesh.uv2);
            codec::write_section(&mut payload, &SECTION_UV1, uvs.as_slice());
        }
        if !mesh.colors.is_empty() {
            let mut colors = ByteWriter::new();
            write_colors(&mut colors, &mesh.colors);
            codec::write_section(
                &mut payload,
                &SECTION_COLORS,
                colors.as_slice(),
            );
        }
    }

    if !mesh.tangents.is_empty() {
        let mut tangents = ByteWriter::new();
        write_vec4s(&mut tangents, &mesh.tangents);
        codec::write_section(
            &mut payload,
            &SECTION_TANGENTS,
            tangents.as_slice(),
        );
    }

    if let Some(skin) = &mesh.skin {
        let mut section = ByteWriter::new();
        section.u32(skin.joints.len() as u32);
        for joints in &skin.joints {
            for joint in joints {
                section.u16(*joint);
            }
        }
        for weights in &skin.weights {
            for weight in weights {
                section.f32(*weight);
            }
        }
        codec::write_section(&mut payload, &SECTION_SKIN, section.as_slice());
    }

    let mut indices = ByteWriter::new();
    for index in &mesh.indices {
        indices.u32(*index);
    }
    codec::write_section(&mut payload, &SECTION_INDICES, indices.as_slice());

    if !mesh.morph_targets.is_empty() {
        let mut morphs = ByteWriter::new();
        for target in &mesh.morph_targets {
            write_vec3s(&mut morphs, &target.positions);
            write_vec3s(&mut morphs, &target.normals);
            write_vec3s(&mut morphs, &target.tangents);
        }
        codec::write_section(&mut payload, &SECTION_MORPHS, morphs.as_slice());
    }

    Ok(codec::seal_container(
        &MESH_CONTAINER_MAGIC,
        MESH_CONTAINER_VERSION,
        options.compression,
        payload.as_slice(),
    )?)
}

/// Decode a `.mrsmesh` blob written by [`encode_mesh`].
pub fn decode_mesh(bytes: &[u8]) -> Result<Mesh, MeshContainerError> {
    let (_, payload) = codec::open_container(
        bytes,
        &MESH_CONTAINER_MAGIC,
        MESH_CONTAINER_VERSION,
    )?;
    let sections = codec::read_sections(&payload)?;
    let meta_section = sections.get(&SECTION_META).ok_or_else(|| {
        MeshContainerError::Malformed("missing META section".into())
    })?;
    let mut meta = ByteReader::new(meta_section);
    let name = meta.string()?;
    let flags = meta.u8()?;
    let quantized = flags & FLAG_QUANTIZED != 0;
    let skinned = flags & FLAG_SKINNED != 0;
    let vertex_count = meta.u32()? as usize;
    let index_count = meta.u32()? as usize;
    let group_count = meta.u32()? as usize;
    if vertex_count > crate::codec::MAX_PAYLOAD_LEN / 12 {
        return Err(MeshContainerError::Malformed(
            "vertex count exceeds the container limit".into(),
        ));
    }

    let mut groups = Vec::with_capacity(group_count);
    for _ in 0..group_count {
        let topology = Topology::from_tag(meta.u8()?).ok_or_else(|| {
            MeshContainerError::Malformed("unknown topology tag".into())
        })?;
        let first_index = meta.u32()?;
        let group_index_count = meta.u32()?;
        let material = match meta.u32()? {
            NO_MATERIAL => None,
            id => Some(MaterialId(id)),
        };
        groups.push(super::PrimitiveGroup {
            topology,
            first_index,
            index_count: group_index_count,
            material,
        });
    }

    let morph_count = meta.u32()? as usize;
    let mut morph_meta = Vec::with_capacity(morph_count);
    for _ in 0..morph_count {
        let target_name = meta.string()?;
        let default_weight = meta.f32()?;
        let target_flags = meta.u8()?;
        morph_meta.push((target_name, default_weight, target_flags));
    }

    let section =
        |tag: &[u8; 4]| -> Result<Option<&Vec<u8>>, MeshContainerError> {
            Ok(sections.get(tag))
        };

    let positions_section = section(&SECTION_POSITIONS)?.ok_or_else(|| {
        MeshContainerError::Malformed("missing POSI section".into())
    })?;
    let mut reader = ByteReader::new(positions_section);
    let positions = if quantized {
        let min = read_vec3s(&mut reader, 1)?[0];
        let extent = read_vec3s(&mut reader, 1)?[0];
        let mut data = Vec::with_capacity(vertex_count * 3);
        for _ in 0..vertex_count * 3 {
            data.push(reader.u16()?);
        }
        QuantizedVec3 { min, extent, data }.decode("positions")?
    } else {
        read_vec3s(&mut reader, vertex_count)?
    };

    let normals = match section(&SECTION_NORMALS)? {
        Some(data) => {
            let mut reader = ByteReader::new(data);
            if quantized {
                let mut values = Vec::with_capacity(vertex_count * 2);
                for _ in 0..vertex_count * 2 {
                    let bytes = reader.read_bytes(2)?;
                    values.push(i16::from_le_bytes([bytes[0], bytes[1]]));
                }
                OctahedralNormals { data: values }.decode()?
            } else {
                read_vec3s(&mut reader, vertex_count)?
            }
        }
        None => Vec::new(),
    };

    let read_uvs = |tag: &[u8; 4],
                    attribute: &'static str|
     -> Result<Vec<Vec2>, MeshContainerError> {
        match section(tag)? {
            Some(data) => {
                let mut reader = ByteReader::new(data);
                if quantized {
                    let min = read_vec2s(&mut reader, 1)?[0];
                    let extent = read_vec2s(&mut reader, 1)?[0];
                    let mut values = Vec::with_capacity(vertex_count * 2);
                    for _ in 0..vertex_count * 2 {
                        values.push(reader.u16()?);
                    }
                    Ok(QuantizedVec2 {
                        min,
                        extent,
                        data: values,
                    }
                    .decode(attribute)?)
                } else {
                    Ok(read_vec2s(&mut reader, vertex_count)?)
                }
            }
            None => Ok(Vec::new()),
        }
    };
    let uvs = read_uvs(&SECTION_UV0, "uvs")?;
    let uv2 = read_uvs(&SECTION_UV1, "uv2")?;

    let colors = match section(&SECTION_COLORS)? {
        Some(data) => {
            let mut reader = ByteReader::new(data);
            if quantized {
                let mut values = Vec::with_capacity(vertex_count * 4);
                for _ in 0..vertex_count * 4 {
                    values.push(reader.u8()?);
                }
                QuantizedColors { data: values }.decode()?
            } else {
                read_colors(&mut reader, vertex_count)?
            }
        }
        None => Vec::new(),
    };

    let tangents = match section(&SECTION_TANGENTS)? {
        Some(data) => read_vec4s(&mut ByteReader::new(data), vertex_count)?,
        None => Vec::new(),
    };

    let skin = if skinned {
        let data = section(&SECTION_SKIN)?.ok_or_else(|| {
            MeshContainerError::Malformed("missing SKIN section".into())
        })?;
        let mut reader = ByteReader::new(data);
        let count = reader.u32()? as usize;
        if count != vertex_count {
            return Err(MeshContainerError::Malformed(format!(
                "skin covers {count} vertices but the mesh has {vertex_count}"
            )));
        }
        let mut joints = Vec::with_capacity(count);
        for _ in 0..count {
            joints.push([
                reader.u16()?,
                reader.u16()?,
                reader.u16()?,
                reader.u16()?,
            ]);
        }
        let mut weights = Vec::with_capacity(count);
        for _ in 0..count {
            weights.push([
                reader.f32()?,
                reader.f32()?,
                reader.f32()?,
                reader.f32()?,
            ]);
        }
        Some(SkinWeights { joints, weights })
    } else {
        None
    };

    let index_section = section(&SECTION_INDICES)?.ok_or_else(|| {
        MeshContainerError::Malformed("missing INDI section".into())
    })?;
    let mut reader = ByteReader::new(index_section);
    let mut indices = Vec::with_capacity(index_count);
    for _ in 0..index_count {
        indices.push(reader.u32()?);
    }

    let mut morph_targets = Vec::with_capacity(morph_count);
    if morph_count > 0 {
        let data = section(&SECTION_MORPHS)?.ok_or_else(|| {
            MeshContainerError::Malformed("missing MORP section".into())
        })?;
        let mut reader = ByteReader::new(data);
        for (target_name, default_weight, target_flags) in morph_meta {
            let target_positions = if target_flags & MORPH_POSITIONS != 0 {
                read_vec3s(&mut reader, vertex_count)?
            } else {
                Vec::new()
            };
            let target_normals = if target_flags & MORPH_NORMALS != 0 {
                read_vec3s(&mut reader, vertex_count)?
            } else {
                Vec::new()
            };
            let target_tangents = if target_flags & MORPH_TANGENTS != 0 {
                read_vec3s(&mut reader, vertex_count)?
            } else {
                Vec::new()
            };
            morph_targets.push(MorphTarget {
                name: target_name,
                positions: target_positions,
                normals: target_normals,
                tangents: target_tangents,
                default_weight,
            });
        }
    }

    let mesh = Mesh {
        name,
        positions,
        normals,
        tangents,
        uvs,
        uv2,
        colors,
        skin,
        indices,
        groups,
        morph_targets,
    };
    mesh.validate()?;
    Ok(mesh)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn quad() -> Mesh {
        let positions = vec![
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(1.0, 0.0, 0.0),
            Vec3::new(1.0, 1.0, 0.0),
            Vec3::new(0.0, 1.0, 0.0),
        ];
        let mut mesh = Mesh::triangles(
            "quad",
            positions,
            vec![0, 1, 2, 0, 2, 3],
            Some(MaterialId(2)),
        )
        .unwrap();
        mesh.normals = vec![Vec3::new(0.0, 0.0, 1.0); 4];
        mesh.uvs = vec![
            Vec2::new(0.0, 0.0),
            Vec2::new(1.0, 0.0),
            Vec2::new(1.0, 1.0),
            Vec2::new(0.0, 1.0),
        ];
        mesh.colors = vec![Rgba::new(1.0, 0.5, 0.25, 1.0); 4];
        mesh.tangents = vec![Vec4::new(1.0, 0.0, 0.0, 1.0); 4];
        mesh
    }

    #[test]
    fn raw_roundtrip_is_lossless() {
        let mesh = quad();
        let bytes = encode_mesh(
            &mesh,
            &MeshContainerOptions {
                compression: Compression::None,
                quantize: false,
            },
        )
        .unwrap();
        let back = decode_mesh(&bytes).unwrap();
        assert_eq!(back, mesh);
        let header = read_mesh_header(&bytes).unwrap();
        assert_eq!(header.version, MESH_CONTAINER_VERSION);
        assert_eq!(header.compression, Compression::None);
    }

    #[test]
    fn quantized_roundtrip_is_close() {
        let mesh = quad();
        let bytes =
            encode_mesh(&mesh, &MeshContainerOptions::default()).unwrap();
        let back = decode_mesh(&bytes).unwrap();
        assert_eq!(back.name, mesh.name);
        assert_eq!(back.indices, mesh.indices);
        assert_eq!(back.groups, mesh.groups);
        assert_eq!(back.tangents, mesh.tangents);
        for (a, b) in mesh.positions.iter().zip(&back.positions) {
            assert!((*a - *b).length() < 1e-4, "{a:?} {b:?}");
        }
        for (a, b) in mesh.normals.iter().zip(&back.normals) {
            assert!((*a - *b).length() < 1e-3, "{a:?} {b:?}");
        }
        for (a, b) in mesh.uvs.iter().zip(&back.uvs) {
            assert!((*a - *b).length() < 1e-4, "{a:?} {b:?}");
        }
        for (a, b) in mesh.colors.iter().zip(&back.colors) {
            assert!((a.g - b.g).abs() < 0.01);
        }
        assert_eq!(back.vertex_count(), mesh.vertex_count());
    }

    #[test]
    fn skin_and_morph_targets_roundtrip() {
        let mut mesh = quad();
        let mut skin = SkinWeights::zeroed(4);
        skin.joints[0] = [1, 2, 0, 0];
        skin.weights[0] = [0.5, 0.5, 0.0, 0.0];
        skin.joints[1] = [0, 1, 0, 0];
        skin.weights[1] = [1.0, 0.0, 0.0, 0.0];
        skin.joints[2] = [0, 1, 0, 0];
        skin.weights[2] = [1.0, 0.0, 0.0, 0.0];
        skin.joints[3] = [0, 1, 0, 0];
        skin.weights[3] = [1.0, 0.0, 0.0, 0.0];
        mesh.skin = Some(skin);
        mesh.morph_targets.push(MorphTarget {
            name: "bulge".into(),
            positions: vec![Vec3::new(0.0, 0.1, 0.0); 4],
            normals: vec![Vec3::new(0.0, 0.0, 0.1); 4],
            tangents: Vec::new(),
            default_weight: 0.25,
        });
        let bytes = encode_mesh(
            &mesh,
            &MeshContainerOptions {
                compression: Compression::PackBits,
                quantize: false,
            },
        )
        .unwrap();
        let back = decode_mesh(&bytes).unwrap();
        assert_eq!(back, mesh);
    }

    #[test]
    fn empty_mesh_roundtrips() {
        let mesh = Mesh::new("empty");
        let bytes =
            encode_mesh(&mesh, &MeshContainerOptions::default()).unwrap();
        assert_eq!(decode_mesh(&bytes).unwrap(), mesh);
    }

    #[test]
    fn foreign_and_corrupt_blobs_are_rejected() {
        assert!(matches!(
            decode_mesh(b"definitely not a mesh"),
            Err(MeshContainerError::Container(ContainerError::BadMagic))
        ));
        let bytes =
            encode_mesh(&quad(), &MeshContainerOptions::default()).unwrap();
        let mut corrupt = bytes.clone();
        let last = corrupt.len() - 1;
        corrupt[last] ^= 0xFF;
        assert!(matches!(
            decode_mesh(&corrupt),
            Err(MeshContainerError::Container(
                ContainerError::ChecksumMismatch { .. }
            ))
        ));
        assert!(matches!(
            decode_mesh(&bytes[..10]),
            Err(MeshContainerError::Container(
                ContainerError::Truncated { .. }
            ))
        ));
    }

    #[test]
    fn invalid_meshes_are_refused_before_encoding() {
        let mut mesh = quad();
        mesh.indices[0] = 99;
        assert!(matches!(
            encode_mesh(&mesh, &MeshContainerOptions::default()),
            Err(MeshContainerError::Mesh(_))
        ));
    }

    #[test]
    fn payload_without_meta_is_rejected() {
        let mut payload = ByteWriter::new();
        codec::write_section(&mut payload, &SECTION_INDICES, &[0u8; 4]);
        let blob = codec::seal_container(
            &MESH_CONTAINER_MAGIC,
            MESH_CONTAINER_VERSION,
            Compression::None,
            payload.as_slice(),
        )
        .unwrap();
        assert!(matches!(
            decode_mesh(&blob),
            Err(MeshContainerError::Malformed(_))
        ));
    }
}
