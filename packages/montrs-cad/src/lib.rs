//! `montrs-cad` — 2D profiles, extrusion, and CAD export helpers.

use montrs_modeling::{Face, PolyMesh, Vec3};
use std::collections::HashMap;

/// Errors produced by CAD profile and export operations.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CadError {
    #[error("profile error: {0}")]
    Profile(String),
    #[error("invalid height: {0}")]
    Height(String),
    #[error("export format is not implemented yet: {0}")]
    Unsupported(&'static str),
}

/// A closed 2D polygon profile in the XY plane.
#[derive(Debug, Clone, PartialEq)]
pub struct Profile2D {
    pub points: Vec<[f64; 2]>,
}

impl Profile2D {
    /// Create a validated profile, normalizing winding to counter-clockwise.
    pub fn new(points: Vec<[f64; 2]>) -> Result<Self, CadError> {
        if points.len() < 3 {
            return Err(CadError::Profile(
                "a profile needs at least 3 points".to_string(),
            ));
        }
        if !points.iter().all(|p| p[0].is_finite() && p[1].is_finite()) {
            return Err(CadError::Profile(
                "profile coordinates must be finite".to_string(),
            ));
        }
        let mut profile = Self { points };
        if profile.signed_area() < 0.0 {
            profile.points.reverse();
        }
        if profile.signed_area().abs() <= 1e-12 {
            return Err(CadError::Profile(
                "profile must have non-zero area".to_string(),
            ));
        }
        Ok(profile)
    }

    /// Rectangle profile with its corner at the origin.
    pub fn rectangle(width: f64, height: f64) -> Result<Self, CadError> {
        if !width.is_finite()
            || !height.is_finite()
            || width <= 0.0
            || height <= 0.0
        {
            return Err(CadError::Profile(
                "rectangle dimensions must be positive".to_string(),
            ));
        }
        Self::new(vec![
            [0.0, 0.0],
            [width, 0.0],
            [width, height],
            [0.0, height],
        ])
    }

    /// Regular polygon approximating a circle.
    pub fn circle(radius: f64, segments: usize) -> Result<Self, CadError> {
        if !radius.is_finite() || radius <= 0.0 {
            return Err(CadError::Profile(
                "circle radius must be positive".to_string(),
            ));
        }
        let n = segments.max(3);
        let points = (0..n)
            .map(|i| {
                let angle = std::f64::consts::TAU * (i as f64) / (n as f64);
                [radius * angle.cos(), radius * angle.sin()]
            })
            .collect();
        Self::new(points)
    }

    /// Signed area of the polygon (positive when counter-clockwise).
    pub fn signed_area(&self) -> f64 {
        let mut sum = 0.0;
        for i in 0..self.points.len() {
            let a = self.points[i];
            let b = self.points[(i + 1) % self.points.len()];
            sum += a[0] * b[1] - b[0] * a[1];
        }
        sum * 0.5
    }

    pub fn bounds(&self) -> ([f64; 2], [f64; 2]) {
        let mut min = [f64::INFINITY, f64::INFINITY];
        let mut max = [f64::NEG_INFINITY, f64::NEG_INFINITY];
        for p in &self.points {
            min[0] = min[0].min(p[0]);
            min[1] = min[1].min(p[1]);
            max[0] = max[0].max(p[0]);
            max[1] = max[1].max(p[1]);
        }
        (min, max)
    }
}

impl TryFrom<Vec<[f64; 2]>> for Profile2D {
    type Error = CadError;

    fn try_from(points: Vec<[f64; 2]>) -> Result<Self, Self::Error> {
        Self::new(points)
    }
}

/// Extrude a closed 2D profile along +Z from z=0 to z=`height`.
pub fn extrude(profile: &Profile2D, height: f64) -> Result<PolyMesh, CadError> {
    if !height.is_finite() || height <= 0.0 {
        return Err(CadError::Height(
            "extrusion height must be finite and positive".to_string(),
        ));
    }
    let n = profile.points.len();
    let mut verts = Vec::with_capacity(n * 2);
    for p in &profile.points {
        verts.push(Vec3::new(p[0], p[1], 0.0));
    }
    for p in &profile.points {
        verts.push(Vec3::new(p[0], p[1], height));
    }

    let mut faces = Vec::with_capacity(n + 2);
    let bottom: Vec<usize> = (0..n).rev().collect();
    faces.push(Face::new(bottom));
    faces.push(Face::new(n..2 * n));
    for i in 0..n {
        let next = (i + 1) % n;
        faces.push(Face::new(vec![i, next, n + next, n + i]));
    }

    Ok(PolyMesh::new(verts, faces))
}

/// Revolve a closed counter-clockwise `(radius, z)` profile around the Z axis.
pub fn revolve(
    profile: &[[f64; 2]],
    segments: usize,
) -> Result<PolyMesh, CadError> {
    if profile.len() < 3 {
        return Err(CadError::Profile(
            "revolve profile needs at least 3 points".to_string(),
        ));
    }
    if !profile
        .iter()
        .all(|p| p[0].is_finite() && p[1].is_finite() && p[0] >= 0.0)
    {
        return Err(CadError::Profile(
            "revolve profile must be finite with radius >= 0".to_string(),
        ));
    }
    let segs = segments.max(3);
    let mut verts: Vec<Vec3> = Vec::new();
    let mut rings: Vec<Vec<usize>> = Vec::with_capacity(profile.len());
    for p in profile {
        if p[0] <= 1e-12 {
            let idx = verts.len();
            verts.push(Vec3::new(0.0, 0.0, p[1]));
            rings.push(vec![idx]);
        } else {
            let mut ids = Vec::with_capacity(segs);
            for j in 0..segs {
                let theta = std::f64::consts::TAU * (j as f64) / (segs as f64);
                let idx = verts.len();
                verts.push(Vec3::new(
                    p[0] * theta.cos(),
                    p[0] * theta.sin(),
                    p[1],
                ));
                ids.push(idx);
            }
            rings.push(ids);
        }
    }

    let mut faces: Vec<Face> = Vec::new();
    let n = profile.len();
    for i in 0..n {
        let ni = (i + 1) % n;
        let a = &rings[i];
        let b = &rings[ni];
        let a_axis = a.len() == 1;
        let b_axis = b.len() == 1;
        if a_axis && b_axis {
            continue;
        }
        for j in 0..segs {
            let jn = (j + 1) % segs;
            if a_axis {
                faces.push(Face::new(vec![a[0], b[jn], b[j]]));
            } else if b_axis {
                faces.push(Face::new(vec![a[j], a[jn], b[0]]));
            } else {
                faces.push(Face::new(vec![a[j], a[jn], b[jn], b[j]]));
            }
        }
    }
    if faces.is_empty() {
        return Err(CadError::Profile(
            "revolved profile produced no faces".to_string(),
        ));
    }
    Ok(PolyMesh::new(verts, faces))
}

/// Export a profile as a minimal ASCII DXF LWPOLYLINE document.
pub fn export_dxf_profile(profile: &Profile2D) -> String {
    let mut out = String::new();
    out.push_str("0\nSECTION\n2\nENTITIES\n0\nLWPOLYLINE\n8\n0\n");
    out.push_str(&format!(
        "90\n{}\n70\n{}\n",
        profile.points.len(),
        if profile.points.len() >= 3 { 1 } else { 0 }
    ));
    for p in &profile.points {
        out.push_str(&format!("10\n{}\n20\n{}\n", p[0], p[1]));
    }
    out.push_str("0\nENDSEC\n0\nEOF\n");
    out
}

/// Import the first polyline found in a minimal ASCII DXF document.
pub fn import_dxf_profile(text: &str) -> Result<Profile2D, CadError> {
    let lines: Vec<&str> = text.lines().map(|l| l.trim()).collect();
    let mut points: Vec<[f64; 2]> = Vec::new();
    let mut current_x: Option<f64> = None;
    let mut in_entity = false;
    let mut i = 0;
    while i + 1 < lines.len() {
        let code = lines[i];
        let value = lines[i + 1];
        if code == "0" {
            match value {
                "LWPOLYLINE" | "POLYLINE" => in_entity = true,
                "VERTEX" => {}
                _ => {
                    if in_entity {
                        break;
                    }
                }
            }
        } else if in_entity {
            match code {
                "10" => current_x = value.parse::<f64>().ok(),
                "20" => {
                    if let (Some(x), Ok(y)) =
                        (current_x.take(), value.parse::<f64>())
                    {
                        points.push([x, y]);
                    }
                }
                _ => {}
            }
        }
        i += 2;
    }
    Profile2D::new(points)
}

/// Export a profile as a minimal SVG polygon.
pub fn export_svg_profile(profile: &Profile2D) -> String {
    let pts: Vec<String> = profile
        .points
        .iter()
        .map(|p| format!("{},{}", p[0], p[1]))
        .collect();
    format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 100 \
         100\"><polygon points=\"{}\" /></svg>\n",
        pts.join(" ")
    )
}

/// Import a `points="..."` polygon from an SVG document.
pub fn import_svg_polygon(text: &str) -> Result<Profile2D, CadError> {
    let Some(start) = text.find("<polygon") else {
        return Err(CadError::Profile(
            "no <polygon> element found".to_string(),
        ));
    };
    let tag = &text[start..];
    let end = tag.find('>').ok_or_else(|| {
        CadError::Profile("malformed <polygon> element".to_string())
    })?;
    let tag = &tag[..end];
    let attr_pos = tag.find("points").ok_or_else(|| {
        CadError::Profile("polygon has no points attribute".to_string())
    })?;
    let rest = &tag[attr_pos..];
    let eq = rest.find('=').ok_or_else(|| {
        CadError::Profile("malformed points attribute".to_string())
    })?;
    let rest = &rest[eq + 1..];
    let quote = rest
        .chars()
        .next()
        .filter(|c| *c == '"' || *c == '\'')
        .ok_or_else(|| {
            CadError::Profile("points attribute must be quoted".to_string())
        })?;
    let rest = &rest[1..];
    let close = rest.find(quote).ok_or_else(|| {
        CadError::Profile("unterminated points attribute".to_string())
    })?;
    let data = &rest[..close];
    let mut points = Vec::new();
    for pair in data.split_whitespace() {
        let mut it = pair.split(',');
        let (Some(xs), Some(ys)) = (it.next(), it.next()) else {
            return Err(CadError::Profile(format!(
                "invalid polygon point `{pair}`"
            )));
        };
        let x = xs
            .trim()
            .parse::<f64>()
            .map_err(|_| CadError::Profile(format!("invalid x in `{pair}`")))?;
        let y = ys
            .trim()
            .parse::<f64>()
            .map_err(|_| CadError::Profile(format!("invalid y in `{pair}`")))?;
        points.push([x, y]);
    }
    Profile2D::new(points)
}

/// Compute a 2D cross-section of `mesh` at `coordinate(axis) == value`.
pub fn section_profile(
    mesh: &PolyMesh,
    axis: usize,
    value: f64,
) -> Vec<[[f64; 2]; 2]> {
    montrs_modeling::section_plane(mesh, axis, value)
        .into_iter()
        .map(|seg| {
            let to2 = |v: Vec3| match axis {
                0 => [v.y, v.z],
                1 => [v.x, v.z],
                _ => [v.x, v.y],
            };
            [to2(seg[0]), to2(seg[1])]
        })
        .collect()
}

/// Export a mesh as a STEP AP214 faceted B-Rep with `POLY_LOOP` faces.
pub fn export_step(mesh: &PolyMesh) -> Result<String, CadError> {
    if mesh.faces.is_empty() {
        return Err(CadError::Profile("mesh has no faces".to_string()));
    }
    let mut out = String::new();
    out.push_str(
        "ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION((''),'2;1');\nFILE_NAME('\
         montrs.step','',(''),(''),'montrs-cad','montrs-cad','');\\
         nFILE_SCHEMA(('AUTOMOTIVE_DESIGN { 1 0 10303 214 1 1 1 1 \
         }'));\nENDSEC;\nDATA;\n#1 = APPLICATION_CONTEXT('automotive \
         design');\n#2 = APPLICATION_PROTOCOL_DEFINITION('international \
         standard','automotive design',2000,#1);\n#3 = \
         PRODUCT_CONTEXT('',#1,'mechanical');\n#4 = \
         PRODUCT('montrs','montrs','',(#3));\n#5 = \
         PRODUCT_DEFINITION_FORMATION('','',#4);\n#6 = \
         PRODUCT_DEFINITION_CONTEXT('part definition',#1,'design');\n#7 = \
         PRODUCT_DEFINITION('design','',#5,#6);\n#8 = \
         PRODUCT_DEFINITION_SHAPE('','',#7);\n#9 = ( LENGTH_UNIT() \
         NAMED_UNIT(*) SI_UNIT(.MILLI.,.METRE.) );\n#10 = ( NAMED_UNIT(*) \
         PLANE_ANGLE_UNIT() SI_UNIT($,.RADIAN.) );\n#11 = ( NAMED_UNIT(*) \
         SI_UNIT($,.STERADIAN.) SOLID_ANGLE_UNIT() );\n#12 = \
         UNCERTAINTY_MEASURE_WITH_UNIT(LENGTH_MEASURE(1.E-06),#9,'\
         distance_accuracy_value','');\n#13 = ( \
         GEOMETRIC_REPRESENTATION_CONTEXT(3) \
         GLOBAL_UNCERTAINTY_ASSIGNED_CONTEXT((#12)) \
         GLOBAL_UNIT_ASSIGNED_CONTEXT((#9,#10,#11)) \
         REPRESENTATION_CONTEXT('','') );\n#14 = \
         CARTESIAN_POINT('',(0.,0.,0.));\n#15 = \
         DIRECTION('',(0.,0.,1.));\n#16 = DIRECTION('',(1.,0.,0.));\n#17 = \
         AXIS2_PLACEMENT_3D('',#14,#15,#16);\n",
    );

    let mut next_id: u32 = 18;
    let mut vertex_ids: Vec<u32> = Vec::with_capacity(mesh.verts.len());
    for v in &mesh.verts {
        let id = next_id;
        next_id += 1;
        vertex_ids.push(id);
        out.push_str(&format!(
            "#{id} = CARTESIAN_POINT('',({},{},{}));\n",
            v.x, v.y, v.z
        ));
    }

    let mut face_ids: Vec<u32> = Vec::new();
    for face in &mesh.faces {
        let verts = &face.verts;
        if verts.len() < 3 {
            continue;
        }
        for i in 1..verts.len() - 1 {
            let (Some(&p0), Some(&p1), Some(&p2)) = (
                vertex_ids.get(verts[0]),
                vertex_ids.get(verts[i]),
                vertex_ids.get(verts[i + 1]),
            ) else {
                continue;
            };
            let loop_id = next_id;
            next_id += 1;
            out.push_str(&format!(
                "#{loop_id} = POLY_LOOP('',(#{p0},#{p1},#{p2}));\n"
            ));
            let bound_id = next_id;
            next_id += 1;
            out.push_str(&format!(
                "#{bound_id} = FACE_OUTER_BOUND('',#{loop_id},.T.);\n"
            ));
            let face_id = next_id;
            next_id += 1;
            out.push_str(&format!("#{face_id} = FACE('',(#{bound_id}));\n"));
            face_ids.push(face_id);
        }
    }

    let shell_id = next_id;
    next_id += 1;
    let face_list: Vec<String> =
        face_ids.iter().map(|id| format!("#{id}")).collect();
    out.push_str(&format!(
        "#{shell_id} = CLOSED_SHELL('',({}));\n",
        face_list.join(",")
    ));
    let brep_id = next_id;
    next_id += 1;
    out.push_str(&format!("#{brep_id} = FACETED_BREP('',#{shell_id});\n"));
    let rep_id = next_id;
    out.push_str(&format!(
        "#{rep_id} = \
         FACETED_BREP_SHAPE_REPRESENTATION('',(#{brep_id},#17),#13);\n"
    ));
    let sdr_id = next_id + 1;
    out.push_str(&format!(
        "#{sdr_id} = SHAPE_DEFINITION_REPRESENTATION(#8,#{rep_id});\n"
    ));
    out.push_str("ENDSEC;\nEND-ISO-10303-21;\n");
    Ok(out)
}

/// Import `CARTESIAN_POINT` / `POLY_LOOP` faces from a faceted STEP file.
pub fn import_step(text: &str) -> Result<PolyMesh, CadError> {
    let mut points: HashMap<u32, Vec3> = HashMap::new();
    let mut loops: Vec<Vec<u32>> = Vec::new();

    for raw in text.lines() {
        let line = raw.trim();
        let Some(rest) = line.strip_prefix('#') else {
            continue;
        };
        let Some(eq) = rest.find('=') else {
            continue;
        };
        let Ok(id) = rest[..eq].trim().parse::<u32>() else {
            continue;
        };
        let body = rest[eq + 1..].trim();

        if body.starts_with("CARTESIAN_POINT") {
            let Some(p1) = body.find('(') else {
                continue;
            };
            let Some(p2) = body[p1 + 1..].find('(').map(|i| p1 + 1 + i) else {
                continue;
            };
            let Some(p3) = body[p2..].find(')').map(|i| p2 + i) else {
                continue;
            };
            let nums: Vec<f64> = body[p2 + 1..p3]
                .split(',')
                .filter_map(|t| t.trim().parse::<f64>().ok())
                .collect();
            if nums.len() == 3 {
                points.insert(id, Vec3::new(nums[0], nums[1], nums[2]));
            }
        } else if body.starts_with("POLY_LOOP") {
            let chars: Vec<char> = body.chars().collect();
            let mut i = 0;
            let mut ids = Vec::new();
            while i < chars.len() {
                if chars[i] == '#' {
                    let start = i + 1;
                    i += 1;
                    while i < chars.len() && chars[i].is_ascii_digit() {
                        i += 1;
                    }
                    let num: String = chars[start..i].iter().collect();
                    if let Ok(pid) = num.parse::<u32>() {
                        ids.push(pid);
                    }
                } else {
                    i += 1;
                }
            }
            if ids.len() >= 3 {
                loops.push(ids);
            }
        }
    }

    if loops.is_empty() {
        return Err(CadError::Profile(
            "STEP file contains no POLY_LOOP faces".to_string(),
        ));
    }

    let mut remap: HashMap<u32, usize> = HashMap::new();
    let mut verts: Vec<Vec3> = Vec::new();
    let mut faces: Vec<Face> = Vec::new();
    for pids in loops {
        let mut indices = Vec::with_capacity(pids.len());
        for pid in pids {
            if let Some(&idx) = remap.get(&pid) {
                indices.push(idx);
            } else if let Some(&pos) = points.get(&pid) {
                let idx = verts.len();
                verts.push(pos);
                remap.insert(pid, idx);
                indices.push(idx);
            }
        }
        if indices.len() >= 3 {
            faces.push(Face::new(indices));
        }
    }
    if faces.is_empty() {
        return Err(CadError::Profile(
            "STEP file contains no resolvable faces".to_string(),
        ));
    }
    Ok(PolyMesh::new(verts, faces))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rectangle_profile_has_positive_area() {
        let profile = Profile2D::rectangle(4.0, 2.0).unwrap();
        assert!((profile.signed_area() - 8.0).abs() < 1e-12);
        assert_eq!(profile.bounds(), ([0.0, 0.0], [4.0, 2.0]));
    }

    #[test]
    fn clockwise_profile_is_normalized() {
        let raw = vec![[0.0, 0.0], [0.0, 1.0], [1.0, 0.0]];
        let profile = Profile2D::new(raw).unwrap();
        assert!(profile.signed_area() > 0.0);
    }

    #[test]
    fn rejects_invalid_profiles() {
        assert!(Profile2D::new(vec![[0.0, 0.0], [1.0, 1.0]]).is_err());
        assert!(
            Profile2D::new(vec![[0.0, 0.0], [1.0, 0.0], [2.0, 0.0]]).is_err()
        );
        assert!(Profile2D::circle(-1.0, 8).is_err());
    }

    #[test]
    fn extrude_rectangle_builds_closed_prism() {
        let profile = Profile2D::rectangle(2.0, 1.0).unwrap();
        let mesh = extrude(&profile, 3.0).unwrap();
        assert_eq!(mesh.verts.len(), 8);
        assert_eq!(mesh.faces.len(), 6);
        assert_eq!(mesh.verts[4], Vec3::new(0.0, 0.0, 3.0));
    }

    #[test]
    fn extrude_accepts_circle_profile() {
        let profile = Profile2D::circle(1.0, 12).unwrap();
        let mesh = extrude(&profile, 2.0).unwrap();
        assert_eq!(mesh.verts.len(), 24);
        assert_eq!(mesh.faces.len(), 14);
    }

    #[test]
    fn step_export_and_import_round_trip() {
        let profile = Profile2D::rectangle(2.0, 1.0).unwrap();
        let mesh = extrude(&profile, 3.0).unwrap();
        let step = export_step(&mesh).unwrap();
        assert!(step.starts_with("ISO-10303-21;\n"));
        assert!(step.contains("FACETED_BREP("));
        assert!(step.contains("CLOSED_SHELL("));
        assert_eq!(step.matches("POLY_LOOP").count(), 12);

        let parsed = import_step(&step).unwrap();
        assert_eq!(parsed.verts.len(), 8);
        assert_eq!(parsed.faces.len(), 12);
        let volume = montrs_modeling::mesh_volume(&parsed);
        assert!((volume - 6.0).abs() < 1e-6);
    }

    #[test]
    fn step_round_trip_on_circle_prism() {
        let profile = Profile2D::circle(1.0, 8).unwrap();
        let mesh = extrude(&profile, 2.0).unwrap();
        let parsed = import_step(&export_step(&mesh).unwrap()).unwrap();
        assert_eq!(parsed.verts.len(), 16);
        let volume = montrs_modeling::mesh_volume(&parsed);
        assert!((volume - montrs_modeling::mesh_volume(&mesh)).abs() < 1e-6);
        assert!(volume > 0.0);
    }

    #[test]
    fn dxf_profile_round_trips() {
        let profile = Profile2D::rectangle(2.0, 3.0).unwrap();
        let text = export_dxf_profile(&profile);
        let parsed = import_dxf_profile(&text).unwrap();
        assert_eq!(parsed, profile);
    }

    #[test]
    fn svg_polygon_round_trips() {
        let profile = Profile2D::rectangle(2.0, 3.0).unwrap();
        let text = export_svg_profile(&profile);
        let parsed = import_svg_polygon(&text).unwrap();
        assert_eq!(parsed, profile);
    }

    #[test]
    fn section_profile_extracts_xy_cut() {
        let profile = Profile2D::rectangle(2.0, 1.0).unwrap();
        let mesh = extrude(&profile, 3.0).unwrap();
        let segments = section_profile(&mesh, 2, 1.0);
        assert!(!segments.is_empty());
        for [a, b] in &segments {
            assert!((0.0..=2.0).contains(&a[0]));
            assert!((0.0..=1.0).contains(&a[1]));
            assert!((0.0..=2.0).contains(&b[0]));
            assert!((0.0..=1.0).contains(&b[1]));
        }

        let triangle =
            Profile2D::new(vec![[0.0, 0.0], [3.0, 0.0], [3.0, 2.0]]).unwrap();
        let prism = extrude(&triangle, 1.0).unwrap();
        let cut = section_profile(&prism, 2, 0.5);
        assert!(!cut.is_empty());
    }

    #[test]
    fn revolve_cylinder_profile_is_closed() {
        let mesh =
            revolve(&[[0.0, 0.0], [0.5, 0.0], [0.5, 1.0], [0.0, 1.0]], 24)
                .unwrap();
        assert_eq!(mesh.verts.len(), 50);
        assert_eq!(mesh.faces.len(), 72);
        assert!(montrs_modeling::lint_mesh(&mesh).is_empty());
        let volume = montrs_modeling::mesh_volume(&mesh);
        assert!(volume > 0.74 && volume < 0.80, "volume {volume}");
    }

    #[test]
    fn revolve_pedestal_bowl_profile() {
        let profile = [
            [0.0, 0.0],
            [0.55, 0.0],
            [0.55, 0.15],
            [0.22, 0.15],
            [0.22, 0.60],
            [0.35, 0.60],
            [1.00, 1.30],
            [0.90, 1.30],
            [0.30, 0.70],
            [0.0, 0.70],
        ];
        let mesh = revolve(&profile, 48).unwrap();
        assert!(montrs_modeling::lint_mesh(&mesh).is_empty());
        assert!(montrs_modeling::mesh_volume(&mesh) > 0.0);
        let (min, max) = montrs_modeling::mesh_bounds(&mesh).unwrap();
        assert!((min.z).abs() < 1e-9);
        assert!((max.z - 1.3).abs() < 1e-9);
        assert!((max.x - 1.0).abs() < 1e-9);
    }
}
