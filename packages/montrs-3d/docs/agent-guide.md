# Agent Guide: montrs-3d

## Core Concepts
Standalone wgpu 30 renderer for 3D scenes. Does not depend on
`montrs-renderer` (wgpu 0.19).

### Available APIs
- **Scene3D** — stub renderer holding device/queue/pipeline and a
  `SurfaceConfig`.
- **Vec3 / Mat4** — math primitives for positions, transforms, and
  perspective projection.

### Usage
- Construct with `Scene3D::new(device, queue, format, width, height)`.
- `resize(width, height)` updates the surface config.
- `render(&TextureView)` currently returns an error until the wgpu 30
  pipeline lands.

## Important Rules
- Never add a dependency on `montrs-renderer`.
- Depend on wgpu 30 directly, not through the 2D renderer stack.
- Keep placeholder APIs honest: return errors, never panic.
- Tests are required for all math primitives.
