# ADR 0001: Renderer Direction

- Status: Accepted
- Date: 2026-12-30
- Scope: `montrs-renderer`, `montrs-ui`, `montrs-desktop`, `montrs-mobile`

## Context

MontRS needs a rendering path that works across web, desktop, and mobile while
staying deterministic, testable in-process, and usable by agents. Leptos is the
web UI adapter, but the framework must not make browser DOM the only rendering
model.

## Options Evaluated

| Option | Strengths | Costs / Risks | Decision |
|---|---|---|---|
| Keep the custom `Renderer` trait with `tiny-skia` reference + `wgpu` backend | Backend-neutral retained API; deterministic CPU frames; headless tests; GPU optional; 3D stays in `montrs-3d` | Text shaping and advanced effects still need work | **Chosen** |
| Leptos/DOM only | Mature web ecosystem | Web-only; couples app model to DOM; weak native/headless story | Keep as web adapter, not universal renderer |
| Vello | Strong GPU vector path | GPU-first; text/accessibility gaps; heavy dependency and API churn | Revisit when GPU text/accessibility mature |
| Floem / iced / Slint | Complete widget frameworks | Opinionated full UI stacks; duplicate Leptos/view model; hard to keep agent-first traits | Reject for now |

## Decision

MontRS keeps its own small `Renderer` trait and compositor. `tiny-skia` is the
deterministic reference backend for headless rendering and tests; `wgpu` is the
optional GPU backend. Leptos remains the web UI adapter, with `view!` isolated
to `montrs-ui` and hot reload. 3D remains a separate optional stack
(`montrs-3d`, `montrs-modeling`).

## Consequences

- Renderer correctness can be tested without a window or GPU. The spike test
  `packages/renderer/tests/headless_renderer.rs` renders a quad twice and
  asserts identical pixels and deterministic background/foreground colors.
- New backends implement the same trait without changing application code.
- Text shaping, accessibility, and GPU parity are tracked as follow-up work,
  not reasons to adopt a full UI framework now.

## Revisit Triggers

Re-evaluate Vello or another backend if GPU text shaping and accessibility are
solved upstream, or if `tiny-skia`/`wgpu` maintenance blocks cross-platform
delivery.
