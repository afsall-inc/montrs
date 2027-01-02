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

//! Depth-averaged shallow-water solver for coastal and shoreline handling.
//!
//! The grid carries water depth and cell-centred horizontal velocity over a
//! bathymetry field. Each step subdivides to satisfy the gravity-wave CFL
//! condition, updates momentum from the surface gradient with quadratic bed
//! friction, and updates depth with conservative upwind face fluxes. Wet/dry
//! fronts are handled by clamping negative depths to zero and treating cells
//! below the shoreline threshold as dry.

use crate::{
    core::{
        CheckpointError, CheckpointReader, CheckpointWriter, hash_combine,
        hash_f64s,
    },
    error::{FluidError, FluidResult},
    field::ScalarField2,
};
use montrs_math::DVec2;

/// Parameters of a [`ShallowWaterGrid`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShallowWaterParams {
    /// Gravitational acceleration, finite and positive.
    pub gravity: f64,
    /// Dimensionless quadratic bed friction coefficient.
    pub friction: f64,
    /// Depth threshold below which a cell counts as dry.
    pub min_depth: f64,
    /// Linear velocity damping in `1 / s`.
    pub damping: f64,
}

impl Default for ShallowWaterParams {
    fn default() -> Self {
        Self {
            gravity: 9.81,
            friction: 0.01,
            min_depth: 1e-4,
            damping: 0.0,
        }
    }
}

impl ShallowWaterParams {
    /// Validate the parameters.
    pub fn validate(&self) -> FluidResult<()> {
        if !self.gravity.is_finite() || self.gravity <= 0.0 {
            return Err(FluidError::invalid(
                "gravity",
                "gravity must be finite and positive",
            ));
        }
        if !self.friction.is_finite() || self.friction < 0.0 {
            return Err(FluidError::invalid(
                "friction",
                "friction must be finite and non-negative",
            ));
        }
        if !self.min_depth.is_finite() || self.min_depth < 0.0 {
            return Err(FluidError::invalid(
                "min_depth",
                "minimum depth must be finite and non-negative",
            ));
        }
        if !self.damping.is_finite() || self.damping < 0.0 {
            return Err(FluidError::invalid(
                "damping",
                "damping must be finite and non-negative",
            ));
        }
        Ok(())
    }
}

/// Summary of one shallow-water step.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShallowWaterStats {
    /// Largest depth change over the step, in metres.
    pub max_residual: f64,
    /// Substeps performed.
    pub iterations: u32,
    /// Whether every value stayed finite.
    pub converged: bool,
}

/// Depth-averaged shallow-water grid with shoreline wet/dry handling.
#[derive(Clone, Debug, PartialEq)]
pub struct ShallowWaterGrid {
    nx: usize,
    ny: usize,
    cell: f64,
    origin: DVec2,
    bed: ScalarField2,
    depth: ScalarField2,
    vel_x: Vec<f64>,
    vel_y: Vec<f64>,
    params: ShallowWaterParams,
}

impl ShallowWaterGrid {
    /// Create a grid over `bed` with a uniform initial water depth.
    ///
    /// The bed must be at least `2 x 2`; every parameter is validated.
    pub fn new(
        bed: ScalarField2,
        initial_depth: f64,
        params: ShallowWaterParams,
    ) -> FluidResult<Self> {
        if bed.nx() < 2 || bed.ny() < 2 {
            return Err(FluidError::Degenerate(
                "shallow-water bed needs at least 2x2 cells",
            ));
        }
        if !initial_depth.is_finite() || initial_depth < 0.0 {
            return Err(FluidError::invalid(
                "initial_depth",
                "initial depth must be finite and non-negative",
            ));
        }
        params.validate()?;
        let nx = bed.nx();
        let ny = bed.ny();
        let mut depth = ScalarField2::new(nx, ny, bed.h(), bed.origin())?;
        depth.fill(initial_depth);
        Ok(Self {
            nx,
            ny,
            cell: bed.h(),
            origin: bed.origin(),
            bed,
            depth,
            vel_x: vec![0.0; nx * ny],
            vel_y: vec![0.0; nx * ny],
            params,
        })
    }

    /// Parameters.
    pub fn params(&self) -> ShallowWaterParams {
        self.params
    }

    /// Bathymetry field.
    pub fn bed(&self) -> &ScalarField2 {
        &self.bed
    }

    /// Water depth field.
    pub fn depth(&self) -> &ScalarField2 {
        &self.depth
    }

    /// Mutable water depth field.
    pub fn depth_mut(&mut self) -> &mut ScalarField2 {
        &mut self.depth
    }

    /// Cell-centred x velocity, row-major.
    pub fn velocity_x(&self) -> &[f64] {
        &self.vel_x
    }

    /// Cell-centred y velocity, row-major.
    pub fn velocity_y(&self) -> &[f64] {
        &self.vel_y
    }

    /// Water surface elevation `bed + depth` at node `(i, j)`.
    pub fn surface_at(&self, i: usize, j: usize) -> Option<f64> {
        Some(self.bed.get(i, j)? + self.depth.get(i, j)?)
    }

    /// Total water volume in cubic metres.
    pub fn total_volume(&self) -> f64 {
        let area = self.cell * self.cell;
        self.depth.values().iter().sum::<f64>() * area
    }

    /// Add a smooth radial depth bump centred at `center`.
    pub fn add_disturbance(
        &mut self,
        center: DVec2,
        radius: f64,
        amplitude: f64,
    ) -> FluidResult<()> {
        if !center.is_finite()
            || !radius.is_finite()
            || radius <= 0.0
            || !amplitude.is_finite()
        {
            return Err(FluidError::invalid(
                "disturbance",
                "centre and amplitude must be finite and radius finite and \
                 positive",
            ));
        }
        let inv_r2 = 1.0 / (radius * radius);
        for j in 0..self.ny {
            for i in 0..self.nx {
                let p = DVec2::new(
                    self.origin.x + self.cell * i as f64,
                    self.origin.y + self.cell * j as f64,
                );
                let d2 = (p - center).length_squared();
                if d2 < radius * radius {
                    let falloff = 1.0 - d2 * inv_r2;
                    let idx = i + self.nx * j;
                    let value = self.depth.values()[idx]
                        + amplitude * falloff * falloff;
                    self.depth.values_mut()[idx] = value.max(0.0);
                }
            }
        }
        Ok(())
    }

    /// Advance the shallow-water state by `dt` seconds.
    pub fn step(&mut self, dt: f64) -> FluidResult<ShallowWaterStats> {
        if !dt.is_finite() || dt <= 0.0 {
            return Err(FluidError::invalid(
                "dt",
                "dt must be finite and positive",
            ));
        }
        let n = self.nx * self.ny;
        let max_depth = self.depth.max().unwrap_or(0.0);
        let mut max_speed = 0.0_f64;
        for idx in 0..n {
            let speed = (self.vel_x[idx] * self.vel_x[idx]
                + self.vel_y[idx] * self.vel_y[idx])
                .sqrt();
            if speed > max_speed {
                max_speed = speed;
            }
        }
        let wave_speed =
            (self.params.gravity * max_depth.max(self.params.min_depth)).sqrt();
        let max_dt = 0.4 * self.cell / (wave_speed + max_speed + 1e-9);
        let substeps = (dt / max_dt).ceil().max(1.0);
        if !substeps.is_finite() || substeps > 4096.0 {
            return Err(FluidError::invalid(
                "dt",
                "dt requires more than 4096 shallow-water substeps",
            ));
        }
        let substeps = substeps as u32;
        let sub_dt = dt / substeps as f64;
        let h = self.cell;
        let g = self.params.gravity;
        let damping = (1.0 - self.params.damping * sub_dt).clamp(0.0, 1.0);
        let mut max_change = 0.0_f64;
        let mut finite = true;
        let mut new_u = vec![0.0; n];
        let mut new_v = vec![0.0; n];
        for _ in 0..substeps {
            // Momentum update from the surface gradient.
            for j in 0..self.ny {
                for i in 0..self.nx {
                    let idx = i + self.nx * j;
                    let depth = self.depth.values()[idx];
                    if depth <= self.params.min_depth {
                        new_u[idx] = 0.0;
                        new_v[idx] = 0.0;
                        continue;
                    }
                    let il = i.saturating_sub(1);
                    let ir = (i + 1).min(self.nx - 1);
                    let jd = j.saturating_sub(1);
                    let ju = (j + 1).min(self.ny - 1);
                    let sx_l = self.surface_at(il, j).unwrap_or(0.0);
                    let sx_r = self.surface_at(ir, j).unwrap_or(0.0);
                    let sy_d = self.surface_at(i, jd).unwrap_or(0.0);
                    let sy_u = self.surface_at(i, ju).unwrap_or(0.0);
                    let dx = sx_r - sx_l;
                    let dy = sy_u - sy_d;
                    let denom_x = (ir - il).max(1) as f64 * h;
                    let denom_y = (ju - jd).max(1) as f64 * h;
                    let mut u =
                        (self.vel_x[idx] - g * dx / denom_x * sub_dt) * damping;
                    let mut v =
                        (self.vel_y[idx] - g * dy / denom_y * sub_dt) * damping;
                    let speed = (u * u + v * v).sqrt();
                    if !speed.is_finite() {
                        finite = false;
                        u = 0.0;
                        v = 0.0;
                    } else if self.params.friction > 0.0 && speed > 0.0 {
                        let factor = 1.0
                            / (1.0
                                + sub_dt * self.params.friction * speed
                                    / depth);
                        u *= factor;
                        v *= factor;
                    }
                    new_u[idx] = u;
                    new_v[idx] = v;
                }
            }

            // Conservative upwind mass fluxes on cell faces.
            let mut flux_x = vec![0.0; (self.nx + 1) * self.ny];
            let mut flux_y = vec![0.0; self.nx * (self.ny + 1)];
            for j in 0..self.ny {
                for i in 1..self.nx {
                    let left = i - 1 + self.nx * j;
                    let right = i + self.nx * j;
                    let face_u = 0.5 * (new_u[left] + new_u[right]);
                    let upwind_depth = if face_u >= 0.0 {
                        self.depth.values()[left]
                    } else {
                        self.depth.values()[right]
                    };
                    flux_x[i + (self.nx + 1) * j] = face_u * upwind_depth;
                }
            }
            for j in 1..self.ny {
                for i in 0..self.nx {
                    let low = i + self.nx * (j - 1);
                    let high = i + self.nx * j;
                    let face_v = 0.5 * (new_v[low] + new_v[high]);
                    let upwind_depth = if face_v >= 0.0 {
                        self.depth.values()[low]
                    } else {
                        self.depth.values()[high]
                    };
                    flux_y[i + self.nx * j] = face_v * upwind_depth;
                }
            }

            for j in 0..self.ny {
                for i in 0..self.nx {
                    let idx = i + self.nx * j;
                    let fx_right = flux_x[(i + 1) + (self.nx + 1) * j];
                    let fx_left = flux_x[i + (self.nx + 1) * j];
                    let fy_up = flux_y[i + self.nx * (j + 1)];
                    let fy_down = flux_y[i + self.nx * j];
                    let old_depth = self.depth.values()[idx];
                    let mut depth = old_depth
                        - sub_dt / h
                            * ((fx_right - fx_left) + (fy_up - fy_down));
                    if !depth.is_finite() {
                        finite = false;
                        depth = 0.0;
                    }
                    if depth < self.params.min_depth {
                        depth = 0.0;
                        new_u[idx] = 0.0;
                        new_v[idx] = 0.0;
                    }
                    let change = (depth - old_depth).abs();
                    if change > max_change {
                        max_change = change;
                    }
                    self.depth.values_mut()[idx] = depth;
                }
            }
            self.vel_x.copy_from_slice(&new_u);
            self.vel_y.copy_from_slice(&new_v);
        }
        Ok(ShallowWaterStats {
            max_residual: max_change,
            iterations: substeps,
            converged: finite,
        })
    }

    /// Mask of wet cells that border at least one dry cell or the domain edge.
    pub fn shoreline_mask(&self) -> Vec<bool> {
        let mut mask = vec![false; self.nx * self.ny];
        for j in 0..self.ny {
            for i in 0..self.nx {
                let idx = i + self.nx * j;
                if self.depth.values()[idx] <= self.params.min_depth {
                    continue;
                }
                let dry = i == 0
                    || j == 0
                    || i + 1 == self.nx
                    || j + 1 == self.ny
                    || self.depth.values()[idx - 1] <= self.params.min_depth
                    || self.depth.values()[idx + 1] <= self.params.min_depth
                    || self.depth.values()[idx - self.nx]
                        <= self.params.min_depth
                    || self.depth.values()[idx + self.nx]
                        <= self.params.min_depth;
                mask[idx] = dry;
            }
        }
        mask
    }

    /// Compute a coastal summary descriptor.
    pub fn descriptor(&self) -> CoastalDescriptor {
        let mut wet_cells = 0usize;
        let mut shoreline_cells = 0usize;
        let mut depth_sum = 0.0;
        let mut max_surface = f64::NEG_INFINITY;
        let mut max_speed = 0.0_f64;
        let mut max_froude = 0.0_f64;
        let shoreline = self.shoreline_mask();
        for j in 0..self.ny {
            for i in 0..self.nx {
                let idx = i + self.nx * j;
                let depth = self.depth.values()[idx];
                let bed = self.bed.values()[idx];
                let surface = bed + depth;
                if surface > max_surface {
                    max_surface = surface;
                }
                if depth > self.params.min_depth {
                    wet_cells += 1;
                    depth_sum += depth;
                    if shoreline[idx] {
                        shoreline_cells += 1;
                    }
                    let speed = (self.vel_x[idx] * self.vel_x[idx]
                        + self.vel_y[idx] * self.vel_y[idx])
                        .sqrt();
                    if speed > max_speed {
                        max_speed = speed;
                    }
                    let froude =
                        froude_number(speed, depth, self.params.gravity);
                    if froude > max_froude {
                        max_froude = froude;
                    }
                }
            }
        }
        let total = (self.nx * self.ny).max(1) as f64;
        CoastalDescriptor {
            wet_cells,
            shoreline_cells,
            wet_fraction: wet_cells as f64 / total,
            mean_depth: if wet_cells == 0 {
                0.0
            } else {
                depth_sum / wet_cells as f64
            },
            max_surface: if max_surface.is_finite() {
                max_surface
            } else {
                0.0
            },
            max_speed,
            max_froude,
            breaking: max_froude > 0.8,
        }
    }

    /// Bit-exact hash of the state.
    pub fn state_hash(&self) -> u64 {
        let mut hash =
            hash_combine(self.bed.state_hash(), self.depth.state_hash());
        hash = hash_combine(hash, hash_f64s(&self.vel_x));
        hash_combine(hash, hash_f64s(&self.vel_y))
    }

    /// Serialize the complete grid state.
    pub fn checkpoint_bytes(&self) -> Vec<u8> {
        let mut writer = CheckpointWriter::new();
        writer
            .usize(self.nx)
            .usize(self.ny)
            .f64(self.cell)
            .f64(self.origin.x)
            .f64(self.origin.y)
            .f64_slice(self.bed.values())
            .f64_slice(self.depth.values())
            .f64_slice(&self.vel_x)
            .f64_slice(&self.vel_y)
            .f64(self.params.gravity)
            .f64(self.params.friction)
            .f64(self.params.min_depth)
            .f64(self.params.damping);
        writer.finish()
    }

    /// Restore a grid serialized by [`ShallowWaterGrid::checkpoint_bytes`].
    pub fn restore_bytes(
        &mut self,
        bytes: &[u8],
    ) -> Result<(), CheckpointError> {
        let restored = Self::from_checkpoint_bytes(bytes)?;
        *self = restored;
        Ok(())
    }

    /// Decode a grid serialized by [`ShallowWaterGrid::checkpoint_bytes`].
    pub fn from_checkpoint_bytes(
        bytes: &[u8],
    ) -> Result<Self, CheckpointError> {
        let mut reader = CheckpointReader::open(bytes)?;
        let nx = reader.usize()?;
        let ny = reader.usize()?;
        let cell = reader.f64()?;
        let origin = DVec2::new(reader.f64()?, reader.f64()?);
        let mut bed =
            ScalarField2::new(nx, ny, cell, origin).map_err(|_| {
                CheckpointError::Malformed("shallow-water grid is degenerate")
            })?;
        let bed_values = reader.f64_vec()?;
        let depth_values = reader.f64_vec()?;
        let vel_x = reader.f64_vec()?;
        let vel_y = reader.f64_vec()?;
        if bed_values.len() != nx * ny
            || depth_values.len() != nx * ny
            || vel_x.len() != nx * ny
            || vel_y.len() != nx * ny
        {
            return Err(CheckpointError::Malformed(
                "shallow-water field length mismatch",
            ));
        }
        bed.values_mut().copy_from_slice(&bed_values);
        let params = ShallowWaterParams {
            gravity: reader.f64()?,
            friction: reader.f64()?,
            min_depth: reader.f64()?,
            damping: reader.f64()?,
        };
        params.validate().map_err(|_| {
            CheckpointError::Malformed("shallow-water parameters are invalid")
        })?;
        let mut depth =
            ScalarField2::new(nx, ny, cell, origin).map_err(|_| {
                CheckpointError::Malformed("shallow-water grid is degenerate")
            })?;
        depth.values_mut().copy_from_slice(&depth_values);
        reader.finish()?;
        Ok(Self {
            nx,
            ny,
            cell,
            origin,
            bed,
            depth,
            vel_x,
            vel_y,
            params,
        })
    }
}

/// Froude number `Fr = u / sqrt(g h)`; zero for dry cells.
pub fn froude_number(speed: f64, depth: f64, gravity: f64) -> f64 {
    if !speed.is_finite()
        || !depth.is_finite()
        || !gravity.is_finite()
        || speed <= 0.0
        || depth <= 0.0
        || gravity <= 0.0
    {
        return 0.0;
    }
    speed / (gravity * depth).sqrt()
}

/// Summary of the coastal state.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CoastalDescriptor {
    /// Number of wet cells.
    pub wet_cells: usize,
    /// Number of wet cells adjacent to dry cells or the domain edge.
    pub shoreline_cells: usize,
    /// Fraction of the grid that is wet, in `[0, 1]`.
    pub wet_fraction: f64,
    /// Mean water depth over wet cells.
    pub mean_depth: f64,
    /// Highest water surface elevation.
    pub max_surface: f64,
    /// Largest wet-cell speed.
    pub max_speed: f64,
    /// Largest wet-cell Froude number.
    pub max_froude: f64,
    /// Whether any cell is near critical flow (`Fr > 0.8`).
    pub breaking: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grid() -> ShallowWaterGrid {
        let mut bed = ScalarField2::new(12, 12, 1.0, DVec2::zero()).unwrap();
        for j in 0..12 {
            for i in 0..12 {
                bed.set(i, j, -2.0 + 0.25 * i as f64);
            }
        }
        ShallowWaterGrid::new(bed, 1.0, ShallowWaterParams::default()).unwrap()
    }

    #[test]
    fn validates_construction() {
        let bed = ScalarField2::new(1, 4, 1.0, DVec2::zero()).unwrap();
        assert!(
            ShallowWaterGrid::new(bed, 1.0, ShallowWaterParams::default())
                .is_err()
        );
        let bed = ScalarField2::new(4, 4, 1.0, DVec2::zero()).unwrap();
        assert!(
            ShallowWaterGrid::new(
                bed.clone(),
                -1.0,
                ShallowWaterParams::default()
            )
            .is_err()
        );
        let params = ShallowWaterParams {
            gravity: 0.0,
            ..ShallowWaterParams::default()
        };
        assert!(ShallowWaterGrid::new(bed, 1.0, params).is_err());
    }

    #[test]
    fn disturbance_propagates_and_stays_finite() {
        let mut g = grid();
        let before = g.total_volume();
        g.add_disturbance(DVec2::new(5.0, 5.0), 3.0, 0.5).unwrap();
        assert!(g.total_volume() > before);
        let stats = g.step(0.2).unwrap();
        assert!(stats.converged);
        assert!(stats.iterations >= 1);
        assert!(
            g.depth()
                .values()
                .iter()
                .all(|d| d.is_finite() && *d >= 0.0)
        );
        assert!(g.velocity_x().iter().all(|u| u.is_finite()));
        let desc = g.descriptor();
        assert!(desc.wet_cells > 0);
        assert!(desc.mean_depth > 0.0);
        assert!(desc.max_speed >= 0.0);
    }

    #[test]
    fn shoreline_descriptor_marks_the_coast() {
        let mut bed = ScalarField2::new(8, 8, 1.0, DVec2::zero()).unwrap();
        for j in 0..8 {
            for i in 0..8 {
                bed.set(i, j, if i < 4 { -1.0 } else { 1.0 });
            }
        }
        let mut depth = ScalarField2::new(8, 8, 1.0, DVec2::zero()).unwrap();
        for j in 0..8 {
            for i in 0..4 {
                depth.set(i, j, 1.0);
            }
        }
        let mut g =
            ShallowWaterGrid::new(bed, 0.0, ShallowWaterParams::default())
                .unwrap();
        *g.depth_mut() = depth;
        let desc = g.descriptor();
        assert_eq!(desc.wet_cells, 32);
        assert!(desc.shoreline_cells > 0);
        assert!(desc.wet_fraction > 0.4 && desc.wet_fraction < 0.6);
        assert_eq!(froude_number(0.0, 1.0, 9.81), 0.0);
        assert!(froude_number(5.0, 1.0, 9.81) > 1.0);
    }

    #[test]
    fn checkpoint_roundtrip_matches_state() {
        let mut g = grid();
        g.add_disturbance(DVec2::new(4.0, 6.0), 2.5, 0.4).unwrap();
        g.step(0.1).unwrap();
        let bytes = g.checkpoint_bytes();
        let mut restored =
            ShallowWaterGrid::from_checkpoint_bytes(&bytes).unwrap();
        assert_eq!(restored.state_hash(), g.state_hash());
        restored.step(0.1).unwrap();
        g.step(0.1).unwrap();
        assert_eq!(restored.state_hash(), g.state_hash());
        assert!(restored.restore_bytes(&bytes[..bytes.len() / 2]).is_err());
    }
}
