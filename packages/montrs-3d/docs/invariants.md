# Montrs-3d Package Invariants

## 1. Responsibility

`montrs-3d` is the renderer of the MontRS 3D stack. It turns a scene
description into images: real-time PBR rasterisation, progressive path
tracing, denoising and light baking, across three execution modes (browser,
native, hybrid).

It is the only package in the stack that may talk to a GPU, and it does so
behind an optional feature. The scene *data* lives in `montrs-scene`; the
mathematics lives in `montrs-math`.

## 2. Invariants

- **CPU reference is the source of truth.** A slow, exact, deterministic
  backend (`backend::CpuReference`) is always compiled in. Every other
  backend is validated against it with a tolerance. No feature flag can
  remove it.
- **Determinism of the reference path.** Given the same scene, camera,
  resolution, sample index and seed, the CPU path tracer produces
  bit-identical frames on every machine. Sampling is a pure function of
  `(pixel, sample, seed)`; there is no wall clock, no unseeded randomness,
  no `HashMap` iteration order and no threading in the reference path.
- **Order independence.** Rendering a frame tile by tile produces exactly the
  same image as rendering it in one pass, so progressive and streamed
  rendering can be resumed or reordered freely.
- **No panics on degenerate input.** Public entry points return
  `Result`/`Option` with a descriptive [`error::Error`]. Zero-sized targets,
  non-finite vertices, degenerate cameras and malformed bake artifacts are
  rejected, never fatal.
- **Plain data on the boundary.** Nothing in this crate's public API exposes
  a GPU type. Backends consume `RenderScene` and `Camera` and return
  `FrameBuffer`; GPU details stay behind the `gpu` feature.
- **No dependency on `montrs-renderer`.** The 2D stack is pinned to an older
  wgpu; this crate never borrows its device, queue or pipelines.
- **Demos are data.** Every scene in `demos` is generated procedurally in
  world space from primitives into one triangle soup with per-triangle
  material slots. No demo reads a file, a clock or a random source, so
  building and rendering a demo is bit-reproducible.
- **Simulation demos are deterministic bakes.** `demos::sim` runs
  `montrs-physics` / `montrs-fluid` solvers with fixed seeds and fixed step
  counts, then turns the resulting state into plain scene geometry. Building
  a `SimId` is a pure function of the id, so the render path stays unchanged
  and backend-agnostic. The solvers remain owned by their packages; the
  renderer never depends on solver internals.
- **One material model across backends.** `Material` mirrors the full
  parameter set of `montrs-scene`, and the CPU (`StandardSurface`) and GPU
  (`GpuMaterial` + WGSL `COMMON_WGSL`) BSDFs implement the same lobes, lobe
  probabilities and thin-film modulation. The packed GPU material is ten
  `vec4` words (160 bytes) with a round-trip test. Every material field feeds
  `Material::hash_into`, so the bake fingerprint changes when any parameter
  changes.

## 3. Boundary definitions

- **In scope**: render-side scene flattening, BVH construction and traversal,
  BSDFs, the path-tracing integrator, the à-trous denoiser, light baking and
  the portable bake artifact, backend/mode/quality-tier selection, the built-in
  procedural demo scenes (`demos`, including the deterministic
  simulation-backed `demos::sim` scenes), and (behind the `gpu` feature) the GPU
  pipelines and WGSL shaders.
- **Out of scope**: authoring scene data and asset formats
  (`montrs-scene`), simulation solvers (`montrs-physics`, `montrs-fluid` — this
  crate only consumes their public state in `demos::sim`), film
  timeline/grade/audio (`montrs-film`), window and event management
  (`montrs-desktop`), 2D rendering (`montrs-renderer`), DOM/CSS.

## 4. Testing rules

- Hermetic and deterministic: no GPU, no network, no filesystem, no clock.
- The CPU reference backend is what the tests exercise; GPU backends are
  covered by tolerance tests that are skipped when no device is present.
- Golden-image style assertions use `FrameBuffer::hash` or
  `mean_absolute_difference`, never exact float equality on unrelated paths.
