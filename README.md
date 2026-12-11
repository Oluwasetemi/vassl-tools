# VASSL Tools

A gpui-component rebuild of VASSL Tools with clean domain/data boundaries, non-blocking SQLite persistence, reusable UI components, and a focused desktop bootstrap.

## Workspace

```text
crates/
  desktop/  # native GPUI startup, menus, keybindings, and window configuration
  ui/       # gpui-component root view, app state, theme tokens, and reusable components
  core/     # pure VASSL domain models and business validation
  data/     # SQLite migrations, WAL setup, and background DB executor
  import/   # reading Excel/CSV price lists for import
  update/   # checking GitHub releases and installing updates
```

## Commands

```sh
just dev      # run debug build
just run      # run release build
just check    # type-check the workspace
just build    # build release binary
just bundle   # macOS: dist/VASSL Tools.app, the updater zip and a DMG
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

## Releases

Push a version tag (`v0.2.0`, or `v0.2.0-beta.1` for a pre-release) and
`.github/workflows/release.yml` builds and publishes:

| Asset | For |
| --- | --- |
| `VASSL-macos-arm64.dmg`, `VASSL-macos-x86_64.dmg` | installing on a Mac |
| `VASSL-windows-x86_64.msi` | installing on Windows |
| `VASSL-*.zip` and `.zip.sha256` | the in-app updater (keep these names) |

Bump `version` in the root `Cargo.toml` before tagging; the updater compares it with the tag.
Signing and notarisation run when the `DEV_ID_CERT`, `DEV_ID_CERT_PASSWORD`,
`DEV_ID_IDENTITY`, `APPLE_ID`, `APPLE_ID_PASSWORD` and `TEAM_ID` secrets are set; without them
the macOS build is unsigned and Gatekeeper asks before first launch.

Debug builds never update themselves. To try the updater, set `VASSL_UPDATE_FEED` to a URL
serving GitHub's releases JSON.
