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

//! Scalar vocabulary shared by the `f32` and `f64` instantiations of every
//! math type, plus the small free functions used across the stack.

use core::{
    fmt::Debug,
    ops::{Add, AddAssign, Div, Mul, MulAssign, Neg, Sub, SubAssign},
};

/// Scalar operations required by the generic math types.
pub trait Scalar:
    Copy
    + Debug
    + Default
    + PartialOrd
    + Add<Output = Self>
    + Sub<Output = Self>
    + Mul<Output = Self>
    + Div<Output = Self>
    + Neg<Output = Self>
    + AddAssign
    + SubAssign
    + MulAssign
{
    /// Additive identity.
    const ZERO: Self;
    /// Multiplicative identity.
    const ONE: Self;
    /// Machine epsilon for this scalar type.
    const EPSILON: Self;

    /// Narrow an `f64` into this scalar type.
    fn from_f64(value: f64) -> Self;
    /// Widen this scalar into `f64`.
    fn to_f64(self) -> f64;
    /// Square root.
    fn sqrt(self) -> Self;
    /// Absolute value.
    fn abs(self) -> Self;
    /// Round towards negative infinity.
    fn floor(self) -> Self;
    /// Round to nearest integer, ties away from zero.
    fn round(self) -> Self;
    /// Sine.
    fn sin(self) -> Self;
    /// Cosine.
    fn cos(self) -> Self;
    /// Tangent.
    fn tan(self) -> Self;
    /// Arc cosine.
    fn acos(self) -> Self;
    /// Arc tangent of `self / other`.
    fn atan2(self, other: Self) -> Self;
    /// `true` when the value is neither infinite nor NaN.
    fn is_finite(self) -> bool;
    /// Smaller of two values (NaN-aware: returns the non-NaN operand).
    fn min_of(self, other: Self) -> Self;
    /// Larger of two values (NaN-aware: returns the non-NaN operand).
    fn max_of(self, other: Self) -> Self;
}

macro_rules! impl_scalar {
    ($t:ty) => {
        impl Scalar for $t {
            const ZERO: Self = 0.0;
            const ONE: Self = 1.0;
            const EPSILON: Self = <$t>::EPSILON;

            fn from_f64(value: f64) -> Self {
                value as $t
            }

            fn to_f64(self) -> f64 {
                self as f64
            }

            fn sqrt(self) -> Self {
                <$t>::sqrt(self)
            }

            fn abs(self) -> Self {
                <$t>::abs(self)
            }

            fn floor(self) -> Self {
                <$t>::floor(self)
            }

            fn round(self) -> Self {
                <$t>::round(self)
            }

            fn sin(self) -> Self {
                <$t>::sin(self)
            }

            fn cos(self) -> Self {
                <$t>::cos(self)
            }

            fn tan(self) -> Self {
                <$t>::tan(self)
            }

            fn acos(self) -> Self {
                <$t>::acos(self)
            }

            fn atan2(self, other: Self) -> Self {
                <$t>::atan2(self, other)
            }

            fn is_finite(self) -> bool {
                <$t>::is_finite(self)
            }

            fn min_of(self, other: Self) -> Self {
                if other.is_nan() || self < other {
                    self
                } else {
                    other
                }
            }

            fn max_of(self, other: Self) -> Self {
                if other.is_nan() || self > other {
                    self
                } else {
                    other
                }
            }
        }
    };
}

impl_scalar!(f32);
impl_scalar!(f64);

/// Clamp `value` into `[lo, hi]`. A reversed range swaps its bounds.
pub fn clamp<T: Scalar>(value: T, lo: T, hi: T) -> T {
    let (lo, hi) = if lo > hi { (hi, lo) } else { (lo, hi) };
    value.max_of(lo).min_of(hi)
}

/// Clamp `value` into `[0, 1]`.
pub fn saturate<T: Scalar>(value: T) -> T {
    clamp(value, T::ZERO, T::ONE)
}

/// Linear interpolation; `t` is not clamped.
pub fn lerp<T: Scalar>(a: T, b: T, t: T) -> T {
    a + (b - a) * t
}

/// Remap `value` from `[in_lo, in_hi]` to `[out_lo, out_hi]`.
///
/// Returns `None` when the input range is degenerate (`in_lo == in_hi`).
pub fn remap<T: Scalar>(
    value: T,
    in_lo: T,
    in_hi: T,
    out_lo: T,
    out_hi: T,
) -> Option<T> {
    let span = in_hi - in_lo;
    if span == T::ZERO {
        return None;
    }
    let t = (value - in_lo) / span;
    Some(out_lo + (out_hi - out_lo) * t)
}

/// Hermite smoothstep between `edge0` and `edge1`.
///
/// Returns `0` for `edge0 >= edge1`.
pub fn smoothstep<T: Scalar>(edge0: T, edge1: T, x: T) -> T {
    if edge0 >= edge1 {
        return T::ZERO;
    }
    let t = saturate((x - edge0) / (edge1 - edge0));
    t * t * (T::from_f64(3.0) - T::from_f64(2.0) * t)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clamp_swaps_reversed_bounds() {
        assert_eq!(clamp(5.0_f32, 1.0, 0.0), 1.0);
        assert_eq!(clamp(-3.0_f64, 0.0, 1.0), 0.0);
    }

    #[test]
    fn saturate_bounds() {
        assert_eq!(saturate(2.5_f32), 1.0);
        assert_eq!(saturate(-0.5_f32), 0.0);
    }

    #[test]
    fn lerp_endpoints() {
        assert!((lerp(2.0_f64, 4.0, 0.5) - 3.0).abs() < 1e-12);
        assert!((lerp(2.0_f64, 4.0, 0.0) - 2.0).abs() < 1e-12);
    }

    #[test]
    fn remap_rejects_degenerate_range() {
        assert!(remap(1.0_f64, 2.0, 2.0, 0.0, 1.0).is_none());
        assert!(
            (remap(5.0_f64, 0.0, 10.0, -1.0, 1.0).unwrap() - 0.0).abs() < 1e-12
        );
    }

    #[test]
    fn smoothstep_shape() {
        assert_eq!(smoothstep(0.0_f32, 1.0, -1.0), 0.0);
        assert_eq!(smoothstep(0.0_f32, 1.0, 2.0), 1.0);
        assert!((smoothstep(0.0_f32, 1.0, 0.5) - 0.5).abs() < 1e-6);
        assert_eq!(smoothstep(1.0_f32, 0.0, 0.5), 0.0);
    }

    #[test]
    fn nan_aware_min_max() {
        assert_eq!(f32::NAN.min_of(1.0), 1.0);
        assert_eq!(f64::NAN.max_of(-2.0), -2.0);
    }
}
