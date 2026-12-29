# Montrs-Test-Macros Package Invariants

## 1. Responsibility
`montrs-test-macros` provides procedural macros for the MontRS deterministic
test fabric.

## 2. Invariants
- **Thin Expansion**: Macros expand to ordinary test code using
  `montrs-test`; they must not introduce a separate runtime or hidden global
  state.
- **Explicit Spec**: `#[montrs::test]` uses `crate::build_spec` by default and
  accepts an explicit spec factory; generated tests never guess an app.
- **Predictable Names**: Generated items use stable, documented names so
  failures are readable.
- **No Business Logic**: Macros generate plumbing only; assertions and app
  behavior stay in user code.

## 3. Boundary Definitions
- **In-Scope**: `test` attribute expansion and app smoke-suite generation.
- **Out-of-Scope**: Test execution, browser automation, fixtures, assertions,
  or project configuration.