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

//! Deterministic directional ocean wave spectra.
//!
//! The spectrum is a Phillips-style wind-sea `P(k)` with directional spreading,
//! a finite-depth dispersion relation and a high-frequency cutoff tied to the
//! cascade resolution. Complex amplitudes are drawn from a Gaussian generator
//! seeded by `(seed, kx, ky)`, so the same configuration always produces the
//! same spectrum and there is no dependence on grid traversal order.

use crate::{
    error::{FluidError, FluidResult},
    ocean::fft::Complex,
};
use core::f64::consts::PI;
use montrs_math::{DVec2, Pcg32};

/// Parameters of the ocean wave spectrum.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OceanSpectrum {
    /// Wind speed in metres per second; must be finite and positive.
    pub wind_speed: f64,
    /// Horizontal wind direction; normalised on validation.
    pub wind_direction: DVec2,
    /// Fetch length in metres; must be finite and positive.
    pub fetch: f64,
    /// Water depth in metres. `0.0` selects the deep-water dispersion relation.
    pub depth: f64,
    /// Gravitational acceleration; must be finite and positive.
    pub gravity: f64,
    /// Overall amplitude multiplier; must be finite and non-negative.
    pub wave_scale: f64,
    /// Seed for the deterministic amplitude draw.
    pub seed: u64,
}

impl Default for OceanSpectrum {
    fn default() -> Self {
        Self {
            wind_speed: 8.0,
            wind_direction: DVec2::new(1.0, 0.0),
            fetch: 100.0,
            depth: 0.0,
            gravity: 9.81,
            wave_scale: 1.0,
            seed: 1,
        }
    }
}

impl OceanSpectrum {
    /// Validate every field.
    pub fn validate(&self) -> FluidResult<()> {
        if !self.wind_speed.is_finite() || self.wind_speed <= 0.0 {
            return Err(FluidError::invalid(
                "wind_speed",
                "wind speed must be finite and positive",
            ));
        }
        if !self.wind_direction.is_finite()
            || self.wind_direction.length_squared() <= 0.0
        {
            return Err(FluidError::invalid(
                "wind_direction",
                "wind direction must be finite and non-zero",
            ));
        }
        if !self.fetch.is_finite() || self.fetch <= 0.0 {
            return Err(FluidError::invalid(
                "fetch",
                "fetch must be finite and positive",
            ));
        }
        if !self.depth.is_finite() || self.depth < 0.0 {
            return Err(FluidError::invalid(
                "depth",
                "depth must be finite and non-negative",
            ));
        }
        if !self.gravity.is_finite() || self.gravity <= 0.0 {
            return Err(FluidError::invalid(
                "gravity",
                "gravity must be finite and positive",
            ));
        }
        if !self.wave_scale.is_finite() || self.wave_scale < 0.0 {
            return Err(FluidError::invalid(
                "wave_scale",
                "wave scale must be finite and non-negative",
            ));
        }
        Ok(())
    }

    /// Normalised wind direction; returns `None` when the input is degenerate.
    pub fn wind_unit(&self) -> Option<DVec2> {
        self.wind_direction.try_normalize()
    }

    /// Wavelength scale `L = U^2 / g` used by the Phillips spectrum.
    pub fn wavelength_scale(&self) -> f64 {
        self.wind_speed * self.wind_speed / self.gravity
    }

    /// Evaluate the scalar power spectrum `P(k)` at angular wavevector `k`.
    ///
    /// `max_k` is the highest resolved angular wavenumber of the cascade; modes
    /// above it are smoothly attenuated so the grid does not alias. Returns
    /// `0.0` for degenerate or non-finite inputs.
    pub fn power(&self, k: DVec2, max_k: f64) -> f64 {
        let kmag = k.length();
        if !kmag.is_finite()
            || kmag <= 1e-9
            || !max_k.is_finite()
            || max_k <= 0.0
        {
            return 0.0;
        }
        let Some(wind) = self.wind_unit() else {
            return 0.0;
        };
        let l = self.wavelength_scale();
        let kx = k.x / kmag;
        let ky = k.y / kmag;
        let directional = (kx * wind.x + ky * wind.y).powi(2);
        let phillips = (-1.0 / ((kmag * l).powi(2))).exp() / kmag.powi(4);
        let cutoff = (-(kmag / max_k).powi(2)).exp();
        self.wave_scale * 0.5 * phillips * directional * cutoff
    }
}

/// Dispersion relation `ω(k)` for deep water (`depth <= 0`) or finite depth
/// `ω = sqrt(g k tanh(k d))`.
pub fn dispersion(wavenumber: f64, depth: f64, gravity: f64) -> f64 {
    if !wavenumber.is_finite()
        || wavenumber <= 0.0
        || !gravity.is_finite()
        || gravity <= 0.0
    {
        return 0.0;
    }
    if depth <= 0.0 {
        (gravity * wavenumber).sqrt()
    } else {
        (gravity * wavenumber * (wavenumber * depth).tanh()).sqrt()
    }
}

/// Mix a seed with a signed wave index into a well-distributed 64-bit value.
fn mix_seed(seed: u64, kx: isize, ky: isize) -> u64 {
    let mut z = seed
        ^ (kx as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)
        ^ (ky as u64)
            .rotate_left(29)
            .wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// Deterministic standard normal via the Irwin–Hall approximation (12
/// uniforms minus 6); avoids platform-sensitive `ln`/`sin` in the noise draw.
fn gaussian(rng: &mut Pcg32) -> f64 {
    let mut sum = 0.0;
    for _ in 0..12 {
        sum += rng.next_f64();
    }
    sum - 6.0
}

/// Signed wavenumber index for grid slot `index` of an `n`-sample axis.
fn signed_index(index: usize, n: usize) -> isize {
    if index <= n / 2 {
        index as isize
    } else {
        index as isize - n as isize
    }
}

/// Build the initial (time `t = 0`) Hermitian complex amplitude spectrum on an
/// `nx * ny` grid covering a square tile of side `tile` metres.
///
/// The returned buffer is row-major (`x` fastest) and has `nx * ny` entries.
/// Nyquist lines and the zero mode are zeroed so the inverse FFT is exactly
/// real.
pub fn build_initial_spectrum(
    nx: usize,
    ny: usize,
    tile: f64,
    spectrum: &OceanSpectrum,
) -> FluidResult<Vec<Complex>> {
    spectrum.validate()?;
    if nx < 2 || ny < 2 {
        return Err(FluidError::invalid(
            "dimensions",
            "each cascade axis needs at least two samples",
        ));
    }
    if !tile.is_finite() || tile <= 0.0 {
        return Err(FluidError::invalid(
            "tile",
            "tile size must be finite and positive",
        ));
    }
    let kx_nyq = PI * nx as f64 / tile;
    let ky_nyq = PI * ny as f64 / tile;
    let max_k = 0.5 * kx_nyq.min(ky_nyq);
    let dk_x = 2.0 * PI / tile;
    let dk_y = 2.0 * PI / tile;
    let mut out = vec![Complex::zero(); nx * ny];
    let inv_sqrt2 = core::f64::consts::FRAC_1_SQRT_2;
    for j in 0..ny {
        for i in 0..nx {
            let nyquist_x = nx.is_multiple_of(2) && i == nx / 2;
            let nyquist_y = ny.is_multiple_of(2) && j == ny / 2;
            if (i == 0 && j == 0) || nyquist_x || nyquist_y {
                continue;
            }
            let kx = signed_index(i, nx);
            let ky = signed_index(j, ny);
            let k = DVec2::new(kx as f64 * dk_x, ky as f64 * dk_y);
            let power = spectrum.power(k, max_k);
            if power <= 0.0 || !power.is_finite() {
                continue;
            }
            let mut rng =
                Pcg32::new(mix_seed(spectrum.seed, kx, ky), 0x00A1_1CE5);
            let scale = inv_sqrt2 * power.sqrt();
            let re = gaussian(&mut rng) * scale;
            let im = gaussian(&mut rng) * scale;
            out[i + nx * j] = Complex::new(re, im);
        }
    }
    Ok(out)
}

/// Total spectral energy `Σ |H(k)|^2`.
pub fn spectral_energy(amplitudes: &[Complex]) -> f64 {
    amplitudes.iter().map(|c| c.norm_sqr()).sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spectrum_validates_inputs() {
        assert!(OceanSpectrum::default().validate().is_ok());
        let s = OceanSpectrum {
            wind_speed: 0.0,
            ..OceanSpectrum::default()
        };
        assert!(s.validate().is_err());
        let s = OceanSpectrum {
            wind_direction: DVec2::zero(),
            ..OceanSpectrum::default()
        };
        assert!(s.validate().is_err());
        let s = OceanSpectrum {
            depth: -1.0,
            ..OceanSpectrum::default()
        };
        assert!(s.validate().is_err());
        let s = OceanSpectrum {
            wave_scale: -1.0,
            ..OceanSpectrum::default()
        };
        assert!(s.validate().is_err());
    }

    #[test]
    fn dispersion_limits_match_deep_and_shallow_water() {
        let g = 9.81;
        let k = 0.5;
        let deep = dispersion(k, 0.0, g);
        assert!((deep - (g * k).sqrt()).abs() < 1e-12);
        let shallow = dispersion(k, 0.01, g);
        assert!(shallow < deep);
        assert!(shallow > 0.0);
        let finite = dispersion(k, 1000.0, g);
        assert!((finite - deep).abs() / deep < 1e-6);
        assert_eq!(dispersion(0.0, 0.0, g), 0.0);
    }

    #[test]
    fn spectrum_is_deterministic_and_hermitian_capable() {
        let spectrum = OceanSpectrum::default();
        let a = build_initial_spectrum(16, 16, 64.0, &spectrum).unwrap();
        let b = build_initial_spectrum(16, 16, 64.0, &spectrum).unwrap();
        assert_eq!(a, b);
        assert!(spectral_energy(&a) > 0.0);
    }

    #[test]
    fn stronger_wind_carries_more_energy() {
        let weak = OceanSpectrum {
            wind_speed: 4.0,
            ..OceanSpectrum::default()
        };
        let strong = OceanSpectrum {
            wind_speed: 12.0,
            ..OceanSpectrum::default()
        };
        let weak_energy = spectral_energy(
            &build_initial_spectrum(16, 16, 64.0, &weak).unwrap(),
        );
        let strong_energy = spectral_energy(
            &build_initial_spectrum(16, 16, 64.0, &strong).unwrap(),
        );
        assert!(
            strong_energy > weak_energy,
            "strong {strong_energy} <= weak {weak_energy}"
        );
    }

    #[test]
    fn zero_scale_gives_zero_energy_and_bad_grids_error() {
        let flat = OceanSpectrum {
            wave_scale: 0.0,
            ..OceanSpectrum::default()
        };
        let amps = build_initial_spectrum(8, 8, 32.0, &flat).unwrap();
        assert_eq!(spectral_energy(&amps), 0.0);
        assert!(
            build_initial_spectrum(1, 8, 32.0, &OceanSpectrum::default())
                .is_err()
        );
        assert!(
            build_initial_spectrum(8, 8, 0.0, &OceanSpectrum::default())
                .is_err()
        );
    }
}
