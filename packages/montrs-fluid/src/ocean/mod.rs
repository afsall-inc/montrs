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

//! Multi-cascade FFT ocean, interactive local waves, shallow-water coastal
//! handling and surface descriptors.
//!
//! | Submodule | Purpose |
//! |-----------|---------|
//! | [`fft`] | pure-Rust radix-2 / Bluestein complex DFT |
//! | [`spectrum`] | deterministic Phillips-style directional spectrum and dispersion |
//! | [`descriptors`] | cascade combination, slope filtering, foam/spray/optics |
//! | [`interactive`] | iWave-style local wave field |
//! | [`coastal`] | depth-averaged shallow-water solver and shoreline helper |
//!
//! Each cascade evolves analytically in time: the initial Hermitian spectrum
//! is phase-shifted by the dispersion relation and inverted with the crate's
//! own 2D inverse FFT for height and both slope components. Cascades are
//! summed periodically onto the finest grid, filtered for steepness, and turned
//! into foam, spray and optics descriptors. Everything is deterministic:
//! spectrum amplitudes are seeded from `(seed, kx, ky)`, not traversal order.

pub mod coastal;
pub mod descriptors;
pub mod fft;
pub mod interactive;
pub mod spectrum;

use crate::{
    core::{
        CheckpointError, CheckpointReader, CheckpointWriter, Receipt, Solver,
        StepConfig, hash_combine, hash_u64s,
    },
    error::{FluidError, FluidResult},
    field::ScalarField2,
};
pub use coastal::{
    CoastalDescriptor, ShallowWaterGrid, ShallowWaterParams, ShallowWaterStats,
    froude_number,
};
use core::f64::consts::PI;
pub use descriptors::{
    CascadeSample, CombinedSurface, FoamDescriptor, OceanOptics,
    SprayDescriptor, combine_cascades, filter_slopes, foam_descriptor,
    optics_descriptor, sample_periodic, spray_descriptor, update_foam,
};
pub use fft::{
    Complex, fft_forward_1d, fft_forward_2d, fft_inverse_1d, fft_inverse_2d,
};
pub use interactive::{InteractiveWave, InteractiveWaveConfig};
use montrs_math::{DVec2, DVec3};
pub use spectrum::{
    OceanSpectrum, build_initial_spectrum, dispersion, spectral_energy,
};

/// Configuration of one FFT cascade.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CascadeConfig {
    /// Samples along x; must equal `ny` (square cascade).
    pub nx: usize,
    /// Samples along y; must equal `nx`.
    pub ny: usize,
    /// Physical side length of the periodic tile in metres.
    pub tile: f64,
    /// Multiplier applied to the generated spectrum.
    pub amplitude: f64,
    /// Maximum slope magnitude after filtering.
    pub max_slope: f64,
}

impl CascadeConfig {
    /// Validate cascade configuration.
    pub fn validate(&self) -> FluidResult<()> {
        if self.nx < 2 || self.ny < 2 {
            return Err(FluidError::invalid(
                "dimensions",
                "each cascade axis needs at least two samples",
            ));
        }
        if self.nx != self.ny {
            return Err(FluidError::invalid(
                "dimensions",
                "FFT cascades must be square (nx == ny)",
            ));
        }
        if !self.tile.is_finite() || self.tile <= 0.0 {
            return Err(FluidError::invalid(
                "tile",
                "tile size must be finite and positive",
            ));
        }
        if !self.amplitude.is_finite() || self.amplitude < 0.0 {
            return Err(FluidError::invalid(
                "amplitude",
                "cascade amplitude must be finite and non-negative",
            ));
        }
        if !self.max_slope.is_finite() || self.max_slope <= 0.0 {
            return Err(FluidError::invalid(
                "max_slope",
                "maximum slope must be finite and positive",
            ));
        }
        Ok(())
    }
}

/// Configuration of an [`OceanWorld`].
#[derive(Clone, Debug, PartialEq)]
pub struct OceanConfig {
    /// Wind-sea spectrum.
    pub spectrum: OceanSpectrum,
    /// Cascades to combine; the first cascade sets the surface resolution.
    pub cascades: Vec<CascadeConfig>,
    /// Slope steepness above which foam appears.
    pub foam_threshold: f64,
}

impl Default for OceanConfig {
    fn default() -> Self {
        Self {
            spectrum: OceanSpectrum::default(),
            cascades: vec![
                CascadeConfig {
                    nx: 16,
                    ny: 16,
                    tile: 32.0,
                    amplitude: 1.0,
                    max_slope: 2.5,
                },
                CascadeConfig {
                    nx: 16,
                    ny: 16,
                    tile: 16.0,
                    amplitude: 0.6,
                    max_slope: 2.5,
                },
                CascadeConfig {
                    nx: 16,
                    ny: 16,
                    tile: 8.0,
                    amplitude: 0.3,
                    max_slope: 2.5,
                },
            ],
            foam_threshold: 0.35,
        }
    }
}

impl OceanConfig {
    /// Validate the configuration.
    pub fn validate(&self) -> FluidResult<()> {
        self.spectrum.validate()?;
        if self.cascades.is_empty() {
            return Err(FluidError::Degenerate(
                "ocean needs at least one cascade",
            ));
        }
        for cascade in &self.cascades {
            cascade.validate()?;
        }
        if !self.foam_threshold.is_finite() || self.foam_threshold <= 0.0 {
            return Err(FluidError::invalid(
                "foam_threshold",
                "foam threshold must be finite and positive",
            ));
        }
        Ok(())
    }
}

/// Signed wavenumber index for grid slot `index` of an `n`-sample axis.
fn signed_index(index: usize, n: usize) -> isize {
    if index <= n / 2 {
        index as isize
    } else {
        index as isize - n as isize
    }
}

/// One FFT cascade with its deterministic initial amplitude spectrum.
#[derive(Clone, Debug, PartialEq)]
pub struct OceanCascade {
    config: CascadeConfig,
    amplitude: Vec<Complex>,
    depth: f64,
    gravity: f64,
}

impl OceanCascade {
    /// Build a cascade for `config` from `spectrum`.
    pub fn new(
        config: CascadeConfig,
        spectrum: &OceanSpectrum,
    ) -> FluidResult<Self> {
        config.validate()?;
        spectrum.validate()?;
        let mut amplitude = build_initial_spectrum(
            config.nx,
            config.ny,
            config.tile,
            spectrum,
        )?;
        for value in &mut amplitude {
            *value = value.scale(config.amplitude);
        }
        Ok(Self {
            config,
            amplitude,
            depth: spectrum.depth,
            gravity: spectrum.gravity,
        })
    }

    /// Cascade configuration.
    pub fn config(&self) -> CascadeConfig {
        self.config
    }

    /// Initial complex amplitude spectrum `h0(k)`.
    pub fn amplitude(&self) -> &[Complex] {
        &self.amplitude
    }

    /// Spectral energy `Σ |h0(k)|^2`.
    pub fn energy(&self) -> f64 {
        spectral_energy(&self.amplitude)
    }

    /// Evaluate height and slopes at `time` seconds.
    ///
    /// Uses the Hermitian pair `h(k,t) = h0(k) e^{iωt} + conj(h0(-k)) e^{-iωt}`
    /// so the inverse FFT is real.
    pub fn evaluate(&self, time: f64) -> FluidResult<CascadeSample> {
        if !time.is_finite() {
            return Err(FluidError::invalid("time", "time must be finite"));
        }
        let nx = self.config.nx;
        let ny = self.config.ny;
        let n = nx * ny;
        let mut height_spec = vec![Complex::zero(); n];
        let mut slope_x_spec = vec![Complex::zero(); n];
        let mut slope_y_spec = vec![Complex::zero(); n];
        let dk = 2.0 * PI / self.config.tile;
        for j in 0..ny {
            for i in 0..nx {
                let nyquist_x = nx.is_multiple_of(2) && i == nx / 2;
                let nyquist_y = ny.is_multiple_of(2) && j == ny / 2;
                if (i == 0 && j == 0) || nyquist_x || nyquist_y {
                    continue;
                }
                let kx = signed_index(i, nx) as f64 * dk;
                let ky = signed_index(j, ny) as f64 * dk;
                let omega = dispersion(
                    (kx * kx + ky * ky).sqrt(),
                    self.depth,
                    self.gravity,
                );
                let neg_i = (nx - i) % nx;
                let neg_j = (ny - j) % ny;
                let pos = Complex::from_angle(omega * time);
                let neg = pos.conj();
                let a = self.amplitude[i + nx * j];
                let b = self.amplitude[neg_i + nx * neg_j].conj();
                let h = a * pos + b * neg;
                // i * k * h
                let sx = Complex::new(-kx * h.im, kx * h.re);
                let sy = Complex::new(-ky * h.im, ky * h.re);
                let idx = i + nx * j;
                height_spec[idx] = h;
                slope_x_spec[idx] = sx;
                slope_y_spec[idx] = sy;
            }
        }
        fft_inverse_2d(&mut height_spec, nx, ny)?;
        fft_inverse_2d(&mut slope_x_spec, nx, ny)?;
        fft_inverse_2d(&mut slope_y_spec, nx, ny)?;
        let cell = self.config.tile / nx as f64;
        let mut height = ScalarField2::new(nx, ny, cell, DVec2::zero())?;
        let mut slope_x = ScalarField2::new(nx, ny, cell, DVec2::zero())?;
        let mut slope_y = ScalarField2::new(nx, ny, cell, DVec2::zero())?;
        for idx in 0..n {
            height.values_mut()[idx] = height_spec[idx].re;
            slope_x.values_mut()[idx] = slope_x_spec[idx].re;
            slope_y.values_mut()[idx] = slope_y_spec[idx].re;
        }
        let mut sample = CascadeSample {
            height,
            slope_x,
            slope_y,
        };
        filter_slopes(&mut sample, self.config.max_slope)?;
        Ok(sample)
    }
}

/// Full ocean simulation: FFT cascades plus optional interactive and coastal
/// fields, implementing the crate determinism contract.
#[derive(Clone, Debug)]
pub struct OceanWorld {
    config: OceanConfig,
    cascades: Vec<OceanCascade>,
    interactive: Option<InteractiveWave>,
    coastal: Option<ShallowWaterGrid>,
    surface: CombinedSurface,
    time: f64,
    step: u64,
}

impl OceanWorld {
    /// Build an ocean world from `config` and evaluate the initial surface at
    /// `t = 0`.
    pub fn new(config: OceanConfig) -> FluidResult<Self> {
        config.validate()?;
        let cascades = config
            .cascades
            .iter()
            .map(|c| OceanCascade::new(*c, &config.spectrum))
            .collect::<FluidResult<Vec<_>>>()?;
        let target = config.cascades[0];
        let cell = target.tile / target.nx as f64;
        let surface = CombinedSurface {
            height: ScalarField2::new(
                target.nx,
                target.ny,
                cell,
                DVec2::zero(),
            )?,
            slope_x: ScalarField2::new(
                target.nx,
                target.ny,
                cell,
                DVec2::zero(),
            )?,
            slope_y: ScalarField2::new(
                target.nx,
                target.ny,
                cell,
                DVec2::zero(),
            )?,
            foam: ScalarField2::new(target.nx, target.ny, cell, DVec2::zero())?,
        };
        let mut world = Self {
            config,
            cascades,
            interactive: None,
            coastal: None,
            surface,
            time: 0.0,
            step: 0,
        };
        world.surface = world.build_surface(0.0)?;
        Ok(world)
    }

    /// Configuration.
    pub fn config(&self) -> &OceanConfig {
        &self.config
    }

    /// Cascades in configuration order.
    pub fn cascades(&self) -> &[OceanCascade] {
        &self.cascades
    }

    /// Simulation time in seconds.
    pub fn time(&self) -> f64 {
        self.time
    }

    /// The most recently evaluated combined surface.
    pub fn surface(&self) -> &CombinedSurface {
        &self.surface
    }

    /// Optional interactive wave field.
    pub fn interactive(&self) -> Option<&InteractiveWave> {
        self.interactive.as_ref()
    }

    /// Mutable access to the interactive wave field.
    pub fn interactive_mut(&mut self) -> Option<&mut InteractiveWave> {
        self.interactive.as_mut()
    }

    /// Optional shallow-water coastal grid.
    pub fn coastal(&self) -> Option<&ShallowWaterGrid> {
        self.coastal.as_ref()
    }

    /// Mutable access to the shallow-water coastal grid.
    pub fn coastal_mut(&mut self) -> Option<&mut ShallowWaterGrid> {
        self.coastal.as_mut()
    }

    /// Attach an interactive wave field and refresh the surface.
    pub fn set_interactive(
        &mut self,
        wave: InteractiveWave,
    ) -> FluidResult<()> {
        self.interactive = Some(wave);
        self.surface = self.build_surface(self.time)?;
        Ok(())
    }

    /// Attach a shallow-water coastal grid and refresh the surface.
    pub fn set_coastal(&mut self, grid: ShallowWaterGrid) -> FluidResult<()> {
        self.coastal = Some(grid);
        self.surface = self.build_surface(self.time)?;
        Ok(())
    }

    /// Sample the combined elevation at `p`, wrapping periodically.
    pub fn height_at(&self, p: DVec2) -> f64 {
        sample_periodic(&self.surface.height, p)
    }

    /// Foam descriptor of the current surface.
    pub fn foam_descriptor(&self) -> FluidResult<FoamDescriptor> {
        foam_descriptor(&self.surface, self.config.foam_threshold)
    }

    /// Spray descriptor of the current surface.
    pub fn spray_descriptor(&self) -> FluidResult<SprayDescriptor> {
        spray_descriptor(
            &self.surface,
            self.config.foam_threshold,
            self.config.spectrum.wind_speed,
        )
    }

    /// Optics descriptor of the current surface.
    pub fn optics_descriptor(
        &self,
        view_dir: DVec3,
        sun_dir: DVec3,
        scatter_color: [f64; 3],
        ior: f64,
    ) -> FluidResult<OceanOptics> {
        optics_descriptor(&self.surface, view_dir, sun_dir, scatter_color, ior)
    }

    fn build_surface(&self, time: f64) -> FluidResult<CombinedSurface> {
        let mut samples = Vec::with_capacity(self.cascades.len());
        for cascade in &self.cascades {
            samples.push(cascade.evaluate(time)?);
        }
        let target = self.config.cascades[0];
        let mut surface =
            combine_cascades(&samples, target.nx, target.ny, target.tile)?;
        if let Some(wave) = &self.interactive {
            let cell = surface.height.h();
            let nx = surface.height.nx();
            let ny = surface.height.ny();
            for j in 0..ny {
                for i in 0..nx {
                    let p = DVec2::new(i as f64 * cell, j as f64 * cell);
                    let idx = i + nx * j;
                    let h = wave.height_at(p);
                    let sx = (wave
                        .height_at(DVec2::new(p.x + 0.5 * cell, p.y))
                        - wave.height_at(DVec2::new(p.x - 0.5 * cell, p.y)))
                        / cell;
                    let sy = (wave
                        .height_at(DVec2::new(p.x, p.y + 0.5 * cell))
                        - wave.height_at(DVec2::new(p.x, p.y - 0.5 * cell)))
                        / cell;
                    surface.height.values_mut()[idx] += h;
                    surface.slope_x.values_mut()[idx] += sx;
                    surface.slope_y.values_mut()[idx] += sy;
                }
            }
        }
        update_foam(&mut surface, self.config.foam_threshold)?;
        Ok(surface)
    }
}

impl Solver for OceanWorld {
    fn step(&mut self, config: &StepConfig) -> FluidResult<Receipt> {
        let sub_dt = config.checked_substep_dt()?;
        let mut max_residual: f64 = 0.0;
        let mut iterations = 0u32;
        let mut converged = true;
        for _ in 0..config.substeps {
            self.time += sub_dt;
            if let Some(wave) = &mut self.interactive {
                wave.step(sub_dt)?;
            }
            if let Some(coastal) = &mut self.coastal {
                let stats = coastal.step(sub_dt)?;
                max_residual = max_residual.max(stats.max_residual);
                iterations = iterations.saturating_add(stats.iterations);
                converged = converged && stats.converged;
            }
            self.surface = self.build_surface(self.time)?;
            iterations =
                iterations.saturating_add(self.cascades.len().max(1) as u32);
        }
        self.step += 1;
        let hash = self.state_hash();
        Ok(Receipt::new(
            self.step,
            config.dt,
            max_residual,
            iterations,
            converged,
            hash,
        ))
    }

    fn checkpoint(&self) -> Vec<u8> {
        let mut writer = CheckpointWriter::new();
        let s = &self.config.spectrum;
        writer
            .f64(s.wind_speed)
            .f64(s.wind_direction.x)
            .f64(s.wind_direction.y)
            .f64(s.fetch)
            .f64(s.depth)
            .f64(s.gravity)
            .f64(s.wave_scale)
            .u64(s.seed)
            .usize(self.config.cascades.len());
        for cascade in &self.config.cascades {
            writer
                .usize(cascade.nx)
                .usize(cascade.ny)
                .f64(cascade.tile)
                .f64(cascade.amplitude)
                .f64(cascade.max_slope);
        }
        writer
            .f64(self.config.foam_threshold)
            .f64(self.time)
            .u64(self.step);
        match &self.interactive {
            Some(wave) => {
                let bytes = wave.checkpoint_bytes();
                writer.bool(true).usize(bytes.len()).bytes(&bytes);
            }
            None => {
                writer.bool(false);
            }
        }
        match &self.coastal {
            Some(grid) => {
                let bytes = grid.checkpoint_bytes();
                writer.bool(true).usize(bytes.len()).bytes(&bytes);
            }
            None => {
                writer.bool(false);
            }
        }
        writer.finish()
    }

    fn restore(&mut self, bytes: &[u8]) -> Result<(), CheckpointError> {
        let mut reader = CheckpointReader::open(bytes)?;
        let spectrum = OceanSpectrum {
            wind_speed: reader.f64()?,
            wind_direction: DVec2::new(reader.f64()?, reader.f64()?),
            fetch: reader.f64()?,
            depth: reader.f64()?,
            gravity: reader.f64()?,
            wave_scale: reader.f64()?,
            seed: reader.u64()?,
        };
        let cascade_count = reader.usize()?;
        if cascade_count > 1024 {
            return Err(CheckpointError::Malformed("too many ocean cascades"));
        }
        let mut cascades = Vec::with_capacity(cascade_count);
        for _ in 0..cascade_count {
            cascades.push(CascadeConfig {
                nx: reader.usize()?,
                ny: reader.usize()?,
                tile: reader.f64()?,
                amplitude: reader.f64()?,
                max_slope: reader.f64()?,
            });
        }
        let config = OceanConfig {
            spectrum,
            cascades,
            foam_threshold: reader.f64()?,
        };
        config.validate().map_err(|_| {
            CheckpointError::Malformed("ocean configuration is invalid")
        })?;
        let time = reader.f64()?;
        let step = reader.u64()?;
        let interactive = if reader.bool()? {
            let len = reader.usize()?;
            let payload = reader.take(len)?;
            Some(InteractiveWave::from_checkpoint_bytes(payload).map_err(
                |_| {
                    CheckpointError::Malformed(
                        "interactive wave payload is invalid",
                    )
                },
            )?)
        } else {
            None
        };
        let coastal = if reader.bool()? {
            let len = reader.usize()?;
            let payload = reader.take(len)?;
            Some(ShallowWaterGrid::from_checkpoint_bytes(payload).map_err(
                |_| {
                    CheckpointError::Malformed(
                        "coastal grid payload is invalid",
                    )
                },
            )?)
        } else {
            None
        };
        reader.finish()?;
        if !time.is_finite() {
            return Err(CheckpointError::Malformed("ocean time is not finite"));
        }
        let mut world = OceanWorld::new(config).map_err(|_| {
            CheckpointError::Malformed("ocean configuration is degenerate")
        })?;
        world.time = time;
        world.step = step;
        world.interactive = interactive;
        world.coastal = coastal;
        world.surface = world.build_surface(time).map_err(|_| {
            CheckpointError::Malformed("ocean surface cannot be reconstructed")
        })?;
        *self = world;
        Ok(())
    }

    fn state_hash(&self) -> u64 {
        let mut hash = hash_combine(
            self.surface.height.state_hash(),
            self.surface.slope_x.state_hash(),
        );
        hash = hash_combine(hash, self.surface.slope_y.state_hash());
        hash = hash_combine(hash, self.surface.foam.state_hash());
        hash = hash_combine(hash, hash_u64s(&[self.step, self.time.to_bits()]));
        if let Some(wave) = &self.interactive {
            hash = hash_combine(hash, wave.state_hash());
        }
        if let Some(coastal) = &self.coastal {
            hash = hash_combine(hash, coastal.state_hash());
        }
        hash
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn small_config() -> OceanConfig {
        OceanConfig {
            spectrum: OceanSpectrum {
                seed: 13,
                ..OceanSpectrum::default()
            },
            cascades: vec![
                CascadeConfig {
                    nx: 16,
                    ny: 16,
                    tile: 32.0,
                    amplitude: 1.0,
                    max_slope: 2.5,
                },
                CascadeConfig {
                    nx: 8,
                    ny: 8,
                    tile: 16.0,
                    amplitude: 0.5,
                    max_slope: 2.5,
                },
            ],
            foam_threshold: 0.35,
        }
    }

    #[test]
    fn configuration_is_validated() {
        let mut cfg = small_config();
        cfg.cascades.clear();
        assert!(OceanWorld::new(cfg).is_err());
        let mut cfg = small_config();
        cfg.cascades[0].nx = 16;
        cfg.cascades[0].ny = 8;
        assert!(OceanWorld::new(cfg).is_err());
        let mut cfg = small_config();
        cfg.foam_threshold = 0.0;
        assert!(OceanWorld::new(cfg).is_err());
        assert!(OceanWorld::new(small_config()).is_ok());
    }

    #[test]
    fn surface_has_energy_and_grows_with_wind() {
        let mut weak = small_config();
        weak.spectrum.wind_speed = 4.0;
        let mut strong = small_config();
        strong.spectrum.wind_speed = 16.0;
        let weak_world = OceanWorld::new(weak).unwrap();
        let strong_world = OceanWorld::new(strong).unwrap();
        let energy = |world: &OceanWorld| -> f64 {
            world.surface().height.values().iter().map(|h| h * h).sum()
        };
        assert!(energy(&strong_world) > energy(&weak_world));
        assert!(
            strong_world
                .surface()
                .height
                .values()
                .iter()
                .all(|h| h.is_finite())
        );
        let desc = strong_world.foam_descriptor().unwrap();
        assert!(desc.max_steepness > 0.0);
    }

    #[test]
    fn cascade_evaluation_is_deterministic_and_slope_limited() {
        let cfg = small_config();
        let cascade =
            OceanCascade::new(cfg.cascades[0], &cfg.spectrum).unwrap();
        let a = cascade.evaluate(1.25).unwrap();
        let b = cascade.evaluate(1.25).unwrap();
        assert_eq!(a, b);
        for idx in 0..a.height.values().len() {
            let sx = a.slope_x.values()[idx];
            let sy = a.slope_y.values()[idx];
            assert!((sx * sx + sy * sy).sqrt() <= 2.5 + 1e-9);
        }
        assert!(cascade.evaluate(f64::NAN).is_err());
    }

    #[test]
    fn two_runs_produce_identical_hashes() {
        let mut a = OceanWorld::new(small_config()).unwrap();
        let mut b = OceanWorld::new(small_config()).unwrap();
        let step = StepConfig {
            dt: 1.0 / 30.0,
            substeps: 1,
            solver_iterations: 4,
            seed: 0,
        };
        for _ in 0..4 {
            let ra = a.step(&step).unwrap();
            let rb = b.step(&step).unwrap();
            assert_eq!(ra.state_hash, rb.state_hash);
            assert_eq!(ra.iterations, rb.iterations);
        }
        assert_eq!(a.state_hash(), b.state_hash());
        assert!(a.time() > 0.0);
        let spray = a.spray_descriptor().unwrap();
        assert!(spray.emission_rate.is_finite());
        let optics = a
            .optics_descriptor(
                DVec3::new(0.0, 1.0, 0.0),
                DVec3::new(0.2, 0.8, 0.5),
                [0.05, 0.3, 0.4],
                1.33,
            )
            .unwrap();
        assert!(optics.fresnel.is_finite());
    }

    #[test]
    fn checkpoint_roundtrip_reproduces_future_steps() {
        let mut world = OceanWorld::new(small_config()).unwrap();
        let step = StepConfig {
            dt: 1.0 / 20.0,
            substeps: 1,
            solver_iterations: 4,
            seed: 0,
        };
        world.step(&step).unwrap();
        let payload = world.checkpoint();
        let mut restored = OceanWorld::new(small_config()).unwrap();
        restored.restore(&payload).unwrap();
        assert_eq!(restored.state_hash(), world.state_hash());
        assert_eq!(restored.time(), world.time());
        let expected = world.step(&step).unwrap();
        let actual = restored.step(&step).unwrap();
        assert_eq!(actual.state_hash, expected.state_hash);
        let mut broken = payload.clone();
        let last = broken.len() - 1;
        broken[last] ^= 0xFF;
        assert!(restored.restore(&broken).is_err());
    }

    #[test]
    fn interactive_and_coastal_layers_step_and_checkpoint() {
        let mut world = OceanWorld::new(small_config()).unwrap();
        let mut wave = InteractiveWave::new(
            8,
            8,
            2.0,
            DVec2::zero(),
            InteractiveWaveConfig::default(),
        )
        .unwrap();
        wave.add_impulse(DVec2::new(7.0, 7.0), 4.0, 0.6).unwrap();
        world.set_interactive(wave).unwrap();
        let bed = ScalarField2::new(8, 8, 2.0, DVec2::zero()).unwrap();
        let mut coastal =
            ShallowWaterGrid::new(bed, 1.0, ShallowWaterParams::default())
                .unwrap();
        coastal
            .add_disturbance(DVec2::new(6.0, 6.0), 4.0, 0.3)
            .unwrap();
        world.set_coastal(coastal).unwrap();
        let step = StepConfig {
            dt: 1.0 / 30.0,
            substeps: 1,
            solver_iterations: 4,
            seed: 0,
        };
        let receipt = world.step(&step).unwrap();
        assert!(receipt.converged);
        assert!(receipt.max_residual.is_finite());
        assert!(world.height_at(DVec2::new(2.0, 2.0)).is_finite());
        assert!(world.interactive().is_some());
        assert!(world.coastal().is_some());
        let desc = world.coastal().unwrap().descriptor();
        assert!(desc.wet_cells > 0);
        let payload = world.checkpoint();
        let mut restored = OceanWorld::new(small_config()).unwrap();
        restored.restore(&payload).unwrap();
        assert_eq!(restored.state_hash(), world.state_hash());
        assert!(restored.interactive().is_some());
        assert!(restored.coastal().is_some());
        let next_world = world.step(&step).unwrap();
        let next_restored = restored.step(&step).unwrap();
        assert_eq!(next_world.state_hash, next_restored.state_hash);
    }
}
