# Project Multiverse

Kind: Architecture.

## System architecture

- **TypeScript:** ingestion, parser, archives, apps and SDK consumers.
- **Rust:** compilation, rules, sim/search and hosting.
- **Pipeline:** Scryfall → TS parser → nonexecutable AST archive → Rust compiler → IR catalog → core → sim/search and host → TS SDK.
- Commander only; Wasm rules deferred; rules never call an LLM.
- Separate claims: parser acceptance, compilation, pod admission, hosting/search review and browser qualification.

## Documentation map

- Shared agent rules, package manuals, doc ceilings: [AGENTS.md](AGENTS.md)
- Engine/parser foundation plan and work rules: [game-engine-rework.md](docs/game-engine-rework.md)
- Engine pipeline, Kernel IR, invariants, catalogs: [game-engine-architecture.md](docs/game-engine-architecture.md)
- Engine task entry, checks, deck tools, storage: [game-engine-development.md](docs/game-engine-development.md)
- Local Rust host, protocol, recovery: [game-engine-server.md](docs/game-engine-server.md)
- Game client, journal, native delivery: [game-client.md](docs/game-client.md)
- Parser, AST archive, Card IR boundary: [oracle_parser.md](docs/oracle_parser.md)
- Deck-builder contracts and privacy: [deck-builder-contract.md](docs/deck-builder-contract.md)
- Production runbook: [OPERATIONS.md](packages/deck-builder/OPERATIONS.md)
- Frontend boundaries, layers, game launch: [ARCHITECTURE.md](packages/multiverse/web/ARCHITECTURE.md)
- Visual design system and inventory: [DESIGN.md](packages/multiverse/web/DESIGN.md)
- Shared play table: [play-table.md](docs/play-table.md)
- Self-hosted server: [self-hosted-server.md](docs/self-hosted-server.md)
- Deck-building method skill: [SKILL.md](packages/deck-builder/skill/commander-deck-building/SKILL.md)

## How it's built

Agents (Claude Code and Codex) write and review nearly all of this code under one maintainer's direction. The maintainer sets product goals and design and decides what ships. The engine's rules come from pinned card data and the Comprehensive Rules, never from a model, and the app makes no model calls; agents edit decks only through MCP, like any client.

## Legal

Unofficial Fan Content under the [Fan Content Policy](https://company.wizards.com/en/legal/fancontentpolicy), not approved by Wizards. Card data from [Scryfall](https://scryfall.com/docs/api); precons from [MTGJSON](https://mtgjson.com) (MIT, [NOTICE](packages/game-engine/rl/data/NOTICE)). MIT [LICENSE](LICENSE) covers code only. Bulk data and CR are not redistributed; lock via `scripts/inputs.py import`.
