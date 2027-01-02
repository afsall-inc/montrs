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

//! Sparse symmetric positive-definite systems and a deterministic
//! preconditioned conjugate gradient solver.
//!
//! The pressure solves in this crate assemble a sparse matrix whose rows are
//! visited in ascending index order and whose columns are sorted, so the
//! iteration sequence is fully determined by the input. The preconditioner is
//! Jacobi (diagonal), which needs no fill ordering and therefore cannot
//! introduce data-dependent ordering.

use crate::error::{FluidError, FluidResult};

/// Convergence report of a linear solve.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SolveStats {
    /// Iterations performed.
    pub iterations: u32,
    /// Infinity-norm residual at exit.
    pub residual: f64,
    /// Whether the tolerance was met.
    pub converged: bool,
}

/// Compressed-row symmetric matrix.
#[derive(Clone, Debug, PartialEq)]
pub struct SparseSymmetric {
    dim: usize,
    row_ptr: Vec<usize>,
    col_idx: Vec<usize>,
    values: Vec<f64>,
    diag: Vec<f64>,
}

impl SparseSymmetric {
    /// Matrix dimension.
    pub fn dim(&self) -> usize {
        self.dim
    }

    /// Number of stored off-diagonal entries.
    pub fn off_diagonal_count(&self) -> usize {
        self.col_idx.len()
    }

    /// Diagonal entries.
    pub fn diagonal(&self) -> &[f64] {
        &self.diag
    }

    /// Off-diagonal entries of `row`, as `(column, value)` pairs sorted by
    /// column. Returns `None` when `row` is out of range.
    pub fn row(&self, row: usize) -> Option<Vec<(usize, f64)>> {
        if row >= self.dim {
            return None;
        }
        let start = self.row_ptr[row];
        let end = self.row_ptr[row + 1];
        Some(
            self.col_idx[start..end]
                .iter()
                .copied()
                .zip(self.values[start..end].iter().copied())
                .collect(),
        )
    }

    /// Matrix-vector product `out = A * x`.
    pub fn mul_vec(&self, x: &[f64], out: &mut [f64]) -> FluidResult<()> {
        if x.len() != self.dim || out.len() != self.dim {
            return Err(FluidError::invalid(
                "x",
                "vector length does not match the matrix dimension",
            ));
        }
        for row in 0..self.dim {
            let mut acc = self.diag[row] * x[row];
            for idx in self.row_ptr[row]..self.row_ptr[row + 1] {
                acc += self.values[idx] * x[self.col_idx[idx]];
            }
            out[row] = acc;
        }
        Ok(())
    }

    /// Solve `A x = b` with Jacobi-preconditioned conjugate gradients.
    ///
    /// `x` is used as the initial guess and overwritten with the solution.
    /// Iteration stops when the infinity-norm residual drops below `tol`, or
    /// after `max_iterations`. A zero or negative diagonal entry is treated as
    /// a unit diagonal, so a degenerate system degrades to plain CG instead of
    /// producing a non-finite result.
    pub fn solve_pcg(
        &self,
        b: &[f64],
        x: &mut [f64],
        max_iterations: u32,
        tol: f64,
    ) -> SolveStats {
        let n = self.dim;
        if n == 0 || b.len() != n || x.len() != n {
            return SolveStats {
                iterations: 0,
                residual: 0.0,
                converged: false,
            };
        }
        let mut r = vec![0.0; n];
        let mut z = vec![0.0; n];
        let mut p = vec![0.0; n];
        let mut ap = vec![0.0; n];

        // r = b - A x
        let _ = self.mul_vec(x, &mut ap);
        for i in 0..n {
            r[i] = b[i] - ap[i];
        }
        let mut residual = inf_norm(&r);
        if residual.is_finite() && residual <= tol {
            return SolveStats {
                iterations: 0,
                residual,
                converged: true,
            };
        }

        let inv_diag: Vec<f64> = self
            .diag
            .iter()
            .map(|d| {
                if *d > 0.0 && d.is_finite() {
                    1.0 / d
                } else {
                    1.0
                }
            })
            .collect();

        for i in 0..n {
            z[i] = r[i] * inv_diag[i];
            p[i] = z[i];
        }
        let mut rz = dot(&r, &z);

        let mut iterations = 0;
        let mut converged = false;
        while iterations < max_iterations {
            let _ = self.mul_vec(&p, &mut ap);
            let pap = dot(&p, &ap);
            if !pap.is_finite() || pap <= 0.0 {
                break;
            }
            let alpha = rz / pap;
            for i in 0..n {
                x[i] += alpha * p[i];
                r[i] -= alpha * ap[i];
            }
            iterations += 1;
            residual = inf_norm(&r);
            if !residual.is_finite() {
                residual = f64::INFINITY;
                break;
            }
            if residual <= tol {
                converged = true;
                break;
            }
            for i in 0..n {
                z[i] = r[i] * inv_diag[i];
            }
            let rz_new = dot(&r, &z);
            if !rz_new.is_finite() || rz == 0.0 {
                break;
            }
            let beta = rz_new / rz;
            for i in 0..n {
                p[i] = z[i] + beta * p[i];
            }
            rz = rz_new;
        }

        SolveStats {
            iterations,
            residual,
            converged,
        }
    }
}

/// Row-oriented builder for [`SparseSymmetric`].
#[derive(Clone, Debug)]
pub struct SparseBuilder {
    dim: usize,
    rows: Vec<Vec<(usize, f64)>>,
    diag: Vec<f64>,
}

impl SparseBuilder {
    /// New builder for a `dim x dim` matrix.
    pub fn new(dim: usize) -> Self {
        Self {
            dim,
            rows: vec![Vec::new(); dim],
            diag: vec![0.0; dim],
        }
    }

    /// Matrix dimension.
    pub fn dim(&self) -> usize {
        self.dim
    }

    /// Add `value` to the diagonal of `row`.
    pub fn add_diagonal(&mut self, row: usize, value: f64) {
        if row < self.dim {
            self.diag[row] += value;
        }
    }

    /// Add `value` to the symmetric off-diagonal pair `(a, b)`.
    ///
    /// Entries with `a == b` are folded into the diagonal. Out-of-range
    /// indices are ignored, which keeps grid-boundary bookkeeping simple.
    pub fn add_symmetric(&mut self, a: usize, b: usize, value: f64) {
        if a >= self.dim || b >= self.dim || value == 0.0 {
            return;
        }
        if a == b {
            self.diag[a] += value;
            return;
        }
        self.rows[a].push((b, value));
        self.rows[b].push((a, value));
    }

    /// Finalize: sort columns, merge duplicates and store the result.
    pub fn build(self) -> SparseSymmetric {
        let mut row_ptr = Vec::with_capacity(self.dim + 1);
        let mut col_idx = Vec::new();
        let mut values = Vec::new();
        row_ptr.push(0);
        for mut row in self.rows {
            row.sort_by(|a, b| {
                a.0.cmp(&b.0).then(a.1.to_bits().cmp(&b.1.to_bits()))
            });
            let mut current: Option<(usize, f64)> = None;
            for (col, value) in row {
                match current {
                    Some((c, acc)) if c == col => {
                        current = Some((c, acc + value))
                    }
                    Some((c, acc)) => {
                        col_idx.push(c);
                        values.push(acc);
                        current = Some((col, value));
                    }
                    None => current = Some((col, value)),
                }
            }
            if let Some((c, acc)) = current {
                col_idx.push(c);
                values.push(acc);
            }
            row_ptr.push(col_idx.len());
        }
        SparseSymmetric {
            dim: self.dim,
            row_ptr,
            col_idx,
            values,
            diag: self.diag,
        }
    }
}

fn dot(a: &[f64], b: &[f64]) -> f64 {
    let mut acc = 0.0;
    for i in 0..a.len() {
        acc += a[i] * b[i];
    }
    acc
}

fn inf_norm(a: &[f64]) -> f64 {
    let mut acc = 0.0_f64;
    for v in a {
        let m = v.abs();
        if m > acc {
            acc = m;
        }
    }
    acc
}

#[cfg(test)]
mod tests {
    use super::*;

    fn poisson_1d(n: usize) -> SparseSymmetric {
        let mut b = SparseBuilder::new(n);
        for i in 0..n {
            b.add_diagonal(i, 2.0);
            if i + 1 < n {
                b.add_symmetric(i, i + 1, -1.0);
            }
        }
        b.build()
    }

    #[test]
    fn builder_merges_and_sorts() {
        let mut b = SparseBuilder::new(3);
        b.add_symmetric(0, 1, -1.0);
        b.add_symmetric(1, 0, -0.5);
        b.add_diagonal(1, 2.0);
        let m = b.build();
        let row = m.row(1).unwrap();
        assert_eq!(row.len(), 1);
        assert_eq!(row[0].0, 0);
        assert!((row[0].1 + 1.5).abs() < 1e-12);
        assert!(m.row(9).is_none());
    }

    #[test]
    fn mul_vec_matches_dense_result() {
        let m = poisson_1d(4);
        let mut out = vec![0.0; 4];
        m.mul_vec(&[1.0, 2.0, 3.0, 4.0], &mut out).unwrap();
        assert!((out[0] - 0.0).abs() < 1e-12);
        assert!((out[1] - 0.0).abs() < 1e-12);
        assert!((out[3] - 5.0).abs() < 1e-12);
        assert!(m.mul_vec(&[1.0], &mut out).is_err());
    }

    #[test]
    fn pcg_solves_a_1d_poisson_system() {
        let n = 16;
        let m = poisson_1d(n);
        let b: Vec<f64> =
            (0..n).map(|i| if i == n / 2 { 1.0 } else { 0.0 }).collect();
        let mut x = vec![0.0; n];
        let stats = m.solve_pcg(&b, &mut x, 200, 1e-10);
        assert!(stats.converged, "residual {}", stats.residual);
        let mut check = vec![0.0; n];
        m.mul_vec(&x, &mut check).unwrap();
        for i in 0..n {
            assert!((check[i] - b[i]).abs() < 1e-8);
        }
    }

    #[test]
    fn pcg_is_deterministic() {
        let m = poisson_1d(12);
        let b: Vec<f64> = (0..12).map(|i| (i as f64 * 0.37).sin()).collect();
        let mut x1 = vec![0.0; 12];
        let mut x2 = vec![0.0; 12];
        let s1 = m.solve_pcg(&b, &mut x1, 64, 1e-12);
        let s2 = m.solve_pcg(&b, &mut x2, 64, 1e-12);
        assert_eq!(s1, s2);
        assert_eq!(x1, x2);
    }

    #[test]
    fn pcg_handles_degenerate_input() {
        let m = poisson_1d(3);
        let stats = m.solve_pcg(&[], &mut [], 4, 1e-6);
        assert!(!stats.converged);
        assert_eq!(stats.iterations, 0);

        let mut b = SparseBuilder::new(2);
        b.add_diagonal(0, 0.0);
        b.add_diagonal(1, 0.0);
        let singular = b.build();
        let mut x = vec![0.0; 2];
        let stats = singular.solve_pcg(&[0.0, 0.0], &mut x, 4, 1e-9);
        assert!(stats.residual.is_finite());
    }
}
