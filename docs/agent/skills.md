# MontRS Skills

Skills are typed, executable workflows. They replace prose instruction lists with steps the CLI can inspect and run.

## Manifest format

Each skill lives in `skills/<name>/skill.toml`. Unknown fields are rejected, so typos fail at load time.

```toml
[skill]
name = "testing"
version = "1.1.0"
description = "Write and run hermetic tests for a MontRS application."
author = "MontRS"
tags = ["testing", "quality"]
requires = ["montrs.test"]

[[step]]
kind = "ask"
id = "scope"
prompt = "What type of test are you writing? (unit, integration, e2e)"

[[step]]
kind = "note"
text = "Unit: expect() and table_test!. Integration: TestHarness. E2E: MontrsDriver."

[[step]]
kind = "command"
name = "montrs"
args = ["test"]
expect_exit = 0

[[step]]
kind = "check"
path = "Cargo.toml"
contains = "montrs"
```

## Step kinds

| Kind | Fields | Behavior |
|---|---|---|
| `ask` | `id`, `prompt` | Requests a named input. The runner reports missing inputs instead of guessing. |
| `command` | `name`, `args?`, `expect_exit?`, `cwd?` | Runs a process and passes only when the exit code matches (default `0`). |
| `check` | `path`, `contains` | Passes when the file exists and contains the literal text. |
| `note` | `text` | Non-executable context; kept short and only for facts no check can express. |

## Validation

`parse_skill` and `load_skill` enforce:

- non-empty name and description;
- at least one step;
- unique `ask` ids;
- non-empty required fields for every step.

Invalid manifests are skipped by discovery and reported by the CLI.

## Commands

```bash
montrs agent skills
montrs agent skills --name testing
montrs agent skills --name testing --run
montrs agent skills --name testing --run --input scope=integration
```

`--run` executes `command` and `check` steps from the project root. A failed step stops the result with exit code 1. Skill definitions are exposed in `.agent/tools.json` with their typed steps.

## Writing a skill

1. Create `skills/<name>/skill.toml`.
2. Use `ask` only for input the agent cannot infer.
3. Prefer `command` and `check` over `note`.
4. Keep descriptions short and concrete.
5. Run `montrs agent skills --name <name> --run` to verify the steps.
