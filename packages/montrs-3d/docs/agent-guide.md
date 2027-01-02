# Agent guide: `montrs-3d`

## Core concepts

One engine, three modes (`mode::Mode`): **browser** (WASM + WebGPU, WebGL2
fallback), **native** (wgpu on Vulkan/Metal/DX12) and **hybrid** (native bakes
or streams, browser displays). A `mode::Backend` names the concrete
implementation; `mode::QualityTier` scales resolution, sample counts, bounce
depth and frame budget for weak devices.

The same scene description, material model and deterministic sampling drive
every mode. `backend::CpuReference` is slow, exact and always available — it
is what tests and golden images use.

## Modules

| Module | What it gives you |
|---|---|
| `error` | `Error` / `Result`; nothing public panics. |
| `image` | `FrameBuffer` (linear RGBA), `Accumulation` (progressive sums), sRGB8 export, frame hashing and mean absolute difference. |
| `mode` | `Mode`, `Backend`, `QualityTier` and their budgets. |
| `bvh` | `Triangle`, `Aabb`, `Bvh` (deterministic binned SAH), closest-hit and any-hit traversal, `flatten()` for GPU upload. |
| `scene` | `Mesh`, `Material`, `Light`, `Instance`, `RenderScene` and the world-space `FlattenedScene`. `Material` mirrors the OpenPBR-style parameter set of `montrs-scene`: base, specular (weight/tint/anisotropy), transmission (colour/thin-wall), subsurface, coat, sheen, fuzz and thin film, with builder helpers (`with_coat`, `with_sheen`, `with_fuzz`, `with_thin_film`, `with_subsurface`, `with_anisotropy`, …) and presets (`fabric`, `thin_glass`). `dispersion` is stored for parity but not simulated. |
| `camera` | `Camera` (thin lens, depth of field), `Ray`, primary-ray generation. |
| `surface` | `Bsdf` trait and `StandardSurface` (Oren-Nayar diffuse, anisotropic GGX specular, coat, Charlie sheen and fuzz, thin-film interference and a smooth dielectric for transmission), Fresnel, GGX terms, tangent-frame helpers. |
| `pathtrace` | `PathTracer`, `PathTraceConfig`, `Tile`, NEE with power-heuristic MIS, Russian roulette, firefly clamping, `trace()` for single rays. |
| `denoise` | `denoise()` (edge-avoiding à-trous with normal/depth/albedo guides), `clamp_fireflies()`, `temporal_blend()`. |
| `bake` | `BakePatch`, `BakeConfig`, `BakeAccumulator`, `LightmapBaker`, portable `BakeArtifact` and streamed `BakeTile`. |
| `backend` | `RenderBackend` trait, `Caps`, and the `CpuReference` implementation. |
| `demos` | `SceneBuilder` primitives (including varnish, fabric, brushed metal, iridescent thin film and thin glass), `DemoId` (13 procedural retina scenes), `catalog()`, `build()`, `render_preview()`, and the simulation-backed demos: `SimId` (12 physics/fluid/fracture/nature scenes), `sim_catalog()`, `build_sim()`, `render_sim_preview()`. |

## Typical usage

```rust
use montrs_3d::backend::{CpuReference, RenderBackend};
use montrs_3d::image::Accumulation;
use montrs_3d::{Camera, RenderScene};
use montrs_math::Vec3;

let mut scene = RenderScene::new();
// ... add meshes, materials, instances, lights ...
let camera = Camera::new(
    Vec3::new(0.0, 0.0, 4.0),
    Vec3::zero(),
    Vec3::new(0.0, 1.0, 0.0),
    1.0,
    16.0 / 9.0,
)?;

let mut backend = CpuReference::default();
let mut accumulation = Accumulation::new(320, 180)?;
backend.accumulate(&scene, &camera, &mut accumulation, 16)?;
let frame = backend.resolve(&accumulation)?;
let rgba8 = frame.to_srgb8();
# Ok::<(), Box<dyn std::error::Error>>(())
```

Progressive work is tile based and order independent:

```rust
use montrs_3d::pathtrace::{PathTracer, PathTraceConfig, Tile};

let tracer = PathTracer::new(scene.flatten()?, PathTraceConfig::default());
tracer.render_tile(&camera, Tile::new(0, 0, 64, 64), sample_index, &mut frame)?;
# Ok::<(), Box<dyn std::error::Error>>(())
```

Built-in demo scenes render in one call:

```rust
use montrs_3d::demos::{DemoId, build, render_preview};

let frame = render_preview(DemoId::Vela, 320, 213, 4)?;
let demo = build(DemoId::Camaleon)?;   // RenderScene + default Camera
# Ok::<(), Box<dyn std::error::Error>>(())
```

Simulation-backed demos step a solver from `montrs-physics` or `montrs-fluid`
for a fixed number of steps and bake the result into the same `RenderScene`:

```rust
use montrs_3d::demos::{SimId, build_sim, render_sim_preview};

let frame = render_sim_preview(SimId::Cloth, 320, 213, 4)?;
let sim = build_sim(SimId::Ocean)?;   // RenderScene + default Camera
# Ok::<(), Box<dyn std::error::Error>>(())
```

To regenerate the website gallery path-traced stills (posters and no-WebGL
fallback):

```bash
cargo run --release -p montrs-3d --example render_demos -- apps/website/assets/demos 1024 683 48
```

To regenerate the live interactive 3D scenes shown in the gallery cards:

```bash
cargo run --release -p montrs-3d --example export_demo_scenes -- apps/website/assets/demos
```

`interactive::encode_scene` packs a flattened scene and its camera into the
`M3D1` binary format (documented in `src/interactive.rs`); the website viewer
decodes it in pure Rust (`apps/website/app/src/viewer/scene_file.rs`).

Baking for hybrid mode:

```rust
use montrs_3d::bake::{BakeConfig, BakePatch, LightmapBaker};

let patch = BakePatch::new(origin, u_axis, v_axis)?;
let baker = LightmapBaker::new(&scene, patch, BakeConfig::default())?;
let artifact = baker.bake()?;          // portable, checksummed, fingerprinted
let bytes = artifact.encode();          // ship to the browser
# Ok::<(), Box<dyn std::error::Error>>(())
```

## Important rules

- Never depend on `montrs-renderer` (pinned to an older wgpu).
- Keep the CPU reference path compiling without any feature flag.
- Rendering must stay a pure function of `(scene, camera, sample, seed)`.
  No clocks, no unseeded randomness, no hash-map ordering, no threads in the
  reference path.
- Reject degenerate input with `Error`, never panic.
- GPU code lives behind the `gpu` feature and must never leak GPU types into
  the public API.
- Prefer `FrameBuffer::hash` / `mean_absolute_difference` for image
  assertions instead of exact float equality.
- Simulation demos (`demos::sim`) must use fixed seeds and fixed step counts:
  a `SimId` must build the same scene on every run. They may only depend on
  `montrs-physics` and `montrs-fluid` public APIs, never on solver internals.
