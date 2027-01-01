// بِسْمِ اللَّهِ الرَّحْمَنِ الرَّحِيم
// This file is part of montrs.
// Copyright (C) 2026-Present Afsall Inc.
// SPDX-License-Identifier: Apache-2.0 OR MIT
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
// http://www.apache.org/licenses/LICENSE-2.0
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.
// Alternatively, this file is available under the MIT License:
// Permission is hereby granted, free of charge, to any person obtaining a copy
// of this software and associated documentation files (the "Software"), to deal
// in the Software without restriction, including without limitation the rights
// to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
// copies of the Software, and to permit persons to whom the Software is
// furnished to do so, subject to the following conditions:
// The above copyright notice and this permission notice shall be included in all
// copies or substantial portions of the Software.
// THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
// IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
// FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
// AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
// LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
// OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
// SOFTWARE.

//! The scene: one owned container for the node graph and every asset it
//! references.
//!
//! A [`Scene`] ties together [`NodeArena`] with the meshes, materials,
//! textures, cameras, lights, skins and animation clips those nodes use.
//! Identifiers are assigned monotonically per asset kind and are never
//! reused, so an id stays meaningful for the lifetime of the scene even
//! after the asset it named was removed.
//!
//! Everything iterates deterministically: assets by ascending id, nodes in
//! pre-order (roots ascending, children in attachment order).
//!
//! ```
//! use montrs_math::Vec3;
//! use montrs_scene::{material::Material, mesh::Mesh, scene::Scene};
//!
//! let mut scene = Scene::new();
//! let material = scene.add_material(Material::new("steel")).unwrap();
//! let mesh = scene
//!     .add_mesh(
//!         Mesh::triangles(
//!             "tri",
//!             vec![
//!                 Vec3::zero(),
//!                 Vec3::new(1.0, 0.0, 0.0),
//!                 Vec3::new(0.0, 1.0, 0.0),
//!             ],
//!             vec![0, 1, 2],
//!             Some(material),
//!         )
//!         .unwrap(),
//!     )
//!     .unwrap();
//! let node = scene.nodes_mut().insert_default("root").unwrap();
//! scene.set_mesh(node, Some(mesh)).unwrap();
//! scene.validate().unwrap();
//! ```

use crate::{
    camera::{Camera, CameraError, CameraId},
    light::{Light, LightError, LightId, LightKind},
    material::{Material, MaterialError, MaterialId, MaterialLibrary},
    mesh::{Bounds, Mesh, MeshError, MeshId},
    node::{FlattenedNode, NodeArena, NodeAttachments, NodeError, NodeId},
    rig::{AnimationClip, ClipId, RigError, Skin, SkinId},
    texture::{Texture, TextureError, TextureId},
};
use montrs_math::{DMat4, DVec3};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Errors produced by the scene container.
#[derive(Clone, Debug, PartialEq, thiserror::Error)]
pub enum SceneError {
    /// The node graph rejected an operation.
    #[error("scene graph error: {0}")]
    Node(#[from] NodeError),
    /// A mesh is invalid.
    #[error("mesh error: {0}")]
    Mesh(#[from] MeshError),
    /// A material is invalid.
    #[error("material error: {0}")]
    Material(#[from] MaterialError),
    /// A texture is invalid.
    #[error("texture error: {0}")]
    Texture(#[from] TextureError),
    /// A camera is invalid.
    #[error("camera error: {0}")]
    Camera(#[from] CameraError),
    /// A light is invalid.
    #[error("light error: {0}")]
    Light(#[from] LightError),
    /// A skin or animation clip is invalid.
    #[error("rig error: {0}")]
    Rig(#[from] RigError),
    /// The id does not refer to a mesh of this scene.
    #[error("mesh {0:?} does not exist")]
    UnknownMesh(MeshId),
    /// The id does not refer to a texture of this scene.
    #[error("texture {0:?} does not exist")]
    UnknownTexture(TextureId),
    /// The id does not refer to a camera of this scene.
    #[error("camera {0:?} does not exist")]
    UnknownCamera(CameraId),
    /// The id does not refer to a light of this scene.
    #[error("light {0:?} does not exist")]
    UnknownLight(LightId),
    /// The id does not refer to a skin of this scene.
    #[error("skin {0:?} does not exist")]
    UnknownSkin(SkinId),
    /// The id does not refer to an animation clip of this scene.
    #[error("clip {0:?} does not exist")]
    UnknownClip(ClipId),
    /// The id does not refer to a material of this scene.
    #[error("material {0:?} does not exist")]
    UnknownMaterial(MaterialId),
    /// An asset or node still references the id, so it cannot be removed.
    #[error("{kind} {id} is still referenced by the scene")]
    StillReferenced {
        /// What kind of asset is referenced.
        kind: &'static str,
        /// The referenced id, formatted for display.
        id: String,
    },
    /// The scene ran out of identifiers for one asset kind.
    #[error("identifier space for {0} is exhausted")]
    IdSpaceExhausted(&'static str),
}

/// World-space axis-aligned bounds in double precision.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct WorldBounds {
    /// Minimum corner.
    pub min: DVec3,
    /// Maximum corner.
    pub max: DVec3,
}

impl WorldBounds {
    /// Centre of the box.
    pub fn center(&self) -> DVec3 {
        (self.min + self.max) * 0.5
    }

    /// Size of the box on every axis.
    pub fn extents(&self) -> DVec3 {
        self.max - self.min
    }

    /// `true` when the box is finite and ordered.
    pub fn is_valid(&self) -> bool {
        self.min.is_finite()
            && self.max.is_finite()
            && self.min.x <= self.max.x
            && self.min.y <= self.max.y
            && self.min.z <= self.max.z
    }

    fn union(&self, other: &WorldBounds) -> WorldBounds {
        WorldBounds {
            min: DVec3::new(
                self.min.x.min(other.min.x),
                self.min.y.min(other.min.y),
                self.min.z.min(other.min.z),
            ),
            max: DVec3::new(
                self.max.x.max(other.max.x),
                self.max.y.max(other.max.y),
                self.max.z.max(other.max.z),
            ),
        }
    }

    /// The same box as single-precision [`Bounds`].
    pub fn to_bounds(&self) -> Bounds {
        Bounds {
            min: montrs_math::Vec3::new(
                self.min.x as f32,
                self.min.y as f32,
                self.min.z as f32,
            ),
            max: montrs_math::Vec3::new(
                self.max.x as f32,
                self.max.y as f32,
                self.max.z as f32,
            ),
        }
    }
}

/// Monotonic, never-reusing storage for one asset kind.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Table<T> {
    items: BTreeMap<u32, T>,
    next: u32,
}

impl<T> Default for Table<T> {
    fn default() -> Self {
        Self {
            items: BTreeMap::new(),
            next: 0,
        }
    }
}

impl<T> Table<T> {
    fn insert(
        &mut self,
        kind: &'static str,
        value: T,
    ) -> Result<u32, SceneError> {
        if self.next == u32::MAX {
            return Err(SceneError::IdSpaceExhausted(kind));
        }
        let id = self.next;
        self.next += 1;
        self.items.insert(id, value);
        Ok(id)
    }
}

macro_rules! asset_accessors {
    (
        $field:ident, $id:ident, $value:ty, $unknown:ident,
        $get:ident, $get_mut:ident, $remove:ident, $iter:ident, $ids:ident, $contains:ident,
        $noun:literal
    ) => {
        #[doc = concat!("The ", $noun, " behind `id`, or [`SceneError::", stringify!($unknown), "`].")]
        pub fn $get(&self, id: $id) -> Result<&$value, SceneError> {
            self.$field
                .items
                .get(&id.0)
                .ok_or(SceneError::$unknown(id))
        }

        #[doc = concat!("Mutable access to the ", $noun, " behind `id`.")]
        ///
        /// The value is not re-validated; call [`Scene::validate`] after
        /// mutating it.
        pub fn $get_mut(&mut self, id: $id) -> Result<&mut $value, SceneError> {
            self.$field
                .items
                .get_mut(&id.0)
                .ok_or(SceneError::$unknown(id))
        }

        #[doc = concat!("Every ", $noun, " in ascending id order.")]
        pub fn $iter(&self) -> impl Iterator<Item = ($id, &$value)> {
            self.$field.items.iter().map(|(id, value)| ($id(*id), value))
        }

        #[doc = concat!("Identifiers of every ", $noun, ", ascending.")]
        pub fn $ids(&self) -> Vec<$id> {
            self.$field.items.keys().map(|id| $id(*id)).collect()
        }

        #[doc = concat!("`true` when `id` refers to a ", $noun, " of this scene.")]
        pub fn $contains(&self, id: $id) -> bool {
            self.$field.items.contains_key(&id.0)
        }

        #[doc = concat!("Remove the ", $noun, " behind `id` and return it.")]
        ///
        /// Returns [`SceneError::StillReferenced`] when a node or another
        /// asset still uses it.
        pub fn $remove(&mut self, id: $id) -> Result<$value, SceneError> {
            self.$field
                .items
                .remove(&id.0)
                .ok_or(SceneError::$unknown(id))
        }
    };
}

/// A scene: the node graph plus every asset it references.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Scene {
    nodes: NodeArena,
    meshes: Table<Mesh>,
    textures: Table<Texture>,
    cameras: Table<Camera>,
    lights: Table<Light>,
    skins: Table<Skin>,
    clips: Table<AnimationClip>,
    materials: MaterialLibrary,
}

impl Scene {
    /// An empty scene.
    pub fn new() -> Self {
        Self::default()
    }

    /// The node graph.
    pub fn nodes(&self) -> &NodeArena {
        &self.nodes
    }

    /// Mutable access to the node graph.
    ///
    /// Attachment edits made through the arena are not checked here; call
    /// [`Scene::validate`] to verify every reference.
    pub fn nodes_mut(&mut self) -> &mut NodeArena {
        &mut self.nodes
    }

    /// The material library.
    pub fn materials(&self) -> &MaterialLibrary {
        &self.materials
    }

    /// Mutable access to the material library.
    pub fn materials_mut(&mut self) -> &mut MaterialLibrary {
        &mut self.materials
    }

    /// Add a validated mesh and return its id.
    pub fn add_mesh(&mut self, mesh: Mesh) -> Result<MeshId, SceneError> {
        mesh.validate()?;
        Ok(MeshId(self.meshes.insert("mesh", mesh)?))
    }

    /// Add a validated texture and return its id.
    pub fn add_texture(
        &mut self,
        texture: Texture,
    ) -> Result<TextureId, SceneError> {
        texture.validate()?;
        Ok(TextureId(self.textures.insert("texture", texture)?))
    }

    /// Add a validated camera and return its id.
    pub fn add_camera(
        &mut self,
        camera: Camera,
    ) -> Result<CameraId, SceneError> {
        camera.validate()?;
        Ok(CameraId(self.cameras.insert("camera", camera)?))
    }

    /// Add a validated light and return its id.
    pub fn add_light(&mut self, light: Light) -> Result<LightId, SceneError> {
        light.validate()?;
        Ok(LightId(self.lights.insert("light", light)?))
    }

    /// Add a validated skin and return its id.
    pub fn add_skin(&mut self, skin: Skin) -> Result<SkinId, SceneError> {
        skin.validate(&self.nodes)?;
        Ok(SkinId(self.skins.insert("skin", skin)?))
    }

    /// Add a validated animation clip and return its id.
    pub fn add_clip(
        &mut self,
        clip: AnimationClip,
    ) -> Result<ClipId, SceneError> {
        clip.validate()?;
        Ok(ClipId(self.clips.insert("clip", clip)?))
    }

    /// Add a validated material and return its id.
    pub fn add_material(
        &mut self,
        material: Material,
    ) -> Result<MaterialId, SceneError> {
        Ok(self.materials.insert(material)?)
    }

    asset_accessors!(
        meshes,
        MeshId,
        Mesh,
        UnknownMesh,
        mesh,
        mesh_mut,
        remove_mesh,
        meshes,
        mesh_ids,
        contains_mesh,
        "mesh"
    );
    asset_accessors!(
        textures,
        TextureId,
        Texture,
        UnknownTexture,
        texture,
        texture_mut,
        remove_texture,
        textures,
        texture_ids,
        contains_texture,
        "texture"
    );
    asset_accessors!(
        cameras,
        CameraId,
        Camera,
        UnknownCamera,
        camera,
        camera_mut,
        remove_camera,
        cameras,
        camera_ids,
        contains_camera,
        "camera"
    );
    asset_accessors!(
        lights,
        LightId,
        Light,
        UnknownLight,
        light,
        light_mut,
        remove_light,
        lights,
        light_ids,
        contains_light,
        "light"
    );
    asset_accessors!(
        skins,
        SkinId,
        Skin,
        UnknownSkin,
        skin,
        skin_mut,
        remove_skin,
        skins,
        skin_ids,
        contains_skin,
        "skin"
    );
    asset_accessors!(
        clips,
        ClipId,
        AnimationClip,
        UnknownClip,
        clip,
        clip_mut,
        remove_clip,
        clips,
        clip_ids,
        contains_clip,
        "animation clip"
    );

    /// Replace the attachments of `node`.
    pub fn set_attachments(
        &mut self,
        node: NodeId,
        attachments: NodeAttachments,
    ) -> Result<(), SceneError> {
        self.nodes.node(node)?;
        if let Some(slot) = self.nodes.get_mut(node) {
            slot.attachments = attachments;
        }
        Ok(())
    }

    /// Attach a mesh to `node` (or detach it with `None`).
    pub fn set_mesh(
        &mut self,
        node: NodeId,
        mesh: Option<MeshId>,
    ) -> Result<(), SceneError> {
        if let Some(id) = mesh {
            self.mesh(id)?;
        }
        let mut attachments = self.nodes.node(node)?.attachments.clone();
        attachments.mesh = mesh;
        self.set_attachments(node, attachments)
    }

    /// Attach a camera to `node` (or detach it with `None`).
    pub fn set_camera(
        &mut self,
        node: NodeId,
        camera: Option<CameraId>,
    ) -> Result<(), SceneError> {
        if let Some(id) = camera {
            self.camera(id)?;
        }
        let mut attachments = self.nodes.node(node)?.attachments.clone();
        attachments.camera = camera;
        self.set_attachments(node, attachments)
    }

    /// Attach a light to `node` (or detach it with `None`).
    pub fn set_light(
        &mut self,
        node: NodeId,
        light: Option<LightId>,
    ) -> Result<(), SceneError> {
        if let Some(id) = light {
            self.light(id)?;
        }
        let mut attachments = self.nodes.node(node)?.attachments.clone();
        attachments.light = light;
        self.set_attachments(node, attachments)
    }

    /// Attach a skin to `node` (or detach it with `None`).
    pub fn set_skin(
        &mut self,
        node: NodeId,
        skin: Option<SkinId>,
    ) -> Result<(), SceneError> {
        if let Some(id) = skin {
            self.skin(id)?;
        }
        let mut attachments = self.nodes.node(node)?.attachments.clone();
        attachments.skin = skin;
        self.set_attachments(node, attachments)
    }

    /// Override the material of every primitive drawn at `node`.
    pub fn set_material(
        &mut self,
        node: NodeId,
        material: Option<MaterialId>,
    ) -> Result<(), SceneError> {
        if let Some(id) = material {
            self.materials.material(id)?;
        }
        let mut attachments = self.nodes.node(node)?.attachments.clone();
        attachments.material = material;
        self.set_attachments(node, attachments)
    }

    /// Every node in pre-order with its depth and world matrix.
    pub fn flatten(&self) -> Result<Vec<FlattenedNode>, SceneError> {
        Ok(self.nodes.flatten()?)
    }

    /// World matrices of every node, keyed by id.
    pub fn world_matrices(
        &self,
    ) -> Result<BTreeMap<NodeId, DMat4>, SceneError> {
        Ok(self.nodes.world_matrices()?)
    }

    /// World-space bounds of every visible mesh node.
    ///
    /// The eight corners of each mesh's local bounds are transformed by the
    /// node's world matrix, so the result is a conservative box. Returns
    /// `None` when no visible node carries a mesh with usable bounds.
    pub fn world_bounds(&self) -> Option<WorldBounds> {
        let mut out: Option<WorldBounds> = None;
        for flat in self.nodes.flatten().ok()? {
            let node = self.nodes.get(flat.id)?;
            if !self.is_effectively_visible(flat.id) {
                continue;
            }
            let Some(mesh_id) = node.attachments.mesh else {
                continue;
            };
            let Some(bounds) =
                self.meshes.items.get(&mesh_id.0).and_then(Mesh::bounds)
            else {
                continue;
            };
            let mut world = WorldBounds {
                min: DVec3::new(f64::MAX, f64::MAX, f64::MAX),
                max: DVec3::new(f64::MIN, f64::MIN, f64::MIN),
            };
            for corner in corners(&bounds) {
                let point = flat.world.transform_point(DVec3::new(
                    f64::from(corner.x),
                    f64::from(corner.y),
                    f64::from(corner.z),
                ));
                world.min = DVec3::new(
                    world.min.x.min(point.x),
                    world.min.y.min(point.y),
                    world.min.z.min(point.z),
                );
                world.max = DVec3::new(
                    world.max.x.max(point.x),
                    world.max.y.max(point.y),
                    world.max.z.max(point.z),
                );
            }
            out = Some(match out {
                Some(existing) => existing.union(&world),
                None => world,
            });
        }
        out
    }

    /// `true` when `id` and every ancestor are visible.
    fn is_effectively_visible(&self, id: NodeId) -> bool {
        let node_visible = |node: NodeId| {
            self.nodes.get(node).is_some_and(|node| node.visible)
        };
        node_visible(id)
            && self
                .nodes
                .ancestors(id)
                .is_ok_and(|ancestors| ancestors.into_iter().all(node_visible))
    }

    /// Check every asset and every reference between them.
    ///
    /// This validates the node graph, each asset on its own, and the
    /// cross-references: node attachments, mesh group materials, material
    /// textures, light environment textures, skin joints, skin weights
    /// against joint counts and clip tracks against live nodes.
    pub fn validate(&self) -> Result<(), SceneError> {
        self.nodes.validate()?;
        self.materials.validate()?;
        for mesh in self.meshes.items.values() {
            mesh.validate()?;
            for group in &mesh.groups {
                if let Some(material) = group.material {
                    self.materials.material(material)?;
                }
            }
        }
        for texture in self.textures.items.values() {
            texture.validate()?;
        }
        for camera in self.cameras.items.values() {
            camera.validate()?;
        }
        for light in self.lights.items.values() {
            light.validate()?;
            if let LightKind::Environment {
                texture: Some(id), ..
            } = light.kind
            {
                self.texture(id)?;
            }
        }
        for (_, material) in self.materials.iter() {
            for texture in material.referenced_textures() {
                self.texture(texture)?;
            }
        }
        for skin in self.skins.items.values() {
            skin.validate(&self.nodes)?;
        }
        for clip in self.clips.items.values() {
            clip.validate()?;
            for track in &clip.tracks {
                self.nodes.node(track.node)?;
            }
        }
        for (_, node) in self.nodes.iter() {
            let attachments = &node.attachments;
            if let Some(mesh) = attachments.mesh {
                self.mesh(mesh)?;
            }
            if let Some(material) = attachments.material {
                self.materials.material(material)?;
            }
            if let Some(camera) = attachments.camera {
                self.camera(camera)?;
            }
            if let Some(light) = attachments.light {
                self.light(light)?;
            }
            if let Some(skin_id) = attachments.skin {
                let skin = self.skin(skin_id)?;
                if let Some(mesh_id) = attachments.mesh
                    && let Some(weights) = &self.mesh(mesh_id)?.skin
                {
                    weights.validate(skin.joint_count())?;
                }
            }
        }
        Ok(())
    }

    /// Remove an asset only when nothing references it.
    fn ensure_unreferenced(
        &self,
        kind: &'static str,
        id: String,
        used: bool,
    ) -> Result<(), SceneError> {
        if used {
            return Err(SceneError::StillReferenced { kind, id });
        }
        Ok(())
    }

    /// Remove a mesh, refusing while a node still draws it.
    pub fn remove_unused_mesh(
        &mut self,
        id: MeshId,
    ) -> Result<Mesh, SceneError> {
        let used = self
            .nodes
            .iter()
            .any(|(_, node)| node.attachments.mesh == Some(id));
        self.ensure_unreferenced("mesh", format!("{id:?}"), used)?;
        self.remove_mesh(id)
    }

    /// Remove a camera, refusing while a node still looks through it.
    pub fn remove_unused_camera(
        &mut self,
        id: CameraId,
    ) -> Result<Camera, SceneError> {
        let used = self
            .nodes
            .iter()
            .any(|(_, node)| node.attachments.camera == Some(id));
        self.ensure_unreferenced("camera", format!("{id:?}"), used)?;
        self.remove_camera(id)
    }

    /// Remove a light, refusing while a node still emits it.
    pub fn remove_unused_light(
        &mut self,
        id: LightId,
    ) -> Result<Light, SceneError> {
        let used = self
            .nodes
            .iter()
            .any(|(_, node)| node.attachments.light == Some(id));
        self.ensure_unreferenced("light", format!("{id:?}"), used)?;
        self.remove_light(id)
    }

    /// Remove a skin, refusing while a node still uses it.
    pub fn remove_unused_skin(
        &mut self,
        id: SkinId,
    ) -> Result<Skin, SceneError> {
        let used = self
            .nodes
            .iter()
            .any(|(_, node)| node.attachments.skin == Some(id));
        self.ensure_unreferenced("skin", format!("{id:?}"), used)?;
        self.remove_skin(id)
    }

    /// Remove a texture, refusing while a material or light still samples it.
    pub fn remove_unused_texture(
        &mut self,
        id: TextureId,
    ) -> Result<Texture, SceneError> {
        let used_by_material = self
            .materials
            .iter()
            .any(|(_, material)| material.referenced_textures().contains(&id));
        let used_by_light = self.lights.items.values().any(|light| {
            matches!(
                light.kind,
                LightKind::Environment {
                    texture: Some(texture),
                    ..
                } if texture == id
            )
        });
        self.ensure_unreferenced(
            "texture",
            format!("{id:?}"),
            used_by_material || used_by_light,
        )?;
        self.remove_texture(id)
    }

    /// Remove a material, refusing while a mesh group or node still uses it.
    pub fn remove_unused_material(
        &mut self,
        id: MaterialId,
    ) -> Result<Material, SceneError> {
        let used_by_mesh = self.meshes.items.values().any(|mesh| {
            mesh.groups.iter().any(|group| group.material == Some(id))
        });
        let used_by_node = self
            .nodes
            .iter()
            .any(|(_, node)| node.attachments.material == Some(id));
        self.ensure_unreferenced(
            "material",
            format!("{id:?}"),
            used_by_mesh || used_by_node,
        )?;
        self.materials.remove(id).map_err(SceneError::from)
    }
}

fn corners(bounds: &Bounds) -> [montrs_math::Vec3; 8] {
    let (min, max) = (bounds.min, bounds.max);
    [
        min,
        montrs_math::Vec3::new(max.x, min.y, min.z),
        montrs_math::Vec3::new(min.x, max.y, min.z),
        montrs_math::Vec3::new(max.x, max.y, min.z),
        montrs_math::Vec3::new(min.x, min.y, max.z),
        montrs_math::Vec3::new(max.x, min.y, max.z),
        montrs_math::Vec3::new(min.x, max.y, max.z),
        max,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        light::Light,
        mesh::Topology,
        rig::{Joint, SkinWeights, Track, TrackPath, TrackValue},
        texture::{ColorSpace, Pixels},
    };
    use montrs_math::{DTransform, DVec3, Nanos, Rgb, Vec3};

    fn triangle(material: Option<MaterialId>) -> Mesh {
        Mesh::triangles(
            "tri",
            vec![
                Vec3::new(0.0, 0.0, 0.0),
                Vec3::new(1.0, 0.0, 0.0),
                Vec3::new(0.0, 1.0, 0.0),
            ],
            vec![0, 1, 2],
            material,
        )
        .unwrap()
    }

    fn scene() -> (Scene, NodeId) {
        let mut scene = Scene::new();
        let root = scene.nodes_mut().insert_default("root").unwrap();
        (scene, root)
    }

    #[test]
    fn ids_are_monotonic_and_never_reused() {
        let (mut scene, _) = scene();
        let a = scene.add_mesh(triangle(None)).unwrap();
        let b = scene.add_mesh(triangle(None)).unwrap();
        assert!(b.0 > a.0);
        scene.remove_mesh(a).unwrap();
        let c = scene.add_mesh(triangle(None)).unwrap();
        assert!(c.0 > b.0);
        assert!(!scene.contains_mesh(a));
        assert_eq!(scene.mesh_ids(), vec![b, c]);
        assert_eq!(scene.mesh(a), Err(SceneError::UnknownMesh(a)));
    }

    #[test]
    fn invalid_assets_are_refused_on_insert() {
        let (mut scene, _) = scene();
        let mut mesh = triangle(None);
        mesh.indices[0] = 7;
        assert!(matches!(scene.add_mesh(mesh), Err(SceneError::Mesh(_))));
        let bad_texture = Texture {
            name: "bad".into(),
            width: 0,
            height: 1,
            channels: 4,
            color_space: ColorSpace::Linear,
            pixels: Pixels::F32(Vec::new()),
            sampler: Default::default(),
        };
        assert!(matches!(
            scene.add_texture(bad_texture),
            Err(SceneError::Texture(_))
        ));
        let mut material = Material::new("bad");
        material.base_roughness = 4.0;
        assert!(matches!(
            scene.add_material(material),
            Err(SceneError::Material(_))
        ));
        assert!(scene.mesh_ids().is_empty());
        assert!(scene.texture_ids().is_empty());
    }

    #[test]
    fn attachments_are_checked_against_the_assets() {
        let (mut scene, root) = scene();
        assert_eq!(
            scene.set_mesh(root, Some(MeshId(9))),
            Err(SceneError::UnknownMesh(MeshId(9)))
        );
        assert_eq!(
            scene.set_camera(root, Some(CameraId(3))),
            Err(SceneError::UnknownCamera(CameraId(3)))
        );
        assert_eq!(
            scene.set_light(root, Some(LightId(3))),
            Err(SceneError::UnknownLight(LightId(3)))
        );
        assert_eq!(
            scene.set_skin(root, Some(SkinId(3))),
            Err(SceneError::UnknownSkin(SkinId(3)))
        );
        assert!(scene.set_material(root, Some(MaterialId(3))).is_err());
        assert_eq!(
            scene.set_mesh(NodeId(42), None),
            Err(SceneError::Node(NodeError::UnknownNode(NodeId(42))))
        );
    }

    #[test]
    fn validate_catches_dangling_references() {
        let (mut scene, root) = scene();
        let mesh = scene.add_mesh(triangle(None)).unwrap();
        scene.set_mesh(root, Some(mesh)).unwrap();
        scene.validate().unwrap();

        scene.nodes_mut().get_mut(root).unwrap().attachments.camera =
            Some(CameraId(7));
        assert_eq!(
            scene.validate(),
            Err(SceneError::UnknownCamera(CameraId(7)))
        );
    }

    #[test]
    fn validate_checks_material_textures_and_mesh_materials() {
        let (mut scene, _) = scene();
        let texture = scene
            .add_texture(Texture::solid(
                "t",
                montrs_math::Rgba::new(1.0, 1.0, 1.0, 1.0),
            ))
            .unwrap();
        let mut material = Material::new("m");
        material.set_mask(
            crate::material::MaskSlot::Alpha,
            crate::material::MaskBinding::new(texture),
        );
        let material_id = scene.add_material(material).unwrap();
        scene.add_mesh(triangle(Some(material_id))).unwrap();
        scene.validate().unwrap();

        scene.remove_texture(texture).unwrap();
        assert_eq!(scene.validate(), Err(SceneError::UnknownTexture(texture)));
    }

    #[test]
    fn skins_and_clips_are_validated() {
        let (mut scene, root) = scene();
        let mut skin = Skin::new("rig");
        skin.joints.push(Joint {
            node: root,
            inverse_bind: DMat4::identity(),
        });
        let skin_id = scene.add_skin(skin).unwrap();
        let mut mesh = triangle(None);
        let mut weights = SkinWeights::zeroed(3);
        for slot in &mut weights.weights {
            slot[0] = 1.0;
        }
        mesh.skin = Some(weights);
        let mesh_id = scene.add_mesh(mesh).unwrap();
        scene.set_mesh(root, Some(mesh_id)).unwrap();
        scene.set_skin(root, Some(skin_id)).unwrap();
        scene.validate().unwrap();

        let mut clip = AnimationClip::new("idle");
        clip.tracks.push(Track::linear(
            root,
            TrackPath::Translation,
            vec![crate::rig::Keyframe::new(
                Nanos::ZERO,
                TrackValue::Vector(DVec3::zero()),
            )],
        ));
        scene.add_clip(clip).unwrap();
        scene.validate().unwrap();

        // A skin whose joint is not a live node is refused up front.
        let mut broken = Skin::new("broken");
        broken.joints.push(Joint {
            node: NodeId(99),
            inverse_bind: DMat4::identity(),
        });
        assert!(matches!(scene.add_skin(broken), Err(SceneError::Rig(_))));
    }

    #[test]
    fn world_bounds_follow_the_hierarchy() {
        let (mut scene, root) = scene();
        let mesh = scene.add_mesh(triangle(None)).unwrap();
        scene.set_mesh(root, Some(mesh)).unwrap();
        let bounds = scene.world_bounds().unwrap();
        assert_eq!(bounds.min, DVec3::new(0.0, 0.0, 0.0));
        assert_eq!(bounds.max, DVec3::new(1.0, 1.0, 0.0));

        let child = scene.nodes_mut().insert_default("child").unwrap();
        scene.nodes_mut().set_parent(child, Some(root)).unwrap();
        scene
            .nodes_mut()
            .set_local(
                root,
                DTransform {
                    translation: DVec3::new(10.0, 0.0, 0.0),
                    ..DTransform::identity()
                },
            )
            .unwrap();
        scene.set_mesh(child, Some(mesh)).unwrap();
        let bounds = scene.world_bounds().unwrap();
        assert_eq!(bounds.min.x, 10.0);
        assert_eq!(bounds.max.x, 11.0);
        assert!(bounds.is_valid());
        assert_eq!(bounds.to_bounds().min.x, 10.0);

        scene.nodes_mut().get_mut(root).unwrap().visible = false;
        assert!(scene.world_bounds().is_none());
        assert_eq!(Scene::new().world_bounds(), None);
    }

    #[test]
    fn unused_removal_protects_referenced_assets() {
        let (mut scene, root) = scene();
        let texture = scene
            .add_texture(Texture::solid(
                "t",
                montrs_math::Rgba::new(1.0, 1.0, 1.0, 1.0),
            ))
            .unwrap();
        let mut material = Material::new("m");
        material.set_texture(
            crate::material::TextureSlot::BaseColor,
            crate::material::TextureBinding::new(texture),
        );
        let material_id = scene.add_material(material).unwrap();
        let mesh = scene.add_mesh(triangle(Some(material_id))).unwrap();
        scene.set_mesh(root, Some(mesh)).unwrap();
        let camera = scene.add_camera(Camera::new("cam")).unwrap();
        scene.set_camera(root, Some(camera)).unwrap();
        let light = scene
            .add_light(Light::environment("sky", Some(texture)))
            .unwrap();
        scene.set_light(root, Some(light)).unwrap();

        assert!(matches!(
            scene.remove_unused_mesh(mesh),
            Err(SceneError::StillReferenced { kind: "mesh", .. })
        ));
        assert!(matches!(
            scene.remove_unused_camera(camera),
            Err(SceneError::StillReferenced { kind: "camera", .. })
        ));
        assert!(matches!(
            scene.remove_unused_light(light),
            Err(SceneError::StillReferenced { kind: "light", .. })
        ));
        assert!(matches!(
            scene.remove_unused_texture(texture),
            Err(SceneError::StillReferenced {
                kind: "texture",
                ..
            })
        ));
        assert!(matches!(
            scene.remove_unused_material(material_id),
            Err(SceneError::StillReferenced {
                kind: "material",
                ..
            })
        ));

        scene
            .set_attachments(root, NodeAttachments::default())
            .unwrap();
        scene.remove_unused_light(light).unwrap();
        scene.remove_unused_camera(camera).unwrap();
        scene.remove_unused_mesh(mesh).unwrap();
        scene.remove_unused_material(material_id).unwrap();
        scene.remove_unused_texture(texture).unwrap();
    }

    #[test]
    fn non_triangle_groups_and_flattening_work() {
        let (mut scene, root) = scene();
        let mut mesh = Mesh::new("lines");
        mesh.positions = vec![Vec3::zero(), Vec3::new(1.0, 0.0, 0.0)];
        mesh.add_group(Topology::Lines, &[0, 1], None).unwrap();
        let mesh_id = scene.add_mesh(mesh).unwrap();
        scene.set_mesh(root, Some(mesh_id)).unwrap();
        let child = scene.nodes_mut().insert_default("child").unwrap();
        scene.nodes_mut().set_parent(child, Some(root)).unwrap();
        let flat = scene.flatten().unwrap();
        assert_eq!(flat.len(), 2);
        assert_eq!(flat[0].id, root);
        assert_eq!(flat[1].id, child);
        assert_eq!(scene.world_matrices().unwrap().len(), 2);
        scene.validate().unwrap();
    }

    #[test]
    fn scenes_roundtrip_through_serde() {
        let (mut scene, root) = scene();
        let material = scene
            .add_material(Material::with_base_color("m", Rgb::WHITE))
            .unwrap();
        let mesh = scene.add_mesh(triangle(Some(material))).unwrap();
        scene.set_mesh(root, Some(mesh)).unwrap();
        scene
            .add_light(
                Light::point("p", 0.1).with_color(Rgb::new(1.0, 0.5, 0.25)),
            )
            .unwrap();
        let json = serde_json::to_string(&scene).unwrap();
        let back: Scene = serde_json::from_str(&json).unwrap();
        assert_eq!(back, scene);
        back.validate().unwrap();
    }
}
