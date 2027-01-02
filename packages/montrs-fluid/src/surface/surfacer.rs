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

//! Anisotropic surface reconstruction.
//!
//! The surfacer turns a particle set into a signed level set on a regular
//! grid. Each particle gets an anisotropic kernel built from the covariance of
//! its neighbours: directions in which the neighbourhood is thin get a
//! narrower kernel, so a sheet or a filament stays thin instead of being
//! inflated into a blob.
//!
//! The kernel weights are `max(0, 1 - (|S d| / R)^2)^3`, where `S` is the
//! anisotropy matrix and `R` the support radius. The level-set value itself
//! stays Euclidean (`|d| - particle_radius`) so the reconstructed surface sits
//! at the particle radius regardless of the anisotropy.

use crate::{
    error::{FluidError, FluidResult},
    field::ScalarField3,
};
use montrs_math::{DVec3, Eigen, Matrix};

/// Tuning of the anisotropic surfacer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SurfacerConfig {
    /// Kernel support radius in world units.
    pub radius: f64,
    /// Radius of one particle; the reconstructed surface sits at this
    /// distance from the particle centres.
    pub particle_radius: f64,
    /// Largest ratio between the kernel scales of two directions; `1` gives
    /// an isotropic kernel.
    pub anisotropy: f64,
    /// Jacobi sweeps used by the eigen-decomposition.
    pub eigen_sweeps: usize,
}

impl Default for SurfacerConfig {
    fn default() -> Self {
        Self {
            radius: 1.5,
            particle_radius: 0.5,
            anisotropy: 4.0,
            eigen_sweeps: 16,
        }
    }
}

impl SurfacerConfig {
    /// Validate the configuration.
    pub fn validate(&self) -> FluidResult<()> {
        if !self.radius.is_finite() || self.radius <= 0.0 {
            return Err(FluidError::invalid(
                "radius",
                "kernel radius must be finite and positive",
            ));
        }
        if !self.particle_radius.is_finite() || self.particle_radius < 0.0 {
            return Err(FluidError::invalid(
                "particle_radius",
                "particle radius must be finite and non-negative",
            ));
        }
        if !self.anisotropy.is_finite() || self.anisotropy < 1.0 {
            return Err(FluidError::invalid(
                "anisotropy",
                "anisotropy ratio must be finite and at least 1",
            ));
        }
        if self.eigen_sweeps == 0 {
            return Err(FluidError::invalid(
                "eigen_sweeps",
                "at least one Jacobi sweep is required",
            ));
        }
        Ok(())
    }
}

/// Indices of the particles within `radius` of each particle, itself
/// included. Particles are bucketed by grid cell and visited in ascending
/// order.
fn neighbourhoods(
    field: &ScalarField3,
    positions: &[DVec3],
    radius: f64,
) -> Vec<Vec<usize>> {
    let cells = field.nx() * field.ny() * field.nz();
    let mut head = vec![usize::MAX; cells];
    let mut next = vec![usize::MAX; positions.len()];
    let cell_of = |p: DVec3| -> Option<usize> {
        if !p.is_finite() {
            return None;
        }
        let gx = ((p.x - field.origin().x) / field.h()).floor();
        let gy = ((p.y - field.origin().y) / field.h()).floor();
        let gz = ((p.z - field.origin().z) / field.h()).floor();
        if !gx.is_finite() || !gy.is_finite() || !gz.is_finite() {
            return None;
        }
        let i = (gx.max(0.0) as usize).min(field.nx() - 1);
        let j = (gy.max(0.0) as usize).min(field.ny() - 1);
        let k = (gz.max(0.0) as usize).min(field.nz() - 1);
        Some(i + field.nx() * (j + field.ny() * k))
    };
    for index in (0..positions.len()).rev() {
        let Some(cell) = cell_of(positions[index]) else {
            continue;
        };
        next[index] = head[cell];
        head[cell] = index;
    }

    let radius_squared = radius * radius;
    let reach = (radius / field.h()).ceil().max(1.0) as i64;
    let mut out = Vec::with_capacity(positions.len());
    for (index, p) in positions.iter().enumerate() {
        let mut neighbours = vec![index];
        if !p.is_finite() {
            out.push(neighbours);
            continue;
        }
        let cx = ((p.x - field.origin().x) / field.h()).floor() as i64;
        let cy = ((p.y - field.origin().y) / field.h()).floor() as i64;
        let cz = ((p.z - field.origin().z) / field.h()).floor() as i64;
        for dk in -reach..=reach {
            let k = cz + dk;
            if k < 0 || k >= field.nz() as i64 {
                continue;
            }
            for dj in -reach..=reach {
                let j = cy + dj;
                if j < 0 || j >= field.ny() as i64 {
                    continue;
                }
                for di in -reach..=reach {
                    let i = cx + di;
                    if i < 0 || i >= field.nx() as i64 {
                        continue;
                    }
                    let cell = i as usize
                        + field.nx() * (j as usize + field.ny() * k as usize);
                    let mut other = head[cell];
                    while other != usize::MAX {
                        if other != index {
                            let d = positions[other] - *p;
                            if d.length_squared() <= radius_squared {
                                neighbours.push(other);
                            }
                        }
                        other = next[other];
                    }
                }
            }
        }
        neighbours.sort_unstable();
        out.push(neighbours);
    }
    out
}

/// Anisotropy matrix of one particle, as a row-major 3x3 array.
///
/// The matrix is `V diag(s) V^T` with `s_i = clamp(sqrt(lambda_max /
/// lambda_i), 1, anisotropy)`, so directions with little neighbour spread get
/// a larger scale and therefore a narrower kernel.
fn anisotropy_matrix(
    positions: &[DVec3],
    neighbours: &[usize],
    config: &SurfacerConfig,
) -> [[f64; 3]; 3] {
    let identity = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    if neighbours.len() < 2 || config.anisotropy <= 1.0 {
        return identity;
    }
    let count = neighbours.len() as f64;
    let mut mean = DVec3::zero();
    for index in neighbours {
        mean += positions[*index];
    }
    mean = mean / count;

    let mut data = vec![0.0f64; 9];
    for index in neighbours {
        let d = positions[*index] - mean;
        let components = [d.x, d.y, d.z];
        for a in 0..3 {
            for b in 0..3 {
                data[a * 3 + b] += components[a] * components[b] / count;
            }
        }
    }
    let Some(matrix) = Matrix::from_rows(3, 3, data) else {
        return identity;
    };
    let Some(eigen) = Eigen::factor_symmetric(&matrix, config.eigen_sweeps)
    else {
        return identity;
    };
    let peak = eigen.values.iter().copied().fold(0.0_f64, f64::max);
    if !peak.is_finite() || peak <= 0.0 {
        return identity;
    }
    let mut scales = [1.0f64; 3];
    for (slot, value) in scales.iter_mut().zip(eigen.values.iter()) {
        let ratio =
            peak / value.max(peak / (config.anisotropy * config.anisotropy));
        *slot = ratio.sqrt().clamp(1.0, config.anisotropy);
    }

    let mut out = [[0.0f64; 3]; 3];
    for (k, scale) in scales.iter().enumerate() {
        let column = [
            eigen.vectors.get(0, k).unwrap_or(0.0),
            eigen.vectors.get(1, k).unwrap_or(0.0),
            eigen.vectors.get(2, k).unwrap_or(0.0),
        ];
        for a in 0..3 {
            for b in 0..3 {
                out[a][b] += scale * column[a] * column[b];
            }
        }
    }
    if out.iter().flatten().all(|v| v.is_finite()) {
        out
    } else {
        identity
    }
}

fn apply_matrix(m: &[[f64; 3]; 3], d: DVec3) -> DVec3 {
    DVec3::new(
        m[0][0] * d.x + m[0][1] * d.y + m[0][2] * d.z,
        m[1][0] * d.x + m[1][1] * d.y + m[1][2] * d.z,
        m[2][0] * d.x + m[2][1] * d.y + m[2][2] * d.z,
    )
}

/// Reconstruct a signed level set (negative inside) from particles.
///
/// Nodes that no particle reaches are set to `+radius`, i.e. far outside.
/// Particles are visited in index order and nodes in row-major order, so the
/// result is bit-identical between runs.
pub fn anisotropic_level_set(
    field: &ScalarField3,
    positions: &[DVec3],
    config: SurfacerConfig,
) -> FluidResult<ScalarField3> {
    config.validate()?;
    let mut out = ScalarField3::new(
        field.nx(),
        field.ny(),
        field.nz(),
        field.h(),
        field.origin(),
    )?;
    let cells = field.nx() * field.ny() * field.nz();
    let mut weight = vec![0.0f64; cells];
    let mut value = vec![0.0f64; cells];
    let mut nearest = vec![f64::INFINITY; cells];

    let neighbourhoods = neighbourhoods(field, positions, config.radius);
    let h = field.h();
    let origin = field.origin();
    let radius_squared = config.radius * config.radius;
    let support = config.radius.max(config.particle_radius);

    for (index, p) in positions.iter().enumerate() {
        if !p.is_finite() {
            continue;
        }
        let matrix =
            anisotropy_matrix(positions, &neighbourhoods[index], &config);
        let reach = (support / h).ceil() as i64 + 1;
        let cx = ((p.x - origin.x) / h).round() as i64;
        let cy = ((p.y - origin.y) / h).round() as i64;
        let cz = ((p.z - origin.z) / h).round() as i64;
        for k in (cz - reach).max(0)..=(cz + reach).min(field.nz() as i64 - 1) {
            for j in
                (cy - reach).max(0)..=(cy + reach).min(field.ny() as i64 - 1)
            {
                for i in (cx - reach).max(0)
                    ..=(cx + reach).min(field.nx() as i64 - 1)
                {
                    let node = DVec3::new(
                        origin.x + h * i as f64,
                        origin.y + h * j as f64,
                        origin.z + h * k as f64,
                    );
                    let d = node - *p;
                    let distance = d.length();
                    let idx = i as usize
                        + field.nx() * (j as usize + field.ny() * k as usize);
                    if distance < nearest[idx] {
                        nearest[idx] = distance;
                    }
                    let scaled = apply_matrix(&matrix, d);
                    let q = scaled.length_squared() / radius_squared;
                    if q >= 1.0 {
                        continue;
                    }
                    let w = (1.0 - q) * (1.0 - q) * (1.0 - q);
                    weight[idx] += w;
                    value[idx] += w * (distance - config.particle_radius);
                }
            }
        }
    }

    for cell in 0..cells {
        let averaged = if weight[cell] > 1e-12 {
            value[cell] / weight[cell]
        } else {
            config.radius
        };
        // Any node inside the particle radius is inside the reconstructed
        // surface, regardless of how far along a filament its neighbours sit.
        out.values_mut()[cell] = if nearest[cell] <= config.particle_radius {
            averaged.min(nearest[cell] - config.particle_radius)
        } else {
            averaged
        };
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn field() -> ScalarField3 {
        ScalarField3::new(10, 10, 10, 0.5, DVec3::zero()).unwrap()
    }

    #[test]
    fn configuration_is_validated() {
        let mut config = SurfacerConfig::default();
        assert!(config.validate().is_ok());
        config.radius = 0.0;
        assert!(config.validate().is_err());
        config = SurfacerConfig::default();
        config.anisotropy = 0.5;
        assert!(config.validate().is_err());
        config = SurfacerConfig::default();
        config.eigen_sweeps = 0;
        assert!(config.validate().is_err());
    }

    #[test]
    fn a_single_particle_produces_a_ball() {
        let f = field();
        let config = SurfacerConfig {
            radius: 1.0,
            particle_radius: 0.5,
            anisotropy: 1.0,
            eigen_sweeps: 8,
        };
        let level_set =
            anisotropic_level_set(&f, &[DVec3::new(2.25, 2.25, 2.25)], config)
                .unwrap();
        assert!(level_set.sample(DVec3::new(2.25, 2.25, 2.25)) < 0.0);
        assert!(level_set.sample(DVec3::new(4.5, 4.5, 4.5)) > 0.0);
    }

    #[test]
    fn empty_input_is_far_outside() {
        let f = field();
        let level_set =
            anisotropic_level_set(&f, &[], SurfacerConfig::default()).unwrap();
        assert!(level_set.values().iter().all(|v| *v > 0.0));
    }

    #[test]
    fn reconstruction_is_deterministic() {
        let f = field();
        let positions = vec![
            DVec3::new(2.0, 2.0, 2.0),
            DVec3::new(2.4, 2.0, 2.0),
            DVec3::new(2.8, 2.0, 2.0),
            DVec3::new(3.2, 2.1, 2.0),
        ];
        let a =
            anisotropic_level_set(&f, &positions, SurfacerConfig::default())
                .unwrap();
        let b =
            anisotropic_level_set(&f, &positions, SurfacerConfig::default())
                .unwrap();
        assert_eq!(a.values(), b.values());
    }

    #[test]
    fn a_filament_stays_thin_under_anisotropy() {
        let f = field();
        let mut positions = Vec::new();
        for step in 0..8 {
            positions.push(DVec3::new(0.6 + 0.4 * step as f64, 2.25, 2.25));
        }
        let isotropic = SurfacerConfig {
            anisotropy: 1.0,
            ..SurfacerConfig::default()
        };
        let anisotropic = SurfacerConfig {
            anisotropy: 4.0,
            ..SurfacerConfig::default()
        };
        let a = anisotropic_level_set(&f, &positions, isotropic).unwrap();
        let b = anisotropic_level_set(&f, &positions, anisotropic).unwrap();
        // The anisotropic kernel is narrower across the filament, so the two
        // reconstructions differ while both stay inside on the axis.
        assert!(a.values() != b.values());
        let axis = DVec3::new(2.0, 2.25, 2.25);
        assert!(a.sample(axis) < 0.0);
        assert!(b.sample(axis) < 0.0);
        assert!(b.sample(DVec3::new(2.0, 4.5, 4.5)) > 0.0);
    }

    #[test]
    fn non_finite_particles_are_ignored() {
        let f = field();
        let positions =
            vec![DVec3::new(f64::NAN, 0.0, 0.0), DVec3::new(2.0, 2.0, 2.0)];
        let level_set =
            anisotropic_level_set(&f, &positions, SurfacerConfig::default())
                .unwrap();
        assert!(level_set.sample(DVec3::new(2.0, 2.0, 2.0)) < 0.0);
    }
}
