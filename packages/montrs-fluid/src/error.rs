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

//! The single error type of the crate plus the crate-wide result alias.
//!
//! Every fallible public entry point in `montrs-fluid` returns
//! [`FluidResult`]. Degenerate input (zero cells, non-finite parameters,
//! empty particle sets, malformed checkpoints) is reported here instead of
//! panicking.

use crate::core::{CheckpointError, ConfigError};

/// Result alias used across the crate.
pub type FluidResult<T> = Result<T, FluidError>;

/// Every failure mode of the fluid stack.
#[derive(Clone, Debug, PartialEq, thiserror::Error)]
pub enum FluidError {
    /// The fixed-step configuration is unusable.
    #[error(transparent)]
    Config(#[from] ConfigError),
    /// A checkpoint could not be decoded.
    #[error(transparent)]
    Checkpoint(#[from] CheckpointError),
    /// A named parameter was outside its valid domain.
    #[error("invalid parameter `{name}`: {reason}")]
    InvalidParameter {
        /// Parameter name, as spelled in the public API.
        name: &'static str,
        /// Why the value was rejected.
        reason: &'static str,
    },
    /// Structurally degenerate input (empty grid, empty particle list, ...).
    #[error("degenerate input: {0}")]
    Degenerate(&'static str),
    /// The requested operation is intentionally not implemented.
    #[error("unsupported operation: {0}")]
    Unsupported(&'static str),
}

impl FluidError {
    /// Build an [`FluidError::InvalidParameter`].
    pub fn invalid(name: &'static str, reason: &'static str) -> Self {
        FluidError::InvalidParameter { name, reason }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn errors_render_descriptively() {
        let e = FluidError::invalid("dt", "must be positive");
        assert_eq!(e.to_string(), "invalid parameter `dt`: must be positive");
        assert_eq!(
            FluidError::Degenerate("empty grid").to_string(),
            "degenerate input: empty grid"
        );
        assert_eq!(
            FluidError::from(ConfigError::InvalidDt).to_string(),
            "dt must be finite and positive"
        );
    }

    #[test]
    fn checkpoint_errors_convert() {
        let e: FluidError = CheckpointError::Truncated.into();
        assert!(matches!(e, FluidError::Checkpoint(_)));
    }
}
