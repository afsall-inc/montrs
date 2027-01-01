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

//! Tailoring helpers shared by both cloth solvers: stitched seams between
//! vertex chains and displacement fields that sculpt wrinkles and pleats
//! into a rest pose.
//!
//! Everything here is a pure function of its inputs, so a tailored garment
//! is reproducible bit for bit.

use crate::cloth::mesh::{ClothError, ClothMesh};
use montrs_math::DVec3;

/// A stitched seam between two vertices.
///
/// A seam is a distance constraint with its own rest length: `rest == 0`
/// sews the two vertices together, a positive rest keeps them a fixed
/// distance apart (a piped or lapped seam).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Seam {
    /// First stitched vertex.
    pub a: u32,
    /// Second stitched vertex.
    pub b: u32,
    /// Rest length in metres.
    pub rest: f64,
}

impl Seam {
    /// Build a seam, rejecting equal or out-of-range endpoints and
    /// negative or non-finite rest lengths.
    pub fn new(
        a: u32,
        b: u32,
        rest: f64,
        vertex_count: usize,
    ) -> Result<Self, ClothError> {
        if a == b
            || a as usize >= vertex_count
            || b as usize >= vertex_count
            || !rest.is_finite()
            || rest < 0.0
        {
            return Err(ClothError::InvalidSeam);
        }
        Ok(Self { a, b, rest })
    }
}

/// Pair two vertex chains into seams, one seam per chain index.
///
/// Both chains must have the same length and reference distinct, existing
/// vertices. `rest` is applied to every seam.
pub fn stitch_chains(
    mesh: &ClothMesh,
    first: &[u32],
    second: &[u32],
    rest: f64,
) -> Result<Vec<Seam>, ClothError> {
    if first.len() != second.len() || first.is_empty() {
        return Err(ClothError::InvalidSeam);
    }
    let count = mesh.vertex_count();
    let mut seams = Vec::with_capacity(first.len());
    for (&a, &b) in first.iter().zip(second) {
        seams.push(Seam::new(a, b, rest, count)?);
    }
    Ok(seams)
}

/// Shape of a sinusoidal wrinkle field.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WrinkleParams {
    /// Peak displacement along the surface normal, in metres.
    pub amplitude: f64,
    /// Distance between two crests, in metres.
    pub wavelength: f64,
    /// Direction the crests run across, in world space. It is normalised
    /// internally, so only its direction matters.
    pub direction: DVec3,
    /// Phase offset in radians.
    pub phase: f64,
    /// Exponent of the falloff away from `center`; `0` disables the
    /// falloff and wrinkles the whole sheet evenly.
    pub falloff: f64,
    /// Centre of the falloff, in world space.
    pub center: DVec3,
    /// Radius at which the falloff has decayed to `1/e`, in metres.
    pub radius: f64,
}

impl Default for WrinkleParams {
    fn default() -> Self {
        Self {
            amplitude: 0.005,
            wavelength: 0.08,
            direction: DVec3::new(1.0, 0.0, 0.0),
            phase: 0.0,
            falloff: 0.0,
            center: DVec3::zero(),
            radius: 0.2,
        }
    }
}

impl WrinkleParams {
    /// Validate every field.
    pub fn validate(&self) -> Result<(), ClothError> {
        let finite = self.amplitude.is_finite()
            && self.wavelength.is_finite()
            && self.direction.is_finite()
            && self.phase.is_finite()
            && self.falloff.is_finite()
            && self.center.is_finite()
            && self.radius.is_finite();
        let ranged = self.wavelength > 0.0
            && self.direction.length_squared() > 0.0
            && self.falloff >= 0.0
            && self.radius > 0.0;
        if finite && ranged {
            Ok(())
        } else {
            Err(ClothError::InvalidParams)
        }
    }

    /// Displacement of the field at `position`, along the caller's normal.
    pub fn displacement(&self, position: DVec3) -> f64 {
        let Some(direction) = self.direction.try_normalize() else {
            return 0.0;
        };
        let coordinate = position.dot(direction);
        let wave = (std::f64::consts::TAU * coordinate / self.wavelength
            + self.phase)
            .sin();
        let envelope = if self.falloff > 0.0 {
            let distance = (position - self.center).length() / self.radius;
            (-distance.powf(self.falloff)).exp()
        } else {
            1.0
        };
        self.amplitude * wave * envelope
    }
}

/// Area-weighted vertex normals of `positions` over `mesh`'s triangles.
///
/// Degenerate triangles contribute nothing, so the result is always finite;
/// vertices touched by no usable triangle get the `+Y` normal.
pub fn vertex_normals(mesh: &ClothMesh, positions: &[DVec3]) -> Vec<DVec3> {
    let mut normals = vec![DVec3::zero(); positions.len()];
    for tri in mesh.triangles() {
        let (i, j, k) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
        let (Some(a), Some(b), Some(c)) =
            (positions.get(i), positions.get(j), positions.get(k))
        else {
            continue;
        };
        let normal = (*b - *a).cross(*c - *a);
        for slot in [i, j, k] {
            normals[slot] += normal;
        }
    }
    normals
        .into_iter()
        .map(|n| n.try_normalize().unwrap_or(DVec3::new(0.0, 1.0, 0.0)))
        .collect()
}

/// Displace `positions` along `normals` by a sinusoidal wrinkle field.
///
/// `normals` must have one entry per position; the mesh normal helper
/// [`vertex_normals`] produces exactly that.
pub fn apply_wrinkles(
    positions: &mut [DVec3],
    normals: &[DVec3],
    params: &WrinkleParams,
) -> Result<(), ClothError> {
    params.validate()?;
    if positions.len() != normals.len() {
        return Err(ClothError::MismatchedLengths);
    }
    for (position, normal) in positions.iter_mut().zip(normals) {
        let offset = params.displacement(*position);
        if offset.is_finite() {
            *position += *normal * offset;
        }
    }
    Ok(())
}

/// Sculpt pleats: a sharper, asymmetric variant of [`apply_wrinkles`] that
/// pushes crests towards `direction` and leaves the troughs flat.
///
/// `sharpness` in `[1, 8]` controls how pointed the pleats are.
pub fn apply_pleats(
    positions: &mut [DVec3],
    normals: &[DVec3],
    params: &WrinkleParams,
    sharpness: f64,
) -> Result<(), ClothError> {
    params.validate()?;
    if positions.len() != normals.len() {
        return Err(ClothError::MismatchedLengths);
    }
    if !sharpness.is_finite() || !(1.0..=8.0).contains(&sharpness) {
        return Err(ClothError::InvalidParams);
    }
    for (position, normal) in positions.iter_mut().zip(normals) {
        let Some(direction) = params.direction.try_normalize() else {
            continue;
        };
        let coordinate = position.dot(direction);
        let wave = (std::f64::consts::TAU * coordinate / params.wavelength
            + params.phase)
            .sin();
        // Positive half-waves are sharpened, negative ones are suppressed.
        let shaped = if wave > 0.0 { wave.powf(1.0 / sharpness) } else { 0.0 };
        let offset = params.amplitude * shaped;
        if offset.is_finite() {
            *position += *normal * offset;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sheet() -> ClothMesh {
        ClothMesh::grid(5, 5, 0.05, 0.01).expect("valid grid")
    }

    #[test]
    fn seams_validate_their_endpoints() {
        let mesh = sheet();
        let count = mesh.vertex_count();
        assert!(Seam::new(0, 1, 0.0, count).is_ok());
        assert_eq!(
            Seam::new(0, 0, 0.0, count).unwrap_err(),
            ClothError::InvalidSeam
        );
        assert!(Seam::new(0, count as u32, 0.0, count).is_err());
        assert!(Seam::new(0, 1, -0.1, count).is_err());
        assert!(Seam::new(0, 1, f64::NAN, count).is_err());
    }

    #[test]
    fn stitch_chains_pairs_vertices() {
        let mesh = sheet();
        let seams =
            stitch_chains(&mesh, &[0, 1, 2], &[5, 6, 7], 0.01).expect("valid");
        assert_eq!(seams.len(), 3);
        assert_eq!(seams[1].a, 1);
        assert_eq!(seams[1].b, 6);
        assert_eq!(seams[1].rest, 0.01);
        assert!(stitch_chains(&mesh, &[0, 1], &[5], 0.0).is_err());
        assert!(stitch_chains(&mesh, &[], &[], 0.0).is_err());
        assert!(stitch_chains(&mesh, &[0, 1], &[5, 5], 0.0).is_err());
    }

    #[test]
    fn wrinkle_field_is_periodic_and_bounded() {
        let params = WrinkleParams {
            amplitude: 0.01,
            wavelength: 0.1,
            ..WrinkleParams::default()
        };
        let at = |x: f64| params.displacement(DVec3::new(x, 0.0, 0.0));
        assert!(at(0.0).abs() < 1.0e-12);
        assert!((at(0.025) - 0.01).abs() < 1.0e-12);
        assert!((at(0.125) - at(0.025)).abs() < 1.0e-12);
        assert!(at(0.075).abs() < 1.0e-12);
        for step in 0..64 {
            let x = step as f64 * 0.013;
            assert!(at(x).abs() <= 0.01 + 1.0e-12);
        }
    }

    #[test]
    fn falloff_attenuates_far_from_the_centre() {
        let params = WrinkleParams {
            amplitude: 0.01,
            wavelength: 0.1,
            falloff: 2.0,
            center: DVec3::zero(),
            radius: 0.05,
            phase: std::f64::consts::FRAC_PI_2,
            ..WrinkleParams::default()
        };
        let near = params.displacement(DVec3::new(0.0, 0.0, 0.0));
        let far = params.displacement(DVec3::new(0.0, 0.5, 0.0));
        assert!(near.abs() > far.abs());
    }

    #[test]
    fn apply_wrinkles_moves_vertices_along_normals() {
        let mesh = sheet();
        let mut positions = mesh.positions().to_vec();
        let normals = vertex_normals(&mesh, &positions);
        assert!(normals.iter().all(|n| (n.length() - 1.0).abs() < 1e-12));
        let params = WrinkleParams::default();
        apply_wrinkles(&mut positions, &normals, &params).expect("valid");
        let moved = positions
            .iter()
            .zip(mesh.positions())
            .filter(|(now, rest)| (**now - **rest).length() > 1.0e-9)
            .count();
        assert!(moved > 0, "no vertex was displaced");
        assert!(positions.iter().all(|p| p.is_finite()));
        // The sheet is flat in XY, so every displacement is along Z.
        for (now, rest) in positions.iter().zip(mesh.positions()) {
            assert!((now.x - rest.x).abs() < 1.0e-12);
            assert!((now.y - rest.y).abs() < 1.0e-12);
        }
    }

    #[test]
    fn apply_wrinkles_rejects_bad_input() {
        let mesh = sheet();
        let mut positions = mesh.positions().to_vec();
        let normals = vertex_normals(&mesh, &positions);
        assert!(apply_wrinkles(&mut positions, &normals[..1], &WrinkleParams::default())
            .is_err());
        let bad = WrinkleParams {
            wavelength: 0.0,
            ..WrinkleParams::default()
        };
        assert!(apply_wrinkles(&mut positions, &normals, &bad).is_err());
        let bad = WrinkleParams {
            direction: DVec3::zero(),
            ..WrinkleParams::default()
        };
        assert!(apply_wrinkles(&mut positions, &normals, &bad).is_err());
    }

    #[test]
    fn pleats_only_push_outwards() {
        let mesh = sheet();
        let mut positions = mesh.positions().to_vec();
        let normals = vertex_normals(&mesh, &positions);
        let params = WrinkleParams {
            amplitude: 0.01,
            ..WrinkleParams::default()
        };
        apply_pleats(&mut positions, &normals, &params, 2.0).expect("valid");
        for (now, rest) in positions.iter().zip(mesh.positions()) {
            assert!(now.z >= rest.z - 1.0e-12, "pleat pushed inwards");
        }
        assert!(apply_pleats(&mut positions, &normals, &params, 0.5).is_err());
    }

    #[test]
    fn tailoring_is_deterministic() {
        let mesh = sheet();
        let params = WrinkleParams::default();
        let run = || {
            let mut positions = mesh.positions().to_vec();
            let normals = vertex_normals(&mesh, &positions);
            apply_wrinkles(&mut positions, &normals, &params).expect("valid");
            positions
        };
        assert_eq!(run(), run());
    }
}
