# Agent Guide: montrs-film

## Core Concepts

`montrs-film` is the deterministic film layer: timeline, editor, grade, QA,
audio and character. All time is exact nanoseconds (`montrs_math::Nanos`);
nothing reads a wall clock or an unseeded random source.

## Module Map

- `timeline` - `Nanos` helpers, frame/timecode conversion, keyframes,
  beats/markers, takes and reels.
- `edit` - `EditTrack`, `EditClip`, operations (insert, overwrite, trim, slip,
  roll, ripple, razor) and `History` for undo/redo.
- `grade` - colour grade parameters, transfer functions, lift/gamma/gain,
  saturation/contrast and curves.
- `qa` - PSNR/SSIM-style metrics, histograms, clipping/banding/flicker checks.
- `codec` - frame header/sequence encode/decode with checksums.
- `audio` - `AudioBuffer`, deterministic `mix`, `reverb`, `wav` read/write and
  analysis (onsets, beats, pitch, loudness).
- `character` - canonical 22-joint humanoid rig (`Joint`, `CharacterRig`,
  `CharacterPose`, `forward_kinematics`), BVH (`parse_bvh`, `write_bvh`,
  `BvhClip::from_rig`), solvers (`solve_two_bone`, `retarget`, `foot_plant`,
  `solve_monocular`), visemes (`Viseme`, `VisemeWeights`, `VisemeTrack`,
  `phoneme_to_viseme`, `text_to_visemes`).

## Character Example

```rust
use montrs_film::character::{CharacterPose, CharacterRig, Joint, joint_positions};

let rig = CharacterRig::canonical();
let mut pose = CharacterPose::rest(&rig);
pose.translate_root(montrs_math::DVec3::new(0.0, 0.0, 1.0));
let positions = joint_positions(&rig, &pose);
assert!(positions[Joint::Head.index()].y > positions[Joint::Hips.index()].y);
```

BVH clips store degrees; rotations are composed left to right in declared
channel order. Retargeting matches joints by name (`Joint::from_name` handles
`mixamorig:*`, `.L`/`.R` suffixes, `Bip01` prefixes and similar).

Monocular solving recovers 2D reprojection and bone lengths; depth along a
single ray is inherently ambiguous, so the solver picks the sphere intersection
closest to the rest-pose predicted bone direction.

## Verification

```bash
cargo fmt -p montrs-film
cargo clippy -p montrs-film --all-targets -- -D warnings
cargo test -p montrs-film
```
