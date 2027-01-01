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

//! Errors produced by the rigid-body solver.

/// Every fallible entry point of the rigid module returns this instead of
/// panicking.
#[derive(Clone, Debug, PartialEq, thiserror::Error)]
pub enum RigidError {
    /// A shape parameter was non-finite, non-positive or degenerate.
    #[error("invalid shape: {what}")]
    InvalidShape {
        /// Human-readable name of the offending parameter.
        what: &'static str,
    },
    /// A mass, density or inertia was non-finite or non-positive.
    #[error("invalid mass property: {what}")]
    InvalidMass {
        /// Human-readable name of the offending parameter.
        what: &'static str,
    },
    /// A body index does not exist in the world.
    #[error("body {index} does not exist")]
    UnknownBody {
        /// The offending index.
        index: u32,
    },
    /// A joint or vehicle description is inconsistent.
    #[error("invalid constraint: {what}")]
    InvalidConstraint {
        /// Human-readable name of the offending parameter.
        what: &'static str,
    },
    /// A value was `NaN` or infinite where a finite value is required.
    #[error("{what} is not finite")]
    NonFinite {
        /// Human-readable name of the offending value.
        what: &'static str,
    },
    /// A world parameter is out of range.
    #[error("invalid world parameter: {what}")]
    InvalidParameter {
        /// Human-readable name of the offending parameter.
        what: &'static str,
    },
    /// The world already holds the maximum number of bodies.
    #[error("the world is full")]
    WorldFull,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn errors_display_their_context() {
        assert_eq!(
            RigidError::InvalidShape { what: "radius" }.to_string(),
            "invalid shape: radius"
        );
        assert_eq!(
            RigidError::UnknownBody { index: 3 }.to_string(),
            "body 3 does not exist"
        );
        assert_eq!(
            RigidError::NonFinite { what: "velocity" }.to_string(),
            "velocity is not finite"
        );
        assert_eq!(RigidError::WorldFull.to_string(), "the world is full");
    }
}
