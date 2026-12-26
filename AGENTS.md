# Project Multiverse: agent entry point

Kind: Agent rules.

Josh directs the product. Agents develop. Read the package manual before editing. Ask only if the target is unclear.

- [multiverse](packages/multiverse/AGENTS.md) — shell, frontend build and process composition.
- [deck-builder](packages/deck-builder/AGENTS.md) — auth, accounts, SQLite decks, API, CLI and MCP.
- [game-ui](packages/game-ui/AGENTS.md) — permitted table and card display.
- [game](packages/game/AGENTS.md) — browser, launch, recovery, native supervision and contracts.
- [oracle-parser](packages/oracle-parser/AGENTS.md) — grammar, AST and nonexecutable archive.
- [card-data](docs/oracle_parser.md#data-contracts) — generated Card IR, never hand-edited.
- [game-engine](packages/game-engine/AGENTS.md) — compiler, deterministic rules and sim/search.
- [game-server](packages/game-server/AGENTS.md) — local hosting and the generated [TypeScript SDK](packages/game-server/sdk/AGENTS.md).

## Shared constraints

- Language split fixed 2026-11-27. TS owns ingestion, parsing, apps and SDK consumers. Rust owns compilation, rules, sim/search and hosting. Do not reopen.
- Formats are rows in [formats.json](packages/game-engine/crates/contracts/formats.json). Ask the row for a value, never compare format ids. Defer Wasm rules. Rules never call LLMs. Distinguish parsing, compilation, pod admission, hosting/search reviews and browser qualification.
- Use exact card data and pinned rules, never memory. Cite external formats in code. Compile complete semantics or reject explicitly.
- Josh alone uses this. Breaking changes welcome. Update MCP tools, URLs, token formats, wire/SDK, IR, storage and all consumers together in place. No shims, deprecation paths or version labels.
- [Privacy rules](docs/deck-builder-contract.md) apply today. Product sign-in grants no Rust seat.
- Read Rust/TS symbols instead of whole files. Use `python3 scripts/sym.py outline FILE` and `python3 scripts/sym.py show NAME [FILE] [--arm PAT] [--no-docs]`.
- Start with the cheapest compile check and one witness. Defer broad qualification.
- One check per new rule outcome or fixed bug, never per input. Test cards as witness scenario rows. Add cards only for distinct lowered rules, timing or visible outcomes. Use shared testkit and witness helpers for setup, actions and assertions. Never paste setup or stepping loops. Make a helper for anything needed twice. Extend existing builders first.
- Assert visible outcomes and contracts (state, wire tags, saved bytes, determinism). Never test internals, getters, derives, serde round trips, message text or fixture sizes. Delete superseded tests. Reviewers never request more cases.
- Josh 2026-12-17. Delete tests or browser checks a deliberate restyle could break. Never depend on styling, layout, columns, display order, positions, exact sizes, spacing, colours, fonts, classes or DOM nesting. Locate by role, label or text. Only check layout for clipped text, covered/offscreen controls or movement under the pointer.
- Follow [task entry](docs/game-engine-development.md#enter-a-task). Set `git config --local commit.gpgsign false`. Commit and push checkpoints. Never force-push shared branches or merge incidentally. Merge only with the PR’s GitHub `cheap-checks` green.
- Track scripts and curated data. Lock build downloads in `inputs.lock.json`. Rebuild disposable `generated/` from tracked code and lockfile. Cite reproduction commands instead of cache paths. Preserve unrelated work and unique failures.

## Documentation and handoff

[README](README.md) is plain visitor prose without agent rules, kind or ceilings. All other docs need one [owner](#documentation-map). Follow each title with `Kind:` and Goal, Architecture, Agent rules, Runbook, Contract or Active plan. Include plans’ deletion events there. Move lasting rules to their owners before deleting plans/specs in the delivering PR.

One owner per fact. Keep only contracts (C), decisions/invariants invisible in code (D), commands/procedures (P), cited targets (A) and map pointers (M). Cut code descriptions, inventories, rationale, history, support lists, type examples, transcripts, delivered scope and duplicates.

Ceilings aren’t targets. Run `npm run check:docs` before every PR (23 files, 15,000 words including fences). `npm run check:tests` caps the repo at 2,000 tests. New tests replace old ones.

Use `sh scripts/engine-env.sh` and local locks with `--workspaces=false --ignore-scripts`. Run [`npm run finish`](docs/game-engine-development.md#inner-loop-and-one-gate) for area checks, commit, push and draft PR. Use `--gate` at final HEAD. Keep raw receipts in ignored storage. List locations and omissions in handoffs under `~/.local/share/mtg-ecosystem/agent-state/`.

## Documentation map

- [Engine architecture](docs/game-engine-architecture.md) and [development, goal and work rules](docs/game-engine-development.md)
- [Hosting and recovery](docs/game-engine-server.md) and [game client](docs/game-client.md)
- [Parser and Card IR](docs/oracle_parser.md)
- [Deck-builder contracts and privacy](docs/deck-builder-contract.md) and [production runbook](packages/deck-builder/OPERATIONS.md)
- [Frontend boundaries](packages/multiverse/web/ARCHITECTURE.md#application-boundaries) and [design system](packages/multiverse/web/DESIGN.md)
- Self-hosted server: [self-hosted-server.md](docs/self-hosted-server.md)
- [Deck-building method](packages/deck-builder/skill/commander-deck-building/SKILL.md)
