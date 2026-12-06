# Project Multiverse: agent entry point

Kind: Agent rules.

AI agents perform development. Josh supplies product direction and unresolved
product decisions; agents own routine implementation, verification, coordination
and reviewable handoffs. Establish the target package/path/subject (ask only if it
cannot be inferred) and read its manual before editing code.

| Package | Owns | Manual |
| --- | --- | --- |
| multiverse | Product account/session UX, navigation, browser features, build and process composition | [manual](packages/multiverse/AGENTS.md) |
| deck-builder | Existing authentication/account backend, Actor/SQLite deck services, API, CLI and MCP | [manual](packages/deck-builder/AGENTS.md) |
| game-ui | Shared permitted table/card/inspection display with scoped styles and host React | [manual](packages/game-ui/AGENTS.md) |
| game | Game browser, launch/recovery coordination, native supervision and shared contracts | [manual](packages/game/AGENTS.md) |
| oracle-parser | TypeScript printed grammar, AST and archive; general grammar work prioritized by concept generality | [manual](packages/oracle-parser/AGENTS.md) |
| card-data | Generated compiled Card IR; no hand edits | [data contracts](docs/oracle_parser.md#data-contracts) |
| game-engine | Rust compiler, deterministic rules, finite Commander simulation/search | [manual](packages/game-engine/AGENTS.md) |
| pilot | Python Commander pilot training and evaluation | [training](packages/pilot/pilot/train.py), [environment](docs/game-engine-development.md#batched-numpy-environment) |
| game-server | Finite local Rust host and generated TypeScript SDK | [manual](packages/game-server/AGENTS.md), [SDK manual](packages/game-server/sdk/AGENTS.md) |

## Shared constraints

- TypeScript owns ingestion/parser, applications and SDK; Rust owns semantic
  compilation, deterministic rules, native simulation/search and hosting. This
  was decided on 2026-11-27 and is not being reopened now
  ([architecture](README.md#system-architecture)).
- Engine and parser work builds a general foundation: any Commander deck should
  need at most a couple of hours of card-specific work
  ([foundation plan](docs/game-engine-rework.md)). There is no card- or
  deck-count target.
- Use exact card data for names, Oracle text and legality, never model memory.
  Engine work uses frozen local source fixtures and pinned rules. Verify external
  formats/rules against their source documentation and cite it in code.
- Compile complete supported semantics or reject explicitly; wrong or silently
  incomplete interpretation is worse than rejection.
- The deck library is independent of Card IR/engine. The product uses public
  backend `./host` and type-only `./contracts`; game display uses public package
  exports ([application boundaries](packages/multiverse/web/ARCHITECTURE.md#application-boundaries)).
- Preserve privacy and public compatibility (deck spec v3 D19): never drop other
  users' data; public MCP tools, shared URLs and token formats evolve additively
  or through deprecation; internals may be rewritten freely. Product sign-in
  grants no Rust seat. Playtest and live tables converge on one shared table
  ([play table plan](docs/play-table.md)).
- Build first: the cheapest relevant compile check and one directly affected
  witness when useful. Defer broad qualification and extra reviews unless requested
  or needed to diagnose a failure; [focused verification](docs/game-engine-development.md#choose-focused-checks)
  covers evidence and omissions, and package manuals own commands. Active Card IR
  schema is 1; capabilities and exact build/catalog identity fence support.
- Follow the [agent workflow](docs/game-engine-development.md#enter-a-task). Configure
  `git config --local commit.gpgsign false` for autonomous engine checkpoints;
  commit and push coherent checkpoints. Never force-push shared branches or merge incidentally.
- Top-level `generated/` is a deletable cache. Producers rebuild from tracked
  code and pinned inputs in `inputs.lock.json`; lock each new external download
  used as a build input. Cite reproduction commands in docs, briefs and code.
  Track handwritten scripts and curated data. Put local agent handoffs in
  `~/.local/share/mtg-ecosystem/agent-state/`. Preserve unrelated work, unique
  failures and backend user data ([storage policy](docs/game-engine-development.md#storage-and-cleanup)).

[README](README.md) is the documentation map. Engine/server work starts at the
[foundation plan](docs/game-engine-rework.md), then [architecture](docs/game-engine-architecture.md)
(invariants, pipeline, Kernel IR, code map) and [development](docs/game-engine-development.md)
(`check:engine`, `check:engine:gate`, `check:engine:tooling`).

## Documentation and handoff

Each contract has one canonical owner in the [README map](README.md#documentation-map).
Keep only these kinds of document, and name the kind in one short line under the
title: **Goal** (goals and product direction), **Architecture** (invariants,
boundaries, how the pieces fit and a concise code map), **Agent rules**
(`AGENTS.md` files, skills), **Active plan** (work being acted on now; the line
also states when the plan is deleted), **Runbook** (production procedures) and
**Contract** (public or cross-package contracts others rely on). Delete delivered
plans, status inventories and history; Git keeps them. Current support lives in
code and tests: never write per-mechanic support lists or "delivered scope"
sections.

Package manuals state local constraints and link the owner; examples explain use
without duplicating types, inventories or current status. Update the owner in
place; never create per-task plans, progress logs or audit reports. Evidence
guides retain exact source/acceptance boundaries, not a transcript of every
check; raw receipts belong in ignored storage, with locations and omissions in
the handoff, and become disposable once the PR merges.

`npm run check:docs` (or `python3 scripts/check-docs.py`, no Node required) checks
all maintained `.md`, `.markdown` and `.mdx` files, including package manuals and
skills: at most **28 files, 32,500 total words and 5,500 words per file**, fenced
examples included. Run it locally before every PR; engine checks also run it.
Consolidate before adding a document; routine feature work must not raise these
ceilings, and any deliberate budget change must explain the durable ownership need
in its PR.

Use existing pinned tools through `sh scripts/engine-env.sh`; bootstrap only when
dependencies are missing/broken. Application packages use their local locks and
`--workspaces=false --ignore-scripts`, never a shared root reinstall. Run focused
owning checks and `git diff --check`. Publish a draft PR with exact checks,
omissions and overlap, marking work provisional when qualification is deferred.
