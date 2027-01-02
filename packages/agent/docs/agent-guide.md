# Agent Usage Guide for montrs-agent

This document explains how agents should interact with the `montrs-agent` package and the files it generates.

## The `.agent` Super Folder

The root `.agent` folder is the primary interface for agents. It contains:

### `agent.json`
The project snapshot. It includes:
- `structure`: A flat list of files in the project (excluding `.git`, `target`, etc.).
- `plates`: High-level summaries of all MontRS plates found in the app.
- `routes`: All registered loaders and actions with their input/output validators.
- `documentation_snippets`: Relevant guides (architecture, debugging) for quick context.

### `tools.json`
Definitions of available CLI tools as function calls. Agents should use these to execute commands on behalf of the user.

### `errorfiles/`
A versioned repository of errors.
- `v1/`, `v2/`, etc.: Directories representing the version of the error record.
- `<error-id>.json`: A structured record of a specific error.

## Error Handling Flow

When an agent encounters an error (e.g., a build failure reported by the CLI):

1. **Read the Error**: Look for the latest entry in `.agent/errorfiles/`.
2. **Analyze Context**: The `detail` field provides the file, line, column, and code context.
3. **Check History**: If the error has a history, look at previous versions to see if similar fixes were attempted.
4. **Propose Fix**: Based on the `agent_metadata` (if available) and the code context, propose a fix.
5. **Verify**: Run the build/test command again.
6. **Record Resolution**: Once fixed, the CLI will call `resolve_error` to create a new version with the diff.

## Best Practices for Agents

- **Prefer `agent.json` over scanning the whole disk**: It's faster and contains pre-filtered information.
- **Use the `subsystem` metadata**: When an error occurs, the `subsystem` field in `AgentError` metadata helps pinpoint which part of the framework is complaining.
- **Leverage `suggested_fixes`**: These are human-authored hints specifically for resolving common issues in that subsystem.

## Typed Skills

Skills live in `packages/<pkg>/skills/<name>.toml` as typed executable
manifests, co-located with the package they configure. Steps are `ask`,
`command`, `check`, and `note`. The CLI validates unknown fields, empty steps,
and file-name/skill-name matches at load time.

- List: `montrs agent skills`
- Inspect: `montrs agent skills --name <skill>`
- Run: `montrs agent skills --name <skill> --run [--input key=value]`

`command` and `check` steps pass or fail deterministically. `ask` steps report
missing input instead of guessing. See `docs/agent/skills.md`.

## Package Boundary Checks

`montrs agent check` validates `[package.metadata.montrs]` in every package:
descriptions must be non-empty, `layer` must be `0-3`, `allowed_deps` must
exist, normal `montrs-*` dependencies must be listed and may only target the
same or a lower layer, and allowed names must be real workspace crates. It also
keeps `docs/architecture/packages.md` and the `docs/testing/index.md` feature
table in sync with Cargo metadata. Those checks replace prose-only dependency
and matrix rules.

## Context Audit

Agent-facing text is measured with `montrs agent context` / `--json`. The
audit reports files, lines, and approximate tokens by category so prose rules
can be replaced with executable types, lints, and tests. See
`docs/agent/context-audit.md`.
