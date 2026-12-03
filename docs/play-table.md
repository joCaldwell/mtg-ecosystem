# Play table plan

Kind: Active plan. Delete it when phase 4 lands, after moving lasting rules into
the [game-ui manual](../packages/game-ui/AGENTS.md), the
[design manual](../packages/multiverse/web/DESIGN.md) and the
[client contract](game-client.md).

**Goal (Josh, 2026-12-03).** A best-in-class solo playtester, and one battlefield,
hand and control set shared with the rules-enforced client. Modes differ only
where they must: a live game shows opponents and asks for responses; a playtest
can be left, resumed, undone and edited freely. Earlier table decisions are void.
Josh's calls: card images everywhere, served from our own origin so a private
hand can show art without revealing it; single click performs a battlefield
card's primary action (setting for double-click); dummy opponents come after the
shared table. References: Moxfield and Archidekt hotkeys and menus, Forge
prompts, yields and dev mode, MTGO multiplayer layout.

## Table design

- **One table, two adapters.** game-ui owns seats, player panels, zone piles,
  lanes, hand, cards, counters, hover preview and prompt bar. The host supplies a
  table model and an affordance adapter naming each object's actions: the manual
  adapter (playtest) turns gestures into edits; the engine adapter offers only
  legal candidates and turns gestures into answers.
- **Cards.** Image-first; the text card is the fallback and a setting. Tapped
  rotates 90°. Hover or focus shows a large preview with current state; Shift
  shows the other face.
- **Gestures.** Click is the primary action. Ctrl/Cmd+click or drag-box selects;
  right-click or long-press opens the card menu; drag moves zones. Hotkeys act on
  the hovered card, else the selection (Moxfield keys: T, F, G, E, H, B, C, L,
  Shift+L, X); shuffle and new game need a modifier; `?` lists keys.
- **Counters.** Badges on the card with +/- on hover; a Counters submenu of known
  kinds (+1/+1, −1/−1, loyalty, charge, shield, stun, oil) plus custom names;
  +/- keys; proliferate. Always-visible player counters: poison, commander damage
  per opposing commander, energy, experience, rad, monarch, initiative,
  day/night. Commander tax derives from cast count.
- **Layout.** You at the bottom, opponents on top in sections that shrink and
  collapse. The player panel holds life, counters and a compact command zone
  (commander with tax badge). Library, graveyard and exile are piles at the edge
  of your area. Battlefield lanes (lands back, creatures front, others beside)
  are reorderable; identical permanents group until anything differs;
  attachments tuck under their host. The hand overlaps and raises on hover.
  Log, observations and tags live in a drawer closed by default.

## Phases

1. **Shared table, playtester on it.** Images, click-to-tap and rotation, card and
   player counters, compact command zone, piles, hover preview, hotkeys, drawer.
   Retire `TapButton` and the playtest-only table components. Older saved
   sessions are migrated or explicitly restarted, never misread.
2. **Playtester depth.** Look at top N with drag to top/bottom, reveal, mill,
   draw from bottom, top card revealed, face-down, action log, per-turn stats;
   then dummy opponents.
3. **Live client on the table.** Own-origin images; lift the private-hand image
   restriction in the [client contract](game-client.md#package-privacy-and-presentation-boundaries).
   Highlight legal candidates, click to cast and target, one prompt bar with a
   contextual Space action, compact forms only for distribute, order and number
   (with images, never raw handles), phase stops, visible yields, auto-pay
   preview. Agree SDK decision shapes with the engine lanes first.
4. **Engine on/off (future goal).** Build a board by hand, then let the engine
   resolve from it. Needs an engine entry point that loads a manual state (an
   engine plan item then). Two verbs as in Forge: *place* without triggers and
   *cast* through the stack; edits only at a priority boundary; manual-only facts
   (free P/T, custom counters) are rejected on import, never guessed. From
   phase 1, keep playtest objects engine-shaped: zone, owner, controller, tapped,
   face, face-down, summoning sickness, counter kinds, attachments, commander.

## Working method

Fast design iteration: web typecheck, affected tests and one capture of changed
screens per round; Josh judges screenshots; full browser QA only before a
production promotion. PRs land against `main`, separate from engine lanes.
