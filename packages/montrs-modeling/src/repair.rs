//! Mesh repair helpers (T-junction splitting).

use crate::{Face, PolyMesh, Vec3};

const EPS: f64 = 1e-6;

fn point_on_segment(a: Vec3, b: Vec3, p: Vec3) -> Option<f64> {
    let ab = b - a;
    let len_sq = ab.len_sq();
    if len_sq <= 1e-18 {
        return None;
    }
    let t = (p - a).dot(ab) / len_sq;
    if t <= 1e-9 || t >= 1.0 - 1e-9 {
        return None;
    }
    let closest = a + ab * t;
    if (p - closest).len_sq() <= EPS * EPS {
        Some(t)
    } else {
        None
    }
}

/// Split polygon edges at vertices that lie on them (T-junction repair).
///
/// Affected faces are triangulated around an interior centroid vertex so the
/// subdivided boundary edges conform with neighbouring faces.
pub fn repair_tjunctions(mesh: &mut PolyMesh) {
    if mesh.faces.is_empty() || mesh.verts.len() < 4 {
        return;
    }
    {
        use std::collections::HashMap;
        let mut seen: HashMap<Vec<usize>, ()> = HashMap::new();
        mesh.faces.retain(|face| {
            let mut key: Vec<usize> = face.verts.iter().copied().collect();
            key.sort_unstable();
            seen.insert(key, ()).is_none()
        });
    }
    let mut order: Vec<usize> = (0..mesh.verts.len()).collect();
    order.sort_by(|&a, &b| {
        mesh.verts[a]
            .x
            .partial_cmp(&mesh.verts[b].x)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let xs: Vec<f64> = order.iter().map(|&i| mesh.verts[i].x).collect();

    let mut new_faces: Vec<Face> = Vec::with_capacity(mesh.faces.len());
    let mut added_verts: Vec<Vec3> = Vec::new();
    let vert_count = mesh.verts.len();

    for face in &mesh.faces {
        let n = face.verts.len();
        if n < 3 {
            new_faces.push(face.clone());
            continue;
        }
        let mut has_split = false;
        let mut boundary: Vec<usize> = Vec::new();
        for i in 0..n {
            let a_idx = face.verts[i];
            let b_idx = face.verts[(i + 1) % n];
            let a = mesh.verts.get(a_idx).copied().unwrap_or(Vec3::ZERO);
            let b = mesh.verts.get(b_idx).copied().unwrap_or(Vec3::ZERO);
            boundary.push(a_idx);

            let min_x = a.x.min(b.x) - EPS;
            let max_x = a.x.max(b.x) + EPS;
            let lo = xs.partition_point(|&x| x < min_x);
            let hi = xs.partition_point(|&x| x <= max_x);
            let mut splits: Vec<(f64, usize)> = Vec::new();
            for &k in &order[lo..hi] {
                if k == a_idx || k == b_idx {
                    continue;
                }
                let p = mesh.verts[k];
                if p.y < a.y.min(b.y) - EPS || p.y > a.y.max(b.y) + EPS {
                    continue;
                }
                if p.z < a.z.min(b.z) - EPS || p.z > a.z.max(b.z) + EPS {
                    continue;
                }
                if let Some(t) = point_on_segment(a, b, p) {
                    splits.push((t, k));
                }
            }
            if !splits.is_empty() {
                has_split = true;
                splits.sort_by(|x, y| {
                    x.0.partial_cmp(&y.0).unwrap_or(std::cmp::Ordering::Equal)
                });
                for (_, k) in splits {
                    boundary.push(k);
                }
            }
        }
        if !has_split {
            new_faces.push(face.clone());
            continue;
        }
        let mut center = Vec3::ZERO;
        for &vi in &boundary {
            center += mesh.verts.get(vi).copied().unwrap_or(Vec3::ZERO);
        }
        center = center / (boundary.len() as f64);
        let center_idx = vert_count + added_verts.len();
        added_verts.push(center);
        let m = boundary.len();
        for i in 0..m {
            let a = boundary[i];
            let b = boundary[(i + 1) % m];
            if a == b {
                continue;
            }
            let mut nf = Face::new(vec![center_idx, a, b]);
            nf.op_id = face.op_id;
            nf.lineage = face.lineage;
            new_faces.push(nf);
        }
    }
    if !added_verts.is_empty() {
        mesh.verts.extend(added_verts);
        mesh.faces = new_faces;
    }
}
