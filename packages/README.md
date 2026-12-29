# Packages

The MontRS workspace is 53 packages under `packages/`. Each is independently
versioned from the workspace and documents its own public API in its README.

## Layers

| Layer | Meaning | Packages |
| :--- | :--- | :--- |
| 0 | Foundation, no MontRS dependencies | `platform`, `core`, `runtime`, `app-abi`, `validator` |
| 1 | Primitives and data formats | `utils`, `content`, `i18n`, `image-core`, `metadata`, `agentignore` |
| 2 | Framework crates and tooling | `ui`, `icons`, `state`, `auth`, `test`, `build*`, `tool`, `agent`, `orm`, … |
| 3 | Platform adapters and entrypoints | `cli`, `web`, `desktop`, `mobile`, `renderer`, `dev-shell`, `proxy`, `montrs` |

Layer numbers are recorded in each `Cargo.toml` under
`[package.metadata.montrs] layer = "…"`; `montrs agent check` enforces that a
crate only depends on its own layer or lower.

## Finding a package

| Need | Package |
| :--- | :--- |
| Routing, plates, app spec | `core` |
| UI components and themes | `ui`, `icons`, `motion` |
| Data and state | `state`, `orm`, `table-core`, `content` |
| Auth | `auth` |
| Dev loop | `build`, `cli`, `hot-reload`, `dev-hotpatch`, `dev-shell` |
| Testing | `test`, `bench` |
| Platforms | `web`, `desktop`, `mobile`, `renderer` |
| Toolchain | `tool`, `registry`, `lockfile`, `plugin`, `shell`, `deps` |
| Agent tooling | `agent`, `agentignore`, `prdoc` |

## Conventions

- Every public trait implementation provides `description()`.
- Agent-callable functions carry `@agent-tool`; multi-step workflows live in
  the owning package at `packages/<pkg>/skills/<name>.toml`.
- Scoped rules for a package are listed in `.agent/agent.json` under
  `packages[].invariants` — read the ones for the crate you are editing.

See `docs/architecture/packages.md` for the full responsibility matrix.
