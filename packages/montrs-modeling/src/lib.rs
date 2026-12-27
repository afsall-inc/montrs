//! `montrs-modeling` — polyhedral B‑Rep mesh, primitives, and modeling operations (Apache‑2.0 / MIT).
//!
//! This crate provides the foundational data types and operation stubs that
//! Montrs‑3D will depend on. Full algorithms will be added incrementally.

use serde::{Deserialize, Serialize};
use smallvec::SmallVec;

pub mod primitives;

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

/// Core modeling operations (stubs – full impls added later).
pub fn compute_corner_normals(_mesh: &PolyMesh) -> Vec<Vec<Vec3>> {
    unimplemented!()
}
pub fn triangulate_face(
    _mesh: &PolyMesh,
    _fi: usize,
) -> SmallVec<[[usize; 3]; 2]> {
    unimplemented!()
}
pub fn extrude_faces(
    _mesh: &mut PolyMesh,
    _face_indices: &[usize],
    _direction: Vec3,
    _depth: f64,
    _op_id: u32,
) {
    unimplemented!()
}
pub fn bevel_faces(
    _mesh: &mut PolyMesh,
    _face_indices: &[usize],
    _width: f64,
    _op_id: u32,
) {
    unimplemented!()
}
pub fn solidify_mesh(
    _mesh: &mut PolyMesh,
    _thickness: f64,
    _open_top: bool,
    _op_id: u32,
) {
    unimplemented!()
}
pub fn mirror_mesh(
    _mesh: &mut PolyMesh,
    _plane_normal: Vec3,
    _plane_origin: Vec3,
    _op_id: u32,
) {
    unimplemented!()
}
pub fn array_transform(
    _mesh: &mut PolyMesh,
    _count: usize,
    _spacing: Vec3,
    _op_id: u32,
) {
    unimplemented!()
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
            unimplemented!()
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

/// Export a mesh as GLB bytes (stub).
pub fn write_glb_bytes(
    _mesh: &PolyMesh,
    _settings: &ExportSettings,
) -> Vec<u8> {
    unimplemented!("write glb bytes")
}
/// Export a mesh as OBJ bytes (stub).
pub fn write_obj_bytes(
    _mesh: &PolyMesh,
    _settings: &ExportSettings,
) -> Vec<u8> {
    unimplemented!("write obj bytes")
}
/// Export a mesh as STL (binary) bytes (stub).
pub fn write_stl_bytes(
    _mesh: &PolyMesh,
    _settings: &ExportSettings,
) -> Vec<u8> {
    unimplemented!("write stl bytes")
}
/// Export a mesh as 3MF bytes (stub).
pub fn write_3mf_bytes(
    _mesh: &PolyMesh,
    _settings: &ExportSettings,
) -> Vec<u8> {
    unimplemented!("write 3mf bytes")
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
}
