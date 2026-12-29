# montrs-command

Typed command registry with deterministic prefix search over command names and
keywords, for command palettes.

## Usage

```rust
use montrs_command::{Command, CommandRegistry};

let mut registry = CommandRegistry::default();
registry.register(Command::new("file.save", "Save file"));
registry.register(Command::new("file.open", "Open file"));

let hits = registry.search("sav");
```

Commands are kept sorted by id, so `commands()` and `search()` return the same
order for the same input on every run — no hash-map iteration order leaks into
the UI.
