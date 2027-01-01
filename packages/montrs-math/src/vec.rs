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

//! Generic vectors, instantiated as `f32` (`Vec*`) and `f64` (`DVec*`).
//!
//! Degenerate input never panics: normalization returns `Option`.

use crate::scalar::Scalar;
use core::ops::{Add, AddAssign, Div, Mul, MulAssign, Neg, Sub, SubAssign};

macro_rules! vector_ops {
    ($name:ident, $n:expr, $($field:ident),+) => {
        impl<T: Scalar> $name<T> {
            /// Construct from components.
            pub const fn new($($field: T),+) -> Self {
                Self { $($field),+ }
            }

            /// The zero vector.
            pub fn zero() -> Self {
                Self { $($field: T::ZERO),+ }
            }

            /// A vector with every component set to `value`.
            pub fn splat(value: T) -> Self {
                Self { $($field: value),+ }
            }

            /// Component array, in declaration order.
            pub fn to_array(self) -> [T; $n] {
                [$(self.$field),+]
            }

            /// Build from a component array.
            pub fn from_array(values: [T; $n]) -> Self {
                let [$($field),+] = values;
                Self { $($field),+ }
            }

            /// Dot product.
            pub fn dot(self, other: Self) -> T {
                $(self.$field * other.$field +)+ T::ZERO
            }

            /// Squared euclidean length.
            pub fn length_squared(self) -> T {
                self.dot(self)
            }

            /// Euclidean length.
            pub fn length(self) -> T {
                self.length_squared().sqrt()
            }

            /// Unit vector, or `None` when the length is zero or non-finite.
            pub fn try_normalize(self) -> Option<Self> {
                let len = self.length();
                if !len.is_finite() || len == T::ZERO {
                    return None;
                }
                Some(self / len)
            }

            /// Unit vector, or the zero vector when normalization is impossible.
            pub fn normalize_or_zero(self) -> Self {
                self.try_normalize().unwrap_or_else(Self::zero)
            }

            /// Component-wise linear interpolation.
            pub fn lerp(self, other: Self, t: T) -> Self {
                self + (other - self) * t
            }

            /// Component-wise minimum.
            pub fn min_components(self, other: Self) -> Self {
                Self { $($field: self.$field.min_of(other.$field)),+ }
            }

            /// Component-wise maximum.
            pub fn max_components(self, other: Self) -> Self {
                Self { $($field: self.$field.max_of(other.$field)),+ }
            }

            /// Component-wise absolute value.
            pub fn abs(self) -> Self {
                Self { $($field: self.$field.abs()),+ }
            }

            /// `true` when every component is finite.
            pub fn is_finite(self) -> bool {
                $(self.$field.is_finite() &&)+ true
            }
        }

        impl<T: Scalar> Default for $name<T> {
            fn default() -> Self {
                Self::zero()
            }
        }

        impl<T: Scalar> Add for $name<T> {
            type Output = Self;
            fn add(self, rhs: Self) -> Self {
                Self { $($field: self.$field + rhs.$field),+ }
            }
        }

        impl<T: Scalar> Sub for $name<T> {
            type Output = Self;
            fn sub(self, rhs: Self) -> Self {
                Self { $($field: self.$field - rhs.$field),+ }
            }
        }

        impl<T: Scalar> Mul<T> for $name<T> {
            type Output = Self;
            fn mul(self, rhs: T) -> Self {
                Self { $($field: self.$field * rhs),+ }
            }
        }

        impl<T: Scalar> Mul<$name<T>> for $name<T> {
            type Output = Self;
            fn mul(self, rhs: Self) -> Self {
                Self { $($field: self.$field * rhs.$field),+ }
            }
        }

        impl<T: Scalar> Div<T> for $name<T> {
            type Output = Self;
            fn div(self, rhs: T) -> Self {
                Self { $($field: self.$field / rhs),+ }
            }
        }

        impl<T: Scalar> Neg for $name<T> {
            type Output = Self;
            fn neg(self) -> Self {
                Self { $($field: -self.$field),+ }
            }
        }

        impl<T: Scalar> AddAssign for $name<T> {
            fn add_assign(&mut self, rhs: Self) {
                $(self.$field += rhs.$field;)+
            }
        }

        impl<T: Scalar> SubAssign for $name<T> {
            fn sub_assign(&mut self, rhs: Self) {
                $(self.$field -= rhs.$field;)+
            }
        }

        impl<T: Scalar> MulAssign<T> for $name<T> {
            fn mul_assign(&mut self, rhs: T) {
                $(self.$field *= rhs;)+
            }
        }
    };
}

/// Two-component vector.
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Vector2<T: Scalar> {
    /// X component.
    pub x: T,
    /// Y component.
    pub y: T,
}

/// Three-component vector.
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Vector3<T: Scalar> {
    /// X component.
    pub x: T,
    /// Y component.
    pub y: T,
    /// Z component.
    pub z: T,
}

/// Four-component vector.
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Vector4<T: Scalar> {
    /// X component.
    pub x: T,
    /// Y component.
    pub y: T,
    /// Z component.
    pub z: T,
    /// W component.
    pub w: T,
}

vector_ops!(Vector2, 2, x, y);
vector_ops!(Vector3, 3, x, y, z);
vector_ops!(Vector4, 4, x, y, z, w);

impl<T: Scalar> Vector2<T> {
    /// Canonical axes.
    pub const fn axes() -> [Self; 2] {
        [Self::new(T::ZERO, T::ONE), Self::new(T::ONE, T::ZERO)]
    }

    /// Rotate by `angle` radians (counter-clockwise).
    pub fn rotated(self, angle: T) -> Self {
        let (s, c) = (angle.sin(), angle.cos());
        Self::new(self.x * c - self.y * s, self.x * s + self.y * c)
    }
}

impl<T: Scalar> Vector3<T> {
    /// Canonical axes.
    pub const fn axes() -> [Self; 3] {
        [
            Self::new(T::ONE, T::ZERO, T::ZERO),
            Self::new(T::ZERO, T::ONE, T::ZERO),
            Self::new(T::ZERO, T::ZERO, T::ONE),
        ]
    }

    /// Cross product.
    pub fn cross(self, other: Self) -> Self {
        Self::new(
            self.y * other.z - self.z * other.y,
            self.z * other.x - self.x * other.z,
            self.x * other.y - self.y * other.x,
        )
    }

    /// Drop the third component.
    pub fn xy(self) -> Vector2<T> {
        Vector2::new(self.x, self.y)
    }

    /// Append a fourth component.
    pub fn extend(self, w: T) -> Vector4<T> {
        Vector4::new(self.x, self.y, self.z, w)
    }
}

impl<T: Scalar> Vector4<T> {
    /// The xyz part.
    pub fn xyz(self) -> Vector3<T> {
        Vector3::new(self.x, self.y, self.z)
    }

    /// Perspective divide by `w`; `None` when `w` is zero.
    pub fn project(self) -> Option<Vector3<T>> {
        if self.w == T::ZERO {
            return None;
        }
        Some(self.xyz() / self.w)
    }
}

/// `f32` two-component vector.
pub type Vec2 = Vector2<f32>;
/// `f64` two-component vector.
pub type DVec2 = Vector2<f64>;
/// `f32` three-component vector.
pub type Vec3 = Vector3<f32>;
/// `f64` three-component vector.
pub type DVec3 = Vector3<f64>;
/// `f32` four-component vector.
pub type Vec4 = Vector4<f32>;
/// `f64` four-component vector.
pub type DVec4 = Vector4<f64>;

macro_rules! precision_conversions {
    ($name:ident, $($field:ident),+) => {
        impl $name<f64> {
            /// Narrow to `f32` precision.
            pub fn to_f32(self) -> $name<f32> {
                $name::new($(self.$field as f32),+)
            }
        }

        impl $name<f32> {
            /// Widen to `f64` precision.
            pub fn to_f64(self) -> $name<f64> {
                $name::new($(f64::from(self.$field)),+)
            }
        }
    };
}

precision_conversions!(Vector2, x, y);
precision_conversions!(Vector3, x, y, z);
precision_conversions!(Vector4, x, y, z, w);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dot_and_length() {
        let v = Vec3::new(3.0, 4.0, 0.0);
        assert_eq!(v.dot(v), 25.0);
        assert_eq!(v.length(), 5.0);
    }

    #[test]
    fn cross_is_anticommutative() {
        let a = DVec3::new(1.0, 0.0, 0.0);
        let b = DVec3::new(0.0, 1.0, 0.0);
        assert_eq!(a.cross(b), DVec3::new(0.0, 0.0, 1.0));
        assert_eq!(b.cross(a), DVec3::new(0.0, 0.0, -1.0));
    }

    #[test]
    fn normalize_rejects_zero_and_nan() {
        assert!(Vec3::zero().try_normalize().is_none());
        assert!(Vec3::new(f32::NAN, 0.0, 0.0).try_normalize().is_none());
        assert_eq!(Vec3::zero().normalize_or_zero(), Vec3::zero());
        let n = Vec3::new(0.0, 2.0, 0.0).try_normalize().unwrap();
        assert_eq!(n, Vec3::new(0.0, 1.0, 0.0));
    }

    #[test]
    fn lerp_and_component_extremes() {
        let a = DVec3::new(0.0, 10.0, -5.0);
        let b = DVec3::new(10.0, 0.0, 5.0);
        assert_eq!(a.lerp(b, 0.5), DVec3::new(5.0, 5.0, 0.0));
        assert_eq!(a.min_components(b), DVec3::new(0.0, 0.0, -5.0));
        assert_eq!(a.max_components(b), DVec3::new(10.0, 10.0, 5.0));
    }

    #[test]
    fn project_rejects_zero_w() {
        assert!(Vec4::new(1.0, 2.0, 3.0, 0.0).project().is_none());
        assert_eq!(
            Vec4::new(2.0, 4.0, 6.0, 2.0).project().unwrap(),
            Vec3::new(1.0, 2.0, 3.0)
        );
    }

    #[test]
    fn rotate_2d_quarter_turn() {
        let v = DVec2::new(1.0, 0.0).rotated(std::f64::consts::FRAC_PI_2);
        assert!((v.x).abs() < 1e-12);
        assert!((v.y - 1.0).abs() < 1e-12);
    }
}
