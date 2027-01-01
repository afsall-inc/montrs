# Agent Guide: montrs-scene

## Core concepts

- **`Scene`** (`scene`): single owned container for a `NodeArena` and asset
  tables (`Mesh`, `Texture`, `Material`, `Camera`, `Light`, `Skin`,
  `AnimationClip`). Ids ascend per kind and are never reused. `validate()`
  checks all assets and cross-references; `world_bounds()` transforms visible
  mesh bounds through the hierarchy (honouring ancestor visibility).
- **`NodeArena`** (`node`): nodes have a local `DTransform`, optional parent,
  ordered children, `NodeAttachments` (mesh, material override, skin, camera,
  light) and a `visible` flag that applies to the subtree.
- **`Mesh`** (`mesh`): one shared `indices: Vec<u32>` carved into
  `PrimitiveGroup`s (topology + material), plus optional vertex attributes,
  skin weights and morph targets.
- **`Material`** (`material`): OpenPBR-style parameters, `TextureSlot`
  bindings and `MaskSlot` bindings; `MaterialLibrary` owns validated materials
  with unique non-empty names.
- **`Texture`** (`texture`): U8 or F32 pixels, `ColorSpace`, `Sampler` and
  deterministic CPU reference sampling.
- **`Camera`** (`camera`): projection, `SensorSize`, optional `DepthOfField`
  and `Exposure` (EV100 / scene luminance).
- **`gltf`**: `to_glb`/`from_glb` and `to_gltf_json`/`from_gltf_json`.

## Module / API map

| Area | Key items |
| :--- | :--- |
| `scene` | `Scene::{new, add_mesh, add_material, add_texture, add_camera, add_light, add_skin, add_clip, set_*, validate, flatten, world_bounds, remove_unused_*}` |
| `node` | `NodeArena::{insert, insert_default, set_parent, set_local, get, get_mut, traverse, flatten, world_matrix, validate}`, `NodeId` |
| `mesh` | `Mesh::{new, triangles, add_group, validate, transform, compute_normals, merge, bounds}`, `Bounds`, `Topology`; `mesh::container::{encode_mesh, decode_mesh}`; `mesh::quantize::*`; `mesh::interop::*` |
| `material` | `Material::{new, with_base_color, metal, set_texture, set_mask, validate}`, `MaterialLibrary`, `TextureSlot`, `MaskSlot`, `AlphaMode` |
| `texture` | `Texture::{new, solid, solid_srgb, texel, sample, sample_color, validate}`, `Sampler`, `Pixels`, `ColorSpace`; `encode_texture`/`decode_texture` |
| `camera` | `Camera::{new, perspective, orthographic, projection_matrix, view_matrix, ray, ray_through_pixel, project}`, `Exposure`, `DepthOfField`, `SensorSize` |
| `light` | `Light::{point, spot, area, distant, environment}`, `LightKind`, `LightUnits`, `light::ies::*` |
| `rig` | `Skin`, `Joint`, `SkinWeights`, `MorphTarget`, `AnimationClip`, `Track`, `Keyframe` |
| `codec` | `ByteReader`, `ByteWriter`, `seal_container`, `open_container`, `read_sections`, `Compression` |
| `gltf` | `to_glb`, `from_glb`, `to_gltf_json`, `from_gltf_json`, `GltfError` |

## Typical usage

```rust
use montrs_scene::{gltf, scene::Scene};

let mut scene = Scene::new();
// build assets/nodes...
scene.validate()?;

let glb = gltf::to_glb(&scene)?;          // binary GLB
let json = gltf::to_gltf_json(&scene)?;   // JSON + base64 data URIs
let back = gltf::from_glb(&glb)?;         // validated Scene
```

## glTF mapping notes (keep in sync with `src/gltf.rs`)

- Nodes: TRS or affine matrix (decomposed to TRS, shear dropped); hierarchy;
  mesh/camera/skin attachments. Visibility is not representable (imports
  visible); node material override is not representable.
- Meshes: triangle primitives only; attributes `POSITION`, `NORMAL`,
  `TANGENT`, `TEXCOORD_0`, `COLOR_0`, `JOINTS_0`, `WEIGHTS_0`; indices
  `u8`/`u16`/`u32` (exported as `u16` when possible, else `u32`). Non-triangle
  groups are skipped on export; non-triangle primitive modes are rejected on
  import. Second UV sets, morph targets and extra joint sets are not mapped.
- Materials: `baseColorFactor`, `baseColorTexture`, `metallicFactor`,
  `roughnessFactor`, `metallicRoughnessTexture` (mapped to/from
  `BaseMetalness` green + `BaseRoughness` blue masks), normal/occlusion/
  emissive textures, `emissiveFactor`, `alphaMode`/`alphaCutoff`,
  `doubleSided`. OpenPBR extras, masks other than metallic/roughness, UV
  transforms and patterns are not exported. Emissive strength > 1 is folded
  into the factor and clamped.
- Textures/images: RGBA8 PNG using stored (uncompressed) DEFLATE. Compressed
  PNG and JPEG are rejected with `GltfError::Unsupported`. Imported image
  colour space is inferred from material usage (`Srgb` for base colour /
  emissive, `Data` for normal/occlusion/metallic-roughness, else `Linear`).
  Anisotropy is not representable.
- Cameras: perspective/orthographic; missing perspective `aspectRatio`
  imports as `1.0`, missing `zfar` as `max(znear, 1) * 1000`.
- Skins: joint nodes, optional skeleton root and inverse bind matrices.
- Lights, animation clips, glTF scenes selection and extensions are not
  imported/exported.

## Rules for agents

- Only edit files under `packages/montrs-scene/`; do not add dependencies.
- Do not add licence headers (a repo script does it).
- Never run `--workspace` cargo commands or `cargo clean`.
- Keep public APIs panic-free and deterministic; use `BTreeMap`, never
  hash-map iteration order.
- After changes run `cargo fmt -p montrs-scene`,
  `cargo clippy -p montrs-scene --all-targets -- -D warnings`,
  `cargo test -p montrs-scene`.
