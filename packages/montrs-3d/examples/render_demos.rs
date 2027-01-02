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

//! Render every built-in retina and simulation demo to a PNG preview.
//!
//! ```text
//! cargo run --release -p montrs-3d --example render_demos -- \
//!     apps/website/assets/demos 1280 853 64
//! ```
//!
//! Arguments: `out_dir [width] [height] [samples] [slug-filter]`.
//! Retina scenes are written to `<out_dir>/retina/<slug>.png` and simulation
//! demos to `<out_dir>/sim/<slug>.png`. With a slug filter only the matching
//! demo is rendered (useful for quick iteration).
//!
//! Each frame is firefly-clamped, denoised, auto-exposed and filmic
//! tone-mapped before encoding so the gallery stills read as photographs
//! rather than raw linear renders.

use montrs_3d::{
    camera::Camera,
    demos::{DemoId, SimId, build, build_sim, render_scene},
    denoise::{DenoiseConfig, Guides, clamp_fireflies, denoise},
    image::{FrameBuffer, LinearRgba},
    math::{DVec2, Vec3},
    scene::RenderScene,
};
use std::{fs, path::Path, time::Instant};

/// First-hit normals and view depth for every pixel. The denoiser uses them
/// as edge-stopping guides so it can smooth sample noise without blurring
/// silhouettes or creases.
fn build_guides(
    scene: &RenderScene,
    camera: &Camera,
    width: usize,
    height: usize,
) -> Result<Guides, Box<dyn std::error::Error>> {
    let mut camera = *camera;
    camera.aspect = width as f32 / height as f32;
    camera.validate()?;
    let flat = scene.flatten()?;
    let mut normal = vec![Vec3::new(0.0, 1.0, 0.0); width * height];
    let mut depth = vec![1.0e6_f32; width * height];
    let centre = DVec2::new(0.5, 0.5);
    let lens = DVec2::new(0.0, 0.0);
    for y in 0..height {
        for x in 0..width {
            let index = y * width + x;
            let Some((u, v)) = Camera::pixel_uv(x, y, width, height, centre)
            else {
                continue;
            };
            let Some(ray) = camera.ray(u, v, lens) else {
                continue;
            };
            let dir = ray.dir.try_normalize().unwrap_or(ray.dir);
            let hit = flat.bvh().intersect(
                flat.triangles(),
                ray.origin,
                ray.dir,
                1e-4,
                f32::INFINITY,
            );
            match hit {
                Some(hit) => {
                    let tri = &flat.triangles()[hit.triangle as usize];
                    if let Some(n) = tri.unit_normal() {
                        normal[index] = if n.dot(dir) > 0.0 { -n } else { n };
                    }
                    depth[index] = hit.t.max(1.0e-3);
                }
                None => normal[index] = -dir,
            }
        }
    }
    Ok(Guides {
        normal: Some(normal),
        depth: Some(depth),
        albedo: None,
    })
}

/// ACES filmic curve on a single linear channel.
fn aces(x: f32) -> f32 {
    let (a, b, c, d, e) = (2.51_f32, 0.03_f32, 2.43_f32, 0.59_f32, 0.14_f32);
    ((x * (a * x + b)) / (x * (c * x + d) + e)).clamp(0.0, 1.0)
}

/// Scene-linear exposure applied before the filmic curve. The demo lighting
/// is authored in display-ready linear units, so a small lift is enough.
const EXPOSURE: f32 = 1.15;

/// Clamp fireflies, denoise with edge guides and filmic tone-map a linear
/// frame.
fn finish(
    frame: FrameBuffer,
    guides: &Guides,
) -> Result<FrameBuffer, Box<dyn std::error::Error>> {
    let frame = clamp_fireflies(&frame, 3.0)?;
    let frame = denoise(
        &frame,
        guides,
        &DenoiseConfig {
            iterations: 2,
            sigma_color: 0.15,
            sigma_normal: 24.0,
            sigma_depth: 0.05,
            demodulate: false,
        },
    )?;
    let frame = clamp_fireflies(&frame, 3.0)?;
    let exposure = EXPOSURE;
    let (w, h) = (frame.width(), frame.height());
    let mut out = FrameBuffer::new(w, h)?;
    for y in 0..h {
        for x in 0..w {
            let p = frame.get(x, y).unwrap_or_else(LinearRgba::black);
            out.set(
                x,
                y,
                LinearRgba::new(
                    aces(p.r * exposure),
                    aces(p.g * exposure),
                    aces(p.b * exposure),
                    1.0,
                ),
            );
        }
    }
    Ok(out)
}

fn write_png(
    path: &Path,
    frame: &FrameBuffer,
) -> Result<(), Box<dyn std::error::Error>> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let file = fs::File::create(path)?;
    let buffered = std::io::BufWriter::new(file);
    let mut encoder = png::Encoder::new(
        buffered,
        frame.width() as u32,
        frame.height() as u32,
    );
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header()?;
    writer.write_image_data(&frame.to_srgb8())?;
    Ok(())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let out = args
        .first()
        .cloned()
        .unwrap_or_else(|| "target/demo-previews".to_string());
    let width: usize = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(1280);
    let height: usize = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(853);
    let samples: u32 = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(64);
    let filter = args.get(4).cloned().unwrap_or_default();
    let out = Path::new(&out);

    for id in DemoId::ALL {
        if !filter.is_empty() && id.slug() != filter {
            continue;
        }
        let started = Instant::now();
        let demo = build(id)?;
        let guides = build_guides(&demo.scene, &demo.camera, width, height)?;
        let frame =
            render_scene(&demo.scene, &demo.camera, width, height, samples)?;
        let frame = finish(frame, &guides)?;
        let path = out.join("retina").join(format!("{}.png", id.slug()));
        write_png(&path, &frame)?;
        println!(
            "retina/{}.png  {:.1}s",
            id.slug(),
            started.elapsed().as_secs_f64()
        );
    }

    for id in SimId::ALL {
        if !filter.is_empty() && id.slug() != filter {
            continue;
        }
        let started = Instant::now();
        let demo = build_sim(id)?;
        let guides = build_guides(&demo.scene, &demo.camera, width, height)?;
        let frame =
            render_scene(&demo.scene, &demo.camera, width, height, samples)?;
        let frame = finish(frame, &guides)?;
        let path = out.join("sim").join(format!("{}.png", id.slug()));
        write_png(&path, &frame)?;
        println!(
            "sim/{}.png  {:.1}s",
            id.slug(),
            started.elapsed().as_secs_f64()
        );
    }
    Ok(())
}
