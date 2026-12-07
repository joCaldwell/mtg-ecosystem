# Project Multiverse: agent entry point

Kind: Agent rules.

AI agents perform development. Josh supplies product direction and unresolved
product decisions; agents own routine implementation, verification, coordination
and reviewable handoffs. Establish the target package (ask only if it cannot be
inferred) and read its manual before editing code.

| Package | Owns | Manual |
| --- | --- | --- |
| multiverse | Product account/session UX, navigation, browser features, build and process composition | [manual](packages/multiverse/AGENTS.md) |
| deck-builder | Auth/account backend, Actor/SQLite deck services, API, CLI and MCP | [manual](packages/deck-builder/AGENTS.md) |
| game-ui | Shared permitted table/card/inspection display (scoped styles, host React) | [manual](packages/game-ui/AGENTS.md) |
| game | Game browser, launch/recovery coordination, native supervision and shared contracts | [manual](packages/game/AGENTS.md) |
| oracle-parser | TypeScript printed grammar, AST and archive (prioritized by concept generality) | [manual](packages/oracle-parser/AGENTS.md) |
| card-data | Generated compiled Card IR; no hand edits | [data contracts](docs/oracle_parser.md#data-contracts) |
| game-engine | Rust compiler, deterministic rules, finite Commander simulation/search | [manual](packages/game-engine/AGENTS.md) |
| game-server | Finite local Rust host and generated TypeScript SDK | [manual](packages/game-server/AGENTS.md), [SDK manual](packages/game-server/sdk/AGENTS.md) |

## Shared constraints

- **Language split (2026-11-27, fixed):** TypeScript owns ingestion/parser,
  applications and SDK; Rust owns semantic compilation, deterministic rules,
  simulation/search and hosting ([architecture](README.md#system-architecture)).
- **General foundation:** Engine and parser work builds a general foundation so
  any Commander deck needs at most a couple of hours of card-specific work
  ([foundation plan](docs/game-engine-rework.md)); no card- or deck-count target.
- **Exact data & rules:** Use exact card data for names, Oracle text and legality,
  never model memory. Engine work uses frozen local fixtures and pinned rules;
  verify external formats/rules against source documentation and cite it in code.
- **Complete or reject:** Compile complete supported semantics or reject
  explicitly; wrong or silently incomplete interpretation is worse than rejection.
- **Boundaries:** The deck library is independent of Card IR/engine. The product
  uses public backend `./host` and type-only `./contracts`; game display uses
  public exports ([application boundaries](packages/multiverse/web/ARCHITECTURE.md#application-boundaries)).
- **Privacy & public compatibility (deck spec v3 D19):** Never drop other users'
  data; public MCP tools, shared URLs and token formats evolve additively or
  through deprecation (internals may be rewritten freely). Product sign-in grants
  no Rust seat. Playtest and live tables converge on one shared table
  ([play table plan](docs/play-table.md)).
- **Build first:** Run the cheapest relevant compile check and one directly
  affected witness when useful; defer broad qualification and extra reviews unless
  requested or needed to diagnose a failure ([focused checks](docs/game-engine-development.md#choose-focused-checks);
  package manuals own commands). Active Card IR schema is 1; capabilities and
  exact build/catalog identity fence support.
- **Workflow & git:** Follow [enter a task](docs/game-engine-development.md#enter-a-task).
  Set `git config --local commit.gpgsign false` for autonomous engine checkpoints;
  commit and push coherent checkpoints; never force-push shared branches or merge
  incidentally.
- **Storage & reproducibility:** Top-level `generated/` is a deletable cache;
  rebuild from tracked code and `inputs.lock.json` (lock each new external build
  input) and cite reproduction commands instead of cache paths. Track handwritten
  scripts and curated data; put local handoffs in
  `~/.local/share/mtg-ecosystem/agent-state/`. Preserve unrelated work, unique
  failures and backend user data ([storage](docs/game-engine-development.md#storage-and-cleanup)).

Engine/server work starts at [foundation plan](docs/game-engine-rework.md),
[architecture](docs/game-engine-architecture.md) and
[development](docs/game-engine-development.md).

## Documentation and handoff

Each contract has one canonical owner in the [README map](README.md#documentation-map).
Keep only six document kinds, named in one line under the title: **Goal**,
**Architecture** (invariants, boundaries, code map), **Agent rules** (`AGENTS.md`,
skills), **Active plan** (includes deletion trigger), **Runbook** (production
procedures) and **Contract** (public/cross-package). Delete delivered plans,
status inventories and history; Git keeps them. Current support lives in code and
tests—never write per-mechanic support lists or "delivered scope" sections.

Package manuals state local constraints and link owners without duplicating types,
inventories or status. Update owners in place; never create per-task plans,
progress logs or audit reports. Keep raw check receipts in ignored storage (note
locations and omissions in handoffs; disposable after PR merge).

`npm run check:docs` (or `python3 scripts/check-docs.py`, no Node required)
enforces **28 files, 32,500 total words and 5,500 words/file** across all
maintained `.md`/`.markdown`/`.mdx` files (fenced code included). Run it before
every PR. Consolidate before adding a file; routine work must not raise ceilings,
and any deliberate change must justify its durable ownership need in the PR.

Use pinned tools via `sh scripts/engine-env.sh`; bootstrap only when missing or
broken. App packages use local locks with `--workspaces=false --ignore-scripts`,
never a shared root reinstall. Run focused owning checks and `git diff --check`,
then publish a draft PR listing exact checks, omissions and overlap (marking work
provisional when qualification is deferred).
