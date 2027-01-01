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

//! Spectral decompositions: one-sided Jacobi SVD and symmetric Jacobi
//! eigen-decomposition.
//!
//! Both are iterative, deterministic and allocation-light, which suits the
//! small dense systems the simulation and fit solvers need.

use crate::linalg::Matrix;

/// Singular value decomposition `A = U diag(s) V^T` (thin, `m >= n`).
#[derive(Clone, Debug)]
pub struct Svd {
    /// Left singular vectors (columns).
    pub u: Matrix,
    /// Singular values, sorted descending.
    pub s: Vec<f64>,
    /// Right singular vectors (columns).
    pub v: Matrix,
}

impl Svd {
    /// Factorise a tall-or-square matrix; `None` when the input is empty,
    /// wide, or contains non-finite values.
    pub fn factor(a: &Matrix, max_sweeps: usize) -> Option<Self> {
        let (m, n) = (a.rows(), a.cols());
        if m == 0 || n == 0 || m < n || !a.is_finite() {
            return None;
        }
        let mut w = a.clone();
        let mut v = Matrix::identity(n);
        let eps = 1e-14;
        for _sweep in 0..max_sweeps.max(1) {
            let mut rotated = false;
            for p in 0..n {
                for q in (p + 1)..n {
                    let mut alpha = 0.0;
                    let mut beta = 0.0;
                    let mut gamma = 0.0;
                    for r in 0..m {
                        let wp = w.get(r, p).unwrap_or(0.0);
                        let wq = w.get(r, q).unwrap_or(0.0);
                        alpha += wp * wp;
                        beta += wq * wq;
                        gamma += wp * wq;
                    }
                    if gamma.abs() <= eps * (alpha * beta).sqrt()
                        || gamma == 0.0
                    {
                        continue;
                    }
                    let zeta = (beta - alpha) / (2.0 * gamma);
                    let t = zeta.signum()
                        / (zeta.abs() + (1.0 + zeta * zeta).sqrt());
                    let c = 1.0 / (1.0 + t * t).sqrt();
                    let s = c * t;
                    for r in 0..m {
                        let wp = w.get(r, p).unwrap_or(0.0);
                        let wq = w.get(r, q).unwrap_or(0.0);
                        w.set(r, p, c * wp - s * wq);
                        w.set(r, q, s * wp + c * wq);
                    }
                    for r in 0..n {
                        let vp = v.get(r, p).unwrap_or(0.0);
                        let vq = v.get(r, q).unwrap_or(0.0);
                        v.set(r, p, c * vp - s * vq);
                        v.set(r, q, s * vp + c * vq);
                    }
                    rotated = true;
                }
            }
            if !rotated {
                break;
            }
        }
        let mut order: Vec<usize> = (0..n).collect();
        let norms: Vec<f64> = (0..n)
            .map(|c| {
                (0..m)
                    .map(|r| w.get(r, c).unwrap_or(0.0).powi(2))
                    .sum::<f64>()
                    .sqrt()
            })
            .collect();
        order.sort_by(|&x, &y| {
            norms[y]
                .partial_cmp(&norms[x])
                .unwrap_or(core::cmp::Ordering::Equal)
        });
        let mut u = Matrix::zeros(m, n);
        let mut vout = Matrix::zeros(n, n);
        let mut s = Vec::with_capacity(n);
        for (out_col, &src) in order.iter().enumerate() {
            let norm = norms[src];
            s.push(norm);
            for r in 0..m {
                let value = if norm > 0.0 {
                    w.get(r, src).unwrap_or(0.0) / norm
                } else {
                    0.0
                };
                u.set(r, out_col, value);
            }
            for r in 0..n {
                vout.set(r, out_col, v.get(r, src).unwrap_or(0.0));
            }
        }
        Some(Self { u, s, v: vout })
    }

    /// Moore-Penrose pseudo-inverse (`n x m`).
    pub fn pseudo_inverse(&self, tolerance: f64) -> Matrix {
        let (m, n) = (self.u.rows(), self.v.rows());
        let mut out = Matrix::zeros(n, m);
        for k in 0..self.s.len() {
            if self.s[k] <= tolerance {
                continue;
            }
            let inv = 1.0 / self.s[k];
            for r in 0..n {
                let vr = self.v.get(r, k).unwrap_or(0.0);
                if vr == 0.0 {
                    continue;
                }
                for c in 0..m {
                    let uc = self.u.get(c, k).unwrap_or(0.0);
                    let cur = out.get(r, c).unwrap_or(0.0);
                    out.set(r, c, cur + vr * inv * uc);
                }
            }
        }
        out
    }

    /// Numerical rank at the given singular-value threshold.
    pub fn rank(&self, tolerance: f64) -> usize {
        self.s.iter().filter(|&&v| v > tolerance).count()
    }
}

/// Symmetric eigen-decomposition `A = V diag(values) V^T`.
#[derive(Clone, Debug)]
pub struct Eigen {
    /// Eigenvalues, sorted descending.
    pub values: Vec<f64>,
    /// Eigenvectors as columns.
    pub vectors: Matrix,
}

impl Eigen {
    /// Factorise a symmetric matrix; `None` when the input is not square,
    /// empty or non-finite.
    pub fn factor_symmetric(a: &Matrix, max_sweeps: usize) -> Option<Self> {
        let n = a.rows();
        if n == 0 || a.cols() != n || !a.is_finite() {
            return None;
        }
        let mut m = a.clone();
        let mut v = Matrix::identity(n);
        for _sweep in 0..max_sweeps.max(1) {
            let mut off = 0.0;
            for p in 0..n {
                for q in (p + 1)..n {
                    off += m.get(p, q).unwrap_or(0.0).powi(2);
                }
            }
            if off.sqrt() < 1e-14 {
                break;
            }
            for p in 0..n {
                for q in (p + 1)..n {
                    let apq = m.get(p, q).unwrap_or(0.0);
                    if apq.abs() < 1e-300 {
                        continue;
                    }
                    let app = m.get(p, p).unwrap_or(0.0);
                    let aqq = m.get(q, q).unwrap_or(0.0);
                    let theta = (aqq - app) / (2.0 * apq);
                    let t = theta.signum()
                        / (theta.abs() + (1.0 + theta * theta).sqrt());
                    let c = 1.0 / (1.0 + t * t).sqrt();
                    let s = t * c;
                    for k in 0..n {
                        let mkp = m.get(k, p).unwrap_or(0.0);
                        let mkq = m.get(k, q).unwrap_or(0.0);
                        m.set(k, p, c * mkp - s * mkq);
                        m.set(k, q, s * mkp + c * mkq);
                    }
                    for k in 0..n {
                        let mpk = m.get(p, k).unwrap_or(0.0);
                        let mqk = m.get(q, k).unwrap_or(0.0);
                        m.set(p, k, c * mpk - s * mqk);
                        m.set(q, k, s * mpk + c * mqk);
                    }
                    for k in 0..n {
                        let vkp = v.get(k, p).unwrap_or(0.0);
                        let vkq = v.get(k, q).unwrap_or(0.0);
                        v.set(k, p, c * vkp - s * vkq);
                        v.set(k, q, s * vkp + c * vkq);
                    }
                }
            }
        }
        let mut order: Vec<usize> = (0..n).collect();
        let diag: Vec<f64> =
            (0..n).map(|i| m.get(i, i).unwrap_or(0.0)).collect();
        order.sort_by(|&x, &y| {
            diag[y]
                .partial_cmp(&diag[x])
                .unwrap_or(core::cmp::Ordering::Equal)
        });
        let mut values = Vec::with_capacity(n);
        let mut vectors = Matrix::zeros(n, n);
        for (out_col, &src) in order.iter().enumerate() {
            values.push(diag[src]);
            for r in 0..n {
                vectors.set(r, out_col, v.get(r, src).unwrap_or(0.0));
            }
        }
        Some(Self { values, vectors })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn svd_reconstructs_input() {
        let a = Matrix::from_rows(
            4,
            3,
            vec![
                1.0, 2.0, 3.0, //
                4.0, 5.0, 6.0, //
                7.0, 8.0, 10.0, //
                -1.0, 0.5, 2.0,
            ],
        )
        .unwrap();
        let svd = Svd::factor(&a, 64).expect("factorisable");
        assert!(svd.s[0] >= svd.s[1] && svd.s[1] >= svd.s[2]);
        let mut recon = Matrix::zeros(4, 3);
        for k in 0..3 {
            for r in 0..4 {
                for c in 0..3 {
                    let cur = recon.get(r, c).unwrap_or(0.0);
                    let add = svd.u.get(r, k).unwrap_or(0.0)
                        * svd.s[k]
                        * svd.v.get(c, k).unwrap_or(0.0);
                    recon.set(r, c, cur + add);
                }
            }
        }
        for r in 0..4 {
            for c in 0..3 {
                let expected = a.get(r, c).unwrap();
                let got = recon.get(r, c).unwrap();
                assert!(
                    (expected - got).abs() < 1e-9,
                    "({r},{c}) {expected} vs {got}"
                );
            }
        }
    }

    #[test]
    fn svd_pseudo_inverse_solves_overdetermined_system() {
        let a = Matrix::from_rows(
            4,
            2,
            vec![1.0, 1.0, 1.0, 2.0, 1.0, 3.0, 1.0, 4.0],
        )
        .unwrap();
        let b = vec![2.0, 3.0, 5.0, 7.0];
        let svd = Svd::factor(&a, 64).expect("factorisable");
        let pinv = svd.pseudo_inverse(1e-12);
        let x = pinv.mul_vec(&b).expect("shape ok");
        let ax = a.mul_vec(&x).unwrap();
        let at = a.transpose();
        let residual: Vec<f64> = (0..4).map(|i| b[i] - ax[i]).collect();
        let proj = at.mul_vec(&residual).unwrap();
        for v in proj {
            assert!(v.abs() < 1e-9);
        }
        assert_eq!(svd.rank(1e-12), 2);
    }

    #[test]
    fn svd_rejects_wide_and_empty() {
        let wide = Matrix::from_rows(2, 3, vec![1.0, 0.0, 0.0, 0.0, 1.0, 0.0])
            .unwrap();
        assert!(Svd::factor(&wide, 8).is_none());
        assert!(Svd::factor(&Matrix::zeros(0, 0), 8).is_none());
    }

    #[test]
    fn eigen_decomposition_is_orthogonal_and_ordered() {
        let a = Matrix::from_rows(
            3,
            3,
            vec![2.0, -1.0, 0.5, -1.0, 3.0, 0.25, 0.5, 0.25, 1.0],
        )
        .unwrap();
        let eig = Eigen::factor_symmetric(&a, 64).expect("factorisable");
        assert!(
            eig.values[0] >= eig.values[1] && eig.values[1] >= eig.values[2]
        );
        for k in 0..3 {
            // A v = lambda v
            let v: Vec<f64> =
                (0..3).map(|r| eig.vectors.get(r, k).unwrap()).collect();
            let av = a.mul_vec(&v).unwrap();
            for r in 0..3 {
                assert!((av[r] - eig.values[k] * v[r]).abs() < 1e-9);
            }
        }
        // V^T V = I
        let vtv = eig.vectors.transpose().mul(&eig.vectors).unwrap();
        for r in 0..3 {
            for c in 0..3 {
                let expected = if r == c { 1.0 } else { 0.0 };
                assert!((vtv.get(r, c).unwrap() - expected).abs() < 1e-9);
            }
        }
    }

    #[test]
    fn eigen_rejects_non_square() {
        let a = Matrix::from_rows(2, 3, vec![1.0, 0.0, 0.0, 0.0, 1.0, 0.0])
            .unwrap();
        assert!(Eigen::factor_symmetric(&a, 8).is_none());
    }
}
