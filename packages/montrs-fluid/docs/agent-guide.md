# Agent Guide: montrs-fluid

## Core Concepts

The crate is a deterministic, single-threaded CPU fluid stack in pure Rust.
Grids and particles are visited in fixed index order; randomness only comes
from explicitly seeded `montrs_math::Pcg32`; nothing reads wall-clock time.

Every stateful solver implements `core::Solver`:

```rust
use montrs_fluid::{Solver, StepConfig};

let config = StepConfig { dt: 1.0 / 60.0, substeps: 1, solver_iterations: 16, seed: 0 };
let receipt = world.step(&config)?;
let bytes = world.checkpoint();
world.restore(&bytes)?;
assert_eq!(world.state_hash(), receipt.state_hash);
```

## Module Map

- `core` — `StepConfig`, `Receipt`, `Solver`, `CheckpointWriter`/`Reader`,
  `fnv1a64`, `hash_f64s`, `hash_u64s`, `hash_combine`.
- `error` — `FluidError`, `FluidResult<T>`.
- `field` — `ScalarField2`, `ScalarField3` (clamped bilinear/trilinear sample).
- `kernel`, `sparse`, `mac` — quadratic B-spline stencils, sparse SPD PCG,
  staggered MAC grid with apertures, advection and pressure projection.
- `liquid` — `LiquidWorld`: APIC particles on a cut-cell MAC grid.
- `surface` — `anisotropic_level_set`, `WetPlate`, `Whitewater`, `SpillField`.
- `impact` — `ImpactWorld`: two-way coupling with rigid `ImpactBody`s.
- `drape` — `Collider`, `Kinematic`, `AnalyticCollider`, `DrapeField`.
- `ocean` — `OceanWorld` (multi-cascade FFT ocean `Solver`), `OceanCascade`,
  `OceanSpectrum`, pure-Rust FFT (`fft_*_1d/2d`, `Complex`), `CombinedSurface`,
  `filter_slopes`, `combine_cascades`, `foam_descriptor`, `spray_descriptor`,
  `optics_descriptor`, `InteractiveWave`, `ShallowWaterGrid`,
  `CoastalDescriptor`.
- `river` — `RivuletWorld` (`Solver`) with droplets/film, contact-angle
  hysteresis and coalescence; `manning_velocity`, `hydraulic_radius`,
  `froude`, `reynolds`, `stream_power`, `rapids_descriptor`,
  `flow_accumulation`, `trace_channel`, `watershed_basins`.
- `pyro` — `PyroWorld` (`Solver`) on a MAC grid with buoyancy, vorticity
  confinement, scalar advection/diffusion and fuel reaction; helpers in
  `effects`: `dust_descriptor`, `plume_descriptor`, `generate_electric_arc`,
  `cryo_descriptor`, `frost_descriptor`, `spawn_embers`, `step_ember`.

## Important Rules

- No C/C++ FFI, no vendored third-party source, no `unsafe`, no new external
  crates beyond `montrs-math`, `serde`, `serde_json`, `thiserror`.
- Public fallible APIs return `FluidResult`/`Option` and never panic.
- Keep files under ~600 lines; split into a submodule directory when needed.
- Tests go in `#[cfg(test)] mod tests` at the bottom of each file and must be
  fast and deterministic.
- Verify with `cargo fmt -p montrs-fluid`, `cargo clippy -p montrs-fluid
  --all-targets -- -D warnings`, and `cargo test -p montrs-fluid`. Do not run
  workspace-wide builds or `cargo clean` during focused package work.
