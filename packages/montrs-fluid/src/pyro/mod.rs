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

//! Smoke and fire on a staggered MAC grid.
//!
//! | Submodule | Purpose |
//! |-----------|---------|
//! | [`step`] | buoyancy, vorticity confinement, scalar advection/diffusion and fuel reaction |
//! | [`effects`] | dust, plume, electric arcs, cryo, frost and ember descriptors/helpers |
//!
//! One substep is: semi-Lagrangian velocity self-advection, buoyancy from
//! temperature and smoke weight, vorticity confinement, pressure projection on
//! the active (smoke/temperature/fuel) cells, scalar advection, diffusion and
//! reaction. Fuel above the ignition temperature burns at `burn_rate`,
//! releasing heat and smoke; temperature cools toward ambient and smoke decays.
//!
//! Every pass visits cells and faces in index order and uses no clock or
//! unseeded randomness, so state hashes are reproducible.

pub mod effects;
pub mod step;

use crate::{
    core::{
        CheckpointError, CheckpointReader, CheckpointWriter, Receipt, Solver,
        StepConfig, hash_combine, hash_u64s,
    },
    error::{FluidError, FluidResult},
    field::ScalarField3,
    mac::MacGrid,
    sparse::SolveStats,
};
pub use effects::{
    ArcParams, CryoDescriptor, CryoParams, DustDescriptor, DustParams,
    ElectricArc, Ember, EmberParams, FrostDescriptor, PlumeDescriptor,
    PlumeParams, cryo_descriptor, dust_descriptor, frost_descriptor,
    generate_electric_arc, plume_descriptor, spawn_embers, step_ember,
};
use montrs_math::DVec3;
pub use step::{
    ReactionStats, advect_scalar, apply_buoyancy, apply_vorticity_confinement,
    diffuse_scalar, react,
};

/// Parameters of a [`PyroWorld`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PyroParams {
    /// Downward gravitational acceleration applied to smoke weight.
    pub gravity: f64,
    /// Ambient temperature; temperature relaxes toward this value.
    pub ambient_temperature: f64,
    /// Minimum temperature at which fuel ignites.
    pub ignition_temperature: f64,
    /// Vertical acceleration per kelvin above ambient.
    pub buoyancy: f64,
    /// Vorticity-confinement strength.
    pub vorticity_confinement: f64,
    /// Fraction of fuel burnt per second above ignition.
    pub burn_rate: f64,
    /// Heat added per unit of burnt fuel.
    pub heat_release: f64,
    /// Smoke produced per unit of burnt fuel.
    pub smoke_yield: f64,
    /// Fraction of temperature excess removed per second.
    pub cooling: f64,
    /// Fraction of smoke removed per second.
    pub smoke_decay: f64,
    /// Temperature diffusion coefficient.
    pub temperature_diffusion: f64,
    /// Smoke diffusion coefficient.
    pub smoke_diffusion: f64,
    /// Cells with smoke above this value take part in projection.
    pub smoke_threshold: f64,
    /// Cells with fuel above this value take part in projection.
    pub fuel_threshold: f64,
    /// Pressure-solve residual tolerance.
    pub pressure_tolerance: f64,
}

impl Default for PyroParams {
    fn default() -> Self {
        Self {
            gravity: 9.81,
            ambient_temperature: 300.0,
            ignition_temperature: 500.0,
            buoyancy: 0.08,
            vorticity_confinement: 0.2,
            burn_rate: 1.5,
            heat_release: 120.0,
            smoke_yield: 0.35,
            cooling: 0.15,
            smoke_decay: 0.02,
            temperature_diffusion: 0.005,
            smoke_diffusion: 0.002,
            smoke_threshold: 1e-4,
            fuel_threshold: 1e-4,
            pressure_tolerance: 1e-6,
        }
    }
}

impl PyroParams {
    /// Validate every parameter.
    pub fn validate(&self) -> FluidResult<()> {
        if !self.ambient_temperature.is_finite()
            || self.ambient_temperature <= 0.0
        {
            return Err(FluidError::invalid(
                "ambient_temperature",
                "ambient temperature must be finite and positive",
            ));
        }
        if !self.ignition_temperature.is_finite()
            || self.ignition_temperature <= self.ambient_temperature
        {
            return Err(FluidError::invalid(
                "ignition_temperature",
                "ignition temperature must be finite and above ambient",
            ));
        }
        if !self.pressure_tolerance.is_finite()
            || self.pressure_tolerance <= 0.0
        {
            return Err(FluidError::invalid(
                "pressure_tolerance",
                "pressure tolerance must be finite and positive",
            ));
        }
        for (name, value) in [
            ("gravity", self.gravity),
            ("buoyancy", self.buoyancy),
            ("vorticity_confinement", self.vorticity_confinement),
            ("burn_rate", self.burn_rate),
            ("heat_release", self.heat_release),
            ("smoke_yield", self.smoke_yield),
            ("cooling", self.cooling),
            ("smoke_decay", self.smoke_decay),
            ("temperature_diffusion", self.temperature_diffusion),
            ("smoke_diffusion", self.smoke_diffusion),
            ("smoke_threshold", self.smoke_threshold),
            ("fuel_threshold", self.fuel_threshold),
        ] {
            if !value.is_finite() || value < 0.0 {
                return Err(FluidError::invalid(
                    name,
                    "pyro parameter must be finite and non-negative",
                ));
            }
        }
        Ok(())
    }
}

/// Staggered-grid smoke/fire simulation implementing the determinism contract.
#[derive(Clone, Debug)]
pub struct PyroWorld {
    grid: MacGrid,
    smoke: ScalarField3,
    temperature: ScalarField3,
    fuel: ScalarField3,
    params: PyroParams,
    step: u64,
    last_stats: SolveStats,
    last_reaction: ReactionStats,
}

impl PyroWorld {
    /// Create an ambient-temperature, fuel-free world on an `nx * ny * nz` grid.
    pub fn new(
        nx: usize,
        ny: usize,
        nz: usize,
        h: f64,
        origin: DVec3,
        params: PyroParams,
    ) -> FluidResult<Self> {
        params.validate()?;
        let grid = MacGrid::new(nx, ny, nz, h, origin)?;
        let smoke = ScalarField3::new(nx, ny, nz, h, origin)?;
        let mut temperature = ScalarField3::new(nx, ny, nz, h, origin)?;
        temperature.fill(params.ambient_temperature);
        let fuel = ScalarField3::new(nx, ny, nz, h, origin)?;
        Ok(Self {
            grid,
            smoke,
            temperature,
            fuel,
            params,
            step: 0,
            last_stats: SolveStats {
                iterations: 0,
                residual: 0.0,
                converged: true,
            },
            last_reaction: ReactionStats::default(),
        })
    }

    /// Parameters.
    pub fn params(&self) -> PyroParams {
        self.params
    }

    /// Velocity grid.
    pub fn grid(&self) -> &MacGrid {
        &self.grid
    }

    /// Mutable velocity grid.
    pub fn grid_mut(&mut self) -> &mut MacGrid {
        &mut self.grid
    }

    /// Smoke concentration field.
    pub fn smoke(&self) -> &ScalarField3 {
        &self.smoke
    }

    /// Mutable smoke field.
    pub fn smoke_mut(&mut self) -> &mut ScalarField3 {
        &mut self.smoke
    }

    /// Temperature field.
    pub fn temperature(&self) -> &ScalarField3 {
        &self.temperature
    }

    /// Mutable temperature field.
    pub fn temperature_mut(&mut self) -> &mut ScalarField3 {
        &mut self.temperature
    }

    /// Fuel field.
    pub fn fuel(&self) -> &ScalarField3 {
        &self.fuel
    }

    /// Mutable fuel field.
    pub fn fuel_mut(&mut self) -> &mut ScalarField3 {
        &mut self.fuel
    }

    /// Last pressure-solve statistics.
    pub fn last_stats(&self) -> SolveStats {
        self.last_stats
    }

    /// Last reaction statistics.
    pub fn last_reaction(&self) -> ReactionStats {
        self.last_reaction
    }

    /// Total fuel in the domain.
    pub fn total_fuel(&self) -> f64 {
        self.fuel.values().iter().sum()
    }

    /// Total smoke in the domain.
    pub fn total_smoke(&self) -> f64 {
        self.smoke.values().iter().sum()
    }

    /// Largest temperature in the domain.
    pub fn max_temperature(&self) -> f64 {
        self.temperature
            .max()
            .unwrap_or(self.params.ambient_temperature)
    }

    /// Add a bell-shaped fuel source.
    pub fn add_fuel(
        &mut self,
        center: DVec3,
        radius: f64,
        amount: f64,
    ) -> FluidResult<()> {
        if !center.is_finite() || !radius.is_finite() || radius <= 0.0 {
            return Err(FluidError::invalid(
                "sphere",
                "centre must be finite and radius finite and positive",
            ));
        }
        if !amount.is_finite() || amount < 0.0 {
            return Err(FluidError::invalid(
                "amount",
                "fuel amount must be finite and non-negative",
            ));
        }
        let inv_r2 = 1.0 / (radius * radius);
        let origin = self.grid.origin;
        let h = self.grid.h;
        let nx = self.grid.nx;
        let ny = self.grid.ny;
        let nz = self.grid.nz;
        for k in 0..nz {
            for j in 0..ny {
                for i in 0..nx {
                    let p = DVec3::new(
                        origin.x + (i as f64 + 0.5) * h,
                        origin.y + (j as f64 + 0.5) * h,
                        origin.z + (k as f64 + 0.5) * h,
                    );
                    let d2 = (p - center).length_squared();
                    if d2 < radius * radius {
                        let falloff = 1.0 - d2 * inv_r2;
                        let idx = i + nx * (j + ny * k);
                        self.fuel.values_mut()[idx] +=
                            amount * falloff * falloff;
                    }
                }
            }
        }
        Ok(())
    }

    /// Add a bell-shaped smoke source.
    pub fn add_smoke(
        &mut self,
        center: DVec3,
        radius: f64,
        amount: f64,
    ) -> FluidResult<()> {
        if !center.is_finite() || !radius.is_finite() || radius <= 0.0 {
            return Err(FluidError::invalid(
                "sphere",
                "centre must be finite and radius finite and positive",
            ));
        }
        if !amount.is_finite() || amount < 0.0 {
            return Err(FluidError::invalid(
                "amount",
                "smoke amount must be finite and non-negative",
            ));
        }
        let mut updates = Vec::new();
        let nx = self.grid.nx;
        let ny = self.grid.ny;
        let nz = self.grid.nz;
        let origin = self.grid.origin;
        let h = self.grid.h;
        let inv_r2 = 1.0 / (radius * radius);
        for k in 0..nz {
            for j in 0..ny {
                for i in 0..nx {
                    let p = DVec3::new(
                        origin.x + (i as f64 + 0.5) * h,
                        origin.y + (j as f64 + 0.5) * h,
                        origin.z + (k as f64 + 0.5) * h,
                    );
                    let d2 = (p - center).length_squared();
                    if d2 < radius * radius {
                        let falloff = 1.0 - d2 * inv_r2;
                        let idx = i + nx * (j + ny * k);
                        updates.push((idx, amount * falloff * falloff));
                    }
                }
            }
        }
        for (idx, delta) in updates {
            self.smoke.values_mut()[idx] += delta;
        }
        Ok(())
    }

    /// Add a bell-shaped temperature source (can be negative for cryo).
    pub fn add_heat(
        &mut self,
        center: DVec3,
        radius: f64,
        delta: f64,
    ) -> FluidResult<()> {
        if !center.is_finite() || !radius.is_finite() || radius <= 0.0 {
            return Err(FluidError::invalid(
                "sphere",
                "centre must be finite and radius finite and positive",
            ));
        }
        if !delta.is_finite() {
            return Err(FluidError::invalid(
                "delta",
                "temperature delta must be finite",
            ));
        }
        let mut updates = Vec::new();
        let nx = self.grid.nx;
        let ny = self.grid.ny;
        let nz = self.grid.nz;
        let origin = self.grid.origin;
        let h = self.grid.h;
        let inv_r2 = 1.0 / (radius * radius);
        for k in 0..nz {
            for j in 0..ny {
                for i in 0..nx {
                    let p = DVec3::new(
                        origin.x + (i as f64 + 0.5) * h,
                        origin.y + (j as f64 + 0.5) * h,
                        origin.z + (k as f64 + 0.5) * h,
                    );
                    let d2 = (p - center).length_squared();
                    if d2 < radius * radius {
                        let falloff = 1.0 - d2 * inv_r2;
                        let idx = i + nx * (j + ny * k);
                        updates.push((idx, delta * falloff * falloff));
                    }
                }
            }
        }
        for (idx, delta) in updates {
            let value = self.temperature.values()[idx] + delta;
            self.temperature.values_mut()[idx] = if value.is_finite() {
                value.max(0.0)
            } else {
                self.params.ambient_temperature
            };
        }
        Ok(())
    }

    /// Raise every cell inside `radius` to at least `ignition_temperature + 1`.
    pub fn ignite(&mut self, center: DVec3, radius: f64) -> FluidResult<()> {
        if !center.is_finite() || !radius.is_finite() || radius <= 0.0 {
            return Err(FluidError::invalid(
                "sphere",
                "centre must be finite and radius finite and positive",
            ));
        }
        let target = self.params.ignition_temperature + 1.0;
        let mut updates = Vec::new();
        let nx = self.grid.nx;
        let ny = self.grid.ny;
        let nz = self.grid.nz;
        let origin = self.grid.origin;
        let h = self.grid.h;
        for k in 0..nz {
            for j in 0..ny {
                for i in 0..nx {
                    let p = DVec3::new(
                        origin.x + (i as f64 + 0.5) * h,
                        origin.y + (j as f64 + 0.5) * h,
                        origin.z + (k as f64 + 0.5) * h,
                    );
                    let d2 = (p - center).length_squared();
                    if d2 < radius * radius {
                        let idx = i + nx * (j + ny * k);
                        if self.temperature.values()[idx] < target {
                            updates.push(idx);
                        }
                    }
                }
            }
        }
        for idx in updates {
            self.temperature.values_mut()[idx] = target;
        }
        Ok(())
    }

    fn active_mask(&self) -> Vec<bool> {
        let n = self.grid.cell_count();
        let mut active = vec![false; n];
        let ambient = self.params.ambient_temperature;
        for (idx, slot) in active.iter_mut().enumerate() {
            let smoke = self.smoke.values()[idx];
            let temp = self.temperature.values()[idx];
            let fuel = self.fuel.values()[idx];
            *slot = smoke > self.params.smoke_threshold
                || temp > ambient + 1e-6
                || fuel > self.params.fuel_threshold;
        }
        active
    }

    fn substep(&mut self, dt: f64, iterations: u32) -> FluidResult<SolveStats> {
        self.grid.advect(dt)?;
        apply_buoyancy(
            &mut self.grid,
            &self.temperature,
            &self.smoke,
            &self.params,
            dt,
        )?;
        apply_vorticity_confinement(&mut self.grid, &self.params, dt)?;
        let active = self.active_mask();
        let stats = self.grid.project(
            &active,
            iterations,
            self.params.pressure_tolerance,
        )?;

        let temp = advect_scalar(&self.grid, &self.temperature, dt)?;
        let smoke = advect_scalar(&self.grid, &self.smoke, dt)?;
        let fuel = advect_scalar(&self.grid, &self.fuel, dt)?;
        self.temperature = temp;
        self.smoke = smoke;
        self.fuel = fuel;

        diffuse_scalar(
            &mut self.temperature,
            self.params.temperature_diffusion,
            dt,
        )?;
        diffuse_scalar(&mut self.smoke, self.params.smoke_diffusion, dt)?;
        self.last_reaction = react(
            &mut self.temperature,
            &mut self.smoke,
            &mut self.fuel,
            &self.params,
            dt,
        )?;
        Ok(stats)
    }
}

impl Solver for PyroWorld {
    fn step(&mut self, config: &StepConfig) -> FluidResult<Receipt> {
        let sub_dt = config.checked_substep_dt()?;
        let mut max_residual: f64 = 0.0;
        let mut iterations = 0u32;
        let mut converged = true;
        let mut iterations_done = 0u32;
        for _ in 0..config.substeps {
            let stats = self.substep(sub_dt, config.solver_iterations)?;
            self.last_stats = stats;
            max_residual = max_residual.max(stats.residual);
            iterations = iterations.saturating_add(stats.iterations);
            iterations_done = iterations_done.saturating_add(1);
            converged = converged && stats.converged;
        }
        self.step += 1;
        let hash = self.state_hash();
        Ok(Receipt::new(
            self.step,
            config.dt,
            max_residual,
            iterations.max(iterations_done),
            converged,
            hash,
        ))
    }

    fn checkpoint(&self) -> Vec<u8> {
        let mut writer = CheckpointWriter::new();
        writer
            .usize(self.grid.nx)
            .usize(self.grid.ny)
            .usize(self.grid.nz)
            .f64(self.grid.h)
            .f64(self.grid.origin.x)
            .f64(self.grid.origin.y)
            .f64(self.grid.origin.z)
            .f64_slice(&self.grid.u)
            .f64_slice(&self.grid.v)
            .f64_slice(&self.grid.w)
            .f64_slice(&self.grid.au)
            .f64_slice(&self.grid.av)
            .f64_slice(&self.grid.aw)
            .f64_slice(self.smoke.values())
            .f64_slice(self.temperature.values())
            .f64_slice(self.fuel.values());
        let p = &self.params;
        writer
            .f64(p.gravity)
            .f64(p.ambient_temperature)
            .f64(p.ignition_temperature)
            .f64(p.buoyancy)
            .f64(p.vorticity_confinement)
            .f64(p.burn_rate)
            .f64(p.heat_release)
            .f64(p.smoke_yield)
            .f64(p.cooling)
            .f64(p.smoke_decay)
            .f64(p.temperature_diffusion)
            .f64(p.smoke_diffusion)
            .f64(p.smoke_threshold)
            .f64(p.fuel_threshold)
            .f64(p.pressure_tolerance)
            .u64(self.step);
        writer.finish()
    }

    fn restore(&mut self, bytes: &[u8]) -> Result<(), CheckpointError> {
        let mut reader = CheckpointReader::open(bytes)?;
        let nx = reader.usize()?;
        let ny = reader.usize()?;
        let nz = reader.usize()?;
        let h = reader.f64()?;
        let origin = DVec3::new(reader.f64()?, reader.f64()?, reader.f64()?);
        let mut grid = MacGrid::new(nx, ny, nz, h, origin).map_err(|_| {
            CheckpointError::Malformed("pyro grid is degenerate")
        })?;
        let u = reader.f64_vec()?;
        let v = reader.f64_vec()?;
        let w = reader.f64_vec()?;
        let au = reader.f64_vec()?;
        let av = reader.f64_vec()?;
        let aw = reader.f64_vec()?;
        if u.len() != grid.u_len()
            || v.len() != grid.v_len()
            || w.len() != grid.w_len()
            || au.len() != grid.u_len()
            || av.len() != grid.v_len()
            || aw.len() != grid.w_len()
        {
            return Err(CheckpointError::Malformed("pyro grid size mismatch"));
        }
        grid.u = u;
        grid.v = v;
        grid.w = w;
        grid.au = au;
        grid.av = av;
        grid.aw = aw;
        let smoke_values = reader.f64_vec()?;
        let temperature_values = reader.f64_vec()?;
        let fuel_values = reader.f64_vec()?;
        let count = nx
            .checked_mul(ny)
            .and_then(|v| v.checked_mul(nz))
            .ok_or(CheckpointError::Malformed("pyro grid is too large"))?;
        if smoke_values.len() != count
            || temperature_values.len() != count
            || fuel_values.len() != count
        {
            return Err(CheckpointError::Malformed(
                "pyro field length mismatch",
            ));
        }
        let params = PyroParams {
            gravity: reader.f64()?,
            ambient_temperature: reader.f64()?,
            ignition_temperature: reader.f64()?,
            buoyancy: reader.f64()?,
            vorticity_confinement: reader.f64()?,
            burn_rate: reader.f64()?,
            heat_release: reader.f64()?,
            smoke_yield: reader.f64()?,
            cooling: reader.f64()?,
            smoke_decay: reader.f64()?,
            temperature_diffusion: reader.f64()?,
            smoke_diffusion: reader.f64()?,
            smoke_threshold: reader.f64()?,
            fuel_threshold: reader.f64()?,
            pressure_tolerance: reader.f64()?,
        };
        params.validate().map_err(|_| {
            CheckpointError::Malformed("pyro parameters are invalid")
        })?;
        let step = reader.u64()?;
        reader.finish()?;
        let mut smoke =
            ScalarField3::new(nx, ny, nz, h, origin).map_err(|_| {
                CheckpointError::Malformed("pyro smoke field is degenerate")
            })?;
        let mut temperature = ScalarField3::new(nx, ny, nz, h, origin)
            .map_err(|_| {
                CheckpointError::Malformed(
                    "pyro temperature field is degenerate",
                )
            })?;
        let mut fuel =
            ScalarField3::new(nx, ny, nz, h, origin).map_err(|_| {
                CheckpointError::Malformed("pyro fuel field is degenerate")
            })?;
        smoke.values_mut().copy_from_slice(&smoke_values);
        temperature
            .values_mut()
            .copy_from_slice(&temperature_values);
        fuel.values_mut().copy_from_slice(&fuel_values);
        self.grid = grid;
        self.smoke = smoke;
        self.temperature = temperature;
        self.fuel = fuel;
        self.params = params;
        self.step = step;
        self.last_stats = SolveStats {
            iterations: 0,
            residual: 0.0,
            converged: true,
        };
        self.last_reaction = ReactionStats::default();
        Ok(())
    }

    fn state_hash(&self) -> u64 {
        let mut hash = hash_combine(
            self.smoke.state_hash(),
            self.temperature.state_hash(),
        );
        hash = hash_combine(hash, self.fuel.state_hash());
        hash = hash_combine(hash, hash_u64s(&[self.step]));
        for array in [
            &self.grid.u,
            &self.grid.v,
            &self.grid.w,
            &self.grid.au,
            &self.grid.av,
            &self.grid.aw,
        ] {
            let mut values = Vec::with_capacity(array.len() + 2);
            values.extend_from_slice(array);
            hash = hash_combine(hash, crate::core::hash_f64s(&values));
        }
        hash
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn world() -> PyroWorld {
        PyroWorld::new(6, 8, 6, 1.0, DVec3::zero(), PyroParams::default())
            .unwrap()
    }

    fn config() -> StepConfig {
        StepConfig {
            dt: 1.0 / 60.0,
            substeps: 1,
            solver_iterations: 12,
            seed: 0,
        }
    }

    #[test]
    fn construction_and_parameters_are_validated() {
        assert!(
            PyroWorld::new(1, 4, 4, 1.0, DVec3::zero(), PyroParams::default())
                .is_err()
        );
        let params = PyroParams {
            ambient_temperature: 0.0,
            ..PyroParams::default()
        };
        assert!(params.validate().is_err());
        let params = PyroParams {
            ignition_temperature: 200.0,
            ..PyroParams::default()
        };
        assert!(params.validate().is_err());
        let params = PyroParams {
            pressure_tolerance: 0.0,
            ..PyroParams::default()
        };
        assert!(params.validate().is_err());
        let mut w = world();
        assert!(w.add_fuel(DVec3::zero(), 0.0, 1.0).is_err());
        assert!(w.add_smoke(DVec3::zero(), 1.0, -1.0).is_err());
        assert!(w.add_heat(DVec3::zero(), 1.0, f64::NAN).is_err());
        assert!(w.ignite(DVec3::zero(), 0.0).is_err());
    }

    #[test]
    fn hot_smoke_rises_under_buoyancy() {
        let mut w = world();
        let center = w.grid().cell_center(2, 1, 2);
        w.add_smoke(center, 2.0, 1.0).unwrap();
        w.add_heat(center, 2.0, 400.0).unwrap();
        let mean_height = |world: &PyroWorld| -> f64 {
            let smoke = world.smoke();
            let mut weighted_y = 0.0;
            let mut total = 0.0;
            for k in 0..smoke.nz() {
                for j in 0..smoke.ny() {
                    for i in 0..smoke.nx() {
                        let value = smoke.get(i, j, k).unwrap();
                        weighted_y += value * j as f64;
                        total += value;
                    }
                }
            }
            if total > 0.0 { weighted_y / total } else { 0.0 }
        };
        let initial = mean_height(&w);
        for _ in 0..30 {
            w.step(&config()).unwrap();
        }
        let mean_y = mean_height(&w);
        assert!(
            mean_y > initial + 0.2,
            "smoke did not rise: initial {initial}, mean {mean_y}"
        );
        assert!(w.grid().max_abs_velocity().is_finite());
    }

    #[test]
    fn fuel_burns_above_ignition_and_creates_smoke() {
        let mut w = world();
        let center = w.grid().cell_center(3, 2, 3);
        w.add_fuel(center, 2.0, 1.0).unwrap();
        let before = w.total_fuel();
        w.ignite(center, 2.0).unwrap();
        w.step(&config()).unwrap();
        assert!(w.last_reaction().burned_fuel > 0.0);
        assert!(w.total_fuel() < before);
        assert!(w.total_smoke() > 0.0);
        assert!(w.max_temperature() > w.params().ambient_temperature);
    }

    #[test]
    fn cold_smoke_sinks_and_empty_world_steps_safely() {
        let mut w = world();
        let center = w.grid().cell_center(2, 5, 2);
        w.add_smoke(center, 2.0, 1.0).unwrap();
        for _ in 0..4 {
            w.step(&config()).unwrap();
        }
        let mut weighted_y = 0.0;
        let mut total = 0.0;
        for k in 0..w.smoke().nz() {
            for j in 0..w.smoke().ny() {
                for i in 0..w.smoke().nx() {
                    let value = w.smoke().get(i, j, k).unwrap();
                    weighted_y += value * j as f64;
                    total += value;
                }
            }
        }
        assert!(total > 0.0);
        assert!(weighted_y / total < 5.0);

        let mut empty = world();
        let receipt = empty.step(&config()).unwrap();
        assert_eq!(receipt.step, 1);
        assert!(receipt.converged);
        assert_eq!(empty.total_smoke(), 0.0);
    }

    #[test]
    fn two_runs_produce_identical_hashes() {
        let mut a = world();
        let mut b = world();
        for w in [&mut a, &mut b] {
            let center = w.grid().cell_center(3, 2, 3);
            w.add_fuel(center, 2.0, 0.8).unwrap();
            w.add_heat(center, 2.0, 300.0).unwrap();
            w.ignite(center, 1.5).unwrap();
        }
        for _ in 0..4 {
            let ra = a.step(&config()).unwrap();
            let rb = b.step(&config()).unwrap();
            assert_eq!(ra.state_hash, rb.state_hash);
            assert_eq!(ra.iterations, rb.iterations);
        }
        assert_eq!(a.state_hash(), b.state_hash());
    }

    #[test]
    fn checkpoint_roundtrip_preserves_future_steps() {
        let mut w = world();
        let center = w.grid().cell_center(3, 2, 3);
        w.add_fuel(center, 2.0, 1.0).unwrap();
        w.ignite(center, 2.0).unwrap();
        w.step(&config()).unwrap();
        let payload = w.checkpoint();
        let mut restored = world();
        restored.restore(&payload).unwrap();
        assert_eq!(restored.state_hash(), w.state_hash());
        assert_eq!(restored.total_fuel(), w.total_fuel());
        let expected = w.step(&config()).unwrap();
        let actual = restored.step(&config()).unwrap();
        assert_eq!(actual.state_hash, expected.state_hash);
        let mut broken = payload.clone();
        let last = broken.len() - 1;
        broken[last] ^= 0xFF;
        assert!(restored.restore(&broken).is_err());
    }
}
