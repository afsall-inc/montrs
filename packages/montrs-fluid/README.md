# montrs-fluid

Particle dynamics and fluid simulation primitives.

This crate provides a small, ergonomic API for deterministic particle
systems (Euler integration, gravity, damping). It is independent of any
rendering pipeline and can be used to build larger fluid/soft‑body
simulations on top of `montrs-3d` or without it.

## Status

Core structures (`Vec3`, `Particle`, `ParticleSystem`) are implemented and
feature‑tested. Renderer integration is a future milestone.

## License

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](https://www.apache.org/licenses/LICENSE-2.0))
- MIT license ([LICENSE-MIT](https://opensource.org/licenses/MIT))

at your option.
