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

//! Surface scattering: a small BSDF library in tangent space.
//!
//! The shading frame has the surface normal along `+Z`. All directions are
//! unit vectors in that frame; `wo` points towards the viewer and `wi`
//! towards the light.

use crate::scene::Material;
use montrs_math::{
    DVec2, Rgb, Vec3,
    sampling::{concentric_disk, cosine_hemisphere},
};

/// Result of sampling a BSDF.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SurfaceSample {
    /// Sampled direction.
    pub wi: Vec3,
    /// Probability density of the sample (solid angle).
    pub pdf: f32,
    /// Throughput weight `f * cos / pdf`.
    pub weight: Rgb,
    /// `true` when the lobe is a delta (mirror/glass) and cannot be
    /// combined with next-event estimation.
    pub is_delta: bool,
}

/// Bidirectional scattering distribution function.
pub trait Bsdf {
    /// Scattering function value (without the cosine term).
    fn eval(&self, wo: Vec3, wi: Vec3) -> Rgb;
    /// Sampling density of `wi` given `wo`.
    fn pdf(&self, wo: Vec3, wi: Vec3) -> f32;
    /// Draw a direction and its weight.
    fn sample(&self, wo: Vec3, u: DVec2) -> Option<SurfaceSample>;
    /// `true` when every lobe is a delta distribution.
    fn is_delta(&self) -> bool;
}

/// Schlick's Fresnel approximation.
pub fn fresnel_schlick(cos_theta: f32, f0: Rgb) -> Rgb {
    let m = (1.0 - cos_theta).clamp(0.0, 1.0);
    let m2 = m * m;
    let m5 = m2 * m2 * m;
    Rgb::new(
        f0.r + (1.0 - f0.r) * m5,
        f0.g + (1.0 - f0.g) * m5,
        f0.b + (1.0 - f0.b) * m5,
    )
}

/// Exact dielectric Fresnel reflectance for a ray entering or leaving a
/// medium. `cos_i` is the cosine on the incident side, `eta` the ratio of
/// refractive indices (`n_t / n_i`).
pub fn fresnel_dielectric(cos_i: f32, eta: f32) -> f32 {
    let cos_i = cos_i.clamp(-1.0, 1.0);
    let (cos_i, eta) = if cos_i < 0.0 {
        (-cos_i, 1.0 / eta)
    } else {
        (cos_i, eta)
    };
    let sin_t_sq = eta * eta * (1.0 - cos_i * cos_i);
    if sin_t_sq >= 1.0 {
        return 1.0;
    }
    let cos_t = (1.0 - sin_t_sq).sqrt();
    let r_parl = (eta * cos_i - cos_t) / (eta * cos_i + cos_t);
    let r_perp = (cos_i - eta * cos_t) / (cos_i + eta * cos_t);
    0.5 * (r_parl * r_parl + r_perp * r_perp)
}

/// GGX (Trowbridge-Reitz) normal distribution.
pub fn ggx_d(cos_theta_h: f32, alpha: f32) -> f32 {
    if cos_theta_h <= 0.0 {
        return 0.0;
    }
    let a2 = alpha * alpha;
    let denom = cos_theta_h * cos_theta_h * (a2 - 1.0) + 1.0;
    a2 / (core::f32::consts::PI * denom * denom)
}

/// Smith GGX masking term for one direction.
pub fn ggx_g1(cos_theta: f32, alpha: f32) -> f32 {
    if cos_theta <= 0.0 {
        return 0.0;
    }
    let a2 = alpha * alpha;
    2.0 * cos_theta
        / (cos_theta + (a2 + (1.0 - a2) * cos_theta * cos_theta).sqrt())
}

/// Reflect `v` about the unit normal `n`.
pub fn reflect(v: Vec3, n: Vec3) -> Vec3 {
    n * (2.0 * v.dot(n)) - v
}

/// Refract `v` through the unit normal `n` with relative index `eta`.
/// Returns `None` under total internal reflection.
pub fn refract(v: Vec3, n: Vec3, eta: f32) -> Option<Vec3> {
    let cos_i = v.dot(n);
    let sin_t_sq = eta * eta * (1.0 - cos_i * cos_i);
    if sin_t_sq > 1.0 {
        return None;
    }
    let cos_t = (1.0 - sin_t_sq).sqrt();
    Some(n * (eta * cos_i - cos_t) - v * eta)
}

/// GGX normal distribution with independent roughness along the tangent
/// frame's `x` and `y` axes (anisotropic specular).
pub fn ggx_d_aniso(h: Vec3, alpha_x: f32, alpha_y: f32) -> f32 {
    if h.z <= 0.0 {
        return 0.0;
    }
    let ax = alpha_x.max(1.0e-4);
    let ay = alpha_y.max(1.0e-4);
    let d = (h.x * h.x) / (ax * ax) + (h.y * h.y) / (ay * ay) + h.z * h.z;
    1.0 / (core::f32::consts::PI * ax * ay * d * d)
}

/// Smith GGX masking term for one direction under anisotropic roughness.
pub fn ggx_g1_aniso(v: Vec3, alpha_x: f32, alpha_y: f32) -> f32 {
    if v.z <= 0.0 {
        return 0.0;
    }
    let ax = alpha_x.max(1.0e-4);
    let ay = alpha_y.max(1.0e-4);
    let tan2 = (v.x * v.x * ax * ax + v.y * v.y * ay * ay) / (v.z * v.z);
    let lambda = 0.5 * ((1.0 + tan2).sqrt() - 1.0);
    1.0 / (1.0 + lambda)
}

/// Oren-Nayar qualitative reflectance factor: `1` for a smooth Lambertian
/// surface, flattening towards grazing angles as roughness grows.
pub fn oren_nayar_factor(wo: Vec3, wi: Vec3, roughness: f32) -> f32 {
    let r = roughness.clamp(0.0, 1.0);
    if r <= 1.0e-4 {
        return 1.0;
    }
    let s2 = r * r;
    let a = 1.0 - 0.5 * s2 / (s2 + 0.33);
    let b = 0.45 * s2 / (s2 + 0.09);
    let cos_i = wi.z.max(0.0);
    let cos_o = wo.z.max(0.0);
    let sin_i = (1.0 - cos_i * cos_i).max(0.0).sqrt();
    let sin_o = (1.0 - cos_o * cos_o).max(0.0).sqrt();
    let (sin_alpha, tan_beta) = if cos_i > cos_o {
        (sin_i, sin_o / cos_o.max(1.0e-4))
    } else {
        (sin_o, sin_i / cos_i.max(1.0e-4))
    };
    let lo = (wo.x * wo.x + wo.y * wo.y).sqrt();
    let li = (wi.x * wi.x + wi.y * wi.y).sqrt();
    let ddot = if lo > 1.0e-5 && li > 1.0e-5 {
        ((wo.x * wi.x + wo.y * wi.y) / (lo * li)).max(0.0)
    } else {
        0.0
    };
    (a + b * ddot * sin_alpha * tan_beta).clamp(0.0, 2.0)
}

/// Charlie sheen distribution (Estevez and Kulla) used by the sheen and fuzz
/// lobes: a broad, retro-reflective cloth highlight.
pub fn charlie_d(cos_h: f32, roughness: f32) -> f32 {
    let r = roughness.clamp(0.05, 1.0);
    let sin2 = 1.0 - cos_h.clamp(0.0, 1.0) * cos_h.clamp(0.0, 1.0);
    if sin2 <= 0.0 {
        return 0.0;
    }
    let inv_r = 1.0 / r;
    (2.0 + inv_r) * sin2.powf(0.5 * inv_r) / (2.0 * core::f32::consts::PI)
}

/// Modulate a specular reflectance by a thin-film interference layer.
///
/// `thickness_nm` is the film thickness in nanometres, `film_ior` its index
/// and `cos_theta` the cosine of the angle in the incident medium. The
/// result never exceeds `f0`, so energy stays bounded.
pub fn thin_film_f0(
    f0: Rgb,
    thickness_nm: f32,
    film_ior: f32,
    cos_theta: f32,
) -> Rgb {
    if !(thickness_nm.is_finite() && thickness_nm > 0.0) {
        return f0;
    }
    let n = film_ior.max(1.0);
    let c = cos_theta.clamp(0.0, 1.0);
    let sin2 = (1.0 - c * c).max(0.0);
    let cos_t = (1.0 - sin2 / (n * n)).max(0.0).sqrt();
    let opd = 2.0 * n * thickness_nm * cos_t;
    let channel = |lambda: f32| {
        let phase = core::f32::consts::TAU * opd / lambda;
        let interference = 0.5 + 0.5 * phase.cos();
        0.35 + 0.65 * interference
    };
    Rgb::new(
        f0.r * channel(650.0),
        f0.g * channel(532.0),
        f0.b * channel(450.0),
    )
}

fn mix_rgb(a: Rgb, b: Rgb, t: f32) -> Rgb {
    Rgb::new(
        a.r + (b.r - a.r) * t,
        a.g + (b.g - a.g) * t,
        a.b + (b.b - a.b) * t,
    )
}

/// The standard surface model used by the reference path tracer: Oren-Nayar
/// diffuse, anisotropic GGX specular, a clear coat, sheen and fuzz lobes, a
/// thin-film layer and a smooth dielectric for transmissive materials.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StandardSurface {
    /// Diffuse albedo.
    pub base_color: Rgb,
    /// Perceptual specular roughness.
    pub roughness: f32,
    /// Metalness.
    pub metallic: f32,
    /// Transmission weight.
    pub transmission: f32,
    /// Index of refraction.
    pub ior: f32,
    /// Relative index of refraction for the current side of the surface:
    /// `ior` when entering the medium, `1 / ior` when leaving it.
    pub eta: f32,
    /// Diffuse (Oren-Nayar) roughness.
    pub diffuse_roughness: f32,
    /// Dielectric specular weight.
    pub specular_weight: f32,
    /// Specular tint.
    pub specular_tint: Rgb,
    /// Specular anisotropy.
    pub anisotropy: f32,
    /// Transmission colour.
    pub transmission_color: Rgb,
    /// Thin-wall flag: no refraction, light passes straight through.
    pub thin_walled: bool,
    /// Subsurface weight (approximated by a radius-tinted diffuse lobe).
    pub subsurface_weight: f32,
    /// Per-channel subsurface radius.
    pub subsurface_radius: Vec3,
    /// Coat weight.
    pub coat_weight: f32,
    /// Coat roughness.
    pub coat_roughness: f32,
    /// Coat index of refraction.
    pub coat_ior: f32,
    /// Coat tint.
    pub coat_tint: Rgb,
    /// Sheen weight.
    pub sheen_weight: f32,
    /// Sheen roughness.
    pub sheen_roughness: f32,
    /// Sheen tint.
    pub sheen_tint: Rgb,
    /// Fuzz weight.
    pub fuzz_weight: f32,
    /// Fuzz roughness.
    pub fuzz_roughness: f32,
    /// Thin-film thickness in nanometres (`0` disables it).
    pub thin_film_thickness: f32,
    /// Thin-film index of refraction.
    pub thin_film_ior: f32,
}

impl StandardSurface {
    /// Build from a scene material, assuming the ray enters the medium.
    pub fn from_material(material: &Material) -> Self {
        let ior = if material.ior.is_finite() {
            material.ior.clamp(1.0, 4.0)
        } else {
            1.5
        };
        let unit = |v: f32| {
            if v.is_finite() {
                v.clamp(0.0, 1.0)
            } else {
                0.0
            }
        };
        let coat_ior = if material.coat_ior.is_finite() {
            material.coat_ior.clamp(1.0, 4.0)
        } else {
            1.5
        };
        let film_ior = if material.thin_film_ior.is_finite() {
            material.thin_film_ior.clamp(1.0, 3.0)
        } else {
            1.33
        };
        let thickness = if material.thin_film_thickness.is_finite() {
            material.thin_film_thickness.max(0.0)
        } else {
            0.0
        };
        let radius = |v: Vec3| {
            Vec3::new(
                if v.x.is_finite() { v.x.max(0.0) } else { 1.0 },
                if v.y.is_finite() { v.y.max(0.0) } else { 1.0 },
                if v.z.is_finite() { v.z.max(0.0) } else { 1.0 },
            )
        };
        Self {
            base_color: material.base_color,
            roughness: unit(material.roughness),
            metallic: unit(material.metallic),
            transmission: unit(material.transmission),
            ior,
            eta: ior,
            diffuse_roughness: unit(material.diffuse_roughness),
            specular_weight: unit(material.specular_weight),
            specular_tint: material.specular_tint,
            anisotropy: unit(material.anisotropy),
            transmission_color: material.transmission_color,
            thin_walled: material.thin_walled,
            subsurface_weight: unit(material.subsurface_weight),
            subsurface_radius: radius(material.subsurface_radius),
            coat_weight: unit(material.coat_weight),
            coat_roughness: unit(material.coat_roughness),
            coat_ior,
            coat_tint: material.coat_tint,
            sheen_weight: unit(material.sheen_weight),
            sheen_roughness: unit(material.sheen_roughness),
            sheen_tint: material.sheen_tint,
            fuzz_weight: unit(material.fuzz_weight),
            fuzz_roughness: unit(material.fuzz_roughness),
            thin_film_thickness: thickness,
            thin_film_ior: film_ior,
        }
    }

    /// Set which side of the surface the ray is on: `true` when the ray
    /// enters the medium, `false` when it leaves it.
    pub fn with_side(mut self, entering: bool) -> Self {
        self.eta = if entering { self.ior } else { 1.0 / self.ior };
        self
    }

    /// Isotropic GGX alpha from perceptual roughness.
    pub fn alpha(&self) -> f32 {
        let r = self.roughness.max(0.001);
        r * r
    }

    /// Anisotropic GGX alphas `(alpha_x, alpha_y)` in the tangent frame.
    pub fn alpha_axes(&self) -> (f32, f32) {
        let a = self.alpha();
        let stretch = self.anisotropy.clamp(0.0, 1.0) * 0.9;
        (a * (1.0 + stretch), (a * (1.0 - stretch)).max(1.0e-3))
    }

    /// Geometric-mean alpha used for the specular sampling proposal.
    pub fn alpha_iso(&self) -> f32 {
        let (ax, ay) = self.alpha_axes();
        (ax * ay).sqrt()
    }

    /// GGX alpha of the coat lobe.
    pub fn coat_alpha(&self) -> f32 {
        let r = self.coat_roughness.max(0.001);
        r * r
    }

    /// Specular colour at normal incidence.
    pub fn f0(&self) -> Rgb {
        let n = self.ior.max(1.0);
        let r = (n - 1.0) / (n + 1.0);
        let dielectric = r * r * self.specular_weight;
        let mut fd = Rgb::new(
            self.specular_tint.r * dielectric,
            self.specular_tint.g * dielectric,
            self.specular_tint.b * dielectric,
        );
        if self.thin_film_thickness > 0.0 {
            fd = thin_film_f0(
                fd,
                self.thin_film_thickness,
                self.thin_film_ior,
                1.0,
            );
        }
        mix_rgb(fd, self.base_color, self.metallic)
    }

    /// Coat specular colour at normal incidence.
    pub fn coat_f0(&self) -> Rgb {
        let n = self.coat_ior.max(1.0);
        let r = (n - 1.0) / (n + 1.0);
        let f = r * r;
        Rgb::new(
            self.coat_tint.r * f,
            self.coat_tint.g * f,
            self.coat_tint.b * f,
        )
    }

    fn diffuse_albedo(&self) -> Rgb {
        let k = (1.0 - self.metallic) * (1.0 - self.transmission);
        let mut albedo = self.base_color * k;
        if self.subsurface_weight > 0.0 {
            let m = self
                .subsurface_radius
                .x
                .max(self.subsurface_radius.y)
                .max(self.subsurface_radius.z)
                .max(1.0e-6);
            let bleed = Rgb::new(
                (self.subsurface_radius.x / m).clamp(0.0, 1.0),
                (self.subsurface_radius.y / m).clamp(0.0, 1.0),
                (self.subsurface_radius.z / m).clamp(0.0, 1.0),
            );
            let w = self.subsurface_weight;
            albedo = Rgb::new(
                albedo.r * (1.0 - w + w * bleed.r),
                albedo.g * (1.0 - w + w * bleed.g),
                albedo.b * (1.0 - w + w * bleed.b),
            );
        }
        albedo
    }

    fn is_smooth_dielectric(&self) -> bool {
        self.transmission >= 0.999 && self.roughness <= 0.05
    }

    /// Sampling probabilities of the non-delta lobes: `[diffuse, specular,
    /// coat, sheen]` (the sheen probability also covers fuzz). They sum to
    /// one and give every active lobe a minimum share.
    pub fn lobe_probabilities(&self) -> [f32; 4] {
        const EPS: f32 = 0.005;
        let wd = self.diffuse_albedo().luminance();
        let ws = self.f0().luminance();
        let wc = self.coat_weight * self.coat_f0().luminance();
        let wh = self.sheen_weight * self.sheen_tint.luminance() * 0.5
            + self.fuzz_weight * self.base_color.luminance() * 0.5;
        let d = if wd > 0.0 { wd + EPS } else { 0.0 };
        let s = if ws > 0.0 { ws + EPS } else { 0.0 };
        let c = if self.coat_weight > 0.0 {
            wc + EPS
        } else {
            0.0
        };
        let h = if self.sheen_weight > 0.0 || self.fuzz_weight > 0.0 {
            wh + EPS
        } else {
            0.0
        };
        let total = d + s + c + h;
        if total <= 0.0 {
            return [1.0, 0.0, 0.0, 0.0];
        }
        [d / total, s / total, c / total, h / total]
    }
}

impl Bsdf for StandardSurface {
    fn eval(&self, wo: Vec3, wi: Vec3) -> Rgb {
        if !wo.is_finite() || !wi.is_finite() || wo.z <= 0.0 {
            return Rgb::BLACK;
        }
        if self.is_smooth_dielectric() {
            return Rgb::BLACK;
        }
        if wi.z <= 0.0 {
            return Rgb::BLACK;
        }
        let diffuse = self.diffuse_albedo()
            * (oren_nayar_factor(wo, wi, self.diffuse_roughness)
                / core::f32::consts::PI);
        let Some(h) = (wo + wi).try_normalize() else {
            return diffuse;
        };
        let (ax, ay) = self.alpha_axes();
        let d = ggx_d_aniso(h, ax, ay);
        let g = ggx_g1_aniso(wo, ax, ay) * ggx_g1_aniso(wi, ax, ay);
        let f = fresnel_schlick(wo.dot(h).max(0.0), self.f0());
        let k = d * g / (4.0 * wo.z * wi.z);
        let spec = Rgb::new(f.r * k, f.g * k, f.b * k);

        let mut attenuation = 1.0;
        let mut coat = Rgb::BLACK;
        if self.coat_weight > 0.0 {
            let ac = self.coat_alpha();
            let dc = ggx_d(h.z.max(0.0), ac);
            let gc = ggx_g1(wo.z, ac) * ggx_g1(wi.z, ac);
            let fc = fresnel_schlick(wo.dot(h).max(0.0), self.coat_f0())
                * self.coat_weight;
            let kc = dc * gc / (4.0 * wo.z * wi.z);
            coat = Rgb::new(fc.r * kc, fc.g * kc, fc.b * kc);
            attenuation = (1.0
                - self.coat_weight
                    * fresnel_schlick(wo.z, self.coat_f0()).luminance())
            .max(0.0);
        }

        let base = Rgb::new(
            (diffuse.r + spec.r) * attenuation,
            (diffuse.g + spec.g) * attenuation,
            (diffuse.b + spec.b) * attenuation,
        );
        let mut out =
            Rgb::new(base.r + coat.r, base.g + coat.g, base.b + coat.b);

        if self.sheen_weight > 0.0 || self.fuzz_weight > 0.0 {
            let denom = (4.0 * (wo.z + wi.z - wo.z * wi.z)).max(1.0e-6);
            let v = 1.0 / denom;
            let cos_h = h.z.clamp(0.0, 1.0);
            if self.sheen_weight > 0.0 {
                let s = charlie_d(cos_h, self.sheen_roughness)
                    * v
                    * self.sheen_weight;
                out = Rgb::new(
                    out.r + self.sheen_tint.r * s,
                    out.g + self.sheen_tint.g * s,
                    out.b + self.sheen_tint.b * s,
                );
            }
            if self.fuzz_weight > 0.0 {
                let s = charlie_d(cos_h, self.fuzz_roughness)
                    * v
                    * self.fuzz_weight;
                out = Rgb::new(
                    out.r + self.base_color.r * s,
                    out.g + self.base_color.g * s,
                    out.b + self.base_color.b * s,
                );
            }
        }
        out
    }

    fn pdf(&self, wo: Vec3, wi: Vec3) -> f32 {
        if !wo.is_finite() || !wi.is_finite() || wo.z <= 0.0 || wi.z <= 0.0 {
            return 0.0;
        }
        if self.is_smooth_dielectric() {
            return 0.0;
        }
        let p = self.lobe_probabilities();
        let pdf_diff = wi.z / core::f32::consts::PI;
        let Some(h) = (wo + wi).try_normalize() else {
            return p[0] * pdf_diff + p[3] * pdf_diff;
        };
        let cos_h = h.z.max(0.0);
        let denom = 4.0 * wo.dot(h).abs().max(1.0e-6);
        let pdf_spec = ggx_d(cos_h, self.alpha_iso()) * cos_h / denom;
        let pdf_coat = ggx_d(cos_h, self.coat_alpha()) * cos_h / denom;
        p[0] * pdf_diff + p[1] * pdf_spec + p[2] * pdf_coat + p[3] * pdf_diff
    }

    fn sample(&self, wo: Vec3, u: DVec2) -> Option<SurfaceSample> {
        if !wo.is_finite()
            || wo.z <= 0.0
            || !u.x.is_finite()
            || !u.y.is_finite()
        {
            return None;
        }
        if self.is_smooth_dielectric() {
            let eta = if self.thin_walled { self.ior } else { self.eta };
            let fresnel = fresnel_dielectric(wo.z, eta);
            let coat_f = if self.coat_weight > 0.0 {
                fresnel_dielectric(wo.z, self.coat_ior) * self.coat_weight
            } else {
                0.0
            };
            let reflectance = 1.0 - (1.0 - fresnel) * (1.0 - coat_f);
            if u.x < reflectance as f64 {
                let wi = reflect(wo, Vec3::new(0.0, 0.0, 1.0));
                return Some(SurfaceSample {
                    wi,
                    pdf: 1.0,
                    weight: Rgb::WHITE,
                    is_delta: true,
                });
            }
            let wi = if self.thin_walled {
                Vec3::new(-wo.x, -wo.y, -wo.z)
            } else {
                refract(wo, Vec3::new(0.0, 0.0, 1.0), eta)?
            };
            let tint = Rgb::new(
                self.base_color.r * self.transmission_color.r,
                self.base_color.g * self.transmission_color.g,
                self.base_color.b * self.transmission_color.b,
            );
            let k = 1.0 - coat_f;
            return Some(SurfaceSample {
                wi,
                pdf: 1.0,
                weight: Rgb::new(tint.r * k, tint.g * k, tint.b * k),
                is_delta: true,
            });
        }

        let p = self.lobe_probabilities();
        let alpha = f64::from(self.alpha_iso());
        let ggx_reflect = |u1: f64, u2: f64, alpha: f64| -> Vec3 {
            let u1 = u1.clamp(0.0, 1.0);
            let phi = core::f64::consts::TAU * u2;
            let cos_theta = ((1.0 - u1) / (1.0 + (alpha * alpha - 1.0) * u1))
                .max(0.0)
                .sqrt() as f32;
            let sin_theta = (1.0 - cos_theta * cos_theta).max(0.0).sqrt();
            let h = Vec3::new(
                sin_theta * (phi as f32).cos(),
                sin_theta * (phi as f32).sin(),
                cos_theta,
            );
            reflect(wo, h)
        };
        let cosine_dir = |u1: f64, u2: f64| -> Vec3 {
            let d = cosine_hemisphere(DVec2::new(
                u1.clamp(0.0, 1.0),
                u2.clamp(0.0, 1.0),
            ));
            Vec3::new(d.x as f32, d.y as f32, d.z as f32)
        };
        let p0 = f64::from(p[0]);
        let p1 = f64::from(p[1]);
        let p2 = f64::from(p[2]);
        let p3 = f64::from(p[3]);
        let wi = if u.x < p1 {
            ggx_reflect(u.x / p1.max(1e-9), u.y, alpha)
        } else if u.x < p1 + p2 {
            ggx_reflect(
                (u.x - p1) / p2.max(1e-9),
                u.y,
                f64::from(self.coat_alpha()),
            )
        } else if u.x < p1 + p2 + p3 {
            cosine_dir((u.x - p1 - p2) / p3.max(1e-9), u.y)
        } else {
            cosine_dir((u.x - p1 - p2 - p3) / p0.max(1e-9), u.y)
        };
        if wi.z <= 0.0 || !wi.is_finite() {
            return None;
        }
        let pdf = self.pdf(wo, wi);
        if pdf <= 0.0 || !pdf.is_finite() {
            return None;
        }
        let f = self.eval(wo, wi);
        let weight =
            Rgb::new(f.r * wi.z / pdf, f.g * wi.z / pdf, f.b * wi.z / pdf);
        Some(SurfaceSample {
            wi,
            pdf,
            weight,
            is_delta: false,
        })
    }

    fn is_delta(&self) -> bool {
        self.is_smooth_dielectric()
    }
}

/// Convert a direction from world space into the tangent frame of `normal`.
pub fn to_tangent(direction: Vec3, normal: Vec3) -> Option<Vec3> {
    let (t, b) = orthonormal_basis(normal)?;
    Some(Vec3::new(
        direction.dot(t),
        direction.dot(b),
        direction.dot(normal),
    ))
}

/// Convert a tangent-space direction back into world space.
pub fn to_world(direction: Vec3, normal: Vec3) -> Option<Vec3> {
    let (t, b) = orthonormal_basis(normal)?;
    Some(t * direction.x + b * direction.y + normal * direction.z)
}

/// Duff's orthonormal basis around `n`.
pub fn orthonormal_basis(n: Vec3) -> Option<(Vec3, Vec3)> {
    let n = n.try_normalize()?;
    let sign = if n.z >= 0.0 { 1.0 } else { -1.0 };
    let a = -1.0 / (sign + n.z);
    let b = n.x * n.y * a;
    let t = Vec3::new(1.0 + sign * n.x * n.x * a, sign * b, -sign * n.x);
    let bt = Vec3::new(b, sign + n.y * n.y * a, -n.y);
    Some((t, bt))
}

/// Uniform sample on the unit disk, exposed for lens sampling.
pub fn disk_sample(u: DVec2) -> DVec2 {
    concentric_disk(u)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn up() -> Vec3 {
        Vec3::new(0.0, 0.0, 1.0)
    }

    #[test]
    fn fresnel_endpoints() {
        assert!((fresnel_dielectric(1.0, 1.5) - 0.04).abs() < 1e-3);
        assert_eq!(fresnel_dielectric(0.0, 1.5), 1.0);
        // Total internal reflection.
        assert_eq!(fresnel_dielectric(0.5, 2.0), 1.0);
        let f = fresnel_schlick(1.0, Rgb::new(0.04, 0.04, 0.04));
        assert!((f.r - 0.04).abs() < 1e-6);
        let f = fresnel_schlick(0.0, Rgb::new(0.04, 0.04, 0.04));
        assert!((f.r - 1.0).abs() < 1e-6);
    }

    #[test]
    fn ggx_is_normalised_ish() {
        // Integral of D * cos over the hemisphere is 1; check a coarse
        // midpoint rule over cos(theta).
        let alpha = 0.5;
        let steps = 400;
        let mut acc = 0.0;
        for i in 0..steps {
            let cos_theta = (i as f32 + 0.5) / steps as f32;
            acc += ggx_d(cos_theta, alpha)
                * cos_theta
                * (2.0 * core::f32::consts::PI / steps as f32);
        }
        assert!((acc - 1.0).abs() < 0.05, "D integral was {acc}");
        assert_eq!(ggx_d(0.0, alpha), 0.0);
        assert_eq!(ggx_g1(0.0, alpha), 0.0);
    }

    #[test]
    fn reflect_and_refract() {
        let h = core::f32::consts::FRAC_1_SQRT_2;
        let v = Vec3::new(0.0, -h, h);
        let r = reflect(v, up());
        assert!((r.z - h).abs() < 1e-4);
        let t = refract(v, up(), 1.0 / 1.5).expect("refracts");
        assert!(t.z < 0.0);
        assert!((t.length() - 1.0).abs() < 1e-3);
        assert!(refract(Vec3::new(0.0, 0.99, 0.1), up(), 1.5).is_none());
    }

    #[test]
    fn diffuse_surface_energy_is_bounded() {
        let s = StandardSurface::from_material(&Material::diffuse(Rgb::new(
            0.8, 0.8, 0.8,
        )));
        let wo = Vec3::new(0.0, 0.0, 1.0);
        let sample = s.sample(wo, DVec2::new(0.3, 0.6)).expect("sample");
        assert!(!sample.is_delta);
        assert!(sample.pdf > 0.0);
        for c in [sample.weight.r, sample.weight.g, sample.weight.b] {
            assert!(c > 0.0 && c < 4.0, "weight {c}");
        }
    }

    #[test]
    fn eval_and_pdf_agree_on_upper_hemisphere() {
        let s = StandardSurface::from_material(&Material::metal(
            Rgb::new(1.0, 0.7, 0.3),
            0.3,
        ));
        let wo = Vec3::new(0.3, 0.2, 0.9).try_normalize().unwrap();
        let wi = Vec3::new(-0.2, 0.4, 0.8).try_normalize().unwrap();
        let f = s.eval(wo, wi);
        let pdf = s.pdf(wo, wi);
        assert!(f.r > 0.0 && pdf > 0.0);
        let below = Vec3::new(0.0, 0.0, -1.0);
        assert_eq!(s.eval(wo, below), Rgb::BLACK);
        assert_eq!(s.pdf(wo, below), 0.0);
        assert!(s.sample(wo, DVec2::new(f64::NAN, 0.0)).is_none());
    }

    #[test]
    fn glass_is_delta_and_conserves_energy() {
        let s = StandardSurface::from_material(&Material::dielectric(1.5));
        assert!(s.is_delta());
        let wo = Vec3::new(0.0, 0.0, 1.0);
        let reflected = s.sample(wo, DVec2::new(0.0, 0.5)).expect("reflect");
        assert!(reflected.is_delta);
        assert!(reflected.wi.z > 0.0);
        let transmitted = s.sample(wo, DVec2::new(0.9, 0.5)).expect("refract");
        assert!(transmitted.wi.z < 0.0);
        assert_eq!(s.eval(wo, up()), Rgb::BLACK);
        assert_eq!(s.pdf(wo, up()), 0.0);
    }

    #[test]
    fn tangent_frame_roundtrip() {
        let n = Vec3::new(0.3, -0.5, 0.8).try_normalize().unwrap();
        let d = Vec3::new(0.1, 0.2, 0.9).try_normalize().unwrap();
        let local = to_tangent(d, n).expect("basis");
        let back = to_world(local, n).expect("basis");
        assert!((back - d).length() < 1e-4);
        assert!(to_tangent(d, Vec3::zero()).is_none());
    }

    #[test]
    fn oren_nayar_is_bounded_and_flat_when_smooth() {
        let wo = Vec3::new(0.6, 0.0, 0.8).try_normalize().unwrap();
        let wi = Vec3::new(-0.4, 0.2, 0.89).try_normalize().unwrap();
        assert_eq!(oren_nayar_factor(wo, wi, 0.0), 1.0);
        for rough in [0.25_f32, 0.5, 1.0] {
            let f = oren_nayar_factor(wo, wi, rough);
            assert!(f.is_finite() && (0.0..=2.0).contains(&f), "factor {f}");
        }
        let grazing_wo = Vec3::new(1.0, 0.0, 0.05).try_normalize().unwrap();
        let grazing_wi = Vec3::new(0.0, 1.0, 0.05).try_normalize().unwrap();
        let rough = oren_nayar_factor(grazing_wo, grazing_wi, 1.0);
        assert!((rough - 1.0).abs() > 1e-3, "rough diffuse should differ");
    }

    #[test]
    fn charlie_and_thin_film_behave() {
        assert_eq!(charlie_d(1.0, 0.5), 0.0);
        let mid = charlie_d(0.0, 0.5);
        assert!(mid > 0.0 && mid.is_finite());
        let f0 = Rgb::new(0.04, 0.04, 0.04);
        assert_eq!(thin_film_f0(f0, 0.0, 1.33, 1.0), f0);
        let film = thin_film_f0(f0, 420.0, 1.38, 1.0);
        assert!(film.r <= f0.r && film.g <= f0.g && film.b <= f0.b);
        assert!(
            (film.r - film.g).abs() > 1e-4 || (film.g - film.b).abs() > 1e-4,
            "thin film should tint channels: {film:?}"
        );
    }

    #[test]
    fn anisotropic_ggx_stretches_along_one_axis() {
        let h = Vec3::new(0.7, 0.0, 0.714).try_normalize().unwrap();
        let iso = ggx_d(h.z, 0.25);
        let stretched = ggx_d_aniso(h, 0.45, 0.05);
        assert!(stretched > iso);
        let g_iso = ggx_g1(0.8, 0.25);
        let g_aniso = ggx_g1_aniso(Vec3::new(0.6, 0.0, 0.8), 0.45, 0.05);
        assert!(g_iso.is_finite() && g_aniso.is_finite());
        assert!((0.0..=1.0).contains(&g_aniso));
    }

    #[test]
    fn coat_sheen_and_fuzz_add_reflection() {
        let up = Vec3::new(0.0, 0.0, 1.0);
        let base = Material {
            base_color: Rgb::new(0.7, 0.2, 0.2),
            roughness: 0.25,
            ..Material::default()
        };
        let plain = StandardSurface::from_material(&base);
        let coated = StandardSurface::from_material(&base.with_coat(1.0, 0.05));
        assert!(
            coated.eval(up, up).luminance() > plain.eval(up, up).luminance()
        );
        let fabric = StandardSurface::from_material(&Material::fabric(
            Rgb::new(0.4, 0.2, 0.2),
        ));
        let wo = Vec3::new(0.9, 0.0, 0.435).try_normalize().unwrap();
        let wi = Vec3::new(-0.9, 0.0, 0.435).try_normalize().unwrap();
        let sheen = fabric.eval(wo, wi).luminance();
        let dry = StandardSurface::from_material(&Material::diffuse(Rgb::new(
            0.4, 0.2, 0.2,
        )));
        assert!(sheen > dry.eval(wo, wi).luminance());
        let probs = fabric.lobe_probabilities();
        let sum: f32 = probs.iter().sum();
        assert!((sum - 1.0).abs() < 1e-5, "probabilities sum to {sum}");
        assert!(probs.iter().all(|p| *p >= 0.0));
        assert!(probs[3] > 0.0, "sheen lobe must be sampled");
    }

    #[test]
    fn rich_surface_sampling_is_finite_and_bounded() {
        let material = Material::diffuse(Rgb::new(0.6, 0.45, 0.3))
            .with_diffuse_roughness(0.6)
            .with_sheen(0.5, 0.6, Rgb::new(0.9, 0.8, 0.7))
            .with_fuzz(0.3, 0.5)
            .with_coat(0.8, 0.1)
            .with_anisotropy(0.5)
            .with_subsurface(0.4, Vec3::new(1.0, 0.6, 0.4));
        let s = StandardSurface::from_material(&material);
        let wo = Vec3::new(0.2, 0.1, 0.97).try_normalize().unwrap();
        let mut sampled = [0usize; 4];
        let mut rejected = 0usize;
        for i in 0..400 {
            let u = DVec2::new(
                (i as f64 + 0.5) / 400.0,
                ((i * 37) % 400) as f64 / 400.0,
            );
            let Some(sample) = s.sample(wo, u) else {
                // Microfacet reflections that fall below the horizon are
                // masked; they contribute nothing.
                rejected += 1;
                continue;
            };
            assert!(!sample.is_delta);
            assert!(sample.wi.z > 0.0);
            assert!(sample.pdf > 0.0 && sample.pdf.is_finite());
            assert!(
                sample.weight.r.is_finite()
                    && sample.weight.g.is_finite()
                    && sample.weight.b.is_finite()
            );
            assert!(sample.weight.luminance() < 20.0);
            let f = s.eval(wo, sample.wi);
            assert!(f.luminance().is_finite());
            let recomputed = s.pdf(wo, sample.wi);
            assert!(recomputed > 0.0);
            let probs = s.lobe_probabilities();
            if u.x < f64::from(probs[1]) {
                sampled[1] += 1;
            } else if u.x < f64::from(probs[1] + probs[2]) {
                sampled[2] += 1;
            } else {
                sampled[0] += 1;
            }
        }
        assert!(sampled[1] > 0, "specular lobe was never sampled");
        assert!(sampled[2] > 0, "coat lobe was never sampled");
        assert!(sampled[0] > 0, "diffuse/sheen lobe was never sampled");
        assert!(rejected < 200, "too many masked samples: {rejected}");
    }

    #[test]
    fn thin_walled_glass_passes_light_straight_through() {
        let s = StandardSurface::from_material(&Material::thin_glass(1.5));
        assert!(s.is_delta());
        let wo = Vec3::new(0.3, 0.1, 0.95).try_normalize().unwrap();
        let transmitted =
            s.sample(wo, DVec2::new(0.95, 0.4)).expect("transmit");
        assert!(transmitted.is_delta);
        assert!((transmitted.wi.x + wo.x).abs() < 1e-6);
        assert!((transmitted.wi.y + wo.y).abs() < 1e-6);
        assert!((transmitted.wi.z + wo.z).abs() < 1e-6);
        assert!((transmitted.weight.r - 1.0).abs() < 1e-6);
        let reflected = s.sample(wo, DVec2::new(0.0, 0.5)).expect("reflect");
        assert!(reflected.wi.z > 0.0);
        let tinted = StandardSurface::from_material(&Material {
            transmission_color: Rgb::new(0.5, 0.8, 1.0),
            ..Material::thin_glass(1.5)
        });
        let t = tinted.sample(wo, DVec2::new(0.95, 0.4)).expect("tint");
        assert!((t.weight.r - 0.5).abs() < 1e-5);
        assert!((t.weight.b - 1.0).abs() < 1e-5);
    }

    #[test]
    fn disk_sample_is_inside_unit_disk() {
        for i in 0..64 {
            let u = DVec2::new(i as f64 / 64.0, ((i * 7) % 64) as f64 / 64.0);
            let p = disk_sample(u);
            assert!(p.x * p.x + p.y * p.y <= 1.0 + 1e-12);
        }
    }
}
