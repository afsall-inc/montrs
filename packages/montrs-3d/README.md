# montrs-3d

Standalone wgpu 30 renderer for 3D scenes.

This crate does **not** depend on `montrs-renderer` (pinned to wgpu 0.19). It
owns its own `wgpu::Device`/`Queue` and its own shader pipeline, so 3D can move
to wgpu 30 independently of the 2D renderer stack.

## Status

Experimental placeholder. `Scene3D` accepts device/queue/config objects and
defines `render()`/`resize()`/`config()`, but real rendering is not yet
implemented (placeholder returns an error).

## License

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](https://www.apache.org/licenses/LICENSE-2.0))
- MIT license ([LICENSE-MIT](https://opensource.org/licenses/MIT))

at your option.
