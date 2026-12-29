//! Lightweight flat-shaded isometric SVG previews of meshes.

use crate::{PolyMesh, Vec3};

struct Projector {
    right: Vec3,
    up: Vec3,
    cam: Vec3,
    scale: f64,
    mid_x: f64,
    mid_y: f64,
    width: f64,
    height: f64,
}

struct ScreenTri {
    depth: f64,
    a: (f64, f64),
    b: (f64, f64),
    c: (f64, f64),
    color: String,
}

impl Projector {
    fn project(&self, v: Vec3) -> (f64, f64, f64) {
        let px = v.dot(self.right);
        let py = v.dot(self.up);
        let depth = v.dot(self.cam);
        let sx = self.width * 0.5 + (px - self.mid_x) * self.scale;
        let sy = self.height * 0.5 - (py - self.mid_y) * self.scale;
        (sx, sy, depth)
    }
}

/// Render `mesh` as an inline SVG document with flat-shaded triangles.
pub fn render_svg(mesh: &PolyMesh, width: u32, height: u32) -> String {
    let w = width.max(16) as f64;
    let h = height.max(16) as f64;
    let cam = Vec3::new(1.0, -1.35, 1.0).normalized();
    let right = Vec3::Z.cross(cam).normalized();
    let up = cam.cross(right).normalized();

    let (mut min_x, mut max_x) = (f64::INFINITY, f64::NEG_INFINITY);
    let (mut min_y, mut max_y) = (f64::INFINITY, f64::NEG_INFINITY);
    for v in &mesh.verts {
        let px = v.dot(right);
        let py = v.dot(up);
        min_x = min_x.min(px);
        max_x = max_x.max(px);
        min_y = min_y.min(py);
        max_y = max_y.max(py);
    }
    if !min_x.is_finite() {
        return format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {w} \
             {h}\"></svg>"
        );
    }
    let span_x = (max_x - min_x).max(1e-6);
    let span_y = (max_y - min_y).max(1e-6);
    let margin = 8.0;
    let scale = ((w - 2.0 * margin) / span_x).min((h - 2.0 * margin) / span_y);
    let projector = Projector {
        right,
        up,
        cam,
        scale,
        mid_x: (min_x + max_x) * 0.5,
        mid_y: (min_y + max_y) * 0.5,
        width: w,
        height: h,
    };

    let light = Vec3::new(0.35, -0.55, 0.75).normalized();
    let mut tris: Vec<ScreenTri> = Vec::new();
    for face in &mesh.faces {
        let verts = &face.verts;
        if verts.len() < 3 {
            continue;
        }
        for i in 1..verts.len() - 1 {
            let a = mesh.verts.get(verts[0]).copied().unwrap_or(Vec3::ZERO);
            let b = mesh.verts.get(verts[i]).copied().unwrap_or(Vec3::ZERO);
            let c = mesh.verts.get(verts[i + 1]).copied().unwrap_or(Vec3::ZERO);
            let n = (b - a).cross(c - a);
            if n.len_sq() <= 1e-18 {
                continue;
            }
            let normal = n.normalized();
            if normal.dot(cam) <= 0.0 {
                continue;
            }
            let lambert = normal.dot(light).max(0.0);
            let intensity = 0.32 + 0.68 * lambert;
            let base = if let Some(mat) = mesh.materials.first() {
                [
                    (mat.color[0] * 255.0) as f64,
                    (mat.color[1] * 255.0) as f64,
                    (mat.color[2] * 255.0) as f64,
                ]
            } else {
                [96.0, 165.0, 250.0]
            };
            let rgb =
                base.map(|c| (c * intensity).clamp(0.0, 255.0).round() as u8);
            let color = format!("#{:02x}{:02x}{:02x}", rgb[0], rgb[1], rgb[2]);
            let pa = projector.project(a);
            let pb = projector.project(b);
            let pc = projector.project(c);
            let depth = (pa.2 + pb.2 + pc.2) / 3.0;
            tris.push(ScreenTri {
                depth,
                a: (pa.0, pa.1),
                b: (pb.0, pb.1),
                c: (pc.0, pc.1),
                color,
            });
        }
    }
    tris.sort_by(|a, b| {
        a.depth
            .partial_cmp(&b.depth)
            .unwrap_or(std::cmp::Ordering::Equal)
    });

    let mut svg = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {w} {h}\" \
         width=\"100%\" height=\"100%\" preserveAspectRatio=\"xMidYMid meet\" \
         role=\"img\" aria-label=\"3D preview\">"
    );
    for tri in &tris {
        svg.push_str(&format!(
            "<polygon points=\"{:.2},{:.2} {:.2},{:.2} {:.2},{:.2}\" \
             fill=\"{}\" stroke=\"{}\" stroke-width=\"0.6\" \
             stroke-linejoin=\"round\"/>",
            tri.a.0,
            tri.a.1,
            tri.b.0,
            tri.b.1,
            tri.c.0,
            tri.c.1,
            tri.color,
            tri.color
        ));
    }
    svg.push_str("</svg>");
    svg
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::primitives::box_mesh;

    #[test]
    fn renders_non_empty_svg_for_box() {
        let mesh = box_mesh(2.0, 2.0, 2.0);
        let svg = render_svg(&mesh, 320, 240);
        assert!(svg.starts_with("<svg"));
        assert!(svg.ends_with("</svg>"));
        assert!(svg.contains("<polygon"));
        assert_eq!(svg, render_svg(&mesh, 320, 240));
    }

    #[test]
    fn empty_mesh_renders_empty_svg() {
        let svg = render_svg(&PolyMesh::default(), 100, 100);
        assert!(svg.starts_with("<svg"));
        assert!(!svg.contains("<polygon"));
    }
}
