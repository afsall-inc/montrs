//! BSP-tree boolean operations (union, difference, intersection) over meshes.

use crate::{BoolOp, Face, PolyMesh, Vec3};
use std::collections::HashMap;

const EPSILON: f64 = 1e-9;
const COPLANAR: u8 = 0;
const FRONT: u8 = 1;
const BACK: u8 = 2;
const SPANNING: u8 = 3;

#[derive(Clone, Copy)]
struct Plane {
    normal: Vec3,
    w: f64,
}

impl Plane {
    fn from_points(a: Vec3, b: Vec3, c: Vec3) -> Option<Self> {
        let n = (b - a).cross(c - a);
        if n.len_sq() <= 1e-24 {
            return None;
        }
        let normal = n.normalized();
        Some(Self {
            normal,
            w: normal.dot(a),
        })
    }

    fn flip(&mut self) {
        self.normal = -self.normal;
        self.w = -self.w;
    }
}

#[derive(Clone)]
struct Polygon {
    verts: Vec<Vec3>,
    plane: Plane,
}

impl Polygon {
    fn new(verts: Vec<Vec3>) -> Option<Self> {
        if verts.len() < 3 {
            return None;
        }
        let mut plane = None;
        for i in 1..verts.len() - 1 {
            if let Some(p) =
                Plane::from_points(verts[0], verts[i], verts[i + 1])
            {
                plane = Some(p);
                break;
            }
        }
        plane.map(|plane| Self { verts, plane })
    }

    fn flip(&mut self) {
        self.verts.reverse();
        self.plane.flip();
    }
}

#[derive(Default)]
struct SplitOut {
    coplanar_front: Vec<Polygon>,
    coplanar_back: Vec<Polygon>,
    front: Vec<Polygon>,
    back: Vec<Polygon>,
}

fn split_polygon(plane: &Plane, poly: &Polygon) -> SplitOut {
    let mut out = SplitOut::default();
    let mut poly_type: u8 = 0;
    let mut types: Vec<u8> = Vec::with_capacity(poly.verts.len());
    for v in &poly.verts {
        let t = plane.normal.dot(*v) - plane.w;
        let ty = if t < -EPSILON {
            BACK
        } else if t > EPSILON {
            FRONT
        } else {
            COPLANAR
        };
        poly_type |= ty;
        types.push(ty);
    }
    match poly_type {
        COPLANAR => {
            if plane.normal.dot(poly.plane.normal) > 0.0 {
                out.coplanar_front.push(poly.clone());
            } else {
                out.coplanar_back.push(poly.clone());
            }
        }
        FRONT => out.front.push(poly.clone()),
        BACK => out.back.push(poly.clone()),
        _ => {
            let mut f: Vec<Vec3> = Vec::new();
            let mut b: Vec<Vec3> = Vec::new();
            let n = poly.verts.len();
            for i in 0..n {
                let j = (i + 1) % n;
                let ti = types[i];
                let tj = types[j];
                let vi = poly.verts[i];
                let vj = poly.verts[j];
                if ti != BACK {
                    f.push(vi);
                }
                if ti != FRONT {
                    b.push(vi);
                }
                if (ti | tj) == SPANNING {
                    let denom = plane.normal.dot(vj - vi);
                    if denom.abs() > 1e-18 {
                        let t = (plane.w - plane.normal.dot(vi)) / denom;
                        let v = vi + (vj - vi) * t;
                        f.push(v);
                        b.push(v);
                    }
                }
            }
            if f.len() >= 3 {
                out.front.push(Polygon {
                    verts: f,
                    plane: poly.plane,
                });
            }
            if b.len() >= 3 {
                out.back.push(Polygon {
                    verts: b,
                    plane: poly.plane,
                });
            }
        }
    }
    out
}

#[derive(Clone, Default)]
struct Node {
    plane: Option<Plane>,
    polygons: Vec<Polygon>,
    front: Option<Box<Node>>,
    back: Option<Box<Node>>,
}

impl Node {
    fn build(&mut self, polygons: Vec<Polygon>) {
        if polygons.is_empty() {
            return;
        }
        let plane = match self.plane {
            Some(p) => p,
            None => {
                let p = polygons[0].plane;
                self.plane = Some(p);
                p
            }
        };
        let mut front = Vec::new();
        let mut back = Vec::new();
        for poly in &polygons {
            let mut out = split_polygon(&plane, poly);
            self.polygons.append(&mut out.coplanar_front);
            self.polygons.append(&mut out.coplanar_back);
            front.append(&mut out.front);
            back.append(&mut out.back);
        }
        if !front.is_empty() {
            self.front
                .get_or_insert_with(|| Box::new(Node::default()))
                .build(front);
        }
        if !back.is_empty() {
            self.back
                .get_or_insert_with(|| Box::new(Node::default()))
                .build(back);
        }
    }

    fn clip_polygons(&self, polygons: Vec<Polygon>) -> Vec<Polygon> {
        let Some(plane) = self.plane else {
            return polygons;
        };
        let mut front = Vec::new();
        let mut back = Vec::new();
        for poly in &polygons {
            let mut out = split_polygon(&plane, poly);
            front.append(&mut out.coplanar_front);
            front.append(&mut out.front);
            back.append(&mut out.coplanar_back);
            back.append(&mut out.back);
        }
        let mut front = match &self.front {
            Some(child) => child.clip_polygons(front),
            None => front,
        };
        let mut back = match &self.back {
            Some(child) => child.clip_polygons(back),
            None => Vec::new(),
        };
        front.append(&mut back);
        front
    }

    fn clip_to(&mut self, bsp: &Node) {
        let polys = std::mem::take(&mut self.polygons);
        self.polygons = bsp.clip_polygons(polys);
        if let Some(front) = self.front.as_mut() {
            front.clip_to(bsp);
        }
        if let Some(back) = self.back.as_mut() {
            back.clip_to(bsp);
        }
    }

    fn invert(&mut self) {
        for poly in &mut self.polygons {
            poly.flip();
        }
        if let Some(plane) = self.plane.as_mut() {
            plane.flip();
        }
        if let Some(front) = self.front.as_mut() {
            front.invert();
        }
        if let Some(back) = self.back.as_mut() {
            back.invert();
        }
        std::mem::swap(&mut self.front, &mut self.back);
    }

    fn all_polygons(&self, out: &mut Vec<Polygon>) {
        out.extend(self.polygons.iter().cloned());
        if let Some(front) = &self.front {
            front.all_polygons(out);
        }
        if let Some(back) = &self.back {
            back.all_polygons(out);
        }
    }
}

fn tree_from_mesh(mesh: &PolyMesh) -> Node {
    let mut polys = Vec::new();
    for face in &mesh.faces {
        let verts = &face.verts;
        if verts.len() < 3 {
            continue;
        }
        let v0 = mesh.verts.get(verts[0]).copied().unwrap_or(Vec3::ZERO);
        for i in 1..verts.len() - 1 {
            let v1 = mesh.verts.get(verts[i]).copied().unwrap_or(Vec3::ZERO);
            let v2 =
                mesh.verts.get(verts[i + 1]).copied().unwrap_or(Vec3::ZERO);
            if let Some(poly) = Polygon::new(vec![v0, v1, v2]) {
                polys.push(poly);
            }
        }
    }
    let mut node = Node::default();
    node.build(polys);
    node
}

fn boolean_polygons(a: &PolyMesh, b: &PolyMesh, op: BoolOp) -> Vec<Polygon> {
    let mut ta = tree_from_mesh(a);
    let mut tb = tree_from_mesh(b);
    let mut out = Vec::new();
    match op {
        BoolOp::Union => {
            ta.clip_to(&tb);
            tb.clip_to(&ta);
            tb.invert();
            tb.clip_to(&ta);
            tb.invert();
            let mut polys = Vec::new();
            tb.all_polygons(&mut polys);
            ta.build(polys);
            ta.all_polygons(&mut out);
        }
        BoolOp::Difference => {
            ta.invert();
            ta.clip_to(&tb);
            tb.clip_to(&ta);
            tb.invert();
            tb.clip_to(&ta);
            tb.invert();
            let mut polys = Vec::new();
            tb.all_polygons(&mut polys);
            ta.build(polys);
            ta.invert();
            ta.all_polygons(&mut out);
        }
        BoolOp::Intersection => {
            ta.invert();
            tb.clip_to(&ta);
            tb.invert();
            ta.clip_to(&tb);
            tb.clip_to(&ta);
            let mut polys = Vec::new();
            tb.all_polygons(&mut polys);
            ta.build(polys);
            ta.invert();
            ta.all_polygons(&mut out);
        }
    }
    out
}

const WELD_TOL: f64 = 1e-6;
const WELD_CELL: f64 = 1e-5;

fn weld_vertex(
    v: Vec3,
    verts: &mut Vec<Vec3>,
    grid: &mut HashMap<(i64, i64, i64), Vec<usize>>,
) -> usize {
    let cx = (v.x / WELD_CELL).floor() as i64;
    let cy = (v.y / WELD_CELL).floor() as i64;
    let cz = (v.z / WELD_CELL).floor() as i64;
    for dx in -1..=1 {
        for dy in -1..=1 {
            for dz in -1..=1 {
                if let Some(bucket) = grid.get(&(cx + dx, cy + dy, cz + dz)) {
                    for &idx in bucket {
                        if (verts[idx] - v).len_sq() <= WELD_TOL * WELD_TOL {
                            return idx;
                        }
                    }
                }
            }
        }
    }
    let idx = verts.len();
    verts.push(v);
    grid.entry((cx, cy, cz)).or_default().push(idx);
    idx
}

fn polygons_to_mesh(polys: &[Polygon], op_id: u32) -> PolyMesh {
    let mut verts: Vec<Vec3> = Vec::new();
    let mut faces: Vec<Face> = Vec::new();
    let mut grid: HashMap<(i64, i64, i64), Vec<usize>> = HashMap::new();

    for poly in polys {
        let mut tri_indices: Vec<usize> = Vec::with_capacity(poly.verts.len());
        for v in &poly.verts {
            let idx = weld_vertex(*v, &mut verts, &mut grid);
            tri_indices.push(idx);
        }
        for i in 1..tri_indices.len().saturating_sub(1) {
            let tri = [tri_indices[0], tri_indices[i], tri_indices[i + 1]];
            if tri[0] == tri[1] || tri[1] == tri[2] || tri[0] == tri[2] {
                continue;
            }
            let a = verts[tri[0]];
            let b = verts[tri[1]];
            let c = verts[tri[2]];
            if (b - a).cross(c - a).len_sq() <= 1e-24 {
                continue;
            }
            let mut face = Face::new(tri.to_vec());
            face.op_id = op_id;
            faces.push(face);
        }
    }
    PolyMesh::new(verts, faces)
}

/// Boolean operation between two closed meshes.
pub fn boolean_mesh(
    a: &PolyMesh,
    b: &PolyMesh,
    op: BoolOp,
    op_id: u32,
) -> PolyMesh {
    let polys = boolean_polygons(a, b, op);
    let mut mesh = polygons_to_mesh(&polys, op_id);
    crate::repair::repair_tjunctions(&mut mesh);
    mesh
}

/// Signed volume of a closed mesh (positive with outward-facing winding).
pub fn mesh_volume(mesh: &PolyMesh) -> f64 {
    let mut volume = 0.0;
    for face in &mesh.faces {
        if face.verts.len() < 3 {
            continue;
        }
        let a = mesh.verts.get(face.verts[0]).copied().unwrap_or(Vec3::ZERO);
        for i in 1..face.verts.len() - 1 {
            let b =
                mesh.verts.get(face.verts[i]).copied().unwrap_or(Vec3::ZERO);
            let c = mesh
                .verts
                .get(face.verts[i + 1])
                .copied()
                .unwrap_or(Vec3::ZERO);
            volume += a.dot(b.cross(c)) / 6.0;
        }
    }
    volume
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{lint_mesh, primitives::box_mesh};

    fn shifted_box() -> PolyMesh {
        let mut b = box_mesh(2.0, 2.0, 2.0);
        b.translate(Vec3::new(1.0, 0.0, 0.0));
        b
    }

    fn approx(a: f64, b: f64) {
        assert!((a - b).abs() < 1e-6, "expected {b}, got {a}");
    }

    #[test]
    fn box_volume_is_positive() {
        let a = box_mesh(2.0, 2.0, 2.0);
        approx(mesh_volume(&a), 8.0);
    }

    #[test]
    fn union_volume() {
        let a = box_mesh(2.0, 2.0, 2.0);
        let b = shifted_box();
        let result = boolean_mesh(&a, &b, BoolOp::Union, 1);
        approx(mesh_volume(&result), 12.0);
        assert!(
            lint_mesh(&result).iter().all(|f| !matches!(
                f.severity,
                crate::scene::LintSeverity::Error
            ))
        );
    }

    #[test]
    fn difference_volume() {
        let a = box_mesh(2.0, 2.0, 2.0);
        let b = shifted_box();
        let result = boolean_mesh(&a, &b, BoolOp::Difference, 2);
        approx(mesh_volume(&result), 4.0);
    }

    #[test]
    fn intersection_volume() {
        let a = box_mesh(2.0, 2.0, 2.0);
        let b = shifted_box();
        let result = boolean_mesh(&a, &b, BoolOp::Intersection, 3);
        approx(mesh_volume(&result), 4.0);
    }

    #[test]
    fn disjoint_union_keeps_both_bodies() {
        let a = box_mesh(1.0, 1.0, 1.0);
        let mut b = box_mesh(1.0, 1.0, 1.0);
        b.translate(Vec3::new(5.0, 0.0, 0.0));
        let result = boolean_mesh(&a, &b, BoolOp::Union, 4);
        approx(mesh_volume(&result), 2.0);
    }
}
