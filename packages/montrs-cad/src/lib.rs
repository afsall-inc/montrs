//! `montrs-cad` — 2D profiles, extrusion, and CAD export helpers.

use montrs_modeling::{Face, PolyMesh, Vec3};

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

/// Export a faceted mesh as a STEP AP214 file (not yet implemented).
pub fn export_step(_mesh: &PolyMesh) -> Result<String, CadError> {
    Err(CadError::Unsupported("step"))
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
    fn step_export_reports_unsupported() {
        let mesh =
            extrude(&Profile2D::rectangle(1.0, 1.0).unwrap(), 1.0).unwrap();
        assert_eq!(export_step(&mesh), Err(CadError::Unsupported("step")));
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
}
