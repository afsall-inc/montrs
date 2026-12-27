//! `montrs-print` — Cleanroom 3D-print preparation and mesh export (`montrs-modeling` consumer).

use montrs_modeling::{PolyMesh, Vec3};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Print preparation settings (all lengths in millimetres, angles in degrees).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PrintSettings {
    pub layer_height_mm: f64,
    pub nozzle_diameter_mm: f64,
    pub wall_thickness_mm: f64,
    pub overhang_angle_deg: f64,
    pub build_volume_mm: [f64; 3],
}

impl Default for PrintSettings {
    fn default() -> Self {
        Self {
            layer_height_mm: 0.2,
            nozzle_diameter_mm: 0.4,
            wall_thickness_mm: 0.8,
            overhang_angle_deg: 45.0,
            build_volume_mm: [220.0, 220.0, 250.0],
        }
    }
}

/// Axis-aligned bounding box.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Bounds {
    pub min: Vec3,
    pub max: Vec3,
}

impl Bounds {
    pub fn size(&self) -> Vec3 {
        self.max - self.min
    }

    pub fn center(&self) -> Vec3 {
        (self.min + self.max) * 0.5
    }
}

/// Errors produced by print preparation and export.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PrintError {
    #[error("mesh has no vertices or faces")]
    EmptyMesh,
    #[error("export format is not implemented yet: {0}")]
    Unsupported(&'static str),
    #[error("invalid print settings: {0}")]
    InvalidSettings(&'static str),
}

/// Result of a print-preparation analysis pass.
#[derive(Debug, Clone, PartialEq)]
pub struct PrintAnalysis {
    pub vertex_count: usize,
    pub face_count: usize,
    pub triangle_count: usize,
    pub bounds: Bounds,
    pub surface_area_mm2: f64,
    pub volume_mm3: f64,
    pub closed: bool,
    pub overhang_area_mm2: f64,
    pub overhang_ratio: f64,
    pub oversized: bool,
}

/// Fan-triangulate every polygonal face of `mesh`.
pub fn triangulate_mesh(mesh: &PolyMesh) -> Vec<[usize; 3]> {
    let mut tris = Vec::new();
    for face in &mesh.faces {
        let v = &face.verts;
        if v.len() < 3 {
            continue;
        }
        for i in 1..v.len() - 1 {
            tris.push([v[0], v[i], v[i + 1]]);
        }
    }
    tris
}

fn triangle_normal(a: Vec3, b: Vec3, c: Vec3) -> Vec3 {
    (b - a).cross(c - a)
}

fn edge_key(a: usize, b: usize) -> (usize, usize) {
    if a <= b { (a, b) } else { (b, a) }
}

fn validate_settings(settings: &PrintSettings) -> Result<(), PrintError> {
    if !settings.layer_height_mm.is_finite() || settings.layer_height_mm <= 0.0
    {
        return Err(PrintError::InvalidSettings(
            "layer_height_mm must be positive",
        ));
    }
    if !settings.nozzle_diameter_mm.is_finite()
        || settings.nozzle_diameter_mm <= 0.0
    {
        return Err(PrintError::InvalidSettings(
            "nozzle_diameter_mm must be positive",
        ));
    }
    if !settings.wall_thickness_mm.is_finite()
        || settings.wall_thickness_mm <= 0.0
    {
        return Err(PrintError::InvalidSettings(
            "wall_thickness_mm must be positive",
        ));
    }
    if !settings.overhang_angle_deg.is_finite()
        || settings.overhang_angle_deg <= 0.0
        || settings.overhang_angle_deg >= 90.0
    {
        return Err(PrintError::InvalidSettings(
            "overhang_angle_deg must be in (0, 90)",
        ));
    }
    if settings
        .build_volume_mm
        .iter()
        .any(|d| !d.is_finite() || *d <= 0.0)
    {
        return Err(PrintError::InvalidSettings(
            "build_volume_mm must have positive extents",
        ));
    }
    Ok(())
}

/// Analyse a mesh for printability and build-plate fit.
pub fn analyze(
    mesh: &PolyMesh,
    settings: &PrintSettings,
) -> Result<PrintAnalysis, PrintError> {
    validate_settings(settings)?;
    if mesh.verts.is_empty() || mesh.faces.is_empty() {
        return Err(PrintError::EmptyMesh);
    }

    let tris = triangulate_mesh(mesh);
    let mut min = mesh.verts[0];
    let mut max = mesh.verts[0];
    for v in &mesh.verts {
        if v.x < min.x {
            min.x = v.x;
        }
        if v.y < min.y {
            min.y = v.y;
        }
        if v.z < min.z {
            min.z = v.z;
        }
        if v.x > max.x {
            max.x = v.x;
        }
        if v.y > max.y {
            max.y = v.y;
        }
        if v.z > max.z {
            max.z = v.z;
        }
    }

    let overhang_cos = -settings.overhang_angle_deg.to_radians().cos();
    let mut surface_area = 0.0;
    let mut overhang_area = 0.0;
    let mut volume = 0.0;
    let mut edges: HashMap<(usize, usize), usize> = HashMap::new();

    for tri in &tris {
        let [a, b, c] = *tri;
        let va = mesh.verts.get(a).copied().unwrap_or(Vec3::ZERO);
        let vb = mesh.verts.get(b).copied().unwrap_or(Vec3::ZERO);
        let vc = mesh.verts.get(c).copied().unwrap_or(Vec3::ZERO);
        let n = triangle_normal(va, vb, vc);
        let area = n.len() * 0.5;
        surface_area += area;
        volume += va.dot(vb.cross(vc)) / 6.0;

        if n.len_sq() > 1e-18 {
            let unit = n.normalized();
            let centroid_z = (va.z + vb.z + vc.z) / 3.0;
            let on_plate = (centroid_z - min.z).abs() <= 1e-6;
            if unit.z < overhang_cos && !on_plate {
                overhang_area += area;
            }
        }

        *edges.entry(edge_key(a, b)).or_insert(0) += 1;
        *edges.entry(edge_key(b, c)).or_insert(0) += 1;
        *edges.entry(edge_key(c, a)).or_insert(0) += 1;
    }

    let closed = !edges.is_empty() && edges.values().all(|&count| count == 2);
    let overhang_ratio = if surface_area > 0.0 {
        overhang_area / surface_area
    } else {
        0.0
    };

    let bounds = Bounds { min, max };
    let size = bounds.size();
    let oversized = size.x > settings.build_volume_mm[0]
        || size.y > settings.build_volume_mm[1]
        || size.z > settings.build_volume_mm[2];

    Ok(PrintAnalysis {
        vertex_count: mesh.verts.len(),
        face_count: mesh.faces.len(),
        triangle_count: tris.len(),
        bounds,
        surface_area_mm2: surface_area,
        volume_mm3: volume,
        closed,
        overhang_area_mm2: overhang_area,
        overhang_ratio,
        oversized,
    })
}

/// Export a mesh as a binary STL byte buffer (1 unit = 1 millimetre).
pub fn export_stl_binary(mesh: &PolyMesh) -> Result<Vec<u8>, PrintError> {
    let tris = triangulate_mesh(mesh);
    if tris.is_empty() {
        return Err(PrintError::EmptyMesh);
    }
    let mut out = Vec::with_capacity(84 + tris.len() * 50);
    let mut header = [0u8; 80];
    let label = b"montrs-print binary STL";
    header[..label.len()].copy_from_slice(label);
    out.extend_from_slice(&header);
    out.extend_from_slice(&(tris.len() as u32).to_le_bytes());

    for tri in &tris {
        let [a, b, c] = *tri;
        let va = mesh.verts.get(a).copied().unwrap_or(Vec3::ZERO);
        let vb = mesh.verts.get(b).copied().unwrap_or(Vec3::ZERO);
        let vc = mesh.verts.get(c).copied().unwrap_or(Vec3::ZERO);
        let n = triangle_normal(va, vb, vc);
        let n = if n.len_sq() > 1e-18 {
            n.normalized()
        } else {
            Vec3::ZERO
        };
        for val in [
            n.x, n.y, n.z, va.x, va.y, va.z, vb.x, vb.y, vb.z, vc.x, vc.y, vc.z,
        ] {
            out.extend_from_slice(&(val as f32).to_le_bytes());
        }
        out.extend_from_slice(&0u16.to_le_bytes());
    }
    Ok(out)
}

/// Export a mesh as an ASCII STL document.
pub fn export_stl_ascii(mesh: &PolyMesh) -> Result<String, PrintError> {
    let tris = triangulate_mesh(mesh);
    if tris.is_empty() {
        return Err(PrintError::EmptyMesh);
    }
    let mut out = String::from("solid montrs\n");
    for tri in &tris {
        let [a, b, c] = *tri;
        let va = mesh.verts.get(a).copied().unwrap_or(Vec3::ZERO);
        let vb = mesh.verts.get(b).copied().unwrap_or(Vec3::ZERO);
        let vc = mesh.verts.get(c).copied().unwrap_or(Vec3::ZERO);
        let n = triangle_normal(va, vb, vc);
        let n = if n.len_sq() > 1e-18 {
            n.normalized()
        } else {
            Vec3::ZERO
        };
        out.push_str(&format!("  facet normal {} {} {}\n", n.x, n.y, n.z));
        out.push_str("    outer loop\n");
        for v in [va, vb, vc] {
            out.push_str(&format!("      vertex {} {} {}\n", v.x, v.y, v.z));
        }
        out.push_str("    endloop\n");
        out.push_str("  endfacet\n");
    }
    out.push_str("endsolid montrs\n");
    Ok(out)
}

/// Export a mesh as a Wavefront OBJ document.
pub fn export_obj(mesh: &PolyMesh) -> Result<String, PrintError> {
    if mesh.verts.is_empty() || mesh.faces.is_empty() {
        return Err(PrintError::EmptyMesh);
    }
    let mut out = String::from("o montrs_mesh\n");
    for v in &mesh.verts {
        out.push_str(&format!("v {} {} {}\n", v.x, v.y, v.z));
    }
    for face in &mesh.faces {
        if face.verts.len() < 3 {
            continue;
        }
        out.push('f');
        for idx in &face.verts {
            out.push_str(&format!(" {}", idx + 1));
        }
        out.push('\n');
    }
    Ok(out)
}

/// Export a mesh as GLB bytes using the modeling export writer.
pub fn export_glb(mesh: &PolyMesh) -> Result<Vec<u8>, PrintError> {
    if mesh.verts.is_empty() || mesh.faces.is_empty() {
        return Err(PrintError::EmptyMesh);
    }
    let bytes = montrs_modeling::write_glb_bytes(
        mesh,
        &montrs_modeling::ExportSettings::default(),
    );
    if bytes.is_empty() {
        Err(PrintError::EmptyMesh)
    } else {
        Ok(bytes)
    }
}

/// Export a mesh as 3MF bytes using the modeling export writer.
pub fn export_3mf(mesh: &PolyMesh) -> Result<Vec<u8>, PrintError> {
    if mesh.verts.is_empty() || mesh.faces.is_empty() {
        return Err(PrintError::EmptyMesh);
    }
    let bytes = montrs_modeling::write_3mf_bytes(
        mesh,
        &montrs_modeling::ExportSettings::default(),
    );
    if bytes.is_empty() {
        Err(PrintError::EmptyMesh)
    } else {
        Ok(bytes)
    }
}

/// Design-for-manufacturing report for 3D printing.
#[derive(Debug, Clone, PartialEq)]
pub struct DfmReport {
    pub oversized: bool,
    pub wall_thickness_ok: bool,
    pub needs_support: bool,
    pub overhang_area_mm2: f64,
    pub min_feature_mm: f64,
    pub issues: Vec<String>,
}

/// Run a design-for-manufacturing check against print settings.
pub fn dfm_check(
    mesh: &PolyMesh,
    settings: &PrintSettings,
) -> Result<DfmReport, PrintError> {
    let analysis = analyze(mesh, settings)?;
    let size = analysis.bounds.size();
    let min_feature = size.x.min(size.y).min(size.z).abs();
    let wall_thickness_ok = min_feature >= settings.wall_thickness_mm - 1e-9;
    let needs_support = analysis.overhang_area_mm2 > 1e-9;

    let mut issues = Vec::new();
    if analysis.oversized {
        issues.push(format!(
            "model exceeds build volume ({:.2} x {:.2} x {:.2} mm)",
            size.x, size.y, size.z
        ));
    }
    if !wall_thickness_ok {
        issues.push(format!(
            "minimum feature {:.2} mm is below wall thickness {:.2} mm",
            min_feature, settings.wall_thickness_mm
        ));
    }
    if needs_support {
        issues.push(format!(
            "overhang area {:.2} mm^2 requires support",
            analysis.overhang_area_mm2
        ));
    }
    if !analysis.closed {
        issues.push("mesh is not watertight".to_string());
    }

    Ok(DfmReport {
        oversized: analysis.oversized,
        wall_thickness_ok,
        needs_support,
        overhang_area_mm2: analysis.overhang_area_mm2,
        min_feature_mm: min_feature,
        issues,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use montrs_modeling::Face;

    fn tetrahedron() -> PolyMesh {
        let verts = vec![
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(1.0, 0.0, 0.0),
            Vec3::new(0.0, 1.0, 0.0),
            Vec3::new(0.0, 0.0, 1.0),
        ];
        let faces = vec![
            Face::new(vec![0, 2, 1]),
            Face::new(vec![0, 1, 3]),
            Face::new(vec![1, 2, 3]),
            Face::new(vec![2, 0, 3]),
        ];
        PolyMesh::new(verts, faces)
    }

    #[test]
    fn analyze_tetrahedron() {
        let mesh = tetrahedron();
        let analysis = analyze(&mesh, &PrintSettings::default()).unwrap();
        assert_eq!(analysis.vertex_count, 4);
        assert_eq!(analysis.face_count, 4);
        assert_eq!(analysis.triangle_count, 4);
        assert!(analysis.closed);
        assert!((analysis.volume_mm3 - 1.0 / 6.0).abs() < 1e-9);
        assert!(analysis.surface_area_mm2 > 0.0);
    }

    #[test]
    fn empty_mesh_is_rejected() {
        assert_eq!(
            analyze(&PolyMesh::default(), &PrintSettings::default()),
            Err(PrintError::EmptyMesh)
        );
    }

    #[test]
    fn stl_binary_layout() {
        let bytes = export_stl_binary(&tetrahedron()).unwrap();
        assert_eq!(&bytes[..23], b"montrs-print binary STL");
        let count = u32::from_le_bytes(bytes[80..84].try_into().unwrap());
        assert_eq!(count, 4);
        assert_eq!(bytes.len(), 84 + count as usize * 50);
    }

    #[test]
    fn stl_ascii_and_obj_contain_geometry() {
        let mesh = tetrahedron();
        let ascii = export_stl_ascii(&mesh).unwrap();
        assert!(ascii.starts_with("solid montrs\n"));
        assert!(ascii.ends_with("endsolid montrs\n"));
        let obj = export_obj(&mesh).unwrap();
        assert!(obj.contains("v 1 0 0\n"));
        assert!(obj.contains("f "));
    }

    #[test]
    fn glb_and_3mf_exports_work() {
        let mesh = tetrahedron();
        let glb = export_glb(&mesh).unwrap();
        assert_eq!(&glb[..4], b"glTF");
        let mf = export_3mf(&mesh).unwrap();
        assert_eq!(&mf[..4], b"PK\x03\x04");
        assert!(export_glb(&PolyMesh::default()).is_err());
        assert!(export_3mf(&PolyMesh::default()).is_err());
    }

    #[test]
    fn dfm_reports_clean_box() {
        let mesh = montrs_modeling::primitives::box_mesh(2.0, 2.0, 2.0);
        let report = dfm_check(&mesh, &PrintSettings::default()).unwrap();
        assert!(!report.oversized);
        assert!(report.wall_thickness_ok);
        assert!(!report.needs_support);
        assert!(report.issues.is_empty());
    }

    #[test]
    fn dfm_flags_oversized_and_thin() {
        let mesh = montrs_modeling::primitives::box_mesh(0.4, 300.0, 300.0);
        let report = dfm_check(&mesh, &PrintSettings::default()).unwrap();
        assert!(report.oversized);
        assert!(!report.wall_thickness_ok);
        assert!(report.issues.len() >= 2);
    }
}
