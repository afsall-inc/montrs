# Montrs-Wasm Package Invariants

## 1. Responsibility
`montrs-wasm` exposes `montrs-modeling` and `montrs-print` functionality to
WebAssembly/JavaScript consumers.

## 2. Invariants
- **Thin Binding Layer**: The crate must delegate geometry and export logic to
  `montrs-modeling` / `montrs-print`; it must not duplicate kernel algorithms.
- **Pure Functions Testable Natively**: Every WASM entry point must have a
  pure-Rust helper that can be unit-tested on native targets.
- **Errors Never Panic Across the Boundary**: Invalid JSON input returns an
  error, never a panic.
- **Deterministic Results**: Identical JSON inputs must yield identical
  outputs across native and WASM targets.

## 3. Boundary Definitions
- **In-Scope**: `wasm-bindgen` wrappers, JSON mesh parsing, pipe-language
  evaluation, transactional sessions, analysis/DFM and export bridge functions,
  DXF/STEP CAD bridge functions.
- **Out-of-Scope**: Mesh modeling algorithms, print analysis implementation,
  UI or server integration.