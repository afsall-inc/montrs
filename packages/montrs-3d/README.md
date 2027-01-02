# montrs-3d

The MontRS 3D engine: real-time PBR rasterisation, progressive path tracing,
denoising and light baking — in pure Rust, with one scene description across
browser, native and hybrid execution.

## What is here

- A deterministic software BVH (binned SAH) with closest-hit and any-hit
  traversal, plus a flattened layout for GPU compute.
- A CPU reference path tracer: next-event estimation with power-heuristic MIS,
  GGX + diffuse + smooth dielectric BSDFs, thin-lens depth of field, Russian
  roulette and firefly clamping. Tile based and order independent, so it is
  bit-reproducible on every machine.
- An edge-avoiding à-trous denoiser with normal, depth and albedo guides, a
  firefly clamp and a temporal blend.
- Light baking into a portable, checksummed, scene-fingerprinted artifact, and
  a deterministic tile stream for hybrid mode.
- Mode, backend and quality-tier selection with per-tier budgets for laptops
  and integrated GPUs.
- Thirteen procedural demo scenes (`demos`), modelled after the retina shorts
  and benchmark scenes: candle, mirrors, curved mirrors, fair, hair brushes,
  fine fur, material samples, window light, still life, chameleon, gallery,
  checker pattern and living room. Each is built in world space from a few
  primitives and renders through the CPU reference path tracer.
- Twelve simulation-backed demos (`demos::sim`): XPBD cloth, heightfield
  drape, shattered glass, Cosserat hair, wind-blown procedural tree, MPM snow,
  sand and water, soft-body jelly block, particle liquid, FFT ocean, fire and
  smoke, and particle emitters. Each runs a deterministic solver from
  `montrs-physics` / `montrs-fluid` and bakes the state into the same scene
  representation.
- `examples/render_demos.rs` renders every demo to PNG poster previews for the
  website gallery.
- `examples/export_demo_scenes.rs` exports every demo as a compact `M3D1`
  file (`interactive` module: quantised geometry, smooth normals, material
  palette, camera and key light) for the website's real-time WebGL viewers.

The always-compiled CPU reference backend is the source of truth: every other
backend is validated against it. GPU pipelines live behind the optional `gpu`
feature and never leak GPU types into the public API.

## Quick start

```rust
use montrs_3d::backend::{CpuReference, RenderBackend};
use montrs_3d::image::Accumulation;

let mut backend = CpuReference::default();
let mut accumulation = Accumulation::new(64, 64)?;
backend.accumulate(&scene, &camera, &mut accumulation, 8)?;
let frame = backend.resolve(&accumulation)?;
# Ok::<(), Box<dyn std::error::Error>>(())
```

See `docs/agent-guide.md` for the module map and `docs/invariants.md` for the
rules this crate must keep.

## License

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](https://www.apache.org/licenses/LICENSE-2.0))
- MIT license ([LICENSE-MIT](https://opensource.org/licenses/MIT))

at your option.
