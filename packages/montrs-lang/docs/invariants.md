# Montrs-Lang Package Invariants

## 1. Responsibility
`montrs-lang` parses and evaluates the declarative pipe modeling language for
MontRS on top of `montrs-modeling`.

## 2. Invariants
- **Modeling-Only Dependency**: This crate may depend on `montrs-modeling` but
  never on rendering, print, or CLI crates.
- **Deterministic Evaluation**: The same script and inputs must yield identical
  meshes on every run.
- **Positional Diagnostics**: Every parse and evaluation error must report the
  1-based line number where it occurred.
- **No Panics on Malformed Input**: Invalid scripts must return `LangError`.
- **Explicit Unsupported Errors**: Language features that are parsed but not yet
  implemented must return `LangError::Unsupported`, never panic.

## 3. Boundary Definitions
- **In-Scope**: Tokenization, statement parsing, pipeline evaluation, variable
  environment, primitive constructors, transform operations.
- **Out-of-Scope**: Boolean/solid modeling kernel algorithms (owned by
  `montrs-modeling`), file I/O, export formats.