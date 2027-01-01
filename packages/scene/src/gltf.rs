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

//! glTF 2.0 / GLB import and export.
//!
//! This is a small, hand-written glTF 2.0 reader and writer built directly
//! on `serde_json` and raw bytes; it does not depend on an external glTF
//! crate. The supported subset is deliberately focused on renderable
//! triangle scenes:
//!
//! - **Nodes**: hierarchy, `translation`/`rotation`/`scale` or an affine
//!   `matrix`, mesh/camera/skin attachments. glTF has no node visibility
//!   flag and no per-node material override, so both are dropped on export
//!   and nodes import as visible with no override.
//! - **Meshes**: triangle primitives with `POSITION`, `NORMAL`,
//!   `TANGENT`, `TEXCOORD_0`, `COLOR_0`, `JOINTS_0`, `WEIGHTS_0` and
//!   `u8`/`u16`/`u32` indices. Multiple primitives are merged into one
//!   [`Mesh`] with one group per primitive.
//! - **Materials**: PBR metallic-roughness `baseColorFactor`,
//!   `baseColorTexture`, `metallicFactor`, `roughnessFactor`,
//!   `metallicRoughnessTexture`, normal/occlusion/emissive textures,
//!   `emissiveFactor`, `alphaMode`, `alphaCutoff` and `doubleSided`.
//!   Extended OpenPBR fields (coat, sheen, fuzz, transmission, masks,
//!   procedural patterns, UV transforms) have no glTF core equivalent and
//!   are not exported; they take their defaults on import.
//! - **Textures / images**: encoded as valid 8-bit RGBA PNGs embedded in a
//!   GLB `bufferView` or as `data:` URIs. The built-in PNG codec uses
//!   stored (uncompressed) DEFLATE so import/export is lossless for files
//!   produced here; compressed PNG and JPEG images are rejected with
//!   [`GltfError::Unsupported`]. Sampler wrap/filter modes map to glTF
//!   sampler enums; anisotropy is not representable and resets to `1`.
//! - **Cameras**: perspective (`yfov`, `aspectRatio`, `znear`, `zfar`) and
//!   orthographic (`xmag`, `ymag`, `znear`, `zfar`). A missing perspective
//!   `zfar` imports as `znear * 1000` (at least `1000`) because this crate
//!   only models finite frusta.
//! - **Skins**: joint nodes, optional `skeleton` root and
//!   `inverseBindMatrices`.
//! - **Lights and animations** are outside the supported subset (glTF puts
//!   lights behind an extension and this crate has its own clip format), so
//!   they are neither exported nor imported.
//!
//! Coordinate conventions match between the two formats: right-handed,
//! `+Y` up, `-Z` forward, metres, column-major matrices.

use crate::{
    camera::{Camera, CameraId, Projection},
    checksum::{adler32, crc32},
    material::{
        AlphaMode, ColorChannel, MaskBinding, MaskSlot, Material, MaterialId,
        TextureBinding, TextureSlot,
    },
    mesh::{Mesh, MeshId, Topology},
    node::{NodeAttachments, NodeId},
    rig::{Joint, Skin, SkinId, SkinWeights},
    scene::Scene,
    texture::{
        ColorSpace, Filter, MipFilter, Pixels, Sampler, Texture, TextureId,
        Wrap,
    },
};
use montrs_math::{
    DMat4, DQuat, DTransform, DVec3, DVec4, Rgb, Rgba, Vec2, Vec3, Vec4,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Errors produced while reading or writing glTF / GLB data.
#[derive(Clone, Debug, PartialEq, thiserror::Error)]
pub enum GltfError {
    /// The 12-byte GLB header or a chunk header is invalid.
    #[error("invalid GLB container: {0}")]
    InvalidGlb(String),
    /// The JSON document could not be parsed.
    #[error("invalid glTF JSON: {0}")]
    Json(String),
    /// The document is structurally invalid.
    #[error("malformed glTF: {0}")]
    Malformed(String),
    /// The document uses a valid glTF feature outside the supported subset.
    #[error("unsupported glTF feature: {0}")]
    Unsupported(String),
    /// A `data:` URI is malformed or uses invalid base64.
    #[error("invalid data URI: {0}")]
    DataUri(String),
    /// The scene layer rejected the imported or exported data.
    #[error("scene error: {0}")]
    Scene(#[from] crate::scene::SceneError),
}

// ---------------------------------------------------------------------------
// glTF JSON document model
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct GltfDoc {
    asset: GltfAsset,
    #[serde(skip_serializing_if = "Option::is_none")]
    scene: Option<usize>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    scenes: Vec<GltfScene>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    nodes: Vec<GltfNode>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    meshes: Vec<GltfMesh>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    accessors: Vec<GltfAccessor>,
    #[serde(rename = "bufferViews", skip_serializing_if = "Vec::is_empty")]
    buffer_views: Vec<GltfBufferView>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    buffers: Vec<GltfBuffer>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    materials: Vec<GltfMaterial>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    textures: Vec<GltfTexture>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    images: Vec<GltfImage>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    samplers: Vec<GltfSampler>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    cameras: Vec<GltfCamera>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    skins: Vec<GltfSkin>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct GltfAsset {
    version: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    generator: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct GltfScene {
    #[serde(skip_serializing_if = "Option::is_none")]
    name: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    nodes: Vec<usize>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct GltfNode {
    #[serde(skip_serializing_if = "Option::is_none")]
    name: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    children: Vec<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    mesh: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    camera: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    skin: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    matrix: Option<[f64; 16]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    translation: Option<[f64; 3]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    rotation: Option<[f64; 4]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    scale: Option<[f64; 3]>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct GltfMesh {
    #[serde(skip_serializing_if = "Option::is_none")]
    name: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    primitives: Vec<GltfPrimitive>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct GltfPrimitive {
    attributes: BTreeMap<String, usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    indices: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    material: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    mode: Option<u32>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct GltfAccessor {
    #[serde(skip_serializing_if = "Option::is_none")]
    buffer_view: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    byte_offset: Option<usize>,
    component_type: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    normalized: Option<bool>,
    count: usize,
    #[serde(rename = "type")]
    type_field: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    min: Option<Vec<f64>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    max: Option<Vec<f64>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    sparse: Option<serde_json::Value>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct GltfBufferView {
    buffer: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    byte_offset: Option<usize>,
    byte_length: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    byte_stride: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    target: Option<u32>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct GltfBuffer {
    byte_length: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    uri: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct GltfMaterial {
    #[serde(skip_serializing_if = "Option::is_none")]
    name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pbr_metallic_roughness: Option<GltfPbr>,
    #[serde(skip_serializing_if = "Option::is_none")]
    normal_texture: Option<GltfNormalTexture>,
    #[serde(skip_serializing_if = "Option::is_none")]
    occlusion_texture: Option<GltfOcclusionTexture>,
    #[serde(skip_serializing_if = "Option::is_none")]
    emissive_texture: Option<GltfTextureInfo>,
    #[serde(skip_serializing_if = "Option::is_none")]
    emissive_factor: Option<[f32; 3]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    alpha_mode: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    alpha_cutoff: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    double_sided: Option<bool>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct GltfPbr {
    #[serde(skip_serializing_if = "Option::is_none")]
    base_color_factor: Option<[f32; 4]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    base_color_texture: Option<GltfTextureInfo>,
    #[serde(skip_serializing_if = "Option::is_none")]
    metallic_factor: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    roughness_factor: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    metallic_roughness_texture: Option<GltfTextureInfo>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct GltfTextureInfo {
    index: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    tex_coord: Option<u32>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct GltfNormalTexture {
    index: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    tex_coord: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    scale: Option<f32>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct GltfOcclusionTexture {
    index: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    tex_coord: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    strength: Option<f32>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct GltfTexture {
    #[serde(skip_serializing_if = "Option::is_none")]
    name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    sampler: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    source: Option<usize>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct GltfImage {
    #[serde(skip_serializing_if = "Option::is_none")]
    name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    uri: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    buffer_view: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    mime_type: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct GltfSampler {
    #[serde(skip_serializing_if = "Option::is_none")]
    name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    min_filter: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    mag_filter: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    wrap_s: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    wrap_t: Option<u32>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct GltfCamera {
    #[serde(skip_serializing_if = "Option::is_none")]
    name: Option<String>,
    #[serde(rename = "type")]
    kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    perspective: Option<GltfPerspective>,
    #[serde(skip_serializing_if = "Option::is_none")]
    orthographic: Option<GltfOrthographic>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct GltfPerspective {
    yfov: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    aspect_ratio: Option<f64>,
    znear: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    zfar: Option<f64>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct GltfOrthographic {
    xmag: f64,
    ymag: f64,
    znear: f64,
    zfar: f64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct GltfSkin {
    #[serde(skip_serializing_if = "Option::is_none")]
    name: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    joints: Vec<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    inverse_bind_matrices: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    skeleton: Option<usize>,
}

// ---------------------------------------------------------------------------
// Public API
// ---------------------------------------------------------------------------

/// Export `scene` as a binary glTF 2.0 (GLB) blob.
///
/// All geometry, matrices and PNG images are packed into one binary chunk
/// and the JSON chunk is padded as required by the GLB specification.
pub fn to_glb(scene: &Scene) -> Result<Vec<u8>, GltfError> {
    scene.validate()?;
    let (doc, buffer) = export_document(scene, true)?;
    let json =
        serde_json::to_vec(&doc).map_err(|e| GltfError::Json(e.to_string()))?;
    let mut json_padded = json;
    while !json_padded.len().is_multiple_of(4) {
        json_padded.push(b' ');
    }
    let mut bin_padded = buffer;
    while !bin_padded.len().is_multiple_of(4) {
        bin_padded.push(0);
    }
    let has_bin = !bin_padded.is_empty();
    let total = 12
        + 8
        + json_padded.len()
        + if has_bin { 8 + bin_padded.len() } else { 0 };
    let total_u32 = u32::try_from(total)
        .map_err(|_| GltfError::Malformed("GLB output exceeds 4 GiB".into()))?;
    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(&0x4654_6C67u32.to_le_bytes());
    out.extend_from_slice(&2u32.to_le_bytes());
    out.extend_from_slice(&total_u32.to_le_bytes());
    let json_len = u32::try_from(json_padded.len())
        .map_err(|_| GltfError::Malformed("JSON chunk too large".into()))?;
    out.extend_from_slice(&json_len.to_le_bytes());
    out.extend_from_slice(&0x4E4F_534Au32.to_le_bytes());
    out.extend_from_slice(&json_padded);
    if has_bin {
        let bin_len = u32::try_from(bin_padded.len())
            .map_err(|_| GltfError::Malformed("BIN chunk too large".into()))?;
        out.extend_from_slice(&bin_len.to_le_bytes());
        out.extend_from_slice(&0x004E_4942u32.to_le_bytes());
        out.extend_from_slice(&bin_padded);
    }
    Ok(out)
}

/// Import a binary glTF 2.0 (GLB) blob into a [`Scene`].
pub fn from_glb(bytes: &[u8]) -> Result<Scene, GltfError> {
    if bytes.len() < 12 {
        return Err(GltfError::InvalidGlb(
            "file is shorter than the 12-byte header".into(),
        ));
    }
    let read_u32 = |offset: usize| -> Result<u32, GltfError> {
        let slice = bytes.get(offset..offset + 4).ok_or_else(|| {
            GltfError::InvalidGlb("truncated header or chunk".into())
        })?;
        Ok(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
    };
    if read_u32(0)? != 0x4654_6C67 {
        return Err(GltfError::InvalidGlb("bad magic bytes".into()));
    }
    let version = read_u32(4)?;
    if version != 2 {
        return Err(GltfError::Unsupported(format!(
            "GLB container version {version}"
        )));
    }
    let declared = read_u32(8)? as usize;
    if declared != bytes.len() {
        return Err(GltfError::InvalidGlb(format!(
            "declared length {declared} does not match {} bytes",
            bytes.len()
        )));
    }
    let mut offset = 12usize;
    let mut json_chunk: Option<&[u8]> = None;
    let mut bin_chunk: Option<&[u8]> = None;
    while offset < bytes.len() {
        if offset + 8 > bytes.len() {
            return Err(GltfError::InvalidGlb("truncated chunk header".into()));
        }
        let len = read_u32(offset)? as usize;
        let ty = read_u32(offset + 4)?;
        let start = offset + 8;
        let end = start.checked_add(len).ok_or_else(|| {
            GltfError::InvalidGlb("chunk length overflow".into())
        })?;
        if end > bytes.len() {
            return Err(GltfError::InvalidGlb(
                "chunk extends past the end of the file".into(),
            ));
        }
        let data = &bytes[start..end];
        match ty {
            0x4E4F_534A => {
                if json_chunk.is_some() {
                    return Err(GltfError::InvalidGlb(
                        "duplicate JSON chunk".into(),
                    ));
                }
                if offset != 12 {
                    return Err(GltfError::InvalidGlb(
                        "JSON chunk must come first".into(),
                    ));
                }
                json_chunk = Some(data);
            }
            0x004E_4942 => {
                if bin_chunk.is_some() {
                    return Err(GltfError::InvalidGlb(
                        "duplicate BIN chunk".into(),
                    ));
                }
                bin_chunk = Some(data);
            }
            _ => {}
        }
        offset = end;
    }
    let json = json_chunk
        .ok_or_else(|| GltfError::InvalidGlb("missing JSON chunk".into()))?;
    let doc: GltfDoc = serde_json::from_slice(json)
        .map_err(|e| GltfError::Json(e.to_string()))?;
    import_document(doc, bin_chunk)
}

/// Export `scene` as a `.gltf` JSON string with an embedded base64 buffer
/// and base64 PNG image data URIs.
pub fn to_gltf_json(scene: &Scene) -> Result<String, GltfError> {
    scene.validate()?;
    let (mut doc, buffer) = export_document(scene, false)?;
    if !buffer.is_empty()
        && let Some(entry) = doc.buffers.first_mut()
    {
        entry.uri = Some(format!(
            "data:application/octet-stream;base64,{}",
            base64_encode(&buffer)
        ));
    }
    serde_json::to_string(&doc).map_err(|e| GltfError::Json(e.to_string()))
}

/// Import a `.gltf` JSON string. Only embedded `data:` URIs are supported;
/// external file URIs are rejected with [`GltfError::Unsupported`].
pub fn from_gltf_json(json: &str) -> Result<Scene, GltfError> {
    let doc: GltfDoc = serde_json::from_str(json)
        .map_err(|e| GltfError::Json(e.to_string()))?;
    import_document(doc, None)
}

// ---------------------------------------------------------------------------
// Export
// ---------------------------------------------------------------------------

struct Exporter {
    doc: GltfDoc,
    buffer: Vec<u8>,
    embed_images: bool,
    texture_indices: BTreeMap<TextureId, usize>,
    material_indices: BTreeMap<MaterialId, usize>,
    mesh_indices: BTreeMap<MeshId, usize>,
    camera_indices: BTreeMap<CameraId, usize>,
    skin_indices: BTreeMap<SkinId, usize>,
}

impl Exporter {
    fn new(embed_images: bool) -> Self {
        Self {
            doc: GltfDoc {
                asset: GltfAsset {
                    version: "2.0".into(),
                    generator: Some("montrs-scene".into()),
                },
                ..GltfDoc::default()
            },
            buffer: Vec::new(),
            embed_images,
            texture_indices: BTreeMap::new(),
            material_indices: BTreeMap::new(),
            mesh_indices: BTreeMap::new(),
            camera_indices: BTreeMap::new(),
            skin_indices: BTreeMap::new(),
        }
    }

    fn push_bytes(&mut self, data: &[u8], target: Option<u32>) -> usize {
        while !self.buffer.len().is_multiple_of(4) {
            self.buffer.push(0);
        }
        let offset = self.buffer.len();
        self.buffer.extend_from_slice(data);
        let index = self.doc.buffer_views.len();
        self.doc.buffer_views.push(GltfBufferView {
            buffer: 0,
            byte_offset: Some(offset),
            byte_length: data.len(),
            byte_stride: None,
            target,
        });
        index
    }

    fn add_accessor(
        &mut self,
        view: usize,
        component_type: u32,
        count: usize,
        ty: &str,
        min: Option<Vec<f64>>,
        max: Option<Vec<f64>>,
    ) -> usize {
        let index = self.doc.accessors.len();
        self.doc.accessors.push(GltfAccessor {
            buffer_view: Some(view),
            byte_offset: Some(0),
            component_type,
            normalized: None,
            count,
            type_field: ty.into(),
            min,
            max,
            sparse: None,
        });
        index
    }

    fn export_textures(&mut self, scene: &Scene) -> Result<(), GltfError> {
        for (id, texture) in scene.textures() {
            let png = encode_texture_png(texture)?;
            let name = if texture.name.is_empty() {
                None
            } else {
                Some(texture.name.clone())
            };
            let image_index = self.doc.images.len();
            let image = if self.embed_images {
                let view = self.push_bytes(&png, None);
                GltfImage {
                    name,
                    uri: None,
                    buffer_view: Some(view),
                    mime_type: Some("image/png".into()),
                }
            } else {
                GltfImage {
                    name,
                    uri: Some(format!(
                        "data:image/png;base64,{}",
                        base64_encode(&png)
                    )),
                    buffer_view: None,
                    mime_type: None,
                }
            };
            self.doc.images.push(image);
            let sampler_index = self.doc.samplers.len();
            self.doc.samplers.push(sampler_to_gltf(&texture.sampler));
            let texture_index = self.doc.textures.len();
            self.doc.textures.push(GltfTexture {
                name: if texture.name.is_empty() {
                    None
                } else {
                    Some(texture.name.clone())
                },
                sampler: Some(sampler_index),
                source: Some(image_index),
            });
            self.texture_indices.insert(id, texture_index);
        }
        Ok(())
    }

    fn export_materials(&mut self, scene: &Scene) -> Result<(), GltfError> {
        for (id, material) in scene.materials().iter() {
            let mut pbr = GltfPbr {
                base_color_factor: Some([
                    material.base_color.r,
                    material.base_color.g,
                    material.base_color.b,
                    1.0,
                ]),
                metallic_factor: Some(material.base_metalness),
                roughness_factor: Some(material.base_roughness),
                base_color_texture: None,
                metallic_roughness_texture: None,
            };
            if let Some(binding) = material.texture(TextureSlot::BaseColor) {
                pbr.base_color_texture =
                    Some(self.texture_info(binding.texture, binding.uv_set)?);
            }
            if let (Some(rough), Some(metal)) = (
                material.mask(MaskSlot::BaseRoughness),
                material.mask(MaskSlot::BaseMetalness),
            ) && rough.texture == metal.texture
                && rough.uv_set == metal.uv_set
                && rough.channel == ColorChannel::Blue
                && metal.channel == ColorChannel::Green
                && rough.scale == 1.0
                && rough.bias == 0.0
                && metal.scale == 1.0
                && metal.bias == 0.0
                && !rough.invert
                && !metal.invert
            {
                pbr.metallic_roughness_texture =
                    Some(self.texture_info(rough.texture, rough.uv_set)?);
            }
            let mut out = GltfMaterial {
                name: if material.name.is_empty() {
                    None
                } else {
                    Some(material.name.clone())
                },
                pbr_metallic_roughness: Some(pbr),
                normal_texture: None,
                occlusion_texture: None,
                emissive_texture: None,
                emissive_factor: Some(if material.emission_strength > 0.0 {
                    [
                        (material.emission_color.r
                            * material.emission_strength)
                            .clamp(0.0, 1.0),
                        (material.emission_color.g
                            * material.emission_strength)
                            .clamp(0.0, 1.0),
                        (material.emission_color.b
                            * material.emission_strength)
                            .clamp(0.0, 1.0),
                    ]
                } else {
                    [0.0, 0.0, 0.0]
                }),
                alpha_mode: Some(
                    match material.alpha_mode {
                        AlphaMode::Opaque => "OPAQUE",
                        AlphaMode::Mask => "MASK",
                        AlphaMode::Blend => "BLEND",
                    }
                    .into(),
                ),
                alpha_cutoff: if material.alpha_mode == AlphaMode::Mask {
                    Some(material.alpha_cutoff)
                } else {
                    None
                },
                double_sided: Some(material.double_sided),
            };
            if let Some(binding) = material.texture(TextureSlot::Normal) {
                let index = self.texture_index_for(binding.texture)?;
                out.normal_texture = Some(GltfNormalTexture {
                    index,
                    tex_coord: Some(u32::from(binding.uv_set)),
                    scale: Some(binding.strength),
                });
            }
            if let Some(binding) = material.texture(TextureSlot::Occlusion) {
                let index = self.texture_index_for(binding.texture)?;
                out.occlusion_texture = Some(GltfOcclusionTexture {
                    index,
                    tex_coord: Some(u32::from(binding.uv_set)),
                    strength: Some(binding.strength),
                });
            }
            if let Some(binding) = material.texture(TextureSlot::Emissive) {
                out.emissive_texture =
                    Some(self.texture_info(binding.texture, binding.uv_set)?);
            }
            let index = self.doc.materials.len();
            self.doc.materials.push(out);
            self.material_indices.insert(id, index);
        }
        Ok(())
    }

    fn texture_index_for(&self, id: TextureId) -> Result<usize, GltfError> {
        self.texture_indices.get(&id).copied().ok_or_else(|| {
            GltfError::Malformed(format!(
                "material references unknown texture {id:?}"
            ))
        })
    }

    fn texture_info(
        &self,
        id: TextureId,
        uv_set: u8,
    ) -> Result<GltfTextureInfo, GltfError> {
        Ok(GltfTextureInfo {
            index: self.texture_index_for(id)?,
            tex_coord: Some(u32::from(uv_set)),
        })
    }

    fn export_meshes(&mut self, scene: &Scene) -> Result<(), GltfError> {
        for (id, mesh) in scene.meshes() {
            let gltf_mesh = self.export_mesh(mesh)?;
            let index = self.doc.meshes.len();
            self.doc.meshes.push(gltf_mesh);
            self.mesh_indices.insert(id, index);
        }
        Ok(())
    }

    fn export_mesh(&mut self, mesh: &Mesh) -> Result<GltfMesh, GltfError> {
        let mut attributes = BTreeMap::new();
        if !mesh.positions.is_empty() {
            let mut bytes = Vec::with_capacity(mesh.positions.len() * 12);
            for p in &mesh.positions {
                push_f32(&mut bytes, p.x);
                push_f32(&mut bytes, p.y);
                push_f32(&mut bytes, p.z);
            }
            let view = self.push_bytes(&bytes, Some(34962));
            let bounds = mesh.bounds();
            let (min, max) = match bounds {
                Some(b) => (
                    Some(vec![
                        f64::from(b.min.x),
                        f64::from(b.min.y),
                        f64::from(b.min.z),
                    ]),
                    Some(vec![
                        f64::from(b.max.x),
                        f64::from(b.max.y),
                        f64::from(b.max.z),
                    ]),
                ),
                None => (None, None),
            };
            let index = self.add_accessor(
                view,
                5126,
                mesh.positions.len(),
                "VEC3",
                min,
                max,
            );
            attributes.insert("POSITION".into(), index);
        }
        if !mesh.normals.is_empty() {
            let mut bytes = Vec::with_capacity(mesh.normals.len() * 12);
            for n in &mesh.normals {
                push_f32(&mut bytes, n.x);
                push_f32(&mut bytes, n.y);
                push_f32(&mut bytes, n.z);
            }
            let view = self.push_bytes(&bytes, Some(34962));
            let index = self.add_accessor(
                view,
                5126,
                mesh.normals.len(),
                "VEC3",
                None,
                None,
            );
            attributes.insert("NORMAL".into(), index);
        }
        if !mesh.tangents.is_empty() {
            let mut bytes = Vec::with_capacity(mesh.tangents.len() * 16);
            for t in &mesh.tangents {
                push_f32(&mut bytes, t.x);
                push_f32(&mut bytes, t.y);
                push_f32(&mut bytes, t.z);
                push_f32(&mut bytes, t.w);
            }
            let view = self.push_bytes(&bytes, Some(34962));
            let index = self.add_accessor(
                view,
                5126,
                mesh.tangents.len(),
                "VEC4",
                None,
                None,
            );
            attributes.insert("TANGENT".into(), index);
        }
        if !mesh.uvs.is_empty() {
            let mut bytes = Vec::with_capacity(mesh.uvs.len() * 8);
            for uv in &mesh.uvs {
                push_f32(&mut bytes, uv.x);
                push_f32(&mut bytes, uv.y);
            }
            let view = self.push_bytes(&bytes, Some(34962));
            let index = self.add_accessor(
                view,
                5126,
                mesh.uvs.len(),
                "VEC2",
                None,
                None,
            );
            attributes.insert("TEXCOORD_0".into(), index);
        }
        if !mesh.colors.is_empty() {
            let mut bytes = Vec::with_capacity(mesh.colors.len() * 16);
            for color in &mesh.colors {
                push_f32(&mut bytes, color.r);
                push_f32(&mut bytes, color.g);
                push_f32(&mut bytes, color.b);
                push_f32(&mut bytes, color.a);
            }
            let view = self.push_bytes(&bytes, Some(34962));
            let index = self.add_accessor(
                view,
                5126,
                mesh.colors.len(),
                "VEC4",
                None,
                None,
            );
            attributes.insert("COLOR_0".into(), index);
        }
        if let Some(skin) = &mesh.skin {
            if !skin.joints.is_empty() {
                let mut bytes = Vec::with_capacity(skin.joints.len() * 8);
                for joints in &skin.joints {
                    for joint in joints {
                        bytes.extend_from_slice(&joint.to_le_bytes());
                    }
                }
                let view = self.push_bytes(&bytes, Some(34962));
                let index = self.add_accessor(
                    view,
                    5123,
                    skin.joints.len(),
                    "VEC4",
                    None,
                    None,
                );
                attributes.insert("JOINTS_0".into(), index);
            }
            if !skin.weights.is_empty() {
                let mut bytes = Vec::with_capacity(skin.weights.len() * 16);
                for weights in &skin.weights {
                    for weight in weights {
                        push_f32(&mut bytes, *weight);
                    }
                }
                let view = self.push_bytes(&bytes, Some(34962));
                let index = self.add_accessor(
                    view,
                    5126,
                    skin.weights.len(),
                    "VEC4",
                    None,
                    None,
                );
                attributes.insert("WEIGHTS_0".into(), index);
            }
        }
        let mut primitives = Vec::new();
        for group in &mesh.groups {
            if group.topology != Topology::Triangles || group.index_count == 0 {
                continue;
            }
            let start = group.first_index as usize;
            let end = start + group.index_count as usize;
            let indices = mesh.indices.get(start..end).ok_or_else(|| {
                GltfError::Malformed(
                    "mesh group extends past the index buffer".into(),
                )
            })?;
            if attributes.is_empty() {
                return Err(GltfError::Malformed(format!(
                    "mesh `{}` has indices but no vertices",
                    mesh.name
                )));
            }
            let max_index = indices.iter().copied().max().unwrap_or(0);
            let (component_type, bytes) = if max_index <= u32::from(u16::MAX) {
                let mut bytes = Vec::with_capacity(indices.len() * 2);
                for index in indices {
                    bytes.extend_from_slice(&(*index as u16).to_le_bytes());
                }
                (5123u32, bytes)
            } else {
                let mut bytes = Vec::with_capacity(indices.len() * 4);
                for index in indices {
                    bytes.extend_from_slice(&index.to_le_bytes());
                }
                (5125u32, bytes)
            };
            let view = self.push_bytes(&bytes, Some(34963));
            let accessor = self.add_accessor(
                view,
                component_type,
                indices.len(),
                "SCALAR",
                None,
                None,
            );
            let material = match group.material {
                Some(id) => {
                    Some(*self.material_indices.get(&id).ok_or_else(|| {
                        GltfError::Malformed(format!(
                            "mesh `{}` references unknown material {id:?}",
                            mesh.name
                        ))
                    })?)
                }
                None => None,
            };
            primitives.push(GltfPrimitive {
                attributes: attributes.clone(),
                indices: Some(accessor),
                material,
                mode: Some(4),
            });
        }
        Ok(GltfMesh {
            name: if mesh.name.is_empty() {
                None
            } else {
                Some(mesh.name.clone())
            },
            primitives,
        })
    }

    fn export_cameras(&mut self, scene: &Scene) -> Result<(), GltfError> {
        for (id, camera) in scene.cameras() {
            let name = if camera.name.is_empty() {
                None
            } else {
                Some(camera.name.clone())
            };
            let out = match camera.projection {
                Projection::Perspective(p) => GltfCamera {
                    name,
                    kind: "perspective".into(),
                    perspective: Some(GltfPerspective {
                        yfov: p.fov_y_radians,
                        aspect_ratio: Some(p.aspect),
                        znear: p.near,
                        zfar: Some(p.far),
                    }),
                    orthographic: None,
                },
                Projection::Orthographic(o) => GltfCamera {
                    name,
                    kind: "orthographic".into(),
                    perspective: None,
                    orthographic: Some(GltfOrthographic {
                        xmag: o.height * o.aspect * 0.5,
                        ymag: o.height * 0.5,
                        znear: o.near,
                        zfar: o.far,
                    }),
                },
            };
            let index = self.doc.cameras.len();
            self.doc.cameras.push(out);
            self.camera_indices.insert(id, index);
        }
        Ok(())
    }

    fn export_skins(
        &mut self,
        scene: &Scene,
        node_indices: &BTreeMap<NodeId, usize>,
    ) -> Result<(), GltfError> {
        let skins: Vec<(SkinId, Skin)> =
            scene.skins().map(|(id, skin)| (id, skin.clone())).collect();
        for (id, skin) in skins {
            let mut joints = Vec::with_capacity(skin.joints.len());
            for joint in &skin.joints {
                let index =
                    *node_indices.get(&joint.node).ok_or_else(|| {
                        GltfError::Malformed(format!(
                            "skin `{}` references a missing node",
                            skin.name
                        ))
                    })?;
                joints.push(index);
            }
            let inverse_bind_matrices = if skin.joints.is_empty() {
                None
            } else {
                let mut bytes = Vec::with_capacity(skin.joints.len() * 64);
                for joint in &skin.joints {
                    for col in &joint.inverse_bind.cols {
                        push_f32(&mut bytes, col.x as f32);
                        push_f32(&mut bytes, col.y as f32);
                        push_f32(&mut bytes, col.z as f32);
                        push_f32(&mut bytes, col.w as f32);
                    }
                }
                let view = self.push_bytes(&bytes, None);
                Some(self.add_accessor(
                    view,
                    5126,
                    skin.joints.len(),
                    "MAT4",
                    None,
                    None,
                ))
            };
            let skeleton = match skin.skeleton_root {
                Some(node) => {
                    Some(*node_indices.get(&node).ok_or_else(|| {
                        GltfError::Malformed(format!(
                            "skin `{}` skeleton root is missing",
                            skin.name
                        ))
                    })?)
                }
                None => None,
            };
            let index = self.doc.skins.len();
            self.doc.skins.push(GltfSkin {
                name: if skin.name.is_empty() {
                    None
                } else {
                    Some(skin.name.clone())
                },
                joints,
                inverse_bind_matrices,
                skeleton,
            });
            self.skin_indices.insert(id, index);
        }
        Ok(())
    }

    fn export_nodes(
        &mut self,
        scene: &Scene,
        node_indices: &BTreeMap<NodeId, usize>,
    ) -> Result<(), GltfError> {
        for (id, node) in scene.nodes().iter() {
            let children = node
                .children
                .iter()
                .map(|child| {
                    node_indices.get(child).copied().ok_or_else(|| {
                        GltfError::Malformed(format!(
                            "node references missing child {child:?}"
                        ))
                    })
                })
                .collect::<Result<Vec<_>, _>>()?;
            let mesh = match node.attachments.mesh {
                Some(mesh) => {
                    Some(*self.mesh_indices.get(&mesh).ok_or_else(|| {
                        GltfError::Malformed(format!(
                            "node references missing mesh {mesh:?}"
                        ))
                    })?)
                }
                None => None,
            };
            let camera = match node.attachments.camera {
                Some(camera) => Some(
                    *self.camera_indices.get(&camera).ok_or_else(|| {
                        GltfError::Malformed(format!(
                            "node references missing camera {camera:?}"
                        ))
                    })?,
                ),
                None => None,
            };
            let skin = match node.attachments.skin {
                Some(skin) => {
                    Some(*self.skin_indices.get(&skin).ok_or_else(|| {
                        GltfError::Malformed(format!(
                            "node references missing skin {skin:?}"
                        ))
                    })?)
                }
                None => None,
            };
            let rotation = node
                .local
                .rotation
                .try_normalize()
                .unwrap_or_else(DQuat::identity);
            let out = GltfNode {
                name: if node.name.is_empty() {
                    None
                } else {
                    Some(node.name.clone())
                },
                children,
                mesh,
                camera,
                skin,
                matrix: None,
                translation: Some([
                    node.local.translation.x,
                    node.local.translation.y,
                    node.local.translation.z,
                ]),
                rotation: Some([
                    rotation.x, rotation.y, rotation.z, rotation.w,
                ]),
                scale: Some([
                    node.local.scale.x,
                    node.local.scale.y,
                    node.local.scale.z,
                ]),
            };
            let index = self.doc.nodes.len();
            debug_assert_eq!(index, node_indices[&id]);
            self.doc.nodes.push(out);
        }
        Ok(())
    }
}

fn push_f32(bytes: &mut Vec<u8>, value: f32) {
    bytes.extend_from_slice(&value.to_le_bytes());
}

fn export_document(
    scene: &Scene,
    embed_images: bool,
) -> Result<(GltfDoc, Vec<u8>), GltfError> {
    let mut exporter = Exporter::new(embed_images);
    exporter.export_textures(scene)?;
    exporter.export_materials(scene)?;
    exporter.export_meshes(scene)?;
    exporter.export_cameras(scene)?;

    let node_ids: Vec<NodeId> =
        scene.nodes().iter().map(|(id, _)| id).collect();
    let node_indices: BTreeMap<NodeId, usize> = node_ids
        .iter()
        .enumerate()
        .map(|(index, id)| (*id, index))
        .collect();
    exporter.export_skins(scene, &node_indices)?;
    exporter.export_nodes(scene, &node_indices)?;

    let roots: Vec<usize> = node_ids
        .iter()
        .filter(|id| {
            scene
                .nodes()
                .get(**id)
                .is_some_and(|node| node.parent.is_none())
        })
        .map(|id| node_indices[id])
        .collect();
    if !exporter.doc.nodes.is_empty() {
        exporter.doc.scene = Some(0);
        exporter.doc.scenes.push(GltfScene {
            name: None,
            nodes: roots,
        });
    }
    if !exporter.buffer.is_empty() {
        exporter.doc.buffers.push(GltfBuffer {
            byte_length: exporter.buffer.len(),
            uri: None,
        });
    }
    Ok((exporter.doc, exporter.buffer))
}

fn sampler_to_gltf(sampler: &Sampler) -> GltfSampler {
    let mag_filter = Some(match sampler.mag_filter {
        Filter::Nearest => 9728,
        Filter::Linear => 9729,
    });
    let min_filter = Some(match (sampler.min_filter, sampler.mip_filter) {
        (Filter::Nearest, MipFilter::None) => 9728,
        (Filter::Linear, MipFilter::None) => 9729,
        (Filter::Nearest, MipFilter::Nearest) => 9984,
        (Filter::Linear, MipFilter::Nearest) => 9985,
        (Filter::Nearest, MipFilter::Linear) => 9986,
        (Filter::Linear, MipFilter::Linear) => 9987,
    });
    let wrap = |mode: Wrap| match mode {
        Wrap::Repeat => 10497,
        Wrap::ClampToEdge => 33071,
        Wrap::MirroredRepeat => 33648,
    };
    GltfSampler {
        name: None,
        min_filter,
        mag_filter,
        wrap_s: Some(wrap(sampler.wrap_s)),
        wrap_t: Some(wrap(sampler.wrap_t)),
    }
}

fn sampler_from_gltf(
    sampler: Option<&GltfSampler>,
) -> Result<Sampler, GltfError> {
    let Some(sampler) = sampler else {
        return Ok(Sampler::default());
    };
    let wrap = |value: Option<u32>| -> Result<Wrap, GltfError> {
        match value {
            None | Some(10497) => Ok(Wrap::Repeat),
            Some(33071) => Ok(Wrap::ClampToEdge),
            Some(33648) => Ok(Wrap::MirroredRepeat),
            Some(other) => Err(GltfError::Unsupported(format!(
                "sampler wrap mode {other}"
            ))),
        }
    };
    let mag_filter = match sampler.mag_filter {
        None | Some(9729) => Filter::Linear,
        Some(9728) => Filter::Nearest,
        Some(other) => {
            return Err(GltfError::Unsupported(format!(
                "sampler magFilter {other}"
            )));
        }
    };
    let (min_filter, mip_filter) = match sampler.min_filter {
        None | Some(9729) => (Filter::Linear, MipFilter::None),
        Some(9728) => (Filter::Nearest, MipFilter::None),
        Some(9984) => (Filter::Nearest, MipFilter::Nearest),
        Some(9985) => (Filter::Linear, MipFilter::Nearest),
        Some(9986) => (Filter::Nearest, MipFilter::Linear),
        Some(9987) => (Filter::Linear, MipFilter::Linear),
        Some(other) => {
            return Err(GltfError::Unsupported(format!(
                "sampler minFilter {other}"
            )));
        }
    };
    Ok(Sampler {
        min_filter,
        mag_filter,
        mip_filter,
        wrap_s: wrap(sampler.wrap_s)?,
        wrap_t: wrap(sampler.wrap_t)?,
        anisotropy: 1,
    })
}

// ---------------------------------------------------------------------------
// Import
// ---------------------------------------------------------------------------

struct DecodedImage {
    width: u32,
    height: u32,
    rgba: Vec<u8>,
}

fn import_document(
    doc: GltfDoc,
    bin: Option<&[u8]>,
) -> Result<Scene, GltfError> {
    if doc.asset.version.is_empty() {
        return Err(GltfError::Malformed("missing `asset.version`".into()));
    }
    if !doc.asset.version.starts_with("2.") {
        return Err(GltfError::Unsupported(format!(
            "glTF version {}",
            doc.asset.version
        )));
    }
    let buffers = load_buffers(&doc, bin)?;
    let images = decode_images(&doc, &buffers)?;
    let image_spaces = infer_image_color_spaces(&doc);
    let mut scene = Scene::new();

    let mut texture_ids = Vec::new();
    for (index, texture) in doc.textures.iter().enumerate() {
        let source = texture.source.ok_or_else(|| {
            GltfError::Malformed(format!(
                "texture {index} has no `source` image"
            ))
        })?;
        let image = images.get(source).ok_or_else(|| {
            GltfError::Malformed(format!(
                "texture {index} references missing image {source}"
            ))
        })?;
        let sampler = match texture.sampler {
            Some(sampler_index) => {
                let sampler =
                    doc.samplers.get(sampler_index).ok_or_else(|| {
                        GltfError::Malformed(format!(
                            "texture {index} references missing sampler \
                             {sampler_index}"
                        ))
                    })?;
                sampler_from_gltf(Some(sampler))?
            }
            None => Sampler::default(),
        };
        let name = texture
            .name
            .clone()
            .or_else(|| doc.images.get(source).and_then(|i| i.name.clone()))
            .unwrap_or_default();
        let color_space = image_spaces
            .get(source)
            .copied()
            .unwrap_or(ColorSpace::Srgb);
        let mut out = Texture::new(
            name,
            image.width,
            image.height,
            4,
            color_space,
            Pixels::U8(image.rgba.clone()),
        )
        .map_err(crate::scene::SceneError::from)?;
        out.sampler = sampler;
        texture_ids.push(scene.add_texture(out)?);
    }

    let mut material_ids = Vec::new();
    for material in &doc.materials {
        let mut out = material_from_gltf(material, &texture_ids)?;
        let name = out.name.clone();
        if !name.is_empty() && scene.materials().by_name(&name).is_some() {
            let mut counter = 2u64;
            loop {
                let candidate = format!("{name}#{counter}");
                if scene.materials().by_name(&candidate).is_none() {
                    out.name = candidate;
                    break;
                }
                counter += 1;
            }
        }
        material_ids.push(scene.add_material(out)?);
    }

    let mut mesh_ids = Vec::new();
    for mesh in &doc.meshes {
        let out = mesh_from_gltf(mesh, &doc, &buffers, &material_ids)?;
        mesh_ids.push(scene.add_mesh(out)?);
    }

    let mut camera_ids = Vec::new();
    for camera in &doc.cameras {
        let out = camera_from_gltf(camera)?;
        camera_ids.push(scene.add_camera(out)?);
    }

    let mut node_ids = Vec::new();
    for node in &doc.nodes {
        let local = node_local_from_gltf(node)?;
        let name = node.name.clone().unwrap_or_default();
        let id = scene.nodes_mut().insert(name, local).map_err(|e| {
            GltfError::Malformed(format!("invalid node arena: {e}"))
        })?;
        node_ids.push(id);
    }
    for (parent_index, node) in doc.nodes.iter().enumerate() {
        let parent = node_ids[parent_index];
        for &child_index in &node.children {
            let child = *node_ids.get(child_index).ok_or_else(|| {
                GltfError::Malformed(format!(
                    "node {parent_index} references missing child \
                     {child_index}"
                ))
            })?;
            let arena = scene.nodes_mut();
            if arena
                .parent(child)
                .map_err(|e| {
                    GltfError::Malformed(format!("node hierarchy error: {e}"))
                })?
                .is_some()
            {
                return Err(GltfError::Malformed(format!(
                    "node {child_index} has more than one parent"
                )));
            }
            arena.set_parent(child, Some(parent)).map_err(|e| {
                GltfError::Malformed(format!("invalid node hierarchy: {e}"))
            })?;
        }
    }

    let mut skin_ids = Vec::new();
    for skin in &doc.skins {
        let out = skin_from_gltf(skin, &doc, &buffers, &node_ids)?;
        skin_ids.push(scene.add_skin(out)?);
    }

    for (index, node) in doc.nodes.iter().enumerate() {
        let id = node_ids[index];
        let mut attachments = NodeAttachments::default();
        if let Some(mesh_index) = node.mesh {
            attachments.mesh =
                Some(*mesh_ids.get(mesh_index).ok_or_else(|| {
                    GltfError::Malformed(format!(
                        "node {index} references missing mesh {mesh_index}"
                    ))
                })?);
        }
        if let Some(camera_index) = node.camera {
            attachments.camera =
                Some(*camera_ids.get(camera_index).ok_or_else(|| {
                    GltfError::Malformed(format!(
                        "node {index} references missing camera {camera_index}"
                    ))
                })?);
        }
        if let Some(skin_index) = node.skin {
            attachments.skin =
                Some(*skin_ids.get(skin_index).ok_or_else(|| {
                    GltfError::Malformed(format!(
                        "node {index} references missing skin {skin_index}"
                    ))
                })?);
        }
        scene.set_attachments(id, attachments)?;
    }
    scene.validate()?;
    Ok(scene)
}

fn load_buffers(
    doc: &GltfDoc,
    bin: Option<&[u8]>,
) -> Result<Vec<Vec<u8>>, GltfError> {
    let mut out = Vec::with_capacity(doc.buffers.len());
    for (index, buffer) in doc.buffers.iter().enumerate() {
        let data = match &buffer.uri {
            Some(uri) => {
                let decoded = decode_data_uri(uri)?;
                if decoded.len() < buffer.byte_length {
                    return Err(GltfError::Malformed(format!(
                        "buffer {index} declares {} bytes but URI holds {}",
                        buffer.byte_length,
                        decoded.len()
                    )));
                }
                decoded[..buffer.byte_length].to_vec()
            }
            None => {
                let bin = bin.ok_or_else(|| {
                    GltfError::Malformed(format!(
                        "buffer {index} has no URI and there is no GLB BIN \
                         chunk"
                    ))
                })?;
                if bin.len() < buffer.byte_length {
                    return Err(GltfError::Malformed(format!(
                        "buffer {index} declares {} bytes but the BIN chunk \
                         holds {}",
                        buffer.byte_length,
                        bin.len()
                    )));
                }
                bin[..buffer.byte_length].to_vec()
            }
        };
        out.push(data);
    }
    Ok(out)
}

fn buffer_view_slice<'a>(
    doc: &GltfDoc,
    buffers: &'a [Vec<u8>],
    index: usize,
) -> Result<&'a [u8], GltfError> {
    let view = doc.buffer_views.get(index).ok_or_else(|| {
        GltfError::Malformed(format!("missing bufferView {index}"))
    })?;
    let buffer = buffers.get(view.buffer).ok_or_else(|| {
        GltfError::Malformed(format!(
            "bufferView {index} references missing buffer {}",
            view.buffer
        ))
    })?;
    let start = view.byte_offset.unwrap_or(0);
    let end = start.checked_add(view.byte_length).ok_or_else(|| {
        GltfError::Malformed(format!("bufferView {index} offset overflow"))
    })?;
    if end > buffer.len() {
        return Err(GltfError::Malformed(format!(
            "bufferView {index} spans {start}..{end} but buffer holds {} bytes",
            buffer.len()
        )));
    }
    Ok(&buffer[start..end])
}

fn decode_images(
    doc: &GltfDoc,
    buffers: &[Vec<u8>],
) -> Result<Vec<DecodedImage>, GltfError> {
    let mut out = Vec::with_capacity(doc.images.len());
    for (index, image) in doc.images.iter().enumerate() {
        let bytes: Vec<u8> = if let Some(uri) = &image.uri {
            decode_data_uri(uri)?
        } else if let Some(view_index) = image.buffer_view {
            if let Some(mime) = &image.mime_type
                && !mime.eq_ignore_ascii_case("image/png")
            {
                return Err(GltfError::Unsupported(format!(
                    "image {index} uses unsupported MIME type `{mime}`"
                )));
            }
            buffer_view_slice(doc, buffers, view_index)?.to_vec()
        } else {
            return Err(GltfError::Malformed(format!(
                "image {index} has neither `uri` nor `bufferView`"
            )));
        };
        let (width, height, rgba) = decode_png(&bytes)
            .map_err(|e| GltfError::Malformed(format!("image {index}: {e}")))?;
        out.push(DecodedImage {
            width,
            height,
            rgba,
        });
    }
    Ok(out)
}

fn infer_image_color_spaces(doc: &GltfDoc) -> Vec<ColorSpace> {
    let mut srgb = vec![false; doc.images.len()];
    let mut data = vec![false; doc.images.len()];
    let mark =
        |index: usize, is_srgb: bool, srgb: &mut [bool], data: &mut [bool]| {
            if let Some(tex) = doc.textures.get(index)
                && let Some(source) = tex.source
                && source < srgb.len()
            {
                if is_srgb {
                    srgb[source] = true;
                } else {
                    data[source] = true;
                }
            }
        };
    for material in &doc.materials {
        if let Some(pbr) = &material.pbr_metallic_roughness {
            if let Some(info) = &pbr.base_color_texture {
                mark(info.index, true, &mut srgb, &mut data);
            }
            if let Some(info) = &pbr.metallic_roughness_texture {
                mark(info.index, false, &mut srgb, &mut data);
            }
        }
        if let Some(info) = &material.normal_texture {
            mark(info.index, false, &mut srgb, &mut data);
        }
        if let Some(info) = &material.occlusion_texture {
            mark(info.index, false, &mut srgb, &mut data);
        }
        if let Some(info) = &material.emissive_texture {
            mark(info.index, true, &mut srgb, &mut data);
        }
    }
    (0..doc.images.len())
        .map(|index| {
            if srgb[index] {
                ColorSpace::Srgb
            } else if data[index] {
                ColorSpace::Data
            } else {
                ColorSpace::Linear
            }
        })
        .collect()
}

fn tex_coord(value: Option<u32>, index: usize) -> Result<u8, GltfError> {
    match value.unwrap_or(0) {
        0 => Ok(0),
        1 => Ok(1),
        other => Err(GltfError::Unsupported(format!(
            "texture {index} uses TEXCOORD_{other}"
        ))),
    }
}

fn texture_id_for(
    index: usize,
    texture_ids: &[TextureId],
) -> Result<TextureId, GltfError> {
    texture_ids
        .get(index)
        .copied()
        .ok_or_else(|| GltfError::Malformed(format!("missing texture {index}")))
}

fn material_from_gltf(
    material: &GltfMaterial,
    texture_ids: &[TextureId],
) -> Result<Material, GltfError> {
    let mut out = Material {
        name: material.name.clone().unwrap_or_default(),
        ..Material::default()
    };
    if let Some(pbr) = &material.pbr_metallic_roughness {
        if let Some(factor) = pbr.base_color_factor {
            out.base_color = Rgb::new(factor[0], factor[1], factor[2]);
        }
        out.base_metalness = pbr.metallic_factor.unwrap_or(1.0);
        out.base_roughness = pbr.roughness_factor.unwrap_or(1.0);
        if let Some(info) = &pbr.base_color_texture {
            let id = texture_id_for(info.index, texture_ids)?;
            let mut binding = TextureBinding::new(id);
            binding.uv_set = tex_coord(info.tex_coord, info.index)?;
            out.set_texture(TextureSlot::BaseColor, binding);
        }
        if let Some(info) = &pbr.metallic_roughness_texture {
            let id = texture_id_for(info.index, texture_ids)?;
            let uv_set = tex_coord(info.tex_coord, info.index)?;
            let mut metal = MaskBinding::new(id);
            metal.channel = ColorChannel::Green;
            metal.uv_set = uv_set;
            out.set_mask(MaskSlot::BaseMetalness, metal);
            let mut rough = MaskBinding::new(id);
            rough.channel = ColorChannel::Blue;
            rough.uv_set = uv_set;
            out.set_mask(MaskSlot::BaseRoughness, rough);
        }
    } else {
        out.base_color = Rgb::WHITE;
        out.base_metalness = 1.0;
        out.base_roughness = 1.0;
    }
    if let Some(normal) = &material.normal_texture {
        let id = texture_id_for(normal.index, texture_ids)?;
        let mut binding = TextureBinding::new(id);
        binding.uv_set = tex_coord(normal.tex_coord, normal.index)?;
        if let Some(scale) = normal.scale {
            binding.strength = scale;
        }
        out.set_texture(TextureSlot::Normal, binding);
    }
    if let Some(occlusion) = &material.occlusion_texture {
        let id = texture_id_for(occlusion.index, texture_ids)?;
        let mut binding = TextureBinding::new(id);
        binding.uv_set = tex_coord(occlusion.tex_coord, occlusion.index)?;
        if let Some(strength) = occlusion.strength {
            binding.strength = strength;
        }
        out.set_texture(TextureSlot::Occlusion, binding);
    }
    if let Some(info) = &material.emissive_texture {
        let id = texture_id_for(info.index, texture_ids)?;
        let mut binding = TextureBinding::new(id);
        binding.uv_set = tex_coord(info.tex_coord, info.index)?;
        out.set_texture(TextureSlot::Emissive, binding);
    }
    if let Some(factor) = material.emissive_factor {
        out.emission_color = Rgb::new(factor[0], factor[1], factor[2]);
        out.emission_strength = if factor.iter().any(|value| *value != 0.0) {
            1.0
        } else {
            0.0
        };
    }
    out.alpha_mode = match material.alpha_mode.as_deref() {
        None | Some("OPAQUE") => AlphaMode::Opaque,
        Some("MASK") => AlphaMode::Mask,
        Some("BLEND") => AlphaMode::Blend,
        Some(other) => {
            return Err(GltfError::Unsupported(format!("alphaMode `{other}`")));
        }
    };
    out.alpha_cutoff = material.alpha_cutoff.unwrap_or(0.5);
    out.double_sided = material.double_sided.unwrap_or(false);
    Ok(out)
}

// ---------------------------------------------------------------------------
// Accessors
// ---------------------------------------------------------------------------

struct AccessorView<'a> {
    data: &'a [u8],
    base: usize,
    stride: usize,
    count: usize,
    components: usize,
    component_type: u32,
    normalized: bool,
}

impl AccessorView<'_> {
    fn read_f32(&self) -> Result<Vec<f32>, GltfError> {
        if self.component_type != 5126 {
            return Err(GltfError::Unsupported(format!(
                "accessor componentType {} where FLOAT (5126) is required",
                self.component_type
            )));
        }
        let mut out = Vec::with_capacity(self.count * self.components);
        for element in 0..self.count {
            let start = self.base + element * self.stride;
            for component in 0..self.components {
                let offset = start + component * 4;
                let bytes = &self.data[offset..offset + 4];
                out.push(f32::from_le_bytes([
                    bytes[0], bytes[1], bytes[2], bytes[3],
                ]));
            }
        }
        Ok(out)
    }

    fn read_u32(&self) -> Result<Vec<u32>, GltfError> {
        let mut out = Vec::with_capacity(self.count * self.components);
        for element in 0..self.count {
            let start = self.base + element * self.stride;
            for component in 0..self.components {
                let offset = start
                    + component
                        * match self.component_type {
                            5121 => 1usize,
                            5123 => 2,
                            5125 => 4,
                            _ => {
                                return Err(GltfError::Unsupported(format!(
                                    "accessor componentType {} where an \
                                     unsigned integer is required",
                                    self.component_type
                                )));
                            }
                        };
                let value = match self.component_type {
                    5121 => u32::from(self.data[offset]),
                    5123 => u32::from(u16::from_le_bytes([
                        self.data[offset],
                        self.data[offset + 1],
                    ])),
                    _ => u32::from_le_bytes([
                        self.data[offset],
                        self.data[offset + 1],
                        self.data[offset + 2],
                        self.data[offset + 3],
                    ]),
                };
                out.push(value);
            }
        }
        Ok(out)
    }

    fn read_weights(&self) -> Result<Vec<f32>, GltfError> {
        match self.component_type {
            5126 => self.read_f32(),
            5121 | 5123 => {
                if !self.normalized {
                    return Err(GltfError::Malformed(
                        "integer WEIGHTS_0 accessor must be normalized".into(),
                    ));
                }
                let raw = self.read_u32()?;
                let scale = if self.component_type == 5121 {
                    255.0f32
                } else {
                    65_535.0f32
                };
                Ok(raw.into_iter().map(|value| value as f32 / scale).collect())
            }
            other => Err(GltfError::Unsupported(format!(
                "WEIGHTS_0 componentType {other}"
            ))),
        }
    }
}

fn components_for_type(ty: &str) -> Result<usize, GltfError> {
    match ty {
        "SCALAR" => Ok(1),
        "VEC2" => Ok(2),
        "VEC3" => Ok(3),
        "VEC4" | "MAT2" => Ok(4),
        "MAT3" => Ok(9),
        "MAT4" => Ok(16),
        other => {
            Err(GltfError::Unsupported(format!("accessor type `{other}`")))
        }
    }
}

fn component_size(component_type: u32) -> Result<usize, GltfError> {
    match component_type {
        5120 | 5121 => Ok(1),
        5122 | 5123 => Ok(2),
        5125 | 5126 => Ok(4),
        other => Err(GltfError::Unsupported(format!(
            "accessor componentType {other}"
        ))),
    }
}

fn accessor_view<'a>(
    doc: &GltfDoc,
    buffers: &'a [Vec<u8>],
    index: usize,
) -> Result<AccessorView<'a>, GltfError> {
    let accessor = doc.accessors.get(index).ok_or_else(|| {
        GltfError::Malformed(format!("missing accessor {index}"))
    })?;
    if accessor.sparse.is_some() {
        return Err(GltfError::Unsupported(format!(
            "accessor {index} is sparse"
        )));
    }
    let components = components_for_type(&accessor.type_field)?;
    let size = component_size(accessor.component_type)?;
    let element_size = components.checked_mul(size).ok_or_else(|| {
        GltfError::Malformed(format!("accessor {index} element overflow"))
    })?;
    let view_index = accessor.buffer_view.ok_or_else(|| {
        GltfError::Unsupported(format!("accessor {index} has no bufferView"))
    })?;
    let view = doc.buffer_views.get(view_index).ok_or_else(|| {
        GltfError::Malformed(format!(
            "accessor {index} references missing bufferView {view_index}"
        ))
    })?;
    let data = buffer_view_slice(doc, buffers, view_index)?;
    let base = accessor.byte_offset.unwrap_or(0);
    let stride = view.byte_stride.unwrap_or(element_size);
    if stride < element_size {
        return Err(GltfError::Malformed(format!(
            "bufferView {view_index} byteStride {stride} is smaller than \
             element size {element_size}"
        )));
    }
    if accessor.count > 0 {
        let last = (accessor.count - 1)
            .checked_mul(stride)
            .and_then(|offset| offset.checked_add(element_size))
            .and_then(|end| base.checked_add(end))
            .ok_or_else(|| {
                GltfError::Malformed(format!("accessor {index} range overflow"))
            })?;
        if last > data.len() {
            return Err(GltfError::Malformed(format!(
                "accessor {index} needs {last} bytes but bufferView holds {}",
                data.len()
            )));
        }
    } else if base > data.len() {
        return Err(GltfError::Malformed(format!(
            "accessor {index} offset {base} exceeds bufferView length {}",
            data.len()
        )));
    }
    Ok(AccessorView {
        data,
        base,
        stride,
        count: accessor.count,
        components,
        component_type: accessor.component_type,
        normalized: accessor.normalized.unwrap_or(false),
    })
}

fn read_vec3_attribute(
    doc: &GltfDoc,
    buffers: &[Vec<u8>],
    index: usize,
    name: &str,
    expected_count: Option<usize>,
) -> Result<Vec<Vec3>, GltfError> {
    let view = accessor_view(doc, buffers, index)?;
    if view.components != 3 {
        return Err(GltfError::Malformed(format!(
            "{name} accessor must be VEC3, got type with {} components",
            view.components
        )));
    }
    if let Some(expected) = expected_count
        && view.count != expected
    {
        return Err(GltfError::Malformed(format!(
            "{name} has {} elements, expected {expected}",
            view.count
        )));
    }
    let values = view.read_f32()?;
    Ok(values
        .chunks_exact(3)
        .map(|c| Vec3::new(c[0], c[1], c[2]))
        .collect())
}

fn read_vec2_attribute(
    doc: &GltfDoc,
    buffers: &[Vec<u8>],
    index: usize,
    name: &str,
    expected_count: usize,
) -> Result<Vec<Vec2>, GltfError> {
    let view = accessor_view(doc, buffers, index)?;
    if view.components != 2 || view.component_type != 5126 {
        return Err(GltfError::Malformed(format!(
            "{name} accessor must be FLOAT VEC2"
        )));
    }
    if view.count != expected_count {
        return Err(GltfError::Malformed(format!(
            "{name} has {} elements, expected {expected_count}",
            view.count
        )));
    }
    let values = view.read_f32()?;
    Ok(values
        .chunks_exact(2)
        .map(|c| Vec2::new(c[0], c[1]))
        .collect())
}

fn read_vec4_attribute(
    doc: &GltfDoc,
    buffers: &[Vec<u8>],
    index: usize,
    name: &str,
    expected_count: usize,
) -> Result<Vec<Vec4>, GltfError> {
    let view = accessor_view(doc, buffers, index)?;
    if view.components != 4 || view.component_type != 5126 {
        return Err(GltfError::Malformed(format!(
            "{name} accessor must be FLOAT VEC4"
        )));
    }
    if view.count != expected_count {
        return Err(GltfError::Malformed(format!(
            "{name} has {} elements, expected {expected_count}",
            view.count
        )));
    }
    let values = view.read_f32()?;
    Ok(values
        .chunks_exact(4)
        .map(|c| Vec4::new(c[0], c[1], c[2], c[3]))
        .collect())
}

fn read_color_attribute(
    doc: &GltfDoc,
    buffers: &[Vec<u8>],
    index: usize,
    expected_count: usize,
) -> Result<Vec<Rgba>, GltfError> {
    let view = accessor_view(doc, buffers, index)?;
    if !(view.components == 3 || view.components == 4)
        || view.component_type != 5126
    {
        return Err(GltfError::Malformed(
            "COLOR_0 accessor must be FLOAT VEC3 or VEC4".into(),
        ));
    }
    if view.count != expected_count {
        return Err(GltfError::Malformed(format!(
            "COLOR_0 has {} elements, expected {expected_count}",
            view.count
        )));
    }
    let values = view.read_f32()?;
    Ok(values
        .chunks_exact(view.components)
        .map(|c| {
            if c.len() == 4 {
                Rgba::new(c[0], c[1], c[2], c[3])
            } else {
                Rgba::new(c[0], c[1], c[2], 1.0)
            }
        })
        .collect())
}

struct VertexBlock {
    positions: Vec<Vec3>,
    normals: Option<Vec<Vec3>>,
    tangents: Option<Vec<Vec4>>,
    uvs: Option<Vec<Vec2>>,
    colors: Option<Vec<Rgba>>,
    joints: Option<Vec<[u16; 4]>>,
    weights: Option<Vec<[f32; 4]>>,
}

struct ImportedPrimitive {
    block: usize,
    indices: Vec<u32>,
    material: Option<MaterialId>,
}

fn read_primitive(
    primitive: &GltfPrimitive,
    doc: &GltfDoc,
    buffers: &[Vec<u8>],
    material_ids: &[MaterialId],
) -> Result<(VertexBlock, Vec<u32>, Option<MaterialId>), GltfError> {
    if let Some(mode) = primitive.mode
        && mode != 4
    {
        return Err(GltfError::Unsupported(format!(
            "primitive mode {mode} (only TRIANGLES = 4 is supported)"
        )));
    }
    let position_index =
        *primitive.attributes.get("POSITION").ok_or_else(|| {
            GltfError::Malformed("primitive has no POSITION attribute".into())
        })?;
    let positions =
        read_vec3_attribute(doc, buffers, position_index, "POSITION", None)?;
    let vertex_count = positions.len();
    if vertex_count == 0 {
        return Err(GltfError::Malformed(
            "primitive POSITION accessor is empty".into(),
        ));
    }
    let normals = primitive
        .attributes
        .get("NORMAL")
        .map(|index| {
            read_vec3_attribute(
                doc,
                buffers,
                *index,
                "NORMAL",
                Some(vertex_count),
            )
        })
        .transpose()?;
    let tangents = primitive
        .attributes
        .get("TANGENT")
        .map(|index| {
            read_vec4_attribute(doc, buffers, *index, "TANGENT", vertex_count)
        })
        .transpose()?;
    let uvs = primitive
        .attributes
        .get("TEXCOORD_0")
        .map(|index| {
            read_vec2_attribute(
                doc,
                buffers,
                *index,
                "TEXCOORD_0",
                vertex_count,
            )
        })
        .transpose()?;
    let colors = primitive
        .attributes
        .get("COLOR_0")
        .map(|index| read_color_attribute(doc, buffers, *index, vertex_count))
        .transpose()?;
    let joints = primitive
        .attributes
        .get("JOINTS_0")
        .map(|index| -> Result<Vec<[u16; 4]>, GltfError> {
            let view = accessor_view(doc, buffers, *index)?;
            if view.components != 4 || view.component_type == 5126 {
                return Err(GltfError::Malformed(
                    "JOINTS_0 must be an integer VEC4".into(),
                ));
            }
            if view.count != vertex_count {
                return Err(GltfError::Malformed(format!(
                    "JOINTS_0 has {} elements, expected {vertex_count}",
                    view.count
                )));
            }
            let raw = view.read_u32()?;
            let mut out = Vec::with_capacity(vertex_count);
            for chunk in raw.chunks_exact(4) {
                let mut entry = [0u16; 4];
                for (slot, value) in entry.iter_mut().zip(chunk) {
                    *slot = u16::try_from(*value).map_err(|_| {
                        GltfError::Malformed(
                            "JOINTS_0 value exceeds u16".into(),
                        )
                    })?;
                }
                out.push(entry);
            }
            Ok(out)
        })
        .transpose()?;
    let weights = primitive
        .attributes
        .get("WEIGHTS_0")
        .map(|index| -> Result<Vec<[f32; 4]>, GltfError> {
            let view = accessor_view(doc, buffers, *index)?;
            if view.components != 4 {
                return Err(GltfError::Malformed(
                    "WEIGHTS_0 must be VEC4".into(),
                ));
            }
            if view.count != vertex_count {
                return Err(GltfError::Malformed(format!(
                    "WEIGHTS_0 has {} elements, expected {vertex_count}",
                    view.count
                )));
            }
            let raw = view.read_weights()?;
            Ok(raw
                .chunks_exact(4)
                .map(|c| [c[0], c[1], c[2], c[3]])
                .collect())
        })
        .transpose()?;
    let indices = match primitive.indices {
        Some(index) => {
            let view = accessor_view(doc, buffers, index)?;
            if view.components != 1 {
                return Err(GltfError::Malformed(
                    "index accessor must be SCALAR".into(),
                ));
            }
            let raw = view.read_u32()?;
            for value in &raw {
                if *value as usize >= vertex_count {
                    return Err(GltfError::Malformed(format!(
                        "primitive index {value} is out of range for \
                         {vertex_count} vertices"
                    )));
                }
            }
            raw
        }
        None => (0..vertex_count as u32).collect(),
    };
    if !indices.len().is_multiple_of(3) {
        return Err(GltfError::Malformed(format!(
            "primitive index count {} is not a multiple of 3",
            indices.len()
        )));
    }
    let material = match primitive.material {
        Some(index) => Some(*material_ids.get(index).ok_or_else(|| {
            GltfError::Malformed(format!(
                "primitive references missing material {index}"
            ))
        })?),
        None => None,
    };
    Ok((
        VertexBlock {
            positions,
            normals,
            tangents,
            uvs,
            colors,
            joints,
            weights,
        },
        indices,
        material,
    ))
}

fn mesh_from_gltf(
    mesh: &GltfMesh,
    doc: &GltfDoc,
    buffers: &[Vec<u8>],
    material_ids: &[MaterialId],
) -> Result<Mesh, GltfError> {
    // Primitives often share the same vertex accessors (one vertex buffer
    // sliced by several index accessors), so reuse a vertex block whenever
    // the attribute accessor set matches.
    let mut blocks: Vec<VertexBlock> = Vec::new();
    let mut block_map: BTreeMap<Vec<(String, usize)>, usize> = BTreeMap::new();
    let mut primitives = Vec::with_capacity(mesh.primitives.len());
    for primitive in &mesh.primitives {
        let (block, indices, material) =
            read_primitive(primitive, doc, buffers, material_ids)?;
        let signature: Vec<(String, usize)> = primitive
            .attributes
            .iter()
            .map(|(name, index)| (name.clone(), *index))
            .collect();
        let block_index = match block_map.get(&signature) {
            Some(index) => *index,
            None => {
                let index = blocks.len();
                blocks.push(block);
                block_map.insert(signature, index);
                index
            }
        };
        primitives.push(ImportedPrimitive {
            block: block_index,
            indices,
            material,
        });
    }
    let mut out = Mesh::new(mesh.name.clone().unwrap_or_default());
    let has_normals = blocks.iter().any(|b| b.normals.is_some());
    let has_tangents = blocks.iter().any(|b| b.tangents.is_some());
    let has_uvs = blocks.iter().any(|b| b.uvs.is_some());
    let has_colors = blocks.iter().any(|b| b.colors.is_some());
    let has_skin = blocks
        .iter()
        .any(|b| b.joints.is_some() || b.weights.is_some());
    let mut skin_joints = Vec::new();
    let mut skin_weights = Vec::new();
    let mut base_offsets = Vec::with_capacity(blocks.len());
    for block in &blocks {
        let count = block.positions.len();
        base_offsets.push(out.positions.len());
        out.positions.extend_from_slice(&block.positions);
        if has_normals {
            match &block.normals {
                Some(values) => out.normals.extend_from_slice(values),
                None => {
                    out.normals
                        .extend(std::iter::repeat_n(Vec3::zero(), count));
                }
            }
        }
        if has_tangents {
            match &block.tangents {
                Some(values) => out.tangents.extend_from_slice(values),
                None => {
                    out.tangents.extend(std::iter::repeat_n(
                        Vec4::new(0.0, 0.0, 0.0, 1.0),
                        count,
                    ));
                }
            }
        }
        if has_uvs {
            match &block.uvs {
                Some(values) => out.uvs.extend_from_slice(values),
                None => {
                    out.uvs.extend(std::iter::repeat_n(
                        Vec2::new(0.0, 0.0),
                        count,
                    ));
                }
            }
        }
        if has_colors {
            match &block.colors {
                Some(values) => out.colors.extend_from_slice(values),
                None => {
                    out.colors.extend(std::iter::repeat_n(
                        Rgba::new(1.0, 1.0, 1.0, 1.0),
                        count,
                    ));
                }
            }
        }
        if has_skin {
            match (&block.joints, &block.weights) {
                (Some(joints), Some(weights)) => {
                    skin_joints.extend_from_slice(joints);
                    skin_weights.extend_from_slice(weights);
                }
                (None, None) => {
                    skin_joints.extend(std::iter::repeat_n([0u16; 4], count));
                    skin_weights.extend(std::iter::repeat_n(
                        [1.0f32, 0.0, 0.0, 0.0],
                        count,
                    ));
                }
                _ => {
                    return Err(GltfError::Malformed(
                        "primitive must carry both JOINTS_0 and WEIGHTS_0"
                            .into(),
                    ));
                }
            }
        }
    }
    for primitive in &primitives {
        let base = base_offsets[primitive.block];
        let base_u32 = u32::try_from(base).map_err(|_| {
            GltfError::Malformed("mesh has too many vertices".into())
        })?;
        let adjusted = primitive
            .indices
            .iter()
            .map(|index| {
                base_u32.checked_add(*index).ok_or_else(|| {
                    GltfError::Malformed("merged mesh index overflow".into())
                })
            })
            .collect::<Result<Vec<u32>, _>>()?;
        out.add_group(Topology::Triangles, &adjusted, primitive.material)
            .map_err(|e| {
                GltfError::Malformed(format!(
                    "mesh `{}` primitive is invalid: {e}",
                    out.name
                ))
            })?;
    }
    if has_skin {
        out.skin = Some(SkinWeights {
            joints: skin_joints,
            weights: skin_weights,
        });
    }
    Ok(out)
}

fn camera_from_gltf(camera: &GltfCamera) -> Result<Camera, GltfError> {
    let name = camera.name.clone().unwrap_or_default();
    match camera.kind.as_str() {
        "perspective" => {
            let p = camera.perspective.as_ref().ok_or_else(|| {
                GltfError::Malformed(format!(
                    "perspective camera `{name}` has no perspective block"
                ))
            })?;
            let aspect = p.aspect_ratio.unwrap_or(1.0);
            let far = p.zfar.unwrap_or_else(|| p.znear.max(1.0) * 1000.0);
            Camera::perspective(name, p.yfov.to_degrees(), aspect, p.znear, far)
                .map_err(|e| {
                    GltfError::Malformed(format!(
                        "invalid perspective camera: {e}"
                    ))
                })
        }
        "orthographic" => {
            let o = camera.orthographic.as_ref().ok_or_else(|| {
                GltfError::Malformed(format!(
                    "orthographic camera `{name}` has no orthographic block"
                ))
            })?;
            if o.ymag <= 0.0 || !o.ymag.is_finite() {
                return Err(GltfError::Malformed(format!(
                    "orthographic camera `{name}` has non-positive ymag"
                )));
            }
            Camera::orthographic(
                name,
                2.0 * o.ymag,
                o.xmag / o.ymag,
                o.znear,
                o.zfar,
            )
            .map_err(|e| {
                GltfError::Malformed(format!(
                    "invalid orthographic camera: {e}"
                ))
            })
        }
        other => Err(GltfError::Unsupported(format!("camera type `{other}`"))),
    }
}

fn decompose_matrix(matrix: &[f64; 16]) -> Result<DTransform, GltfError> {
    if !matrix.iter().all(|value| value.is_finite()) {
        return Err(GltfError::Malformed(
            "node matrix contains a non-finite value".into(),
        ));
    }
    if matrix[3] != 0.0
        || matrix[7] != 0.0
        || matrix[11] != 0.0
        || matrix[15] != 1.0
    {
        return Err(GltfError::Unsupported("node matrix is not affine".into()));
    }
    let c0 = DVec3::new(matrix[0], matrix[1], matrix[2]);
    let c1 = DVec3::new(matrix[4], matrix[5], matrix[6]);
    let c2 = DVec3::new(matrix[8], matrix[9], matrix[10]);
    let translation = DVec3::new(matrix[12], matrix[13], matrix[14]);
    let mut sx = c0.length();
    let sy = c1.length();
    let sz = c2.length();
    if sx <= f64::EPSILON || sy <= f64::EPSILON || sz <= f64::EPSILON {
        return Err(GltfError::Malformed(
            "node matrix has a zero scale axis".into(),
        ));
    }
    if c0.dot(c1.cross(c2)) < 0.0 {
        sx = -sx;
    }
    let r0 = c0 / sx;
    let r1 = c1 / sy;
    let r2 = c2 / sz;
    // Rotation matrix elements R[row][col].
    let (r00, r10, r20) = (r0.x, r0.y, r0.z);
    let (r01, r11, r21) = (r1.x, r1.y, r1.z);
    let (r02, r12, r22) = (r2.x, r2.y, r2.z);
    let trace = r00 + r11 + r22;
    let (x, y, z, w) = if trace > 0.0 {
        let s = (trace + 1.0).sqrt() * 2.0;
        ((r21 - r12) / s, (r02 - r20) / s, (r10 - r01) / s, 0.25 * s)
    } else if r00 > r11 && r00 > r22 {
        let s = (1.0 + r00 - r11 - r22).sqrt() * 2.0;
        (0.25 * s, (r01 + r10) / s, (r02 + r20) / s, (r21 - r12) / s)
    } else if r11 > r22 {
        let s = (1.0 + r11 - r00 - r22).sqrt() * 2.0;
        ((r01 + r10) / s, 0.25 * s, (r12 + r21) / s, (r02 - r20) / s)
    } else {
        let s = (1.0 + r22 - r00 - r11).sqrt() * 2.0;
        ((r02 + r20) / s, (r12 + r21) / s, 0.25 * s, (r10 - r01) / s)
    };
    let rotation =
        DQuat::from_xyzw(x, y, z, w)
            .try_normalize()
            .ok_or_else(|| {
                GltfError::Malformed(
                    "node matrix has a degenerate rotation".into(),
                )
            })?;
    Ok(DTransform {
        translation,
        rotation,
        scale: DVec3::new(sx, sy, sz),
    })
}

fn node_local_from_gltf(node: &GltfNode) -> Result<DTransform, GltfError> {
    if let Some(matrix) = &node.matrix {
        return decompose_matrix(matrix);
    }
    let translation = node.translation.unwrap_or([0.0, 0.0, 0.0]);
    let rotation = node.rotation.unwrap_or([0.0, 0.0, 0.0, 1.0]);
    let scale = node.scale.unwrap_or([1.0, 1.0, 1.0]);
    for value in translation
        .iter()
        .chain(scale.iter())
        .chain(rotation.iter())
    {
        if !value.is_finite() {
            return Err(GltfError::Malformed(
                "node transform contains a non-finite value".into(),
            ));
        }
    }
    let rotation =
        DQuat::from_xyzw(rotation[0], rotation[1], rotation[2], rotation[3])
            .try_normalize()
            .ok_or_else(|| {
                GltfError::Malformed("node rotation is zero-length".into())
            })?;
    Ok(DTransform {
        translation: DVec3::new(translation[0], translation[1], translation[2]),
        rotation,
        scale: DVec3::new(scale[0], scale[1], scale[2]),
    })
}

fn skin_from_gltf(
    skin: &GltfSkin,
    doc: &GltfDoc,
    buffers: &[Vec<u8>],
    node_ids: &[NodeId],
) -> Result<Skin, GltfError> {
    if skin.joints.is_empty() {
        return Err(GltfError::Malformed(format!(
            "skin `{}` has no joints",
            skin.name.clone().unwrap_or_default()
        )));
    }
    let mut joints = Vec::with_capacity(skin.joints.len());
    for &joint_index in &skin.joints {
        let node = *node_ids.get(joint_index).ok_or_else(|| {
            GltfError::Malformed(format!(
                "skin references missing joint node {joint_index}"
            ))
        })?;
        joints.push(Joint {
            node,
            inverse_bind: DMat4::identity(),
        });
    }
    if let Some(accessor_index) = skin.inverse_bind_matrices {
        let view = accessor_view(doc, buffers, accessor_index)?;
        if view.components != 16 || view.component_type != 5126 {
            return Err(GltfError::Malformed(
                "inverseBindMatrices accessor must be FLOAT MAT4".into(),
            ));
        }
        if view.count != joints.len() {
            return Err(GltfError::Malformed(format!(
                "inverseBindMatrices has {} matrices for {} joints",
                view.count,
                joints.len()
            )));
        }
        let values = view.read_f32()?;
        for (joint, chunk) in joints.iter_mut().zip(values.chunks_exact(16)) {
            let f = |index: usize| f64::from(chunk[index]);
            joint.inverse_bind = DMat4::from_cols(
                DVec4::new(f(0), f(1), f(2), f(3)),
                DVec4::new(f(4), f(5), f(6), f(7)),
                DVec4::new(f(8), f(9), f(10), f(11)),
                DVec4::new(f(12), f(13), f(14), f(15)),
            );
        }
    }
    let skeleton_root = match skin.skeleton {
        Some(index) => Some(*node_ids.get(index).ok_or_else(|| {
            GltfError::Malformed(format!(
                "skin skeleton references missing node {index}"
            ))
        })?),
        None => None,
    };
    Ok(Skin {
        name: skin.name.clone().unwrap_or_default(),
        joints,
        skeleton_root,
    })
}

// ---------------------------------------------------------------------------
// Base64 and data URIs
// ---------------------------------------------------------------------------

const BASE64_ALPHABET: &[u8; 64] =
    b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn base64_encode(data: &[u8]) -> String {
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b0 = u32::from(chunk[0]);
        let b1 = chunk.get(1).map_or(0, |b| u32::from(*b));
        let b2 = chunk.get(2).map_or(0, |b| u32::from(*b));
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(BASE64_ALPHABET[((triple >> 18) & 0x3F) as usize] as char);
        out.push(BASE64_ALPHABET[((triple >> 12) & 0x3F) as usize] as char);
        if chunk.len() > 1 {
            out.push(BASE64_ALPHABET[((triple >> 6) & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(BASE64_ALPHABET[(triple & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

fn base64_decode(input: &str) -> Result<Vec<u8>, GltfError> {
    let mut out = Vec::with_capacity(input.len() / 4 * 3);
    let mut buffer = 0u32;
    let mut bits = 0u32;
    for byte in input.bytes() {
        if byte.is_ascii_whitespace() {
            continue;
        }
        if byte == b'=' {
            break;
        }
        let value = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            other => {
                return Err(GltfError::DataUri(format!(
                    "invalid base64 character 0x{other:02x}"
                )));
            }
        };
        buffer = (buffer << 6) | u32::from(value);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((buffer >> bits) & 0xFF) as u8);
        }
    }
    Ok(out)
}

fn decode_data_uri(uri: &str) -> Result<Vec<u8>, GltfError> {
    let rest = uri.strip_prefix("data:").ok_or_else(|| {
        GltfError::Unsupported(format!(
            "external URI `{uri}` (only embedded data URIs are supported)"
        ))
    })?;
    let (meta, payload) = rest.split_once(',').ok_or_else(|| {
        GltfError::DataUri("missing comma in data URI".into())
    })?;
    if !meta
        .split(';')
        .any(|part| part.eq_ignore_ascii_case("base64"))
    {
        return Err(GltfError::Unsupported("non-base64 data URI".into()));
    }
    base64_decode(payload)
}

// ---------------------------------------------------------------------------
// Minimal stored-DEFLATE PNG codec
// ---------------------------------------------------------------------------

const PNG_SIGNATURE: [u8; 8] = [137, 80, 78, 71, 13, 10, 26, 10];
const MAX_IMAGE_SIDE: u32 = 16_384;

fn encode_texture_png(texture: &Texture) -> Result<Vec<u8>, GltfError> {
    if texture.width == 0
        || texture.height == 0
        || texture.width > MAX_IMAGE_SIDE
        || texture.height > MAX_IMAGE_SIDE
    {
        return Err(GltfError::Unsupported(format!(
            "texture `{}` has unsupported dimensions {}x{}",
            texture.name, texture.width, texture.height
        )));
    }
    let width = texture.width as usize;
    let height = texture.height as usize;
    let mut raw = Vec::with_capacity(height * (1 + width * 4));
    for y in 0..texture.height {
        raw.push(0);
        for x in 0..texture.width {
            let texel = texture.texel(x, y).ok_or_else(|| {
                GltfError::Malformed(format!(
                    "texture `{}` has an invalid texel at ({x}, {y})",
                    texture.name
                ))
            })?;
            let to_byte = |value: f32| -> u8 {
                (value.clamp(0.0, 1.0) * 255.0).round() as u8
            };
            raw.push(to_byte(texel.r));
            raw.push(to_byte(texel.g));
            raw.push(to_byte(texel.b));
            raw.push(to_byte(texel.a));
        }
    }
    let mut out = Vec::new();
    out.extend_from_slice(&PNG_SIGNATURE);
    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&texture.width.to_be_bytes());
    ihdr.extend_from_slice(&texture.height.to_be_bytes());
    ihdr.push(8);
    ihdr.push(6);
    ihdr.push(0);
    ihdr.push(0);
    ihdr.push(0);
    write_png_chunk(&mut out, b"IHDR", &ihdr);
    let idat = zlib_store(&raw);
    write_png_chunk(&mut out, b"IDAT", &idat);
    write_png_chunk(&mut out, b"IEND", &[]);
    Ok(out)
}

fn write_png_chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(kind);
    out.extend_from_slice(data);
    let mut crc_input = Vec::with_capacity(4 + data.len());
    crc_input.extend_from_slice(kind);
    crc_input.extend_from_slice(data);
    out.extend_from_slice(&crc32(&crc_input).to_be_bytes());
}

fn zlib_store(raw: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    out.push(0x78);
    out.push(0x01);
    let mut offset = 0usize;
    loop {
        let end = (offset + 65_535).min(raw.len());
        let chunk = &raw[offset..end];
        let final_block = end == raw.len();
        out.push(if final_block { 1 } else { 0 });
        let len = chunk.len() as u16;
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&(!len).to_le_bytes());
        out.extend_from_slice(chunk);
        if final_block {
            break;
        }
        offset = end;
    }
    out.extend_from_slice(&adler32(raw).to_be_bytes());
    out
}

fn zlib_unstore(data: &[u8]) -> Result<Vec<u8>, String> {
    if data.len() < 2 {
        return Err("truncated zlib header".into());
    }
    let cmf = data[0];
    let flg = data[1];
    if cmf & 0x0F != 8 {
        return Err("zlib compression method is not DEFLATE".into());
    }
    if (u16::from(cmf) * 256 + u16::from(flg)) % 31 != 0 {
        return Err("invalid zlib header check bits".into());
    }
    if flg & 0x20 != 0 {
        return Err("zlib preset dictionary is unsupported".into());
    }
    let mut pos = 2usize;
    let mut out = Vec::new();
    loop {
        let header = *data
            .get(pos)
            .ok_or_else(|| "truncated DEFLATE block header".to_string())?;
        pos += 1;
        let final_block = header & 1 != 0;
        let block_type = (header >> 1) & 0x03;
        if block_type != 0 {
            return Err("compressed PNG images are not supported (only \
                        stored DEFLATE blocks)"
                .into());
        }
        let len_bytes = data.get(pos..pos + 4).ok_or_else(|| {
            "truncated stored DEFLATE block length".to_string()
        })?;
        pos += 4;
        let len = u16::from_le_bytes([len_bytes[0], len_bytes[1]]) as usize;
        let nlen = u16::from_le_bytes([len_bytes[2], len_bytes[3]]) as usize;
        if len != (!nlen & 0xFFFF) {
            return Err("stored DEFLATE block length check failed".into());
        }
        let chunk = data
            .get(pos..pos + len)
            .ok_or_else(|| "truncated stored DEFLATE block".to_string())?;
        out.extend_from_slice(chunk);
        pos += len;
        if final_block {
            break;
        }
    }
    let checksum = data
        .get(pos..pos + 4)
        .ok_or_else(|| "missing zlib Adler-32 checksum".to_string())?;
    let expected = u32::from_be_bytes([
        checksum[0],
        checksum[1],
        checksum[2],
        checksum[3],
    ]);
    if adler32(&out) != expected {
        return Err("zlib Adler-32 checksum mismatch".into());
    }
    Ok(out)
}

fn paeth(a: u8, b: u8, c: u8) -> u8 {
    let a = i32::from(a);
    let b = i32::from(b);
    let c = i32::from(c);
    let p = a + b - c;
    let pa = (p - a).abs();
    let pb = (p - b).abs();
    let pc = (p - c).abs();
    if pa <= pb && pa <= pc {
        a as u8
    } else if pb <= pc {
        b as u8
    } else {
        c as u8
    }
}

fn decode_png(bytes: &[u8]) -> Result<(u32, u32, Vec<u8>), String> {
    if bytes.len() < 8 || bytes[..8] != PNG_SIGNATURE {
        return Err("not a PNG image".into());
    }
    let mut pos = 8usize;
    let mut width = 0u32;
    let mut height = 0u32;
    let mut color_type = 0u8;
    let mut idat = Vec::new();
    let mut seen_ihdr = false;
    let mut seen_iend = false;
    while pos + 12 <= bytes.len() {
        let len = u32::from_be_bytes([
            bytes[pos],
            bytes[pos + 1],
            bytes[pos + 2],
            bytes[pos + 3],
        ]) as usize;
        let kind = [
            bytes[pos + 4],
            bytes[pos + 5],
            bytes[pos + 6],
            bytes[pos + 7],
        ];
        let data_start = pos + 8;
        let data_end = data_start
            .checked_add(len)
            .ok_or_else(|| "PNG chunk length overflow".to_string())?;
        let crc_end = data_end
            .checked_add(4)
            .ok_or_else(|| "PNG chunk length overflow".to_string())?;
        if crc_end > bytes.len() {
            return Err("truncated PNG chunk".into());
        }
        let data = &bytes[data_start..data_end];
        let stored_crc = u32::from_be_bytes([
            bytes[data_end],
            bytes[data_end + 1],
            bytes[data_end + 2],
            bytes[data_end + 3],
        ]);
        let mut crc_input = Vec::with_capacity(4 + data.len());
        crc_input.extend_from_slice(&kind);
        crc_input.extend_from_slice(data);
        if crc32(&crc_input) != stored_crc {
            return Err("PNG chunk CRC mismatch".into());
        }
        match &kind {
            b"IHDR" => {
                if seen_ihdr || data.len() != 13 {
                    return Err("invalid PNG IHDR chunk".into());
                }
                seen_ihdr = true;
                width =
                    u32::from_be_bytes([data[0], data[1], data[2], data[3]]);
                height =
                    u32::from_be_bytes([data[4], data[5], data[6], data[7]]);
                let bit_depth = data[8];
                color_type = data[9];
                let compression = data[10];
                let filter = data[11];
                let interlace = data[12];
                if bit_depth != 8
                    || compression != 0
                    || filter != 0
                    || interlace != 0
                {
                    return Err("only 8-bit non-interlaced DEFLATE PNGs are \
                                supported"
                        .into());
                }
                if !matches!(color_type, 0 | 2 | 4 | 6) {
                    return Err(format!(
                        "unsupported PNG colour type {color_type}"
                    ));
                }
                if width == 0
                    || height == 0
                    || width > MAX_IMAGE_SIDE
                    || height > MAX_IMAGE_SIDE
                {
                    return Err(format!(
                        "unsupported PNG dimensions {width}x{height}"
                    ));
                }
            }
            b"IDAT" => idat.extend_from_slice(data),
            b"IEND" => {
                seen_iend = true;
                break;
            }
            _ => {}
        }
        pos = crc_end;
    }
    if !seen_ihdr || !seen_iend {
        return Err("incomplete PNG (missing IHDR or IEND)".into());
    }
    let raw = zlib_unstore(&idat)?;
    let bpp = match color_type {
        0 => 1usize,
        2 => 3,
        4 => 2,
        _ => 4,
    };
    let row_bytes = (width as usize)
        .checked_mul(bpp)
        .ok_or_else(|| "PNG row size overflow".to_string())?;
    let expected = (height as usize)
        .checked_mul(row_bytes + 1)
        .ok_or_else(|| "PNG image size overflow".to_string())?;
    if raw.len() != expected {
        return Err(format!(
            "PNG pixel stream has {} bytes, expected {expected}",
            raw.len()
        ));
    }
    let mut rgba = Vec::with_capacity(width as usize * height as usize * 4);
    let mut previous = vec![0u8; row_bytes];
    let mut current = vec![0u8; row_bytes];
    for row in 0..height as usize {
        let start = row * (row_bytes + 1);
        let filter = raw[start];
        let scan = &raw[start + 1..start + 1 + row_bytes];
        for i in 0..row_bytes {
            let left = if i >= bpp { current[i - bpp] } else { 0 };
            let up = previous[i];
            let up_left = if i >= bpp { previous[i - bpp] } else { 0 };
            current[i] = match filter {
                0 => scan[i],
                1 => scan[i].wrapping_add(left),
                2 => scan[i].wrapping_add(up),
                3 => scan[i].wrapping_add(
                    ((u16::from(left) + u16::from(up)) / 2) as u8,
                ),
                4 => scan[i].wrapping_add(paeth(left, up, up_left)),
                other => {
                    return Err(format!("invalid PNG filter type {other}"));
                }
            };
        }
        match color_type {
            6 => rgba.extend_from_slice(&current),
            2 => {
                for pixel in current.chunks_exact(3) {
                    rgba.extend_from_slice(&[
                        pixel[0], pixel[1], pixel[2], 255,
                    ]);
                }
            }
            0 => {
                for value in &current {
                    rgba.extend_from_slice(&[*value, *value, *value, 255]);
                }
            }
            _ => {
                for pixel in current.chunks_exact(2) {
                    rgba.extend_from_slice(&[
                        pixel[0], pixel[0], pixel[0], pixel[1],
                    ]);
                }
            }
        }
        std::mem::swap(&mut previous, &mut current);
    }
    Ok((width, height, rgba))
}

#[cfg(test)]
mod tests {
    use super::*;
    use montrs_math::{DVec3, Vec3};

    fn triangle_mesh(material: Option<MaterialId>) -> Mesh {
        let mut mesh = Mesh::triangles(
            "tri",
            vec![
                Vec3::new(0.0, 0.0, 0.0),
                Vec3::new(1.0, 0.0, 0.0),
                Vec3::new(0.0, 1.0, 0.0),
            ],
            vec![0, 1, 2],
            material,
        )
        .unwrap();
        mesh.normals = vec![Vec3::new(0.0, 0.0, 1.0); 3];
        mesh.uvs = vec![
            Vec2::new(0.0, 0.0),
            Vec2::new(1.0, 0.0),
            Vec2::new(0.0, 1.0),
        ];
        mesh
    }

    fn sample_scene() -> Scene {
        let mut scene = Scene::new();
        let texture = scene
            .add_texture(Texture {
                name: "checker".into(),
                width: 2,
                height: 2,
                channels: 4,
                color_space: ColorSpace::Srgb,
                pixels: Pixels::U8(vec![
                    255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255,
                    255, 255,
                ]),
                sampler: Sampler {
                    min_filter: Filter::Nearest,
                    mag_filter: Filter::Nearest,
                    mip_filter: MipFilter::None,
                    wrap_s: Wrap::ClampToEdge,
                    wrap_t: Wrap::Repeat,
                    anisotropy: 1,
                },
            })
            .unwrap();
        let mut material = Material::new("painted");
        material.base_color = Rgb::new(0.25, 0.5, 0.75);
        material.base_metalness = 0.25;
        material.base_roughness = 0.6;
        material.double_sided = true;
        material
            .set_texture(TextureSlot::BaseColor, TextureBinding::new(texture));
        material.set_texture(
            TextureSlot::Normal,
            TextureBinding {
                strength: 0.5,
                ..TextureBinding::new(texture)
            },
        );
        material.emission_color = Rgb::new(0.1, 0.2, 0.3);
        material.emission_strength = 1.0;
        let material = scene.add_material(material).unwrap();

        let mesh = scene.add_mesh(triangle_mesh(Some(material))).unwrap();
        let camera = scene
            .add_camera(
                Camera::perspective("cam", 50.0, 1.5, 0.05, 200.0).unwrap(),
            )
            .unwrap();
        let root = scene.nodes_mut().insert_default("root").unwrap();
        scene.set_mesh(root, Some(mesh)).unwrap();
        scene.set_camera(root, Some(camera)).unwrap();
        let child = scene
            .nodes_mut()
            .insert(
                "child",
                DTransform {
                    translation: DVec3::new(1.0, 2.0, 3.0),
                    rotation: DQuat::from_axis_angle(
                        DVec3::new(0.0, 1.0, 0.0),
                        std::f64::consts::FRAC_PI_4,
                    ),
                    scale: DVec3::new(2.0, 2.0, 2.0),
                },
            )
            .unwrap();
        scene.nodes_mut().set_parent(child, Some(root)).unwrap();
        scene.validate().unwrap();
        scene
    }

    #[test]
    fn glb_roundtrip_preserves_core_data() {
        let scene = sample_scene();
        let glb = to_glb(&scene).unwrap();
        assert_eq!(&glb[..4], b"glTF");
        let back = from_glb(&glb).unwrap();
        back.validate().unwrap();

        assert_eq!(back.mesh_ids().len(), 1);
        assert_eq!(back.materials().len(), 1);
        assert_eq!(back.texture_ids().len(), 1);
        assert_eq!(back.camera_ids().len(), 1);
        assert_eq!(back.nodes().len(), 2);

        let mesh_id = back.mesh_ids()[0];
        let mesh = back.mesh(mesh_id).unwrap();
        assert_eq!(mesh.positions.len(), 3);
        assert_eq!(mesh.indices, vec![0, 1, 2]);
        assert_eq!(mesh.normals.len(), 3);
        assert_eq!(mesh.uvs.len(), 3);
        assert!((mesh.positions[1].x - 1.0).abs() < 1e-6);

        let material_id = back.materials().ids()[0];
        let material = back.materials().material(material_id).unwrap();
        assert_eq!(material.name, "painted");
        assert!((material.base_color.r - 0.25).abs() < 1e-6);
        assert!((material.base_metalness - 0.25).abs() < 1e-6);
        assert!((material.base_roughness - 0.6).abs() < 1e-6);
        assert!(material.double_sided);
        assert!((material.emission_color.g - 0.2).abs() < 1e-6);
        assert!((material.emission_strength - 1.0).abs() < 1e-6);
        assert!(material.texture(TextureSlot::BaseColor).is_some());
        let normal = material.texture(TextureSlot::Normal).unwrap();
        assert!((normal.strength - 0.5).abs() < 1e-6);

        let texture = back.texture(back.texture_ids()[0]).unwrap();
        assert_eq!((texture.width, texture.height), (2, 2));
        assert_eq!(texture.color_space, ColorSpace::Srgb);
        assert_eq!(texture.sampler.min_filter, Filter::Nearest);
        assert_eq!(texture.sampler.wrap_s, Wrap::ClampToEdge);
        assert_eq!(texture.texel(1, 0).unwrap().g, 1.0);

        let camera = back.camera(back.camera_ids()[0]).unwrap();
        match camera.projection {
            Projection::Perspective(p) => {
                assert!((p.fov_y_radians.to_degrees() - 50.0).abs() < 1e-6);
                assert!((p.aspect - 1.5).abs() < 1e-6);
                assert!((p.near - 0.05).abs() < 1e-6);
                assert!((p.far - 200.0).abs() < 1e-6);
            }
            _ => panic!("expected perspective camera"),
        }

        let flat = back.flatten().unwrap();
        assert_eq!(flat.len(), 2);
        assert_eq!(flat[1].depth, 1);
        let child = flat[1].local;
        assert!((child.translation.x - 1.0).abs() < 1e-9);
        assert!((child.scale.x - 2.0).abs() < 1e-9);
        assert!(
            (child.rotation.w - (std::f64::consts::FRAC_PI_8).cos()).abs()
                < 1e-6
        );
    }

    #[test]
    fn json_roundtrip_supports_data_uris() {
        let scene = sample_scene();
        let json = to_gltf_json(&scene).unwrap();
        assert!(json.contains("data:image/png;base64,"));
        let back = from_gltf_json(&json).unwrap();
        back.validate().unwrap();
        assert_eq!(back.mesh_ids().len(), 1);
        assert_eq!(back.texture_ids().len(), 1);
    }

    #[test]
    fn orthographic_camera_and_matrix_nodes_roundtrip() {
        let mut scene = Scene::new();
        let camera = scene
            .add_camera(
                Camera::orthographic("ortho", 4.0, 2.0, 0.5, 50.0).unwrap(),
            )
            .unwrap();
        let root = scene.nodes_mut().insert_default("root").unwrap();
        scene.set_camera(root, Some(camera)).unwrap();
        let matrix = DTransform {
            translation: DVec3::new(4.0, 5.0, 6.0),
            rotation: DQuat::from_axis_angle(
                DVec3::new(0.0, 0.0, 1.0),
                std::f64::consts::FRAC_PI_2,
            ),
            scale: DVec3::new(1.0, 2.0, 3.0),
        }
        .to_matrix4();
        let mut column_major = [0.0f64; 16];
        for (col, vector) in matrix.cols.iter().enumerate() {
            column_major[col * 4] = vector.x;
            column_major[col * 4 + 1] = vector.y;
            column_major[col * 4 + 2] = vector.z;
            column_major[col * 4 + 3] = vector.w;
        }
        let mut doc = GltfDoc {
            asset: GltfAsset {
                version: "2.0".into(),
                generator: None,
            },
            ..GltfDoc::default()
        };
        doc.cameras.push(GltfCamera {
            name: Some("ortho".into()),
            kind: "orthographic".into(),
            perspective: None,
            orthographic: Some(GltfOrthographic {
                xmag: 4.0,
                ymag: 2.0,
                znear: 0.5,
                zfar: 50.0,
            }),
        });
        doc.nodes.push(GltfNode {
            name: Some("m".into()),
            camera: Some(0),
            matrix: Some(column_major),
            ..GltfNode::default()
        });
        let json = serde_json::to_string(&doc).unwrap();
        let back = from_gltf_json(&json).unwrap();
        let cam = back.camera(back.camera_ids()[0]).unwrap();
        match cam.projection {
            Projection::Orthographic(o) => {
                assert!((o.height - 4.0).abs() < 1e-9);
                assert!((o.aspect - 2.0).abs() < 1e-9);
            }
            _ => panic!("expected orthographic camera"),
        }
        let node = back.nodes().iter().next().unwrap().1;
        assert!((node.local.translation.x - 4.0).abs() < 1e-6);
        assert!((node.local.scale.y - 2.0).abs() < 1e-6);
        let rotated = node.local.rotation.rotate(DVec3::new(1.0, 0.0, 0.0));
        assert!((rotated.y - 1.0).abs() < 1e-6);
        assert!((rotated.x).abs() < 1e-6);
    }

    #[test]
    fn skins_roundtrip_with_inverse_binds() {
        let mut scene = Scene::new();
        let joint_node = scene.nodes_mut().insert_default("joint").unwrap();
        let mut skin = Skin::new("rig");
        skin.joints.push(Joint {
            node: joint_node,
            inverse_bind: DMat4::from_translation(DVec3::new(0.0, -1.0, 0.0)),
        });
        skin.skeleton_root = Some(joint_node);
        let skin_id = scene.add_skin(skin).unwrap();
        let mut mesh = triangle_mesh(None);
        mesh.skin = Some(SkinWeights {
            joints: vec![[0, 0, 0, 0]; 3],
            weights: vec![[1.0, 0.0, 0.0, 0.0]; 3],
        });
        let mesh_id = scene.add_mesh(mesh).unwrap();
        scene.set_mesh(joint_node, Some(mesh_id)).unwrap();
        scene.set_skin(joint_node, Some(skin_id)).unwrap();
        scene.validate().unwrap();

        let back = from_glb(&to_glb(&scene).unwrap()).unwrap();
        back.validate().unwrap();
        assert_eq!(back.skin_ids().len(), 1);
        let skin = back.skin(back.skin_ids()[0]).unwrap();
        assert_eq!(skin.joints.len(), 1);
        assert_eq!(
            skin.skeleton_root,
            Some(back.nodes().iter().next().unwrap().0)
        );
        assert!((skin.joints[0].inverse_bind.cols[3].y + 1.0).abs() < 1e-6);
        let mesh = back.mesh(back.mesh_ids()[0]).unwrap();
        assert_eq!(mesh.skin.as_ref().unwrap().vertex_count(), 3);
    }

    #[test]
    fn malformed_inputs_are_rejected() {
        assert!(matches!(from_glb(&[]), Err(GltfError::InvalidGlb(_))));
        assert!(matches!(
            from_glb(b"not a glb file at all"),
            Err(GltfError::InvalidGlb(_))
        ));
        let mut bad = to_glb(&sample_scene()).unwrap();
        bad[4] = 9;
        assert!(matches!(from_glb(&bad), Err(GltfError::Unsupported(_))));
        let mut truncated = to_glb(&sample_scene()).unwrap();
        truncated.truncate(truncated.len() - 4);
        assert!(from_glb(&truncated).is_err());
        assert!(matches!(from_gltf_json("{}"), Err(GltfError::Malformed(_))));
        assert!(matches!(
            from_gltf_json("{not json"),
            Err(GltfError::Json(_))
        ));
        let doc = GltfDoc {
            asset: GltfAsset {
                version: "2.0".into(),
                generator: None,
            },
            buffers: vec![GltfBuffer {
                byte_length: 4,
                uri: Some("http://example.com/buffer.bin".into()),
            }],
            ..GltfDoc::default()
        };
        let json = serde_json::to_string(&doc).unwrap();
        assert!(matches!(
            from_gltf_json(&json),
            Err(GltfError::Unsupported(_))
        ));
    }

    #[test]
    fn mesh_with_multiple_primitives_merges_into_groups() {
        let mut scene = Scene::new();
        let material = scene.add_material(Material::new("m")).unwrap();
        let mut mesh = Mesh::new("two");
        mesh.positions = vec![
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(1.0, 0.0, 0.0),
            Vec3::new(0.0, 1.0, 0.0),
            Vec3::new(2.0, 0.0, 0.0),
            Vec3::new(3.0, 0.0, 0.0),
            Vec3::new(2.0, 1.0, 0.0),
        ];
        mesh.add_group(Topology::Triangles, &[0, 1, 2], None)
            .unwrap();
        mesh.add_group(Topology::Triangles, &[3, 4, 5], Some(material))
            .unwrap();
        let mesh_id = scene.add_mesh(mesh).unwrap();
        let node = scene.nodes_mut().insert_default("n").unwrap();
        scene.set_mesh(node, Some(mesh_id)).unwrap();
        let back = from_glb(&to_glb(&scene).unwrap()).unwrap();
        let mesh = back.mesh(back.mesh_ids()[0]).unwrap();
        assert_eq!(mesh.groups.len(), 2);
        assert_eq!(mesh.vertex_count(), 6);
        assert_eq!(mesh.groups[0].material, None);
        assert!(mesh.groups[1].material.is_some());
        assert_eq!(mesh.indices, vec![0, 1, 2, 3, 4, 5]);
    }
}
