# Shared game presentation

Kind: Agent rules.

See [game-client.md](../../docs/game-client.md) for live-session contracts.

- **Boundaries:** Hosts supply legality, labels and gesture meaning via the affordance adapter; never infer legality from card text. No I/O, SDK, routing, account state or private app imports. Scope CSS Modules and `--game-*` tokens to `GameSurface` and component roots (`scripts/check-boundaries.mjs` enforces).
- **Shared table goal (Josh, 2026-12-03):** Solo playtester and live client share one battlefield, hand and control set; modes differ only where needed (live shows opponents and prompts; playtest allows free leave/resume, undo and edits). Own-origin card images everywhere; single click runs a battlefield card's primary action (double-click setting); dummy opponents follow the shared table. References: Moxfield/Archidekt hotkeys/menus, Forge prompts/yields/dev mode, MTGO multiplayer layout.
- **Table invariants:** Image-first cards (text fallback + setting); shuffle and new game require a modifier; Card marks setting hides table marks while preview keeps them; playtest opening hands never lock the table, attack/block marks leave life/commander damage to the player, and saved sessions (`format: 1`) stay readable across changes (new fields default).
- **Width (Josh, 2026-12-13):** No phones or portrait; both tables require a landscape window ≥64rem (1024 px), else `TableMinWidth` shows one shared message.
- **Drawers and stack (Josh, 2026-12-21):** Stack button holds fixed top-bar room so entries move nothing; its drawer opens/closes only via its button, close button or Esc (never automatically or by outside press) and stays open as the stack empties. Every open drawer pushes the board at every width so nothing sits under it and the hand keeps its drawer-closed size.
- **Large windows (Josh, 2026-12-21, 2026-12-23):** Past 1080p, board cards, hand and preview grow with the window, hand only into spare row height so no board card shrinks for it (attachments/reveals can reclaim it); attackers/blockers shrink board cards, never the hand; on your turn nothing moves before blocks (Josh, 2026-12-23); playtest opening hand is large with all player chips until kept.
- **Others' casts (Josh, 2026-12-26):** No card shows over the felt. Each new stack object flies once, small, from its player (their mat in Panorama if shown, else their seat) to wherever the stack shows its top; nothing else moves for it. In the same moment casts on bots' turns join a list left of the hand until your first action in your main phase or later; its title line folds it, and it stays folded until pressed again. A spell keeps 0.6 s; a crowded round shortens them evenly to ~3 s and drops none; attacks on you keep their own time.
- **Combat (Josh, 2026-12-23):** A line joins each blocker to its attacker until damage (past eight, only the pointed creature's); attackers and blockers show only the fight keywords core reports.

Check from repo root:

```sh
sh scripts/engine-env.sh npm --prefix packages/game-ui run check --workspaces=false
```
