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

//! Execution modes, backends and quality tiers.

/// Where the engine runs.
#[derive(
    Clone,
    Copy,
    Debug,
    PartialEq,
    Eq,
    Hash,
    serde::Serialize,
    serde::Deserialize,
)]
pub enum Mode {
    /// In the browser: WASM + WebGPU (WebGL2 fallback).
    Browser,
    /// Natively: wgpu on Vulkan / Metal / DX12.
    Native,
    /// Native does the expensive work, the browser displays it (baked
    /// artifacts and/or a live render stream).
    Hybrid,
}

impl Mode {
    /// Human-readable name.
    pub fn as_str(self) -> &'static str {
        match self {
            Mode::Browser => "browser",
            Mode::Native => "native",
            Mode::Hybrid => "hybrid",
        }
    }

    /// Parse from a configuration string.
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "browser" | "web" | "wasm" => Some(Mode::Browser),
            "native" | "desktop" => Some(Mode::Native),
            "hybrid" | "bake" => Some(Mode::Hybrid),
            _ => None,
        }
    }

    /// Whether the mode can run progressive path tracing locally.
    pub fn can_pathtrace_locally(self) -> bool {
        matches!(self, Mode::Browser | Mode::Native)
    }
}

/// Concrete backend implementation behind a [`Mode`].
#[derive(
    Clone,
    Copy,
    Debug,
    PartialEq,
    Eq,
    Hash,
    serde::Serialize,
    serde::Deserialize,
)]
pub enum Backend {
    /// wgpu on a native graphics API.
    WgpuNative,
    /// wgpu on the WebGPU API.
    WebGpu,
    /// A WebGL2 fallback path.
    WebGl,
    /// The always-available, exact CPU reference.
    CpuReference,
}

impl Backend {
    /// Stable identifier used in logs, errors and artifacts.
    pub fn as_str(self) -> &'static str {
        match self {
            Backend::WgpuNative => "wgpu-native",
            Backend::WebGpu => "webgpu",
            Backend::WebGl => "webgl",
            Backend::CpuReference => "cpu-reference",
        }
    }

    /// `true` when the backend can run compute shaders.
    pub fn supports_compute(self) -> bool {
        matches!(self, Backend::WgpuNative | Backend::WebGpu)
    }

    /// `true` when the backend is bit-deterministic across machines.
    pub fn is_deterministic(self) -> bool {
        matches!(self, Backend::CpuReference)
    }
}

/// Quality tier: what a device can afford.
#[derive(
    Clone,
    Copy,
    Debug,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    serde::Serialize,
    serde::Deserialize,
)]
pub enum QualityTier {
    /// Integrated graphics, phones.
    Low,
    /// Default for laptops.
    Medium,
    /// Discrete GPUs.
    High,
    /// Offline / hero renders.
    Ultra,
}

impl QualityTier {
    /// Stable identifier.
    pub fn as_str(self) -> &'static str {
        match self {
            QualityTier::Low => "low",
            QualityTier::Medium => "medium",
            QualityTier::High => "high",
            QualityTier::Ultra => "ultra",
        }
    }

    /// Parse from a configuration string.
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "low" => Some(QualityTier::Low),
            "medium" | "med" => Some(QualityTier::Medium),
            "high" => Some(QualityTier::High),
            "ultra" => Some(QualityTier::Ultra),
            _ => None,
        }
    }

    /// Longest edge of the internal render target, in pixels.
    pub fn target_long_edge(self) -> usize {
        match self {
            QualityTier::Low => 640,
            QualityTier::Medium => 1280,
            QualityTier::High => 1920,
            QualityTier::Ultra => 3840,
        }
    }

    /// Samples per pixel a progressive render aims for before denoising.
    pub fn target_samples_per_pixel(self) -> u32 {
        match self {
            QualityTier::Low => 32,
            QualityTier::Medium => 128,
            QualityTier::High => 512,
            QualityTier::Ultra => 4096,
        }
    }

    /// Maximum ray depth.
    pub fn max_bounces(self) -> u32 {
        match self {
            QualityTier::Low => 3,
            QualityTier::Medium => 5,
            QualityTier::High => 8,
            QualityTier::Ultra => 16,
        }
    }

    /// Milliseconds of GPU work per frame slice, to stay under watchdogs.
    pub fn frame_budget_ms(self) -> u32 {
        match self {
            QualityTier::Low => 8,
            QualityTier::Medium => 12,
            QualityTier::High => 16,
            QualityTier::Ultra => 33,
        }
    }

    /// Pick a tier from a coarse device score in `[0, 1]`.
    pub fn from_score(score: f32) -> Self {
        if !score.is_finite() {
            return QualityTier::Medium;
        }
        if score < 0.25 {
            QualityTier::Low
        } else if score < 0.6 {
            QualityTier::Medium
        } else if score < 0.9 {
            QualityTier::High
        } else {
            QualityTier::Ultra
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mode_roundtrip() {
        for mode in [Mode::Browser, Mode::Native, Mode::Hybrid] {
            assert_eq!(Mode::parse(mode.as_str()), Some(mode));
        }
        assert_eq!(Mode::parse(" WEB "), Some(Mode::Browser));
        assert_eq!(Mode::parse("nonsense"), None);
        assert!(Mode::Native.can_pathtrace_locally());
        assert!(!Mode::Hybrid.can_pathtrace_locally());
    }

    #[test]
    fn backend_capabilities() {
        assert!(Backend::WebGpu.supports_compute());
        assert!(!Backend::WebGl.supports_compute());
        assert!(Backend::CpuReference.is_deterministic());
        assert!(!Backend::WgpuNative.is_deterministic());
        assert_eq!(Backend::CpuReference.as_str(), "cpu-reference");
    }

    #[test]
    fn tiers_scale_monotonically() {
        let tiers = [
            QualityTier::Low,
            QualityTier::Medium,
            QualityTier::High,
            QualityTier::Ultra,
        ];
        for pair in tiers.windows(2) {
            assert!(pair[0].target_long_edge() < pair[1].target_long_edge());
            assert!(
                pair[0].target_samples_per_pixel()
                    < pair[1].target_samples_per_pixel()
            );
            assert!(pair[0].max_bounces() < pair[1].max_bounces());
            assert!(pair[0].frame_budget_ms() <= pair[1].frame_budget_ms());
        }
        assert_eq!(QualityTier::parse("HIGH"), Some(QualityTier::High));
        assert_eq!(QualityTier::parse("nope"), None);
    }

    #[test]
    fn score_mapping_handles_nan() {
        assert_eq!(QualityTier::from_score(f32::NAN), QualityTier::Medium);
        assert_eq!(QualityTier::from_score(0.0), QualityTier::Low);
        assert_eq!(QualityTier::from_score(0.5), QualityTier::Medium);
        assert_eq!(QualityTier::from_score(0.8), QualityTier::High);
        assert_eq!(QualityTier::from_score(1.0), QualityTier::Ultra);
    }
}
