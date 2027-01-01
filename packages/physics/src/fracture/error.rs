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

//! Error type shared by every fracture family.
//!
//! No public entry point in this module panics on degenerate input: every
//! fallible routine returns [`FractureError`], and every infallible routine
//! documents the fallback it uses for degenerate input.

use crate::contact::ContactError;

/// Everything that can go wrong in the fracture module.
#[derive(Clone, Debug, PartialEq, thiserror::Error)]
pub enum FractureError {
    /// A geometric or physical value was `NaN` or infinite.
    #[error("{what} is not finite")]
    NonFinite {
        /// Human-readable name of the offending value.
        what: &'static str,
    },
    /// A length, count-like quantity or density was zero or negative.
    #[error("{what} must be finite and positive")]
    NonPositive {
        /// Human-readable name of the offending value.
        what: &'static str,
    },
    /// A value fell outside its documented range.
    #[error("{what} must be within [{min}, {max}], got {value}")]
    OutOfRange {
        /// Human-readable name of the offending value.
        what: &'static str,
        /// The value that was supplied.
        value: f64,
        /// Inclusive lower bound.
        min: f64,
        /// Inclusive upper bound.
        max: f64,
    },
    /// An input collection that must not be empty was empty.
    #[error("{what} must not be empty")]
    Empty {
        /// Human-readable name of the empty input.
        what: &'static str,
    },
    /// The input solid encloses no positive volume.
    #[error("the solid does not enclose a positive volume")]
    DegenerateSolid,
    /// A produced fragment encloses no positive volume.
    #[error("the fragment does not enclose a positive volume")]
    DegenerateFragment,
    /// A produced fragment has an inward-facing triangle, so its winding is
    /// not a consistent outward orientation.
    #[error("the fragment mesh is not consistently wound outward")]
    InconsistentWinding,
    /// The requested piece count exceeds the deterministic work budget.
    #[error("{what} would produce {requested} pieces, the limit is {limit}")]
    TooManyPieces {
        /// Human-readable name of the requested quantity.
        what: &'static str,
        /// Number of pieces the request implies.
        requested: usize,
        /// Largest number of pieces this routine will build.
        limit: usize,
    },
    /// The fracture pattern produced no fragment at all.
    #[error("the fracture pattern produced no fragments")]
    NoFragments,
    /// The impact point did not lie inside or on the solid being fractured.
    #[error("the impact point lies outside the solid")]
    ImpactOutside,
    /// A direction could not be normalized because it was zero-length.
    #[error("{what} must not be zero-length")]
    ZeroDirection {
        /// Human-readable name of the offending direction.
        what: &'static str,
    },
    /// The contact kernel rejected a mesh or a hull.
    #[error(transparent)]
    Contact(#[from] ContactError),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_carry_their_context() {
        let err = FractureError::NonFinite { what: "seed point" };
        assert_eq!(err.to_string(), "seed point is not finite");
        let err = FractureError::NonPositive { what: "density" };
        assert_eq!(err.to_string(), "density must be finite and positive");
        let err = FractureError::OutOfRange {
            what: "repose angle",
            value: 2.0,
            min: 0.0,
            max: 1.57,
        };
        assert!(err.to_string().contains("repose angle"));
        let err = FractureError::Empty { what: "planes" };
        assert_eq!(err.to_string(), "planes must not be empty");
        assert_eq!(
            FractureError::DegenerateSolid.to_string(),
            "the solid does not enclose a positive volume"
        );
        assert_eq!(
            FractureError::NoFragments.to_string(),
            "the fracture pattern produced no fragments"
        );
        let err = FractureError::TooManyPieces {
            what: "splinters",
            requested: 10,
            limit: 4,
        };
        assert!(err.to_string().contains("limit is 4"));
        let err = FractureError::ZeroDirection { what: "grain" };
        assert_eq!(err.to_string(), "grain must not be zero-length");
    }

    #[test]
    fn contact_errors_convert() {
        let err: FractureError = ContactError::TooFewPoints.into();
        assert_eq!(err, FractureError::Contact(ContactError::TooFewPoints));
    }
}
