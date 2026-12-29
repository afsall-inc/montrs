# montrs-state

Deterministic stores, selectors, typed state machines, and history.

Three layers that share one idea: state changes are values, not side effects,
so they can be recorded, replayed, and tested.

## Stores

- `SimpleStore<T>` / `Store` with `StoreSlice` and `FieldSelector` for narrow
  subscriptions.
- Middleware chain (`LoggerMiddleware`, `ValidationMiddleware`) around every
  update.
- `create_store(initial)` for the common case.

## Machines

- `StateMachine` / `MachineBuilder` with typed `StateNode`, `Transition`,
  guards, and actions.
- `HistoryMachine` / `HistoryTracker` record every transition.
- `StateError` for illegal transitions.

## Time travel

`TimeTravel` + `Snapshot` capture and restore store/machine state, which is what
the devtools panel and deterministic tests use.

## Leptos

Enable the `leptos` module for reactive bindings (signals backed by a store).
