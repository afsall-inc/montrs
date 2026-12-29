//! `montrs-modeling` — polyhedral B‑Rep mesh, primitives, and modeling operations (Apache‑2.0 / MIT).
//!
//! This crate provides the foundational data types and operation stubs that
//! Montrs‑3D will depend on. Full algorithms will be added incrementally.

use serde::{Deserialize, Serialize};
use smallvec::SmallVec;

pub mod boolean;
pub mod export;
pub mod preview;
pub mod primitives;
pub mod repair;

pub use boolean::{boolean_mesh, mesh_volume};

/// A 3‑dimensional vector of f64 coordinates.
#[derive(Clone, Copy, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct Vec3 {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

impl Vec3 {
    pub fn new(x: f64, y: f64, z: f64) -> Self {
        Self { x, y, z }
    }
    pub const ZERO: Self = Self {
        x: 0.0,
        y: 0.0,
        z: 0.0,
    };
    pub const X: Self = Self {
        x: 1.0,
        y: 0.0,
        z: 0.0,
    };
    pub const Y: Self = Self {
        x: 0.0,
        y: 1.0,
        z: 0.0,
    };
    pub const Z: Self = Self {
        x: 0.0,
        y: 0.0,
        z: 1.0,
    };

    #[allow(clippy::should_implement_trait)]
    pub fn add(self, other: Self) -> Self {
        Self {
            x: self.x + other.x,
            y: self.y + other.y,
            z: self.z + other.z,
        }
    }
    #[allow(clippy::should_implement_trait)]
    pub fn sub(self, other: Self) -> Self {
        Self {
            x: self.x - other.x,
            y: self.y - other.y,
            z: self.z - other.z,
        }
    }
    #[allow(clippy::should_implement_trait)]
    pub fn mul(self, other: Self) -> Self {
        Self {
            x: self.x * other.x,
            y: self.y * other.y,
            z: self.z * other.z,
        }
    }
    #[allow(clippy::should_implement_trait)]
    pub fn div(self, other: Self) -> Self {
        Self {
            x: self.x / other.x,
            y: self.y / other.y,
            z: self.z / other.z,
        }
    }
    pub fn dot(self, other: Self) -> f64 {
        self.x * other.x + self.y * other.y + self.z * other.z
    }
    pub fn cross(self, other: Self) -> Self {
        Self {
            x: self.y * other.z - self.z * other.y,
            y: self.z * other.x - self.x * other.z,
            z: self.x * other.y - self.y * other.x,
        }
    }
    pub fn len(self) -> f64 {
        (self.x * self.x + self.y * self.y + self.z * self.z).sqrt()
    }
    pub fn len_sq(self) -> f64 {
        self.x * self.x + self.y * self.y + self.z * self.z
    }
    pub fn normalized(self) -> Self {
        let l = self.len();
        assert!(l > 1e-12, "cannot normalize zero vector");
        Self {
            x: self.x / l,
            y: self.y / l,
            z: self.z / l,
        }
    }
    pub fn is_finite(self) -> bool {
        self.x.is_finite() && self.y.is_finite() && self.z.is_finite()
    }
    pub fn splat(v: f64) -> Self {
        Self { x: v, y: v, z: v }
    }
    pub fn mul_mat3(&self, m: &[[f64; 3]; 3]) -> Self {
        Self {
            x: m[0][0] * self.x + m[0][1] * self.y + m[0][2] * self.z,
            y: m[1][0] * self.x + m[1][1] * self.y + m[1][2] * self.z,
            z: m[2][0] * self.x + m[2][1] * self.y + m[2][2] * self.z,
        }
    }
}

/// Overload `+`, `-`, `*` for Vec3.
impl std::ops::Mul<f64> for Vec3 {
    type Output = Vec3;
    fn mul(self, o: f64) -> Vec3 {
        Self {
            x: self.x * o,
            y: self.y * o,
            z: self.z * o,
        }
    }
}
impl std::ops::Mul<Vec3> for f64 {
    type Output = Vec3;
    fn mul(self, o: Vec3) -> Vec3 {
        Vec3 {
            x: o.x * self,
            y: o.y * self,
            z: o.z * self,
        }
    }
}
impl std::ops::Neg for Vec3 {
    type Output = Vec3;
    fn neg(self) -> Vec3 {
        Self {
            x: -self.x,
            y: -self.y,
            z: -self.z,
        }
    }
}
impl std::ops::Add for Vec3 {
    type Output = Vec3;
    fn add(self, o: Vec3) -> Vec3 {
        self.add(o)
    }
}
impl std::ops::Sub for Vec3 {
    type Output = Vec3;
    fn sub(self, o: Vec3) -> Vec3 {
        self.sub(o)
    }
}
impl std::ops::Mul for Vec3 {
    type Output = Vec3;
    fn mul(self, o: Vec3) -> Vec3 {
        self.mul(o)
    }
}
impl std::ops::Div for Vec3 {
    type Output = Vec3;
    fn div(self, o: Vec3) -> Vec3 {
        self.div(o)
    }
}
impl std::ops::Div<f64> for Vec3 {
    type Output = Vec3;
    fn div(self, o: f64) -> Vec3 {
        Self {
            x: self.x / o,
            y: self.y / o,
            z: self.z / o,
        }
    }
}
impl std::ops::AddAssign for Vec3 {
    fn add_assign(&mut self, o: Vec3) {
        *self = self.add(o)
    }
}
impl std::ops::SubAssign for Vec3 {
    fn sub_assign(&mut self, o: Vec3) {
        *self = self.sub(o)
    }
}
impl std::ops::MulAssign for Vec3 {
    fn mul_assign(&mut self, o: Vec3) {
        *self = self.mul(o)
    }
}
impl std::ops::DivAssign for Vec3 {
    fn div_assign(&mut self, o: Vec3) {
        *self = self.div(o)
    }
}

/// An immutable semantic face tag. Clones share one allocation.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Tag(std::sync::Arc<str>);

impl Tag {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}
impl std::ops::Deref for Tag {
    type Target = str;
    fn deref(&self) -> &str {
        &self.0
    }
}
impl std::borrow::Borrow<str> for Tag {
    fn borrow(&self) -> &str {
        &self.0
    }
}
impl AsRef<str> for Tag {
    fn as_ref(&self) -> &str {
        &self.0
    }
}
impl std::fmt::Debug for Tag {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        std::fmt::Debug::fmt(&*self.0, f)
    }
}
impl std::fmt::Display for Tag {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}
impl From<&str> for Tag {
    fn from(s: &str) -> Self {
        Tag(s.into())
    }
}
impl From<String> for Tag {
    fn from(s: String) -> Self {
        Tag(s.into())
    }
}
impl From<&String> for Tag {
    fn from(s: &String) -> Self {
        Tag(s.as_str().into())
    }
}
impl From<&Tag> for Tag {
    fn from(t: &Tag) -> Self {
        t.clone()
    }
}
impl PartialEq<str> for Tag {
    fn eq(&self, o: &str) -> bool {
        &*self.0 == o
    }
}
impl PartialEq<&str> for Tag {
    fn eq(&self, o: &&str) -> bool {
        &*self.0 == *o
    }
}
impl PartialEq<String> for Tag {
    fn eq(&self, o: &String) -> bool {
        &*self.0 == o.as_str()
    }
}
impl serde::Serialize for Tag {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.0)
    }
}
impl<'de> serde::Deserialize<'de> for Tag {
    fn deserialize<D: serde::Deserializer<'de>>(
        d: D,
    ) -> Result<Self, D::Error> {
        String::deserialize(d).map(Tag::from)
    }
}

/// Physical material for PBR shading.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Material {
    pub color: [f32; 4],
    pub metallic: f32,
    pub roughness: f32,
    #[serde(default)]
    pub emissive: [f32; 3],
    #[serde(default = "crate::default_emissive_strength")]
    pub emissive_strength: f32,
    #[serde(default)]
    pub transmission: f32,
    #[serde(default = "crate::default_ior")]
    pub ior: f32,
    #[serde(default)]
    pub double_sided: bool,
}

impl Default for Material {
    fn default() -> Self {
        Self {
            color: [0.8, 0.8, 0.8, 1.0],
            metallic: 0.0,
            roughness: 0.5,
            emissive: [0.0; 3],
            emissive_strength: 1.0,
            transmission: 0.0,
            ior: 1.5,
            double_sided: false,
        }
    }
}

#[inline]
fn default_emissive_strength() -> f32 {
    1.0
}
#[inline]
fn default_ior() -> f32 {
    1.5
}

/// A pivot point for mesh export.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub enum Pivot {
    Origin,
    Center,
    Base,
    Point([f64; 3]),
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DecalAnchor {
    pub name: String,
    pub origin: Vec3,
    pub normal: Vec3,
    pub up: Vec3,
    pub size: [f64; 3],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<String>,
}

impl DecalAnchor {
    pub fn try_new(
        name: impl Into<String>,
        origin: Vec3,
        normal: Vec3,
        up: Option<Vec3>,
        size: [f64; 3],
        mode: Option<String>,
    ) -> Result<Self, String> {
        let name = name.into();
        if name.trim().is_empty() {
            return Err("name must not be empty".into());
        }
        if !origin.is_finite()
            || !normal.is_finite()
            || !size.iter().all(|x| x.is_finite() && *x > 1e-9)
        {
            return Err(
                "decal_anchor: origin/normal/size must be finite".to_string()
            );
        }
        let n_len = normal.len();
        if n_len <= 1e-12 {
            return Err("normal vector must be non-zero".into());
        }
        let n = normal / n_len;
        let u = if let Some(u_raw) = up {
            if !u_raw.is_finite() || u_raw.len_sq() <= 1e-18 {
                return Err("up vector must be finite and non-zero".into());
            }
            let proj = u_raw - n * n.dot(u_raw);
            let pl = proj.len();
            if pl <= 1e-9 {
                return Err("up vector parallel to normal".into());
            }
            proj / pl
        } else {
            let seed = if n.z.abs() > 0.9 { Vec3::Y } else { Vec3::Z };
            (seed - n * n.dot(seed)).normalized()
        };
        Ok(Self {
            name,
            origin,
            normal: n,
            up: u,
            size,
            mode: mode.filter(|s| !s.trim().is_empty()),
        })
    }
    pub fn right(&self) -> Vec3 {
        self.up.cross(self.normal).normalized()
    }
    pub fn translated(&self, delta: Vec3) -> Self {
        let mut out = self.clone();
        out.origin += delta;
        out
    }
    pub fn rotated_mat3(&self, m: &[[f64; 3]; 3]) -> Self {
        let n = self.normal.mul_mat3(m).normalized();
        let u_raw = self.up.mul_mat3(m);
        let u_proj = u_raw - n * n.dot(u_raw);
        let u = if u_proj.len_sq() > 1e-18 {
            u_proj.normalized()
        } else {
            let seed = if n.z.abs() > 0.9 { Vec3::Y } else { Vec3::Z };
            (seed - n * n.dot(seed)).normalized()
        };
        Self {
            name: self.name.clone(),
            origin: self.origin.mul_mat3(m),
            normal: n,
            up: u,
            size: self.size,
            mode: self.mode.clone(),
        }
    }
    pub fn scaled(&self, s: Vec3) -> Self {
        let r0 = self.right();
        let scale_vec = |v: Vec3| Vec3::new(v.x * s.x, v.y * s.y, v.z * s.z);
        let sx_r = scale_vec(r0).len().max(1e-12);
        let sy_u = scale_vec(self.up).len().max(1e-12);
        let sz_n = scale_vec(self.normal).len().max(1e-12);
        let n_cof = Vec3::new(
            if s.x.abs() > 1e-12 {
                self.normal.x / s.x
            } else {
                self.normal.x
            },
            if s.y.abs() > 1e-12 {
                self.normal.y / s.y
            } else {
                self.normal.y
            },
            if s.z.abs() > 1e-12 {
                self.normal.z / s.z
            } else {
                self.normal.z
            },
        );
        let n = if n_cof.len_sq() > 1e-18 {
            n_cof.normalized()
        } else {
            self.normal
        };
        let u_sc = scale_vec(self.up);
        let u_proj = u_sc - n * n.dot(u_sc);
        let u = if u_proj.len_sq() > 1e-18 {
            u_proj.normalized()
        } else {
            let seed = if n.z.abs() > 0.9 { Vec3::Y } else { Vec3::Z };
            (seed - n * n.dot(seed)).normalized()
        };
        Self {
            name: self.name.clone(),
            origin: scale_vec(self.origin),
            normal: n,
            up: u,
            size: [
                self.size[0] * sx_r,
                self.size[1] * sy_u,
                self.size[2] * sz_n,
            ],
            mode: self.mode.clone(),
        }
    }
    pub fn to_gltf_json(
        &self,
        yup: bool,
        meters_per_unit: f64,
        part: Option<&str>,
    ) -> serde_json::Value {
        let conv = |v: Vec3| -> [f64; 3] {
            if yup {
                [v.x, v.z, -v.y]
            } else {
                [v.x, v.y, v.z]
            }
        };
        let r = self.right();
        let mut obj = serde_json::json!({ "name": self.name, "origin": conv(self.origin * meters_per_unit),
                                          "right": conv(r), "up": conv(self.up), "normal": conv(self.normal),
                                          "size": [self.size[0] * meters_per_unit, self.size[1] * meters_per_unit,
                                                   self.size[2] * meters_per_unit] });
        if let Some(p) = part {
            obj["part"] = serde_json::json!(p);
        }
        if let Some(ref m) = self.mode {
            obj["mode"] = serde_json::json!(m);
        }
        obj
    }
}

/// A reference to an analytic surface.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub struct AnalyticSurfaceRef(pub u32);

/// A face of a polyhedral mesh.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Face {
    pub verts: SmallVec<[usize; 4]>,
    pub lineage: u64,
    pub op_id: u32,
    #[serde(default)]
    pub mat_id: u16,
    #[serde(default)]
    pub uvs: Vec<[f32; 2]>,
    #[serde(default)]
    pub colors: Vec<[f32; 4]>,
    #[serde(default)]
    pub surface: Option<AnalyticSurfaceRef>,
}

impl Face {
    pub fn new(verts: impl IntoIterator<Item = usize>) -> Self {
        Self {
            verts: verts.into_iter().collect(),
            lineage: 0,
            op_id: 0,
            mat_id: 0,
            uvs: Vec::new(),
            colors: Vec::new(),
            surface: None,
        }
    }
}

/// A polyhedral mesh with double‑precision vertices, persistent topological lineage,
/// and semantic face tags.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PolyMesh {
    pub verts: Vec<Vec3>,
    pub faces: Vec<Face>,
    #[serde(default)]
    pub materials: Vec<Material>,
    #[serde(default)]
    pub smooth_angle_deg: Option<f64>,
    #[serde(default)]
    pub weighted_normals: bool,
    #[serde(default)]
    pub pivot: Option<Pivot>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub render_meta: Option<Box<MeshRenderMeta>>,
    #[serde(default)]
    pub surfaces: Vec<AnalyticSurface>,
    #[serde(skip)]
    pub si_cert: Option<u128>,
    #[serde(skip)]
    pub manifold_cert: Option<u128>,
}

impl PolyMesh {
    pub fn new(verts: Vec<Vec3>, faces: Vec<Face>) -> Self {
        Self {
            verts,
            faces,
            ..Self::default()
        }
    }

    pub fn translate(&mut self, delta: Vec3) {
        for v in &mut self.verts {
            *v += delta;
        }
    }

    pub fn scale(&mut self, factor: Vec3) {
        for v in &mut self.verts {
            v.x *= factor.x;
            v.y *= factor.y;
            v.z *= factor.z;
        }
    }

    pub fn mirror_axis(&mut self, axis: usize) {
        for v in &mut self.verts {
            match axis {
                0 => v.x = -v.x,
                1 => v.y = -v.y,
                _ => v.z = -v.z,
            }
        }
        for f in &mut self.faces {
            f.verts.reverse();
        }
    }

    pub fn rotate_axis(&mut self, axis: usize, angle_deg: f64) {
        let (sin, cos) = angle_deg.to_radians().sin_cos();
        for v in &mut self.verts {
            let (x, y, z) = (v.x, v.y, v.z);
            match axis {
                0 => {
                    v.y = y * cos - z * sin;
                    v.z = y * sin + z * cos;
                }
                1 => {
                    v.x = x * cos + z * sin;
                    v.z = -x * sin + z * cos;
                }
                _ => {
                    v.x = x * cos - y * sin;
                    v.y = x * sin + y * cos;
                }
            }
        }
    }

    pub fn array_linear(&mut self, count: usize, spacing: Vec3) {
        if count <= 1 {
            return;
        }
        let base_verts = self.verts.clone();
        let base_faces = self.faces.clone();
        for k in 1..count {
            let offset = spacing * (k as f64);
            let vert_base = self.verts.len();
            for v in &base_verts {
                self.verts.push(*v + offset);
            }
            for f in &base_faces {
                let mut nf = f.clone();
                for vi in &mut nf.verts {
                    *vi += vert_base;
                }
                nf.lineage = nf.lineage.wrapping_add(k as u64);
                self.faces.push(nf);
            }
        }
    }

    pub fn boolean(
        &self,
        other: &PolyMesh,
        op: BoolOp,
        op_id: u32,
    ) -> PolyMesh {
        boolean::boolean_mesh(self, other, op, op_id)
    }
}

/// Rendering‑metadata attached to a mesh.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct MeshRenderMeta {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tangent_mode: Option<TangentMode>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub decal_anchors: Vec<DecalAnchor>,
}

/// Tangent‑frame generation policy.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub enum TangentMode {
    Mikk,
    Radial { origin: Vec3, axis: Vec3 },
}

/// An analytic surface descriptor emitted by a mesh.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum AnalyticSurface {
    Plane {
        origin: Vec3,
        normal: Vec3,
    },
    Cylinder {
        origin: Vec3,
        axis: Vec3,
        radius: f64,
    },
    Cone {
        origin: Vec3,
        axis: Vec3,
        radius: f64,
    },
    Sphere {
        origin: Vec3,
        radius: f64,
    },
    Torus {
        origin: Vec3,
        axis: Vec3,
        major_radius: f64,
        minor_radius: f64,
    },
}

/// Union / Difference / Intersection Boolean operation.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum BoolOp {
    Union,
    Difference,
    Intersection,
}

/// A selector over mesh faces.
#[derive(Clone, PartialEq, Debug)]
pub enum FaceSelector {
    All,
    Top,
    Bottom,
    Front,
    Back,
    Left,
    Right,
    Sides,
    Normal(Vec3, f64),
    Tag(String),
    Op(u32),
    MaxZ,
    MinZ,
    MX,
    MY,
    CoordGt(f64, usize),
    CoordLt(f64, usize),
    And(Box<FaceSelector>, Box<FaceSelector>),
    Or(Box<FaceSelector>, Box<FaceSelector>),
    Not(Box<FaceSelector>),
}

fn face_centroid(mesh: &PolyMesh, face: &Face) -> Vec3 {
    if face.verts.is_empty() {
        return Vec3::ZERO;
    }
    let mut sum = Vec3::ZERO;
    for &vi in &face.verts {
        sum += mesh.verts.get(vi).copied().unwrap_or(Vec3::ZERO);
    }
    sum / (face.verts.len() as f64)
}

fn component(v: Vec3, axis: usize) -> f64 {
    match axis {
        0 => v.x,
        1 => v.y,
        _ => v.z,
    }
}

fn intersect_indices(a: &[usize], b: &[usize]) -> Vec<usize> {
    let mut out: Vec<usize> =
        a.iter().copied().filter(|i| b.contains(i)).collect();
    out.sort_unstable();
    out
}

fn union_indices(a: &[usize], b: &[usize]) -> Vec<usize> {
    let mut out = a.to_vec();
    out.extend_from_slice(b);
    out.sort_unstable();
    out.dedup();
    out
}

/// Unit normal of the face at `face_index`.
pub fn face_normal(mesh: &PolyMesh, face_index: usize) -> Vec3 {
    mesh.faces
        .get(face_index)
        .map(|f| unit_or_zero(face_area_normal(mesh, f)))
        .unwrap_or(Vec3::ZERO)
}

/// Select face indices matching `selector`.
pub fn select_faces(mesh: &PolyMesh, selector: &FaceSelector) -> Vec<usize> {
    let normals: Vec<Vec3> = mesh
        .faces
        .iter()
        .map(|f| unit_or_zero(face_area_normal(mesh, f)))
        .collect();
    let centroids: Vec<Vec3> =
        mesh.faces.iter().map(|f| face_centroid(mesh, f)).collect();
    let by_normal = |dir: Vec3, min_dot: f64| -> Vec<usize> {
        (0..mesh.faces.len())
            .filter(|&i| normals[i].dot(dir) >= min_dot)
            .collect()
    };
    match selector {
        FaceSelector::All => (0..mesh.faces.len()).collect(),
        FaceSelector::Top => by_normal(Vec3::Z, 0.9),
        FaceSelector::Bottom => by_normal(-Vec3::Z, 0.9),
        FaceSelector::Front => by_normal(-Vec3::Y, 0.9),
        FaceSelector::Back => by_normal(Vec3::Y, 0.9),
        FaceSelector::Left => by_normal(-Vec3::X, 0.9),
        FaceSelector::Right => by_normal(Vec3::X, 0.9),
        FaceSelector::Sides => (0..mesh.faces.len())
            .filter(|&i| normals[i].z.abs() <= 0.1)
            .collect(),
        FaceSelector::Normal(n, tol) => {
            let dir = unit_or_zero(*n);
            if dir.len_sq() <= 1e-24 {
                Vec::new()
            } else {
                by_normal(dir, *tol)
            }
        }
        FaceSelector::Op(op) => (0..mesh.faces.len())
            .filter(|&i| mesh.faces[i].op_id == *op)
            .collect(),
        FaceSelector::Tag(_) => Vec::new(),
        FaceSelector::MaxZ => {
            let max = centroids
                .iter()
                .map(|c| c.z)
                .fold(f64::NEG_INFINITY, f64::max);
            (0..mesh.faces.len())
                .filter(|&i| (centroids[i].z - max).abs() <= 1e-9)
                .collect()
        }
        FaceSelector::MinZ => {
            let min =
                centroids.iter().map(|c| c.z).fold(f64::INFINITY, f64::min);
            (0..mesh.faces.len())
                .filter(|&i| (centroids[i].z - min).abs() <= 1e-9)
                .collect()
        }
        FaceSelector::MX => {
            let max = centroids
                .iter()
                .map(|c| c.x)
                .fold(f64::NEG_INFINITY, f64::max);
            (0..mesh.faces.len())
                .filter(|&i| (centroids[i].x - max).abs() <= 1e-9)
                .collect()
        }
        FaceSelector::MY => {
            let max = centroids
                .iter()
                .map(|c| c.y)
                .fold(f64::NEG_INFINITY, f64::max);
            (0..mesh.faces.len())
                .filter(|&i| (centroids[i].y - max).abs() <= 1e-9)
                .collect()
        }
        FaceSelector::CoordGt(v, axis) => (0..mesh.faces.len())
            .filter(|&i| component(centroids[i], *axis) > *v)
            .collect(),
        FaceSelector::CoordLt(v, axis) => (0..mesh.faces.len())
            .filter(|&i| component(centroids[i], *axis) < *v)
            .collect(),
        FaceSelector::And(a, b) => {
            intersect_indices(&select_faces(mesh, a), &select_faces(mesh, b))
        }
        FaceSelector::Or(a, b) => {
            union_indices(&select_faces(mesh, a), &select_faces(mesh, b))
        }
        FaceSelector::Not(a) => {
            let excluded = select_faces(mesh, a);
            (0..mesh.faces.len())
                .filter(|i| !excluded.contains(i))
                .collect()
        }
    }
}

/// Axis-aligned bounds of the mesh, or `None` when it has no vertices.
pub fn mesh_bounds(mesh: &PolyMesh) -> Option<(Vec3, Vec3)> {
    let first = *mesh.verts.first()?;
    let mut min = first;
    let mut max = first;
    for v in &mesh.verts {
        min.x = min.x.min(v.x);
        min.y = min.y.min(v.y);
        min.z = min.z.min(v.z);
        max.x = max.x.max(v.x);
        max.y = max.y.max(v.y);
        max.z = max.z.max(v.z);
    }
    Some((min, max))
}

fn push_unique_point(hits: &mut Vec<Vec3>, pt: Vec3) {
    if !hits.iter().any(|h| (*h - pt).len_sq() <= 1e-18) {
        hits.push(pt);
    }
}

/// Intersect the mesh with the plane `coordinate(axis) == value`.
pub fn section_plane(
    mesh: &PolyMesh,
    axis: usize,
    value: f64,
) -> Vec<[Vec3; 2]> {
    const EPS: f64 = 1e-9;
    let mut segments: Vec<[Vec3; 2]> = Vec::new();
    for face in &mesh.faces {
        let verts = &face.verts;
        if verts.len() < 3 {
            continue;
        }
        for i in 1..verts.len() - 1 {
            let tri = [verts[0], verts[i], verts[i + 1]];
            let p = [
                mesh.verts.get(tri[0]).copied().unwrap_or(Vec3::ZERO),
                mesh.verts.get(tri[1]).copied().unwrap_or(Vec3::ZERO),
                mesh.verts.get(tri[2]).copied().unwrap_or(Vec3::ZERO),
            ];
            let d = [
                component(p[0], axis) - value,
                component(p[1], axis) - value,
                component(p[2], axis) - value,
            ];
            let mut hits: Vec<Vec3> = Vec::new();
            for (k, &da) in d.iter().enumerate() {
                let j = (k + 1) % 3;
                let db = d[j];
                if da.abs() <= EPS {
                    push_unique_point(&mut hits, p[k]);
                }
                if db.abs() <= EPS {
                    push_unique_point(&mut hits, p[j]);
                }
                if (da > EPS && db < -EPS) || (da < -EPS && db > EPS) {
                    let t = da / (da - db);
                    let pt = p[k] + (p[j] - p[k]) * t;
                    push_unique_point(&mut hits, pt);
                }
            }
            if hits.len() >= 2 {
                segments.push([hits[0], hits[1]]);
            }
        }
    }
    segments
}

fn unit_or_zero(v: Vec3) -> Vec3 {
    let len = v.len();
    if len > 1e-18 { v / len } else { Vec3::ZERO }
}

fn face_area_normal(mesh: &PolyMesh, face: &Face) -> Vec3 {
    let n = face.verts.len();
    if n < 3 {
        return Vec3::ZERO;
    }
    let mut acc = Vec3::ZERO;
    for i in 0..n {
        let a = mesh.verts.get(face.verts[i]).copied().unwrap_or(Vec3::ZERO);
        let b = mesh
            .verts
            .get(face.verts[(i + 1) % n])
            .copied()
            .unwrap_or(Vec3::ZERO);
        acc.x += (a.y - b.y) * (a.z + b.z);
        acc.y += (a.z - b.z) * (a.x + b.x);
        acc.z += (a.x - b.x) * (a.y + b.y);
    }
    acc
}

/// Compute per-corner shading normals (flat unless smoothing is enabled).
pub fn compute_corner_normals(mesh: &PolyMesh) -> Vec<Vec<Vec3>> {
    let face_normals: Vec<Vec3> = mesh
        .faces
        .iter()
        .map(|f| face_area_normal(mesh, f))
        .collect();
    let mut vertex_accum = vec![Vec3::ZERO; mesh.verts.len()];
    for (fi, face) in mesh.faces.iter().enumerate() {
        for &vi in &face.verts {
            if let Some(acc) = vertex_accum.get_mut(vi) {
                *acc += face_normals[fi];
            }
        }
    }
    let smooth_limit = mesh.smooth_angle_deg.map(|deg| deg.to_radians().cos());
    mesh.faces
        .iter()
        .enumerate()
        .map(|(fi, face)| {
            let face_n = unit_or_zero(face_normals[fi]);
            face.verts
                .iter()
                .map(|&vi| {
                    if let Some(limit) = smooth_limit {
                        let vn = unit_or_zero(vertex_accum[vi]);
                        if face_n.dot(vn) >= limit { vn } else { face_n }
                    } else {
                        face_n
                    }
                })
                .collect()
        })
        .collect()
}

/// Fan-triangulate the face at index `fi`.
pub fn triangulate_face(
    mesh: &PolyMesh,
    fi: usize,
) -> SmallVec<[[usize; 3]; 2]> {
    let mut tris = SmallVec::new();
    let Some(face) = mesh.faces.get(fi) else {
        return tris;
    };
    let v = &face.verts;
    if v.len() < 3 {
        return tris;
    }
    for i in 1..v.len() - 1 {
        tris.push([v[0], v[i], v[i + 1]]);
    }
    tris
}

/// Extrude the selected faces along `direction` by `depth`.
///
/// Boundary edges of the selected region become side walls; interior edges of
/// a contiguous face patch stay shared.
pub fn extrude_faces(
    mesh: &mut PolyMesh,
    face_indices: &[usize],
    direction: Vec3,
    depth: f64,
    op_id: u32,
) {
    if face_indices.is_empty() || depth.abs() <= 1e-12 {
        return;
    }
    let dir = unit_or_zero(direction);
    if dir.len_sq() <= 1e-24 {
        return;
    }
    let delta = dir * depth;

    let mut selected: Vec<usize> = face_indices
        .iter()
        .copied()
        .filter(|&i| i < mesh.faces.len())
        .collect();
    selected.sort_unstable();
    selected.dedup();
    if selected.is_empty() {
        return;
    }

    use std::collections::HashMap;
    let mut edge_count: HashMap<(usize, usize), usize> = HashMap::new();
    for &fi in &selected {
        let verts = &mesh.faces[fi].verts;
        let n = verts.len();
        for i in 0..n {
            let a = verts[i];
            let b = verts[(i + 1) % n];
            let key = if a <= b { (a, b) } else { (b, a) };
            *edge_count.entry(key).or_insert(0) += 1;
        }
    }

    let mut old_to_new: HashMap<usize, usize> = HashMap::new();
    for &fi in &selected {
        for &vi in &mesh.faces[fi].verts {
            if let std::collections::hash_map::Entry::Vacant(e) =
                old_to_new.entry(vi)
            {
                let base = mesh.verts.get(vi).copied().unwrap_or(Vec3::ZERO);
                let new_idx = mesh.verts.len();
                mesh.verts.push(base + delta);
                e.insert(new_idx);
            }
        }
    }

    let mut new_faces: Vec<Face> = Vec::new();
    for &fi in &selected {
        let face = &mesh.faces[fi];
        let mut top = face.clone();
        top.verts = face.verts.iter().map(|vi| old_to_new[vi]).collect();
        top.op_id = op_id;
        new_faces.push(top);
    }
    for &fi in &selected {
        let verts = mesh.faces[fi].verts.clone();
        let n = verts.len();
        for i in 0..n {
            let a = verts[i];
            let b = verts[(i + 1) % n];
            let key = if a <= b { (a, b) } else { (b, a) };
            if edge_count.get(&key) == Some(&1) {
                let mut side =
                    Face::new(vec![a, b, old_to_new[&b], old_to_new[&a]]);
                side.op_id = op_id;
                new_faces.push(side);
            }
        }
    }

    let mut kept: Vec<Face> = Vec::with_capacity(mesh.faces.len());
    for (i, face) in mesh.faces.iter().enumerate() {
        if !selected.contains(&i) {
            kept.push(face.clone());
        }
    }
    kept.extend(new_faces);
    mesh.faces = kept;
}

/// Bevel selected faces by insetting each face in-plane and adding a flat
/// chamfer ring along its boundary edges.
pub fn bevel_faces(
    mesh: &mut PolyMesh,
    face_indices: &[usize],
    width: f64,
    op_id: u32,
) {
    if width <= 1e-12 || face_indices.is_empty() {
        return;
    }
    let mut selected: Vec<usize> = face_indices
        .iter()
        .copied()
        .filter(|&i| i < mesh.faces.len())
        .collect();
    selected.sort_unstable();
    selected.dedup();
    if selected.is_empty() {
        return;
    }

    let orig_faces = mesh.faces.clone();
    let mut new_faces: Vec<Face> = Vec::new();
    for &fi in &selected {
        let face = &orig_faces[fi];
        let n = face.verts.len();
        if n < 3 {
            continue;
        }
        let centroid = face_centroid(mesh, face);
        let area = face_area_normal(mesh, face).len() * 0.5;
        let mut perimeter = 0.0;
        for i in 0..n {
            let a =
                mesh.verts.get(face.verts[i]).copied().unwrap_or(Vec3::ZERO);
            let b = mesh
                .verts
                .get(face.verts[(i + 1) % n])
                .copied()
                .unwrap_or(Vec3::ZERO);
            perimeter += (b - a).len();
        }
        let inradius = if perimeter > 1e-12 {
            2.0 * area / perimeter
        } else {
            0.0
        };
        if inradius <= 1e-12 {
            continue;
        }
        let factor = (1.0 - width / inradius).clamp(0.1, 0.99);
        let mut inset_idx: Vec<usize> = Vec::with_capacity(n);
        for &vi in &face.verts {
            let v = mesh.verts.get(vi).copied().unwrap_or(Vec3::ZERO);
            let p = centroid + (v - centroid) * factor;
            let idx = mesh.verts.len();
            mesh.verts.push(p);
            inset_idx.push(idx);
        }

        let mut inset_face = face.clone();
        inset_face.verts = inset_idx.iter().copied().collect();
        inset_face.op_id = op_id;
        new_faces.push(inset_face);

        for i in 0..n {
            let j = (i + 1) % n;
            let a = face.verts[i];
            let b = face.verts[j];
            let mut quad = Face::new(vec![a, b, inset_idx[j], inset_idx[i]]);
            quad.op_id = op_id;
            new_faces.push(quad);
        }
    }

    let mut kept: Vec<Face> = Vec::with_capacity(mesh.faces.len());
    for (i, face) in mesh.faces.iter().enumerate() {
        if !selected.contains(&i) {
            kept.push(face.clone());
        }
    }
    kept.extend(new_faces);
    mesh.faces = kept;
}

/// Solidify a mesh by adding an inner shell offset by `thickness`.
pub fn solidify_mesh(
    mesh: &mut PolyMesh,
    thickness: f64,
    _open_top: bool,
    op_id: u32,
) {
    if thickness.abs() <= 1e-12
        || mesh.faces.is_empty()
        || mesh.verts.is_empty()
    {
        return;
    }
    let vert_count = mesh.verts.len();
    let mut accum = vec![Vec3::ZERO; vert_count];
    for face in &mesh.faces {
        let n = face_area_normal(mesh, face);
        for &vi in &face.verts {
            if let Some(a) = accum.get_mut(vi) {
                *a += n;
            }
        }
    }
    let mut inner = Vec::with_capacity(vert_count);
    for (vi, acc) in accum.iter().enumerate() {
        let vn = unit_or_zero(*acc);
        inner.push(mesh.verts[vi] - vn * thickness);
    }
    mesh.verts.extend(inner);

    use std::collections::HashMap;
    let mut edge_count: HashMap<(usize, usize), usize> = HashMap::new();
    let mut edge_order: HashMap<(usize, usize), (usize, usize)> =
        HashMap::new();
    for face in &mesh.faces {
        let n = face.verts.len();
        for i in 0..n {
            let a = face.verts[i];
            let b = face.verts[(i + 1) % n];
            let key = if a <= b { (a, b) } else { (b, a) };
            *edge_count.entry(key).or_insert(0) += 1;
            edge_order.entry(key).or_insert((a, b));
        }
    }

    let mut new_faces: Vec<Face> = Vec::new();
    for face in &mesh.faces {
        let mut f = face.clone();
        f.verts = face.verts.iter().map(|&vi| vi + vert_count).collect();
        f.verts.reverse();
        f.op_id = op_id;
        new_faces.push(f);
    }
    for (key, count) in &edge_count {
        if *count == 1 {
            let (a, b) = edge_order[key];
            let mut rim = Face::new(vec![a, a + vert_count, b + vert_count, b]);
            rim.op_id = op_id;
            new_faces.push(rim);
        }
    }
    mesh.faces.extend(new_faces);
}

/// Mirror a mesh across an arbitrary plane.
pub fn mirror_mesh(
    mesh: &mut PolyMesh,
    plane_normal: Vec3,
    plane_origin: Vec3,
    op_id: u32,
) {
    let n = unit_or_zero(plane_normal);
    if n.len_sq() <= 1e-24 {
        return;
    }
    for v in &mut mesh.verts {
        let distance = (*v - plane_origin).dot(n);
        *v -= n * (2.0 * distance);
    }
    for face in &mut mesh.faces {
        face.verts.reverse();
        face.op_id = op_id;
    }
}

/// Append `count - 1` linear copies of the mesh spaced by `spacing`.
pub fn array_transform(
    mesh: &mut PolyMesh,
    count: usize,
    spacing: Vec3,
    op_id: u32,
) {
    let existing = mesh.faces.len();
    mesh.array_linear(count, spacing);
    for face in mesh.faces.iter_mut().skip(existing) {
        face.op_id = op_id;
    }
}

/// Check mesh invariants (finite vertices, valid faces, closed manifold edges).
pub fn lint_mesh(mesh: &PolyMesh) -> Vec<scene::LintFinding> {
    use std::collections::HashMap;
    let mut findings = Vec::new();
    for (i, v) in mesh.verts.iter().enumerate() {
        if !v.is_finite() {
            findings.push(scene::LintFinding {
                severity: scene::LintSeverity::Error,
                message: format!("vertex {i} is not finite"),
                location: None,
            });
        }
    }
    let mut edge_count: HashMap<(usize, usize), usize> = HashMap::new();
    for (fi, face) in mesh.faces.iter().enumerate() {
        if face.verts.len() < 3 {
            findings.push(scene::LintFinding {
                severity: scene::LintSeverity::Error,
                message: format!("face {fi} has fewer than 3 vertices"),
                location: None,
            });
            continue;
        }
        for &vi in &face.verts {
            if vi >= mesh.verts.len() {
                findings.push(scene::LintFinding {
                    severity: scene::LintSeverity::Error,
                    message: format!(
                        "face {fi} references missing vertex {vi}"
                    ),
                    location: None,
                });
            }
        }
        let n = face.verts.len();
        for k in 0..n {
            let a = face.verts[k];
            let b = face.verts[(k + 1) % n];
            let key = if a <= b { (a, b) } else { (b, a) };
            *edge_count.entry(key).or_insert(0) += 1;
        }
    }
    let boundary = edge_count.values().filter(|&&c| c == 1).count();
    let non_manifold = edge_count.values().filter(|&&c| c > 2).count();
    if boundary > 0 {
        findings.push(scene::LintFinding {
            severity: scene::LintSeverity::Warning,
            message: format!("{boundary} boundary edge(s) found"),
            location: None,
        });
    }
    if non_manifold > 0 {
        findings.push(scene::LintFinding {
            severity: scene::LintSeverity::Error,
            message: format!("{non_manifold} non-manifold edge(s) found"),
            location: None,
        });
    }
    findings
}

/// Unit enum for model units (metre by default).
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Unit {
    Micrometer,
    Millimeter,
    Centimeter,
    Meter,
    Kilometer,
}

/// Export settings for GLB / OBJ / STL / 3MF.
#[derive(Clone, Debug)]
pub struct ExportSettings {
    pub yup: bool,
    pub meters_per_unit: f64,
    pub selector: Option<FaceSelector>,
    pub embed_textures: bool,
    pub quantize_position: u8,
}

impl Default for ExportSettings {
    fn default() -> Self {
        Self {
            yup: false,
            meters_per_unit: 1.0,
            selector: None,
            embed_textures: false,
            quantize_position: 0,
        }
    }
}

/// High‑level scene graph with transactional state, checkpoint/undo, and invariant checking.
pub mod scene {
    use crate::{FaceSelector, PolyMesh};

    /// A cached part extracted from a scene.
    #[derive(Clone)]
    pub struct CachedPart {
        pub mesh: PolyMesh,
        pub selector: Option<FaceSelector>,
    }

    /// Checkpoint / undo snapshot.
    #[derive(Clone)]
    pub struct Checkpoint {
        pub parts: Vec<CachedPart>,
        pub observations: Vec<Observation>,
    }

    /// An observation (~100 tokens) summarizing scene state.
    #[derive(Clone)]
    pub struct Observation {
        pub kind: ObservationKind,
        pub detail: String,
    }

    #[derive(Clone, PartialEq, Eq)]
    pub enum ObservationKind {
        Ok,
        Warn,
        Err,
    }

    /// Transactional scene state machine.
    #[derive(Clone)]
    pub struct Scene {
        parts: std::collections::HashMap<u64, CachedPart>,
        checkpoints: Vec<Checkpoint>,
        observation: Observation,
    }
    impl Default for Scene {
        fn default() -> Self {
            Self::new()
        }
    }
    impl Scene {
        pub fn new() -> Self {
            Self {
                parts: std::collections::HashMap::new(),
                checkpoints: Vec::new(),
                observation: Observation {
                    kind: ObservationKind::Ok,
                    detail: String::new(),
                },
            }
        }
        pub fn set_part(&mut self, id: u64, part: PolyMesh) {
            self.parts.insert(
                id,
                CachedPart {
                    mesh: part,
                    selector: None,
                },
            );
        }
        pub fn get_part(&self, id: u64) -> Option<&PolyMesh> {
            self.parts.get(&id).map(|c| &c.mesh)
        }
        pub fn remove_part(&mut self, id: u64) {
            self.parts.remove(&id);
        }
        pub fn checkpoint(&mut self) -> Checkpoint {
            let parts: Vec<CachedPart> = self
                .parts
                .values()
                .map(|c| CachedPart {
                    mesh: c.mesh.clone(),
                    selector: c.selector.clone(),
                })
                .collect();
            let obs = self.observation.clone();
            let ck = Checkpoint {
                parts,
                observations: vec![obs],
            };
            self.checkpoints.push(ck.clone());
            ck
        }
        pub fn rollback(&mut self) {
            if let Some(last) = self.checkpoints.pop() {
                self.parts.clear();
                for cp in last.parts {
                    self.parts.insert(cp.mesh.verts.len() as u64, cp);
                }
                self.observation =
                    last.observations.into_iter().next().unwrap_or(
                        Observation {
                            kind: ObservationKind::Ok,
                            detail: String::new(),
                        },
                    );
            }
        }
        pub fn observe(&mut self, kind: ObservationKind, detail: String) {
            self.observation = Observation { kind, detail };
        }
        pub fn invariants(&self) -> Vec<LintFinding> {
            let mut out = Vec::new();
            for (&id, part) in &self.parts {
                for finding in crate::lint_mesh(&part.mesh) {
                    out.push(LintFinding {
                        severity: finding.severity,
                        message: format!("part {id}: {}", finding.message),
                        location: finding.location,
                    });
                }
            }
            out
        }
    }
    /// Lint finding reported by the scene invariant checker.
    #[derive(Clone, Debug)]
    pub struct LintFinding {
        pub severity: LintSeverity,
        pub message: String,
        pub location: Option<(u64, String)>,
    }
    #[derive(Clone, PartialEq, Eq, Debug)]
    pub enum LintSeverity {
        Info,
        Warning,
        Error,
    }
}
/// Transactional scene with undo/redo, checkpoint, and invariant checking.
pub use self::scene::Scene;

/// Export a mesh as GLB bytes.
pub fn write_glb_bytes(mesh: &PolyMesh, settings: &ExportSettings) -> Vec<u8> {
    export::glb_bytes(mesh, settings)
}
/// Export a mesh as OBJ bytes.
pub fn write_obj_bytes(mesh: &PolyMesh, settings: &ExportSettings) -> Vec<u8> {
    export::obj_bytes(mesh, settings)
}
/// Export a mesh as STL (binary) bytes.
pub fn write_stl_bytes(mesh: &PolyMesh, settings: &ExportSettings) -> Vec<u8> {
    export::stl_binary_bytes(mesh, settings)
}
/// Export a mesh as 3MF bytes.
pub fn write_3mf_bytes(mesh: &PolyMesh, settings: &ExportSettings) -> Vec<u8> {
    export::three_mf_bytes(mesh, settings)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn box_primitive_has_expected_counts() {
        let mesh = primitives::box_mesh(2.0, 4.0, 6.0);
        assert_eq!(mesh.verts.len(), 8);
        assert_eq!(mesh.faces.len(), 6);
        assert_eq!(mesh.verts[0], Vec3::new(-1.0, -2.0, -3.0));
        assert_eq!(mesh.verts[6], Vec3::new(1.0, 2.0, 3.0));
    }

    #[test]
    fn cylinder_and_sphere_primitives_build() {
        let cyl = primitives::cylinder_mesh(1.0, 2.0, 8);
        assert_eq!(cyl.verts.len(), 16);
        assert_eq!(cyl.faces.len(), 10);

        let sphere = primitives::sphere_mesh(1.0, 8, 4);
        assert_eq!(sphere.faces.len(), 8 + 8 * 2 + 8);
    }

    #[test]
    fn transforms_move_and_mirror() {
        let mut mesh = primitives::box_mesh(2.0, 2.0, 2.0);
        mesh.translate(Vec3::new(1.0, 2.0, 3.0));
        assert!(mesh.verts.contains(&Vec3::new(0.0, 1.0, 2.0)));
        mesh.mirror_axis(0);
        assert!(mesh.verts.contains(&Vec3::new(0.0, 1.0, 2.0)));
    }

    #[test]
    fn linear_array_duplicates_mesh() {
        let mut mesh = primitives::box_mesh(1.0, 1.0, 2.0);
        mesh.array_linear(3, Vec3::new(2.0, 0.0, 0.0));
        assert_eq!(mesh.verts.len(), 24);
        assert_eq!(mesh.faces.len(), 18);
    }

    #[test]
    fn triangulate_face_fans_polygon() {
        let mesh = primitives::box_mesh(1.0, 1.0, 1.0);
        let tris = triangulate_face(&mesh, 0);
        assert_eq!(tris.len(), 2);
        assert_eq!(tris[0][0], mesh.faces[0].verts[0]);
    }

    #[test]
    fn corner_normals_are_unit_length() {
        let mesh = primitives::box_mesh(2.0, 2.0, 2.0);
        let normals = compute_corner_normals(&mesh);
        assert_eq!(normals.len(), mesh.faces.len());
        for (fi, face_normals) in normals.iter().enumerate() {
            assert_eq!(face_normals.len(), mesh.faces[fi].verts.len());
            for n in face_normals {
                assert!((n.len() - 1.0).abs() < 1e-9);
            }
        }
    }

    #[test]
    fn extrude_top_face_extends_box() {
        let mut mesh = primitives::box_mesh(2.0, 2.0, 2.0);
        let faces_before = mesh.faces.len();
        extrude_faces(&mut mesh, &[1], Vec3::new(0.0, 0.0, 1.0), 2.0, 7);
        assert_eq!(mesh.faces.len(), faces_before - 1 + 1 + 4);
        assert!(mesh.verts.len() == 12);
        assert!(mesh.faces.iter().any(|f| f.op_id == 7));
        assert!(mesh.verts.iter().any(|v| v.z > 2.0));
    }

    #[test]
    fn mirror_mesh_reflects_across_plane() {
        let mut mesh = primitives::box_mesh(2.0, 2.0, 2.0);
        mirror_mesh(
            &mut mesh,
            Vec3::new(0.0, 0.0, 1.0),
            Vec3::new(0.0, 0.0, 1.0),
            5,
        );
        assert!(mesh.verts.iter().any(|v| (v.z - 3.0).abs() < 1e-9));
        assert!(mesh.verts.iter().all(|v| v.z >= 1.0 - 1e-9));
        assert!(mesh.faces.iter().all(|f| f.op_id == 5));
    }

    #[test]
    fn array_transform_tags_new_faces() {
        let mut mesh = primitives::box_mesh(1.0, 1.0, 1.0);
        array_transform(&mut mesh, 2, Vec3::new(3.0, 0.0, 0.0), 9);
        assert_eq!(mesh.faces.len(), 12);
        assert_eq!(mesh.faces.iter().filter(|f| f.op_id == 9).count(), 6);
    }

    #[test]
    fn lint_closed_box_is_clean() {
        let mesh = primitives::box_mesh(1.0, 1.0, 1.0);
        assert!(lint_mesh(&mesh).is_empty());
    }

    #[test]
    fn lint_detects_open_surface() {
        let mut mesh = primitives::box_mesh(1.0, 1.0, 1.0);
        mesh.faces.pop();
        let findings = lint_mesh(&mesh);
        assert!(findings.iter().any(|f| f.message.contains("boundary")));
    }

    #[test]
    fn selectors_find_box_faces() {
        let mesh = primitives::box_mesh(2.0, 2.0, 2.0);
        assert_eq!(select_faces(&mesh, &FaceSelector::All).len(), 6);
        assert_eq!(select_faces(&mesh, &FaceSelector::Top).len(), 1);
        assert_eq!(select_faces(&mesh, &FaceSelector::Bottom).len(), 1);
        assert_eq!(select_faces(&mesh, &FaceSelector::Sides).len(), 4);
        let top = select_faces(&mesh, &FaceSelector::Top);
        assert!(face_normal(&mesh, top[0]).dot(Vec3::Z) > 0.9);
    }

    #[test]
    fn selector_combinators_and_coords() {
        let mesh = primitives::box_mesh(2.0, 2.0, 2.0);
        let top_or_bottom = FaceSelector::Or(
            Box::new(FaceSelector::Top),
            Box::new(FaceSelector::Bottom),
        );
        assert_eq!(select_faces(&mesh, &top_or_bottom).len(), 2);
        let not_top = FaceSelector::Not(Box::new(FaceSelector::Top));
        assert_eq!(select_faces(&mesh, &not_top).len(), 5);
        let upper = select_faces(&mesh, &FaceSelector::CoordGt(0.0, 2));
        assert_eq!(upper.len(), 1);
    }

    #[test]
    fn solidify_open_quad_produces_closed_shell() {
        let verts = vec![
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(1.0, 0.0, 0.0),
            Vec3::new(1.0, 1.0, 0.0),
            Vec3::new(0.0, 1.0, 0.0),
        ];
        let mut mesh = PolyMesh::new(verts, vec![Face::new(vec![0, 1, 2, 3])]);
        solidify_mesh(&mut mesh, 0.2, false, 11);
        assert_eq!(mesh.verts.len(), 8);
        assert_eq!(mesh.faces.len(), 6);
        assert!(mesh.verts.iter().any(|v| (v.z + 0.2).abs() < 1e-9));
        assert!(lint_mesh(&mesh).is_empty());
    }

    #[test]
    fn bevel_top_face_of_box_chamfers_edges() {
        let mut mesh = primitives::box_mesh(2.0, 2.0, 2.0);
        let top = select_faces(&mesh, &FaceSelector::Top);
        assert_eq!(top.len(), 1);
        bevel_faces(&mut mesh, &top, 0.2, 12);
        assert_eq!(mesh.verts.len(), 12);
        assert_eq!(mesh.faces.len(), 10);
        assert!(
            mesh.verts
                .iter()
                .any(|v| (v.x + 0.8).abs() < 1e-9 && (v.z - 1.0).abs() < 1e-9)
        );
        assert!(lint_mesh(&mesh).is_empty());
        assert!((mesh_volume(&mesh) - 8.0).abs() < 1e-6);
    }

    #[test]
    fn bounds_and_section_plane() {
        let mesh = primitives::box_mesh(2.0, 4.0, 6.0);
        let (min, max) = mesh_bounds(&mesh).unwrap();
        assert_eq!(min, Vec3::new(-1.0, -2.0, -3.0));
        assert_eq!(max, Vec3::new(1.0, 2.0, 3.0));

        let segments = section_plane(&mesh, 2, 0.0);
        assert!(!segments.is_empty());
        for seg in &segments {
            assert!((seg[0].z).abs() < 1e-9);
            assert!((seg[1].z).abs() < 1e-9);
        }
        assert!(mesh_bounds(&PolyMesh::default()).is_none());
    }

    #[test]
    fn rotate_axis_rotates_about_origin() {
        let mut mesh = primitives::box_mesh(4.0, 1.0, 2.0);
        mesh.rotate_axis(1, 90.0);
        assert_eq!(mesh.verts.len(), 8);
        let (min, max) = mesh_bounds(&mesh).unwrap();
        assert!((min.x + 1.0).abs() < 1e-9);
        assert!((max.x - 1.0).abs() < 1e-9);
        assert!((min.z + 2.0).abs() < 1e-9);
        assert!((max.z - 2.0).abs() < 1e-9);
    }
}
