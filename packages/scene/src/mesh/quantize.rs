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

//! Attribute quantization for the `.mrsmesh` container.
//!
//! Vertex attributes are stored either as raw 32-bit floats or in a compact
//! quantized form:
//!
//! - positions and UVs are normalised to their own bounds and stored as
//!   `u16` triples / pairs,
//! - normals use an octahedral `i16` encoding,
//! - vertex colours use four `u8` channels.
//!
//! Every codec here is lossless *within its quantisation error* and fully
//! deterministic: identical input always produces identical bytes.

use crate::mesh::Bounds;
use montrs_math::{Rgb, Rgba, Vec2, Vec3};
use serde::{Deserialize, Serialize};

/// Largest value of a normalised `u16` quantisation step.
pub const QUANT_MAX: f32 = 65_535.0;

/// Largest magnitude of an octahedral `i16` coordinate.
pub const OCTAHEDRAL_MAX: f32 = 32_767.0;

/// Errors produced by the quantization codecs.
#[derive(Clone, Debug, PartialEq, thiserror::Error)]
pub enum QuantizeError {
    /// The input is empty or holds a non-finite value.
    #[error("cannot quantize `{attribute}`: input is empty or not finite")]
    InvalidInput {
        /// Attribute name.
        attribute: &'static str,
    },
    /// A quantized stream does not hold a whole number of elements.
    #[error(
        "quantized `{attribute}` stream holds {found} values, not a multiple \
         of {stride}"
    )]
    BadLength {
        /// Attribute name.
        attribute: &'static str,
        /// Values per element.
        stride: usize,
        /// Values found.
        found: usize,
    },
}

fn check_input(
    attribute: &'static str,
    values: &[Vec3],
) -> Result<Bounds, QuantizeError> {
    Bounds::from_positions(values)
        .ok_or(QuantizeError::InvalidInput { attribute })
}

/// A `Vec3` attribute normalised to its own bounds and stored as `u16`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct QuantizedVec3 {
    /// Lower bound of the encoding.
    pub min: Vec3,
    /// Extent of the encoding on each axis.
    pub extent: Vec3,
    /// Three `u16` values per element.
    pub data: Vec<u16>,
}

impl QuantizedVec3 {
    /// Quantize `values`.
    pub fn encode(
        attribute: &'static str,
        values: &[Vec3],
    ) -> Result<Self, QuantizeError> {
        let bounds = check_input(attribute, values)?;
        let extent = bounds.max - bounds.min;
        let quantize = |value: f32, min: f32, axis_extent: f32| {
            if axis_extent > 0.0 {
                quantize_unit((value - min) / axis_extent)
            } else {
                0
            }
        };
        let data = values
            .iter()
            .flat_map(|value| {
                [
                    quantize(value.x, bounds.min.x, extent.x),
                    quantize(value.y, bounds.min.y, extent.y),
                    quantize(value.z, bounds.min.z, extent.z),
                ]
            })
            .collect();
        Ok(Self {
            min: bounds.min,
            extent,
            data,
        })
    }

    /// Number of stored elements.
    pub fn len(&self) -> usize {
        self.data.len() / 3
    }

    /// `true` when nothing is stored.
    pub fn is_empty(&self) -> bool {
        self.data.is_empty()
    }

    /// Decode back to `Vec3` values.
    pub fn decode(
        &self,
        attribute: &'static str,
    ) -> Result<Vec<Vec3>, QuantizeError> {
        if !self.data.len().is_multiple_of(3) {
            return Err(QuantizeError::BadLength {
                attribute,
                stride: 3,
                found: self.data.len(),
            });
        }
        Ok(self
            .data
            .chunks_exact(3)
            .map(|chunk| {
                Vec3::new(
                    self.min.x
                        + f32::from(chunk[0]) / QUANT_MAX * self.extent.x,
                    self.min.y
                        + f32::from(chunk[1]) / QUANT_MAX * self.extent.y,
                    self.min.z
                        + f32::from(chunk[2]) / QUANT_MAX * self.extent.z,
                )
            })
            .collect())
    }
}

fn quantize_unit(value: f32) -> u16 {
    if !value.is_finite() {
        return 0;
    }
    (value.clamp(0.0, 1.0) * QUANT_MAX).round() as u16
}

/// A `Vec2` attribute normalised to its own bounds and stored as `u16`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct QuantizedVec2 {
    /// Lower bound of the encoding.
    pub min: Vec2,
    /// Extent of the encoding on each axis.
    pub extent: Vec2,
    /// Two `u16` values per element.
    pub data: Vec<u16>,
}

impl QuantizedVec2 {
    /// Quantize `values`.
    pub fn encode(
        attribute: &'static str,
        values: &[Vec2],
    ) -> Result<Self, QuantizeError> {
        let first = values
            .first()
            .copied()
            .filter(|value| value.is_finite())
            .ok_or(QuantizeError::InvalidInput { attribute })?;
        let mut min = first;
        let mut max = first;
        for value in values {
            if !value.is_finite() {
                return Err(QuantizeError::InvalidInput { attribute });
            }
            min = min.min_components(*value);
            max = max.max_components(*value);
        }
        let extent = max - min;
        let data = values
            .iter()
            .flat_map(|value| {
                [
                    quantize_unit(if extent.x > 0.0 {
                        (value.x - min.x) / extent.x
                    } else {
                        0.0
                    }),
                    quantize_unit(if extent.y > 0.0 {
                        (value.y - min.y) / extent.y
                    } else {
                        0.0
                    }),
                ]
            })
            .collect();
        Ok(Self { min, extent, data })
    }

    /// Number of stored elements.
    pub fn len(&self) -> usize {
        self.data.len() / 2
    }

    /// `true` when nothing is stored.
    pub fn is_empty(&self) -> bool {
        self.data.is_empty()
    }

    /// Decode back to `Vec2` values.
    pub fn decode(
        &self,
        attribute: &'static str,
    ) -> Result<Vec<Vec2>, QuantizeError> {
        if !self.data.len().is_multiple_of(2) {
            return Err(QuantizeError::BadLength {
                attribute,
                stride: 2,
                found: self.data.len(),
            });
        }
        Ok(self
            .data
            .chunks_exact(2)
            .map(|chunk| {
                Vec2::new(
                    self.min.x
                        + f32::from(chunk[0]) / QUANT_MAX * self.extent.x,
                    self.min.y
                        + f32::from(chunk[1]) / QUANT_MAX * self.extent.y,
                )
            })
            .collect())
    }
}

/// Normals encoded on an octahedral lattice, two `i16` values per normal.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct OctahedralNormals {
    /// Two `i16` coordinates per normal.
    pub data: Vec<i16>,
}

fn sign_not_zero(value: f32) -> f32 {
    if value < 0.0 { -1.0 } else { 1.0 }
}

impl OctahedralNormals {
    /// Encode `normals`; a zero normal encodes to the reserved sentinel
    /// `[i16::MIN, i16::MIN]`.
    pub fn encode(normals: &[Vec3]) -> Self {
        let data = normals
            .iter()
            .flat_map(|normal| {
                let Some(unit) = normal.try_normalize() else {
                    return [i16::MIN, i16::MIN];
                };
                let l1 = unit.x.abs() + unit.y.abs() + unit.z.abs();
                let (mut x, mut y) = (unit.x / l1, unit.y / l1);
                if unit.z < 0.0 {
                    let (ox, oy) = (
                        (1.0 - y.abs()) * sign_not_zero(x),
                        (1.0 - x.abs()) * sign_not_zero(y),
                    );
                    x = ox;
                    y = oy;
                }
                [
                    (x * OCTAHEDRAL_MAX)
                        .round()
                        .clamp(-OCTAHEDRAL_MAX, OCTAHEDRAL_MAX)
                        as i16,
                    (y * OCTAHEDRAL_MAX)
                        .round()
                        .clamp(-OCTAHEDRAL_MAX, OCTAHEDRAL_MAX)
                        as i16,
                ]
            })
            .collect();
        Self { data }
    }

    /// Number of stored normals.
    pub fn len(&self) -> usize {
        self.data.len() / 2
    }

    /// `true` when nothing is stored.
    pub fn is_empty(&self) -> bool {
        self.data.is_empty()
    }

    /// Decode back to unit normals (a zero normal stays zero).
    pub fn decode(&self) -> Result<Vec<Vec3>, QuantizeError> {
        if !self.data.len().is_multiple_of(2) {
            return Err(QuantizeError::BadLength {
                attribute: "normals",
                stride: 2,
                found: self.data.len(),
            });
        }
        Ok(self
            .data
            .chunks_exact(2)
            .map(|chunk| {
                if chunk[0] == i16::MIN && chunk[1] == i16::MIN {
                    return Vec3::zero();
                }
                let x = f32::from(chunk[0]) / OCTAHEDRAL_MAX;
                let y = f32::from(chunk[1]) / OCTAHEDRAL_MAX;
                let z = 1.0 - x.abs() - y.abs();
                let (vx, vy) = if z < 0.0 {
                    (
                        (1.0 - y.abs()) * sign_not_zero(x),
                        (1.0 - x.abs()) * sign_not_zero(y),
                    )
                } else {
                    (x, y)
                };
                Vec3::new(vx, vy, z).normalize_or_zero()
            })
            .collect())
    }
}

/// Vertex colours stored as four `u8` channels.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct QuantizedColors {
    /// Four `u8` channels per colour.
    pub data: Vec<u8>,
}

impl QuantizedColors {
    /// Encode `colors`, clamping every channel to `[0, 1]`.
    pub fn encode(colors: &[Rgba]) -> Self {
        let to_byte = |value: f32| {
            if value.is_finite() {
                (value.clamp(0.0, 1.0) * 255.0).round() as u8
            } else {
                0
            }
        };
        let data = colors
            .iter()
            .flat_map(|color| {
                [
                    to_byte(color.r),
                    to_byte(color.g),
                    to_byte(color.b),
                    to_byte(color.a),
                ]
            })
            .collect();
        Self { data }
    }

    /// Number of stored colours.
    pub fn len(&self) -> usize {
        self.data.len() / 4
    }

    /// `true` when nothing is stored.
    pub fn is_empty(&self) -> bool {
        self.data.is_empty()
    }

    /// Decode back to colours.
    pub fn decode(&self) -> Result<Vec<Rgba>, QuantizeError> {
        if !self.data.len().is_multiple_of(4) {
            return Err(QuantizeError::BadLength {
                attribute: "colors",
                stride: 4,
                found: self.data.len(),
            });
        }
        Ok(self
            .data
            .chunks_exact(4)
            .map(|chunk| {
                Rgba::new(
                    f32::from(chunk[0]) / 255.0,
                    f32::from(chunk[1]) / 255.0,
                    f32::from(chunk[2]) / 255.0,
                    f32::from(chunk[3]) / 255.0,
                )
            })
            .collect())
    }
}

/// Convert an 8-bit grey value to a linear-light [`Rgb`] triple.
pub fn grey_to_rgb(value: u8) -> Rgb {
    let v = f32::from(value) / 255.0;
    Rgb::new(v, v, v)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vec3_quantization_roundtrips_within_error() {
        let values = vec![
            Vec3::new(-1.0, 0.0, 2.0),
            Vec3::new(1.0, 4.0, -2.0),
            Vec3::new(0.25, 0.5, 0.75),
        ];
        let quantized = QuantizedVec3::encode("positions", &values).unwrap();
        assert_eq!(quantized.len(), 3);
        let decoded = quantized.decode("positions").unwrap();
        for (original, back) in values.iter().zip(&decoded) {
            assert!(
                (*original - *back).length() < 1e-4,
                "{original:?} {back:?}"
            );
        }
        assert!(QuantizedVec3::encode("positions", &[]).is_err());
        assert!(
            QuantizedVec3::encode(
                "positions",
                &[Vec3::new(f32::NAN, 0.0, 0.0)]
            )
            .is_err()
        );
    }

    #[test]
    fn degenerate_extent_encodes_without_division_by_zero() {
        let values = vec![Vec3::new(2.0, 2.0, 2.0); 4];
        let quantized = QuantizedVec3::encode("positions", &values).unwrap();
        let decoded = quantized.decode("positions").unwrap();
        for value in decoded {
            assert!((value.x - 2.0).abs() < 1e-6);
        }
    }

    #[test]
    fn vec2_quantization_roundtrips() {
        let values = vec![Vec2::new(0.0, 0.0), Vec2::new(2.0, -1.0)];
        let quantized = QuantizedVec2::encode("uvs", &values).unwrap();
        assert_eq!(quantized.len(), 2);
        let decoded = quantized.decode("uvs").unwrap();
        assert!((decoded[1].x - 2.0).abs() < 1e-4);
        assert!((decoded[1].y + 1.0).abs() < 1e-4);
        assert!(QuantizedVec2::encode("uvs", &[]).is_err());
    }

    #[test]
    fn octahedral_normals_roundtrip() {
        let normals = vec![
            Vec3::new(0.0, 0.0, 1.0),
            Vec3::new(1.0, 0.0, 0.0),
            Vec3::new(0.0, 1.0, 0.0),
            Vec3::new(0.0, 0.0, -1.0),
            Vec3::new(1.0, 1.0, 1.0),
            Vec3::new(-1.0, 0.5, -0.25),
        ];
        let encoded = OctahedralNormals::encode(&normals);
        assert_eq!(encoded.len(), normals.len());
        let decoded = encoded.decode().unwrap();
        for (original, back) in normals.iter().zip(&decoded) {
            let original = original.try_normalize().unwrap();
            assert!(
                (original - *back).length() < 1e-3,
                "{original:?} {back:?}"
            );
        }
        let zero = OctahedralNormals::encode(&[Vec3::zero()]);
        assert_eq!(zero.decode().unwrap(), vec![Vec3::zero()]);
    }

    #[test]
    fn colors_roundtrip_and_clamp() {
        let colors = vec![
            Rgba::new(0.0, 0.5, 1.0, 1.0),
            Rgba::new(2.0, -1.0, f32::NAN, 0.0),
        ];
        let quantized = QuantizedColors::encode(&colors);
        assert_eq!(quantized.len(), 2);
        let decoded = quantized.decode().unwrap();
        assert!((decoded[0].g - 0.5).abs() < 0.01);
        assert_eq!(decoded[1].r, 1.0);
        assert_eq!(decoded[1].g, 0.0);
        assert_eq!(decoded[1].b, 0.0);
    }

    #[test]
    fn malformed_streams_are_rejected() {
        let mut quantized =
            QuantizedVec3::encode("positions", &[Vec3::new(0.0, 0.0, 0.0)])
                .unwrap();
        quantized.data.push(0);
        assert!(matches!(
            quantized.decode("positions"),
            Err(QuantizeError::BadLength { stride: 3, .. })
        ));
        let mut normals =
            OctahedralNormals::encode(&[Vec3::new(0.0, 0.0, 1.0)]);
        normals.data.push(0);
        assert!(normals.decode().is_err());
        let mut colors =
            QuantizedColors::encode(&[Rgba::new(0.0, 0.0, 0.0, 1.0)]);
        colors.data.push(0);
        assert!(colors.decode().is_err());
    }

    #[test]
    fn grey_helper_scales_to_unit_range() {
        assert_eq!(grey_to_rgb(0), Rgb::BLACK);
        assert_eq!(grey_to_rgb(255), Rgb::WHITE);
    }
}
