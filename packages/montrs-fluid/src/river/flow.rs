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

//! River hydraulics, D8 watershed routing and rapids descriptors.
//!
//! All routing uses a fixed neighbour order and strict downhill descent, so
//! accumulation, channel traces and basin labels are deterministic functions
//! of the height field.

use crate::{
    error::{FluidError, FluidResult},
    field::ScalarField2,
};

/// Neighbour order used by D8 routing (E, W, N, S, NE, NW, SE, SW).
const NEIGHBOURS: [(isize, isize); 8] = [
    (1, 0),
    (-1, 0),
    (0, 1),
    (0, -1),
    (1, 1),
    (-1, 1),
    (1, -1),
    (-1, -1),
];

/// Manning's velocity `(1/n) h^(2/3) sqrt(S)` for an open channel.
pub fn manning_velocity(
    depth: f64,
    slope: f64,
    roughness: f64,
) -> FluidResult<f64> {
    if !depth.is_finite() || depth < 0.0 {
        return Err(FluidError::invalid(
            "depth",
            "depth must be finite and non-negative",
        ));
    }
    if !slope.is_finite() || slope < 0.0 {
        return Err(FluidError::invalid(
            "slope",
            "slope must be finite and non-negative",
        ));
    }
    if !roughness.is_finite() || roughness <= 0.0 {
        return Err(FluidError::invalid(
            "roughness",
            "roughness must be finite and positive",
        ));
    }
    Ok((1.0 / roughness) * depth.powf(2.0 / 3.0) * slope.sqrt())
}

/// Hydraulic radius `A / P` of a wetted cross-section.
pub fn hydraulic_radius(area: f64, wetted_perimeter: f64) -> FluidResult<f64> {
    if !area.is_finite() || area < 0.0 {
        return Err(FluidError::invalid(
            "area",
            "area must be finite and non-negative",
        ));
    }
    if !wetted_perimeter.is_finite() || wetted_perimeter <= 0.0 {
        return Err(FluidError::invalid(
            "wetted_perimeter",
            "wetted perimeter must be finite and positive",
        ));
    }
    Ok(area / wetted_perimeter)
}

/// Froude number `u / sqrt(g h)`.
pub fn froude(speed: f64, depth: f64, gravity: f64) -> FluidResult<f64> {
    if !speed.is_finite() || speed < 0.0 {
        return Err(FluidError::invalid(
            "speed",
            "speed must be finite and non-negative",
        ));
    }
    if !depth.is_finite() || depth <= 0.0 {
        return Err(FluidError::invalid(
            "depth",
            "depth must be finite and positive",
        ));
    }
    if !gravity.is_finite() || gravity <= 0.0 {
        return Err(FluidError::invalid(
            "gravity",
            "gravity must be finite and positive",
        ));
    }
    Ok(speed / (gravity * depth).sqrt())
}

/// Reynolds number `u R / ν`.
pub fn reynolds(
    speed: f64,
    hydraulic_radius: f64,
    kinematic_viscosity: f64,
) -> FluidResult<f64> {
    if !speed.is_finite() || speed < 0.0 {
        return Err(FluidError::invalid(
            "speed",
            "speed must be finite and non-negative",
        ));
    }
    if !hydraulic_radius.is_finite() || hydraulic_radius < 0.0 {
        return Err(FluidError::invalid(
            "hydraulic_radius",
            "hydraulic radius must be finite and non-negative",
        ));
    }
    if !kinematic_viscosity.is_finite() || kinematic_viscosity <= 0.0 {
        return Err(FluidError::invalid(
            "kinematic_viscosity",
            "kinematic viscosity must be finite and positive",
        ));
    }
    Ok(speed * hydraulic_radius / kinematic_viscosity)
}

/// Stream power per unit length `ρ g Q S`.
pub fn stream_power(
    discharge: f64,
    slope: f64,
    density: f64,
    gravity: f64,
) -> FluidResult<f64> {
    for (name, value) in [
        ("discharge", discharge),
        ("slope", slope),
        ("density", density),
        ("gravity", gravity),
    ] {
        if !value.is_finite() || value < 0.0 {
            return Err(FluidError::invalid(
                name,
                "stream-power inputs must be finite and non-negative",
            ));
        }
    }
    Ok(density * gravity * discharge * slope)
}

/// Coarse classification of a rapid.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RapidsClass {
    /// Low-gradient, sub-critical flow.
    Riffle,
    /// Moderately steep or super-critical flow.
    Rapid,
    /// Steep drop with high aeration.
    Cascade,
    /// Fast, confined chute with critical-to-supercritical flow.
    Chute,
}

/// Visual and hydraulic summary of a rapid.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RapidsDescriptor {
    /// Coarse class.
    pub class: RapidsClass,
    /// Combined intensity measure (monotone in slope and speed).
    pub intensity: f64,
    /// Froude number of the flow.
    pub froude: f64,
    /// Aeration fraction in `[0, 1]`.
    pub aeration: f64,
    /// Foam fraction in `[0, 1]`.
    pub foam: f64,
}

/// Classify a rapid from its bed slope, velocity and depth.
pub fn rapids_descriptor(
    slope: f64,
    velocity: f64,
    depth: f64,
    gravity: f64,
) -> FluidResult<RapidsDescriptor> {
    if !slope.is_finite() || slope < 0.0 {
        return Err(FluidError::invalid(
            "slope",
            "slope must be finite and non-negative",
        ));
    }
    let fr = froude(velocity, depth, gravity)?;
    let class = if slope >= 0.5 {
        RapidsClass::Cascade
    } else if fr >= 1.2 {
        RapidsClass::Chute
    } else if fr >= 0.6 || slope >= 0.1 {
        RapidsClass::Rapid
    } else {
        RapidsClass::Riffle
    };
    let aeration = ((fr - 0.4) / 1.6).clamp(0.0, 1.0);
    let foam = (aeration + (slope * 0.5).min(0.5)).clamp(0.0, 1.0);
    let intensity = fr * (0.5 + slope);
    Ok(RapidsDescriptor {
        class,
        intensity,
        froude: fr,
        aeration,
        foam,
    })
}

/// Downslope receiver of node `(i, j)`, or `None` at a sink or out of range.
pub fn steepest_descent(
    height: &ScalarField2,
    i: usize,
    j: usize,
) -> Option<(usize, usize)> {
    let current = height.get(i, j)?;
    let nx = height.nx() as isize;
    let ny = height.ny() as isize;
    let mut best: Option<(usize, usize, f64)> = None;
    for (dx, dy) in NEIGHBOURS {
        let ni = i as isize + dx;
        let nj = j as isize + dy;
        if ni < 0 || nj < 0 || ni >= nx || nj >= ny {
            continue;
        }
        let ni = ni as usize;
        let nj = nj as usize;
        let Some(h) = height.get(ni, nj) else {
            continue;
        };
        if h >= current {
            continue;
        }
        match best {
            Some((_, _, bh)) if h >= bh => {}
            _ => best = Some((ni, nj, h)),
        }
    }
    best.map(|(i, j, _)| (i, j))
}

/// D8 flow accumulation: every cell starts with `1.0` and passes its
/// accumulated value to its steepest downhill neighbour.
///
/// Cells are visited in descending height order with the linear index as the
/// tie-break, which makes the accumulation independent of hash order.
pub fn flow_accumulation(height: &ScalarField2) -> FluidResult<ScalarField2> {
    let nx = height.nx();
    let ny = height.ny();
    let mut acc = ScalarField2::new(nx, ny, height.h(), height.origin())?;
    acc.fill(1.0);
    let mut order: Vec<(usize, f64)> = height
        .values()
        .iter()
        .enumerate()
        .map(|(idx, h)| (idx, *h))
        .collect();
    order.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
    for (idx, _) in order {
        let i = idx % nx;
        let j = idx / nx;
        if let Some((ri, rj)) = steepest_descent(height, i, j) {
            let r_idx = ri + nx * rj;
            let value = acc.values()[idx];
            acc.values_mut()[r_idx] += value;
        }
    }
    Ok(acc)
}

/// Follow the steepest-descent channel from `start` for at most `max_steps`
/// nodes (including `start`).
pub fn trace_channel(
    height: &ScalarField2,
    start: (usize, usize),
    max_steps: usize,
) -> FluidResult<Vec<(usize, usize)>> {
    if start.0 >= height.nx() || start.1 >= height.ny() {
        return Err(FluidError::invalid(
            "start",
            "start node is outside the height field",
        ));
    }
    if max_steps == 0 {
        return Err(FluidError::invalid(
            "max_steps",
            "channel trace needs at least one step",
        ));
    }
    let mut path = Vec::with_capacity(max_steps.min(1024));
    let mut current = start;
    for _ in 0..max_steps {
        path.push(current);
        match steepest_descent(height, current.0, current.1) {
            Some(next) if next != current => current = next,
            _ => break,
        }
    }
    Ok(path)
}

/// Label every cell with the linear index of the sink (or edge outlet) it
/// drains to under D8 routing.
pub fn watershed_basins(height: &ScalarField2) -> Vec<usize> {
    let nx = height.nx();
    let ny = height.ny();
    let count = nx * ny;
    let mut labels = vec![usize::MAX; count];
    let mut path = Vec::new();
    for start in 0..count {
        if labels[start] != usize::MAX {
            continue;
        }
        path.clear();
        let mut current = start;
        let label = loop {
            if labels[current] != usize::MAX {
                break labels[current];
            }
            path.push(current);
            let i = current % nx;
            let j = current / nx;
            match steepest_descent(height, i, j) {
                Some((ni, nj)) => {
                    let next = ni + nx * nj;
                    if path.len() > count || next == current {
                        break current;
                    }
                    current = next;
                }
                None => break current,
            }
        };
        for idx in path.iter().rev() {
            labels[*idx] = label;
        }
    }
    labels
}

#[cfg(test)]
mod tests {
    use super::*;
    use montrs_math::DVec2;

    fn ramp() -> ScalarField2 {
        let mut f = ScalarField2::new(8, 8, 1.0, DVec2::zero()).unwrap();
        for j in 0..8 {
            for i in 0..8 {
                f.set(i, j, 10.0 - i as f64 - 0.25 * j as f64);
            }
        }
        f
    }

    #[test]
    fn hydraulic_helpers_validate_and_compute() {
        let v = manning_velocity(2.0, 0.01, 0.03).unwrap();
        assert!(v > 0.0 && v.is_finite());
        assert!(manning_velocity(-1.0, 0.01, 0.03).is_err());
        assert!(manning_velocity(1.0, 0.01, 0.0).is_err());
        assert!((hydraulic_radius(4.0, 2.0).unwrap() - 2.0).abs() < 1e-12);
        assert!(hydraulic_radius(4.0, 0.0).is_err());
        assert!(
            (froude(2.0, 1.0, 9.81).unwrap() - 2.0 / 9.81_f64.sqrt()).abs()
                < 1e-12
        );
        assert!(reynolds(1.0, 1.0, 1e-6).unwrap() >= 1e6);
        assert!(stream_power(1.0, 0.1, 1000.0, 9.81).unwrap() > 0.0);
    }

    #[test]
    fn rapids_classification_responds_monotonically() {
        let calm = rapids_descriptor(0.02, 1.0, 1.0, 9.81).unwrap();
        let steep = rapids_descriptor(0.8, 4.0, 1.0, 9.81).unwrap();
        assert_eq!(calm.class, RapidsClass::Riffle);
        assert_eq!(steep.class, RapidsClass::Cascade);
        assert!(steep.intensity > calm.intensity);
        assert!(steep.aeration >= calm.aeration);
        assert!(rapids_descriptor(-0.1, 1.0, 1.0, 9.81).is_err());
        assert!(rapids_descriptor(0.1, 1.0, 0.0, 9.81).is_err());
    }

    #[test]
    fn d8_routing_accumulates_downhill() {
        let height = ramp();
        let acc = flow_accumulation(&height).unwrap();
        assert_eq!(acc.nx(), 8);
        assert_eq!(acc.ny(), 8);
        assert_eq!(steepest_descent(&height, 7, 7), None);
        assert_eq!(steepest_descent(&height, 3, 3), Some((4, 4)));
        assert!(steepest_descent(&height, 99, 0).is_none());
        let outlet = acc.get(7, 7).unwrap();
        assert!(outlet > 1.0, "accumulation at outlet {outlet}");
        for value in acc.values() {
            assert!(*value >= 1.0);
        }
        let path = trace_channel(&height, (0, 0), 64).unwrap();
        assert_eq!(path[0], (0, 0));
        assert_eq!(*path.last().unwrap(), (7, 7));
        assert!(trace_channel(&height, (0, 0), 0).is_err());
        assert!(trace_channel(&height, (99, 0), 4).is_err());
        let basins = watershed_basins(&height);
        assert_eq!(basins.len(), 64);
        let outlet_label = basins[7 + 8 * 7];
        assert!(basins.iter().all(|label| *label == outlet_label));
    }

    #[test]
    fn watershed_separates_two_valleys() {
        let mut height = ScalarField2::new(8, 4, 1.0, DVec2::zero()).unwrap();
        for j in 0..4 {
            for i in 0..8 {
                let h = if i < 4 {
                    4.0 - i as f64
                } else {
                    i as f64 - 3.0
                };
                height.set(i, j, h + 0.1 * j as f64);
            }
        }
        let basins = watershed_basins(&height);
        let left_sink = basins[3];
        let right_sink = basins[4];
        assert_ne!(left_sink, right_sink);
        assert_eq!(basins[0], left_sink);
        assert_eq!(basins[7], right_sink);
    }
}
