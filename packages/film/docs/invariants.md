# Montrs-Film Package Invariants

## 1. Responsibility

`montrs-film` is the deterministic film layer of MontRS. It provides:

- exact-time timeline editing, beats/markers, takes/reels and keyframe curves;
- a non-linear editor with clip operations and undo/redo history;
- colour grading and render QA metrics;
- deterministic audio buffers, mixing, reverb, WAV I/O and analysis;
- character rigs, BVH motion capture, retargeting, IK, foot planting,
  monocular landmark solving and visemes;
- deterministic frame-sequence encoding.

## 2. Invariants

- **Pure Rust**: no C/C++ FFI, no vendored or copied third-party source, no
  `unsafe` (`#![forbid(unsafe_code)]`). Behaviour is reimplemented from first
  principles.
- **Allowed dependencies**: only `montrs-math`, `montrs-scene`, `serde`,
  `serde_json` and `thiserror`. The package metadata allows `montrs-math` and
  `montrs-scene`; no renderer, GPU, audio or ML crate may be added.
- **Deterministic**: single-threaded, no wall-clock time, no unseeded RNG, no
  iteration over hash maps. Seeded randomness uses `montrs_math::Pcg32`.
- **Exact time**: all timeline, edit, audio and viseme queries take
  `montrs_math::Nanos` and are pure functions of that time; sampling never
  reads a clock.
- **Typed errors**: degenerate or non-finite input returns a package error
  variant instead of panicking; no `unwrap()` on user-controlled data.
- **Serde**: public data types derive `Serialize`/`Deserialize` where they are
  part of a project document or exchange format (BVH clips, poses, grades,
  edit documents).
- **CPU only**: no GPU work in this package, so tests are hermetic and
  deterministic.

## 3. Boundaries

- Rendering, scene graph and materials live in `montrs-3d` and `montrs-scene`;
  `montrs-film` only produces and consumes plain data (poses, clips, frames,
  audio buffers, grade parameters).
- Physics live in `montrs-physics`; `montrs-film` does not simulate bodies.
- No file-system I/O beyond explicit encode/decode helpers; WAV and frame
  codecs operate on byte slices/`Vec<u8>`.
