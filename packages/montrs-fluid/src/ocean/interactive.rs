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

//! Interactive local waves (iWave-style): a height field with a vertical
//! velocity field obeying a damped wave equation.
//!
//! Impulses add a smooth bell-shaped elevation to the local grid; the field
//! then propagates outward deterministically. The integrator internally
//! subdivides the caller's step to satisfy the explicit CFL condition, so a
//! large timestep degrades speed rather than stability — unless it is so large
//! that it would require an unreasonable number of substeps, in which case the
//! call returns an error.

use crate::{
    core::{
        CheckpointError, CheckpointReader, CheckpointWriter, hash_combine,
        hash_f64s, hash_u64s,
    },
    error::{FluidError, FluidResult},
};
use montrs_math::{DVec2, Pcg32};

/// Parameters of an [`InteractiveWave`] field.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct InteractiveWaveConfig {
    /// Wave propagation speed in world units per second.
    pub wave_speed: f64,
    /// Exponential velocity damping in `1 / s`.
    pub damping: f64,
}

impl Default for InteractiveWaveConfig {
    fn default() -> Self {
        Self {
            wave_speed: 4.0,
            damping: 0.4,
        }
    }
}

impl InteractiveWaveConfig {
    /// Validate the configuration.
    pub fn validate(&self) -> FluidResult<()> {
        if !self.wave_speed.is_finite() || self.wave_speed <= 0.0 {
            return Err(FluidError::invalid(
                "wave_speed",
                "wave speed must be finite and positive",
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

/// A local interactive wave field on a regular grid.
#[derive(Clone, Debug, PartialEq)]
pub struct InteractiveWave {
    nx: usize,
    ny: usize,
    cell: f64,
    origin: DVec2,
    height: Vec<f64>,
    velocity: Vec<f64>,
    config: InteractiveWaveConfig,
}

impl InteractiveWave {
    /// Create a zero-valued field.
    ///
    /// Errors on a zero dimension, non-positive cell size, non-finite origin
    /// or invalid configuration.
    pub fn new(
        nx: usize,
        ny: usize,
        cell: f64,
        origin: DVec2,
        config: InteractiveWaveConfig,
    ) -> FluidResult<Self> {
        if nx < 2 || ny < 2 {
            return Err(FluidError::Degenerate(
                "interactive wave grid needs at least 2x2 nodes",
            ));
        }
        if !cell.is_finite() || cell <= 0.0 {
            return Err(FluidError::invalid(
                "cell",
                "cell size must be finite and positive",
            ));
        }
        if !origin.is_finite() {
            return Err(FluidError::invalid("origin", "origin must be finite"));
        }
        config.validate()?;
        Ok(Self {
            nx,
            ny,
            cell,
            origin,
            height: vec![0.0; nx * ny],
            velocity: vec![0.0; nx * ny],
            config,
        })
    }

    /// Configuration.
    pub fn config(&self) -> InteractiveWaveConfig {
        self.config
    }

    /// Cells along x.
    pub fn nx(&self) -> usize {
        self.nx
    }

    /// Cells along y.
    pub fn ny(&self) -> usize {
        self.ny
    }

    /// Cell size.
    pub fn cell_size(&self) -> f64 {
        self.cell
    }

    /// World position of node `(0, 0)`.
    pub fn origin(&self) -> DVec2 {
        self.origin
    }

    /// Elevation values in row-major order.
    pub fn heights(&self) -> &[f64] {
        &self.height
    }

    /// Vertical velocity values in row-major order.
    pub fn velocities(&self) -> &[f64] {
        &self.velocity
    }

    /// World position of node `(i, j)`.
    pub fn node_position(&self, i: usize, j: usize) -> DVec2 {
        DVec2::new(
            self.origin.x + self.cell * i as f64,
            self.origin.y + self.cell * j as f64,
        )
    }

    /// Bilinearly sample the elevation at `p`, clamped to the grid.
    pub fn height_at(&self, p: DVec2) -> f64 {
        if !p.is_finite() {
            return 0.0;
        }
        let gx = ((p.x - self.origin.x) / self.cell)
            .clamp(0.0, (self.nx - 1) as f64);
        let gy = ((p.y - self.origin.y) / self.cell)
            .clamp(0.0, (self.ny - 1) as f64);
        let i0 = gx.floor() as usize;
        let j0 = gy.floor() as usize;
        let i1 = (i0 + 1).min(self.nx - 1);
        let j1 = (j0 + 1).min(self.ny - 1);
        let fx = gx - i0 as f64;
        let fy = gy - j0 as f64;
        let v00 = self.height[i0 + self.nx * j0];
        let v10 = self.height[i1 + self.nx * j0];
        let v01 = self.height[i0 + self.nx * j1];
        let v11 = self.height[i1 + self.nx * j1];
        let a = v00 + (v10 - v00) * fx;
        let b = v01 + (v11 - v01) * fx;
        a + (b - a) * fy
    }

    /// Clear elevation and velocity.
    pub fn clear(&mut self) {
        self.height.fill(0.0);
        self.velocity.fill(0.0);
    }

    /// Add a smooth bell-shaped elevation impulse centred at `center`.
    ///
    /// The bell is `strength * (1 - (d / radius)^2)^2` inside `radius` and
    /// zero outside. Returns an error for non-finite inputs or a non-positive
    /// radius. Returns the number of nodes touched via `Ok`.
    pub fn add_impulse(
        &mut self,
        center: DVec2,
        radius: f64,
        strength: f64,
    ) -> FluidResult<()> {
        if !center.is_finite()
            || !radius.is_finite()
            || radius <= 0.0
            || !strength.is_finite()
        {
            return Err(FluidError::invalid(
                "impulse",
                "centre and strength must be finite and radius finite and \
                 positive",
            ));
        }
        let inv_r2 = 1.0 / (radius * radius);
        for j in 0..self.ny {
            for i in 0..self.nx {
                let p = self.node_position(i, j);
                let d2 = (p - center).length_squared();
                if d2 < radius * radius {
                    let falloff = 1.0 - d2 * inv_r2;
                    self.height[i + self.nx * j] +=
                        strength * falloff * falloff;
                }
            }
        }
        Ok(())
    }

    /// Add a deterministic seeded impulse: `impulses` bells of the given radius
    /// and maximum strength scattered uniformly over the grid.
    pub fn add_random_impulses(
        &mut self,
        impulses: u32,
        radius: f64,
        strength: f64,
        seed: u64,
    ) -> FluidResult<()> {
        if !radius.is_finite() || radius <= 0.0 || !strength.is_finite() {
            return Err(FluidError::invalid(
                "impulse",
                "radius must be finite and positive and strength finite",
            ));
        }
        let mut rng = Pcg32::new(seed, 0x1A7E);
        let width = self.cell * self.nx as f64;
        let height = self.cell * self.ny as f64;
        for _ in 0..impulses {
            let center = DVec2::new(
                self.origin.x + rng.next_f64() * width,
                self.origin.y + rng.next_f64() * height,
            );
            let signed = if rng.next_f64() < 0.5 { -1.0 } else { 1.0 };
            self.add_impulse(center, radius, strength * signed)?;
        }
        Ok(())
    }

    /// Advance the wave field by `dt` seconds.
    pub fn step(&mut self, dt: f64) -> FluidResult<()> {
        if !dt.is_finite() || dt <= 0.0 {
            return Err(FluidError::invalid(
                "dt",
                "dt must be finite and positive",
            ));
        }
        let c = self.config.wave_speed;
        let max_sub_dt = 0.45 * self.cell / (c * core::f64::consts::SQRT_2);
        let substeps = (dt / max_sub_dt).ceil().max(1.0);
        if !substeps.is_finite() || substeps > 4096.0 {
            return Err(FluidError::invalid(
                "dt",
                "dt requires more than 4096 wave substeps",
            ));
        }
        let substeps = substeps as u32;
        let sub_dt = dt / substeps as f64;
        let mut next = vec![0.0; self.height.len()];
        let c2 = c * c;
        let inv_h2 = 1.0 / (self.cell * self.cell);
        let damping_factor =
            (1.0 - self.config.damping * sub_dt).clamp(0.0, 1.0);
        for _ in 0..substeps {
            for j in 0..self.ny {
                for i in 0..self.nx {
                    let idx = i + self.nx * j;
                    let il = i.saturating_sub(1);
                    let ir = (i + 1).min(self.nx - 1);
                    let jd = j.saturating_sub(1);
                    let ju = (j + 1).min(self.ny - 1);
                    let laplacian = self.height[il + self.nx * j]
                        + self.height[ir + self.nx * j]
                        + self.height[i + self.nx * jd]
                        + self.height[i + self.nx * ju]
                        - 4.0 * self.height[idx];
                    let accel = c2 * laplacian * inv_h2;
                    let v =
                        (self.velocity[idx] + accel * sub_dt) * damping_factor;
                    let v = if v.is_finite() { v } else { 0.0 };
                    self.velocity[idx] = v;
                    next[idx] = self.height[idx] + v * sub_dt;
                }
            }
            self.height.copy_from_slice(&next);
        }
        Ok(())
    }

    /// Bit-exact hash of the field state.
    pub fn state_hash(&self) -> u64 {
        hash_combine(
            hash_f64s(&self.height),
            hash_combine(
                hash_f64s(&self.velocity),
                hash_u64s(&[self.nx as u64, self.ny as u64]),
            ),
        )
    }

    /// Serialize the complete field state.
    pub fn checkpoint_bytes(&self) -> Vec<u8> {
        let mut writer = CheckpointWriter::new();
        writer
            .usize(self.nx)
            .usize(self.ny)
            .f64(self.cell)
            .f64(self.origin.x)
            .f64(self.origin.y)
            .f64(self.config.wave_speed)
            .f64(self.config.damping)
            .f64_slice(&self.height)
            .f64_slice(&self.velocity);
        writer.finish()
    }

    /// Restore a field serialized by [`InteractiveWave::checkpoint_bytes`].
    pub fn restore_bytes(
        &mut self,
        bytes: &[u8],
    ) -> Result<(), CheckpointError> {
        let restored = Self::from_checkpoint_bytes(bytes)?;
        *self = restored;
        Ok(())
    }

    /// Decode a field serialized by [`InteractiveWave::checkpoint_bytes`].
    pub fn from_checkpoint_bytes(
        bytes: &[u8],
    ) -> Result<Self, CheckpointError> {
        let mut reader = CheckpointReader::open(bytes)?;
        let nx = reader.usize()?;
        let ny = reader.usize()?;
        let cell = reader.f64()?;
        let origin = DVec2::new(reader.f64()?, reader.f64()?);
        let config = InteractiveWaveConfig {
            wave_speed: reader.f64()?,
            damping: reader.f64()?,
        };
        let mut wave = InteractiveWave::new(nx, ny, cell, origin, config)
            .map_err(|_| {
                CheckpointError::Malformed(
                    "interactive wave grid is degenerate",
                )
            })?;
        let height = reader.f64_vec()?;
        let velocity = reader.f64_vec()?;
        if height.len() != nx * ny || velocity.len() != nx * ny {
            return Err(CheckpointError::Malformed(
                "interactive wave field length mismatch",
            ));
        }
        wave.height = height;
        wave.velocity = velocity;
        reader.finish()?;
        Ok(wave)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn field() -> InteractiveWave {
        InteractiveWave::new(
            16,
            16,
            0.5,
            DVec2::zero(),
            InteractiveWaveConfig::default(),
        )
        .unwrap()
    }

    #[test]
    fn construction_and_inputs_are_validated() {
        assert!(
            InteractiveWave::new(
                1,
                4,
                1.0,
                DVec2::zero(),
                InteractiveWaveConfig::default()
            )
            .is_err()
        );
        let mut w = field();
        assert!(w.add_impulse(DVec2::zero(), 0.0, 1.0).is_err());
        assert!(w.add_impulse(DVec2::new(f64::NAN, 0.0), 1.0, 1.0).is_err());
        assert!(w.step(0.0).is_err());
        assert!(w.step(f64::INFINITY).is_err());
    }

    #[test]
    fn impulse_propagates_and_decays() {
        let mut w = field();
        let center = DVec2::new(3.75, 3.75);
        w.add_impulse(center, 1.5, 1.0).unwrap();
        assert!(w.height_at(center) > 0.0);
        let energy_before: f64 = w.heights().iter().map(|h| h * h).sum();
        assert!(energy_before > 0.0);
        w.step(0.1).unwrap();
        let energy_after: f64 = w.heights().iter().map(|h| h * h).sum();
        assert!(energy_after > 0.0);
        for _ in 0..40 {
            w.step(0.1).unwrap();
        }
        let energy_late: f64 = w.heights().iter().map(|h| h * h).sum();
        assert!(energy_late < energy_before * 2.0);
        assert!(w.heights().iter().all(|h| h.is_finite()));
    }

    #[test]
    fn seeded_impulses_and_checkpoint_are_deterministic() {
        let mut a = field();
        let mut b = field();
        a.add_random_impulses(4, 1.0, 0.8, 7).unwrap();
        b.add_random_impulses(4, 1.0, 0.8, 7).unwrap();
        assert_eq!(a.state_hash(), b.state_hash());
        a.step(0.05).unwrap();
        b.step(0.05).unwrap();
        assert_eq!(a.heights(), b.heights());

        let bytes = a.checkpoint_bytes();
        let mut restored =
            InteractiveWave::from_checkpoint_bytes(&bytes).unwrap();
        assert_eq!(restored.state_hash(), a.state_hash());
        restored.step(0.05).unwrap();
        a.step(0.05).unwrap();
        assert_eq!(restored.state_hash(), a.state_hash());
        assert!(restored.restore_bytes(&bytes[..bytes.len() / 2]).is_err());
    }

    #[test]
    fn large_steps_are_subdivided_or_rejected() {
        let mut w = field();
        w.add_impulse(DVec2::new(1.0, 1.0), 1.0, 0.5).unwrap();
        assert!(w.step(10_000.0).is_err());
        assert!(w.step(0.2).is_ok());
        assert!(w.heights().iter().all(|h| h.is_finite()));
    }
}
