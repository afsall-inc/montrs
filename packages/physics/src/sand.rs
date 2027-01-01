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

//! Sand: two-phase heightfield with ripples.
//!
//! A rectangular grid of cells carries two shallow phases — sand grains and
//! water — each with a thickness and a depth-averaged velocity, plus a ripple
//! bedform elevation. The solver advances:
//!
//! - shallow-flow momentum for both phases with gravity along the free
//!   surface, phase drag exchange and water viscosity;
//! - upwind finite-volume mass transport with closed walls (exact mass
//!   conservation);
//! - Mohr-Coulomb avalanching that relaxes the sand surface to the angle of
//!   repose;
//! - aeolian ripple growth from a slope-dependent saturated sand flux with a
//!   saturation length, ripple diffusion and a maximum ripple slope.
//!
//! [`SandSystem`] implements the crate [`Solver`] contract: fixed steps,
//! deterministic hashing and lossless checkpoints.

use crate::core::{
    CheckpointError, CheckpointReader, CheckpointWriter, Receipt, Solver,
    StepConfig, hash_f64s,
};
use montrs_math::SplitMix64;
use thiserror::Error;

/// Magic word stamped into sand checkpoints.
const SAND_MAGIC: u32 = 0x5341_4E44;

/// Largest supported grid edge.
pub const MAX_RESOLUTION: usize = 256;
/// Largest supported cell count.
pub const MAX_CELLS: usize = 65_536;

/// Everything that can go wrong while building or editing a sand system.
#[derive(Clone, Debug, PartialEq, Error)]
pub enum SandError {
    /// A simulation parameter was outside its valid range.
    #[error("sand parameters must be finite and within range")]
    InvalidParams,
    /// A cell index was out of range.
    #[error("sand cell index out of range")]
    CellOutOfRange,
    /// A deposit amount was negative or non-finite.
    #[error("sand deposit amount must be finite and non-negative")]
    InvalidAmount,
}

/// Global parameters of a [`SandSystem`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SandParams {
    /// Grid resolution along X and Z.
    pub resolution: [usize; 2],
    /// Cell size in metres (square cells).
    pub cell_size: f64,
    /// Gravity acceleration in metres per second squared.
    pub gravity: f64,
    /// Angle of repose in radians, in `(0, pi/2)`.
    pub angle_of_repose: f64,
    /// Grain density in kilograms per cubic metre.
    pub grain_density: f64,
    /// Water density in kilograms per cubic metre.
    pub water_density: f64,
    /// Phase drag exchange rate in reciprocal seconds.
    pub drag: f64,
    /// Kinematic viscosity of water in square metres per second.
    pub water_viscosity: f64,
    /// Wind velocity `[x, z]` in metres per second.
    pub wind: [f64; 2],
    /// Wind-to-surface drag rate in reciprocal seconds.
    pub wind_drag: f64,
    /// Saltation coupling of the saturated ripple flux.
    pub ripple_coupling: f64,
    /// Saturation length of the sand flux in metres.
    pub ripple_saturation_length: f64,
    /// Sensitivity of the saturated flux to the ripple slope along the wind.
    pub ripple_slope_sensitivity: f64,
    /// Ripple diffusion in square metres per second.
    pub ripple_diffusion: f64,
    /// Maximum absolute ripple slope.
    pub ripple_max_slope: f64,
    /// Residual below which a step reports convergence.
    pub tolerance: f64,
}

impl Default for SandParams {
    fn default() -> Self {
        Self {
            resolution: [32, 32],
            cell_size: 0.05,
            gravity: 9.81,
            angle_of_repose: 34.0_f64.to_radians(),
            grain_density: 1600.0,
            water_density: 1000.0,
            drag: 0.5,
            water_viscosity: 1.0e-4,
            wind: [0.0, 0.0],
            wind_drag: 0.05,
            ripple_coupling: 1.0,
            ripple_saturation_length: 0.05,
            ripple_slope_sensitivity: 1.0,
            ripple_diffusion: 1.0e-5,
            ripple_max_slope: 0.6,
            tolerance: 1.0e-4,
        }
    }
}

impl SandParams {
    /// Validate every field.
    pub fn validate(&self) -> Result<(), SandError> {
        let finite = self.cell_size.is_finite()
            && self.gravity.is_finite()
            && self.angle_of_repose.is_finite()
            && self.grain_density.is_finite()
            && self.water_density.is_finite()
            && self.drag.is_finite()
            && self.water_viscosity.is_finite()
            && self.wind[0].is_finite()
            && self.wind[1].is_finite()
            && self.wind_drag.is_finite()
            && self.ripple_coupling.is_finite()
            && self.ripple_saturation_length.is_finite()
            && self.ripple_slope_sensitivity.is_finite()
            && self.ripple_diffusion.is_finite()
            && self.ripple_max_slope.is_finite()
            && self.tolerance.is_finite();
        let ranged = self.resolution[0] >= 3
            && self.resolution[1] >= 3
            && self.resolution[0] <= MAX_RESOLUTION
            && self.resolution[1] <= MAX_RESOLUTION
            && self.resolution[0] * self.resolution[1] <= MAX_CELLS
            && self.cell_size > 0.0
            && self.gravity > 0.0
            && self.angle_of_repose > 0.0
            && self.angle_of_repose < std::f64::consts::FRAC_PI_2
            && self.grain_density > 0.0
            && self.water_density > 0.0
            && self.drag >= 0.0
            && self.water_viscosity >= 0.0
            && self.wind_drag >= 0.0
            && self.ripple_coupling >= 0.0
            && self.ripple_saturation_length > 0.0
            && self.ripple_slope_sensitivity >= 0.0
            && self.ripple_diffusion >= 0.0
            && self.ripple_max_slope > 0.0
            && self.tolerance >= 0.0;
        if finite && ranged {
            Ok(())
        } else {
            Err(SandError::InvalidParams)
        }
    }

    /// Number of cells.
    pub fn cell_count(&self) -> usize {
        self.resolution[0] * self.resolution[1]
    }

    /// Tangent of the angle of repose.
    pub fn repose_tangent(&self) -> f64 {
        self.angle_of_repose.tan()
    }
}

/// A two-phase sand heightfield with ripples.
#[derive(Clone, Debug, PartialEq)]
pub struct SandSystem {
    params: SandParams,
    grain: Vec<f64>,
    water: Vec<f64>,
    grain_velocity: Vec<[f64; 2]>,
    water_velocity: Vec<[f64; 2]>,
    ripple: Vec<f64>,
    flux: Vec<[f64; 2]>,
    step_index: u64,
}

impl SandSystem {
    /// Create an empty (flat, dry) system.
    pub fn new(params: SandParams) -> Result<Self, SandError> {
        params.validate()?;
        let cells = params.cell_count();
        Ok(Self {
            params,
            grain: vec![0.0; cells],
            water: vec![0.0; cells],
            grain_velocity: vec![[0.0; 2]; cells],
            water_velocity: vec![[0.0; 2]; cells],
            ripple: vec![0.0; cells],
            flux: vec![[0.0; 2]; cells],
            step_index: 0,
        })
    }

    /// Current parameters.
    pub fn params(&self) -> &SandParams {
        &self.params
    }

    /// Replace parameters after validation.
    pub fn set_params(&mut self, params: SandParams) -> Result<(), SandError> {
        if params.resolution != self.params.resolution
            || params.cell_size != self.params.cell_size
        {
            return Err(SandError::InvalidParams);
        }
        params.validate()?;
        self.params = params;
        Ok(())
    }

    /// Sand thickness per cell in metres.
    pub fn grain_height(&self) -> &[f64] {
        &self.grain
    }

    /// Water depth per cell in metres.
    pub fn water_height(&self) -> &[f64] {
        &self.water
    }

    /// Ripple bed elevation per cell in metres.
    pub fn ripple(&self) -> &[f64] {
        &self.ripple
    }

    /// Depth-averaged sand velocity per cell in metres per second.
    pub fn grain_velocity(&self) -> &[[f64; 2]] {
        &self.grain_velocity
    }

    /// Depth-averaged water velocity per cell in metres per second.
    pub fn water_velocity(&self) -> &[[f64; 2]] {
        &self.water_velocity
    }

    /// Total sand volume per unit width in cubic metres per metre.
    pub fn total_sand(&self) -> f64 {
        self.grain.iter().sum::<f64>() * self.params.cell_size
    }

    /// Total water volume per unit width.
    pub fn total_water(&self) -> f64 {
        self.water.iter().sum::<f64>() * self.params.cell_size
    }

    /// Free-surface elevation of every cell (grain + ripple + water).
    pub fn surface(&self) -> Vec<f64> {
        (0..self.grain.len())
            .map(|i| self.grain[i] + self.ripple[i] + self.water[i])
            .collect()
    }

    /// Largest sand surface slope in the field.
    pub fn max_slope(&self) -> f64 {
        let [nx, nz] = self.params.resolution;
        let h = self.params.cell_size;
        let mut max_slope = 0.0_f64;
        for i in 0..nx {
            for j in 0..nz {
                let a = self.sand_surface(i, j);
                if i + 1 < nx {
                    let b = self.sand_surface(i + 1, j);
                    max_slope = max_slope.max((b - a).abs() / h);
                }
                if j + 1 < nz {
                    let b = self.sand_surface(i, j + 1);
                    max_slope = max_slope.max((b - a).abs() / h);
                }
            }
        }
        max_slope
    }

    /// Variance of the ripple elevation.
    pub fn ripple_variance(&self) -> f64 {
        let n = self.ripple.len();
        if n == 0 {
            return 0.0;
        }
        let mean = self.ripple.iter().sum::<f64>() / n as f64;
        self.ripple
            .iter()
            .map(|r| (r - mean) * (r - mean))
            .sum::<f64>()
            / n as f64
    }

    /// Number of outer steps performed so far.
    pub fn step_index(&self) -> u64 {
        self.step_index
    }

    /// Deposit a parabolic sand pile of `height` at its centre.
    pub fn add_sand(
        &mut self,
        centre: [f64; 2],
        radius: f64,
        height: f64,
    ) -> Result<(), SandError> {
        self.add_phase(centre, radius, height, true)
    }

    /// Add a parabolic pool of water of `depth` at its centre.
    pub fn add_water(
        &mut self,
        centre: [f64; 2],
        radius: f64,
        depth: f64,
    ) -> Result<(), SandError> {
        self.add_phase(centre, radius, depth, false)
    }

    fn add_phase(
        &mut self,
        centre: [f64; 2],
        radius: f64,
        amount: f64,
        grain: bool,
    ) -> Result<(), SandError> {
        if !centre[0].is_finite()
            || !centre[1].is_finite()
            || !radius.is_finite()
            || radius <= 0.0
            || !amount.is_finite()
            || amount < 0.0
        {
            return Err(SandError::InvalidAmount);
        }
        let [nx, nz] = self.params.resolution;
        let h = self.params.cell_size;
        for i in 0..nx {
            for j in 0..nz {
                let x = (i as f64 + 0.5) * h - centre[0];
                let z = (j as f64 + 0.5) * h - centre[1];
                let d = (x * x + z * z).sqrt();
                if d >= radius {
                    continue;
                }
                let t = 1.0 - d / radius;
                let value = amount * t * t;
                let index = i * nz + j;
                if grain {
                    self.grain[index] += value;
                } else {
                    self.water[index] += value;
                }
            }
        }
        Ok(())
    }

    /// Set both phase velocities of one cell.
    pub fn set_velocity(
        &mut self,
        index: usize,
        grain: [f64; 2],
        water: [f64; 2],
    ) -> Result<(), SandError> {
        if index >= self.grain.len() {
            return Err(SandError::CellOutOfRange);
        }
        if !grain.iter().all(|v| v.is_finite())
            || !water.iter().all(|v| v.is_finite())
        {
            return Err(SandError::InvalidAmount);
        }
        self.grain_velocity[index] = grain;
        self.water_velocity[index] = water;
        Ok(())
    }

    /// Add a seeded, zero-mean ripple perturbation of `amplitude`.
    pub fn seed_ripples(&mut self, amplitude: f64, seed: u64) {
        if !amplitude.is_finite() || amplitude <= 0.0 {
            return;
        }
        let mut rng = SplitMix64::new(seed);
        let n = self.ripple.len();
        let mut mean = 0.0_f64;
        for value in &mut self.ripple {
            let noise = rng.next_f64() * 2.0 - 1.0;
            *value += noise * amplitude;
            mean += *value;
        }
        mean /= n as f64;
        for value in &mut self.ripple {
            *value -= mean;
        }
    }

    fn index(&self, i: usize, j: usize) -> usize {
        i * self.params.resolution[1] + j
    }

    fn sand_surface(&self, i: usize, j: usize) -> f64 {
        let index = self.index(i, j);
        self.grain[index] + self.ripple[index]
    }

    /// Largest absolute slope of the ripple bedform.
    pub fn max_ripple_slope(&self) -> f64 {
        let [nx, nz] = self.params.resolution;
        let h = self.params.cell_size;
        let mut max_slope = 0.0_f64;
        for i in 0..nx {
            for j in 0..nz {
                let a = self.ripple[self.index(i, j)];
                if i + 1 < nx {
                    let b = self.ripple[self.index(i + 1, j)];
                    max_slope = max_slope.max((b - a).abs() / h);
                }
                if j + 1 < nz {
                    let b = self.ripple[self.index(i, j + 1)];
                    max_slope = max_slope.max((b - a).abs() / h);
                }
            }
        }
        max_slope
    }

    /// Upwind gradient of `field` along `v`, which adds the numerical
    /// dissipation needed for stable explicit shallow flow.
    fn grad_upwind(
        &self,
        i: usize,
        j: usize,
        field: &[f64],
        v: [f64; 2],
    ) -> [f64; 2] {
        let [nx, nz] = self.params.resolution;
        let h = self.params.cell_size;
        let centre = field[self.index(i, j)];
        let gx = if v[0] >= 0.0 {
            let left = if i > 0 {
                field[self.index(i - 1, j)]
            } else {
                centre
            };
            (centre - left) / h
        } else {
            let right = if i + 1 < nx {
                field[self.index(i + 1, j)]
            } else {
                centre
            };
            (right - centre) / h
        };
        let gz = if v[1] >= 0.0 {
            let back = if j > 0 {
                field[self.index(i, j - 1)]
            } else {
                centre
            };
            (centre - back) / h
        } else {
            let front = if j + 1 < nz {
                field[self.index(i, j + 1)]
            } else {
                centre
            };
            (front - centre) / h
        };
        [gx, gz]
    }

    fn grad_central(&self, i: usize, j: usize, field: &[f64]) -> [f64; 2] {
        let [nx, nz] = self.params.resolution;
        let h = self.params.cell_size;
        let centre = field[self.index(i, j)];
        let left = if i > 0 {
            field[self.index(i - 1, j)]
        } else {
            centre
        };
        let right = if i + 1 < nx {
            field[self.index(i + 1, j)]
        } else {
            centre
        };
        let back = if j > 0 {
            field[self.index(i, j - 1)]
        } else {
            centre
        };
        let front = if j + 1 < nz {
            field[self.index(i, j + 1)]
        } else {
            centre
        };
        [(right - left) / (2.0 * h), (front - back) / (2.0 * h)]
    }

    fn substep(&mut self, dt: f64) -> f64 {
        let params = self.params;
        let [nx, nz] = params.resolution;
        let h = params.cell_size;
        let cells = nx * nz;

        // 1. Momentum update.
        let surface = self.surface();
        let sand_surface: Vec<f64> =
            (0..cells).map(|k| self.grain[k] + self.ripple[k]).collect();
        let mut water_laplacian = vec![[0.0_f64; 2]; cells];
        if params.water_viscosity > 0.0 {
            for i in 0..nx {
                for j in 0..nz {
                    let index = self.index(i, j);
                    let c = self.water_velocity[index];
                    let mut sum = [0.0_f64; 2];
                    let neighbours = [
                        (i.checked_sub(1), Some(j)),
                        (if i + 1 < nx { Some(i + 1) } else { None }, Some(j)),
                        (Some(i), j.checked_sub(1)),
                        (Some(i), if j + 1 < nz { Some(j + 1) } else { None }),
                    ];
                    for (ni, nj) in neighbours {
                        let value = match (ni, nj) {
                            (Some(ni), Some(nj)) => {
                                self.water_velocity[self.index(ni, nj)]
                            }
                            _ => c,
                        };
                        sum[0] += value[0] - c[0];
                        sum[1] += value[1] - c[1];
                    }
                    water_laplacian[index] = sum;
                }
            }
        }
        for i in 0..nx {
            for j in 0..nz {
                let index = self.index(i, j);
                let grain = self.grain[index];
                let water = self.water[index];
                let total = grain + water;
                let mut gv = self.grain_velocity[index];
                let mut wv = self.water_velocity[index];
                if total > 0.0 {
                    let grad_grain = self.grad_upwind(i, j, &sand_surface, gv);
                    let grad_water = self.grad_upwind(i, j, &surface, wv);
                    if grain > 0.0 {
                        gv[0] -= params.gravity * grad_grain[0] * dt;
                        gv[1] -= params.gravity * grad_grain[1] * dt;
                    }
                    if water > 0.0 {
                        wv[0] -= params.gravity * grad_water[0] * dt;
                        wv[1] -= params.gravity * grad_water[1] * dt;
                    }
                    if params.drag > 0.0 && grain > 0.0 && water > 0.0 {
                        let wg = grain / total;
                        let ww = water / total;
                        let exchange = [
                            params.drag * (wv[0] - gv[0]) * dt,
                            params.drag * (wv[1] - gv[1]) * dt,
                        ];
                        gv[0] += exchange[0] * ww;
                        gv[1] += exchange[1] * ww;
                        wv[0] -= exchange[0] * wg;
                        wv[1] -= exchange[1] * wg;
                    }
                    // Wind acts on the exposed sand and on the water surface.
                    if params.wind_drag > 0.0 {
                        if grain > 0.0 {
                            let exposure =
                                if total > 0.0 { grain / total } else { 1.0 };
                            let rate = params.wind_drag * exposure * dt;
                            gv[0] += (params.wind[0] - gv[0]) * rate;
                            gv[1] += (params.wind[1] - gv[1]) * rate;
                        }
                        if water > 0.0 {
                            let rate = params.wind_drag * dt;
                            wv[0] += (params.wind[0] - wv[0]) * rate;
                            wv[1] += (params.wind[1] - wv[1]) * rate;
                        }
                    }
                }
                if params.water_viscosity > 0.0 && water > 0.0 {
                    let lap = water_laplacian[index];
                    wv[0] += params.water_viscosity * lap[0] * dt / (h * h);
                    wv[1] += params.water_viscosity * lap[1] * dt / (h * h);
                }
                let speed_cap = 10.0;
                let g_speed = (gv[0] * gv[0] + gv[1] * gv[1]).sqrt();
                if !g_speed.is_finite() {
                    gv = [0.0, 0.0];
                } else if g_speed > speed_cap {
                    gv[0] *= speed_cap / g_speed;
                    gv[1] *= speed_cap / g_speed;
                }
                let w_speed = (wv[0] * wv[0] + wv[1] * wv[1]).sqrt();
                if !w_speed.is_finite() {
                    wv = [0.0, 0.0];
                } else if w_speed > speed_cap {
                    wv[0] *= speed_cap / w_speed;
                    wv[1] *= speed_cap / w_speed;
                }
                self.grain_velocity[index] = gv;
                self.water_velocity[index] = wv;
            }
        }

        // 2. Mass transport with upwind fluxes and closed walls.
        self.advect(&mut |s| &mut s.grain, &self.grain_velocity.clone(), dt);
        self.advect(&mut |s| &mut s.water, &self.water_velocity.clone(), dt);

        // 3. Avalanche relaxation toward the angle of repose.
        self.avalanche();

        // 4. Ripple growth, diffusion and slope limiting.
        self.update_ripples(dt);

        // 5. Residual: largest slope violation.
        let limit = params.repose_tangent();
        let mut residual = 0.0_f64;
        for i in 0..nx {
            for j in 0..nz {
                let a = self.sand_surface(i, j);
                if i + 1 < nx {
                    let b = self.sand_surface(i + 1, j);
                    residual =
                        residual.max(((b - a).abs() / h - limit).max(0.0));
                }
                if j + 1 < nz {
                    let b = self.sand_surface(i, j + 1);
                    residual =
                        residual.max(((b - a).abs() / h - limit).max(0.0));
                }
            }
        }
        if self
            .grain
            .iter()
            .chain(&self.water)
            .chain(&self.ripple)
            .any(|v| !v.is_finite())
        {
            return f64::INFINITY;
        }
        residual
    }

    fn advect(
        &mut self,
        field: &mut dyn FnMut(&mut Self) -> &mut Vec<f64>,
        velocity: &[[f64; 2]],
        dt: f64,
    ) {
        let [nx, nz] = self.params.resolution;
        let h = self.params.cell_size;
        let heights = field(self);
        let mut delta = vec![0.0_f64; nx * nz];
        let nz_ = nz;
        let idx = |i: usize, j: usize| i * nz_ + j;
        // X faces.
        for i in 0..nx.saturating_sub(1) {
            for j in 0..nz {
                let a = idx(i, j);
                let b = idx(i + 1, j);
                let u = 0.5 * (velocity[a][0] + velocity[b][0]);
                let flux = if u >= 0.0 {
                    u * heights[a]
                } else {
                    u * heights[b]
                };
                delta[a] -= flux;
                delta[b] += flux;
            }
        }
        // Z faces.
        for i in 0..nx {
            for j in 0..nz.saturating_sub(1) {
                let a = idx(i, j);
                let b = idx(i, j + 1);
                let u = 0.5 * (velocity[a][1] + velocity[b][1]);
                let flux = if u >= 0.0 {
                    u * heights[a]
                } else {
                    u * heights[b]
                };
                delta[a] -= flux;
                delta[b] += flux;
            }
        }
        let scale = dt / h;
        for (height, change) in heights.iter_mut().zip(&delta) {
            *height = (*height + change * scale).max(0.0);
        }
    }

    fn avalanche(&mut self) {
        let [nx, nz] = self.params.resolution;
        let h = self.params.cell_size;
        let limit = self.params.repose_tangent() * h;
        for _ in 0..8 {
            for i in 0..nx {
                for j in 0..nz {
                    let a = self.index(i, j);
                    let mut pairs = [(i, j, 0usize); 2];
                    let mut count = 0usize;
                    if i + 1 < nx {
                        pairs[count] = (i, j, 1);
                        count += 1;
                    }
                    if j + 1 < nz {
                        pairs[count] = (i, j, 2);
                        count += 1;
                    }
                    for &(ci, cj, dir) in &pairs[..count] {
                        let (ni, nj) =
                            if dir == 1 { (ci + 1, cj) } else { (ci, cj + 1) };
                        let b = self.index(ni, nj);
                        let sa = self.grain[a] + self.ripple[a];
                        let sb = self.grain[b] + self.ripple[b];
                        let diff = sa - sb;
                        if diff.abs() <= limit {
                            continue;
                        }
                        let (from, to, amount) = if diff > 0.0 {
                            (a, b, (diff - limit) * 0.25)
                        } else {
                            (b, a, (-diff - limit) * 0.25)
                        };
                        let transfer = amount.min(self.grain[from]);
                        if transfer > 0.0 {
                            self.grain[from] -= transfer;
                            self.grain[to] += transfer;
                        }
                    }
                }
            }
        }
    }

    fn update_ripples(&mut self, dt: f64) {
        let params = self.params;
        let [nx, nz] = params.resolution;
        let h = params.cell_size;
        let cells = nx * nz;
        let wind_speed = (params.wind[0] * params.wind[0]
            + params.wind[1] * params.wind[1])
            .sqrt();
        let wind_dir = if wind_speed > 1.0e-12 {
            [params.wind[0] / wind_speed, params.wind[1] / wind_speed]
        } else {
            [0.0, 0.0]
        };
        let relax = if wind_speed > 1.0e-12 {
            1.0 - (-dt * wind_speed / params.ripple_saturation_length).exp()
        } else {
            1.0
        };
        // Saturated flux and relaxation.
        for i in 0..nx {
            for j in 0..nz {
                let index = self.index(i, j);
                let grain = self.grain[index];
                let wv = self.water_velocity[index];
                let rel = [params.wind[0] - wv[0], params.wind[1] - wv[1]];
                let slope = self.grad_central(i, j, &self.ripple);
                let slope_along =
                    slope[0] * wind_dir[0] + slope[1] * wind_dir[1];
                let factor = (1.0
                    - params.ripple_slope_sensitivity * slope_along)
                    .clamp(0.0, 2.0);
                // Saltation only happens while the wind blows; still air
                // relaxes the flux to zero.
                let q_sat = if wind_speed > 1.0e-12 {
                    [
                        params.ripple_coupling * grain * rel[0] * factor,
                        params.ripple_coupling * grain * rel[1] * factor,
                    ]
                } else {
                    [0.0, 0.0]
                };
                let old = self.flux[index];
                self.flux[index] = [
                    old[0] + (q_sat[0] - old[0]) * relax,
                    old[1] + (q_sat[1] - old[1]) * relax,
                ];
            }
        }
        // Divergence of the flux removes sand from the bed and builds ripples.
        let mut div = vec![0.0_f64; cells];
        for i in 0..nx {
            for j in 0..nz {
                let index = self.index(i, j);
                let mut d = 0.0_f64;
                if i + 1 < nx {
                    let b = self.index(i + 1, j);
                    d += 0.5 * (self.flux[index][0] + self.flux[b][0]);
                }
                if i > 0 {
                    let b = self.index(i - 1, j);
                    d -= 0.5 * (self.flux[index][0] + self.flux[b][0]);
                }
                if j + 1 < nz {
                    let b = self.index(i, j + 1);
                    d += 0.5 * (self.flux[index][1] + self.flux[b][1]);
                }
                if j > 0 {
                    let b = self.index(i, j - 1);
                    d -= 0.5 * (self.flux[index][1] + self.flux[b][1]);
                }
                div[index] = d / h;
            }
        }
        for (ripple, d) in self.ripple.iter_mut().zip(&div) {
            *ripple -= dt * *d;
        }
        // Diffusion with zero-flux boundaries.
        if params.ripple_diffusion > 0.0 {
            let mut delta = vec![0.0_f64; cells];
            let coeff = params.ripple_diffusion / (h * h);
            for i in 0..nx {
                for j in 0..nz {
                    let index = self.index(i, j);
                    let c = self.ripple[index];
                    let mut lap = 0.0_f64;
                    if i > 0 {
                        lap += self.ripple[self.index(i - 1, j)] - c;
                    }
                    if i + 1 < nx {
                        lap += self.ripple[self.index(i + 1, j)] - c;
                    }
                    if j > 0 {
                        lap += self.ripple[self.index(i, j - 1)] - c;
                    }
                    if j + 1 < nz {
                        lap += self.ripple[self.index(i, j + 1)] - c;
                    }
                    delta[index] = lap * coeff;
                }
            }
            for (r, d) in self.ripple.iter_mut().zip(&delta) {
                *r += dt * d;
            }
        }
        // Slope limit on the ripple bedform (conservative relaxation).
        let limit = params.ripple_max_slope * h;
        for _ in 0..8 {
            for i in 0..nx {
                for j in 0..nz {
                    let a = self.index(i, j);
                    if i + 1 < nx {
                        let b = self.index(i + 1, j);
                        let diff = self.ripple[a] - self.ripple[b];
                        if diff.abs() > limit {
                            let excess = diff.abs() - limit;
                            let transfer = 0.5 * excess * diff.signum();
                            self.ripple[a] -= transfer;
                            self.ripple[b] += transfer;
                        }
                    }
                    if j + 1 < nz {
                        let b = self.index(i, j + 1);
                        let diff = self.ripple[a] - self.ripple[b];
                        if diff.abs() > limit {
                            let excess = diff.abs() - limit;
                            let transfer = 0.5 * excess * diff.signum();
                            self.ripple[a] -= transfer;
                            self.ripple[b] += transfer;
                        }
                    }
                }
            }
        }
    }

    fn substep_count(&self, dt: f64) -> u32 {
        let params = self.params;
        let h = params.cell_size;
        let max_height = self
            .grain
            .iter()
            .zip(&self.water)
            .map(|(g, w)| g + w)
            .fold(0.0_f64, f64::max);
        let wave_speed = (params.gravity * max_height.max(1.0e-6)).sqrt();
        let mut dt_max = 0.4 * h / wave_speed.max(1.0e-6);
        let wind_speed = (params.wind[0] * params.wind[0]
            + params.wind[1] * params.wind[1])
            .sqrt();
        if wind_speed > 0.0 {
            dt_max =
                dt_max.min(0.5 * params.ripple_saturation_length / wind_speed);
        }
        if params.water_viscosity > 0.0 {
            dt_max = dt_max.min(0.2 * h * h / params.water_viscosity);
        }
        if params.ripple_diffusion > 0.0 {
            dt_max = dt_max.min(0.2 * h * h / params.ripple_diffusion);
        }
        let needed = (dt / dt_max).ceil();
        if !needed.is_finite() || needed <= 1.0 {
            1
        } else {
            (needed as u32).min(256)
        }
    }
}

impl Solver for SandSystem {
    fn step(&mut self, config: &StepConfig) -> Receipt {
        let step = self.step_index;
        if config.validate().is_err() {
            return Receipt::new(
                step,
                config.dt,
                f64::INFINITY,
                0,
                false,
                self.state_hash(),
            );
        }
        let substeps = self.substep_count(config.dt).max(config.substeps);
        let dt = config.dt / substeps as f64;
        let mut residual = 0.0_f64;
        for _ in 0..substeps {
            residual = residual.max(self.substep(dt));
        }
        self.step_index = step + 1;
        Receipt::new(
            step,
            config.dt,
            residual,
            substeps,
            residual.is_finite() && residual <= self.params.tolerance,
            self.state_hash(),
        )
    }

    fn checkpoint(&self) -> Vec<u8> {
        let mut writer = CheckpointWriter::new();
        writer.u32(SAND_MAGIC);
        write_params(&mut writer, &self.params);
        writer.u64(self.step_index);
        for value in &self.grain {
            writer.f64(*value);
        }
        for value in &self.water {
            writer.f64(*value);
        }
        for velocity in &self.grain_velocity {
            writer.f64(velocity[0]).f64(velocity[1]);
        }
        for velocity in &self.water_velocity {
            writer.f64(velocity[0]).f64(velocity[1]);
        }
        for value in &self.ripple {
            writer.f64(*value);
        }
        for flux in &self.flux {
            writer.f64(flux[0]).f64(flux[1]);
        }
        writer.finish()
    }

    fn restore(&mut self, bytes: &[u8]) -> Result<(), CheckpointError> {
        let mut reader = CheckpointReader::open(bytes)?;
        if reader.u32()? != SAND_MAGIC {
            return Err(CheckpointError::Malformed("not a sand checkpoint"));
        }
        let params = read_params(&mut reader)?;
        params
            .validate()
            .map_err(|_| CheckpointError::Malformed("bad parameters"))?;
        let step_index = reader.u64()?;
        let cells = params.cell_count();
        let read_field = |reader: &mut CheckpointReader<'_>,
                          non_negative: bool|
         -> Result<Vec<f64>, CheckpointError> {
            let mut out = Vec::with_capacity(cells);
            for _ in 0..cells {
                let value = reader.f64()?;
                if !value.is_finite() || (non_negative && value < 0.0) {
                    return Err(CheckpointError::Malformed("bad field value"));
                }
                out.push(value);
            }
            Ok(out)
        };
        let grain = read_field(&mut reader, true)?;
        let water = read_field(&mut reader, true)?;
        let read_velocity = |reader: &mut CheckpointReader<'_>|
         -> Result<Vec<[f64; 2]>, CheckpointError> {
            let mut out = Vec::with_capacity(cells);
            for _ in 0..cells {
                let x = reader.f64()?;
                let z = reader.f64()?;
                if !x.is_finite() || !z.is_finite() {
                    return Err(CheckpointError::Malformed("bad velocity"));
                }
                out.push([x, z]);
            }
            Ok(out)
        };
        let grain_velocity = read_velocity(&mut reader)?;
        let water_velocity = read_velocity(&mut reader)?;
        let ripple = read_field(&mut reader, false)?;
        let flux = read_velocity(&mut reader)?;
        if !reader.is_empty() {
            return Err(CheckpointError::Malformed("trailing bytes"));
        }
        self.params = params;
        self.grain = grain;
        self.water = water;
        self.grain_velocity = grain_velocity;
        self.water_velocity = water_velocity;
        self.ripple = ripple;
        self.flux = flux;
        self.step_index = step_index;
        Ok(())
    }

    fn state_hash(&self) -> u64 {
        let cells = self.params.cell_count();
        let mut values = Vec::with_capacity(18 + cells * 9);
        values.push(self.step_index as f64);
        values.extend_from_slice(&[
            self.params.resolution[0] as f64,
            self.params.resolution[1] as f64,
            self.params.cell_size,
            self.params.gravity,
            self.params.angle_of_repose,
            self.params.grain_density,
            self.params.water_density,
            self.params.drag,
            self.params.water_viscosity,
            self.params.wind[0],
            self.params.wind[1],
            self.params.wind_drag,
            self.params.ripple_coupling,
            self.params.ripple_saturation_length,
            self.params.ripple_slope_sensitivity,
            self.params.ripple_diffusion,
            self.params.ripple_max_slope,
            self.params.tolerance,
        ]);
        for index in 0..cells {
            values.extend_from_slice(&[
                self.grain[index],
                self.water[index],
                self.ripple[index],
                self.grain_velocity[index][0],
                self.grain_velocity[index][1],
                self.water_velocity[index][0],
                self.water_velocity[index][1],
                self.flux[index][0],
                self.flux[index][1],
            ]);
        }
        hash_f64s(&values)
    }
}

fn write_params(writer: &mut CheckpointWriter, params: &SandParams) {
    writer
        .u32(params.resolution[0] as u32)
        .u32(params.resolution[1] as u32)
        .f64(params.cell_size)
        .f64(params.gravity)
        .f64(params.angle_of_repose)
        .f64(params.grain_density)
        .f64(params.water_density)
        .f64(params.drag)
        .f64(params.water_viscosity)
        .f64(params.wind[0])
        .f64(params.wind[1])
        .f64(params.wind_drag)
        .f64(params.ripple_coupling)
        .f64(params.ripple_saturation_length)
        .f64(params.ripple_slope_sensitivity)
        .f64(params.ripple_diffusion)
        .f64(params.ripple_max_slope)
        .f64(params.tolerance);
}

fn read_params(
    reader: &mut CheckpointReader<'_>,
) -> Result<SandParams, CheckpointError> {
    Ok(SandParams {
        resolution: [reader.u32()? as usize, reader.u32()? as usize],
        cell_size: reader.f64()?,
        gravity: reader.f64()?,
        angle_of_repose: reader.f64()?,
        grain_density: reader.f64()?,
        water_density: reader.f64()?,
        drag: reader.f64()?,
        water_viscosity: reader.f64()?,
        wind: [reader.f64()?, reader.f64()?],
        wind_drag: reader.f64()?,
        ripple_coupling: reader.f64()?,
        ripple_saturation_length: reader.f64()?,
        ripple_slope_sensitivity: reader.f64()?,
        ripple_diffusion: reader.f64()?,
        ripple_max_slope: reader.f64()?,
        tolerance: reader.f64()?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn params() -> SandParams {
        SandParams {
            resolution: [12, 12],
            cell_size: 0.05,
            ..SandParams::default()
        }
    }

    #[test]
    fn invalid_params_are_rejected() {
        assert!(
            SandParams {
                resolution: [2, 2],
                ..SandParams::default()
            }
            .validate()
            .is_err()
        );
        assert!(
            SandParams {
                angle_of_repose: 2.0,
                ..SandParams::default()
            }
            .validate()
            .is_err()
        );
        assert!(
            SandParams {
                ripple_saturation_length: 0.0,
                ..SandParams::default()
            }
            .validate()
            .is_err()
        );
        assert!(SandSystem::new(SandParams::default()).is_ok());
        let mut system = SandSystem::new(params()).unwrap();
        assert!(system.add_sand([0.3, 0.3], 0.1, -1.0).is_err());
        assert!(system.set_velocity(10_000, [0.0; 2], [0.0; 2]).is_err());
    }

    #[test]
    fn sand_pile_avalanches_to_the_angle_of_repose() {
        let mut system = SandSystem::new(params()).unwrap();
        let p = params();
        system.add_sand([0.3, 0.3], 0.18, 0.25).unwrap();
        let mass = system.total_sand();
        assert!(mass > 0.0);
        let config = StepConfig {
            dt: 1.0 / 60.0,
            substeps: 1,
            solver_iterations: 1,
            seed: 0,
        };
        for _ in 0..80 {
            let receipt = system.step(&config);
            assert!(receipt.max_residual.is_finite());
        }
        let limit = p.repose_tangent();
        assert!(
            system.max_slope() <= limit + 0.05,
            "slope {} limit {}",
            system.max_slope(),
            limit
        );
        assert!((system.total_sand() - mass).abs() < 1e-9);
        for h in system.grain_height() {
            assert!(*h >= 0.0 && h.is_finite());
        }
    }

    #[test]
    fn drag_exchanges_momentum_between_phases() {
        let mut system = SandSystem::new(params()).unwrap();
        system.add_sand([0.3, 0.3], 0.2, 0.1).unwrap();
        system.add_water([0.3, 0.3], 0.2, 0.1).unwrap();
        let index = 6 * 12 + 6;
        system.set_velocity(index, [2.0, 0.0], [0.0, 0.0]).unwrap();
        let config = StepConfig {
            dt: 1.0 / 60.0,
            substeps: 4,
            solver_iterations: 1,
            seed: 0,
        };
        system.step(&config);
        let gv = system.grain_velocity()[index][0];
        let wv = system.water_velocity()[index][0];
        assert!(wv > 0.0, "water velocity {wv}");
        assert!(gv < 2.0, "grain velocity {gv}");
        assert!(gv.is_finite() && wv.is_finite());
    }

    #[test]
    fn wind_grows_ripples_and_still_air_flattens_them() {
        let wind = SandParams {
            wind: [5.0, 0.0],
            ..params()
        };
        let mut system = SandSystem::new(wind).unwrap();
        system.add_sand([0.3, 0.3], 0.4, 0.05).unwrap();
        system.seed_ripples(0.002, 1234);
        let start = system.ripple_variance();
        let config = StepConfig {
            dt: 1.0 / 60.0,
            substeps: 1,
            solver_iterations: 1,
            seed: 0,
        };
        for _ in 0..120 {
            system.step(&config);
        }
        let grown = system.ripple_variance();
        assert!(grown > start, "start {start} grown {grown}");
        assert!(grown.is_finite());
        for r in system.ripple() {
            assert!(r.is_finite());
        }
        let max_slope = system.max_ripple_slope();
        assert!(
            max_slope <= wind.ripple_max_slope + 0.05,
            "slope {max_slope}"
        );

        let still = SandParams {
            wind: [0.0, 0.0],
            ripple_diffusion: 1.0e-3,
            ..params()
        };
        let mut flat = SandSystem::new(still).unwrap();
        flat.add_sand([0.3, 0.3], 0.4, 0.05).unwrap();
        flat.seed_ripples(0.002, 1234);
        let before = flat.ripple_variance();
        for _ in 0..120 {
            flat.step(&config);
        }
        assert!(flat.ripple_variance() < before);
    }

    #[test]
    fn checkpoint_round_trips_and_rejects_tampering() {
        let mut system = SandSystem::new(SandParams {
            wind: [3.0, 0.5],
            ..params()
        })
        .unwrap();
        system.add_sand([0.3, 0.3], 0.2, 0.1).unwrap();
        system.add_water([0.25, 0.3], 0.12, 0.03).unwrap();
        system.seed_ripples(0.001, 99);
        let config = StepConfig::default();
        for _ in 0..5 {
            system.step(&config);
        }
        let bytes = system.checkpoint();
        let mut restored = SandSystem::new(params()).unwrap();
        restored.restore(&bytes).unwrap();
        assert_eq!(system.state_hash(), restored.state_hash());
        for _ in 0..5 {
            system.step(&config);
            restored.step(&config);
        }
        assert_eq!(system.state_hash(), restored.state_hash());
        let mut tampered = bytes.clone();
        tampered[8] ^= 0xFF;
        assert!(restored.restore(&tampered).is_err());
    }

    #[test]
    fn invalid_step_config_is_reported() {
        let mut system = SandSystem::new(params()).unwrap();
        let receipt = system.step(&StepConfig {
            dt: -1.0,
            ..StepConfig::default()
        });
        assert!(!receipt.converged);
        assert!(!receipt.max_residual.is_finite());
        assert_eq!(system.step_index(), 0);
    }
}
