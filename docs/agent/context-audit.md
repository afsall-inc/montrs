# Agent Context Audit

Agent-facing text has a real cost: every rule, guide, and prompt spends
context tokens on every task. The context audit makes that cost visible so
text can be replaced by executable code, types, lints, and tests.

## Commands

```bash
montrs agent context
montrs agent context --json
montrs agent context --eval
montrs agent context --eval --json
montrs agent context --max-tokens 89000 --max-unverified-tokens 82000
```

`--eval` runs the executable-rule probe suite: each probe applies a compliant
and a violating fixture and requires the check to accept the first and reject
the second. Current probes cover package boundaries, layer hierarchy, package
descriptions, package-matrix and testing-feature doc mirrors, and skill
manifests. The report also shows which context sources have enforced rules and
how many tokens live in verified vs unverified text.

`--max-tokens` and `--max-unverified-tokens` make the command a CI gate: it
exits non-zero when either approximate token count exceeds the limit. CI runs
the gate with the current thresholds in `.github/workflows/ci.yml`.

The command scans the repository and reports every agent-facing text source:

- `AGENTS.md`;
- `.agent/rules/*.md` and `.trae/rules/*.md`;
- `packages/*/skills/*.toml`;
- `docs/agent/**/*.md`;
- `docs/architecture/**/*.md`;
- package `docs/invariants.md` and `docs/agent-guide.md`;
- other `docs/**/*.md`.

For each file it reports bytes, lines, and approximate tokens (`chars / 4`).
The summary groups the results by category and lists the largest files.

## Already Executable

Package boundary prose is now enforced from Cargo metadata instead of trust:

- every package must declare a non-empty description and
  `[package.metadata.montrs]` with `layer` (`0-3`) and `allowed_deps`;
- every normal dependency on another `montrs-*` workspace crate must be listed
  in `allowed_deps` and may only target the same or a lower layer;
- every entry in `allowed_deps` must name an existing workspace package;
- `docs/architecture/packages.md` must list every package at its Cargo layer
  with a non-empty responsibility;
- `docs/testing/index.md` must document every non-default `montrs-test`
  feature and no stale features.

`montrs agent check` reports violations. That replaces manual checking of
"depends only on X" rules stated in package invariants and keeps large mirror
docs in sync with code.

## Workflow

1. Run `montrs agent context --json` and store the output before a change.
2. Convert prose rules into executable checks whenever possible:
   - dependency boundaries into metadata lints;
   - CLI instructions into command-spec tests;
   - skill prose into typed `command` / `check` steps;
   - code examples into doctests.
3. Run the audit again after the change.
4. Keep a text source only when the evaluation shows it improves task success
   or prevents a failure that code cannot express.

The goal is not zero text. The goal is a small, measured context budget where
every remaining file earns its place.
