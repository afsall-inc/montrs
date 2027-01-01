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

//! Dense `f64` linear algebra: matrices, LU with partial pivoting and
//! Householder QR.
//!
//! Every routine returns `Option`/`Result`-like values instead of panicking
//! on singular or ill-shaped input.

/// Row-major dense matrix of `f64`.
#[derive(Clone, Debug, PartialEq)]
pub struct Matrix {
    rows: usize,
    cols: usize,
    data: Vec<f64>,
}

impl Matrix {
    /// Allocate a zero matrix.
    pub fn zeros(rows: usize, cols: usize) -> Self {
        Self {
            rows,
            cols,
            data: vec![0.0; rows * cols],
        }
    }

    /// Build from row-major data. Returns `None` when the length does not
    /// match `rows * cols`.
    pub fn from_rows(rows: usize, cols: usize, data: Vec<f64>) -> Option<Self> {
        if data.len() != rows * cols {
            return None;
        }
        Some(Self { rows, cols, data })
    }

    /// Identity matrix.
    pub fn identity(n: usize) -> Self {
        let mut m = Self::zeros(n, n);
        for i in 0..n {
            m.data[i * n + i] = 1.0;
        }
        m
    }

    /// Number of rows.
    pub fn rows(&self) -> usize {
        self.rows
    }

    /// Number of columns.
    pub fn cols(&self) -> usize {
        self.cols
    }

    /// Element access; `None` when out of bounds.
    pub fn get(&self, r: usize, c: usize) -> Option<f64> {
        if r >= self.rows || c >= self.cols {
            return None;
        }
        Some(self.data[r * self.cols + c])
    }

    /// Element assignment; `None` when out of bounds.
    pub fn set(&mut self, r: usize, c: usize, value: f64) -> Option<()> {
        if r >= self.rows || c >= self.cols {
            return None;
        }
        self.data[r * self.cols + c] = value;
        Some(())
    }

    /// Row-major data slice.
    pub fn as_slice(&self) -> &[f64] {
        &self.data
    }

    /// Transpose.
    pub fn transpose(&self) -> Self {
        let mut out = Self::zeros(self.cols, self.rows);
        for r in 0..self.rows {
            for c in 0..self.cols {
                out.data[c * self.rows + r] = self.data[r * self.cols + c];
            }
        }
        out
    }

    /// Matrix product; `None` when the shapes do not match.
    pub fn mul(&self, rhs: &Self) -> Option<Self> {
        if self.cols != rhs.rows {
            return None;
        }
        let mut out = Self::zeros(self.rows, rhs.cols);
        for r in 0..self.rows {
            for k in 0..self.cols {
                let a = self.data[r * self.cols + k];
                if a == 0.0 {
                    continue;
                }
                for c in 0..rhs.cols {
                    out.data[r * rhs.cols + c] +=
                        a * rhs.data[k * rhs.cols + c];
                }
            }
        }
        Some(out)
    }

    /// Matrix-vector product; `None` when the shapes do not match.
    pub fn mul_vec(&self, v: &[f64]) -> Option<Vec<f64>> {
        if v.len() != self.cols {
            return None;
        }
        if self.cols == 0 {
            return Some(vec![0.0; self.rows]);
        }
        let mut out = Vec::with_capacity(self.rows);
        for row in self.data.chunks(self.cols) {
            let mut acc = 0.0;
            for (a, b) in row.iter().zip(v) {
                acc += a * b;
            }
            out.push(acc);
        }
        Some(out)
    }

    /// Frobenius norm.
    pub fn frobenius_norm(&self) -> f64 {
        self.data.iter().map(|v| v * v).sum::<f64>().sqrt()
    }

    /// `true` when every entry is finite.
    pub fn is_finite(&self) -> bool {
        self.data.iter().all(|v| v.is_finite())
    }
}

/// LU factorisation with partial pivoting (`P A = L U`).
#[derive(Clone, Debug)]
pub struct Lu {
    lu: Matrix,
    pivots: Vec<usize>,
    sign: f64,
}

impl Lu {
    /// Factorise a square matrix; `None` when the matrix is singular.
    pub fn factor(a: &Matrix) -> Option<Self> {
        if a.rows != a.cols || a.rows == 0 {
            return None;
        }
        let n = a.rows;
        let mut lu = a.clone();
        let mut pivots: Vec<usize> = (0..n).collect();
        let mut sign = 1.0;
        for k in 0..n {
            let mut pivot_row = k;
            let mut best = lu.data[k * n + k].abs();
            for r in (k + 1)..n {
                let v = lu.data[r * n + k].abs();
                if v > best {
                    best = v;
                    pivot_row = r;
                }
            }
            if best == 0.0 || !best.is_finite() {
                return None;
            }
            if pivot_row != k {
                for c in 0..n {
                    lu.data.swap(k * n + c, pivot_row * n + c);
                }
                pivots.swap(k, pivot_row);
                sign = -sign;
            }
            let pivot = lu.data[k * n + k];
            for r in (k + 1)..n {
                let factor = lu.data[r * n + k] / pivot;
                lu.data[r * n + k] = factor;
                for c in (k + 1)..n {
                    let v = lu.data[k * n + c];
                    lu.data[r * n + c] -= factor * v;
                }
            }
        }
        Some(Self { lu, pivots, sign })
    }

    /// Determinant from the factorisation.
    pub fn determinant(&self) -> f64 {
        let n = self.lu.rows;
        let mut det = self.sign;
        for i in 0..n {
            det *= self.lu.data[i * n + i];
        }
        det
    }

    /// Solve `A x = b`.
    pub fn solve(&self, b: &[f64]) -> Option<Vec<f64>> {
        let n = self.lu.rows;
        if b.len() != n {
            return None;
        }
        let mut x = vec![0.0; n];
        for i in 0..n {
            x[i] = b[self.pivots[i]];
        }
        for i in 1..n {
            let row = i * n;
            let sum: f64 = (0..i).map(|j| self.lu.data[row + j] * x[j]).sum();
            x[i] -= sum;
        }
        for i in (0..n).rev() {
            let row = i * n;
            let sum: f64 =
                ((i + 1)..n).map(|j| self.lu.data[row + j] * x[j]).sum();
            x[i] = (x[i] - sum) / self.lu.data[row + i];
        }
        if x.iter().all(|v| v.is_finite()) {
            Some(x)
        } else {
            None
        }
    }

    /// Matrix inverse.
    pub fn inverse(&self) -> Option<Matrix> {
        let n = self.lu.rows;
        let mut out = Matrix::zeros(n, n);
        for c in 0..n {
            let mut e = vec![0.0; n];
            e[c] = 1.0;
            let col = self.solve(&e)?;
            for (r, value) in col.iter().enumerate() {
                out.data[r * n + c] = *value;
            }
        }
        Some(out)
    }
}

/// Householder QR factorisation (`A = Q R`).
#[derive(Clone, Debug)]
pub struct Qr {
    m: usize,
    n: usize,
    r: Matrix,
    /// Householder vectors, one per column.
    reflectors: Vec<Vec<f64>>,
}

impl Qr {
    /// Factorise a tall-or-square matrix.
    pub fn factor(a: &Matrix) -> Option<Self> {
        if a.rows == 0 || a.cols == 0 || a.rows < a.cols {
            return None;
        }
        let (m, n) = (a.rows, a.cols);
        let mut work = a.clone();
        let mut reflectors = Vec::with_capacity(n);
        for k in 0..n {
            let mut norm_sq = 0.0;
            for r in k..m {
                let v = work.data[r * n + k];
                norm_sq += v * v;
            }
            let norm = norm_sq.sqrt();
            if norm == 0.0 || !norm.is_finite() {
                return None;
            }
            let alpha = if work.data[k * n + k] >= 0.0 {
                -norm
            } else {
                norm
            };
            let mut v = vec![0.0; m - k];
            for r in k..m {
                v[r - k] = work.data[r * n + k];
            }
            v[0] -= alpha;
            let v_norm_sq: f64 = v.iter().map(|x| x * x).sum();
            if v_norm_sq == 0.0 {
                reflectors.push(vec![0.0; m - k]);
                continue;
            }
            for c in k..n {
                let mut dot = 0.0;
                for r in k..m {
                    dot += v[r - k] * work.data[r * n + c];
                }
                let scale = 2.0 * dot / v_norm_sq;
                for r in k..m {
                    work.data[r * n + c] -= scale * v[r - k];
                }
            }
            reflectors.push(v);
        }
        Some(Self {
            m,
            n,
            r: work,
            reflectors,
        })
    }

    /// Upper-triangular factor `R` (same shape as the input).
    pub fn r(&self) -> Matrix {
        let (m, n) = (self.m, self.n);
        let mut out = Matrix::zeros(m, n);
        for r in 0..m {
            for c in r..n {
                out.data[r * n + c] = self.r.data[r * n + c];
            }
        }
        out
    }

    /// Apply `Q^T` to a vector.
    pub fn apply_qt(&self, b: &[f64]) -> Option<Vec<f64>> {
        if b.len() != self.m {
            return None;
        }
        let mut x = b.to_vec();
        for (k, v) in self.reflectors.iter().enumerate() {
            let v_norm_sq: f64 = v.iter().map(|val| val * val).sum();
            if v_norm_sq == 0.0 {
                continue;
            }
            let mut dot = 0.0;
            for (i, val) in v.iter().enumerate() {
                dot += val * x[k + i];
            }
            let scale = 2.0 * dot / v_norm_sq;
            for (i, val) in v.iter().enumerate() {
                x[k + i] -= scale * val;
            }
        }
        Some(x)
    }

    /// Apply `Q` to a vector of length `m`.
    pub fn apply_q(&self, b: &[f64]) -> Option<Vec<f64>> {
        if b.len() != self.m {
            return None;
        }
        let mut x = b.to_vec();
        for (k, v) in self.reflectors.iter().enumerate().rev() {
            let v_norm_sq: f64 = v.iter().map(|val| val * val).sum();
            if v_norm_sq == 0.0 {
                continue;
            }
            let mut dot = 0.0;
            for (i, val) in v.iter().enumerate() {
                dot += val * x[k + i];
            }
            let scale = 2.0 * dot / v_norm_sq;
            for (i, val) in v.iter().enumerate() {
                x[k + i] -= scale * val;
            }
        }
        Some(x)
    }

    /// Least-squares solve of `A x ~= b`.
    pub fn solve_least_squares(&self, b: &[f64]) -> Option<Vec<f64>> {
        let n = self.n;
        let qtb = self.apply_qt(b)?;
        let mut x = vec![0.0; n];
        for i in (0..n).rev() {
            let row = i * n;
            let sum: f64 =
                ((i + 1)..n).map(|j| self.r.data[row + j] * x[j]).sum();
            let diag = self.r.data[row + i];
            if diag == 0.0 || !diag.is_finite() {
                return None;
            }
            x[i] = (qtb[i] - sum) / diag;
        }
        if x.iter().all(|v| v.is_finite()) {
            Some(x)
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Matrix {
        Matrix::from_rows(
            3,
            3,
            vec![4.0, 12.0, -16.0, 12.0, 37.0, -43.0, -16.0, -43.0, 98.0],
        )
        .unwrap()
    }

    #[test]
    fn shape_validation() {
        assert!(Matrix::from_rows(2, 2, vec![1.0]).is_none());
        let m = Matrix::identity(2);
        assert_eq!(m.get(0, 0), Some(1.0));
        assert_eq!(m.get(5, 0), None);
        assert!(Matrix::identity(2).mul(&Matrix::zeros(3, 3)).is_none());
    }

    #[test]
    fn transpose_and_product() {
        let a = Matrix::from_rows(2, 3, vec![1.0, 2.0, 3.0, 4.0, 5.0, 6.0])
            .unwrap();
        let t = a.transpose();
        assert_eq!(t.get(2, 1), Some(6.0));
        let p = a.mul(&t).unwrap();
        assert_eq!(p.get(0, 0), Some(14.0));
        assert_eq!(p.get(1, 1), Some(77.0));
    }

    #[test]
    fn lu_solves_and_inverts() {
        let a = sample();
        let lu = Lu::factor(&a).expect("factorisable");
        let b = vec![1.0, 2.0, 3.0];
        let x = lu.solve(&b).expect("solvable");
        let ax = a.mul_vec(&x).unwrap();
        for i in 0..3 {
            assert!((ax[i] - b[i]).abs() < 1e-9);
        }
        let inv = lu.inverse().unwrap();
        let prod = a.mul(&inv).unwrap();
        for r in 0..3 {
            for c in 0..3 {
                let expected = if r == c { 1.0 } else { 0.0 };
                assert!((prod.get(r, c).unwrap() - expected).abs() < 1e-9);
            }
        }
    }

    #[test]
    fn lu_rejects_singular() {
        let a = Matrix::from_rows(2, 2, vec![1.0, 2.0, 2.0, 4.0]).unwrap();
        assert!(Lu::factor(&a).is_none());
        assert!(Lu::factor(&Matrix::zeros(0, 0)).is_none());
    }

    #[test]
    fn qr_least_squares_matches_normal_equations() {
        let a = Matrix::from_rows(
            4,
            2,
            vec![1.0, 1.0, 1.0, 2.0, 1.0, 3.0, 1.0, 4.0],
        )
        .unwrap();
        let b = vec![2.0, 3.0, 5.0, 7.0];
        let qr = Qr::factor(&a).expect("factorisable");
        let x = qr.solve_least_squares(&b).expect("solvable");
        // Residual must be orthogonal to the column space.
        let residual: Vec<f64> = {
            let ax = a.mul_vec(&x).unwrap();
            (0..4).map(|i| b[i] - ax[i]).collect()
        };
        let at = a.transpose();
        let proj = at.mul_vec(&residual).unwrap();
        for v in proj {
            assert!(v.abs() < 1e-9, "residual not orthogonal: {v}");
        }
    }

    #[test]
    fn qr_rejects_wide_matrices() {
        let a = Matrix::from_rows(2, 3, vec![1.0, 0.0, 0.0, 0.0, 1.0, 0.0])
            .unwrap();
        assert!(Qr::factor(&a).is_none());
    }

    #[test]
    fn qr_q_and_qt_are_inverse() {
        let a = Matrix::from_rows(
            4,
            2,
            vec![1.0, 1.0, 1.0, 2.0, 1.0, 3.0, 1.0, 4.0],
        )
        .unwrap();
        let qr = Qr::factor(&a).expect("factorisable");
        let b = vec![0.5, -1.0, 2.0, 3.0];
        let round = qr.apply_q(&qr.apply_qt(&b).unwrap()).unwrap();
        for i in 0..4 {
            assert!((round[i] - b[i]).abs() < 1e-9);
        }
        // Q R reconstructs A.
        let r = qr.r();
        let mut q = Matrix::zeros(4, 4);
        for c in 0..4 {
            let mut e = vec![0.0; 4];
            e[c] = 1.0;
            let col = qr.apply_q(&e).unwrap();
            for (row, value) in col.iter().enumerate() {
                q.set(row, c, *value);
            }
        }
        let recon = q.mul(&r).unwrap();
        for row in 0..4 {
            for c in 0..2 {
                assert!(
                    (recon.get(row, c).unwrap() - a.get(row, c).unwrap()).abs()
                        < 1e-9,
                    "({row},{c})"
                );
            }
        }
    }
}
