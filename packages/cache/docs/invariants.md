# Montrs-Cache Package Invariants

## 1. Responsibility
`montrs-cache` provides a deterministic, content-addressed cache for MontRS
build steps and task runs.

## 2. Invariants
- **Never Serve Stale Artifacts**: When key inputs, tool versions, or output
  fingerprints cannot be verified with certainty, the cache must miss.
- **Deterministic Keys**: Cache keys are a namespace plus the content hash of
  their inputs. Equivalent inputs produce equivalent keys.
- **Bounded Concurrency**: Concurrent readers/writers must be safe; locks are
  released even when a process fails.
- **No Hidden Environment Reads**: Cache inputs must be explicit. The cache
  must not silently include machine-specific state.

## 3. Boundary Definitions
- **In-Scope**: Input hashing, cache keys, manifest storage, freshness checks,
  output fingerprints, local cache stores.
- **Out-of-Scope**: Deciding which tasks exist, executing task commands, or
  interpreting project configuration.