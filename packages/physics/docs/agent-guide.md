# montrs-physics agent guide

Quick reference for agents editing this package.

## Layout

- `src/core.rs` — `Solver` trait, `StepConfig`, `Receipt`, checkpoint helpers,
  hashing. Read this first when adding a solver.
- `src/<family>.rs` or `src/<family>/mod.rs` — one simulation family per
  module; submodules hold the individual solvers.
- `docs/invariants.md` — package rules that every change must preserve.
- `README.md` — module map.

## Adding or changing a solver

1. Give the system a `params` struct with `validate()` returning a typed
   error; validate every field for finiteness and range.
2. Implement `Solver`:
   - `step` validates the config, substeps deterministically, returns a
     `Receipt` with the residual and `state_hash()`;
   - `checkpoint`/`restore` round-trip through `CheckpointWriter` /
     `CheckpointReader` with a module magic word, validate every read field
     and reject trailing bytes;
   - `state_hash` hashes every field that affects future evolution, in a
     fixed order, via `hash_f64s`.
3. Keep the solver CPU-only and free of `unsafe` (the crate is
   `#![forbid(unsafe_code)]`).
4. Add hermetic tests covering: parameter validation, a physical invariant
   (conservation, stability, equilibrium), determinism/checkpoint round-trip
   and tamper rejection, and the invalid-config receipt.

## Commands

```bash
cargo fmt -p montrs-physics
cargo clippy -p montrs-physics --all-targets -- -D warnings
cargo test -p montrs-physics
```

## Gotchas

- Explicit solvers (MPM, soft bodies, sand, hair XPBD) need a stability bound:
  either substep by the wave-speed CFL or clamp the correction. Do not raise
  stiffness in tests without checking the substep count.
- `DMat3` has no `Add`/`Sub`/`Mul<f64>` operators in `montrs-math`; use the
  local `mat_add`/`mat_sub`/`mat_scale` helpers and `outer` for rank-one
  products.
- `Vector3` has no `clamp`; use `max_components(low).min_components(high)`.
- `Quaternion` has no `is_finite`; check the four components.
- MPM and sand tests that create stiff/deformed particles should request
  several substeps so the explicit update stays inside its CFL bound.
- `cargo fmt` reformats code; re-read regions before applying exact-text
  patches after formatting.
