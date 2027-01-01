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

//! Wet plates, films, shells and wetmaps.
//!
//! A [`WetPlate`] tracks three coupled 2D fields on the same lattice: the
//! plate surface, the liquid film lying on it and the wetness left behind
//! (the wetmap). Films spread downhill, evaporate and leave a wetness trail
//! that dries over time.
//!
//! A *shell* is the thin band of a level set just inside the surface; it is
//! what a renderer uses for a translucent liquid skin.

use crate::{
    core::{hash_combine, hash_f64s},
    error::{FluidError, FluidResult},
    field::{ScalarField2, ScalarField3},
};
use montrs_math::DVec2;

/// Tuning of a [`WetPlate`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WetConfig {
    /// Film volume removed per second.
    pub evaporation: f64,
    /// Fraction of a node's film that may flow out per second.
    pub spreading: f64,
    /// Film thickness that fully wets the plate.
    pub capacity: f64,
    /// Fraction of wetness lost per second once the film is gone.
    pub drying: f64,
}

impl Default for WetConfig {
    fn default() -> Self {
        Self {
            evaporation: 0.01,
            spreading: 1.0,
            capacity: 0.1,
            drying: 0.05,
        }
    }
}

impl WetConfig {
    /// Validate the configuration.
    pub fn validate(&self) -> FluidResult<()> {
        for (name, value) in [
            ("evaporation", self.evaporation),
            ("spreading", self.spreading),
            ("capacity", self.capacity),
            ("drying", self.drying),
        ] {
            if !value.is_finite() || value < 0.0 {
                return Err(FluidError::invalid(
                    name,
                    "value must be finite and non-negative",
                ));
            }
        }
        if self.capacity <= 0.0 {
            return Err(FluidError::invalid(
                "capacity",
                "capacity must be strictly positive",
            ));
        }
        Ok(())
    }
}

/// Result of one [`WetPlate::step`].
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct WetStats {
    /// Film volume lost to evaporation.
    pub evaporated: f64,
    /// Thickest film after the step.
    pub max_film: f64,
    /// Largest wetness after the step.
    pub max_wetness: f64,
}

/// A plate with a liquid film and a wetness map.
#[derive(Clone, Debug, PartialEq)]
pub struct WetPlate {
    surface: ScalarField2,
    film: ScalarField2,
    wetness: ScalarField2,
    config: WetConfig,
}

impl WetPlate {
    /// Build a dry plate on top of `surface`.
    pub fn new(surface: ScalarField2, config: WetConfig) -> FluidResult<Self> {
        config.validate()?;
        let film = ScalarField2::new(
            surface.nx(),
            surface.ny(),
            surface.h(),
            surface.origin(),
        )?;
        let wetness = ScalarField2::new(
            surface.nx(),
            surface.ny(),
            surface.h(),
            surface.origin(),
        )?;
        Ok(Self {
            surface,
            film,
            wetness,
            config,
        })
    }

    /// The plate surface.
    pub fn surface(&self) -> &ScalarField2 {
        &self.surface
    }

    /// The liquid film thickness.
    pub fn film(&self) -> &ScalarField2 {
        &self.film
    }

    /// The wetness map (the wetmap), in `[0, 1]`.
    pub fn wetness(&self) -> &ScalarField2 {
        &self.wetness
    }

    /// Wetness at a world position, clamped to the domain.
    pub fn wetmap_at(&self, p: DVec2) -> f64 {
        self.wetness.sample(p)
    }

    /// Configuration.
    pub fn config(&self) -> WetConfig {
        self.config
    }

    /// Deposit `volume` of liquid at `p`, saturating the wetmap there.
    ///
    /// Returns the node index the volume landed on. Errors when the volume is
    /// not finite or negative.
    pub fn deposit(&mut self, p: DVec2, volume: f64) -> FluidResult<usize> {
        if !volume.is_finite() || volume < 0.0 {
            return Err(FluidError::invalid(
                "volume",
                "deposited volume must be finite and non-negative",
            ));
        }
        if !p.is_finite() {
            return Err(FluidError::invalid(
                "p",
                "deposit position must be finite",
            ));
        }
        let origin = self.film.origin();
        let h = self.film.h();
        let i = ((p.x - origin.x) / h)
            .round()
            .clamp(0.0, (self.film.nx() - 1) as f64) as usize;
        let j = ((p.y - origin.y) / h)
            .round()
            .clamp(0.0, (self.film.ny() - 1) as f64) as usize;
        let idx = self
            .film
            .index(i, j)
            .ok_or(FluidError::Degenerate("wet plate has no nodes"))?;
        self.film.values_mut()[idx] += volume;
        self.wetness.values_mut()[idx] = 1.0;
        Ok(idx)
    }

    /// Advance spreading, evaporation and drying by `dt` seconds.
    pub fn step(&mut self, dt: f64) -> FluidResult<WetStats> {
        if !dt.is_finite() || dt < 0.0 {
            return Err(FluidError::invalid(
                "dt",
                "timestep must be finite and non-negative",
            ));
        }
        let (nx, ny) = (self.film.nx(), self.film.ny());
        let film = self.film.values().to_vec();
        let surface = self.surface.values();
        let mut delta = vec![0.0f64; nx * ny];
        let outflow_budget = self.config.spreading * dt;

        for j in 0..ny {
            for i in 0..nx {
                let idx = i + nx * j;
                let available = film[idx];
                if available <= 0.0 {
                    continue;
                }
                let head = surface[idx] + available;
                let mut slopes = [0.0f64; 4];
                let mut sum = 0.0;
                for (slot, (di, dj)) in [(1i64, 0i64), (-1, 0), (0, 1), (0, -1)]
                    .into_iter()
                    .enumerate()
                {
                    let a = i as i64 + di;
                    let b = j as i64 + dj;
                    if a < 0 || b < 0 || a >= nx as i64 || b >= ny as i64 {
                        continue;
                    }
                    let neighbour = a as usize + nx * b as usize;
                    let fall = head - (surface[neighbour] + film[neighbour]);
                    if fall > 0.0 {
                        slopes[slot] = fall;
                        sum += fall;
                    }
                }
                if sum <= 0.0 {
                    continue;
                }
                let total = (outflow_budget * available).min(0.5 * available);
                delta[idx] -= total;
                for (slot, (di, dj)) in [(1i64, 0i64), (-1, 0), (0, 1), (0, -1)]
                    .into_iter()
                    .enumerate()
                {
                    let a = i as i64 + di;
                    let b = j as i64 + dj;
                    if a >= 0
                        && b >= 0
                        && a < nx as i64
                        && b < ny as i64
                        && slopes[slot] > 0.0
                    {
                        let neighbour = a as usize + nx * b as usize;
                        delta[neighbour] += total * slopes[slot] / sum;
                    }
                }
            }
        }

        let mut stats = WetStats::default();
        let evaporation_fraction =
            (self.config.evaporation * dt).clamp(0.0, 1.0);
        for idx in 0..nx * ny {
            let mut value = film[idx] + delta[idx];
            if !value.is_finite() {
                value = 0.0;
            }
            let value = value.max(0.0);
            let evaporated = value * evaporation_fraction;
            let value = value - evaporated;
            stats.evaporated += evaporated;
            self.film.values_mut()[idx] = value.max(0.0);
            let saturation = (value / self.config.capacity).clamp(0.0, 1.0);
            let dried = self.wetness.values()[idx]
                * (1.0 - self.config.drying * dt).clamp(0.0, 1.0);
            let wetness = dried.max(saturation);
            self.wetness.values_mut()[idx] = wetness;
            stats.max_film = stats.max_film.max(value.max(0.0));
            stats.max_wetness = stats.max_wetness.max(wetness);
        }
        Ok(stats)
    }

    /// Bit-exact hash of the film and the wetmap.
    pub fn state_hash(&self) -> u64 {
        hash_combine(
            hash_combine(
                hash_f64s(self.film.values()),
                hash_f64s(self.wetness.values()),
            ),
            hash_f64s(self.surface.values()),
        )
    }
}

/// Mask of the band just inside a level set: `1` where
/// `-thickness <= phi <= 0`, ramping smoothly to `0` at the outer edge.
///
/// Errors when `thickness` is not finite and positive.
pub fn shell_mask(
    level_set: &ScalarField3,
    thickness: f64,
) -> FluidResult<ScalarField3> {
    if !thickness.is_finite() || thickness <= 0.0 {
        return Err(FluidError::invalid(
            "thickness",
            "shell thickness must be finite and positive",
        ));
    }
    let mut out = ScalarField3::new(
        level_set.nx(),
        level_set.ny(),
        level_set.nz(),
        level_set.h(),
        level_set.origin(),
    )?;
    for (slot, value) in
        out.values_mut().iter_mut().zip(level_set.values().iter())
    {
        *slot = if !value.is_finite() || *value > 0.0 || *value < -thickness {
            0.0
        } else {
            let t = (-value / thickness).clamp(0.0, 1.0);
            t * t * (3.0 - 2.0 * t)
        };
    }
    Ok(out)
}

/// Wetness a film leaves behind: `clamp(film / capacity, 0, 1)`.
pub fn wetmap_from_film(
    film: &ScalarField2,
    capacity: f64,
) -> FluidResult<ScalarField2> {
    if !capacity.is_finite() || capacity <= 0.0 {
        return Err(FluidError::invalid(
            "capacity",
            "capacity must be finite and positive",
        ));
    }
    let mut out =
        ScalarField2::new(film.nx(), film.ny(), film.h(), film.origin())?;
    for (slot, value) in out.values_mut().iter_mut().zip(film.values().iter()) {
        *slot = if value.is_finite() {
            (value / capacity).clamp(0.0, 1.0)
        } else {
            0.0
        };
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use montrs_math::DVec3;

    fn plate() -> WetPlate {
        let mut surface = ScalarField2::new(6, 6, 1.0, DVec2::zero()).unwrap();
        for j in 0..6 {
            for i in 0..6 {
                // A bowl: lower in the middle.
                surface.set(
                    i,
                    j,
                    0.1 * ((i as f64 - 2.5).powi(2) + (j as f64 - 2.5).powi(2)),
                );
            }
        }
        WetPlate::new(surface, WetConfig::default()).unwrap()
    }

    #[test]
    fn configuration_is_validated() {
        let surface = ScalarField2::new(4, 4, 1.0, DVec2::zero()).unwrap();
        let mut config = WetConfig::default();
        assert!(WetPlate::new(surface.clone(), config).is_ok());
        config.capacity = 0.0;
        assert!(WetPlate::new(surface.clone(), config).is_err());
        config = WetConfig::default();
        config.evaporation = -1.0;
        assert!(WetPlate::new(surface, config).is_err());
    }

    #[test]
    fn depositing_wets_the_plate() {
        let mut p = plate();
        let idx = p.deposit(DVec2::new(3.0, 3.0), 0.5).unwrap();
        assert!(p.film().values()[idx] > 0.0);
        assert_eq!(p.wetmap_at(DVec2::new(3.0, 3.0)), 1.0);
        assert!(p.deposit(DVec2::new(1.0, 1.0), -1.0).is_err());
        assert!(p.deposit(DVec2::new(f64::NAN, 0.0), 1.0).is_err());
    }

    #[test]
    fn film_flows_downhill_and_evaporates() {
        let mut p = plate();
        p.deposit(DVec2::new(5.0, 5.0), 1.0).unwrap();
        let before = p.film().values().to_vec();
        let stats = p.step(0.1).unwrap();
        assert!(stats.evaporated > 0.0);
        assert!(p.film().values() != before.as_slice());
        for _ in 0..16 {
            p.step(0.1).unwrap();
        }
        let centre = p.film().get(2, 2).unwrap();
        assert!(centre > 0.0, "film did not reach the bowl centre");
        assert!(p.step(-1.0).is_err());
    }

    #[test]
    fn stepping_is_deterministic() {
        let mut a = plate();
        let mut b = plate();
        for p in [&mut a, &mut b] {
            p.deposit(DVec2::new(4.0, 4.0), 2.0).unwrap();
            p.step(0.2).unwrap();
        }
        assert_eq!(a.state_hash(), b.state_hash());
        assert_eq!(a.film().values(), b.film().values());
    }

    #[test]
    fn wetness_dries_once_the_film_is_gone() {
        let config = WetConfig {
            evaporation: 10.0,
            drying: 0.5,
            ..WetConfig::default()
        };
        let surface = ScalarField2::new(4, 4, 1.0, DVec2::zero()).unwrap();
        let mut p = WetPlate::new(surface, config).unwrap();
        p.deposit(DVec2::new(1.0, 1.0), 1.0).unwrap();
        p.step(1.0).unwrap();
        assert_eq!(p.film().values().iter().copied().fold(0.0, f64::max), 0.0);
        assert!(p.wetmap_at(DVec2::new(1.0, 1.0)) < 1.0);
    }

    #[test]
    fn shell_mask_covers_the_inner_band() {
        let mut level_set =
            ScalarField3::new(4, 4, 4, 1.0, DVec3::zero()).unwrap();
        for k in 0..4 {
            for j in 0..4 {
                for i in 0..4 {
                    level_set.set(i, j, k, i as f64 - 2.0);
                }
            }
        }
        let mask = shell_mask(&level_set, 1.0).unwrap();
        assert_eq!(mask.get(2, 0, 0).unwrap(), 0.0);
        assert!(mask.get(1, 0, 0).unwrap() > 0.0);
        assert_eq!(mask.get(0, 0, 0).unwrap(), 0.0);
        assert!(shell_mask(&level_set, 0.0).is_err());
    }

    #[test]
    fn wetmap_from_film_saturates() {
        let mut film = ScalarField2::new(3, 3, 1.0, DVec2::zero()).unwrap();
        assert!(film.set(0, 0, 5.0));
        assert!(film.set(1, 0, 0.05));
        let map = wetmap_from_film(&film, 0.1).unwrap();
        assert_eq!(map.get(0, 0).unwrap(), 1.0);
        assert!((map.get(1, 0).unwrap() - 0.5).abs() < 1e-12);
        assert!(wetmap_from_film(&film, 0.0).is_err());
    }
}
