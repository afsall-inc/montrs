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

//! WGSL shader sources for the GPU backends.
//!
//! The shaders mirror the CPU reference implementation in
//! [`crate::pathtrace`] and [`crate::surface`]: the same material model, the
//! same BSDF sampling, the same light types and the same per-pixel,
//! per-sample seeding. That is what lets a GPU frame be compared against the
//! CPU reference with a tolerance instead of a different algorithm.
//!
//! Sources are plain strings so they can be inspected, tested and shipped
//! without a GPU. The struct layouts they use are defined in [`crate::layout`]
//! and must stay in sync — the tests below check the binding numbers and
//! entry points the Rust side relies on.

/// Shared structs, BSDF and sampling helpers.
pub const COMMON_WGSL: &str = r#"
const PI: f32 = 3.14159265358979;

struct GpuMaterial {
  base_color: vec4<f32>,
  params: vec4<f32>,
  emission: vec4<f32>,
  specular: vec4<f32>,
  coat: vec4<f32>,
  coat_tint: vec4<f32>,
  sheen: vec4<f32>,
  sheen_tint: vec4<f32>,
  transmission: vec4<f32>,
  flags: vec4<f32>,
};

fn default_material() -> GpuMaterial {
  return GpuMaterial(
    vec4<f32>(0.8, 0.8, 0.8, 0.5),
    vec4<f32>(0.0, 0.0, 1.5, 1.0),
    vec4<f32>(0.0, 0.0, 0.0, 0.0),
    vec4<f32>(1.0, 1.0, 1.0, 0.0),
    vec4<f32>(0.0, 0.1, 1.5, 0.0),
    vec4<f32>(1.0, 1.0, 1.0, 1.33),
    vec4<f32>(0.0, 0.5, 0.0, 0.5),
    vec4<f32>(1.0, 1.0, 1.0, 0.0),
    vec4<f32>(1.0, 1.0, 1.0, 0.0),
    vec4<f32>(0.0, 1.0, 1.0, 1.0)
  );
}

struct GpuLight {
  kind: vec4<u32>,
  position: vec4<f32>,
  radiance: vec4<f32>,
  direction: vec4<f32>,
  u_axis: vec4<f32>,
  v_axis: vec4<f32>,
};

var<private> rng_state: u32 = 0u;

fn hash_mix(h: u32, value: u32) -> u32 {
  let mixed = h ^ (value * 0xD6E8FEB8u);
  return ((mixed << 27u) | (mixed >> 5u)) * 0x165667B1u;
}

fn seed_rng(pixel: u32, sample: u32, seed: u32) {
  var h = 0x9E3779B9u;
  h = hash_mix(h, pixel);
  h = hash_mix(h, sample);
  h = hash_mix(h, seed);
  rng_state = h ^ (h >> 31u);
}

fn rand_u32() -> u32 {
  rng_state = rng_state * 747796405u + 2891336453u;
  let word = ((rng_state >> ((rng_state >> 28u) + 4u)) ^ rng_state) * 277803737u;
  return (word >> 22u) ^ word;
}

fn rand() -> f32 {
  return f32(rand_u32() >> 8u) * (1.0 / 16777216.0);
}

fn luminance(c: vec3<f32>) -> f32 {
  return dot(c, vec3<f32>(0.2126, 0.7152, 0.0722));
}

fn orthonormal_basis(n: vec3<f32>) -> array<vec3<f32>, 2> {
  let sign = select(-1.0, 1.0, n.z >= 0.0);
  let a = -1.0 / (sign + n.z);
  let b = n.x * n.y * a;
  let t = vec3<f32>(1.0 + sign * n.x * n.x * a, sign * b, -sign * n.x);
  let bt = vec3<f32>(b, sign + n.y * n.y * a, -n.y);
  return array<vec3<f32>, 2>(t, bt);
}

fn to_tangent(d: vec3<f32>, n: vec3<f32>) -> vec3<f32> {
  let basis = orthonormal_basis(n);
  return vec3<f32>(dot(d, basis[0]), dot(d, basis[1]), dot(d, n));
}

fn to_world(d: vec3<f32>, n: vec3<f32>) -> vec3<f32> {
  let basis = orthonormal_basis(n);
  return basis[0] * d.x + basis[1] * d.y + n * d.z;
}

fn concentric_disk(u: vec2<f32>) -> vec2<f32> {
  let offset = 2.0 * u - vec2<f32>(1.0, 1.0);
  if (offset.x == 0.0 && offset.y == 0.0) {
    return vec2<f32>(0.0, 0.0);
  }
  var r = 0.0;
  var theta = 0.0;
  if (abs(offset.x) > abs(offset.y)) {
    r = offset.x;
    theta = (PI / 4.0) * (offset.y / offset.x);
  } else {
    r = offset.y;
    theta = (PI / 2.0) - (PI / 4.0) * (offset.x / offset.y);
  }
  return r * vec2<f32>(cos(theta), sin(theta));
}

fn fresnel_schlick(cos_theta: f32, f0: vec3<f32>) -> vec3<f32> {
  let m = clamp(1.0 - cos_theta, 0.0, 1.0);
  let m2 = m * m;
  let m5 = m2 * m2 * m;
  return f0 + (vec3<f32>(1.0, 1.0, 1.0) - f0) * m5;
}

fn fresnel_dielectric(cos_i: f32, eta: f32) -> f32 {
  let c = clamp(cos_i, 0.0, 1.0);
  let sin_t_sq = eta * eta * (1.0 - c * c);
  if (sin_t_sq >= 1.0) {
    return 1.0;
  }
  let cos_t = sqrt(1.0 - sin_t_sq);
  let r_parl = (eta * c - cos_t) / (eta * c + cos_t);
  let r_perp = (c - eta * cos_t) / (c + eta * cos_t);
  return 0.5 * (r_parl * r_parl + r_perp * r_perp);
}

fn ggx_d(cos_theta_h: f32, alpha: f32) -> f32 {
  if (cos_theta_h <= 0.0) {
    return 0.0;
  }
  let a2 = alpha * alpha;
  let denom = cos_theta_h * cos_theta_h * (a2 - 1.0) + 1.0;
  return a2 / (PI * denom * denom);
}

fn ggx_g1(cos_theta: f32, alpha: f32) -> f32 {
  if (cos_theta <= 0.0) {
    return 0.0;
  }
  let a2 = alpha * alpha;
  return 2.0 * cos_theta / (cos_theta + sqrt(a2 + (1.0 - a2) * cos_theta * cos_theta));
}

fn material_alpha(m: GpuMaterial) -> f32 {
  let r = max(m.base_color.w, 0.001);
  return r * r;
}

fn material_alpha_axes(m: GpuMaterial) -> vec2<f32> {
  let a = material_alpha(m);
  let stretch = clamp(m.specular.w, 0.0, 1.0) * 0.9;
  return vec2<f32>(a * (1.0 + stretch), max(a * (1.0 - stretch), 1e-3));
}

fn material_alpha_iso(m: GpuMaterial) -> f32 {
  let a = material_alpha_axes(m);
  return sqrt(a.x * a.y);
}

fn coat_alpha(m: GpuMaterial) -> f32 {
  let r = max(m.coat.y, 0.001);
  return r * r;
}

fn thin_film_f0(f0: vec3<f32>, thickness_nm: f32, film_ior: f32, cos_theta: f32) -> vec3<f32> {
  if (thickness_nm <= 0.0) {
    return f0;
  }
  let n = max(film_ior, 1.0);
  let c = clamp(cos_theta, 0.0, 1.0);
  let sin2 = max(1.0 - c * c, 0.0);
  let cos_t = sqrt(max(1.0 - sin2 / (n * n), 0.0));
  let opd = 2.0 * n * thickness_nm * cos_t;
  let r = 0.35 + 0.65 * (0.5 + 0.5 * cos(6.283185307179586 * opd / 650.0));
  let g = 0.35 + 0.65 * (0.5 + 0.5 * cos(6.283185307179586 * opd / 532.0));
  let b = 0.35 + 0.65 * (0.5 + 0.5 * cos(6.283185307179586 * opd / 450.0));
  return f0 * vec3<f32>(r, g, b);
}

fn material_f0(m: GpuMaterial) -> vec3<f32> {
  let n = max(m.params.z, 1.0);
  let r = (n - 1.0) / (n + 1.0);
  let dielectric = r * r * m.params.w;
  var fd = m.specular.xyz * dielectric;
  if (m.coat.w > 0.0) {
    fd = thin_film_f0(fd, m.coat.w, m.coat_tint.w, 1.0);
  }
  return mix(fd, m.base_color.xyz, m.params.x);
}

fn coat_f0(m: GpuMaterial) -> vec3<f32> {
  let n = max(m.coat.z, 1.0);
  let r = (n - 1.0) / (n + 1.0);
  return m.coat_tint.xyz * (r * r);
}

fn diffuse_albedo(m: GpuMaterial) -> vec3<f32> {
  let k = (1.0 - m.params.x) * (1.0 - m.params.y);
  var albedo = m.base_color.xyz * k;
  let sw = m.sheen_tint.w;
  if (sw > 0.0) {
    let rad = m.flags.yzw;
    let mx = max(max(rad.x, rad.y), max(rad.z, 1e-6));
    let bleed = clamp(rad / mx, vec3<f32>(0.0, 0.0, 0.0), vec3<f32>(1.0, 1.0, 1.0));
    albedo = albedo * (1.0 - sw + sw * bleed);
  }
  return albedo;
}

fn is_smooth_dielectric(m: GpuMaterial) -> bool {
  return m.params.y >= 0.999 && m.base_color.w <= 0.05;
}

fn lobe_probabilities(m: GpuMaterial) -> vec4<f32> {
  let eps = 0.005;
  let wd = luminance(diffuse_albedo(m));
  let ws = luminance(material_f0(m));
  let wc = m.coat.x * luminance(coat_f0(m));
  let wh = m.sheen.x * luminance(m.sheen_tint.xyz) * 0.5 + m.sheen.z * luminance(m.base_color.xyz) * 0.5;
  let d = select(0.0, wd + eps, wd > 0.0);
  let s = select(0.0, ws + eps, ws > 0.0);
  let c = select(0.0, wc + eps, m.coat.x > 0.0);
  let h = select(0.0, wh + eps, m.sheen.x > 0.0 || m.sheen.z > 0.0);
  let total = d + s + c + h;
  if (total <= 0.0) {
    return vec4<f32>(1.0, 0.0, 0.0, 0.0);
  }
  return vec4<f32>(d, s, c, h) / total;
}

fn ggx_d_aniso(h: vec3<f32>, alpha_x: f32, alpha_y: f32) -> f32 {
  if (h.z <= 0.0) {
    return 0.0;
  }
  let ax = max(alpha_x, 1e-4);
  let ay = max(alpha_y, 1e-4);
  let d = (h.x * h.x) / (ax * ax) + (h.y * h.y) / (ay * ay) + h.z * h.z;
  return 1.0 / (PI * ax * ay * d * d);
}

fn ggx_g1_aniso(v: vec3<f32>, alpha_x: f32, alpha_y: f32) -> f32 {
  if (v.z <= 0.0) {
    return 0.0;
  }
  let ax = max(alpha_x, 1e-4);
  let ay = max(alpha_y, 1e-4);
  let tan2 = (v.x * v.x * ax * ax + v.y * v.y * ay * ay) / (v.z * v.z);
  let lambda = 0.5 * (sqrt(1.0 + tan2) - 1.0);
  return 1.0 / (1.0 + lambda);
}

fn oren_nayar_factor(wo: vec3<f32>, wi: vec3<f32>, roughness: f32) -> f32 {
  let r = clamp(roughness, 0.0, 1.0);
  if (r <= 1e-4) {
    return 1.0;
  }
  let s2 = r * r;
  let a = 1.0 - 0.5 * s2 / (s2 + 0.33);
  let b = 0.45 * s2 / (s2 + 0.09);
  let cos_i = max(wi.z, 0.0);
  let cos_o = max(wo.z, 0.0);
  let sin_i = sqrt(max(1.0 - cos_i * cos_i, 0.0));
  let sin_o = sqrt(max(1.0 - cos_o * cos_o, 0.0));
  var sin_alpha = sin_o;
  var tan_beta = sin_i / max(cos_i, 1e-4);
  if (cos_i > cos_o) {
    sin_alpha = sin_i;
    tan_beta = sin_o / max(cos_o, 1e-4);
  }
  let lo = sqrt(wo.x * wo.x + wo.y * wo.y);
  let li = sqrt(wi.x * wi.x + wi.y * wi.y);
  var ddot = 0.0;
  if (lo > 1e-5 && li > 1e-5) {
    ddot = max((wo.x * wi.x + wo.y * wi.y) / (lo * li), 0.0);
  }
  return clamp(a + b * ddot * sin_alpha * tan_beta, 0.0, 2.0);
}

fn charlie_d(cos_h: f32, roughness: f32) -> f32 {
  let r = clamp(roughness, 0.05, 1.0);
  let c = clamp(cos_h, 0.0, 1.0);
  let sin2 = 1.0 - c * c;
  if (sin2 <= 0.0) {
    return 0.0;
  }
  let inv_r = 1.0 / r;
  return (2.0 + inv_r) * pow(sin2, 0.5 * inv_r) / (2.0 * PI);
}

fn bsdf_eval(m: GpuMaterial, wo: vec3<f32>, wi: vec3<f32>) -> vec3<f32> {
  if (wo.z <= 0.0 || wi.z <= 0.0) {
    return vec3<f32>(0.0, 0.0, 0.0);
  }
  if (is_smooth_dielectric(m)) {
    return vec3<f32>(0.0, 0.0, 0.0);
  }
  let diffuse = diffuse_albedo(m) * (oren_nayar_factor(wo, wi, m.emission.w) / PI);
  let half_sum = wo + wi;
  if (dot(half_sum, half_sum) < 1e-12) {
    return diffuse;
  }
  let h = normalize(half_sum);
  let axes = material_alpha_axes(m);
  let d = ggx_d_aniso(h, axes.x, axes.y);
  let g = ggx_g1_aniso(wo, axes.x, axes.y) * ggx_g1_aniso(wi, axes.x, axes.y);
  let f = fresnel_schlick(max(dot(wo, h), 0.0), material_f0(m));
  let k = d * g / max(4.0 * wo.z * wi.z, 1e-9);
  let spec = f * k;
  var att = 1.0;
  var coat = vec3<f32>(0.0, 0.0, 0.0);
  if (m.coat.x > 0.0) {
    let ac = coat_alpha(m);
    let dc = ggx_d(max(h.z, 0.0), ac);
    let gc = ggx_g1(wo.z, ac) * ggx_g1(wi.z, ac);
    let fc = fresnel_schlick(max(dot(wo, h), 0.0), coat_f0(m)) * m.coat.x;
    let kc = dc * gc / max(4.0 * wo.z * wi.z, 1e-9);
    coat = fc * kc;
    att = max(1.0 - m.coat.x * luminance(fresnel_schlick(wo.z, coat_f0(m))), 0.0);
  }
  var out = (diffuse + spec) * att + coat;
  if (m.sheen.x > 0.0 || m.sheen.z > 0.0) {
    let denom = max(4.0 * (wo.z + wi.z - wo.z * wi.z), 1e-6);
    let v = 1.0 / denom;
    let cos_h = clamp(h.z, 0.0, 1.0);
    if (m.sheen.x > 0.0) {
      out = out + m.sheen_tint.xyz * (charlie_d(cos_h, m.sheen.y) * v * m.sheen.x);
    }
    if (m.sheen.z > 0.0) {
      out = out + m.base_color.xyz * (charlie_d(cos_h, m.sheen.w) * v * m.sheen.z);
    }
  }
  return out;
}

fn bsdf_pdf(m: GpuMaterial, wo: vec3<f32>, wi: vec3<f32>) -> f32 {
  if (wo.z <= 0.0 || wi.z <= 0.0) {
    return 0.0;
  }
  if (is_smooth_dielectric(m)) {
    return 0.0;
  }
  let p = lobe_probabilities(m);
  let pdf_diff = wi.z / PI;
  let half_sum = wo + wi;
  if (dot(half_sum, half_sum) < 1e-12) {
    return p.x * pdf_diff + p.w * pdf_diff;
  }
  let h = normalize(half_sum);
  let cos_h = max(h.z, 0.0);
  let denom = 4.0 * max(abs(dot(wo, h)), 1e-6);
  let pdf_spec = ggx_d(cos_h, material_alpha_iso(m)) * cos_h / denom;
  let pdf_coat = ggx_d(cos_h, coat_alpha(m)) * cos_h / denom;
  return p.x * pdf_diff + p.y * pdf_spec + p.z * pdf_coat + p.w * pdf_diff;
}

struct BsdfSample {
  wi: vec3<f32>,
  weight: vec3<f32>,
  pdf: f32,
  is_delta: bool,
};

fn empty_sample() -> BsdfSample {
  var s: BsdfSample;
  s.wi = vec3<f32>(0.0, 0.0, 1.0);
  s.weight = vec3<f32>(0.0, 0.0, 0.0);
  s.pdf = 0.0;
  s.is_delta = false;
  return s;
}

fn ggx_half_vector(alpha: f32) -> vec3<f32> {
  let u1 = clamp(rand(), 0.0, 1.0);
  let phi = 2.0 * PI * rand();
  let cos_theta = sqrt(max((1.0 - u1) / (1.0 + (alpha * alpha - 1.0) * u1), 0.0));
  let sin_theta = sqrt(max(1.0 - cos_theta * cos_theta, 0.0));
  return vec3<f32>(sin_theta * cos(phi), sin_theta * sin(phi), cos_theta);
}

fn cosine_direction() -> vec3<f32> {
  let u1 = clamp(rand(), 0.0, 1.0);
  let phi = 2.0 * PI * rand();
  let r = sqrt(u1);
  return vec3<f32>(r * cos(phi), r * sin(phi), sqrt(max(1.0 - u1, 0.0)));
}

fn bsdf_sample(m: GpuMaterial, wo: vec3<f32>, eta: f32) -> BsdfSample {
  var s = empty_sample();
  if (wo.z <= 0.0) {
    return s;
  }

  if (is_smooth_dielectric(m)) {
    let thin = m.flags.x > 0.5;
    let eff_eta = select(eta, max(m.params.z, 1.0), thin);
    let fresnel = fresnel_dielectric(wo.z, eff_eta);
    var coat_f = 0.0;
    if (m.coat.x > 0.0) {
      coat_f = fresnel_dielectric(wo.z, max(m.coat.z, 1.0)) * m.coat.x;
    }
    let reflectance = 1.0 - (1.0 - fresnel) * (1.0 - coat_f);
    if (rand() < reflectance) {
      s.wi = vec3<f32>(-wo.x, -wo.y, wo.z);
      s.weight = vec3<f32>(1.0, 1.0, 1.0);
      s.pdf = 1.0;
      s.is_delta = true;
      return s;
    }
    var wi = vec3<f32>(-wo.x, -wo.y, -wo.z);
    if (!thin) {
      let sin_t_sq = eff_eta * eff_eta * (1.0 - wo.z * wo.z);
      if (sin_t_sq > 1.0) {
        return s;
      }
      let cos_t = sqrt(1.0 - sin_t_sq);
      wi = vec3<f32>(-eff_eta * wo.x, -eff_eta * wo.y, eff_eta * wo.z - cos_t);
    }
    s.wi = wi;
    s.weight = m.base_color.xyz * m.transmission.xyz * (1.0 - coat_f);
    s.pdf = 1.0;
    s.is_delta = true;
    return s;
  }

  let p = lobe_probabilities(m);
  let roll = rand();
  var wi = vec3<f32>(0.0, 0.0, 1.0);
  if (roll < p.y) {
    let h = ggx_half_vector(material_alpha_iso(m));
    wi = 2.0 * dot(wo, h) * h - wo;
  } else if (roll < p.y + p.z) {
    let h = ggx_half_vector(coat_alpha(m));
    wi = 2.0 * dot(wo, h) * h - wo;
  } else {
    wi = cosine_direction();
  }

  if (wi.z <= 0.0) {
    return s;
  }
  let pdf = bsdf_pdf(m, wo, wi);
  if (pdf <= 0.0) {
    return s;
  }
  s.wi = wi;
  s.pdf = pdf;
  s.weight = bsdf_eval(m, wo, wi) * wi.z / pdf;
  return s;
}

fn mis_weight(a: f32, b: f32) -> f32 {
  if (a <= 0.0) {
    return 0.0;
  }
  if (b <= 0.0) {
    return 1.0;
  }
  let a2 = a * a;
  let b2 = b * b;
  return a2 / (a2 + b2);
}
"#;

/// Real-time PBR rasterisation.
pub const RASTER_WGSL: &str = r#"
struct RasterUniforms {
  view_proj: mat4x4<f32>,
  camera_pos: vec4<f32>,
  environment: vec4<f32>,
  counts: vec4<u32>,
};

@group(0) @binding(0) var<uniform> uniforms: RasterUniforms;
@group(0) @binding(1) var<storage, read> materials: array<GpuMaterial>;
@group(0) @binding(2) var<storage, read> lights: array<GpuLight>;

struct VertexIn {
  @location(0) position: vec3<f32>,
  @location(1) normal: vec3<f32>,
  @location(2) material: u32,
};

struct VertexOut {
  @builtin(position) clip: vec4<f32>,
  @location(0) world_pos: vec3<f32>,
  @location(1) normal: vec3<f32>,
  @location(2) @interpolate(flat) material: u32,
};

@vertex
fn vs_main(input: VertexIn) -> VertexOut {
  var out: VertexOut;
  out.clip = uniforms.view_proj * vec4<f32>(input.position, 1.0);
  out.world_pos = input.position;
  out.normal = input.normal;
  out.material = input.material;
  return out;
}

@fragment
fn fs_main(input: VertexOut) -> @location(0) vec4<f32> {
  let view = uniforms.camera_pos.xyz - input.world_pos;
  if (dot(view, view) < 1e-20) {
    return vec4<f32>(0.0, 0.0, 0.0, 1.0);
  }
  let v = normalize(view);
  var n = normalize(input.normal);
  if (dot(n, v) < 0.0) {
    n = -n;
  }
  let wo = to_tangent(v, n);

  var material = default_material();
  if (uniforms.counts.y > 0u) {
    material = materials[min(input.material, uniforms.counts.y - 1u)];
  }

  var color = material.emission.xyz;
  let light_count = uniforms.counts.x;
  for (var i = 0u; i < light_count; i++) {
    let light = lights[i];
    var dir = vec3<f32>(0.0, 0.0, 1.0);
    var radiance = light.radiance.xyz;
    if (light.kind.x == 0u) {
      let to_light = light.position.xyz - input.world_pos;
      let dist_sq = max(dot(to_light, to_light), 1e-8);
      dir = to_light / sqrt(dist_sq);
      radiance = radiance / dist_sq;
    } else if (light.kind.x == 1u) {
      dir = normalize(-light.direction.xyz);
    } else {
      let to_light = light.position.xyz - input.world_pos;
      let dist_sq = max(dot(to_light, to_light), 1e-8);
      dir = to_light / sqrt(dist_sq);
      let area = 4.0 * length(cross(light.u_axis.xyz, light.v_axis.xyz));
      radiance = radiance * area / dist_sq;
    }
    let wi = to_tangent(dir, n);
    if (wi.z > 0.0) {
      color += bsdf_eval(material, wo, wi) * wi.z * radiance;
    }
  }

  if (is_smooth_dielectric(material)) {
    let f = fresnel_dielectric(wo.z, max(material.params.z, 1.0));
    color += uniforms.environment.xyz * f;
  } else {
    var env = diffuse_albedo(material);
    if (material.coat.x > 0.0) {
      let fc = fresnel_dielectric(wo.z, max(material.coat.z, 1.0));
      env = env * max(1.0 - material.coat.x * fc, 0.0) + coat_f0(material) * (material.coat.x * fc);
    }
    color += env * uniforms.environment.xyz;
  }

  return vec4<f32>(color, 1.0);
}
"#;

/// Progressive path tracing in a compute shader.
pub const PATHTRACE_WGSL: &str = r#"
struct Params {
  size: vec4<u32>,
  counts: vec4<u32>,
  tuning: vec4<f32>,
  environment: vec4<f32>,
  seed: vec4<u32>,
};

struct GpuCamera {
  position: vec4<f32>,
  forward: vec4<f32>,
  right: vec4<f32>,
  up: vec4<f32>,
};

struct BvhNode {
  min: vec4<f32>,
  max: vec4<f32>,
  data: vec4<u32>,
};

struct GpuTriangle {
  v0: vec4<f32>,
  v1: vec4<f32>,
  v2: vec4<f32>,
  material: vec4<u32>,
};

struct Hit {
  t: f32,
  u: f32,
  v: f32,
  tri: u32,
};

@group(0) @binding(0) var<uniform> params: Params;
@group(0) @binding(1) var<uniform> camera: GpuCamera;
@group(0) @binding(2) var<storage, read> nodes: array<BvhNode>;
@group(0) @binding(3) var<storage, read> primitives: array<u32>;
@group(0) @binding(4) var<storage, read> triangles: array<GpuTriangle>;
@group(0) @binding(5) var<storage, read> materials: array<GpuMaterial>;
@group(0) @binding(6) var<storage, read> lights: array<GpuLight>;
@group(0) @binding(7) var<storage, read_write> accumulation: array<vec4<f32>>;

fn safe_inverse(v: f32) -> f32 {
  if (abs(v) < 1e-20) {
    if (v < 0.0) {
      return -1e20;
    }
    return 1e20;
  }
  return 1.0 / v;
}

fn hit_aabb(bmin: vec3<f32>, bmax: vec3<f32>, origin: vec3<f32>, inv: vec3<f32>, t_min: f32, t_max: f32) -> bool {
  var t0 = t_min;
  var t1 = t_max;
  for (var axis = 0u; axis < 3u; axis++) {
    let o = origin[axis];
    let d = inv[axis];
    var near = (bmin[axis] - o) * d;
    var far = (bmax[axis] - o) * d;
    if (near > far) {
      let tmp = near;
      near = far;
      far = tmp;
    }
    t0 = max(t0, near);
    t1 = min(t1, far);
    if (t0 > t1) {
      return false;
    }
  }
  return true;
}

fn intersect_scene(origin: vec3<f32>, dir: vec3<f32>, t_min: f32, t_max: f32) -> Hit {
  var hit: Hit;
  hit.t = t_max;
  hit.u = 0.0;
  hit.v = 0.0;
  hit.tri = 0xffffffffu;
  if (params.counts.x == 0u) {
    return hit;
  }
  let inv = vec3<f32>(safe_inverse(dir.x), safe_inverse(dir.y), safe_inverse(dir.z));
  var stack: array<u32, 64>;
  var sp = 1u;
  stack[0] = 0u;
  loop {
    if (sp == 0u) {
      break;
    }
    sp -= 1u;
    let node = nodes[stack[sp]];
    if (!hit_aabb(node.min.xyz, node.max.xyz, origin, inv, t_min, hit.t)) {
      continue;
    }
    if (node.data.y > 0u) {
      let first = node.data.x;
      for (var i = 0u; i < node.data.y; i++) {
        let tri_index = primitives[first + i];
        let tri = triangles[tri_index];
        let e1 = tri.v1.xyz - tri.v0.xyz;
        let e2 = tri.v2.xyz - tri.v0.xyz;
        let p = cross(dir, e2);
        let det = dot(e1, p);
        if (abs(det) < 1e-12) {
          continue;
        }
        let inv_det = 1.0 / det;
        let tvec = origin - tri.v0.xyz;
        let u = dot(tvec, p) * inv_det;
        if (u < 0.0 || u > 1.0) {
          continue;
        }
        let q = cross(tvec, e1);
        let v = dot(dir, q) * inv_det;
        if (v < 0.0 || u + v > 1.0) {
          continue;
        }
        let t = dot(e2, q) * inv_det;
        if (t >= t_min && t <= hit.t) {
          hit.t = t;
          hit.u = u;
          hit.v = v;
          hit.tri = tri_index;
        }
      }
    } else {
      let left = node.data.x;
      if (sp + 1u < 64u && left + 1u < params.counts.x) {
        stack[sp] = left;
        stack[sp + 1u] = left + 1u;
        sp += 2u;
      }
    }
  }
  return hit;
}

fn occluded(origin: vec3<f32>, dir: vec3<f32>, t_min: f32, t_max: f32) -> bool {
  if (params.counts.x == 0u) {
    return false;
  }
  let inv = vec3<f32>(safe_inverse(dir.x), safe_inverse(dir.y), safe_inverse(dir.z));
  var stack: array<u32, 64>;
  var sp = 1u;
  stack[0] = 0u;
  loop {
    if (sp == 0u) {
      break;
    }
    sp -= 1u;
    let node = nodes[stack[sp]];
    if (!hit_aabb(node.min.xyz, node.max.xyz, origin, inv, t_min, t_max)) {
      continue;
    }
    if (node.data.y > 0u) {
      let first = node.data.x;
      for (var i = 0u; i < node.data.y; i++) {
        let tri_index = primitives[first + i];
        let tri = triangles[tri_index];
        let e1 = tri.v1.xyz - tri.v0.xyz;
        let e2 = tri.v2.xyz - tri.v0.xyz;
        let p = cross(dir, e2);
        let det = dot(e1, p);
        if (abs(det) < 1e-12) {
          continue;
        }
        let inv_det = 1.0 / det;
        let tvec = origin - tri.v0.xyz;
        let u = dot(tvec, p) * inv_det;
        if (u < 0.0 || u > 1.0) {
          continue;
        }
        let q = cross(tvec, e1);
        let v = dot(dir, q) * inv_det;
        if (v < 0.0 || u + v > 1.0) {
          continue;
        }
        let t = dot(e2, q) * inv_det;
        if (t >= t_min && t <= t_max) {
          return true;
        }
      }
    } else {
      let left = node.data.x;
      if (sp + 1u < 64u && left + 1u < params.counts.x) {
        stack[sp] = left;
        stack[sp + 1u] = left + 1u;
        sp += 2u;
      }
    }
  }
  return false;
}

fn clamp_radiance(c: vec3<f32>) -> vec3<f32> {
  let limit = params.tuning.x;
  if (limit <= 0.0) {
    return c;
  }
  let lum = luminance(c);
  if (lum != lum) {
    return vec3<f32>(0.0, 0.0, 0.0);
  }
  if (lum > limit) {
    return c * (limit / lum);
  }
  return c;
}

fn direct_light(origin: vec3<f32>, n: vec3<f32>, m: GpuMaterial, wo: vec3<f32>) -> vec3<f32> {
  let light_count = params.counts.w;
  if (light_count == 0u) {
    return vec3<f32>(0.0, 0.0, 0.0);
  }
  let pick = min(u32(rand() * f32(light_count)), light_count - 1u);
  let light = lights[pick];
  let pdf_pick = 1.0 / f32(light_count);

  if (light.kind.x == 0u) {
    let to_light = light.position.xyz - origin;
    let dist_sq = dot(to_light, to_light);
    if (dist_sq <= 0.0) {
      return vec3<f32>(0.0, 0.0, 0.0);
    }
    let dist = sqrt(dist_sq);
    let dir = to_light / dist;
    let cos_surface = dot(dir, n);
    if (cos_surface <= 0.0) {
      return vec3<f32>(0.0, 0.0, 0.0);
    }
    if (occluded(origin, dir, 1e-4, dist - 1e-3)) {
      return vec3<f32>(0.0, 0.0, 0.0);
    }
    let wi = to_tangent(dir, n);
    let f = bsdf_eval(m, wo, wi);
    return f * cos_surface * light.radiance.xyz / dist_sq / pdf_pick;
  }

  if (light.kind.x == 1u) {
    var dir = normalize(-light.direction.xyz);
    let angular = light.direction.w;
    if (angular > 0.0) {
      let disk = concentric_disk(vec2<f32>(rand(), rand()));
      let basis = orthonormal_basis(dir);
      dir = normalize(dir + basis[0] * (disk.x * angular) + basis[1] * (disk.y * angular));
    }
    let cos_surface = dot(dir, n);
    if (cos_surface <= 0.0) {
      return vec3<f32>(0.0, 0.0, 0.0);
    }
    if (occluded(origin, dir, 1e-4, 1e30)) {
      return vec3<f32>(0.0, 0.0, 0.0);
    }
    let wi = to_tangent(dir, n);
    let f = bsdf_eval(m, wo, wi);
    var weight = 1.0;
    if (angular > 0.0) {
      weight = mis_weight(pdf_pick, bsdf_pdf(m, wo, wi));
    }
    return f * cos_surface * light.radiance.xyz * weight / pdf_pick;
  }

  let u_axis = light.u_axis.xyz;
  let v_axis = light.v_axis.xyz;
  let cross_uv = cross(u_axis, v_axis);
  let area = 4.0 * length(cross_uv);
  if (area <= 0.0) {
    return vec3<f32>(0.0, 0.0, 0.0);
  }
  let light_normal = normalize(cross_uv);
  let a = rand() * 2.0 - 1.0;
  let b = rand() * 2.0 - 1.0;
  let p = light.position.xyz + u_axis * a + v_axis * b;
  let to_light = p - origin;
  let dist_sq = dot(to_light, to_light);
  if (dist_sq <= 0.0) {
    return vec3<f32>(0.0, 0.0, 0.0);
  }
  let dist = sqrt(dist_sq);
  let dir = to_light / dist;
  let cos_surface = dot(dir, n);
  let cos_light = -dot(dir, light_normal);
  if (cos_surface <= 0.0 || cos_light <= 0.0) {
    return vec3<f32>(0.0, 0.0, 0.0);
  }
  if (occluded(origin, dir, 1e-4, dist - 1e-3)) {
    return vec3<f32>(0.0, 0.0, 0.0);
  }
  let pdf_solid = pdf_pick * dist_sq / (area * cos_light);
  let wi = to_tangent(dir, n);
  let f = bsdf_eval(m, wo, wi);
  let weight = mis_weight(pdf_solid, bsdf_pdf(m, wo, wi));
  return f * light.radiance.xyz * weight * cos_surface / pdf_solid;
}

fn trace_path(origin_in: vec3<f32>, dir_in: vec3<f32>) -> vec3<f32> {
  var origin = origin_in;
  var dir = dir_in;
  var throughput = vec3<f32>(1.0, 1.0, 1.0);
  var radiance = vec3<f32>(0.0, 0.0, 0.0);
  var last_delta = true;
  let max_bounces = max(params.size.w, 1u);

  for (var depth = 0u; depth < max_bounces; depth++) {
    let hit = intersect_scene(origin, dir, 1e-4, 1e30);
    if (hit.tri == 0xffffffffu) {
      radiance += throughput * params.environment.xyz;
      break;
    }
    let tri = triangles[hit.tri];
    var material = default_material();
    if (params.counts.z > 0u) {
      material = materials[min(tri.material.x, params.counts.z - 1u)];
    }

    let geo_normal = cross(tri.v1.xyz - tri.v0.xyz, tri.v2.xyz - tri.v0.xyz);
    if (dot(geo_normal, geo_normal) < 1e-20) {
      break;
    }
    let ng = normalize(geo_normal);
    let entering = dot(dir, ng) < 0.0;
    var n = ng;
    if (!entering) {
      n = -ng;
    }
    let wo = to_tangent(-dir, n);
    if (wo.z <= 0.0) {
      break;
    }

    if (depth == 0u || last_delta) {
      radiance += throughput * material.emission.xyz;
    }

    let ior = max(material.params.z, 1.0);
    let eta = select(1.0 / ior, ior, entering);
    let surface_origin = origin + dir * hit.t + n * 1e-4;

    if (params.seed.z != 0u && !is_smooth_dielectric(material)) {
      radiance += throughput * direct_light(surface_origin, n, material, wo);
    }

    let sample = bsdf_sample(material, wo, eta);
    if (sample.pdf <= 0.0) {
      break;
    }
    let wi_world = normalize(to_world(sample.wi, n));
    throughput = throughput * sample.weight;
    if (luminance(throughput) <= 0.0) {
      break;
    }
    last_delta = sample.is_delta;
    origin = surface_origin;
    dir = wi_world;

    if (depth + 1u >= params.seed.y) {
      let survival = clamp(luminance(throughput), 0.05, 0.95);
      if (rand() > survival) {
        break;
      }
      throughput = throughput / survival;
    }
  }

  return clamp_radiance(radiance);
}

@compute @workgroup_size(8, 8, 1)
fn trace(@builtin(global_invocation_id) gid: vec3<u32>) {
  let width = params.size.x;
  let height = params.size.y;
  if (gid.x >= width || gid.y >= height) {
    return;
  }
  let pixel_index = gid.y * width + gid.x;
  seed_rng(pixel_index, params.size.z, params.seed.x);

  let uv = vec2<f32>(
    (f32(gid.x) + rand()) / f32(width),
    (f32(gid.y) + rand()) / f32(height)
  );
  let ndc = vec2<f32>(2.0 * uv.x - 1.0, 1.0 - 2.0 * uv.y);
  var dir = normalize(
    camera.forward.xyz
      + camera.right.xyz * (ndc.x * camera.right.w)
      + camera.up.xyz * (ndc.y * camera.up.w)
  );
  var origin = camera.position.xyz;

  let aperture = camera.position.w;
  if (aperture > 0.0) {
    let lens = concentric_disk(vec2<f32>(rand(), rand()));
    let cos_f = dot(dir, camera.forward.xyz);
    if (cos_f <= 0.0) {
      return;
    }
    let focus = camera.position.xyz + dir * (camera.forward.w / cos_f);
    origin = origin + (camera.right.xyz * lens.x + camera.up.xyz * lens.y) * aperture;
    dir = normalize(focus - origin);
  }

  let radiance = trace_path(origin, dir);
  accumulation[pixel_index] = accumulation[pixel_index] + vec4<f32>(radiance, 1.0);
}
"#;

/// Full source for the raster pipeline.
pub fn raster_wgsl() -> String {
    let mut out =
        String::with_capacity(COMMON_WGSL.len() + RASTER_WGSL.len() + 1);
    out.push_str(COMMON_WGSL);
    out.push('\n');
    out.push_str(RASTER_WGSL);
    out
}

/// Full source for the compute path tracer.
pub fn pathtrace_wgsl() -> String {
    let mut out =
        String::with_capacity(COMMON_WGSL.len() + PATHTRACE_WGSL.len() + 1);
    out.push_str(COMMON_WGSL);
    out.push('\n');
    out.push_str(PATHTRACE_WGSL);
    out
}

/// Bindings the raster pipeline expects, in binding order.
pub const RASTER_BINDINGS: [u32; 3] = [0, 1, 2];

/// Bindings the compute path tracer expects, in binding order.
pub const PATHTRACE_BINDINGS: [u32; 8] = [0, 1, 2, 3, 4, 5, 6, 7];

#[cfg(test)]
mod tests {
    use super::*;

    fn balanced(source: &str) -> bool {
        let mut depth = 0i32;
        for c in source.chars() {
            match c {
                '{' => depth += 1,
                '}' => depth -= 1,
                _ => {}
            }
            if depth < 0 {
                return false;
            }
        }
        depth == 0
    }

    fn bindings(source: &str) -> Vec<u32> {
        let mut out = Vec::new();
        for line in source.lines() {
            if let Some(index) = line.find("@binding(") {
                let rest = &line[index + "@binding(".len()..];
                if let Some(end) = rest.find(')')
                    && let Ok(value) = rest[..end].trim().parse::<u32>()
                {
                    out.push(value);
                }
            }
        }
        out
    }

    #[test]
    fn sources_are_balanced() {
        assert!(balanced(&raster_wgsl()));
        assert!(balanced(&pathtrace_wgsl()));
    }

    #[test]
    fn entry_points_exist() {
        let raster = raster_wgsl();
        assert!(raster.contains("fn vs_main"));
        assert!(raster.contains("fn fs_main"));
        let trace = pathtrace_wgsl();
        assert!(trace.contains("@compute"));
        assert!(trace.contains("fn trace("));
    }

    #[test]
    fn bindings_match_the_rust_side() {
        assert_eq!(bindings(&raster_wgsl()), RASTER_BINDINGS.to_vec());
        assert_eq!(bindings(&pathtrace_wgsl()), PATHTRACE_BINDINGS.to_vec());
    }

    #[test]
    fn shared_helpers_are_present() {
        for source in [raster_wgsl(), pathtrace_wgsl()] {
            for needle in [
                "struct GpuMaterial",
                "struct GpuLight",
                "fn bsdf_eval",
                "fn bsdf_pdf",
                "fn bsdf_sample",
                "fn ggx_d",
                "fn fresnel_dielectric",
                "fn seed_rng",
                "fn rand(",
            ] {
                assert!(source.contains(needle), "missing `{needle}`");
            }
        }
    }

    #[test]
    fn path_tracer_covers_the_reference_features() {
        let source = pathtrace_wgsl();
        for needle in [
            "fn intersect_scene",
            "fn occluded",
            "fn direct_light",
            "fn trace_path",
            "fn mis_weight",
            "fn clamp_radiance",
            "struct BvhNode",
            "struct GpuTriangle",
            "read_write",
        ] {
            assert!(source.contains(needle), "missing `{needle}`");
        }
    }

    #[test]
    fn no_stray_todo_markers() {
        for source in [raster_wgsl(), pathtrace_wgsl()] {
            assert!(!source.contains("TODO"));
            assert!(!source.contains("todo!"));
        }
    }
}
