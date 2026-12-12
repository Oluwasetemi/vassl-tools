# VASSL Tools

A gpui-component rebuild of VASSL Tools with clean domain/data boundaries, non-blocking SQLite persistence, reusable UI components, and a focused desktop bootstrap.

## Workspace

```text
crates/
  desktop/  # native GPUI startup, menus, keybindings, and window configuration
  ui/       # gpui-component root view, app state, theme tokens, and reusable components
  core/     # pure VASSL domain models and business validation
  data/     # SQLite migrations, WAL setup, and background DB executor
```

## Commands

```sh
just dev      # run debug build
just run      # run release build
just check    # type-check the workspace
just build    # build release binary
```

Or run Cargo directly:

```sh
cargo run -p vassl-tools-desktop
```

## Architecture

- `crates/desktop` is intentionally small and owns process/window lifecycle only.
- `crates/ui` owns gpui-component rendering, local UI state, design tokens, and composable controls.
- `crates/core` mirrors the old app's business entities for inventory, suppliers, pricebook, projects, quotations, and audit log.
- `crates/data` owns SQLite schema/migrations and a background worker so reads/writes do not block the UI render path.
- See `docs/architecture.md` for the scale-out plan and module parity map.

Quit with **⌘Q** on macOS or **Ctrl+Q** elsewhere.
