# Montrs-Print Package Invariants

## 1. Responsibility
`montrs-print` provides 3D-print preparation analysis and mesh export built on
top of `montrs-modeling`.

## 2. Invariants
- **Modeling-Only Dependency**: This crate may depend on `montrs-modeling` but
  never on rendering or CLI crates.
- **Deterministic Output**: The same mesh and settings must produce
  byte-identical export output and analysis results.
- **Validated Settings**: Print settings must be finite and positive; invalid
  settings return `PrintError::InvalidSettings`.
- **No Panics on Empty Meshes**: Export and analysis of an empty mesh return
  `PrintError::EmptyMesh`.

## 3. Boundary Definitions
- **In-Scope**: Printability analysis, bounding-box fit, overhang ratio,
  binary/ASCII STL export, OBJ export, export stubs for GLB/3MF.
- **Out-of-Scope**: Mesh construction and modeling operations (owned by
  `montrs-modeling`), rendering, WASM bindings (owned by `montrs-wasm`).