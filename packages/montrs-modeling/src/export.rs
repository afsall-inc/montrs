//! Mesh export writers: GLB, OBJ, and STL.

use crate::{ExportSettings, FaceSelector, PolyMesh, Vec3, select_faces};
use serde_json::json;
use std::collections::HashMap;

fn selected_mask(
    mesh: &PolyMesh,
    selector: &Option<FaceSelector>,
) -> Option<Vec<bool>> {
    selector.as_ref().map(|sel| {
        let chosen = select_faces(mesh, sel);
        let mut mask = vec![false; mesh.faces.len()];
        for i in chosen {
            if let Some(slot) = mask.get_mut(i) {
                *slot = true;
            }
        }
        mask
    })
}

fn to_export_space(v: Vec3, settings: &ExportSettings) -> [f64; 3] {
    let s = settings.meters_per_unit;
    if settings.yup {
        [v.x * s, v.z * s, -v.y * s]
    } else {
        [v.x * s, v.y * s, v.z * s]
    }
}

fn normal_to_export_space(n: Vec3, settings: &ExportSettings) -> [f64; 3] {
    if settings.yup {
        [n.x, n.z, -n.y]
    } else {
        [n.x, n.y, n.z]
    }
}

fn triangle_normal(a: Vec3, b: Vec3, c: Vec3) -> Vec3 {
    let n = (b - a).cross(c - a);
    if n.len_sq() > 1e-18 {
        n.normalized()
    } else {
        Vec3::ZERO
    }
}

/// Build a binary GLB (glTF 2.0) file with flat-shaded triangles.
pub fn glb_bytes(mesh: &PolyMesh, settings: &ExportSettings) -> Vec<u8> {
    let mask = selected_mask(mesh, &settings.selector);
    let mut positions: Vec<[f32; 3]> = Vec::new();
    let mut normals: Vec<[f32; 3]> = Vec::new();
    let mut min = [f64::INFINITY; 3];
    let mut max = [f64::NEG_INFINITY; 3];

    for (fi, face) in mesh.faces.iter().enumerate() {
        if let Some(m) = &mask
            && !m[fi]
        {
            continue;
        }
        let verts = &face.verts;
        if verts.len() < 3 {
            continue;
        }
        for i in 1..verts.len() - 1 {
            let a = mesh.verts.get(verts[0]).copied().unwrap_or(Vec3::ZERO);
            let b = mesh.verts.get(verts[i]).copied().unwrap_or(Vec3::ZERO);
            let c = mesh.verts.get(verts[i + 1]).copied().unwrap_or(Vec3::ZERO);
            let normal =
                normal_to_export_space(triangle_normal(a, b, c), settings);
            let n32 = [normal[0] as f32, normal[1] as f32, normal[2] as f32];
            for v in [a, b, c] {
                let p = to_export_space(v, settings);
                for axis in 0..3 {
                    min[axis] = min[axis].min(p[axis]);
                    max[axis] = max[axis].max(p[axis]);
                }
                positions.push([p[0] as f32, p[1] as f32, p[2] as f32]);
                normals.push(n32);
            }
        }
    }

    if positions.is_empty() {
        return Vec::new();
    }

    let count = positions.len();
    let pos_bytes = count * 12;
    let norm_bytes = count * 12;
    let bin_len = pos_bytes + norm_bytes;

    let primitive = json!({
        "attributes": { "POSITION": 0, "NORMAL": 1 },
        "mode": 4,
    });
    let mut root = json!({
        "asset": { "version": "2.0", "generator": "montrs-modeling" },
        "scene": 0,
        "scenes": [{ "nodes": [0] }],
        "nodes": [{ "mesh": 0, "name": "montrs_mesh" }],
        "meshes": [{ "name": "montrs_mesh", "primitives": [primitive] }],
        "buffers": [{ "byteLength": bin_len }],
        "bufferViews": [
            { "buffer": 0, "byteOffset": 0, "byteLength": pos_bytes, "target": 34962 },
            { "buffer": 0, "byteOffset": pos_bytes, "byteLength": norm_bytes, "target": 34962 }
        ],
        "accessors": [
            {
                "bufferView": 0,
                "componentType": 5126,
                "count": count,
                "type": "VEC3",
                "min": min,
                "max": max
            },
            { "bufferView": 1, "componentType": 5126, "count": count, "type": "VEC3" }
        ]
    });

    if let Some(mat) = mesh.materials.first() {
        root["materials"] = json!([{
            "pbrMetallicRoughness": {
                "baseColorFactor": [mat.color[0], mat.color[1], mat.color[2], mat.color[3]],
                "metallicFactor": mat.metallic,
                "roughnessFactor": mat.roughness
            },
            "emissiveFactor": [
                mat.emissive[0] * mat.emissive_strength,
                mat.emissive[1] * mat.emissive_strength,
                mat.emissive[2] * mat.emissive_strength
            ],
            "doubleSided": mat.double_sided
        }]);
        root["meshes"][0]["primitives"][0]["material"] = json!(0);
    }

    if let Some(meta) = &mesh.render_meta
        && !meta.decal_anchors.is_empty()
    {
        let anchors: Vec<serde_json::Value> = meta
            .decal_anchors
            .iter()
            .map(|a| {
                a.to_gltf_json(settings.yup, settings.meters_per_unit, None)
            })
            .collect();
        root["nodes"][0]["extras"] = json!({ "decal_anchors": anchors });
    }

    let json_bytes = serde_json::to_vec(&root).unwrap_or_default();
    let json_pad = (4 - json_bytes.len() % 4) % 4;
    let json_len = json_bytes.len() + json_pad;

    let mut bin: Vec<u8> = Vec::with_capacity(bin_len + 4);
    for p in &positions {
        for c in p {
            bin.extend_from_slice(&c.to_le_bytes());
        }
    }
    for n in &normals {
        for c in n {
            bin.extend_from_slice(&c.to_le_bytes());
        }
    }
    let bin_pad = (4 - bin.len() % 4) % 4;
    let bin_chunk_len = bin.len() + bin_pad;

    let total = 12 + 8 + json_len + 8 + bin_chunk_len;
    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(b"glTF");
    out.extend_from_slice(&2u32.to_le_bytes());
    out.extend_from_slice(&(total as u32).to_le_bytes());
    out.extend_from_slice(&(json_len as u32).to_le_bytes());
    out.extend_from_slice(b"JSON");
    out.extend_from_slice(&json_bytes);
    out.resize(out.len() + json_pad, b' ');
    out.extend_from_slice(&(bin_chunk_len as u32).to_le_bytes());
    out.extend_from_slice(b"BIN\0");
    out.extend_from_slice(&bin);
    out.resize(out.len() + bin_pad, 0);
    out
}

/// Build a Wavefront OBJ document.
pub fn obj_bytes(mesh: &PolyMesh, settings: &ExportSettings) -> Vec<u8> {
    let mask = selected_mask(mesh, &settings.selector);
    let mut out = String::from("o montrs_mesh\n");
    for v in &mesh.verts {
        let p = to_export_space(*v, settings);
        out.push_str(&format!("v {} {} {}\n", p[0], p[1], p[2]));
    }
    for (fi, face) in mesh.faces.iter().enumerate() {
        if let Some(m) = &mask
            && !m[fi]
        {
            continue;
        }
        if face.verts.len() < 3 {
            continue;
        }
        out.push('f');
        for idx in &face.verts {
            out.push_str(&format!(" {}", idx + 1));
        }
        out.push('\n');
    }
    out.into_bytes()
}

fn triangulated_export_triangles(
    mesh: &PolyMesh,
    settings: &ExportSettings,
) -> Vec<(Vec3, Vec3, Vec3)> {
    let mask = selected_mask(mesh, &settings.selector);
    let mut tris = Vec::new();
    for (fi, face) in mesh.faces.iter().enumerate() {
        if let Some(m) = &mask
            && !m[fi]
        {
            continue;
        }
        let verts = &face.verts;
        if verts.len() < 3 {
            continue;
        }
        for i in 1..verts.len() - 1 {
            let a = mesh.verts.get(verts[0]).copied().unwrap_or(Vec3::ZERO);
            let b = mesh.verts.get(verts[i]).copied().unwrap_or(Vec3::ZERO);
            let c = mesh.verts.get(verts[i + 1]).copied().unwrap_or(Vec3::ZERO);
            tris.push((a, b, c));
        }
    }
    tris
}

/// Build a binary STL file.
pub fn stl_binary_bytes(mesh: &PolyMesh, settings: &ExportSettings) -> Vec<u8> {
    let tris = triangulated_export_triangles(mesh, settings);
    if tris.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::with_capacity(84 + tris.len() * 50);
    let mut header = [0u8; 80];
    let label = b"montrs-modeling binary STL";
    header[..label.len()].copy_from_slice(label);
    out.extend_from_slice(&header);
    out.extend_from_slice(&(tris.len() as u32).to_le_bytes());
    for (a, b, c) in tris {
        let n = normal_to_export_space(triangle_normal(a, b, c), settings);
        let pa = to_export_space(a, settings);
        let pb = to_export_space(b, settings);
        let pc = to_export_space(c, settings);
        for val in [
            n[0], n[1], n[2], pa[0], pa[1], pa[2], pb[0], pb[1], pb[2], pc[0],
            pc[1], pc[2],
        ] {
            out.extend_from_slice(&(val as f32).to_le_bytes());
        }
        out.extend_from_slice(&0u16.to_le_bytes());
    }
    out
}

/// Build an ASCII STL document.
pub fn stl_ascii_bytes(mesh: &PolyMesh, settings: &ExportSettings) -> Vec<u8> {
    let tris = triangulated_export_triangles(mesh, settings);
    let mut out = String::from("solid montrs\n");
    for (a, b, c) in tris {
        let n = normal_to_export_space(triangle_normal(a, b, c), settings);
        let pa = to_export_space(a, settings);
        let pb = to_export_space(b, settings);
        let pc = to_export_space(c, settings);
        out.push_str(&format!(
            "  facet normal {} {} {}\n    outer loop\n",
            n[0], n[1], n[2]
        ));
        for p in [pa, pb, pc] {
            out.push_str(&format!("      vertex {} {} {}\n", p[0], p[1], p[2]));
        }
        out.push_str("    endloop\n  endfacet\n");
    }
    out.push_str("endsolid montrs\n");
    out.into_bytes()
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        crc ^= b as u32;
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

fn zip_store(entries: &[(&str, Vec<u8>)]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut central = Vec::new();
    for (name, data) in entries {
        let name_bytes = name.as_bytes();
        let crc = crc32(data);
        let offset = out.len() as u32;
        out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(name_bytes);
        out.extend_from_slice(data);

        central.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&crc.to_le_bytes());
        central.extend_from_slice(&(data.len() as u32).to_le_bytes());
        central.extend_from_slice(&(data.len() as u32).to_le_bytes());
        central.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u32.to_le_bytes());
        central.extend_from_slice(&offset.to_le_bytes());
        central.extend_from_slice(name_bytes);
    }
    let central_offset = out.len() as u32;
    let central_size = central.len() as u32;
    out.extend_from_slice(&central);
    out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&central_size.to_le_bytes());
    out.extend_from_slice(&central_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

/// Build a 3MF package (OPC ZIP with stored entries) for the mesh.
pub fn three_mf_bytes(mesh: &PolyMesh, settings: &ExportSettings) -> Vec<u8> {
    let mask = selected_mask(mesh, &settings.selector);
    let mut tri_src: Vec<[usize; 3]> = Vec::new();
    for (fi, face) in mesh.faces.iter().enumerate() {
        if let Some(m) = &mask
            && !m[fi]
        {
            continue;
        }
        let verts = &face.verts;
        if verts.len() < 3 {
            continue;
        }
        for i in 1..verts.len() - 1 {
            tri_src.push([verts[0], verts[i], verts[i + 1]]);
        }
    }

    let mut remap: HashMap<usize, usize> = HashMap::new();
    let mut verts_out: Vec<[f64; 3]> = Vec::new();
    let mut tris_out: Vec<[usize; 3]> = Vec::new();
    for tri in &tri_src {
        let mut mapped = [0usize; 3];
        for k in 0..3 {
            let vi = tri[k];
            if let Some(&mi) = remap.get(&vi) {
                mapped[k] = mi;
            } else {
                let idx = verts_out.len();
                let v = mesh.verts.get(vi).copied().unwrap_or(Vec3::ZERO);
                verts_out.push([v.x, v.y, v.z]);
                remap.insert(vi, idx);
                mapped[k] = idx;
            }
        }
        if mapped[0] != mapped[1]
            && mapped[1] != mapped[2]
            && mapped[0] != mapped[2]
        {
            tris_out.push(mapped);
        }
    }

    let mut model = String::new();
    model.push_str(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <model unit=\"millimeter\" xml:lang=\"en-US\" xmlns=\"http://schemas.microsoft.com/3dmanufacturing/core/2015/02\">\n\
         <resources>\n<object id=\"1\" type=\"model\">\n<mesh>\n<vertices>\n",
    );
    for v in &verts_out {
        model.push_str(&format!(
            "<vertex x=\"{}\" y=\"{}\" z=\"{}\"/>\n",
            v[0], v[1], v[2]
        ));
    }
    model.push_str("</vertices>\n<triangles>\n");
    for t in &tris_out {
        model.push_str(&format!(
            "<triangle v1=\"{}\" v2=\"{}\" v3=\"{}\"/>\n",
            t[0], t[1], t[2]
        ));
    }
    model.push_str(
        "</triangles>\n</mesh>\n</object>\n</resources>\n<build><item \
         objectid=\"1\"/></build>\n</model>\n",
    );

    let content_types = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\">\n\
<Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/>\n\
<Default Extension=\"model\" ContentType=\"application/vnd.ms-package.3dmanufacturing-3dmodel+xml\"/>\n\
</Types>\n";
    let rels = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\n\
<Relationship Target=\"/3D/3dmodel.model\" Id=\"rel0\" Type=\"http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel\"/>\n\
</Relationships>\n";

    zip_store(&[
        ("[Content_Types].xml", content_types.as_bytes().to_vec()),
        ("_rels/.rels", rels.as_bytes().to_vec()),
        ("3D/3dmodel.model", model.into_bytes()),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ExportSettings, primitives::box_mesh};

    fn settings() -> ExportSettings {
        ExportSettings {
            yup: false,
            meters_per_unit: 1.0,
            selector: None,
            embed_textures: false,
            quantize_position: 0,
        }
    }

    #[test]
    fn glb_header_and_json_are_valid() {
        let mesh = box_mesh(2.0, 2.0, 2.0);
        let bytes = glb_bytes(&mesh, &settings());
        assert_eq!(&bytes[..4], b"glTF");
        assert_eq!(u32::from_le_bytes(bytes[4..8].try_into().unwrap()), 2);
        let total =
            u32::from_le_bytes(bytes[8..12].try_into().unwrap()) as usize;
        assert_eq!(total, bytes.len());
        let json_len =
            u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
        assert_eq!(&bytes[16..20], b"JSON");
        let json_bytes = &bytes[20..20 + json_len];
        let value: serde_json::Value =
            serde_json::from_slice(json_bytes).unwrap();
        assert_eq!(value["asset"]["version"], "2.0");
        assert_eq!(value["meshes"][0]["primitives"][0]["mode"], 4);
        let pos_count = value["accessors"][0]["count"].as_u64().unwrap();
        assert!(pos_count > 0);
        assert_eq!(value["accessors"][0]["type"], "VEC3");
    }

    #[test]
    fn glb_yup_conversion_swaps_axes() {
        let mesh = box_mesh(2.0, 4.0, 6.0);
        let mut s = settings();
        s.yup = true;
        let bytes = glb_bytes(&mesh, &s);
        let json_len =
            u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
        let value: serde_json::Value =
            serde_json::from_slice(&bytes[20..20 + json_len]).unwrap();
        let min = value["accessors"][0]["min"].as_array().unwrap();
        let max = value["accessors"][0]["max"].as_array().unwrap();
        assert!((max[1].as_f64().unwrap() - 3.0).abs() < 1e-6);
        assert!((max[2].as_f64().unwrap() - 2.0).abs() < 1e-6);
        assert!((min[1].as_f64().unwrap() + 3.0).abs() < 1e-6);
    }

    #[test]
    fn glb_material_and_selector() {
        let mut mesh = box_mesh(2.0, 2.0, 2.0);
        mesh.materials.push(crate::Material::default());
        let mut s = settings();
        s.selector = Some(crate::FaceSelector::Top);
        let bytes = glb_bytes(&mesh, &s);
        let json_len =
            u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
        let value: serde_json::Value =
            serde_json::from_slice(&bytes[20..20 + json_len]).unwrap();
        assert_eq!(value["materials"][0]["doubleSided"], false);
        assert_eq!(value["accessors"][0]["count"], 6);
    }

    #[test]
    fn three_mf_zip_contains_model() {
        let mesh = box_mesh(1.0, 1.0, 1.0);
        let bytes = three_mf_bytes(&mesh, &settings());
        assert_eq!(&bytes[..4], b"PK\x03\x04");
        let text = String::from_utf8_lossy(&bytes);
        assert!(text.contains("[Content_Types].xml"));
        assert!(text.contains("3D/3dmodel.model"));
        assert_eq!(text.matches("<triangle ").count(), 12);
        assert_eq!(text.matches("<vertex ").count(), 8);
    }

    #[test]
    fn obj_and_stl_outputs() {
        let mesh = box_mesh(1.0, 1.0, 1.0);
        let obj = String::from_utf8(obj_bytes(&mesh, &settings())).unwrap();
        assert!(obj.contains("v "));
        assert!(obj.contains("f "));
        let stl = stl_binary_bytes(&mesh, &settings());
        assert_eq!(&stl[..26], b"montrs-modeling binary STL");
        let count =
            u32::from_le_bytes(stl[80..84].try_into().unwrap()) as usize;
        assert_eq!(count, 12);
        assert_eq!(stl.len(), 84 + count * 50);
        let ascii =
            String::from_utf8(stl_ascii_bytes(&mesh, &settings())).unwrap();
        assert!(ascii.starts_with("solid montrs\n"));
    }
}
