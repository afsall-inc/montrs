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

//! Pyro solver building blocks: buoyancy, vorticity confinement, semi-
//! Lagrangian scalar advection, explicit diffusion and fuel reaction.
//!
//! All passes visit cells and faces in fixed index order and write into
//! preallocated buffers, so the same inputs produce identical output.

use super::PyroParams;
use crate::{
    error::{FluidError, FluidResult},
    field::ScalarField3,
    mac::{APERTURE_EPSILON, MacGrid},
};
use montrs_math::DVec3;

/// Statistics of one reaction pass.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ReactionStats {
    /// Fuel mass consumed during the pass.
    pub burned_fuel: f64,
    /// Heat energy added to the temperature field.
    pub heat_added: f64,
    /// Number of cells that ignited.
    pub ignited_cells: usize,
}

fn cidx(nx: usize, ny: usize, i: usize, j: usize, k: usize) -> usize {
    i + nx * (j + ny * k)
}

fn uidx(nx: usize, ny: usize, i: usize, j: usize, k: usize) -> usize {
    i + (nx + 1) * (j + ny * k)
}

fn vidx(nx: usize, ny: usize, i: usize, j: usize, k: usize) -> usize {
    i + nx * (j + (ny + 1) * k)
}

fn widx(nx: usize, ny: usize, i: usize, j: usize, k: usize) -> usize {
    i + nx * (j + ny * k)
}

fn check_dims(grid: &MacGrid, field: &ScalarField3) -> FluidResult<()> {
    if grid.nx != field.nx() || grid.ny != field.ny() || grid.nz != field.nz() {
        return Err(FluidError::invalid(
            "field",
            "scalar field dimensions do not match the MAC grid",
        ));
    }
    Ok(())
}

/// Apply vertical buoyancy from temperature and smoke weight to the y-faces.
///
/// `a_y = buoyancy * (T - ambient) - gravity * smoke`. The force is averaged
/// from the two cells adjacent to each interior y-face and integrated with
/// `dt`.
pub fn apply_buoyancy(
    grid: &mut MacGrid,
    temperature: &ScalarField3,
    smoke: &ScalarField3,
    params: &PyroParams,
    dt: f64,
) -> FluidResult<()> {
    if !dt.is_finite() || dt < 0.0 {
        return Err(FluidError::invalid(
            "dt",
            "dt must be finite and non-negative",
        ));
    }
    check_dims(grid, temperature)?;
    check_dims(grid, smoke)?;
    let nx = grid.nx;
    let ny = grid.ny;
    let nz = grid.nz;
    for k in 0..nz {
        for j in 1..ny {
            for i in 0..nx {
                let idx = vidx(nx, ny, i, j, k);
                if grid.av[idx] <= APERTURE_EPSILON {
                    continue;
                }
                let lower = cidx(nx, ny, i, j - 1, k);
                let upper = cidx(nx, ny, i, j, k);
                let t = 0.5
                    * (temperature.values()[lower]
                        + temperature.values()[upper]);
                let s = 0.5 * (smoke.values()[lower] + smoke.values()[upper]);
                let accel = params.buoyancy * (t - params.ambient_temperature)
                    - params.gravity * s;
                let value = grid.v[idx] + accel * dt;
                grid.v[idx] = if value.is_finite() { value } else { 0.0 };
            }
        }
    }
    Ok(())
}

fn cell_velocity(grid: &MacGrid, i: usize, j: usize, k: usize) -> [f64; 3] {
    let nx = grid.nx;
    let ny = grid.ny;
    let u = 0.5
        * (grid.u[uidx(nx, ny, i, j, k)] + grid.u[uidx(nx, ny, i + 1, j, k)]);
    let v = 0.5
        * (grid.v[vidx(nx, ny, i, j, k)] + grid.v[vidx(nx, ny, i, j + 1, k)]);
    let w = 0.5
        * (grid.w[widx(nx, ny, i, j, k)] + grid.w[widx(nx, ny, i, j, k + 1)]);
    [u, v, w]
}

/// Add vorticity-confinement forces `ε h (N × ω)` to the velocity faces.
///
/// The curl and the normalised gradient of `|ω|` are computed at cell centres
/// from clamped finite differences; the resulting force is averaged onto the
/// adjacent faces. Returns without changes when the coefficient is zero.
pub fn apply_vorticity_confinement(
    grid: &mut MacGrid,
    params: &PyroParams,
    dt: f64,
) -> FluidResult<()> {
    if !dt.is_finite() || dt < 0.0 {
        return Err(FluidError::invalid(
            "dt",
            "dt must be finite and non-negative",
        ));
    }
    let epsilon = params.vorticity_confinement;
    if !epsilon.is_finite() || epsilon < 0.0 {
        return Err(FluidError::invalid(
            "vorticity_confinement",
            "vorticity confinement must be finite and non-negative",
        ));
    }
    let nx = grid.nx;
    let ny = grid.ny;
    let nz = grid.nz;
    let n = nx * ny * nz;
    let h = grid.h;
    let mut uc = vec![0.0; n];
    let mut vc = vec![0.0; n];
    let mut wc = vec![0.0; n];
    for k in 0..nz {
        for j in 0..ny {
            for i in 0..nx {
                let idx = cidx(nx, ny, i, j, k);
                let [u, v, w] = cell_velocity(grid, i, j, k);
                uc[idx] = u;
                vc[idx] = v;
                wc[idx] = w;
            }
        }
    }
    if epsilon == 0.0 {
        return Ok(());
    }
    let mut curl_x = vec![0.0; n];
    let mut curl_y = vec![0.0; n];
    let mut curl_z = vec![0.0; n];
    let mut mag = vec![0.0; n];
    for k in 0..nz {
        let kd = k.saturating_sub(1);
        let ku = (k + 1).min(nz - 1);
        let dk = (ku - kd).max(1) as f64 * h;
        for j in 0..ny {
            let jd = j.saturating_sub(1);
            let ju = (j + 1).min(ny - 1);
            let dj = (ju - jd).max(1) as f64 * h;
            for i in 0..nx {
                let il = i.saturating_sub(1);
                let ir = (i + 1).min(nx - 1);
                let di = (ir - il).max(1) as f64 * h;
                let dudy = (uc[cidx(nx, ny, ir, j, k)]
                    - uc[cidx(nx, ny, il, j, k)])
                    / di;
                let dudz = (uc[cidx(nx, ny, i, j, ku)]
                    - uc[cidx(nx, ny, i, j, kd)])
                    / dk;
                let dvdx = (vc[cidx(nx, ny, ir, j, k)]
                    - vc[cidx(nx, ny, il, j, k)])
                    / di;
                let dvdz = (vc[cidx(nx, ny, i, j, ku)]
                    - vc[cidx(nx, ny, i, j, kd)])
                    / dk;
                let dwdx = (wc[cidx(nx, ny, ir, j, k)]
                    - wc[cidx(nx, ny, il, j, k)])
                    / di;
                let dwdy = (wc[cidx(nx, ny, i, ju, k)]
                    - wc[cidx(nx, ny, i, jd, k)])
                    / dj;
                let cx = dwdy - dvdz;
                let cy = dudz - dwdx;
                let cz = dvdx - dudy;
                let idx = cidx(nx, ny, i, j, k);
                curl_x[idx] = cx;
                curl_y[idx] = cy;
                curl_z[idx] = cz;
                mag[idx] = (cx * cx + cy * cy + cz * cz).sqrt();
            }
        }
    }
    let mut fx = vec![0.0; n];
    let mut fy = vec![0.0; n];
    let mut fz = vec![0.0; n];
    for k in 0..nz {
        let kd = k.saturating_sub(1);
        let ku = (k + 1).min(nz - 1);
        let dk = (ku - kd).max(1) as f64 * h;
        for j in 0..ny {
            let jd = j.saturating_sub(1);
            let ju = (j + 1).min(ny - 1);
            let dj = (ju - jd).max(1) as f64 * h;
            for i in 0..nx {
                let il = i.saturating_sub(1);
                let ir = (i + 1).min(nx - 1);
                let di = (ir - il).max(1) as f64 * h;
                let dmx = (mag[cidx(nx, ny, ir, j, k)]
                    - mag[cidx(nx, ny, il, j, k)])
                    / di;
                let dmy = (mag[cidx(nx, ny, i, ju, k)]
                    - mag[cidx(nx, ny, i, jd, k)])
                    / dj;
                let dmz = (mag[cidx(nx, ny, i, j, ku)]
                    - mag[cidx(nx, ny, i, j, kd)])
                    / dk;
                let len = (dmx * dmx + dmy * dmy + dmz * dmz).sqrt();
                let idx = cidx(nx, ny, i, j, k);
                if len <= 1e-12 || !len.is_finite() {
                    continue;
                }
                let nx_ = dmx / len;
                let ny_ = dmy / len;
                let nz_ = dmz / len;
                let (wx, wy, wz) = (curl_x[idx], curl_y[idx], curl_z[idx]);
                let scale = epsilon * h;
                fx[idx] = scale * (ny_ * wz - nz_ * wy);
                fy[idx] = scale * (nz_ * wx - nx_ * wz);
                fz[idx] = scale * (nx_ * wy - ny_ * wx);
            }
        }
    }
    for k in 0..nz {
        for j in 0..ny {
            for i in 1..nx {
                let idx = uidx(nx, ny, i, j, k);
                if grid.au[idx] <= APERTURE_EPSILON {
                    continue;
                }
                let left = cidx(nx, ny, i - 1, j, k);
                let right = cidx(nx, ny, i, j, k);
                let force = 0.5 * (fx[left] + fx[right]);
                let value = grid.u[idx] + force * dt;
                grid.u[idx] = if value.is_finite() { value } else { 0.0 };
            }
        }
    }
    for k in 0..nz {
        for j in 1..ny {
            for i in 0..nx {
                let idx = vidx(nx, ny, i, j, k);
                if grid.av[idx] <= APERTURE_EPSILON {
                    continue;
                }
                let low = cidx(nx, ny, i, j - 1, k);
                let high = cidx(nx, ny, i, j, k);
                let force = 0.5 * (fy[low] + fy[high]);
                let value = grid.v[idx] + force * dt;
                grid.v[idx] = if value.is_finite() { value } else { 0.0 };
            }
        }
    }
    for k in 1..nz {
        for j in 0..ny {
            for i in 0..nx {
                let idx = widx(nx, ny, i, j, k);
                if grid.aw[idx] <= APERTURE_EPSILON {
                    continue;
                }
                let low = cidx(nx, ny, i, j, k - 1);
                let high = cidx(nx, ny, i, j, k);
                let force = 0.5 * (fz[low] + fz[high]);
                let value = grid.w[idx] + force * dt;
                grid.w[idx] = if value.is_finite() { value } else { 0.0 };
            }
        }
    }
    Ok(())
}

/// Semi-Lagrangian advection of a cell-centred scalar field.
pub fn advect_scalar(
    grid: &MacGrid,
    field: &ScalarField3,
    dt: f64,
) -> FluidResult<ScalarField3> {
    if !dt.is_finite() {
        return Err(FluidError::invalid("dt", "dt must be finite"));
    }
    check_dims(grid, field)?;
    let nx = grid.nx;
    let ny = grid.ny;
    let nz = grid.nz;
    let mut out = ScalarField3::new(nx, ny, nz, grid.h, grid.origin)?;
    // Scalar fields store their samples at cell indices, which sit half a cell
    // behind the MAC cell-centre lattice; shift the backtracked point into
    // field-node coordinates before sampling.
    let half = DVec3::splat(0.5 * grid.h);
    for k in 0..nz {
        for j in 0..ny {
            for i in 0..nx {
                let center = grid.cell_center(i, j, k);
                let velocity = grid.velocity_at(center);
                let back = center - velocity * dt - half;
                let value = field.sample(back);
                out.values_mut()[cidx(nx, ny, i, j, k)] =
                    if value.is_finite() { value } else { 0.0 };
            }
        }
    }
    Ok(out)
}

/// One explicit diffusion pass with a clamped stability factor `1 / 6`.
pub fn diffuse_scalar(
    field: &mut ScalarField3,
    coefficient: f64,
    dt: f64,
) -> FluidResult<()> {
    if !coefficient.is_finite() || coefficient < 0.0 {
        return Err(FluidError::invalid(
            "coefficient",
            "diffusion coefficient must be finite and non-negative",
        ));
    }
    if !dt.is_finite() || dt < 0.0 {
        return Err(FluidError::invalid(
            "dt",
            "dt must be finite and non-negative",
        ));
    }
    if coefficient == 0.0 || dt == 0.0 {
        return Ok(());
    }
    let nx = field.nx();
    let ny = field.ny();
    let nz = field.nz();
    let h2 = field.h() * field.h();
    let alpha = (coefficient * dt / h2).min(1.0 / 6.0);
    let old = field.values().to_vec();
    let mut next = vec![0.0; old.len()];
    for k in 0..nz {
        let kd = k.saturating_sub(1);
        let ku = (k + 1).min(nz - 1);
        for j in 0..ny {
            let jd = j.saturating_sub(1);
            let ju = (j + 1).min(ny - 1);
            for i in 0..nx {
                let il = i.saturating_sub(1);
                let ir = (i + 1).min(nx - 1);
                let idx = cidx(nx, ny, i, j, k);
                let sum = old[cidx(nx, ny, il, j, k)]
                    + old[cidx(nx, ny, ir, j, k)]
                    + old[cidx(nx, ny, i, jd, k)]
                    + old[cidx(nx, ny, i, ju, k)]
                    + old[cidx(nx, ny, i, j, kd)]
                    + old[cidx(nx, ny, i, j, ku)];
                let value = old[idx] + alpha * (sum - 6.0 * old[idx]);
                next[idx] = if value.is_finite() { value } else { old[idx] };
            }
        }
    }
    field.values_mut().copy_from_slice(&next);
    Ok(())
}

/// Burn fuel where the temperature is above ignition, add heat and smoke,
/// then cool temperature toward ambient and decay smoke.
pub fn react(
    temperature: &mut ScalarField3,
    smoke: &mut ScalarField3,
    fuel: &mut ScalarField3,
    params: &PyroParams,
    dt: f64,
) -> FluidResult<ReactionStats> {
    if !dt.is_finite() || dt < 0.0 {
        return Err(FluidError::invalid(
            "dt",
            "dt must be finite and non-negative",
        ));
    }
    if temperature.nx() != smoke.nx()
        || temperature.ny() != smoke.ny()
        || temperature.nz() != smoke.nz()
        || temperature.nx() != fuel.nx()
        || temperature.ny() != fuel.ny()
        || temperature.nz() != fuel.nz()
    {
        return Err(FluidError::invalid(
            "fields",
            "temperature, smoke and fuel must share dimensions",
        ));
    }
    let n = temperature.values().len();
    let mut stats = ReactionStats::default();
    let burn_fraction = (params.burn_rate * dt).clamp(0.0, 1.0);
    let cool = (1.0 - params.cooling * dt).clamp(0.0, 1.0);
    let decay = (1.0 - params.smoke_decay * dt).clamp(0.0, 1.0);
    for idx in 0..n {
        let mut t = temperature.values()[idx];
        let mut s = smoke.values()[idx];
        let mut f = fuel.values()[idx];
        if !t.is_finite() || !s.is_finite() || !f.is_finite() {
            t = params.ambient_temperature;
            s = 0.0;
            f = 0.0;
        }
        if f > 0.0 && t >= params.ignition_temperature {
            let burn = (f * burn_fraction).min(f);
            f -= burn;
            t += params.heat_release * burn;
            s += params.smoke_yield * burn;
            stats.burned_fuel += burn;
            stats.heat_added += params.heat_release * burn;
            stats.ignited_cells += 1;
        }
        // Cool toward ambient from above and relax below ambient too.
        let ambient = params.ambient_temperature;
        t = ambient + (t - ambient) * cool;
        s = (s * decay).max(0.0);
        f = f.max(0.0);
        temperature.values_mut()[idx] = t;
        smoke.values_mut()[idx] = s;
        fuel.values_mut()[idx] = f;
    }
    Ok(stats)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::field::ScalarField3;
    use montrs_math::DVec3;

    fn grid() -> MacGrid {
        MacGrid::new(6, 6, 6, 1.0, DVec3::zero()).unwrap()
    }

    fn fields() -> (ScalarField3, ScalarField3, ScalarField3) {
        let t = ScalarField3::new(6, 6, 6, 1.0, DVec3::zero()).unwrap();
        let s = ScalarField3::new(6, 6, 6, 1.0, DVec3::zero()).unwrap();
        let f = ScalarField3::new(6, 6, 6, 1.0, DVec3::zero()).unwrap();
        (t, s, f)
    }

    #[test]
    fn buoyancy_rises_for_hot_smoke_and_falls_for_cold_smoke() {
        let mut g = grid();
        let (mut t, mut s, _f) = fields();
        for j in 0..6 {
            for k in 0..6 {
                for i in 0..6 {
                    t.set(i, j, k, 600.0);
                }
            }
        }
        let params = PyroParams::default();
        apply_buoyancy(&mut g, &t, &s, &params, 0.1).unwrap();
        for j in 1..6 {
            for k in 0..6 {
                for i in 0..6 {
                    let value = g.v[vidx(6, 6, i, j, k)];
                    assert!(value > 0.0, "hot air should rise, got {value}");
                }
            }
        }
        let mut g2 = grid();
        for value in s.values_mut() {
            *value = 2.0;
        }
        for value in t.values_mut() {
            *value = params.ambient_temperature;
        }
        apply_buoyancy(&mut g2, &t, &s, &params, 0.1).unwrap();
        assert!(g2.v[vidx(6, 6, 2, 3, 2)] < 0.0);
        let bad = ScalarField3::new(4, 4, 4, 1.0, DVec3::zero()).unwrap();
        assert!(apply_buoyancy(&mut g, &bad, &s, &params, 0.1).is_err());
        assert!(apply_buoyancy(&mut g, &t, &s, &params, 0.0).is_ok());
    }

    #[test]
    fn vorticity_confinement_is_finite_and_energy_preserving_at_zero() {
        let mut g = grid();
        let params = PyroParams::default();
        // A sheared velocity field with non-zero curl.
        for j in 0..6 {
            for k in 0..6 {
                for i in 0..6 {
                    let idx = uidx(6, 6, i, j, k);
                    g.v[vidx(6, 6, i, j, k)] = (i as f64) * 0.2;
                    g.w[widx(6, 6, i, j, k)] = (j as f64) * 0.1;
                    g.u[idx] = 0.0;
                }
            }
        }
        let before = g.clone();
        apply_vorticity_confinement(&mut g, &params, 0.1).unwrap();
        assert!(g.max_abs_velocity().is_finite());
        assert_ne!(g, before);
        let mut zero_params = params;
        zero_params.vorticity_confinement = 0.0;
        let mut g2 = grid();
        g2.v = before.v.clone();
        g2.w = before.w.clone();
        apply_vorticity_confinement(&mut g2, &zero_params, 0.1).unwrap();
        assert_eq!(g2.v, before.v);
        assert_eq!(g2.w, before.w);
    }

    #[test]
    fn advection_moves_a_scalar_downstream_and_diffusion_smooths() {
        let mut g = grid();
        for j in 0..6 {
            for k in 0..6 {
                for i in 0..6 {
                    let idx = uidx(6, 6, i, j, k);
                    if i > 0 && i < 6 {
                        g.u[idx] = 1.0;
                    }
                }
            }
        }
        let mut field = ScalarField3::new(6, 6, 6, 1.0, DVec3::zero()).unwrap();
        for j in 0..6 {
            for k in 0..6 {
                field.set(1, j, k, 1.0);
            }
        }
        let moved = advect_scalar(&g, &field, 0.5).unwrap();
        let peak_after = moved
            .values()
            .iter()
            .cloned()
            .fold(f64::NEG_INFINITY, f64::max);
        assert!(peak_after > 0.0);
        let mut smooth =
            ScalarField3::new(4, 4, 4, 1.0, DVec3::zero()).unwrap();
        smooth.set(2, 2, 2, 1.0);
        let before = smooth.values().to_vec();
        diffuse_scalar(&mut smooth, 0.2, 0.5).unwrap();
        assert_ne!(smooth.values(), before.as_slice());
        assert!(smooth.values().iter().all(|v| v.is_finite()));
        assert!(diffuse_scalar(&mut smooth, -1.0, 0.5).is_err());
        let bad = ScalarField3::new(3, 3, 3, 1.0, DVec3::zero()).unwrap();
        assert!(advect_scalar(&g, &bad, 0.1).is_err());
    }

    #[test]
    fn reaction_burns_fuel_adds_heat_and_smoke() {
        let (mut t, mut s, mut f) = fields();
        let params = PyroParams::default();
        for j in 0..6 {
            for k in 0..6 {
                for i in 0..6 {
                    t.set(i, j, k, params.ambient_temperature + 10.0);
                }
            }
        }
        // One hot cell with fuel.
        t.set(2, 2, 2, params.ignition_temperature + 50.0);
        f.set(2, 2, 2, 1.0);
        let fuel_before = f.values().iter().sum::<f64>();
        let stats = react(&mut t, &mut s, &mut f, &params, 0.1).unwrap();
        assert_eq!(stats.ignited_cells, 1);
        assert!(stats.burned_fuel > 0.0);
        assert!(stats.heat_added > 0.0);
        assert!(f.values().iter().sum::<f64>() < fuel_before);
        assert!(s.get(2, 2, 2).unwrap() > 0.0);
        assert!(t.get(2, 2, 2).unwrap() > params.ignition_temperature);
        let mut bad = ScalarField3::new(2, 2, 2, 1.0, DVec3::zero()).unwrap();
        assert!(react(&mut t, &mut s, &mut bad, &params, 0.1).is_err());
    }
}
