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

//! Deterministic simulation core: the fixed-step contract, per-step
//! convergence receipts, versioned + checksummed checkpoints and bit-exact
//! state hashing shared by every solver in this crate.
//!
//! The shape mirrors `montrs-physics`'s core so the two stacks can be driven
//! by the same tooling. The one deliberate difference is that
//! [`Solver::step`] returns a [`crate::error::FluidResult`]: a solver refuses
//! an undefined step instead of panicking.

use crate::error::FluidResult;
use core::fmt;
use serde::{Deserialize, Serialize};

/// Version stamped into every checkpoint payload.
pub const CHECKPOINT_VERSION: u32 = 1;

/// Fixed-step configuration. `dt` is the outer step; solvers may subdivide it
/// internally by `substeps`.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct StepConfig {
    /// Outer timestep in seconds. Must be finite and positive.
    pub dt: f64,
    /// Number of equal substeps the outer step is split into.
    pub substeps: u32,
    /// Maximum solver iterations per substep.
    pub solver_iterations: u32,
    /// Seed for any stochastic part of the solver.
    pub seed: u64,
}

impl Default for StepConfig {
    fn default() -> Self {
        Self {
            dt: 1.0 / 60.0,
            substeps: 1,
            solver_iterations: 16,
            seed: 0,
        }
    }
}

impl StepConfig {
    /// Validate the configuration.
    pub fn validate(&self) -> Result<(), ConfigError> {
        if !self.dt.is_finite() || self.dt <= 0.0 {
            return Err(ConfigError::InvalidDt);
        }
        if self.substeps == 0 {
            return Err(ConfigError::ZeroSubsteps);
        }
        if self.solver_iterations == 0 {
            return Err(ConfigError::ZeroIterations);
        }
        Ok(())
    }

    /// Duration of one substep.
    pub fn substep_dt(&self) -> f64 {
        self.dt / self.substeps.max(1) as f64
    }

    /// Validate and return the substep duration in one call.
    pub fn checked_substep_dt(&self) -> FluidResult<f64> {
        self.validate()?;
        Ok(self.substep_dt())
    }
}

/// Configuration problems that make a step undefined.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ConfigError {
    /// `dt` was zero, negative or non-finite.
    #[error("dt must be finite and positive")]
    InvalidDt,
    /// `substeps` was zero.
    #[error("substeps must be at least 1")]
    ZeroSubsteps,
    /// `solver_iterations` was zero.
    #[error("solver_iterations must be at least 1")]
    ZeroIterations,
}

/// Per-step convergence receipt.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Receipt {
    /// Monotonic step index.
    pub step: u64,
    /// Outer timestep actually used, as raw bits.
    pub dt_bits: u64,
    /// Largest constraint residual after the solve.
    pub max_residual: f64,
    /// Iterations the solver actually performed.
    pub iterations: u32,
    /// Whether the solver met its tolerance.
    pub converged: bool,
    /// Hash of the solver state after the step.
    pub state_hash: u64,
}

impl Receipt {
    /// Build a receipt for `step`.
    pub fn new(
        step: u64,
        dt: f64,
        max_residual: f64,
        iterations: u32,
        converged: bool,
        state_hash: u64,
    ) -> Self {
        Self {
            step,
            dt_bits: dt.to_bits(),
            max_residual,
            iterations,
            converged,
            state_hash,
        }
    }

    /// The timestep the receipt was produced with.
    pub fn dt(&self) -> f64 {
        f64::from_bits(self.dt_bits)
    }
}

/// Checkpoint decoding failures.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum CheckpointError {
    /// The payload is shorter than its header (or than a field it declares).
    #[error("checkpoint payload is truncated")]
    Truncated,
    /// The payload was written by an incompatible version.
    #[error("checkpoint version {found} is not {expected}")]
    Version {
        /// Version found in the payload.
        found: u32,
        /// Version this build writes.
        expected: u32,
    },
    /// The trailing checksum does not match the payload.
    #[error("checkpoint checksum {found:#018x} is not {expected:#018x}")]
    Checksum {
        /// Checksum stored in the payload.
        found: u64,
        /// Checksum recomputed over the payload.
        expected: u64,
    },
    /// The payload is structurally invalid for this solver.
    #[error("checkpoint is malformed: {0}")]
    Malformed(&'static str),
}

/// FNV-1a 64-bit hash, used for state hashing and checkpoint checksums.
pub fn fnv1a64(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for b in bytes {
        hash ^= u64::from(*b);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

/// Hash a slice of `f64` values bit-exactly.
pub fn hash_f64s(values: &[f64]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for v in values {
        for b in v.to_bits().to_le_bytes() {
            hash ^= u64::from(b);
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
    hash
}

/// Hash a slice of `u64` values bit-exactly.
pub fn hash_u64s(values: &[u64]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for v in values {
        for b in v.to_le_bytes() {
            hash ^= u64::from(b);
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
    hash
}

/// Fold a hash into another, for combining per-field state hashes.
pub fn hash_combine(seed: u64, next: u64) -> u64 {
    hash_u64s(&[seed ^ next.rotate_left(17), seed.wrapping_add(next)])
}

/// Little-endian checkpoint writer.
#[derive(Clone, Debug, Default)]
pub struct CheckpointWriter {
    bytes: Vec<u8>,
}

impl CheckpointWriter {
    /// New empty writer.
    pub fn new() -> Self {
        Self { bytes: Vec::new() }
    }

    /// Append a `u8`.
    pub fn u8(&mut self, value: u8) -> &mut Self {
        self.bytes.push(value);
        self
    }

    /// Append a `bool` as one byte.
    pub fn bool(&mut self, value: bool) -> &mut Self {
        self.u8(u8::from(value))
    }

    /// Append a `u32`.
    pub fn u32(&mut self, value: u32) -> &mut Self {
        self.bytes.extend_from_slice(&value.to_le_bytes());
        self
    }

    /// Append a `u64`.
    pub fn u64(&mut self, value: u64) -> &mut Self {
        self.bytes.extend_from_slice(&value.to_le_bytes());
        self
    }

    /// Append a `usize` as a `u64`.
    pub fn usize(&mut self, value: usize) -> &mut Self {
        self.u64(value as u64)
    }

    /// Append an `f64` bit-exactly.
    pub fn f64(&mut self, value: f64) -> &mut Self {
        self.bytes.extend_from_slice(&value.to_bits().to_le_bytes());
        self
    }

    /// Append a length-prefixed run of `f64` values.
    pub fn f64_slice(&mut self, values: &[f64]) -> &mut Self {
        self.usize(values.len());
        for v in values {
            self.f64(*v);
        }
        self
    }

    /// Append raw bytes.
    pub fn bytes(&mut self, value: &[u8]) -> &mut Self {
        self.bytes.extend_from_slice(value);
        self
    }

    /// Finish: prepend the version header and append the checksum.
    pub fn finish(self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.bytes.len() + 20);
        out.extend_from_slice(&CHECKPOINT_VERSION.to_le_bytes());
        out.extend_from_slice(&(self.bytes.len() as u64).to_le_bytes());
        out.extend_from_slice(&self.bytes);
        let checksum = fnv1a64(&out);
        out.extend_from_slice(&checksum.to_le_bytes());
        out
    }
}

/// Little-endian checkpoint reader.
#[derive(Clone, Debug)]
pub struct CheckpointReader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> CheckpointReader<'a> {
    /// Parse and validate the header and checksum.
    pub fn open(data: &'a [u8]) -> Result<Self, CheckpointError> {
        if data.len() < 20 {
            return Err(CheckpointError::Truncated);
        }
        let version = u32::from_le_bytes([data[0], data[1], data[2], data[3]]);
        if version != CHECKPOINT_VERSION {
            return Err(CheckpointError::Version {
                found: version,
                expected: CHECKPOINT_VERSION,
            });
        }
        let len = u64::from_le_bytes(
            data[4..12]
                .try_into()
                .map_err(|_| CheckpointError::Truncated)?,
        );
        if data.len() as u64 != 12 + len + 8 {
            return Err(CheckpointError::Truncated);
        }
        let body_end = 12 + len as usize;
        let expected = fnv1a64(&data[..body_end]);
        let found = u64::from_le_bytes(
            data[body_end..]
                .try_into()
                .map_err(|_| CheckpointError::Truncated)?,
        );
        if found != expected {
            return Err(CheckpointError::Checksum { found, expected });
        }
        Ok(Self {
            data: &data[12..body_end],
            pos: 0,
        })
    }

    /// Remaining bytes.
    pub fn remaining(&self) -> usize {
        self.data.len() - self.pos
    }

    /// `true` when every byte has been consumed.
    pub fn is_empty(&self) -> bool {
        self.remaining() == 0
    }

    /// Read `n` raw bytes.
    pub fn take(&mut self, n: usize) -> Result<&'a [u8], CheckpointError> {
        if self.remaining() < n {
            return Err(CheckpointError::Truncated);
        }
        let out = &self.data[self.pos..self.pos + n];
        self.pos += n;
        Ok(out)
    }

    /// Read a `u8`.
    pub fn u8(&mut self) -> Result<u8, CheckpointError> {
        Ok(self.take(1)?[0])
    }

    /// Read a `bool`, rejecting bytes other than 0 and 1.
    pub fn bool(&mut self) -> Result<bool, CheckpointError> {
        match self.u8()? {
            0 => Ok(false),
            1 => Ok(true),
            _ => Err(CheckpointError::Malformed("boolean byte is not 0 or 1")),
        }
    }

    /// Read a `u32`.
    pub fn u32(&mut self) -> Result<u32, CheckpointError> {
        Ok(u32::from_le_bytes(
            self.take(4)?
                .try_into()
                .map_err(|_| CheckpointError::Truncated)?,
        ))
    }

    /// Read a `u64`.
    pub fn u64(&mut self) -> Result<u64, CheckpointError> {
        Ok(u64::from_le_bytes(
            self.take(8)?
                .try_into()
                .map_err(|_| CheckpointError::Truncated)?,
        ))
    }

    /// Read a `usize` previously written with [`CheckpointWriter::usize`].
    pub fn usize(&mut self) -> Result<usize, CheckpointError> {
        let value = self.u64()?;
        usize::try_from(value).map_err(|_| {
            CheckpointError::Malformed("length does not fit usize")
        })
    }

    /// Read an `f64`.
    pub fn f64(&mut self) -> Result<f64, CheckpointError> {
        Ok(f64::from_bits(self.u64()?))
    }

    /// Read a length-prefixed run of `f64` values.
    pub fn f64_vec(&mut self) -> Result<Vec<f64>, CheckpointError> {
        let len = self.usize()?;
        if len > self.remaining() / 8 {
            return Err(CheckpointError::Truncated);
        }
        let mut out = Vec::with_capacity(len);
        for _ in 0..len {
            out.push(self.f64()?);
        }
        Ok(out)
    }

    /// Fail unless the payload has been fully consumed.
    pub fn finish(&self) -> Result<(), CheckpointError> {
        if self.is_empty() {
            Ok(())
        } else {
            Err(CheckpointError::Malformed("trailing bytes after payload"))
        }
    }
}

/// The contract every solver in this crate implements.
///
/// Solvers are pure CPU, single threaded and free of wall-clock or unseeded
/// randomness, so the same inputs always produce bit-identical state.
pub trait Solver {
    /// Advance one outer step and return its receipt.
    fn step(&mut self, config: &StepConfig) -> FluidResult<Receipt>;

    /// Serialize the complete solver state.
    fn checkpoint(&self) -> Vec<u8>;

    /// Restore state previously produced by [`Solver::checkpoint`].
    fn restore(&mut self, bytes: &[u8]) -> Result<(), CheckpointError>;

    /// Hash of the current state, used in receipts and determinism tests.
    fn state_hash(&self) -> u64;
}

impl fmt::Display for Receipt {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "step {} dt {:e} residual {:e} iterations {} converged {} hash \
             {:#018x}",
            self.step,
            self.dt(),
            self.max_residual,
            self.iterations,
            self.converged,
            self.state_hash
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_validation() {
        let mut cfg = StepConfig::default();
        assert!(cfg.validate().is_ok());
        cfg.dt = 0.0;
        assert_eq!(cfg.validate(), Err(ConfigError::InvalidDt));
        cfg.dt = f64::NAN;
        assert_eq!(cfg.validate(), Err(ConfigError::InvalidDt));
        cfg = StepConfig::default();
        cfg.substeps = 0;
        assert_eq!(cfg.validate(), Err(ConfigError::ZeroSubsteps));
        cfg = StepConfig::default();
        cfg.solver_iterations = 0;
        assert_eq!(cfg.validate(), Err(ConfigError::ZeroIterations));
        assert!(cfg.checked_substep_dt().is_err());
    }

    #[test]
    fn substep_dt_divides_evenly() {
        let cfg = StepConfig {
            dt: 1.0,
            substeps: 4,
            ..StepConfig::default()
        };
        assert_eq!(cfg.substep_dt(), 0.25);
        let zero = StepConfig {
            dt: 1.0,
            substeps: 0,
            ..StepConfig::default()
        };
        assert_eq!(zero.substep_dt(), 1.0);
    }

    #[test]
    fn checkpoint_roundtrip() {
        let mut writer = CheckpointWriter::new();
        writer
            .u32(7)
            .u64(1 << 40)
            .f64(-2.5)
            .bytes(b"payload")
            .bool(true);
        writer.f64_slice(&[1.0, 2.0, 3.5]);
        let payload = writer.finish();

        let mut reader = CheckpointReader::open(&payload).expect("valid");
        assert_eq!(reader.u32().unwrap(), 7);
        assert_eq!(reader.u64().unwrap(), 1 << 40);
        assert_eq!(reader.f64().unwrap(), -2.5);
        assert_eq!(reader.take(7).unwrap(), b"payload");
        assert!(reader.bool().unwrap());
        assert_eq!(reader.f64_vec().unwrap(), vec![1.0, 2.0, 3.5]);
        assert!(reader.is_empty());
        assert!(reader.finish().is_ok());
    }

    #[test]
    fn checkpoint_rejects_bad_input() {
        let mut writer = CheckpointWriter::new();
        writer.u32(1);
        let payload = writer.finish();

        assert_eq!(
            CheckpointReader::open(&payload[..10]).unwrap_err(),
            CheckpointError::Truncated
        );

        let mut wrong_version = payload.clone();
        wrong_version[0] = 9;
        assert_eq!(
            CheckpointReader::open(&wrong_version).unwrap_err(),
            CheckpointError::Version {
                found: 9,
                expected: CHECKPOINT_VERSION
            }
        );

        let mut corrupted = payload.clone();
        let last = corrupted.len() - 9;
        corrupted[last] ^= 0xFF;
        assert!(matches!(
            CheckpointReader::open(&corrupted).unwrap_err(),
            CheckpointError::Checksum { .. }
        ));
    }

    #[test]
    fn trailing_bytes_are_rejected() {
        let mut writer = CheckpointWriter::new();
        writer.u32(1).u32(2);
        let payload = writer.finish();
        let mut reader = CheckpointReader::open(&payload).unwrap();
        assert_eq!(reader.u32().unwrap(), 1);
        assert_eq!(
            reader.finish().unwrap_err(),
            CheckpointError::Malformed("trailing bytes after payload")
        );
    }

    #[test]
    fn bool_rejects_non_binary() {
        let mut writer = CheckpointWriter::new();
        writer.u8(7);
        let payload = writer.finish();
        let mut reader = CheckpointReader::open(&payload).unwrap();
        assert!(matches!(
            reader.bool().unwrap_err(),
            CheckpointError::Malformed(_)
        ));
    }

    #[test]
    fn hashes_are_stable_and_sensitive() {
        assert_eq!(fnv1a64(b""), 0xcbf2_9ce4_8422_2325);
        assert_ne!(fnv1a64(b"a"), fnv1a64(b"b"));
        assert_eq!(hash_f64s(&[1.0, 2.0]), hash_f64s(&[1.0, 2.0]));
        assert_ne!(hash_f64s(&[1.0, 2.0]), hash_f64s(&[2.0, 1.0]));
        assert_ne!(hash_f64s(&[0.0]), hash_f64s(&[-0.0]));
        assert_eq!(hash_u64s(&[3, 4]), hash_u64s(&[3, 4]));
        assert_ne!(hash_u64s(&[3, 4]), hash_u64s(&[4, 3]));
        assert_eq!(hash_combine(1, 2), hash_combine(1, 2));
    }

    #[test]
    fn receipt_records_dt_bits() {
        let r = Receipt::new(3, 0.5, 1e-9, 4, true, 42);
        assert_eq!(r.step, 3);
        assert_eq!(r.dt(), 0.5);
        assert!(r.converged);
        assert!(r.to_string().contains("step 3"));
    }
}
