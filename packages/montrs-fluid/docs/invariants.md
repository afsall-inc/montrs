# Montrs-Fluid Package Invariants

## 1. Responsibility
`montrs-fluid` provides a lightweight CPU-side particle/fluid simulation
library with Euler integration, usable from any MontRS target.

## 2. Invariants
- **No montrs-renderer Dependency**: This crate must not depend on
  `montrs-renderer`; it may depend on wgpu 30 directly for future GPU
  offloading.
- **Deterministic Simulation**: Given the same initial particles and time
  steps, `update` must produce identical results on every run.
- **No Panics on Empty State**: Simulating an empty particle system must be a
  no-op, never a panic.

## 3. Boundary Definitions
- **In-Scope**: Vector math, particle storage, Euler integration step, spawn
  helpers.
- **Out-of-Scope**: Rendering (belongs to `montrs-3d` or `montrs-renderer`),
  window management, input handling.
