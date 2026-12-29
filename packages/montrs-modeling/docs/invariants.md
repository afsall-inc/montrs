# Montrs-Modeling Package Invariants

## 1. Responsibility
`montrs-modeling` provides the foundational polyhedral B-Rep mesh data model,
primitives, and modeling operations for MontRS.

## 2. Invariants
- **No Montrs Dependency**: This crate must not depend on any other MontRS
  workspace package.
- **Deterministic Geometry**: Modeling operations must be deterministic: the
  same input mesh and parameters produce identical output.
- **No Panics on Empty Input**: Query and analysis helpers reject empty or
  malformed meshes with an error instead of panicking.
- **Finite Coordinates**: Mesh vertices must reject NaN and infinite values.

## 3. Boundary Definitions
- **In-Scope**: Vector math, mesh topology, face/material/tag data, analytic
  surface descriptors, scene state, modeling operation entry points.
- **Out-of-Scope**: Rendering, file I/O, print preparation, and WASM bindings.