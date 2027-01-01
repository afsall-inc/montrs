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

//! Deterministic procedural noise: integer hashing, gradient (Perlin) noise,
//! fractal sums and Worley cellular noise.
//!
//! Every function is a pure function of its coordinates and seed, so noise
//! fields match bit-for-bit between native and WASM builds.

/// 32-bit integer hash (lowbias32).
pub fn hash_u32(mut x: u32) -> u32 {
    x ^= x >> 16;
    x = x.wrapping_mul(0x7FEB_352D);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846C_A68B);
    x ^= x >> 16;
    x
}

/// Hash three integer lattice coordinates plus a seed into `[0, 1)`.
pub fn hash3(ix: i32, iy: i32, iz: i32, seed: u32) -> f64 {
    let mut h = seed;
    h = hash_u32(h ^ ix as u32);
    h = hash_u32(h.wrapping_add(iy as u32).wrapping_mul(0x9E37_79B9));
    h = hash_u32(h.wrapping_add(iz as u32).wrapping_mul(0x85EB_CA6B));
    h as f64 * (1.0 / 4_294_967_296.0)
}

fn fade(t: f64) -> f64 {
    t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
}

fn lerp(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}

fn grad3(
    ix: i32,
    iy: i32,
    iz: i32,
    seed: u32,
    dx: f64,
    dy: f64,
    dz: f64,
) -> f64 {
    let h = hash_u32(
        hash_u32(
            hash_u32(seed ^ ix as u32) ^ (iy as u32).wrapping_mul(0x9E37_79B9),
        ) ^ (iz as u32).wrapping_mul(0x85EB_CA6B),
    );
    match h & 15 {
        0 => dx + dy,
        1 => -dx + dy,
        2 => dx - dy,
        3 => -dx - dy,
        4 => dx + dz,
        5 => -dx + dz,
        6 => dx - dz,
        7 => -dx - dz,
        8 => dy + dz,
        9 => -dy + dz,
        10 => dy - dz,
        11 => -dy - dz,
        12 => dx + dy,
        13 => -dy + dz,
        14 => -dx + dy,
        _ => -dy - dz,
    }
}

/// 3D gradient noise in roughly `[-1, 1]`.
pub fn perlin3(x: f64, y: f64, z: f64, seed: u32) -> f64 {
    let (x0, y0, z0) = (x.floor(), y.floor(), z.floor());
    let (ix, iy, iz) = (x0 as i32, y0 as i32, z0 as i32);
    let (fx, fy, fz) = (x - x0, y - y0, z - z0);
    let (u, v, w) = (fade(fx), fade(fy), fade(fz));

    let n000 = grad3(ix, iy, iz, seed, fx, fy, fz);
    let n100 = grad3(ix + 1, iy, iz, seed, fx - 1.0, fy, fz);
    let n010 = grad3(ix, iy + 1, iz, seed, fx, fy - 1.0, fz);
    let n110 = grad3(ix + 1, iy + 1, iz, seed, fx - 1.0, fy - 1.0, fz);
    let n001 = grad3(ix, iy, iz + 1, seed, fx, fy, fz - 1.0);
    let n101 = grad3(ix + 1, iy, iz + 1, seed, fx - 1.0, fy, fz - 1.0);
    let n011 = grad3(ix, iy + 1, iz + 1, seed, fx, fy - 1.0, fz - 1.0);
    let n111 =
        grad3(ix + 1, iy + 1, iz + 1, seed, fx - 1.0, fy - 1.0, fz - 1.0);

    let nx00 = lerp(n000, n100, u);
    let nx10 = lerp(n010, n110, u);
    let nx01 = lerp(n001, n101, u);
    let nx11 = lerp(n011, n111, u);
    let nxy0 = lerp(nx00, nx10, v);
    let nxy1 = lerp(nx01, nx11, v);
    lerp(nxy0, nxy1, w)
}

/// 2D gradient noise in roughly `[-1, 1]`.
pub fn perlin2(x: f64, y: f64, seed: u32) -> f64 {
    perlin3(x, y, 0.0, seed)
}

/// Fractal Brownian motion over [`perlin3`].
pub fn fbm3(
    x: f64,
    y: f64,
    z: f64,
    seed: u32,
    octaves: u32,
    lacunarity: f64,
    gain: f64,
) -> f64 {
    if octaves == 0 {
        return 0.0;
    }
    let mut sum = 0.0;
    let mut amp = 1.0;
    let mut freq = 1.0;
    let mut norm = 0.0;
    for o in 0..octaves {
        sum +=
            amp * perlin3(x * freq, y * freq, z * freq, seed.wrapping_add(o));
        norm += amp;
        amp *= gain;
        freq *= lacunarity;
    }
    if norm == 0.0 { 0.0 } else { sum / norm }
}

/// Fractal Brownian motion over [`perlin2`].
pub fn fbm2(
    x: f64,
    y: f64,
    seed: u32,
    octaves: u32,
    lacunarity: f64,
    gain: f64,
) -> f64 {
    fbm3(x, y, 0.0, seed, octaves, lacunarity, gain)
}

/// Ridged multifractal over [`perlin3`], in `[0, 1]`.
pub fn ridged3(
    x: f64,
    y: f64,
    z: f64,
    seed: u32,
    octaves: u32,
    lacunarity: f64,
    gain: f64,
) -> f64 {
    if octaves == 0 {
        return 0.0;
    }
    let mut sum = 0.0;
    let mut amp = 0.5;
    let mut freq = 1.0;
    let mut weight = 1.0;
    for o in 0..octaves {
        let n = 1.0
            - perlin3(x * freq, y * freq, z * freq, seed.wrapping_add(o)).abs();
        let n = n * n * weight;
        weight = n.clamp(0.0, 1.0);
        sum += n * amp;
        amp *= gain;
        freq *= lacunarity;
    }
    sum.clamp(0.0, 1.0)
}

/// Worley (cellular) noise: nearest and second-nearest feature distances.
pub fn worley3(x: f64, y: f64, z: f64, seed: u32) -> (f64, f64) {
    let (x0, y0, z0) = (x.floor(), y.floor(), z.floor());
    let (ix, iy, iz) = (x0 as i32, y0 as i32, z0 as i32);
    let mut f1 = f64::INFINITY;
    let mut f2 = f64::INFINITY;
    for dz in -1..=1 {
        for dy in -1..=1 {
            for dx in -1..=1 {
                let (cx, cy, cz) = (ix + dx, iy + dy, iz + dz);
                let px = cx as f64 + hash3(cx, cy, cz, seed);
                let py = cy as f64 + hash3(cx, cy, cz, seed.wrapping_add(1));
                let pz = cz as f64 + hash3(cx, cy, cz, seed.wrapping_add(2));
                let d =
                    ((px - x).powi(2) + (py - y).powi(2) + (pz - z).powi(2))
                        .sqrt();
                if d < f1 {
                    f2 = f1;
                    f1 = d;
                } else if d < f2 {
                    f2 = d;
                }
            }
        }
    }
    (f1, f2)
}

/// 2D Worley noise.
pub fn worley2(x: f64, y: f64, seed: u32) -> (f64, f64) {
    worley3(x, y, 0.0, seed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hash_is_stable() {
        assert_eq!(hash_u32(0), 0);
        assert_ne!(hash_u32(1), hash_u32(2));
        let a = hash3(3, -7, 11, 5);
        let b = hash3(3, -7, 11, 5);
        assert_eq!(a, b);
        assert!((0.0..1.0).contains(&a));
    }

    #[test]
    fn perlin_is_zero_at_lattice_points() {
        for i in 0..8 {
            let v = perlin3(i as f64, 0.0, 0.0, 1);
            assert!(v.abs() < 1e-12, "lattice {i} gave {v}");
        }
    }

    #[test]
    fn perlin_is_bounded_and_continuous() {
        let mut prev = perlin2(0.0, 0.3, 3);
        for i in 1..2000 {
            let x = i as f64 * 0.001;
            let v = perlin2(x, 0.3, 3);
            assert!(v.abs() <= 1.5, "value {v} out of range");
            assert!((v - prev).abs() < 0.05, "discontinuity at {x}");
            prev = v;
        }
    }

    #[test]
    fn fbm_is_bounded() {
        for i in 0..256 {
            let x = i as f64 * 0.05;
            let v = fbm3(x, x * 0.7, -x, 9, 5, 2.0, 0.5);
            assert!(v.abs() <= 1.5);
            assert!(
                (0.0..=1.0).contains(&ridged3(x, 0.2, 0.4, 9, 4, 2.0, 0.5))
            );
        }
        assert_eq!(fbm3(0.0, 0.0, 0.0, 1, 0, 2.0, 0.5), 0.0);
    }

    #[test]
    fn worley_orders_distances() {
        for i in 0..64 {
            let x = i as f64 * 0.13;
            let (f1, f2) = worley3(x, 0.5, -0.25, 4);
            assert!(f1 <= f2);
            assert!(f1 >= 0.0);
        }
    }
}
