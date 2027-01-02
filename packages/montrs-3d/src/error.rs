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

//! Engine error type.
//!
//! Every fallible engine entry point returns [`Result`]; nothing in the
//! public API panics on malformed input.

use core::fmt;

/// Errors produced by the engine.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// A scene or mesh failed validation.
    #[error("invalid scene: {0}")]
    InvalidScene(String),

    /// A render target has a zero or unsupported size.
    #[error("invalid render target: {0}")]
    InvalidTarget(String),

    /// A backend cannot provide a capability the request needs.
    #[error("backend `{backend}` does not support `{capability}`")]
    Unsupported {
        /// Backend that refused the request.
        backend: &'static str,
        /// Capability that was missing.
        capability: &'static str,
    },

    /// A backend failed while executing work.
    #[error("backend `{backend}` failed: {message}")]
    Backend {
        /// Backend that failed.
        backend: &'static str,
        /// Failure description.
        message: String,
    },

    /// A bake artifact is malformed, stale or from an incompatible version.
    #[error("bake artifact rejected: {0}")]
    Bake(String),

    /// Serialisation or deserialisation failed.
    #[error("serialisation error: {0}")]
    Serialisation(String),
}

/// Convenience alias used across the engine.
pub type Result<T> = core::result::Result<T, Error>;

impl Error {
    /// Build an [`Error::Backend`].
    pub fn backend(backend: &'static str, message: impl fmt::Display) -> Self {
        Error::Backend {
            backend,
            message: message.to_string(),
        }
    }

    /// Build an [`Error::InvalidScene`].
    pub fn invalid_scene(message: impl fmt::Display) -> Self {
        Error::InvalidScene(message.to_string())
    }

    /// Build an [`Error::InvalidTarget`].
    pub fn invalid_target(message: impl fmt::Display) -> Self {
        Error::InvalidTarget(message.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_are_descriptive() {
        let e = Error::backend("cpu", "out of memory");
        assert_eq!(e.to_string(), "backend `cpu` failed: out of memory");
        let e = Error::Unsupported {
            backend: "webgl",
            capability: "compute",
        };
        assert_eq!(e.to_string(), "backend `webgl` does not support `compute`");
        assert_eq!(
            Error::invalid_scene("no camera").to_string(),
            "invalid scene: no camera"
        );
    }
}
