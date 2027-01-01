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

//! A named material library.
//!
//! [`MaterialLibrary`] owns the materials of a scene, assigns their
//! identifiers and keeps a name index. Iteration is by ascending identifier,
//! so a library always enumerates in the same order.

use super::{Material, MaterialError, MaterialId};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Storage for the materials of one scene.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct MaterialLibrary {
    materials: BTreeMap<MaterialId, Material>,
    names: BTreeMap<String, MaterialId>,
    next_id: u32,
}

impl MaterialLibrary {
    /// An empty library.
    pub fn new() -> Self {
        Self::default()
    }

    /// Number of materials.
    pub fn len(&self) -> usize {
        self.materials.len()
    }

    /// `true` when the library holds no material.
    pub fn is_empty(&self) -> bool {
        self.materials.is_empty()
    }

    /// Highest identifier ever handed out, plus one.
    pub fn next_id(&self) -> u32 {
        self.next_id
    }

    /// `true` when `id` refers to a material.
    pub fn contains(&self, id: MaterialId) -> bool {
        self.materials.contains_key(&id)
    }

    /// The material behind `id`.
    pub fn get(&self, id: MaterialId) -> Option<&Material> {
        self.materials.get(&id)
    }

    /// Mutable access to the material behind `id`.
    ///
    /// Renaming through this reference can break the name index; call
    /// [`MaterialLibrary::validate`] afterwards or use
    /// [`MaterialLibrary::rename`].
    pub fn get_mut(&mut self, id: MaterialId) -> Option<&mut Material> {
        self.materials.get_mut(&id)
    }

    /// The material behind `id`, or [`MaterialError::UnknownMaterial`].
    pub fn material(&self, id: MaterialId) -> Result<&Material, MaterialError> {
        self.materials
            .get(&id)
            .ok_or(MaterialError::UnknownMaterial(id))
    }

    /// Look a material up by name.
    pub fn by_name(&self, name: &str) -> Option<MaterialId> {
        self.names.get(name).copied()
    }

    /// Materials in ascending id order.
    pub fn iter(&self) -> impl Iterator<Item = (MaterialId, &Material)> {
        self.materials.iter().map(|(id, material)| (*id, material))
    }

    /// Material identifiers in ascending order.
    pub fn ids(&self) -> Vec<MaterialId> {
        self.materials.keys().copied().collect()
    }

    /// Insert a material and return its id.
    ///
    /// The material is validated first. A non-empty name must be unique;
    /// empty names are not indexed.
    pub fn insert(
        &mut self,
        material: Material,
    ) -> Result<MaterialId, MaterialError> {
        material.validate()?;
        if !material.name.is_empty() && self.names.contains_key(&material.name)
        {
            return Err(MaterialError::DuplicateName(material.name.clone()));
        }
        if self.next_id == u32::MAX {
            return Err(MaterialError::IdSpaceExhausted);
        }
        let id = MaterialId(self.next_id);
        self.next_id += 1;
        if !material.name.is_empty() {
            self.names.insert(material.name.clone(), id);
        }
        self.materials.insert(id, material);
        Ok(id)
    }

    /// Insert the neutral default material.
    pub fn insert_default(&mut self) -> Result<MaterialId, MaterialError> {
        self.insert(Material::new("default"))
    }

    /// Rename a material, keeping the name index consistent.
    pub fn rename(
        &mut self,
        id: MaterialId,
        name: impl Into<String>,
    ) -> Result<(), MaterialError> {
        let name = name.into();
        if !name.is_empty() && self.names.contains_key(&name) {
            return Err(MaterialError::DuplicateName(name));
        }
        let material = self.material(id)?;
        let old = material.name.clone();
        self.materials
            .get_mut(&id)
            .ok_or(MaterialError::UnknownMaterial(id))?
            .name = name.clone();
        if !old.is_empty() {
            self.names.remove(&old);
        }
        if !name.is_empty() {
            self.names.insert(name, id);
        }
        Ok(())
    }

    /// Remove a material and return it.
    pub fn remove(
        &mut self,
        id: MaterialId,
    ) -> Result<Material, MaterialError> {
        let material = self
            .materials
            .remove(&id)
            .ok_or(MaterialError::UnknownMaterial(id))?;
        if !material.name.is_empty() {
            self.names.remove(&material.name);
        }
        Ok(material)
    }

    /// Check every material and the consistency of the name index.
    pub fn validate(&self) -> Result<(), MaterialError> {
        let mut names = BTreeMap::new();
        for (id, material) in &self.materials {
            material.validate()?;
            if material.name.is_empty() {
                continue;
            }
            if names.insert(material.name.clone(), *id).is_some() {
                return Err(MaterialError::DuplicateName(
                    material.name.clone(),
                ));
            }
            if self.names.get(&material.name) != Some(id) {
                return Err(MaterialError::UnknownMaterial(*id));
            }
        }
        if names.len() != self.names.len() {
            return Err(MaterialError::UnknownMaterial(MaterialId(u32::MAX)));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        material::{MaskBinding, MaskSlot},
        texture::TextureId,
    };
    use montrs_math::Rgb;

    #[test]
    fn ids_are_monotonic_and_never_reused() {
        let mut library = MaterialLibrary::new();
        let a = library.insert(Material::new("a")).unwrap();
        let b = library.insert(Material::new("b")).unwrap();
        assert!(b.0 > a.0);
        library.remove(a).unwrap();
        let c = library.insert(Material::new("c")).unwrap();
        assert!(c.0 > b.0);
        assert!(!library.contains(a));
        assert_eq!(library.by_name("a"), None);
        assert_eq!(library.len(), 2);
    }

    #[test]
    fn duplicate_names_are_rejected() {
        let mut library = MaterialLibrary::new();
        library.insert(Material::new("steel")).unwrap();
        assert_eq!(
            library.insert(Material::new("steel")),
            Err(MaterialError::DuplicateName("steel".into()))
        );
        // Empty names are not indexed, so they never collide.
        library.insert(Material::new("")).unwrap();
        library.insert(Material::new("")).unwrap();
        library.validate().unwrap();
    }

    #[test]
    fn insert_validates_the_material() {
        let mut library = MaterialLibrary::new();
        let mut bad = Material::new("bad");
        bad.base_metalness = 4.0;
        assert!(matches!(
            library.insert(bad),
            Err(MaterialError::OutOfRange { .. })
        ));
        assert!(library.is_empty());
    }

    #[test]
    fn rename_keeps_the_index_consistent() {
        let mut library = MaterialLibrary::new();
        let id = library.insert(Material::new("old")).unwrap();
        library.rename(id, "new").unwrap();
        assert_eq!(library.by_name("old"), None);
        assert_eq!(library.by_name("new"), Some(id));
        library.validate().unwrap();
        assert_eq!(
            library.rename(id, "new"),
            Err(MaterialError::DuplicateName("new".into()))
        );
        assert_eq!(
            library.rename(MaterialId(99), "x"),
            Err(MaterialError::UnknownMaterial(MaterialId(99)))
        );
    }

    #[test]
    fn unknown_materials_are_reported() {
        let library = MaterialLibrary::new();
        assert_eq!(
            library.material(MaterialId(0)),
            Err(MaterialError::UnknownMaterial(MaterialId(0)))
        );
        assert!(library.ids().is_empty());
    }

    #[test]
    fn iteration_is_ascending_and_deterministic() {
        let mut library = MaterialLibrary::new();
        for name in ["c", "a", "b"] {
            library
                .insert(Material::with_base_color(name, Rgb::WHITE))
                .unwrap();
        }
        let ids = library.ids();
        assert!(ids.windows(2).all(|w| w[0] < w[1]));
        let names: Vec<&str> =
            library.iter().map(|(_, m)| m.name.as_str()).collect();
        assert_eq!(names, vec!["c", "a", "b"]);
    }

    #[test]
    fn validate_detects_a_broken_name_index() {
        let mut library = MaterialLibrary::new();
        let id = library.insert(Material::new("steel")).unwrap();
        library.get_mut(id).unwrap().name = "iron".into();
        assert!(library.validate().is_err());
    }

    #[test]
    fn materials_survive_a_serde_roundtrip() {
        let mut library = MaterialLibrary::new();
        let mut material =
            Material::metal("gold", Rgb::new(1.0, 0.8, 0.3), 0.25);
        material.set_mask(MaskSlot::Alpha, MaskBinding::new(TextureId(4)));
        library.insert(material).unwrap();
        library.insert_default().unwrap();
        let json = serde_json::to_string(&library).unwrap();
        let back: MaterialLibrary = serde_json::from_str(&json).unwrap();
        assert_eq!(back, library);
        back.validate().unwrap();
    }
}
