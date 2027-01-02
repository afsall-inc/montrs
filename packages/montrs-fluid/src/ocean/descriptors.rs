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

//! Cascade combination, slope filtering and the visual descriptors derived
//! from an ocean surface: foam, spray and optics.
//!
//! All fields are sampled periodically so cascades with different tile sizes
//! can be summed without visible seams. Nothing here allocates in a
//! data-dependent order or reads ambient entropy.

use crate::{
    error::{FluidError, FluidResult},
    field::ScalarField2,
};
use montrs_math::{DVec2, DVec3};

/// One cascade evaluated at a point in time.
#[derive(Clone, Debug, PartialEq)]
pub struct CascadeSample {
    /// Surface elevation field.
    pub height: ScalarField2,
    /// Horizontal slope `∂h/∂x`.
    pub slope_x: ScalarField2,
    /// Horizontal slope `∂h/∂y`.
    pub slope_y: ScalarField2,
}

/// Multi-cascade surface combined onto a common grid.
#[derive(Clone, Debug, PartialEq)]
pub struct CombinedSurface {
    /// Combined elevation.
    pub height: ScalarField2,
    /// Combined horizontal slope `∂h/∂x`.
    pub slope_x: ScalarField2,
    /// Combined horizontal slope `∂h/∂y`.
    pub slope_y: ScalarField2,
    /// Foam coverage in `[0, 1]`, derived from the slope steepness.
    pub foam: ScalarField2,
}

/// Bilinearly sample `field` periodically (wrapping at the domain edges).
pub fn sample_periodic(field: &ScalarField2, p: DVec2) -> f64 {
    let nx = field.nx();
    let ny = field.ny();
    let h = field.h();
    let origin = field.origin();
    let u = (p.x - origin.x) / h;
    let v = (p.y - origin.y) / h;
    let u = u.rem_euclid(nx as f64);
    let v = v.rem_euclid(ny as f64);
    let i0 = u.floor() as usize % nx;
    let j0 = v.floor() as usize % ny;
    let i1 = (i0 + 1) % nx;
    let j1 = (j0 + 1) % ny;
    let fx = u - u.floor();
    let fy = v - v.floor();
    let v00 = field.get(i0, j0).unwrap_or(0.0);
    let v10 = field.get(i1, j0).unwrap_or(0.0);
    let v01 = field.get(i0, j1).unwrap_or(0.0);
    let v11 = field.get(i1, j1).unwrap_or(0.0);
    let a = v00 + (v10 - v00) * fx;
    let b = v01 + (v11 - v01) * fx;
    a + (b - a) * fy
}

/// Clamp the magnitude of every slope vector to `max_slope`, preserving its
/// direction. Non-finite values become zero.
pub fn filter_slopes(
    sample: &mut CascadeSample,
    max_slope: f64,
) -> FluidResult<()> {
    if !max_slope.is_finite() || max_slope <= 0.0 {
        return Err(FluidError::invalid(
            "max_slope",
            "slope limit must be finite and positive",
        ));
    }
    let sx = sample.slope_x.values_mut();
    let sy = sample.slope_y.values_mut();
    for (x, y) in sx.iter_mut().zip(sy.iter_mut()) {
        if !x.is_finite() || !y.is_finite() {
            *x = 0.0;
            *y = 0.0;
            continue;
        }
        let magnitude = (*x * *x + *y * *y).sqrt();
        if magnitude > max_slope && magnitude > 0.0 {
            let scale = max_slope / magnitude;
            *x *= scale;
            *y *= scale;
        }
    }
    Ok(())
}

/// Sum `samples` onto an `nx * ny` square grid of side `tile`.
pub fn combine_cascades(
    samples: &[CascadeSample],
    nx: usize,
    ny: usize,
    tile: f64,
) -> FluidResult<CombinedSurface> {
    if samples.is_empty() {
        return Err(FluidError::Degenerate("no ocean cascades to combine"));
    }
    if !tile.is_finite() || tile <= 0.0 {
        return Err(FluidError::invalid(
            "tile",
            "tile size must be finite and positive",
        ));
    }
    let cell = tile / nx as f64;
    let mut height = ScalarField2::new(nx, ny, cell, DVec2::zero())?;
    let mut slope_x = ScalarField2::new(nx, ny, cell, DVec2::zero())?;
    let mut slope_y = ScalarField2::new(nx, ny, cell, DVec2::zero())?;
    let foam = ScalarField2::new(nx, ny, cell, DVec2::zero())?;
    for j in 0..ny {
        for i in 0..nx {
            let p = DVec2::new(i as f64 * cell, j as f64 * cell);
            let mut h = 0.0;
            let mut sx = 0.0;
            let mut sy = 0.0;
            for sample in samples {
                h += sample_periodic(&sample.height, p);
                sx += sample_periodic(&sample.slope_x, p);
                sy += sample_periodic(&sample.slope_y, p);
            }
            height.set(i, j, h);
            slope_x.set(i, j, sx);
            slope_y.set(i, j, sy);
        }
    }
    Ok(CombinedSurface {
        height,
        slope_x,
        slope_y,
        foam,
    })
}

/// Recompute `surface.foam` from the slope steepness and a threshold.
///
/// Cells with steepness at or below `threshold` carry no foam; coverage rises
/// linearly and saturates at `1` once steepness reaches `1 + threshold`.
pub fn update_foam(
    surface: &mut CombinedSurface,
    threshold: f64,
) -> FluidResult<()> {
    if !threshold.is_finite() || threshold <= 0.0 {
        return Err(FluidError::invalid(
            "threshold",
            "foam threshold must be finite and positive",
        ));
    }
    let n = surface.foam.nx() * surface.foam.ny();
    for index in 0..n {
        let sx = surface.slope_x.values()[index];
        let sy = surface.slope_y.values()[index];
        let steepness = (sx * sx + sy * sy).sqrt();
        let value = if steepness.is_finite() {
            ((steepness - threshold) / (1.0 - threshold).abs().max(1e-6))
                .clamp(0.0, 1.0)
        } else {
            0.0
        };
        surface.foam.values_mut()[index] = value;
    }
    Ok(())
}

/// Summary of the surface foam state.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FoamDescriptor {
    /// Fraction of cells with non-zero foam.
    pub coverage: f64,
    /// Slope steepness above which foam appears.
    pub threshold: f64,
    /// Mean slope steepness over the surface.
    pub mean_steepness: f64,
    /// Largest slope steepness on the surface.
    pub max_steepness: f64,
}

/// Compute a [`FoamDescriptor`] from the surface slopes.
pub fn foam_descriptor(
    surface: &CombinedSurface,
    threshold: f64,
) -> FluidResult<FoamDescriptor> {
    if !threshold.is_finite() || threshold <= 0.0 {
        return Err(FluidError::invalid(
            "threshold",
            "foam threshold must be finite and positive",
        ));
    }
    let count = surface.height.nx() * surface.height.ny();
    let mut covered = 0usize;
    let mut sum = 0.0;
    let mut max = 0.0_f64;
    let sx = surface.slope_x.values();
    let sy = surface.slope_y.values();
    for index in 0..count {
        let steepness = (sx[index] * sx[index] + sy[index] * sy[index]).sqrt();
        if !steepness.is_finite() {
            continue;
        }
        if steepness > threshold {
            covered += 1;
        }
        sum += steepness;
        if steepness > max {
            max = steepness;
        }
    }
    Ok(FoamDescriptor {
        coverage: if count == 0 {
            0.0
        } else {
            covered as f64 / count as f64
        },
        threshold,
        mean_steepness: if count == 0 { 0.0 } else { sum / count as f64 },
        max_steepness: max,
    })
}

/// Summary of spray emission from a choppy surface.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SprayDescriptor {
    /// Relative emission rate in `[0, ∞)`; zero on a calm surface.
    pub emission_rate: f64,
    /// Slope steepness above which droplets are thrown off.
    pub speed_threshold: f64,
    /// Suggested particle lifetime in seconds.
    pub lifetime: f64,
    /// Suggested droplet count for this surface sample.
    pub droplets: u32,
}

/// Derive a deterministic [`SprayDescriptor`] from the surface slopes and wind.
pub fn spray_descriptor(
    surface: &CombinedSurface,
    speed_threshold: f64,
    wind_speed: f64,
) -> FluidResult<SprayDescriptor> {
    if !speed_threshold.is_finite() || speed_threshold < 0.0 {
        return Err(FluidError::invalid(
            "speed_threshold",
            "spray threshold must be finite and non-negative",
        ));
    }
    if !wind_speed.is_finite() || wind_speed < 0.0 {
        return Err(FluidError::invalid(
            "wind_speed",
            "wind speed must be finite and non-negative",
        ));
    }
    let foam = foam_descriptor(surface, speed_threshold.max(1e-6))?;
    let excess = (foam.max_steepness - speed_threshold).max(0.0);
    let emission_rate = excess * (0.5 + wind_speed);
    let lifetime =
        0.6 + 0.4 * foam.mean_steepness / (1.0 + foam.mean_steepness);
    let droplets = (emission_rate * 16.0).min(u32::MAX as f64) as u32;
    Ok(SprayDescriptor {
        emission_rate,
        speed_threshold,
        lifetime,
        droplets,
    })
}

/// Surface optics derived from the mean surface normal.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OceanOptics {
    /// Schlick Fresnel reflectance along the view direction, in `[0, 1]`.
    pub fresnel: f64,
    /// Mean subsurface scatter contribution, in `[0, 1]`.
    pub subsurface: f64,
    /// Blinn–Phong sun glint for the given view and sun directions.
    pub specular: f64,
    /// Scattered water colour (scatter colour scaled by subsurface).
    pub scatter: [f64; 3],
}

/// Compute [`OceanOptics`] from the surface slopes, view direction, sun
/// direction and scatter colour.
pub fn optics_descriptor(
    surface: &CombinedSurface,
    view_dir: DVec3,
    sun_dir: DVec3,
    scatter_color: [f64; 3],
    ior: f64,
) -> FluidResult<OceanOptics> {
    let view = view_dir.try_normalize().ok_or(FluidError::invalid(
        "view_dir",
        "view direction must be non-zero",
    ))?;
    let sun = sun_dir.try_normalize().ok_or(FluidError::invalid(
        "sun_dir",
        "sun direction must be non-zero",
    ))?;
    if !ior.is_finite() || ior <= 1.0 {
        return Err(FluidError::invalid(
            "ior",
            "index of refraction must be finite and greater than one",
        ));
    }
    if scatter_color.iter().any(|c| !c.is_finite()) {
        return Err(FluidError::invalid(
            "scatter_color",
            "scatter colour components must be finite",
        ));
    }
    let count = surface.height.nx() * surface.height.ny();
    let sx = surface.slope_x.values();
    let sy = surface.slope_y.values();
    let mut mean_normal = DVec3::zero();
    let mut mean_steepness = 0.0;
    for index in 0..count {
        let normal =
            DVec3::new(-sx[index], -sy[index], 1.0).normalize_or_zero();
        mean_normal += normal;
        mean_steepness +=
            (sx[index] * sx[index] + sy[index] * sy[index]).sqrt();
    }
    let mean_normal = mean_normal
        .try_normalize()
        .unwrap_or(DVec3::new(0.0, 0.0, 1.0));
    if count > 0 {
        mean_steepness /= count as f64;
    }
    let f0 = ((ior - 1.0) / (ior + 1.0)).powi(2);
    let cos_v = mean_normal.dot(view).abs().clamp(0.0, 1.0);
    let fresnel = (f0 + (1.0 - f0) * (1.0 - cos_v).powi(5)).clamp(0.0, 1.0);
    let subsurface = (mean_steepness * 0.5).clamp(0.0, 1.0);
    let half = (view + sun).try_normalize().unwrap_or(sun);
    let specular = mean_normal.dot(half).max(0.0).powi(96);
    let scatter = [
        scatter_color[0] * subsurface,
        scatter_color[1] * subsurface,
        scatter_color[2] * subsurface,
    ];
    Ok(OceanOptics {
        fresnel,
        subsurface,
        specular,
        scatter,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flat_sample(height: f64, slope_x: f64, slope_y: f64) -> CascadeSample {
        let mut h = ScalarField2::new(4, 4, 1.0, DVec2::zero()).unwrap();
        h.fill(height);
        let mut sx = ScalarField2::new(4, 4, 1.0, DVec2::zero()).unwrap();
        sx.fill(slope_x);
        let mut sy = ScalarField2::new(4, 4, 1.0, DVec2::zero()).unwrap();
        sy.fill(slope_y);
        CascadeSample {
            height: h,
            slope_x: sx,
            slope_y: sy,
        }
    }

    #[test]
    fn periodic_sampling_wraps_the_tile() {
        let mut field = ScalarField2::new(4, 4, 1.0, DVec2::zero()).unwrap();
        for j in 0..4 {
            for i in 0..4 {
                field.set(i, j, i as f64);
            }
        }
        assert_eq!(sample_periodic(&field, DVec2::new(0.0, 0.0)), 0.0);
        assert!(
            (sample_periodic(&field, DVec2::new(4.0, 0.0)) - 0.0).abs() < 1e-12
        );
        assert!(
            (sample_periodic(&field, DVec2::new(-1.0, 0.0)) - 3.0).abs()
                < 1e-12
        );
    }

    #[test]
    fn combining_cascades_sums_heights_and_slopes() {
        let a = flat_sample(1.0, 0.1, 0.0);
        let b = flat_sample(2.0, 0.0, 0.2);
        let surface = combine_cascades(&[a, b], 4, 4, 4.0).unwrap();
        assert!((surface.height.values()[0] - 3.0).abs() < 1e-9);
        assert!((surface.slope_x.values()[0] - 0.1).abs() < 1e-9);
        assert!((surface.slope_y.values()[0] - 0.2).abs() < 1e-9);
        assert!(combine_cascades(&[], 4, 4, 4.0).is_err());
    }

    #[test]
    fn slope_filter_clamps_magnitude() {
        let mut sample = flat_sample(0.0, 3.0, 4.0);
        filter_slopes(&mut sample, 2.5).unwrap();
        for (x, y) in
            sample.slope_x.values().iter().zip(sample.slope_y.values())
        {
            assert!(((*x * *x + *y * *y).sqrt() - 2.5).abs() < 1e-9);
        }
        assert!(filter_slopes(&mut sample, 0.0).is_err());
    }

    #[test]
    fn foam_and_spray_grow_with_steepness() {
        let calm = combine_cascades(&[flat_sample(0.0, 0.05, 0.0)], 4, 4, 4.0)
            .unwrap();
        let choppy =
            combine_cascades(&[flat_sample(0.0, 0.9, 0.2)], 4, 4, 4.0).unwrap();
        let calm_foam = foam_descriptor(&calm, 0.3).unwrap();
        let choppy_foam = foam_descriptor(&choppy, 0.3).unwrap();
        assert_eq!(calm_foam.coverage, 0.0);
        assert!(choppy_foam.coverage > 0.0);
        let calm_spray = spray_descriptor(&calm, 0.3, 8.0).unwrap();
        let choppy_spray = spray_descriptor(&choppy, 0.3, 8.0).unwrap();
        assert!(choppy_spray.emission_rate > calm_spray.emission_rate);
        let mut updated = choppy.clone();
        update_foam(&mut updated, 0.3).unwrap();
        assert!(updated.foam.values()[0] > 0.0);
    }

    #[test]
    fn optics_are_finite_and_reject_degenerate_vectors() {
        let surface =
            combine_cascades(&[flat_sample(0.0, 0.2, 0.1)], 4, 4, 4.0).unwrap();
        let optics = optics_descriptor(
            &surface,
            DVec3::new(0.0, 1.0, 0.0),
            DVec3::new(0.0, 1.0, 0.5),
            [0.1, 0.4, 0.5],
            1.33,
        )
        .unwrap();
        assert!(optics.fresnel.is_finite());
        assert!(optics.specular.is_finite());
        assert!(optics.subsurface > 0.0);
        assert!(
            optics_descriptor(
                &surface,
                DVec3::zero(),
                DVec3::new(0.0, 1.0, 0.0),
                [0.1, 0.4, 0.5],
                1.33
            )
            .is_err()
        );
    }
}
