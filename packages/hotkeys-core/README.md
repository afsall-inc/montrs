# montrs-hotkeys-core

Platform-independent shortcut parsing and matching.

Framework-agnostic half of the hotkeys stack: `montrs-hotkeys-web` adds the
browser listeners and Leptos integration on top.

## Model

- `Hotkey::new("mod+shift+k")` parses a combination into modifiers + keys.
- `KeyEvent` describes a single key press with its `KeyboardModifiers`.
- `KeyPresses` tracks the currently held keys; `is_hotkey_match` and
  `is_last_key_match` test a hotkey against that set.
- `ParseHotkeyError` is returned for malformed strings.

Parsing and matching are pure functions, so the same bindings behave
identically in tests and on every platform.

## Example

```rust
use montrs_hotkeys_core::{Hotkey, KeyEvent, KeyPresses, is_hotkey_match};

let hotkey = Hotkey::new("k");
let mut pressed = KeyPresses::new();
pressed.push("k".into());
assert!(is_hotkey_match(&hotkey, &pressed));
```
