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

//! A self-contained complex DFT: radix-2 Cooley–Tukey for power-of-two
//! lengths and Bluestein's chirp-z algorithm for arbitrary lengths.
//!
//! No external FFT crate is used and no allocation depends on ambient state.
//! The forward transform computes `X[k] = Σ x[j] exp(-2πi jk/n)`, the inverse
//! computes `x[j] = (1/n) Σ X[k] exp(+2πi jk/n)`.

use crate::error::{FluidError, FluidResult};
use core::f64::consts::PI;

/// A double-precision complex number used by the ocean spectra and FFTs.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Complex {
    /// Real part.
    pub re: f64,
    /// Imaginary part.
    pub im: f64,
}

impl Complex {
    /// Build a complex number from its real and imaginary parts.
    pub fn new(re: f64, im: f64) -> Self {
        Self { re, im }
    }

    /// The additive identity.
    pub fn zero() -> Self {
        Self { re: 0.0, im: 0.0 }
    }

    /// Scale by a real factor.
    pub fn scale(self, factor: f64) -> Self {
        Self::new(self.re * factor, self.im * factor)
    }

    /// Complex conjugate.
    pub fn conj(self) -> Self {
        Self::new(self.re, -self.im)
    }

    /// Squared magnitude.
    pub fn norm_sqr(self) -> f64 {
        self.re * self.re + self.im * self.im
    }

    /// Magnitude.
    pub fn norm(self) -> f64 {
        self.norm_sqr().sqrt()
    }

    /// `exp(i * angle)`.
    pub fn from_angle(angle: f64) -> Self {
        Self::new(angle.cos(), angle.sin())
    }
}
impl core::ops::Add for Complex {
    type Output = Self;

    fn add(self, other: Self) -> Self {
        Self::new(self.re + other.re, self.im + other.im)
    }
}

impl core::ops::Sub for Complex {
    type Output = Self;

    fn sub(self, other: Self) -> Self {
        Self::new(self.re - other.re, self.im - other.im)
    }
}

impl core::ops::Mul for Complex {
    type Output = Self;

    fn mul(self, other: Self) -> Self {
        Self::new(
            self.re * other.re - self.im * other.im,
            self.re * other.im + self.im * other.re,
        )
    }
}

/// In-place radix-2 transform; `sign = -1` forward, `+1` inverse (unscaled).
fn radix2(data: &mut [Complex], sign: f64) {
    let n = data.len();
    let mut j = 0usize;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j ^= bit;
        if i < j {
            data.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let angle = sign * 2.0 * PI / len as f64;
        let wlen = Complex::from_angle(angle);
        let half = len / 2;
        let mut start = 0;
        while start < n {
            let mut w = Complex::new(1.0, 0.0);
            for k in 0..half {
                let u = data[start + k];
                let v = data[start + k + half] * w;
                data[start + k] = u + v;
                data[start + k + half] = u - v;
                w = w * wlen;
            }
            start += len;
        }
        len <<= 1;
    }
}

/// In-place Bluestein transform of arbitrary length; `sign = -1` forward,
/// `+1` inverse (unscaled).
fn bluestein(data: &mut [Complex], sign: f64) {
    let n = data.len();
    let m = (2 * n - 1).next_power_of_two();
    let modulus = 2 * n as u128;
    let mut chirp = vec![Complex::zero(); n];
    for (j, value) in chirp.iter_mut().enumerate() {
        let jj = j as u128;
        let phase = sign * PI * ((jj * jj) % modulus) as f64 / n as f64;
        *value = Complex::from_angle(phase);
    }
    let mut a = vec![Complex::zero(); m];
    let mut b = vec![Complex::zero(); m];
    for j in 0..n {
        a[j] = data[j] * chirp[j];
        b[j] = chirp[j].conj();
    }
    for j in 1..n {
        b[m - j] = chirp[j].conj();
    }
    radix2(&mut a, -1.0);
    radix2(&mut b, -1.0);
    for i in 0..m {
        a[i] = a[i] * b[i];
    }
    radix2(&mut a, 1.0);
    let inv_m = 1.0 / m as f64;
    for k in 0..n {
        data[k] = (a[k] * chirp[k]).scale(inv_m);
    }
}

fn dft_1d_raw(data: &mut [Complex], sign: f64) {
    let n = data.len();
    if n <= 1 {
        return;
    }
    if n.is_power_of_two() {
        radix2(data, sign);
    } else {
        bluestein(data, sign);
    }
}

/// Forward 1D DFT, unscaled.
pub fn fft_forward_1d(data: &mut [Complex]) {
    dft_1d_raw(data, -1.0);
}

/// Inverse 1D DFT, scaled by `1 / n`.
pub fn fft_inverse_1d(data: &mut [Complex]) {
    let n = data.len();
    dft_1d_raw(data, 1.0);
    if n > 0 {
        let inv = 1.0 / n as f64;
        for value in data.iter_mut() {
            *value = value.scale(inv);
        }
    }
}

/// Forward 2D DFT on an `nx * ny` row-major buffer, unscaled.
pub fn fft_forward_2d(
    data: &mut [Complex],
    nx: usize,
    ny: usize,
) -> FluidResult<()> {
    if nx == 0 || ny == 0 {
        return Err(FluidError::Degenerate("FFT grid has a zero dimension"));
    }
    if data.len() != nx * ny {
        return Err(FluidError::invalid(
            "data",
            "buffer length does not match nx * ny",
        ));
    }
    for j in 0..ny {
        let row = &mut data[j * nx..(j + 1) * nx];
        dft_1d_raw(row, -1.0);
    }
    let mut column = vec![Complex::zero(); ny];
    for i in 0..nx {
        for j in 0..ny {
            column[j] = data[j * nx + i];
        }
        dft_1d_raw(&mut column, -1.0);
        for j in 0..ny {
            data[j * nx + i] = column[j];
        }
    }
    Ok(())
}

/// Inverse 2D DFT on an `nx * ny` row-major buffer, scaled by `1 / (nx * ny)`.
pub fn fft_inverse_2d(
    data: &mut [Complex],
    nx: usize,
    ny: usize,
) -> FluidResult<()> {
    if nx == 0 || ny == 0 {
        return Err(FluidError::Degenerate("FFT grid has a zero dimension"));
    }
    if data.len() != nx * ny {
        return Err(FluidError::invalid(
            "data",
            "buffer length does not match nx * ny",
        ));
    }
    for j in 0..ny {
        let row = &mut data[j * nx..(j + 1) * nx];
        dft_1d_raw(row, 1.0);
    }
    let mut column = vec![Complex::zero(); ny];
    for i in 0..nx {
        for j in 0..ny {
            column[j] = data[j * nx + i];
        }
        dft_1d_raw(&mut column, 1.0);
        for j in 0..ny {
            data[j * nx + i] = column[j];
        }
    }
    let inv = 1.0 / (nx * ny) as f64;
    for value in data.iter_mut() {
        *value = value.scale(inv);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn roundtrip_1d(n: usize) {
        let original: Vec<Complex> = (0..n)
            .map(|i| {
                Complex::new((i as f64 * 0.7).sin(), (i as f64 * 0.3).cos())
            })
            .collect();
        let mut data = original.clone();
        fft_forward_1d(&mut data);
        fft_inverse_1d(&mut data);
        for (a, b) in original.iter().zip(data.iter()) {
            assert!((a.re - b.re).abs() < 1e-9, "re mismatch for n={n}");
            assert!((a.im - b.im).abs() < 1e-9, "im mismatch for n={n}");
        }
    }

    #[test]
    fn one_dimensional_roundtrips_powers_of_two() {
        for n in [1, 2, 4, 8, 16, 32] {
            roundtrip_1d(n);
        }
    }

    #[test]
    fn one_dimensional_roundtrips_arbitrary_lengths() {
        for n in [3, 5, 6, 7, 9, 12, 13] {
            roundtrip_1d(n);
        }
    }

    #[test]
    fn forward_dft_of_a_constant_is_a_delta() {
        let mut data = vec![Complex::new(1.0, 0.0); 8];
        fft_forward_1d(&mut data);
        assert!((data[0].re - 8.0).abs() < 1e-12);
        for value in &data[1..] {
            assert!(value.norm() < 1e-12);
        }
    }

    #[test]
    fn inverse_dft_of_a_delta_is_constant() {
        let mut data = vec![Complex::zero(); 8];
        data[0] = Complex::new(1.0, 0.0);
        fft_inverse_1d(&mut data);
        for value in &data {
            assert!((value.re - 0.125).abs() < 1e-12);
            assert!(value.im.abs() < 1e-12);
        }
    }

    #[test]
    fn two_dimensional_roundtrip_preserves_values() {
        let (nx, ny) = (8, 6);
        let original: Vec<Complex> = (0..nx * ny)
            .map(|i| {
                Complex::new((i as f64 * 0.11).sin(), (i as f64 * 0.17).cos())
            })
            .collect();
        let mut data = original.clone();
        fft_forward_2d(&mut data, nx, ny).unwrap();
        fft_inverse_2d(&mut data, nx, ny).unwrap();
        for (a, b) in original.iter().zip(data.iter()) {
            assert!((a.re - b.re).abs() < 1e-9);
            assert!((a.im - b.im).abs() < 1e-9);
        }
    }

    #[test]
    fn two_dimensional_transforms_reject_bad_shapes() {
        let mut data = vec![Complex::zero(); 5];
        assert!(fft_forward_2d(&mut data, 4, 2).is_err());
        assert!(fft_inverse_2d(&mut data, 0, 2).is_err());
        assert!(fft_forward_2d(&mut data, 5, 1).is_ok());
    }
}
