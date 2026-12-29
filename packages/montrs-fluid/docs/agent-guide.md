# Agent Guide: montrs-fluid

## Core Concepts
Lightweight CPU-side particle/fluid simulation with Euler integration.

### Available APIs
- **Vec3** — 3D vector math (`plus`, `scale`, `dot`, `length`,
  `normalized`).
- **Particle** — position, velocity, mass, lifetime.
- **ParticleSystem** — container with `spawn` and `update(dt)`.

### Usage
```rust
let mut sys = ParticleSystem::new();
sys.spawn(Vec3::new(0.0, 10.0, 0.0), Vec3::zero(), 1.0);
sys.update(0.016);
```

## Important Rules
- Never depend on `montrs-renderer`.
- Simulation must be deterministic: same inputs produce same outputs.
- Empty systems must be a no-op, never a panic.
- Tests are required for all math primitives and integration steps.
