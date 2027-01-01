# montrs-physics

Deterministic simulation for MontRS, written in 100% pure Rust (no C/C++
FFI, no vendored third-party source, no GPU, no threads). It targets laptops
and integrated GPUs by staying CPU-only and allocation-light; every solver has
a pure CPU reference path.

## Modules

| Module | Contents |
|--------|----------|
| `core` | fixed-step `Solver` contract, `StepConfig`, per-step `Receipt`, versioned `CheckpointWriter`/`CheckpointReader`, `fnv1a64` and `hash_f64s` |
| `spatial` | deterministic broadphase: uniform grid, sweep-and-prune, BVH, pair traversal |
| `contact` | collision geometry, persistent manifolds, BVH, mesh queries, convex solids and planar cuts (`ConvexSolid`) |
| `rigid` | rigid bodies, shapes, GJK/EPA narrowphase, sequential-impulse solver with friction and restitution |
| `fracture` | Voronoi, ceramic, glass, splinter, talus and spall fracture with volume conservation |
| `deform` | plastic hinge, crumple (Gauss-Newton relaxation) and sheet-metal deformation |
| `cloth` | XPBD cloth meshes, bending, shear classification, collision, tailoring, AVBD blocks |
| `hair` | Cosserat rods with Van Wyk volume preservation, twist frames and grooming (shorten, curl, clump, frizz) |
| `soft` | Cartesian finite-cell (FCM) hexahedral hyperelastic solids with occupancy fractions and pinned layers |
| `mpm` | MLS-MPM with elastic, snow (singular-value clamp), sand (Drucker-Prager), fluid and viscous materials |
| `particles` | deterministic emitters and particle integration |
| `sand` | two-phase heightfield (grains + water) with drag exchange, angle-of-repose avalanching and aeolian ripples |
| `organic` | trees, branches, leaves and grooming |

## Determinism

Every solver implements `montrs_physics::core::Solver`: fixed timesteps only,
no wall-clock reads, no unseeded randomness (seeded construction uses
`montrs_math::SplitMix64`), stable ordering (no hash-map iteration), typed
errors instead of panics, lossless checkpoints and a bit-exact `state_hash`.
Degenerate input returns a typed error (`HairError`, `MpmError`, `SandError`,
`SoftError`, ...).

## Verification

```bash
cargo fmt -p montrs-physics
cargo clippy -p montrs-physics --all-targets -- -D warnings
cargo test -p montrs-physics
```

## License

Apache-2.0 OR MIT.
