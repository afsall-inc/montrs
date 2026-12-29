# montrs-hotkeys-web

Browser/WASM hotkey adapter: document-level listeners plus Leptos hooks.

Built on `montrs-hotkeys-core`, so bindings parse and match exactly like the
pure crate — this layer only wires DOM events and reactive scopes.

## API

- `provide_hotkeys_context(allow_blur, initially_active_scopes)` — install the
  context (usually once, in the app root). Returns a `HotkeysContext`.
- `use_hotkeys_context()` — read the context from any child component.
- `use_hotkeys_scoped(keys, handler, scopes)` — bind a handler that only fires
  while one of `scopes` is active.
- `use_hotkeys_ref(target_ref, keys, handler, scopes)` — same, scoped to an
  element instead of the document.

Scopes keep shortcuts from firing in the wrong place (a modal, a text field, a
specific editor) without each component having to check focus itself.
