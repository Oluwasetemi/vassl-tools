# Repository Guidelines

VASSL Tools is now a compact Rust/GPUI workspace. Keep the starter clean and modular as features return.

## Crate ownership

- `crates/desktop`: native app bootstrap, menus, keybindings, window options, and mounting `RootView`.
- `crates/ui`: rendering, local UI state, theme tokens, and reusable components.
- Add future domain or persistence crates as separate workspace members; avoid putting database or business logic directly in GPUI views.

## Development loop

```sh
cargo fmt --all
just check
just dev
```

Run `cargo test --workspace` when changing pure state or domain logic. Use short, focused commits such as `desktop: configure app shell` or `ui: add dashboard cards`.
