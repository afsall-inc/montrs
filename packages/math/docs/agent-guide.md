# Agent Guide: montrs-math

## Core Concepts

Shared deterministic math for the MontRS 3D, physics, fluid and film stack.
No MontRS dependencies, no required external crates, no panics on degenerate
input.

### Available APIs

- **Scalars** — `Scalar` trait (`f32`/`f64`), `clamp`, `saturate`, `lerp`,
  `remap`, `smoothstep`.
- **Vectors** — `Vector2`/`Vector3`/`Vector4` with `Vec*` (`f32`) and
  `DVec*` (`f64`) aliases; `dot`, `cross`, `length`, `try_normalize`,
  `normalize_or_zero`, `lerp`, `min_components`, `max_components`.
- **Rotations** — `Quaternion` (`Quat`/`DQuat`): `from_axis_angle`,
  `from_rotation_arc`, `mul_quat`, `rotate`, `to_matrix3`, `slerp`.
- **Matrices** — `Matrix3`/`Matrix4` (`Mat3`/`DMat3`, `Mat4`/`DMat4`),
  column-major; `from_trs`, `try_inverse`, `determinant`, `transpose`,
  `perspective`, `look_at`, `transform_point`, `transform_vector`.
- **Transforms** — `Transform` (`Transform32`/`DTransform`) decomposed
  translation/rotation/scale with `to_matrix4` and `then`.
- **RNG** — `SplitMix64` (seeding, forking), `Pcg32` (streams,
  `next_bounded`).
- **Sampling** — `halton`, `halton3`, `r2`, `sobol2` (Owen-scrambled),
  `stratified`, `concentric_disk`, `cosine_hemisphere`, `uniform_sphere`,
  `uniform_cone`, `orthonormal_basis`.
- **Noise** — `hash_u32`, `hash3`, `perlin2`, `perlin3`, `fbm2`, `fbm3`,
  `ridged3`, `worley2`, `worley3`.
- **Linear algebra** — `Matrix` (row-major `f64`), `Lu`, `Qr`, `Svd`, `Eigen`.
- **Time** — `Nanos`, `Rational`, `FrameRate`, `Ease`.
- **Colour** — `Rgb`, `Rgba`, sRGB transfer functions, Rec.709 luminance,
  CIE XYZ, `l_star`.

### Usage

```rust
use montrs_math::{DVec3, DMat4, DQuat, Pcg32, sobol2, FrameRate, Nanos};

let q = DQuat::from_axis_angle(DVec3::new(0.0, 1.0, 0.0), 0.5);
let m = DMat4::from_trs(DVec3::new(1.0, 0.0, 0.0), q, DVec3::new(1.0, 1.0, 1.0));
let p = m.transform_point(DVec3::new(0.0, 0.0, 1.0));

let mut rng = Pcg32::new(42, 1);
let jitter = rng.next_f64();
let sample = sobol2(7, 1234);

let frame = FrameRate::ntsc().frame_index(Nanos::from_secs(2));
```

## Important Rules

- Never add a MontRS dependency to this crate.
- Never introduce a wall clock or an unseeded RNG.
- Fallible operations must return `Option`/`Result`; never panic on
  degenerate input.
- Keep the `f32` and `f64` instantiations in sync: implement generically over
  `Scalar`, do not fork the code.
- New algorithms require hermetic, seeded unit tests.
