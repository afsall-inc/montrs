# Montrs-Scm Package Invariants

## 1. Responsibility
`montrs-scm` provides minimal, deterministic git change detection for MontRS
tooling.

## 2. Invariants
- **Stable Output**: Changed paths are sorted, deduplicated, repo-relative, and
  use `/` separators.
- **Graceful Absence**: Outside a git repository, `is_repo` is false and change
  detection returns an empty set so callers can run all work.
- **No Git Library**: The crate shells out to the installed `git` binary and
  returns actionable `AgentError` codes when git is unavailable or fails.
- **No Mutations**: This crate reads repository state only; it never mutates
  git state.

## 3. Boundary Definitions
- **In-Scope**: Repository detection, HEAD lookup, changed-file discovery.
- **Out-of-Scope**: Task selection, caching, project configuration, or
  interpreting the meaning of a change.