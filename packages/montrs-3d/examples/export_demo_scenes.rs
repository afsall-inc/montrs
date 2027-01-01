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

//! Export every built-in demo scene as a compact `M3D1` file for the website's
//! interactive WebGL viewers.
//!
//! ```text
//! cargo run --release -p montrs-3d --example export_demo_scenes -- \
//!     apps/website/assets/demos
//! ```
//!
//! Arguments: `out_dir [slug-filter]`. Retina scenes are written to
//! `<out_dir>/meshes/retina/<slug>.m3d` and simulation demos to
//! `<out_dir>/meshes/sim/<slug>.m3d`. With a slug filter only the matching
//! demo is exported.

use montrs_3d::{
    demos::{DemoId, SimId, build, build_sim},
    interactive::encode_scene,
};
use std::{fs, path::Path, time::Instant};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let out_dir = args
        .next()
        .unwrap_or_else(|| "apps/website/assets/demos".to_string());
    let filter = args.next();
    let root = Path::new(&out_dir).join("meshes");
    fs::create_dir_all(root.join("retina"))?;
    fs::create_dir_all(root.join("sim"))?;

    let mut total_bytes = 0usize;
    let mut total_tris = 0usize;
    let mut count = 0usize;

    for id in DemoId::ALL {
        if let Some(f) = &filter
            && f != id.slug()
        {
            continue;
        }
        let started = Instant::now();
        let demo = build(id)?;
        let flat = demo.scene.flatten()?;
        let bytes = encode_scene(&flat, &demo.camera)?;
        let tris = flat.triangles().len();
        let path = root.join("retina").join(format!("{}.m3d", id.slug()));
        fs::write(&path, &bytes)?;
        total_bytes += bytes.len();
        total_tris += tris;
        count += 1;
        println!(
            "retina/{:<14} {:>7} tris {:>8.1} KB  {:.1}s",
            id.slug(),
            tris,
            bytes.len() as f64 / 1024.0,
            started.elapsed().as_secs_f64()
        );
    }

    for id in SimId::ALL {
        if let Some(f) = &filter
            && f != id.slug()
        {
            continue;
        }
        let started = Instant::now();
        let demo = build_sim(id)?;
        let flat = demo.scene.flatten()?;
        let bytes = encode_scene(&flat, &demo.camera)?;
        let tris = flat.triangles().len();
        let path = root.join("sim").join(format!("{}.m3d", id.slug()));
        fs::write(&path, &bytes)?;
        total_bytes += bytes.len();
        total_tris += tris;
        count += 1;
        println!(
            "sim/{:<17} {:>7} tris {:>8.1} KB  {:.1}s",
            id.slug(),
            tris,
            bytes.len() as f64 / 1024.0,
            started.elapsed().as_secs_f64()
        );
    }

    println!(
        "exported {count} scenes: {total_tris} triangles, {:.2} MB total",
        total_bytes as f64 / (1024.0 * 1024.0)
    );
    Ok(())
}
