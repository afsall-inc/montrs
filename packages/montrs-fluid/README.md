# montrs-fluid

Deterministic CPU fluid stack for MontRS, written in 100% pure Rust (no C/C++
FFI, no vendored third-party source, no GPU, no threads).

## Modules

| Module | Contents |
|--------|----------|
| `core` | `Solver` contract, `StepConfig`, `Receipt`, versioned + checksummed checkpoints, bit-exact state hashing |
| `field` | dense `ScalarField2` / `ScalarField3` with clamped sampling |
| `mac` | staggered MAC grid with cut-cell apertures and SPD pressure projection |
| `sparse` | symmetric sparse builder and Jacobi-preconditioned conjugate gradients |
| `kernel` | quadratic B-spline and trilinear interpolation stencils |
| `liquid` | APIC particle/grid liquid with cut-cell solids, viscosity, surface tension, thin sheets |
| `surface` | anisotropic level-set surfacing, wet plates/films/shells, whitewater, wakes, spill and web helpers |
| `impact` | two-way rigid/fluid coupling against analytic colliders |
| `ocean` | multi-cascade FFT ocean: pure-Rust radix-2/Bluestein FFT, deterministic directional spectrum, slope filtering, cascade combination, interactive local waves, shallow-water coastal grid, foam/spray/optics descriptors |
| `river` | rivulet droplets and thin films with contact-angle hysteresis and coalescence; Manning/Froude/Reynolds helpers, D8 watershed routing and rapids descriptors |
| `pyro` | staggered MAC smoke/fire step with buoyancy, vorticity confinement, scalar advection/diffusion and fuel reaction; dust, plume, electric-arc, cryo, frost and ember helpers |
| `drape` | analytic colliders (`Collider`, `Kinematic`) and height-field relaxation |

## Determinism

Every solver (`LiquidWorld`, `ImpactWorld`, `DrapeField`, `OceanWorld`,
`RivuletWorld`, `PyroWorld`) implements `core::Solver`: fixed-step `step`,
per-step `Receipt`, checkpoint/restore and a bit-exact `state_hash`. There are
no wall-clock reads, unseeded random draws or hash-map iteration orders; seeded
noise uses `montrs_math::Pcg32`. Degenerate input returns `FluidError` rather
than panicking.

## Verification

```bash
cargo fmt -p montrs-fluid
cargo clippy -p montrs-fluid --all-targets -- -D warnings
cargo test -p montrs-fluid
```

## License

Licensed under either of Apache License, Version 2.0 or MIT at your option.
