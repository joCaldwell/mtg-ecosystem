# Deck capabilities and existing account backend

Kind: Agent rules.

Read the [specification](../../docs/deck-builder-spec.md) before changing behavior
(keep section numbers stable for source comments). Owns auth, accounts, Actor/SQLite
capabilities, deck data, API, CLI and MCP. Multiverse consumes public `./host` and
type-only `./contracts` (no private imports or second account system). No model
calls or embeddings.

## Capability constraints

- HTTP and MCP pass an explicit verified `Actor` to shared services; enforce
  tenant/owner/human checks below both doors with no default tenant actor.
  `requireDeck`/`requireDeckOwner` return 404 for missing/unreadable targets
  (including writes) and 403 for forbidden actions on readable ones;
  `requireEditableDeck` adds ownership/lifecycle; human-only actions add `requireUi`.
- Membership writes use `applyChanges` (one atomic batch/revision/log entry);
  organization is revision-neutral (spec §5.4).
- Resolve cards exactly and lint agent prose on write (spec §§4.3, 10.5). Server
  computes counts, deltas, checks and prices (`priceResolver(db, actor)`, spec §4.4).
- Public viewers use slug-only `requireViewableDeck` and `publicDeckState` allowlist
  (spec §18.3), never a trimmed owner composite. Private reads/lineage stay
  principal-scoped (spec §17.2).
- Transport, retry keys, versions, export/deletion inventories, SQLite gate and auth
  SQL follow spec §§10.1, 10.3, 17.4–17.6; no transport-only writes; never run auth
  auto-migration.
- Cite external format sources in code. Tool descriptions/rendered text are public
  interfaces: inspect a real transcript after consequential changes.

## Toolchain and commands

Run with pinned Node (`sh scripts/engine-env.sh`) and local locked installs
(`--workspaces=false --ignore-scripts`). Node runs backend TypeScript directly
(`erasableSyntaxOnly`, no emit/native deps); use `src/sqlite.ts`. New runtime deps
need a PR reason; personal tokens replace any auth api-key plugin.

Key scripts in `package.json`: `launch`/`start`/`stop`/`restart`/`status`/`logs`
(product process manager), `dev` (API :8787 + HMR :5173), `check`/`test`,
`seed:demo` (human-only idempotent sample), `refresh -- [--force]` (CLI ingestion;
Settings only enqueues), `backup`/`restore -- FILE`, `search -- QUERY`, `mcp`
(stdio shim). [Operations](OPERATIONS.md) owns env/secrets, jobs/locks,
backup/restore, Docker and Railway promotion. Never test against owner/live hosted
data, copy a live bare DB, promote a release or delete backups/evidence incidentally.

## Focused test gate

```sh
sh scripts/engine-env.sh npm --prefix packages/deck-builder run check --workspaces=false
```

Keep capability/auth permissions, tenant isolation, public allowlist privacy,
migration/content preservation, backup/restore, exact card resolution,
membership/undo, proposals, representative interop and a real MCP client smoke.
Prefer behavioral regressions over copy/CSS snapshots. `test/fixtures/moxfield/`
pins six 2026-10-25 public Moxfield exports byte for byte (LF, no trailing newline;
deck IDs `79hYZQUBdUaA9xD8zLX4vQ`, `akQNNhWe1EO_3gSwpak05g`,
`w7hBUm_lL0qd8dYa9_N3mg`, `hvwCjVVsAEOBXY5fP57jzQ`, `jT8Y9X4tlUmeNZ2AjkD1Vg`,
`OYpsy84lZU-HPrQiW9hmdQ`).

Game runtime/DTOs live in `../game`; `./application` exports account/deck authority
and the SQL gate while historical game migrations and deletion handoffs stay here.
Browser edits also run [Multiverse](../multiverse/AGENTS.md#verification) checks;
agent workflows live in spec §10, the [method skill](skill/commander-deck-building/SKILL.md)
and `src/mcp/playbook.ts`.

## Browser regressions

`browser-checks/` holds disposable source-backed Playwright/Axe fixtures outside
the root workspace, `check` gates and Docker; never target live/owner DBs. Install
from root:

```sh
sh scripts/engine-env.sh npm --prefix packages/deck-builder/browser-checks ci --workspaces=false --ignore-scripts
```

Uses installed `~/.cache/ms-playwright`; Axe injection never justifies relaxing CSP.
From `browser-checks/` (`CHECKS_ROOT` overrides `~/.cache/deck-builder-browser-checks`):

```sh
node seed.ts --source /abs/disposable/card-source.db --images /abs/frozen/oracle-cards.json
node serve.ts --port 8830
node run.mjs [--only REGEX] [--dist DIR] [--concurrency N]
```

`seed.ts` takes a read-only online backup of `--source` keeping global card facts
only (never source users). `serve.ts` copies the seed per start, builds to a temp
dir (never `web/dist`; reuse via `--dist` / `--build-only --build-dir`) and selects
actors via `checks_user=<id>` cookie (`--default-user 1` for owner UX review only,
never auth/isolation). Use a fresh fixture per mutating script and preserve failures.
Header scroll timing compares immutable baseline/candidate builds on distinct ports
with `check-header-scroll.mjs` (`--regressions-only`, `--only`, `--out`); Playwright
wheel events are exact pixels while CDP wheel adds native notch animation
([input handler](https://github.com/chromium/chromium/blob/main/content/browser/devtools/protocol/input_handler.cc)).
Hosted native checks live in `../game/browser-checks/check-product-session.ts`.
