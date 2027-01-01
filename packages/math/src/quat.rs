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

//! Unit quaternions for rotation, generic over the scalar type.

use crate::{mat::Matrix3, scalar::Scalar, vec::Vector3};

/// Quaternion stored as `(x, y, z, w)` with `w` the scalar part.
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Quaternion<T: Scalar> {
    /// X component of the vector part.
    pub x: T,
    /// Y component of the vector part.
    pub y: T,
    /// Z component of the vector part.
    pub z: T,
    /// Scalar part.
    pub w: T,
}

impl<T: Scalar> Default for Quaternion<T> {
    fn default() -> Self {
        Self::identity()
    }
}

impl<T: Scalar> Quaternion<T> {
    /// The identity rotation.
    pub const fn identity() -> Self {
        Self {
            x: T::ZERO,
            y: T::ZERO,
            z: T::ZERO,
            w: T::ONE,
        }
    }

    /// Construct from raw components without normalizing.
    pub const fn from_xyzw(x: T, y: T, z: T, w: T) -> Self {
        Self { x, y, z, w }
    }

    /// Rotation of `angle` radians about `axis`.
    ///
    /// Returns the identity when `axis` is zero-length or `angle` is not
    /// finite.
    pub fn from_axis_angle(axis: Vector3<T>, angle: T) -> Self {
        let half = angle / T::from_f64(2.0);
        if !half.is_finite() {
            return Self::identity();
        }
        let Some(axis) = axis.try_normalize() else {
            return Self::identity();
        };
        let (s, c) = (half.sin(), half.cos());
        Self {
            x: axis.x * s,
            y: axis.y * s,
            z: axis.z * s,
            w: c,
        }
    }

    /// Shortest rotation taking `from` onto `to` (both assumed non-zero).
    pub fn from_rotation_arc(from: Vector3<T>, to: Vector3<T>) -> Self {
        let (Some(a), Some(b)) = (from.try_normalize(), to.try_normalize())
        else {
            return Self::identity();
        };
        let cos = a.dot(b);
        if cos > T::from_f64(1.0) - T::EPSILON {
            return Self::identity();
        }
        if cos < T::from_f64(-1.0) + T::EPSILON {
            // Opposite vectors: rotate by pi about any orthogonal axis.
            let fallback = if a.x.abs() < T::from_f64(0.9) {
                Vector3::new(T::ONE, T::ZERO, T::ZERO)
            } else {
                Vector3::new(T::ZERO, T::ONE, T::ZERO)
            };
            let axis = a.cross(fallback);
            return Self::from_axis_angle(
                axis,
                T::from_f64(std::f64::consts::PI),
            );
        }
        let axis = a.cross(b);
        let w = T::ONE + cos;
        let q = Self {
            x: axis.x,
            y: axis.y,
            z: axis.z,
            w,
        };
        q.try_normalize().unwrap_or_else(Self::identity)
    }

    /// Hamilton product (`self` applied after `rhs`).
    pub fn mul_quat(self, rhs: Self) -> Self {
        Self {
            w: self.w * rhs.w
                - self.x * rhs.x
                - self.y * rhs.y
                - self.z * rhs.z,
            x: self.w * rhs.x + self.x * rhs.w + self.y * rhs.z
                - self.z * rhs.y,
            y: self.w * rhs.y - self.x * rhs.z
                + self.y * rhs.w
                + self.z * rhs.x,
            z: self.w * rhs.z + self.x * rhs.y - self.y * rhs.x
                + self.z * rhs.w,
        }
    }

    /// Conjugate (inverse for unit quaternions).
    pub fn conjugate(self) -> Self {
        Self {
            x: -self.x,
            y: -self.y,
            z: -self.z,
            w: self.w,
        }
    }

    /// Dot product of the raw components.
    pub fn dot(self, other: Self) -> T {
        self.x * other.x
            + self.y * other.y
            + self.z * other.z
            + self.w * other.w
    }

    /// Norm of the raw components.
    pub fn length(self) -> T {
        self.dot(self).sqrt()
    }

    /// Normalize to unit length; `None` when the norm is zero or non-finite.
    pub fn try_normalize(self) -> Option<Self> {
        let len = self.length();
        if !len.is_finite() || len == T::ZERO {
            return None;
        }
        Some(Self {
            x: self.x / len,
            y: self.y / len,
            z: self.z / len,
            w: self.w / len,
        })
    }

    /// Rotate a vector by this quaternion.
    pub fn rotate(self, v: Vector3<T>) -> Vector3<T> {
        let q = self.try_normalize().unwrap_or_else(Self::identity);
        let u = Vector3::new(q.x, q.y, q.z);
        let t = u.cross(v) * T::from_f64(2.0);
        v + t * q.w + u.cross(t)
    }

    /// Equivalent rotation matrix.
    pub fn to_matrix3(self) -> Matrix3<T> {
        let q = self.try_normalize().unwrap_or_else(Self::identity);
        let (x, y, z, w) = (q.x, q.y, q.z, q.w);
        let two = T::from_f64(2.0);
        Matrix3::from_cols(
            Vector3::new(
                T::ONE - two * (y * y + z * z),
                two * (x * y + z * w),
                two * (x * z - y * w),
            ),
            Vector3::new(
                two * (x * y - z * w),
                T::ONE - two * (x * x + z * z),
                two * (y * z + x * w),
            ),
            Vector3::new(
                two * (x * z + y * w),
                two * (y * z - x * w),
                T::ONE - two * (x * x + y * y),
            ),
        )
    }

    /// Shortest-arc interpolation between two rotations.
    pub fn slerp(self, other: Self, t: T) -> Self {
        let (Some(a), Some(b)) = (self.try_normalize(), other.try_normalize())
        else {
            return Self::identity();
        };
        let mut cos = a.dot(b);
        let mut b = b;
        if cos < T::ZERO {
            cos = -cos;
            b = Self {
                x: -b.x,
                y: -b.y,
                z: -b.z,
                w: -b.w,
            };
        }
        if cos > T::from_f64(1.0) - T::EPSILON {
            let raw = Self {
                x: a.x + (b.x - a.x) * t,
                y: a.y + (b.y - a.y) * t,
                z: a.z + (b.z - a.z) * t,
                w: a.w + (b.w - a.w) * t,
            };
            return raw.try_normalize().unwrap_or_else(Self::identity);
        }
        let theta = cos.acos();
        let sin = theta.sin();
        if sin == T::ZERO {
            return a;
        }
        let wa = ((T::ONE - t) * theta).sin() / sin;
        let wb = (t * theta).sin() / sin;
        let raw = Self {
            x: a.x * wa + b.x * wb,
            y: a.y * wa + b.y * wb,
            z: a.z * wa + b.z * wb,
            w: a.w * wa + b.w * wb,
        };
        raw.try_normalize().unwrap_or_else(Self::identity)
    }
}

/// `f32` quaternion.
pub type Quat = Quaternion<f32>;
/// `f64` quaternion.
pub type DQuat = Quaternion<f64>;

impl Quaternion<f64> {
    /// Narrow to `f32` precision.
    pub fn to_f32(self) -> Quaternion<f32> {
        Quaternion::from_xyzw(
            self.x as f32,
            self.y as f32,
            self.z as f32,
            self.w as f32,
        )
    }
}

impl Quaternion<f32> {
    /// Widen to `f64` precision.
    pub fn to_f64(self) -> Quaternion<f64> {
        Quaternion::from_xyzw(
            f64::from(self.x),
            f64::from(self.y),
            f64::from(self.z),
            f64::from(self.w),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vec::DVec3;

    #[test]
    fn quarter_turn_about_z() {
        let q = DQuat::from_axis_angle(
            DVec3::new(0.0, 0.0, 1.0),
            std::f64::consts::FRAC_PI_2,
        );
        let v = q.rotate(DVec3::new(1.0, 0.0, 0.0));
        assert!(v.x.abs() < 1e-12);
        assert!((v.y - 1.0).abs() < 1e-12);
    }

    #[test]
    fn degenerate_axis_is_identity() {
        let q = DQuat::from_axis_angle(DVec3::zero(), 1.0);
        assert_eq!(q, DQuat::identity());
        let v = q.rotate(DVec3::new(1.0, 2.0, 3.0));
        assert_eq!(v, DVec3::new(1.0, 2.0, 3.0));
    }

    #[test]
    fn arc_between_opposite_vectors() {
        let q = DQuat::from_rotation_arc(
            DVec3::new(0.0, 1.0, 0.0),
            DVec3::new(0.0, -1.0, 0.0),
        );
        let v = q.rotate(DVec3::new(0.0, 1.0, 0.0));
        assert!((v.y + 1.0).abs() < 1e-9);
    }

    #[test]
    fn matrix_matches_rotation() {
        let q = DQuat::from_axis_angle(DVec3::new(1.0, 1.0, 0.0), 0.7);
        let v = DVec3::new(0.3, -1.2, 2.0);
        let by_quat = q.rotate(v);
        let by_mat = q.to_matrix3() * v;
        assert!((by_quat - by_mat).length() < 1e-12);
    }

    #[test]
    fn slerp_endpoints_and_antipode() {
        let a = DQuat::from_axis_angle(DVec3::new(0.0, 1.0, 0.0), 0.0);
        let b = DQuat::from_axis_angle(DVec3::new(0.0, 1.0, 0.0), 1.0);
        let mid = a.slerp(b, 0.5);
        let expected = DQuat::from_axis_angle(DVec3::new(0.0, 1.0, 0.0), 0.5);
        assert!((mid.dot(expected).abs() - 1.0).abs() < 1e-9);
        let neg = DQuat::from_xyzw(-b.x, -b.y, -b.z, -b.w);
        let half = a.slerp(neg, 0.5);
        assert!((half.dot(expected).abs() - 1.0).abs() < 1e-9);
    }
}
