# Montrs-math Package Invariants

## 1. Responsibility

`montrs-math` is the single math vocabulary for the MontRS 3D, physics, fluid
and film stack: vectors, quaternions, matrices, affine transforms, seeded
random numbers, low-discrepancy sampling, procedural noise, dense `f64`
linear algebra, exact time and colour primitives.

It replaces the duplicated `Vec3`/`Mat4` definitions that used to live in
`montrs-3d`, `montrs-fluid` and `montrs-modeling`.

## 2. Invariants

- **No MontRS dependencies**: `allowed_deps = []`. The crate must stay
  dependency-free (only `serde`, behind the optional `serde` feature) so it
  compiles unchanged for native targets and `wasm32-unknown-unknown`.
- **Deterministic**: no wall clock, no thread-local entropy, no unseeded
  randomness. Every sampler and noise function takes an explicit seed.
- **No panics on degenerate input**: normalization, inversion, factorisation,
  projection and shape-mismatched operations return `Option` instead.
- **Generic over `f32`/`f64`**: one implementation, two instantiations
  (`Vec3`/`DVec3`, `Mat4`/`DMat4`, `Quat`/`DQuat`, `Transform32`/`DTransform`).
- **Exactness where it matters**: dense solves, predicates and time use `f64`
  or integer/rational arithmetic.
- **Tested**: every public algorithm has a hermetic, seeded unit test.

## 3. Boundary Definitions

- **In-Scope**: scalar helpers, vectors, quaternions, matrices, transforms,
  RNG, sampling, noise, dense linear algebra (LU, QR, SVD, symmetric eigen),
  nanosecond/rational time, easing, linear-light colour and transfer functions.
- **Out-of-Scope**: geometry processing (`montrs-modeling`), scene data
  (`montrs-scene`), rendering or shading maths that needs GPU types
  (`montrs-3d`), simulation integrators (`montrs-physics`, `montrs-fluid`),
  grading transforms beyond colour primitives (`montrs-film`).
