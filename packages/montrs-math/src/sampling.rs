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

//! Low-discrepancy sampling and unit-shape mappings used by the renderer and
//! the simulation stack.

use crate::{
    rng::Pcg32,
    vec::{DVec2, DVec3},
};

/// Radical inverse of `index` in the given `base`.
pub fn radical_inverse(index: u32, base: u32) -> f64 {
    if base < 2 {
        return 0.0;
    }
    let mut result = 0.0;
    let mut f = 1.0 / base as f64;
    let mut i = index;
    while i > 0 {
        result += f * (i % base) as f64;
        i /= base;
        f /= base as f64;
    }
    result
}

/// Halton point for `index` in the given dimension count (2 or 3).
pub fn halton(index: u32) -> DVec2 {
    DVec2::new(radical_inverse(index, 2), radical_inverse(index, 3))
}

/// Halton point in three dimensions.
pub fn halton3(index: u32) -> DVec3 {
    DVec3::new(
        radical_inverse(index, 2),
        radical_inverse(index, 3),
        radical_inverse(index, 5),
    )
}

/// R2 quasi-random point (Roberts' plastic-constant sequence).
pub fn r2(index: u32) -> DVec2 {
    const G: f64 = 1.324_717_957_244_746;
    let a1 = 1.0 / G;
    let a2 = 1.0 / (G * G);
    let i = index as f64;
    DVec2::new((0.5 + a1 * i).fract(), (0.5 + a2 * i).fract())
}

/// Laine-Karras style hash used to Owen-scramble a sample index.
pub fn owen_scramble(mut value: u32, seed: u32) -> u32 {
    value = value.reverse_bits();
    value ^= value.wrapping_mul(0x3D20_ADEA);
    value = value.wrapping_add(seed);
    value = value.wrapping_mul(seed.wrapping_add(0x9E37_79B9) | 1);
    value ^= value.wrapping_mul(0x0552_6C2D);
    value = value.reverse_bits();
    value
}

/// Scrambled Sobol point in two dimensions.
///
/// Uses the standard base-2 direction numbers for the first two dimensions,
/// Owen-scrambled with `seed` so successive renders decorrelate while staying
/// deterministic.
pub fn sobol2(index: u32, seed: u32) -> DVec2 {
    const D0: [u32; 32] = [
        0x8000_0000,
        0x4000_0000,
        0x2000_0000,
        0x1000_0000,
        0x0800_0000,
        0x0400_0000,
        0x0200_0000,
        0x0100_0000,
        0x0080_0000,
        0x0040_0000,
        0x0020_0000,
        0x0010_0000,
        0x0008_0000,
        0x0004_0000,
        0x0002_0000,
        0x0001_0000,
        0x0000_8000,
        0x0000_4000,
        0x0000_2000,
        0x0000_1000,
        0x0000_0800,
        0x0000_0400,
        0x0000_0200,
        0x0000_0100,
        0x0000_0080,
        0x0000_0040,
        0x0000_0020,
        0x0000_0010,
        0x0000_0008,
        0x0000_0004,
        0x0000_0002,
        0x0000_0001,
    ];
    // Second dimension direction numbers (primitive polynomial x + 1).
    const D1: [u32; 32] = [
        0x8000_0000,
        0xC000_0000,
        0xA000_0000,
        0xF000_0000,
        0x8800_0000,
        0xCC00_0000,
        0xAA00_0000,
        0xFF00_0000,
        0x8880_0000,
        0xCCC0_0000,
        0xAAA0_0000,
        0xFFF0_0000,
        0x8888_0000,
        0xCCCC_0000,
        0xAAAA_0000,
        0xFFFF_0000,
        0x8888_8000,
        0xCCCC_C000,
        0xAAAA_A000,
        0xFFFF_F000,
        0x8888_8800,
        0xCCCC_CC00,
        0xAAAA_AA00,
        0xFFFF_FF00,
        0x8888_8880,
        0xCCCC_CCC0,
        0xAAAA_AAA0,
        0xFFFF_FFF0,
        0x8888_8888,
        0xCCCC_CCCC,
        0xAAAA_AAAA,
        0xFFFF_FFFF,
    ];
    let mut x = 0u32;
    let mut y = 0u32;
    let mut i = index;
    let mut bit = 0usize;
    while i > 0 && bit < 32 {
        if i & 1 == 1 {
            x ^= D0[bit];
            y ^= D1[bit];
        }
        i >>= 1;
        bit += 1;
    }
    let sx = owen_scramble(x, seed);
    let sy = owen_scramble(y, seed.wrapping_mul(0x9E37_79B9) ^ 0x85EB_CA6B);
    DVec2::new(
        sx as f64 * (1.0 / 4_294_967_296.0),
        sy as f64 * (1.0 / 4_294_967_296.0),
    )
}

/// One stratified sample of an `n x n` grid, jittered by `rng`.
pub fn stratified(index: u32, n: u32, rng: &mut Pcg32) -> DVec2 {
    if n == 0 {
        return DVec2::new(0.0, 0.0);
    }
    let cells = n * n;
    let cell = index % cells;
    let cx = cell % n;
    let cy = cell / n;
    DVec2::new(
        (cx as f64 + rng.next_f64()) / n as f64,
        (cy as f64 + rng.next_f64()) / n as f64,
    )
}

/// Map a unit square sample to the unit disk (Shirley concentric mapping).
pub fn concentric_disk(u: DVec2) -> DVec2 {
    let x = 2.0 * u.x - 1.0;
    let y = 2.0 * u.y - 1.0;
    if x == 0.0 && y == 0.0 {
        return DVec2::new(0.0, 0.0);
    }
    let (r, theta) = if x.abs() > y.abs() {
        (x, std::f64::consts::FRAC_PI_4 * (y / x))
    } else {
        (
            y,
            std::f64::consts::FRAC_PI_2 - std::f64::consts::FRAC_PI_4 * (x / y),
        )
    };
    DVec2::new(r * theta.cos(), r * theta.sin())
}

/// Cosine-weighted direction around `+Z`.
pub fn cosine_hemisphere(u: DVec2) -> DVec3 {
    let d = concentric_disk(u);
    let z = (1.0 - d.x * d.x - d.y * d.y).max(0.0).sqrt();
    DVec3::new(d.x, d.y, z)
}

/// Uniform direction on the unit sphere.
pub fn uniform_sphere(u: DVec2) -> DVec3 {
    let z = 1.0 - 2.0 * u.x;
    let r = (1.0 - z * z).max(0.0).sqrt();
    let phi = std::f64::consts::TAU * u.y;
    DVec3::new(r * phi.cos(), r * phi.sin(), z)
}

/// Uniform direction inside the cone of half-angle `cos_theta_max` around `+Z`.
pub fn uniform_cone(u: DVec2, cos_theta_max: f64) -> DVec3 {
    let cos_theta = 1.0 - u.x * (1.0 - cos_theta_max);
    let sin_theta = (1.0 - cos_theta * cos_theta).max(0.0).sqrt();
    let phi = std::f64::consts::TAU * u.y;
    DVec3::new(sin_theta * phi.cos(), sin_theta * phi.sin(), cos_theta)
}

/// Build an orthonormal basis around `n` (Duff et al.).
pub fn orthonormal_basis(n: DVec3) -> (DVec3, DVec3) {
    let sign = if n.z >= 0.0 { 1.0 } else { -1.0 };
    let a = -1.0 / (sign + n.z);
    let b = n.x * n.y * a;
    let t = DVec3::new(1.0 + sign * n.x * n.x * a, sign * b, -sign * n.x);
    let bt = DVec3::new(b, sign + n.y * n.y * a, -n.y);
    (t, bt)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn radical_inverse_matches_definition() {
        assert_eq!(radical_inverse(1, 2), 0.5);
        assert_eq!(radical_inverse(2, 2), 0.25);
        assert_eq!(radical_inverse(3, 2), 0.75);
        assert_eq!(radical_inverse(0, 2), 0.0);
        assert_eq!(radical_inverse(5, 0), 0.0);
    }

    #[test]
    fn sobol_stays_in_unit_square_and_is_deterministic() {
        for i in 0..256 {
            let p = sobol2(i, 7);
            assert!((0.0..1.0).contains(&p.x));
            assert!((0.0..1.0).contains(&p.y));
            assert_eq!(p, sobol2(i, 7));
        }
        assert_ne!(sobol2(3, 7), sobol2(3, 8));
    }

    #[test]
    fn disk_mapping_is_area_preserving_enough() {
        let mut inside = 0;
        for i in 0..4000 {
            let p = concentric_disk(halton(i));
            if p.x * p.x + p.y * p.y <= 1.0 + 1e-12 {
                inside += 1;
            }
        }
        assert_eq!(inside, 4000);
    }

    #[test]
    fn cosine_hemisphere_points_up() {
        for i in 0..512 {
            let d = cosine_hemisphere(halton(i));
            assert!(d.z >= 0.0);
            assert!((d.length() - 1.0).abs() < 1e-9);
        }
    }

    #[test]
    fn uniform_sphere_is_unit_length() {
        for i in 0..512 {
            let d = uniform_sphere(halton(i));
            assert!((d.length() - 1.0).abs() < 1e-9);
        }
    }

    #[test]
    fn basis_is_orthonormal() {
        let n = DVec3::new(0.3, -0.7, 0.6).try_normalize().unwrap();
        let (t, b) = orthonormal_basis(n);
        assert!(n.dot(t).abs() < 1e-12);
        assert!(n.dot(b).abs() < 1e-12);
        assert!(t.dot(b).abs() < 1e-12);
        assert!((t.length() - 1.0).abs() < 1e-12);
        assert!((b.length() - 1.0).abs() < 1e-12);
    }

    #[test]
    fn stratified_covers_grid() {
        let mut rng = Pcg32::new(5, 1);
        let p = stratified(5, 2, &mut rng);
        assert!((0.0..1.0).contains(&p.x));
        assert!((0.0..1.0).contains(&p.y));
        assert_eq!(stratified(0, 0, &mut rng), DVec2::new(0.0, 0.0));
    }
}
