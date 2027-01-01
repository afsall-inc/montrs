# Montrs-Fluid Package Invariants

## 1. Responsibility

`montrs-fluid` is the deterministic CPU fluid stack of MontRS. It provides
fixed-step solvers and pure helpers for:

- APIC liquid with cut-cell solids, surface reconstruction, wetness and
  whitewater;
- two-way fluid/rigid impact coupling;
- multi-cascade FFT ocean waves, interactive local waves, shallow-water
  coastal flow, and foam/spray/optics descriptors;
- rivulets and thin films with contact-angle hysteresis and coalescence,
  watershed routing and hydraulic/rapids descriptors;
- MAC-grid smoke/fire with buoyancy, vorticity confinement, reaction, and
  dust/plume/arc/cryo/frost/ember helpers;
- analytic colliders and drape relaxation.

## 2. Invariants

- **Pure Rust**: no C/C++ FFI, no vendored or copied third-party source, no
  `unsafe` (`#![forbid(unsafe_code)]`). Behaviour is reimplemented from first
  principles (including the 2D FFT via radix-2 and Bluestein).
- **Allowed dependencies**: only `montrs-math`, `serde`, `serde_json` and
  `thiserror`. The package metadata allows `montrs-math`; no renderer, GPU or
  extra numeric/FFT crate may be added.
- **Deterministic**: single-threaded, no wall-clock time, no unseeded RNG, no
  iteration over hash maps. Seeded randomness uses `montrs_math::Pcg32`.
  Grids, particles, faces and droplets are visited in fixed index order; D8
  routing uses a fixed neighbour order with linear-index tie-breaking.
- **Solver contract**: every stateful solver implements `core::Solver` with a
  fixed `StepConfig`, per-step `Receipt`, versioned + checksummed
  `checkpoint`/`restore`, and a bit-exact `state_hash`. Restoring a checkpoint
  followed by identical steps must reproduce the same state hash.
- **No panics on public input**: degenerate parameters, empty grids/particles,
  non-finite values and malformed checkpoints return `FluidError` (or
  `CheckpointError`). No `todo!()`/`unimplemented!()` in public APIs.
- **No global state**: solver state lives in its owning value and is fully
  captured by its checkpoint.
- **Tests**: hermetic, deterministic, isolated and fast; small grids and few
  steps so the package suite stays well under a minute.

## 3. Boundary Definitions

- **In-Scope**: CPU simulation solvers, fields/grids/sparse solves, algebraic
  FFT, spectral wave synthesis, shallow-water and rivulet models, smoke/fire
  advection-reaction, analytic colliders, and visual/descriptor helpers.
- **Out-of-Scope**: rendering/GPU shaders, windowing, input, networking,
  asset pipelines, and wall-clock scheduling.
