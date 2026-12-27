//! `montrs-wasm` — WASM bindings for `montrs-modeling` and `montrs-print`.

use montrs_modeling::PolyMesh;
use montrs_print::{PrintAnalysis, PrintSettings};
use serde_json::json;
use wasm_bindgen::{JsError, prelude::*};

fn parse_mesh(mesh_json: &str) -> Result<PolyMesh, String> {
    serde_json::from_str::<PolyMesh>(mesh_json)
        .map_err(|e| format!("invalid mesh JSON: {e}"))
}

fn analysis_to_value(analysis: &PrintAnalysis) -> serde_json::Value {
    json!({
        "vertex_count": analysis.vertex_count,
        "face_count": analysis.face_count,
        "triangle_count": analysis.triangle_count,
        "bounds": {
            "min": [analysis.bounds.min.x, analysis.bounds.min.y, analysis.bounds.min.z],
            "max": [analysis.bounds.max.x, analysis.bounds.max.y, analysis.bounds.max.z],
        },
        "surface_area_mm2": analysis.surface_area_mm2,
        "volume_mm3": analysis.volume_mm3,
        "closed": analysis.closed,
        "overhang_area_mm2": analysis.overhang_area_mm2,
        "overhang_ratio": analysis.overhang_ratio,
        "oversized": analysis.oversized,
    })
}

/// Pure-Rust mesh summary as JSON.
pub fn mesh_info_json(mesh_json: &str) -> Result<String, String> {
    let mesh = parse_mesh(mesh_json)?;
    let analysis = montrs_print::analyze(&mesh, &PrintSettings::default())
        .map_err(|e| e.to_string())?;
    let value = analysis_to_value(&analysis);
    serde_json::to_string(&value).map_err(|e| e.to_string())
}

/// Pure-Rust analysis using explicit print settings JSON.
pub fn analyze_json(
    mesh_json: &str,
    settings_json: &str,
) -> Result<String, String> {
    let mesh = parse_mesh(mesh_json)?;
    let settings = serde_json::from_str::<PrintSettings>(settings_json)
        .map_err(|e| format!("invalid settings JSON: {e}"))?;
    let analysis =
        montrs_print::analyze(&mesh, &settings).map_err(|e| e.to_string())?;
    let value = analysis_to_value(&analysis);
    serde_json::to_string(&value).map_err(|e| e.to_string())
}

/// Pure-Rust binary STL export.
pub fn stl_binary(mesh_json: &str) -> Result<Vec<u8>, String> {
    let mesh = parse_mesh(mesh_json)?;
    montrs_print::export_stl_binary(&mesh).map_err(|e| e.to_string())
}

/// Pure-Rust OBJ export.
pub fn obj_text(mesh_json: &str) -> Result<String, String> {
    let mesh = parse_mesh(mesh_json)?;
    montrs_print::export_obj(&mesh).map_err(|e| e.to_string())
}

/// Crate version.
#[wasm_bindgen]
pub fn version() -> String {
    env!("CARGO_PKG_VERSION").to_string()
}

/// Summarize a mesh given as JSON (returns analysis JSON).
#[wasm_bindgen]
pub fn mesh_info(mesh_json: &str) -> Result<String, JsError> {
    mesh_info_json(mesh_json).map_err(|e| JsError::new(&e))
}

/// Analyze a mesh (JSON) against print settings (JSON).
#[wasm_bindgen]
pub fn analyze(
    mesh_json: &str,
    settings_json: &str,
) -> Result<String, JsError> {
    analyze_json(mesh_json, settings_json).map_err(|e| JsError::new(&e))
}

/// Export a mesh (JSON) as binary STL bytes.
#[wasm_bindgen]
pub fn export_stl(mesh_json: &str) -> Result<Vec<u8>, JsError> {
    stl_binary(mesh_json).map_err(|e| JsError::new(&e))
}

/// Export a mesh (JSON) as Wavefront OBJ text.
#[wasm_bindgen]
pub fn export_obj(mesh_json: &str) -> Result<String, JsError> {
    obj_text(mesh_json).map_err(|e| JsError::new(&e))
}

/// Export a mesh (JSON) as GLB (not yet implemented).
#[wasm_bindgen]
pub fn export_glb(_mesh_json: &str) -> Result<Vec<u8>, JsError> {
    Err(JsError::new("export_glb is not yet implemented"))
}

/// Export a mesh (JSON) as 3MF (not yet implemented).
#[wasm_bindgen]
pub fn export_3mf(_mesh_json: &str) -> Result<Vec<u8>, JsError> {
    Err(JsError::new("export_3mf is not yet implemented"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use montrs_modeling::{Face, Vec3};

    fn tetrahedron_json() -> String {
        let mesh = PolyMesh::new(
            vec![
                Vec3::new(0.0, 0.0, 0.0),
                Vec3::new(1.0, 0.0, 0.0),
                Vec3::new(0.0, 1.0, 0.0),
                Vec3::new(0.0, 0.0, 1.0),
            ],
            vec![
                Face::new(vec![0, 2, 1]),
                Face::new(vec![0, 1, 3]),
                Face::new(vec![1, 2, 3]),
                Face::new(vec![2, 0, 3]),
            ],
        );
        serde_json::to_string(&mesh).unwrap()
    }

    #[test]
    fn mesh_info_reports_counts() {
        let info = mesh_info_json(&tetrahedron_json()).unwrap();
        let value: serde_json::Value = serde_json::from_str(&info).unwrap();
        assert_eq!(value["vertex_count"], 4);
        assert_eq!(value["face_count"], 4);
        assert_eq!(value["closed"], true);
    }

    #[test]
    fn analyze_accepts_settings() {
        let settings =
            serde_json::to_string(&PrintSettings::default()).unwrap();
        let out = analyze_json(&tetrahedron_json(), &settings).unwrap();
        let value: serde_json::Value = serde_json::from_str(&out).unwrap();
        assert_eq!(value["triangle_count"], 4);
    }

    #[test]
    fn exports_reuse_print_helpers() {
        let mesh = tetrahedron_json();
        let stl = stl_binary(&mesh).unwrap();
        assert_eq!(&stl[..23], b"montrs-print binary STL");
        let obj = obj_text(&mesh).unwrap();
        assert!(obj.contains("v 1 0 0\n"));
    }

    #[test]
    fn version_is_non_empty() {
        assert!(!version().is_empty());
    }
}
