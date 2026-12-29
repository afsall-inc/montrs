# MontRS Website

The official MontRS website at [montrs.com](https://montrs.com).

Built with MontRS, Leptos, and Tailwind CSS — no Node.js toolchain required.

## Development

```bash
# Serve with hot-reload
montrs serve

# Or from the apps/website directory
cd apps/website
montrs serve
```

## Build

```bash
montrs build --release
```

## Structure

```
apps/website/
├── app/src/
│   ├── lib.rs           # Shell, App, AppConfig, build_spec()
│   ├── routes.rs        # view_route! routes + WebsitePlate
│   ├── content.rs       # Shared snippets and terminal examples
│   ├── pages/
│   │   ├── home.rs      # Landing page
│   │   ├── docs.rs      # Complete framework guide
│   │   ├── foundations.rs, router.rs, cli.rs, testing.rs,
│   │   ├── runtime.rs, ai.rs, auth.rs, modeling.rs,
│   │   ├── ui.rs, components.rs, blocks.rs, icons.rs,
│   │   ├── motion.rs, themes.rs, backgrounds.rs, templates.rs
│   │   ├── packages.rs  # Searchable package catalog
│   │   └── demos.rs     # 3D modeling demos
│   ├── blocks/          # Pre-built UI sections shown on /ui/blocks
│   ├── components/      # Header (nav, dropdowns, theme switch, star count), footer, shared UI
│   ├── demos_data.rs    # Generated demo metadata and stats
│   ├── copy.rs          # Clipboard copy button
│   └── highlight.rs     # Deterministic Rust / pipe syntax highlighter
├── assets/              # Logos, favicons, generated demo previews
├── style/main.css       # Tailwind v4 entry + design tokens
└── montrs.toml          # Serve / deploy / task configuration
```

## 3D demos (`/demos`)

`/demos` showcases eight hard-surface, assembly, and organic 3D modeling
examples built with `montrs-modeling`, `montrs-lang`, `montrs-cad`, and
`montrs-print`. The page is static: demo data (`app/src/demos_data.rs`) and SVG
previews (`assets/demos/`) are produced by `montrs-showcase`:

```bash
cargo run -p montrs-showcase --bin generate-website-demos
```

## Architecture

The website uses MontRS patterns:

- **Plates**: `WebsitePlate` registers all routes
- **Routes**: each page is a `view_route!` with a `RouteView`
- **Router**: `RouterOutlet<MyConfig>` renders the matched page
- **AppSpec**: `AppSpec::new().with_plate().mount_with_router()`

No Leptos Router imports in application code — the MontRS Router wraps it internally.
