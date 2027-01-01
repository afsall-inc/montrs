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
//! convergence receipts and versioned checkpoints shared by every solver.

use core::fmt;

/// Version stamped into every checkpoint payload.
pub const CHECKPOINT_VERSION: u32 = 1;

/// Fixed-step configuration. `dt` is the outer step; solvers may subdivide it
/// internally by `substeps`.
#[derive(Clone, Copy, Debug, PartialEq)]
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
            solver_iterations: 8,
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
}

/// Configuration problems that make a step undefined.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConfigError {
    /// `dt` was zero, negative or non-finite.
    InvalidDt,
    /// `substeps` was zero.
    ZeroSubsteps,
    /// `solver_iterations` was zero.
    ZeroIterations,
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ConfigError::InvalidDt => {
                write!(f, "dt must be finite and positive")
            }
            ConfigError::ZeroSubsteps => {
                write!(f, "substeps must be at least 1")
            }
            ConfigError::ZeroIterations => {
                write!(f, "solver_iterations must be at least 1")
            }
        }
    }
}

impl std::error::Error for ConfigError {}

/// Per-step convergence receipt.
#[derive(Clone, Copy, Debug, PartialEq)]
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
}

/// Checkpoint decoding failures.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CheckpointError {
    /// The payload is shorter than the header.
    Truncated,
    /// The payload was written by an incompatible version.
    Version { found: u32, expected: u32 },
    /// The trailing checksum does not match the payload.
    Checksum { found: u64, expected: u64 },
    /// The payload is structurally invalid for this solver.
    Malformed(&'static str),
}

impl fmt::Display for CheckpointError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CheckpointError::Truncated => {
                write!(f, "checkpoint payload is truncated")
            }
            CheckpointError::Version { found, expected } => {
                write!(f, "checkpoint version {found} is not {expected}")
            }
            CheckpointError::Checksum { found, expected } => {
                write!(
                    f,
                    "checkpoint checksum {found:#018x} is not {expected:#018x}"
                )
            }
            CheckpointError::Malformed(why) => {
                write!(f, "checkpoint is malformed: {why}")
            }
        }
    }
}

impl std::error::Error for CheckpointError {}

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

    /// Append an `f64` bit-exactly.
    pub fn f64(&mut self, value: f64) -> &mut Self {
        self.bytes.extend_from_slice(&value.to_bits().to_le_bytes());
        self
    }

    /// Append raw bytes.
    pub fn bytes(&mut self, value: &[u8]) -> &mut Self {
        self.bytes.extend_from_slice(value);
        self
    }

    /// Finish: prepend the version header and append the checksum.
    pub fn finish(self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.bytes.len() + 16);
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
        let len = u64::from_le_bytes(data[4..12].try_into().expect("12 bytes"));
        if data.len() as u64 != 12 + len + 8 {
            return Err(CheckpointError::Truncated);
        }
        let body_end = 12 + len as usize;
        let expected = fnv1a64(&data[..body_end]);
        let found =
            u64::from_le_bytes(data[body_end..].try_into().expect("8 bytes"));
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

    /// Read a `u32`.
    pub fn u32(&mut self) -> Result<u32, CheckpointError> {
        let bytes = self.take(4)?;
        Ok(u32::from_le_bytes(bytes.try_into().expect("4 bytes")))
    }

    /// Read a `u64`.
    pub fn u64(&mut self) -> Result<u64, CheckpointError> {
        let bytes = self.take(8)?;
        Ok(u64::from_le_bytes(bytes.try_into().expect("8 bytes")))
    }

    /// Read an `f64`.
    pub fn f64(&mut self) -> Result<f64, CheckpointError> {
        Ok(f64::from_bits(self.u64()?))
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
}

/// The contract every solver in this crate implements.
pub trait Solver {
    /// Advance one outer step and return its receipt.
    fn step(&mut self, config: &StepConfig) -> Receipt;

    /// Serialize the complete solver state.
    fn checkpoint(&self) -> Vec<u8>;

    /// Restore state previously produced by [`Solver::checkpoint`].
    fn restore(&mut self, bytes: &[u8]) -> Result<(), CheckpointError>;

    /// Hash of the current state, used in receipts and determinism tests.
    fn state_hash(&self) -> u64;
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
        writer.u32(7).u64(1 << 40).f64(-2.5).bytes(b"payload");
        let payload = writer.finish();

        let mut reader = CheckpointReader::open(&payload).expect("valid");
        assert_eq!(reader.u32().unwrap(), 7);
        assert_eq!(reader.u64().unwrap(), 1 << 40);
        assert_eq!(reader.f64().unwrap(), -2.5);
        assert_eq!(reader.take(7).unwrap(), b"payload");
        assert!(reader.is_empty());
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
    fn hashes_are_stable_and_sensitive() {
        assert_eq!(fnv1a64(b""), 0xcbf2_9ce4_8422_2325);
        assert_ne!(fnv1a64(b"a"), fnv1a64(b"b"));
        assert_eq!(hash_f64s(&[1.0, 2.0]), hash_f64s(&[1.0, 2.0]));
        assert_ne!(hash_f64s(&[1.0, 2.0]), hash_f64s(&[2.0, 1.0]));
        // -0.0 and 0.0 differ bitwise even though they compare equal.
        assert_ne!(hash_f64s(&[0.0]), hash_f64s(&[-0.0]));
    }

    #[test]
    fn receipt_records_dt_bits() {
        let r = Receipt::new(3, 0.5, 1e-9, 4, true, 42);
        assert_eq!(r.step, 3);
        assert_eq!(f64::from_bits(r.dt_bits), 0.5);
        assert!(r.converged);
    }
}
