//! `montrs-wasm` — WASM bindings for `montrs-modeling`, `montrs-print`,
//! `montrs-lang`, and `montrs-cad`.

use montrs_lang::EvalResult;
use montrs_modeling::PolyMesh;
use montrs_print::{PrintAnalysis, PrintSettings};
use serde_json::{Value, json};
use wasm_bindgen::{JsError, prelude::*};

fn parse_mesh(mesh_json: &str) -> Result<PolyMesh, String> {
    serde_json::from_str::<PolyMesh>(mesh_json)
        .map_err(|e| format!("invalid mesh JSON: {e}"))
}

fn analysis_to_value(analysis: &PrintAnalysis) -> Value {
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

fn mesh_summary(name: &str, mesh: &PolyMesh) -> Value {
    let (min, max) = match montrs_modeling::mesh_bounds(mesh) {
        Some((a, b)) => (vec![a.x, a.y, a.z], vec![b.x, b.y, b.z]),
        None => (vec![], vec![]),
    };
    json!({
        "name": name,
        "vertex_count": mesh.verts.len(),
        "face_count": mesh.faces.len(),
        "volume": montrs_modeling::mesh_volume(mesh),
        "bounds": { "min": min, "max": max },
    })
}

fn eval_result_to_value(result: &EvalResult) -> Value {
    let parts: Vec<Value> = result
        .parts
        .iter()
        .map(|(name, mesh)| mesh_summary(name, mesh))
        .collect();
    let sections: Vec<Value> = result
        .sections
        .iter()
        .map(|section| {
            let segments: Vec<Value> = section
                .segments
                .iter()
                .map(|seg| {
                    json!([
                        [seg[0].x, seg[0].y, seg[0].z],
                        [seg[1].x, seg[1].y, seg[1].z]
                    ])
                })
                .collect();
            json!({
                "part": section.part,
                "axis": section.axis,
                "value": section.value,
                "segments": segments,
            })
        })
        .collect();
    json!({ "last": result.last, "parts": parts, "sections": sections })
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

/// Pure-Rust pipe-language evaluation returning a JSON observation.
pub fn eval_pipe_json(script: &str) -> Result<String, String> {
    let result = montrs_lang::eval(script).map_err(|e| e.to_string())?;
    serde_json::to_string(&eval_result_to_value(&result))
        .map_err(|e| e.to_string())
}

/// Export a mesh to the requested format.
pub fn export_mesh_bytes(
    mesh: &PolyMesh,
    format: &str,
) -> Result<Vec<u8>, String> {
    match format.to_ascii_lowercase().as_str() {
        "stl" | "stl_binary" => {
            montrs_print::export_stl_binary(mesh).map_err(|e| e.to_string())
        }
        "stl_ascii" => montrs_print::export_stl_ascii(mesh)
            .map(String::into_bytes)
            .map_err(|e| e.to_string()),
        "obj" => montrs_print::export_obj(mesh)
            .map(String::into_bytes)
            .map_err(|e| e.to_string()),
        "glb" => montrs_print::export_glb(mesh).map_err(|e| e.to_string()),
        "3mf" => montrs_print::export_3mf(mesh).map_err(|e| e.to_string()),
        "step" | "stp" => montrs_cad::export_step(mesh)
            .map(String::into_bytes)
            .map_err(|e| e.to_string()),
        other => Err(format!("unsupported export format `{other}`")),
    }
}

/// Export a mesh given as JSON in the requested format.
pub fn export_mesh_json(
    mesh_json: &str,
    format: &str,
) -> Result<Vec<u8>, String> {
    let mesh = parse_mesh(mesh_json)?;
    export_mesh_bytes(&mesh, format)
}

/// Evaluate a pipe script and export a part (defaults to the last part).
pub fn eval_pipe_export_bytes(
    script: &str,
    format: &str,
    part: Option<&str>,
) -> Result<Vec<u8>, String> {
    let result = montrs_lang::eval(script).map_err(|e| e.to_string())?;
    let mesh = match part {
        Some(name) => result
            .part(name)
            .ok_or_else(|| format!("unknown part `{name}`"))?,
        None => result
            .last_mesh()
            .ok_or_else(|| "script produced no parts".to_string())?,
    };
    export_mesh_bytes(mesh, format)
}

/// Pure-Rust DFM check returning a JSON report.
pub fn dfm_json(
    mesh_json: &str,
    settings_json: &str,
) -> Result<String, String> {
    let mesh = parse_mesh(mesh_json)?;
    let settings = serde_json::from_str::<PrintSettings>(settings_json)
        .map_err(|e| format!("invalid settings JSON: {e}"))?;
    let report =
        montrs_print::dfm_check(&mesh, &settings).map_err(|e| e.to_string())?;
    let value = json!({
        "oversized": report.oversized,
        "wall_thickness_ok": report.wall_thickness_ok,
        "needs_support": report.needs_support,
        "overhang_area_mm2": report.overhang_area_mm2,
        "min_feature_mm": report.min_feature_mm,
        "issues": report.issues,
    });
    serde_json::to_string(&value).map_err(|e| e.to_string())
}

/// Import a DXF profile and extrude it to a mesh JSON.
pub fn extrude_dxf_json(dxf: &str, height: f64) -> Result<String, String> {
    let profile =
        montrs_cad::import_dxf_profile(dxf).map_err(|e| e.to_string())?;
    let mesh =
        montrs_cad::extrude(&profile, height).map_err(|e| e.to_string())?;
    serde_json::to_string(&mesh).map_err(|e| e.to_string())
}

/// Export a mesh JSON as a STEP AP214 faceted B-Rep string.
pub fn mesh_to_step_text(mesh_json: &str) -> Result<String, String> {
    let mesh = parse_mesh(mesh_json)?;
    montrs_cad::export_step(&mesh).map_err(|e| e.to_string())
}

/// Stateful, transactional modeling session over accumulated pipe source.
#[wasm_bindgen]
pub struct Session {
    source: String,
    observation: String,
}

impl Session {
    fn eval_pure(&mut self, code: &str) -> Result<String, String> {
        let mut candidate = self.source.clone();
        if !candidate.is_empty() {
            candidate.push('\n');
        }
        candidate.push_str(code);
        let obs = eval_pipe_json(&candidate)?;
        self.source = candidate;
        self.observation = obs.clone();
        Ok(obs)
    }

    fn export_pure(
        &self,
        format: &str,
        part: Option<&str>,
    ) -> Result<Vec<u8>, String> {
        eval_pipe_export_bytes(&self.source, format, part)
    }
}

impl Default for Session {
    fn default() -> Self {
        Self::new()
    }
}

#[wasm_bindgen]
impl Session {
    #[wasm_bindgen(constructor)]
    pub fn new() -> Self {
        Self {
            source: String::new(),
            observation: "{}".to_string(),
        }
    }

    /// Append `code` and re-evaluate; rolls back on error.
    pub fn eval(&mut self, code: &str) -> Result<String, JsError> {
        self.eval_pure(code).map_err(|e| JsError::new(&e))
    }

    /// Last successful observation JSON.
    pub fn observe(&self) -> String {
        self.observation.clone()
    }

    /// Current accumulated source text.
    pub fn source(&self) -> String {
        self.source.clone()
    }

    /// Clear the session state.
    pub fn reset(&mut self) {
        self.source.clear();
        self.observation = "{}".to_string();
    }

    /// Export a part (or the last part) from the session.
    pub fn export_bytes(
        &self,
        format: &str,
        part: Option<String>,
    ) -> Result<Vec<u8>, JsError> {
        self.export_pure(format, part.as_deref())
            .map_err(|e| JsError::new(&e))
    }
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

/// Export a mesh (JSON) as GLB bytes.
#[wasm_bindgen]
pub fn export_glb(mesh_json: &str) -> Result<Vec<u8>, JsError> {
    export_mesh_json(mesh_json, "glb").map_err(|e| JsError::new(&e))
}

/// Export a mesh (JSON) as 3MF bytes.
#[wasm_bindgen]
pub fn export_3mf(mesh_json: &str) -> Result<Vec<u8>, JsError> {
    export_mesh_json(mesh_json, "3mf").map_err(|e| JsError::new(&e))
}

/// Export a mesh (JSON) in any supported format.
#[wasm_bindgen]
pub fn export_mesh(mesh_json: &str, format: &str) -> Result<Vec<u8>, JsError> {
    export_mesh_json(mesh_json, format).map_err(|e| JsError::new(&e))
}

/// Evaluate a pipe script and return a JSON observation.
#[wasm_bindgen]
pub fn eval_pipe(script: &str) -> Result<String, JsError> {
    eval_pipe_json(script).map_err(|e| JsError::new(&e))
}

/// Evaluate a pipe script and export a part in the requested format.
#[wasm_bindgen]
pub fn eval_pipe_export(
    script: &str,
    format: &str,
    part: Option<String>,
) -> Result<Vec<u8>, JsError> {
    eval_pipe_export_bytes(script, format, part.as_deref())
        .map_err(|e| JsError::new(&e))
}

/// Run a DFM check for a mesh (JSON) and settings (JSON).
#[wasm_bindgen]
pub fn dfm(mesh_json: &str, settings_json: &str) -> Result<String, JsError> {
    dfm_json(mesh_json, settings_json).map_err(|e| JsError::new(&e))
}

/// Extrude a DXF profile to a mesh JSON.
#[wasm_bindgen]
pub fn extrude_dxf(dxf: &str, height: f64) -> Result<String, JsError> {
    extrude_dxf_json(dxf, height).map_err(|e| JsError::new(&e))
}

/// Export a mesh JSON as a STEP AP214 faceted B-Rep string.
#[wasm_bindgen]
pub fn mesh_to_step(mesh_json: &str) -> Result<String, JsError> {
    mesh_to_step_text(mesh_json).map_err(|e| JsError::new(&e))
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
        let value: Value = serde_json::from_str(&info).unwrap();
        assert_eq!(value["vertex_count"], 4);
        assert_eq!(value["face_count"], 4);
        assert_eq!(value["closed"], true);
    }

    #[test]
    fn analyze_accepts_settings() {
        let settings =
            serde_json::to_string(&PrintSettings::default()).unwrap();
        let out = analyze_json(&tetrahedron_json(), &settings).unwrap();
        let value: Value = serde_json::from_str(&out).unwrap();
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

    #[test]
    fn eval_pipe_reports_parts_and_sections() {
        let out = eval_pipe_json("p = box(2, 2, 2)\nsection(p, 0.0)").unwrap();
        let value: Value = serde_json::from_str(&out).unwrap();
        assert_eq!(value["last"], "p");
        assert_eq!(value["parts"][0]["vertex_count"], 8);
        assert_eq!(value["parts"][0]["face_count"], 6);
        assert_eq!(value["parts"][0]["volume"], 8.0);
        assert_eq!(value["sections"][0]["part"], "p");
        assert!(
            !value["sections"][0]["segments"]
                .as_array()
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn eval_pipe_export_supports_formats() {
        let script = "p = box(2, 2, 2)";
        let stl = eval_pipe_export_bytes(script, "stl", None).unwrap();
        assert_eq!(&stl[..23], b"montrs-print binary STL");
        let glb = eval_pipe_export_bytes(script, "glb", None).unwrap();
        assert_eq!(&glb[..4], b"glTF");
        let mf = eval_pipe_export_bytes(script, "3mf", None).unwrap();
        assert_eq!(&mf[..4], b"PK\x03\x04");
        let step = eval_pipe_export_bytes(script, "step", None).unwrap();
        assert!(String::from_utf8(step).unwrap().contains("FACETED_BREP"));
        assert!(eval_pipe_export_bytes(script, "bogus", None).is_err());
    }

    #[test]
    fn session_is_transactional() {
        let mut session = Session::new();
        let obs = session.eval_pure("p = box(2, 2, 2)").unwrap();
        assert!(obs.contains("\"last\":\"p\""));
        assert!(session.eval_pure("q = unknown_op()").is_err());
        assert_eq!(session.source(), "p = box(2, 2, 2)");
        assert!(session.observe().contains("\"volume\":8.0"));
        let stl = session.export_pure("stl", Some("p")).unwrap();
        assert_eq!(&stl[..23], b"montrs-print binary STL");
        session.reset();
        assert_eq!(session.source(), "");
    }

    #[test]
    fn dfm_dxf_and_step_bridges() {
        let mesh_json = tetrahedron_json();
        let settings =
            serde_json::to_string(&PrintSettings::default()).unwrap();
        let dfm = dfm_json(&mesh_json, &settings).unwrap();
        let value: Value = serde_json::from_str(&dfm).unwrap();
        assert_eq!(value["needs_support"], false);

        let profile = montrs_cad::Profile2D::rectangle(2.0, 1.0).unwrap();
        let dxf = montrs_cad::export_dxf_profile(&profile);
        let mesh_json = extrude_dxf_json(&dxf, 3.0).unwrap();
        let mesh: PolyMesh = serde_json::from_str(&mesh_json).unwrap();
        assert_eq!(mesh.verts.len(), 8);
        assert!((montrs_modeling::mesh_volume(&mesh) - 6.0).abs() < 1e-6);

        let step = mesh_to_step_text(&mesh_json).unwrap();
        assert!(step.contains("FACETED_BREP"));
    }
}
