# montrs-scene

`montrs-scene` is the data layer (layer 2) of the MontRS 3D stack. It owns
what a scene *is* and how it is stored; it never touches a GPU. `montrs-3d`
renders it.

## Modules

| Module | Responsibility |
| :--- | :--- |
| `scene` | `Scene`: node graph plus meshes, materials, textures, cameras, lights, skins, clips; validation, world bounds and safe removal. |
| `node` | `NodeArena`: stable never-reused `NodeId`s, hierarchy, local/world transforms, deterministic traversal and dirty tracking. |
| `mesh` | `Mesh`: positions/normals/tangents/UVs/colours, shared indices with groups, bounds, transform, merge, `.mrsmesh` container, quantization, `montrs-modeling` interop. |
| `material` | OpenPBR-style `Material`, 23 mask slots, texture bindings, alpha modes and `MaterialLibrary`. |
| `texture` | `Texture` pixel data, samplers, CPU reference sampling, procedural generators and the `.mrstex` container. |
| `camera` | Perspective/orthographic cameras, sensors, exposure, depth of field, projection and ray helpers. |
| `light` | Point/spot/area/distant/environment lights, photometric units and IES profiles (`light::ies`). |
| `rig` | Skins, skin weights, morph targets and deterministic animation clips. |
| `pattern` | Procedural material pattern descriptors. |
| `checksum` | CRC-32, Adler-32 and FNV-1a-64 shared by the containers and PNG codec. |
| `codec` | Versioned/checksummed container framing, sections, byte reader/writer and deterministic PackBits compression. |
| `gltf` | Hand-written glTF 2.0 JSON and GLB import/export (nodes, meshes, accessors, buffers, PBR materials, textures, cameras, skins). |

## Conventions

- Right-handed, `-Z` forward, `+Y` up, metres; clip-space depth is `[0, 1]`.
- Scene-graph transforms are `f64`; mesh/texture payloads are `f32` or 8-bit.
- Iteration is deterministic everywhere (ascending ids, insertion-ordered
  children, `BTreeMap`s, no wall clock, no unseeded randomness).
- Fallible operations return `Option` or a `thiserror` error; public APIs do
  not panic on degenerate input.

## Quick start

```rust
use montrs_math::Vec3;
use montrs_scene::{material::Material, mesh::Mesh, scene::Scene};

let mut scene = Scene::new();
let material = scene.add_material(Material::new("steel")).unwrap();
let mesh = scene
    .add_mesh(
        Mesh::triangles(
            "tri",
            vec![
                Vec3::zero(),
                Vec3::new(1.0, 0.0, 0.0),
                Vec3::new(0.0, 1.0, 0.0),
            ],
            vec![0, 1, 2],
            Some(material),
        )
        .unwrap(),
    )
    .unwrap();
let node = scene.nodes_mut().insert_default("root").unwrap();
scene.set_mesh(node, Some(mesh)).unwrap();
scene.validate().unwrap();

let glb = montrs_scene::gltf::to_glb(&scene).unwrap();
let roundtripped = montrs_scene::gltf::from_glb(&glb).unwrap();
```

## Verification

```bash
cargo fmt -p montrs-scene
cargo clippy -p montrs-scene --all-targets -- -D warnings
cargo test -p montrs-scene
```

See `docs/invariants.md` and `docs/agent-guide.md`.
