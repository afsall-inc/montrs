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
//!     apps/website/assets/demos 480 320 16
//! ```
//!
//! Arguments: `out_dir [width] [height] [samples] [slug-filter]`.
//! Retina scenes are written to `<out_dir>/retina/<slug>.png` and simulation
//! demos to `<out_dir>/sim/<slug>.png`. With a slug filter only the matching
//! demo is rendered (useful for quick iteration).

use montrs_3d::{
    demos::{DemoId, SimId, build, build_sim, render_scene},
    image::FrameBuffer,
};
use std::{fs, path::Path, time::Instant};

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
    let width: usize = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(480);
    let height: usize = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(320);
    let samples: u32 = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(16);
    let filter = args.get(4).cloned().unwrap_or_default();
    let out = Path::new(&out);

    for id in DemoId::ALL {
        if !filter.is_empty() && id.slug() != filter {
            continue;
        }
        let started = Instant::now();
        let demo = build(id)?;
        let frame =
            render_scene(&demo.scene, &demo.camera, width, height, samples)?;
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
        let frame =
            render_scene(&demo.scene, &demo.camera, width, height, samples)?;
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
