# VASSL Tools

A fresh GPUI desktop starter for rebuilding VASSL Tools with a clean Rust workspace, reusable UI components, and a focused desktop bootstrap.

## Workspace

```text
crates/
  desktop/  # native GPUI startup, menus, keybindings, and window configuration
  ui/       # root view, app state, theme tokens, and reusable components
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
- `crates/ui` owns rendering, local UI state, design tokens, and composable controls.
- Future domain/data crates should sit beside these crates and expose typed services to the UI rather than embedding persistence inside views.

Quit with **⌘Q** on macOS or **Ctrl+Q** elsewhere.
