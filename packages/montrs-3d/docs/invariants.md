# Montrs-3d Package Invariants

## 1. Responsibility
`montrs-3d` provides a standalone wgpu 30 renderer for 3D scenes. It owns its
own `wgpu::Device`/`Queue` and shader pipeline, independent of the 2D renderer
stack.

## 2. Invariants
- **No montrs-renderer Dependency**: This crate must not depend on
  `montrs-renderer` (pinned to wgpu 0.19). It depends on wgpu 30 directly.
- **Self-Contained Device/Queue**: The renderer owns its device and queue; it
  must not borrow them from other crates.
- **Placeholder Honesty**: Until the wgpu 30 pipeline is implemented, public
  APIs must clearly signal "not yet implemented" instead of panicking.

## 3. Boundary Definitions
- **In-Scope**: 3D math primitives (Vec3, Mat4), surface configuration, scene
  stubs, wgpu 30 render pipeline scaffolding.
- **Out-of-Scope**: 2D rendering (belongs to `montrs-renderer`), window
  management (belongs to `montrs-desktop`), CSS/DOM rendering.
