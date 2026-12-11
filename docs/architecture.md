# VASSL Tools Architecture

This rebuild keeps parity with the old VASSL app while making the foundation easier to scale.

## Goals

- Same business functionality as the old app: inventory, suppliers, pricebook, quotations, projects, settings, global search, and audit log.
- Sleek gpui-component client shell with reusable components, clear module boundaries, and fast keyboard-led workflows.
- Per-worker deployment model: each organization worker can run their own isolated instance and database on the server/host assigned to them.
- Non-blocking persistence: GPUI rendering never performs SQLite reads or writes directly.

## Workspace layout

```text
crates/
  desktop/  # native app bootstrap, app lifecycle, menus, keybindings, windows
  ui/       # gpui-component shell, theme tokens, reusable components, module views
  core/     # pure VASSL domain models and business validation
  data/     # SQLite pathing, migrations, WAL setup, background DB executor
```

Future feature slices should add module stores under `crates/ui` or separate crates when the module becomes large. Views should depend on stores/services, not directly on SQL.

## Module parity map

- **Inventory**: products, stock entries, acquisition history, restock alerts, SKU/name/category search.
- **Suppliers**: supplier profile, contacts, preferred supplier relation from products.
- **Pricebook**: landed cost, duty, markup, selling price snapshots, price history.
- **Quotations**: projects, quote metadata, line items, USD/JMD settings, GCT/discount/validity.
- **Settings**: current user, theme, database path/import/export, pane layout.
- **Audit log**: append-only create/update/delete trail with old/new JSON payloads.

## Persistence model

`crates/data` opens SQLite with:

- `PRAGMA journal_mode=WAL`
- `PRAGMA foreign_keys=ON`
- `PRAGMA synchronous=NORMAL`

The UI owns a `DbExecutor`. Calls to `submit` return immediately with a result channel while work runs on the `vassl-db-worker` thread. This keeps the app responsive and gives us a stable seam to evolve into a read-pool + single-writer scheduler later.

## UX foundation

- gpui-component is the UI foundation.
- Sidebar exposes the main modules.
- Dashboard explains system health and build status.
- Module screens should use a consistent pattern: list/table, detail pane, command actions, modal forms, and inline non-blocking errors.

## Next slices

1. Add typed repository functions in `crates/data` for products, stock entries, suppliers, projects, quotations, and price entries.
2. Add UI stores that submit repository work and cache loading/error/empty states.
3. Replace architecture preview cards with live tables and forms module by module.
4. Add command palette/global search over repository-backed indexes.
5. Persist pane layout and user settings through the settings table.
