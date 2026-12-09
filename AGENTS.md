# Project Multiverse: agent entry point

Kind: Agent rules.

Agents develop; Josh supplies product direction and decisions. Read the target package's manual before editing; ask only when the target cannot be inferred.

| Package | Owns | Manual |
| --- | --- | --- |
| multiverse | Product shell, frontend build, process composition | [manual](packages/multiverse/AGENTS.md) |
| deck-builder | Auth, accounts, SQLite deck services, API, CLI, MCP | [manual](packages/deck-builder/AGENTS.md) |
| game-ui | Shared permitted table and card display | [manual](packages/game-ui/AGENTS.md) |
| game | Game browser, launch/recovery, native supervision, contracts | [manual](packages/game/AGENTS.md) |
| oracle-parser | Printed grammar, AST, nonexecutable archive | [manual](packages/oracle-parser/AGENTS.md) |
| card-data | Generated Card IR; never hand-edited | [data contracts](docs/oracle_parser.md#data-contracts) |
| game-engine | Rust compiler, deterministic rules, sim/search | [manual](packages/game-engine/AGENTS.md) |
| game-server | Local Rust host, generated TypeScript SDK | [manual](packages/game-server/AGENTS.md), [SDK](packages/game-server/sdk/AGENTS.md) |

## Shared constraints

- **Language split (2026-11-27, fixed):** TS owns ingestion, parsing, apps and SDK consumers; Rust owns compilation, rules, sim/search and hosting. Do not reopen.
- **Exact data and rules:** Use exact card data and pinned rules, never memory. Cite external formats in code. Compile complete semantics or reject explicitly.
- **No users, no compatibility layer:** Only Josh uses the app. Change MCP tools, URLs, token formats, wire/SDK and stored data in place, updating every repo consumer together. Breaking changes are fine. Keep no shims, deprecation paths or version labels.
- **Privacy and authority:** Privacy rules are current behaviour ([contract](docs/deck-builder-contract.md)). Product sign-in grants no Rust seat.
- **Pointers:** Goal → [game-engine-rework.md](docs/game-engine-rework.md); boundaries → [ARCHITECTURE.md](packages/multiverse/web/ARCHITECTURE.md#application-boundaries); shared table → [play-table.md](docs/play-table.md).
- **Build first:** Run the cheapest compile check plus one witness; defer broad qualification.
- **Few tests:** Test what a change makes possible, not every input. One test per new behaviour or fixed bug; add a row to an existing table test before writing a new test, and delete tests your change supersedes. Never test getters, derives, serde round trips, exact message text or internals. Reviewers never ask for more cases than this. Net test lines (added minus deleted) are at most 25% of a PR's added source lines (`npm run check:test-share`, in `cheap-checks`; Josh 2026-12-09): one witness card per new behaviour, using shared witness helpers.
- **Git:** Follow [enter a task](docs/game-engine-development.md#enter-a-task). Set `git config --local commit.gpgsign false`. Commit and push checkpoints; never force-push shared branches or merge incidentally. Merge only when the PR's `cheap-checks` GitHub check (docs and test ceilings, test share, `cargo fmt`) is green.
- **Storage:** `generated/` is a deletable cache; rebuild from tracked code and `inputs.lock.json` (lock build downloads) and cite reproduction commands instead of cache paths. Track scripts and curated data. Put handoffs in `~/.local/share/mtg-ecosystem/agent-state/`. Preserve unrelated work and unique failures.

## Documentation and handoff

Each file has one canonical owner in [README.md](README.md#documentation-map) and a kind line after its title: **Goal**, **Architecture**, **Agent rules**, **Runbook**, **Contract**, or **Active plan** (naming its deletion event); `check:docs` enforces the line. Plans and specs are deleted once used: the PR that delivers a plan's deletion event deletes the plan, moving any lasting rule to its owner first. Keep no history or support lists.

**Keep test (one owner per fact):** Keep only contracts (**C**), decisions/invariants not visible in code (**D**), commands/procedures (**P**), cited targets (**A**), or map pointers (**M**). Drop code descriptions, inventories, rationale, history, type examples, transcripts, delivered scope and duplicates.

Run `npm run check:docs` (`python3 scripts/check-docs.py`) before every PR. Ceilings: **23 files, 15,000 total words, 2,000 words/file** (fences included). `npm run check:tests` (in the gate) caps the repo at **2,000 tests**; like the docs ceilings it is not a target, and new tests replace old ones.

Put raw check receipts in ignored storage; list locations and omissions in handoffs. Use `sh scripts/engine-env.sh` and local locks with `--workspaces=false --ignore-scripts`. Run focused checks and `git diff --check`, then open a draft PR listing checks and omissions.
