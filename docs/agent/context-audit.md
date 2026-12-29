# Agent Context Audit

Agent-facing text has a real cost: every rule, guide, and prompt spends
context tokens on every task. The context audit makes that cost visible so
text can be replaced by executable code, types, lints, and tests.

## Command

```bash
montrs agent context
montrs agent context --json
```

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
