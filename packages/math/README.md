# montrs-math

Shared deterministic math for the MontRS 3D, physics, fluid and film stack.

- Vectors, quaternions, matrices and affine transforms, generic over `f32`
  and `f64` (`Vec3`/`DVec3`, `Mat4`/`DMat4`, `Quat`/`DQuat`).
- Seeded RNG (`SplitMix64`, `Pcg32`) and low-discrepancy sampling (Halton,
  R2, Owen-scrambled Sobol, stratified, hemisphere/sphere/cone mappings).
- Procedural noise (Perlin, fBm, ridged, Worley) that matches bit-for-bit
  between native and WASM builds.
- Dense `f64` linear algebra: LU, Householder QR, one-sided Jacobi SVD and
  symmetric Jacobi eigen-decomposition.
- Exact time (`Nanos`, `Rational`, `FrameRate`) and easing curves.
- Linear-light colour, sRGB transfer functions, Rec.709 and CIE XYZ.

No MontRS dependencies, no required external crates, and no panics on
degenerate input: fallible operations return `Option`.

## License

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](https://www.apache.org/licenses/LICENSE-2.0))
- MIT license ([LICENSE-MIT](https://opensource.org/licenses/MIT))

at your option.
