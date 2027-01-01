# montrs-physics invariants

These rules are enforced by review and by the test suite.

## Solver contract

Every simulation type implements `montrs_physics::core::Solver`:

1. **Fixed timestep.** `step` takes a `StepConfig`; it never reads a clock.
   Internal substepping is deterministic and derived from the configuration
   and state (for example a CFL bound), never from the wall clock.
2. **Seeded randomness only.** Constructors that scatter particles take an
   explicit seed and use `montrs_math::SplitMix64`. There is no global RNG.
3. **Stable ordering.** State lives in `Vec`s in a fixed order. No solver
   iterates a `HashMap` or `HashSet`.
4. **Lossless checkpoints.** `checkpoint` writes a magic word, parameters and
   state through `CheckpointWriter` (versioned, length-prefixed, checksummed).
   `restore` validates every field and rejects malformed input with a typed
   `CheckpointError`; it never panics on untrusted bytes. Restoring a
   checkpoint reproduces the exact `state_hash`.
5. **Receipts.** `step` returns a `Receipt` with the step index, timestep,
   maximum constraint residual, iteration count, convergence flag and state
   hash. An invalid `StepConfig` returns a non-converged receipt and leaves
   the state untouched.
6. **Typed errors.** Invalid parameters, indices and geometry return typed
   errors (`HairError`, `MpmError`, `SandError`, `SoftError`, ...). No
   solver panics on user input, and every module has `#![forbid(unsafe_code)]`
   at crate level.

## Physics invariants

- **Mass conservation.** Cloth, fracture, sand, soft bodies and MPM conserve
  mass under closed boundaries; fracture conserves volume through planar cuts.
- **Contact correctness.** Convex cuts orient cap triangles so volume is
  conserved; GJK normals point from A to B; EPA reports the penetration depth
  and a unit normal.
- **Stability limits.** Explicit schemes (MPM, soft bodies, sand shallow flow,
  XPBD bends) clamp or substep to stay within their CFL/stability bounds and
  report non-finite residuals instead of propagating NaN.
- **Determinism.** Stepping twice from the same state (or from a restored
  checkpoint) yields identical hashes and receipts.

## Tests

All tests are hermetic, deterministic and CPU-only; no GPU, threads or
network are used. Seeded construction makes every assertion reproducible.
