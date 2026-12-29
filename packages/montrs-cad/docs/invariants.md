# Montrs-Cad Package Invariants

## 1. Responsibility
`montrs-cad` provides 2D profile construction, extrusion into polyhedral
meshes, and CAD export entry points for MontRS.

## 2. Invariants
- **Modeling-Only Dependency**: This crate may depend on `montrs-modeling` but
  never on rendering, print, or CLI crates.
- **Validated Profiles**: Profiles require at least 3 finite points with
  non-zero area; invalid profiles return `CadError::Profile`.
- **CCW Normalization**: Closed profiles are stored counter-clockwise so that
  extrusions face outward.
- **Positive Extrusion Height**: `extrude` rejects non-finite or non-positive
  heights with `CadError::Height`.

## 3. Boundary Definitions
- **In-Scope**: 2D profile types, rectangle/circle profiles, prism extrusion,
  DXF/SVG profile import and export, 2D cross-section extraction, STEP AP214
  faceted B-Rep export and import.
- **Out-of-Scope**: Mesh modeling operations (owned by `montrs-modeling`),
  rendering, print analysis, WASM bindings.