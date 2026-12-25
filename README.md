# Project Multiverse

A Commander deck builder and a rules engine that plays the decks, for Magic: The Gathering. You build a deck in the browser, test it alone, then play a full game against one to five bots, with the engine enforcing the rules.

![A four-player Commander game in the browser: three opponents' boards across the top, your own board and hand below, halfway through paying for Treasure Cruise](docs/images/game-table.webp)

It's an unfinished personal project, open for anyone who wants to look around.

## What it does

- **Reads the cards.** There is no script per card. A parser turns the printed text into structured data, and a compiler turns that into rules the engine can run.
- **Refuses what it doesn't understand.** If it can't account for part of a card's text, it rejects the whole card and says where it got stuck, instead of guessing.
- **Plays full games.** One player against one to five bots, with priority, the stack, triggers, combat and hidden information handled by the engine. Finished games can be replayed.
- **Builds decks.** Card search, imports, prices, chosen printings, deck checks, and a solo playtester that leaves the rules to you.
- **Works with your own AI assistant.** The deck builder has an MCP server, so an assistant you already use can search cards and suggest changes. The app itself makes no AI calls.

![The deck builder: an Ezuri elf deck grouped by card type, with prices, and one card's details open on the right](docs/images/deck-builder.webp)

## Where it stands

As of December 24, 2026, 23,986 of 32,652 cards compile, about 73%. That means the engine accepts the whole card. It doesn't mean each one has been played and checked, so some will still be wrong.

- The website plays Commander only. The engine and the deck builder's tools also know Standard, Pioneer, Modern, Pauper, Legacy and Vintage, without sideboards.
- The bots know the rules but play simply.
- You can't play against other people yet.
- The game server runs on Linux only.

## How it works

```mermaid
flowchart LR
  A[Printed card text] --> B[Parser<br/>TypeScript]
  B --> C[Compiler<br/>Rust]
  C --> D[Rules engine<br/>Rust]
  D --> E[Game server<br/>Rust]
  E --> F[Browser table<br/>React]
  D --> G[Simulator<br/>Rust]
```

The engine is deterministic: the same seed and the same choices always give the same game. The browser never works out rules itself. It shows what the server says you can see and do.

| Folder | What's in it |
| --- | --- |
| [`packages/oracle-parser`](packages/oracle-parser) | Reads printed card text |
| [`packages/game-engine`](packages/game-engine) | Compiler, rules engine, simulator |
| [`packages/game-server`](packages/game-server) | Hosts games |
| [`packages/game-ui`](packages/game-ui) | The table, shared by live games and the playtester |
| [`packages/deck-builder`](packages/deck-builder) | Decks, card search, accounts, MCP server |
| [`packages/multiverse`](packages/multiverse) | The website that brings it together |

For more depth, start with the [engine architecture](docs/game-engine-architecture.md).

## Try the deck builder

You need Node 26.11 or a later 26 release. This downloads about 80 MB of card data from Scryfall and runs on your own machine, without an account:

```sh
git clone https://github.com/joCaldwell/mtg-ecosystem.git
cd mtg-ecosystem
npm ci
npm --prefix packages/game-server/sdk ci --workspaces=false
cd packages/deck-builder
npm run refresh
npm run app
```

Then open <http://127.0.0.1:8787>. Playing against bots also needs the game server, which isn't easy to set up from a fresh copy yet.

## How it's built

AI agents (Claude Code and Codex) write and review nearly all of the code. One person directs them: setting the goals, approving the design and deciding what ships. The rules come from the printed cards and the official Comprehensive Rules, never from a model's memory. The agents' own working rules are in [AGENTS.md](AGENTS.md).

Questions and bug reports are welcome as [issues](https://github.com/joCaldwell/mtg-ecosystem/issues). A card that plays wrong is the most useful thing you can report.

## Legal

The code is under the [MIT license](LICENSE). Project Multiverse is unofficial Fan Content permitted under the [Fan Content Policy](https://company.wizards.com/en/legal/fancontentpolicy). Not approved or endorsed by Wizards. Portions of the materials used are property of Wizards of the Coast. © Wizards of the Coast LLC.

Card data and images come from [Scryfall](https://scryfall.com/docs/api), and preconstructed deck lists from [MTGJSON](https://mtgjson.com) (MIT, notices for [Commander](packages/game-engine/rl/data/NOTICE) and [other formats](packages/game/data/NOTICE)). The full card data and the Comprehensive Rules aren't included in this repository.
