# montrs-scene Invariants

## 1. Responsibility

`montrs-scene` (layer 2) is the scene data layer of the MontRS 3D stack. It
owns the description of a scene and its assets: node graph, meshes, materials,
textures, cameras, lights, skins/clips, container formats and glTF/GLB
interchange. It never touches a GPU.

## 2. Invariants

- **Pure data, no GPU**: no rendering or graphics API calls.
- **Pure Rust**: no C/C++ FFI, no vendored third-party source, no external
  crates beyond `montrs-math`, `montrs-modeling`, `serde`, `serde_json` and
  `thiserror`.
- **Stable ids**: asset ids and `NodeId`s are monotonic and never reused.
- **Deterministic ordering**: collections iterate by ascending id, children in
  attachment order, name maps are `BTreeMap`s; no wall clock, threads or
  unseeded randomness.
- **No panics in public APIs**: degenerate input returns `Option` or a
  `thiserror` error; no `todo!()`/`unimplemented!()`.
- **Validated at the boundary**: `Scene::add_*` validates assets;
  `Scene::validate` checks every asset and cross-reference; remove-unused
  helpers refuse while anything still references the asset.
- **Conventions**: right-handed, `-Z` forward, `+Y` up, metres; clip-space
  depth `[0, 1]`; transforms `f64`, payloads `f32`/8-bit.
- **Containers are self-describing and checksummed**: `.mrsmesh` / `.mrstex`
  blobs carry magic, version, compression, length and CRC-32.
- **glTF/GLB never panics on malformed input** and reports descriptive
  `GltfError` values; unsupported valid features return
  `GltfError::Unsupported`.

## 3. Boundary Definitions

- **In-Scope**: scene graph, camera/light/material/texture/mesh/rig data,
  validation, containers, quantization, modeling interop, glTF/GLB JSON and
  GLB import/export, PNG encoding/decoding (stored DEFLATE) for glTF images.
- **Out-of-Scope**: GPU resources and render passes (`montrs-3d`), file-system
  and network I/O (callers supply bytes/paths), external glTF/JPEG codecs,
  glTF extensions (lights, animations, sparse accessors, Draco), physics,
  glTF scene selection/named scene preservation.

## 4. Testing Rules

- Tests must be hermetic, deterministic and fast (no network, filesystem
  writes into the repo, wall clock or unseeded RNG).
- Cover malformed input paths as well as round-trips.
- New container/format behaviour needs a round-trip test and a rejection test.
- glTF changes must keep `glb_roundtrip_preserves_core_data` and
  `malformed_inputs_are_rejected` passing.
- Run the full package gate: `cargo fmt -p montrs-scene`,
  `cargo clippy -p montrs-scene --all-targets -- -D warnings`,
  `cargo test -p montrs-scene`.
