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

//! Error type shared by every audio submodule.

use thiserror::Error;

/// Errors returned by the audio pipeline.
///
/// Every fallible audio entry point returns this type instead of panicking on
/// degenerate input.
#[derive(Clone, Debug, Error, PartialEq)]
pub enum AudioError {
    /// The sample rate is zero or above [`crate::audio::buffer::MAX_SAMPLE_RATE`].
    #[error("invalid sample rate: {0} Hz")]
    InvalidSampleRate(u32),

    /// The channel count is zero or above the supported maximum.
    #[error("invalid channel count: {0}")]
    InvalidChannelCount(usize),

    /// Two buffers that must agree on shape do not.
    #[error("buffer shape mismatch: expected {expected}, got {got}")]
    ShapeMismatch {
        /// Human readable description of the required shape.
        expected: String,
        /// Human readable description of the shape that was supplied.
        got: String,
    },

    /// A numeric parameter was non-finite or outside its documented domain.
    #[error("invalid parameter: {0}")]
    InvalidParameter(String),

    /// The WAV byte stream is malformed.
    #[error("invalid WAV data: {0}")]
    InvalidWav(String),

    /// The WAV byte stream uses a format this reader does not implement.
    #[error("unsupported WAV format: {0}")]
    UnsupportedFormat(String),

    /// A node id does not exist in the mix graph.
    #[error("unknown mix node id {0}")]
    UnknownNode(usize),

    /// A bus index does not exist in the mix graph.
    #[error("unknown mix bus index {0}")]
    UnknownBus(usize),

    /// An SFZ opcode or header could not be parsed.
    #[error("SFZ parse error on line {line}: {message}")]
    SfzParse {
        /// One-based line number of the offending token.
        line: usize,
        /// What went wrong.
        message: String,
    },

    /// A region referenced a sample that was not loaded.
    #[error("missing sample: {0}")]
    MissingSample(String),

    /// No region of the instrument covers the requested key.
    #[error("no region covers key {0}")]
    NoRegion(u8),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_are_descriptive() {
        let err = AudioError::InvalidSampleRate(0);
        assert_eq!(err.to_string(), "invalid sample rate: 0 Hz");
        let err = AudioError::SfzParse {
            line: 3,
            message: "bad opcode".to_string(),
        };
        assert!(err.to_string().contains("line 3"));
    }
}
