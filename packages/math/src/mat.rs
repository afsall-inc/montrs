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

//! Column-major 3x3 and 4x4 matrices plus a decomposed affine transform.
//!
//! Inverses and projections return `Option` instead of panicking on
//! singular input.

use crate::{
    quat::Quaternion,
    scalar::Scalar,
    vec::{Vector3, Vector4},
};

/// 3x3 matrix stored column-major.
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Matrix3<T: Scalar> {
    /// Columns, left to right.
    pub cols: [Vector3<T>; 3],
}

/// 4x4 matrix stored column-major.
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Matrix4<T: Scalar> {
    /// Columns, left to right.
    pub cols: [Vector4<T>; 4],
}

impl<T: Scalar> Default for Matrix3<T> {
    fn default() -> Self {
        Self::identity()
    }
}

impl<T: Scalar> Default for Matrix4<T> {
    fn default() -> Self {
        Self::identity()
    }
}

impl<T: Scalar> Matrix3<T> {
    /// Build from column vectors.
    pub const fn from_cols(
        c0: Vector3<T>,
        c1: Vector3<T>,
        c2: Vector3<T>,
    ) -> Self {
        Self { cols: [c0, c1, c2] }
    }

    /// Identity matrix.
    pub const fn identity() -> Self {
        Self::from_cols(
            Vector3::new(T::ONE, T::ZERO, T::ZERO),
            Vector3::new(T::ZERO, T::ONE, T::ZERO),
            Vector3::new(T::ZERO, T::ZERO, T::ONE),
        )
    }

    /// Matrix product.
    pub fn mul_mat3(self, rhs: Self) -> Self {
        let mut out = [Vector3::zero(); 3];
        for (i, slot) in out.iter_mut().enumerate() {
            let c = rhs.cols[i];
            *slot = self * c;
        }
        Self::from_cols(out[0], out[1], out[2])
    }

    /// Transpose.
    pub fn transpose(self) -> Self {
        Self::from_cols(
            Vector3::new(self.cols[0].x, self.cols[1].x, self.cols[2].x),
            Vector3::new(self.cols[0].y, self.cols[1].y, self.cols[2].y),
            Vector3::new(self.cols[0].z, self.cols[1].z, self.cols[2].z),
        )
    }

    /// Determinant.
    pub fn determinant(self) -> T {
        let [a, b, c] = self.cols;
        a.dot(b.cross(c))
    }

    /// Inverse; `None` when the matrix is singular or non-finite.
    pub fn try_inverse(self) -> Option<Self> {
        let [a, b, c] = self.cols;
        let det = self.determinant();
        if !det.is_finite() || det == T::ZERO {
            return None;
        }
        let inv_det = T::ONE / det;
        let r0 = b.cross(c) * inv_det;
        let r1 = c.cross(a) * inv_det;
        let r2 = a.cross(b) * inv_det;
        let out = Self::from_cols(r0, r1, r2).transpose();
        if out.cols.iter().all(|c| c.is_finite()) {
            Some(out)
        } else {
            None
        }
    }

    /// Extract the upper-left 3x3 of a 4x4 matrix.
    pub fn from_matrix4(m: &Matrix4<T>) -> Self {
        Self::from_cols(m.cols[0].xyz(), m.cols[1].xyz(), m.cols[2].xyz())
    }
}

impl<T: Scalar> core::ops::Mul<Vector3<T>> for Matrix3<T> {
    type Output = Vector3<T>;
    fn mul(self, v: Vector3<T>) -> Vector3<T> {
        self.cols[0] * v.x + self.cols[1] * v.y + self.cols[2] * v.z
    }
}

impl<T: Scalar> core::ops::Mul for Matrix3<T> {
    type Output = Self;
    fn mul(self, rhs: Self) -> Self {
        self.mul_mat3(rhs)
    }
}

impl<T: Scalar> Matrix4<T> {
    /// Build from column vectors.
    pub const fn from_cols(
        c0: Vector4<T>,
        c1: Vector4<T>,
        c2: Vector4<T>,
        c3: Vector4<T>,
    ) -> Self {
        Self {
            cols: [c0, c1, c2, c3],
        }
    }

    /// Identity matrix.
    pub const fn identity() -> Self {
        Self::from_cols(
            Vector4::new(T::ONE, T::ZERO, T::ZERO, T::ZERO),
            Vector4::new(T::ZERO, T::ONE, T::ZERO, T::ZERO),
            Vector4::new(T::ZERO, T::ZERO, T::ONE, T::ZERO),
            Vector4::new(T::ZERO, T::ZERO, T::ZERO, T::ONE),
        )
    }

    /// Translation matrix.
    pub const fn from_translation(t: Vector3<T>) -> Self {
        Self::from_cols(
            Vector4::new(T::ONE, T::ZERO, T::ZERO, T::ZERO),
            Vector4::new(T::ZERO, T::ONE, T::ZERO, T::ZERO),
            Vector4::new(T::ZERO, T::ZERO, T::ONE, T::ZERO),
            Vector4::new(t.x, t.y, t.z, T::ONE),
        )
    }

    /// Non-uniform scale matrix.
    pub const fn from_scale(s: Vector3<T>) -> Self {
        Self::from_cols(
            Vector4::new(s.x, T::ZERO, T::ZERO, T::ZERO),
            Vector4::new(T::ZERO, s.y, T::ZERO, T::ZERO),
            Vector4::new(T::ZERO, T::ZERO, s.z, T::ZERO),
            Vector4::new(T::ZERO, T::ZERO, T::ZERO, T::ONE),
        )
    }

    /// Compose translation, rotation and scale (`T * R * S`).
    pub fn from_trs(
        translation: Vector3<T>,
        rotation: Quaternion<T>,
        scale: Vector3<T>,
    ) -> Self {
        let r = rotation.to_matrix3();
        let mut out = Self::identity();
        for i in 0..3 {
            let c = r.cols[i];
            let s = [scale.x, scale.y, scale.z][i];
            out.cols[i] = Vector4::new(c.x * s, c.y * s, c.z * s, T::ZERO);
        }
        out.cols[3] =
            Vector4::new(translation.x, translation.y, translation.z, T::ONE);
        out
    }

    /// Matrix product.
    pub fn mul_mat4(self, rhs: Self) -> Self {
        let mut out = Self::identity();
        for i in 0..4 {
            out.cols[i] = self * rhs.cols[i];
        }
        out
    }

    /// Transpose.
    pub fn transpose(self) -> Self {
        let m = self.to_array();
        let mut out = [T::ZERO; 16];
        for r in 0..4 {
            for c in 0..4 {
                out[c * 4 + r] = m[r * 4 + c];
            }
        }
        Self::from_array_row_major(out)
    }

    /// Transform a point (implicit `w = 1`), applying the perspective divide
    /// when `w` is not one.
    pub fn transform_point(self, p: Vector3<T>) -> Vector3<T> {
        let v = self * p.extend(T::ONE);
        v.project().unwrap_or_else(|| v.xyz())
    }

    /// Transform a direction (implicit `w = 0`).
    pub fn transform_vector(self, v: Vector3<T>) -> Vector3<T> {
        (self * v.extend(T::ZERO)).xyz()
    }

    /// Determinant.
    pub fn determinant(self) -> T {
        let m = self.to_array();
        let s0 = m[0] * m[5] - m[4] * m[1];
        let s1 = m[0] * m[6] - m[4] * m[2];
        let s2 = m[0] * m[7] - m[4] * m[3];
        let s3 = m[1] * m[6] - m[5] * m[2];
        let s4 = m[1] * m[7] - m[5] * m[3];
        let s5 = m[2] * m[7] - m[6] * m[3];
        let c5 = m[10] * m[15] - m[14] * m[11];
        let c4 = m[9] * m[15] - m[13] * m[11];
        let c3 = m[9] * m[14] - m[13] * m[10];
        let c2 = m[8] * m[15] - m[12] * m[11];
        let c1 = m[8] * m[14] - m[12] * m[10];
        let c0 = m[8] * m[13] - m[12] * m[9];
        s0 * c5 - s1 * c4 + s2 * c3 + s3 * c2 - s4 * c1 + s5 * c0
    }

    /// Row-major component array.
    pub fn to_array(self) -> [T; 16] {
        let mut out = [T::ZERO; 16];
        for c in 0..4 {
            let col = self.cols[c].to_array();
            for r in 0..4 {
                out[r * 4 + c] = col[r];
            }
        }
        out
    }

    /// Inverse; `None` when the matrix is singular or non-finite.
    pub fn try_inverse(self) -> Option<Self> {
        let m = self.to_array();
        let s0 = m[0] * m[5] - m[4] * m[1];
        let s1 = m[0] * m[6] - m[4] * m[2];
        let s2 = m[0] * m[7] - m[4] * m[3];
        let s3 = m[1] * m[6] - m[5] * m[2];
        let s4 = m[1] * m[7] - m[5] * m[3];
        let s5 = m[2] * m[7] - m[6] * m[3];
        let c5 = m[10] * m[15] - m[14] * m[11];
        let c4 = m[9] * m[15] - m[13] * m[11];
        let c3 = m[9] * m[14] - m[13] * m[10];
        let c2 = m[8] * m[15] - m[12] * m[11];
        let c1 = m[8] * m[14] - m[12] * m[10];
        let c0 = m[8] * m[13] - m[12] * m[9];
        let det = s0 * c5 - s1 * c4 + s2 * c3 + s3 * c2 - s4 * c1 + s5 * c0;
        if !det.is_finite() || det == T::ZERO {
            return None;
        }
        let id = T::ONE / det;
        let mut o = [T::ZERO; 16];
        o[0] = (m[5] * c5 - m[6] * c4 + m[7] * c3) * id;
        o[1] = (-m[1] * c5 + m[2] * c4 - m[3] * c3) * id;
        o[2] = (m[13] * s5 - m[14] * s4 + m[15] * s3) * id;
        o[3] = (-m[9] * s5 + m[10] * s4 - m[11] * s3) * id;
        o[4] = (-m[4] * c5 + m[6] * c2 - m[7] * c1) * id;
        o[5] = (m[0] * c5 - m[2] * c2 + m[3] * c1) * id;
        o[6] = (-m[12] * s5 + m[14] * s2 - m[15] * s1) * id;
        o[7] = (m[8] * s5 - m[10] * s2 + m[11] * s1) * id;
        o[8] = (m[4] * c4 - m[5] * c2 + m[7] * c0) * id;
        o[9] = (-m[0] * c4 + m[1] * c2 - m[3] * c0) * id;
        o[10] = (m[12] * s4 - m[13] * s2 + m[15] * s0) * id;
        o[11] = (-m[8] * s4 + m[9] * s2 - m[11] * s0) * id;
        o[12] = (-m[4] * c3 + m[5] * c1 - m[6] * c0) * id;
        o[13] = (m[0] * c3 - m[1] * c1 + m[2] * c0) * id;
        o[14] = (-m[12] * s3 + m[13] * s1 - m[14] * s0) * id;
        o[15] = (m[8] * s3 - m[9] * s1 + m[10] * s0) * id;
        let out = Self::from_array_row_major(o);
        if out.cols.iter().all(|c| c.is_finite()) {
            Some(out)
        } else {
            None
        }
    }

    /// Build from a row-major array.
    pub fn from_array_row_major(m: [T; 16]) -> Self {
        let col = |c: usize| Vector4::new(m[c], m[4 + c], m[8 + c], m[12 + c]);
        Self::from_cols(col(0), col(1), col(2), col(3))
    }

    /// Right-handed perspective projection with `[0, 1]` depth.
    ///
    /// Returns `None` when the frustum is degenerate.
    pub fn perspective(
        fov_y_radians: T,
        aspect: T,
        near: T,
        far: T,
    ) -> Option<Self> {
        if aspect == T::ZERO
            || near == far
            || near == T::ZERO
            || !fov_y_radians.is_finite()
        {
            return None;
        }
        let f = T::ONE / (fov_y_radians / T::from_f64(2.0)).tan();
        let nf = T::ONE / (near - far);
        Some(Self::from_cols(
            Vector4::new(f / aspect, T::ZERO, T::ZERO, T::ZERO),
            Vector4::new(T::ZERO, f, T::ZERO, T::ZERO),
            Vector4::new(T::ZERO, T::ZERO, far * nf, T::from_f64(-1.0)),
            Vector4::new(T::ZERO, T::ZERO, near * far * nf, T::ZERO),
        ))
    }

    /// Right-handed view matrix looking from `eye` towards `target`.
    ///
    /// Returns `None` when the view direction or up vector is degenerate.
    pub fn look_at(
        eye: Vector3<T>,
        target: Vector3<T>,
        up: Vector3<T>,
    ) -> Option<Self> {
        let f = (target - eye).try_normalize()?;
        let s = f.cross(up).try_normalize()?;
        let u = s.cross(f);
        Some(Self::from_cols(
            Vector4::new(s.x, u.x, -f.x, T::ZERO),
            Vector4::new(s.y, u.y, -f.y, T::ZERO),
            Vector4::new(s.z, u.z, -f.z, T::ZERO),
            Vector4::new(-s.dot(eye), -u.dot(eye), f.dot(eye), T::ONE),
        ))
    }
}

impl<T: Scalar> core::ops::Mul<Vector4<T>> for Matrix4<T> {
    type Output = Vector4<T>;
    fn mul(self, v: Vector4<T>) -> Vector4<T> {
        self.cols[0] * v.x
            + self.cols[1] * v.y
            + self.cols[2] * v.z
            + self.cols[3] * v.w
    }
}

impl<T: Scalar> core::ops::Mul for Matrix4<T> {
    type Output = Self;
    fn mul(self, rhs: Self) -> Self {
        self.mul_mat4(rhs)
    }
}

/// Decomposed affine transform: translation, rotation, uniform-or-not scale.
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Transform<T: Scalar> {
    /// Translation applied last.
    pub translation: Vector3<T>,
    /// Rotation applied after scale.
    pub rotation: Quaternion<T>,
    /// Per-axis scale applied first.
    pub scale: Vector3<T>,
}

impl<T: Scalar> Default for Transform<T> {
    fn default() -> Self {
        Self::identity()
    }
}

impl<T: Scalar> Transform<T> {
    /// The identity transform.
    pub const fn identity() -> Self {
        Self {
            translation: Vector3::new(T::ZERO, T::ZERO, T::ZERO),
            rotation: Quaternion::identity(),
            scale: Vector3::new(T::ONE, T::ONE, T::ONE),
        }
    }

    /// Compose into a 4x4 matrix.
    pub fn to_matrix4(self) -> Matrix4<T> {
        Matrix4::from_trs(self.translation, self.rotation, self.scale)
    }

    /// Apply to a point.
    pub fn transform_point(self, p: Vector3<T>) -> Vector3<T> {
        self.translation + self.rotation.rotate(self.scale * p)
    }

    /// Apply to a direction.
    pub fn transform_vector(self, v: Vector3<T>) -> Vector3<T> {
        self.rotation.rotate(self.scale * v)
    }

    /// Compose: `self` applied after `rhs`.
    pub fn then(self, rhs: Self) -> Self {
        Self {
            translation: self.transform_point(rhs.translation),
            rotation: self.rotation.mul_quat(rhs.rotation),
            scale: self.scale * rhs.scale,
        }
    }
}

/// `f32` 3x3 matrix.
pub type Mat3 = Matrix3<f32>;
/// `f64` 3x3 matrix.
pub type DMat3 = Matrix3<f64>;
/// `f32` 4x4 matrix.
pub type Mat4 = Matrix4<f32>;
/// `f64` 4x4 matrix.
pub type DMat4 = Matrix4<f64>;
/// `f32` affine transform.
pub type DTransform = Transform<f64>;
/// `f32` affine transform.
pub type Transform32 = Transform<f32>;

impl Transform<f64> {
    /// Narrow to `f32` precision.
    pub fn to_f32(self) -> Transform<f32> {
        Transform {
            translation: self.translation.to_f32(),
            rotation: self.rotation.to_f32(),
            scale: self.scale.to_f32(),
        }
    }
}

impl Transform<f32> {
    /// Widen to `f64` precision.
    pub fn to_f64(self) -> Transform<f64> {
        Transform {
            translation: self.translation.to_f64(),
            rotation: self.rotation.to_f64(),
            scale: self.scale.to_f64(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vec::DVec3;

    #[test]
    fn mat3_inverse_roundtrip() {
        let m = DMat3::from_cols(
            DVec3::new(2.0, 0.0, 1.0),
            DVec3::new(1.0, 3.0, 0.0),
            DVec3::new(0.0, 1.0, 4.0),
        );
        let inv = m.try_inverse().expect("invertible");
        let prod = m * inv;
        for i in 0..3 {
            for j in 0..3 {
                let expected = if i == j { 1.0 } else { 0.0 };
                assert!((prod.cols[i].to_array()[j] - expected).abs() < 1e-10);
            }
        }
    }

    #[test]
    fn mat3_singular_is_none() {
        let m = DMat3::from_cols(
            DVec3::new(1.0, 0.0, 0.0),
            DVec3::new(2.0, 0.0, 0.0),
            DVec3::new(0.0, 0.0, 1.0),
        );
        assert!(m.try_inverse().is_none());
    }

    #[test]
    fn mat4_inverse_roundtrip() {
        let m = DMat4::from_trs(
            DVec3::new(1.0, -2.0, 3.0),
            crate::quat::DQuat::from_axis_angle(DVec3::new(0.0, 1.0, 0.0), 0.4),
            DVec3::new(2.0, 0.5, 1.5),
        );
        let inv = m.try_inverse().expect("invertible");
        let prod = m * inv;
        let arr = prod.to_array();
        for (i, value) in arr.iter().enumerate() {
            let expected = if i % 5 == 0 { 1.0 } else { 0.0 };
            assert!((value - expected).abs() < 1e-9, "index {i}");
        }
    }

    #[test]
    fn perspective_rejects_degenerate() {
        assert!(DMat4::perspective(1.0, 0.0, 0.1, 10.0).is_none());
        assert!(DMat4::perspective(1.0, 1.0, 1.0, 1.0).is_none());
        assert!(DMat4::perspective(1.0, 1.0, 0.1, 10.0).is_some());
    }

    #[test]
    fn look_at_rejects_parallel_up() {
        let eye = DVec3::new(0.0, 0.0, 5.0);
        let target = DVec3::new(0.0, 0.0, 0.0);
        assert!(
            DMat4::look_at(eye, target, DVec3::new(0.0, 0.0, 1.0)).is_none()
        );
        let view =
            DMat4::look_at(eye, target, DVec3::new(0.0, 1.0, 0.0)).unwrap();
        let origin = view.transform_point(target);
        assert!((origin.z + 5.0).abs() < 1e-12);
    }

    #[test]
    fn transform_composition_matches_matrix() {
        let a = Transform {
            translation: DVec3::new(1.0, 2.0, 3.0),
            rotation: crate::quat::DQuat::from_axis_angle(
                DVec3::new(1.0, 0.0, 0.0),
                0.3,
            ),
            scale: DVec3::new(2.0, 2.0, 2.0),
        };
        let b = Transform {
            translation: DVec3::new(-1.0, 0.5, 0.0),
            rotation: crate::quat::DQuat::from_axis_angle(
                DVec3::new(0.0, 1.0, 0.0),
                -0.2,
            ),
            scale: DVec3::new(0.5, 1.0, 1.0),
        };
        let p = DVec3::new(0.4, -0.7, 1.1);
        let via_transform = a.then(b).transform_point(p);
        let via_matrix = (a.to_matrix4() * b.to_matrix4()).transform_point(p);
        assert!((via_transform - via_matrix).length() < 1e-12);
    }
}
