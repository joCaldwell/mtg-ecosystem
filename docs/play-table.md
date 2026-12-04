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
  table model and an affordance adapter naming each object's actions. With the
  engine off, the table records the player's actions and doesn't enforce rules;
  win, loss and other rules come from the engine, whose adapter offers only legal
  candidates and turns gestures into answers.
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
  per commander, energy, experience, rad, monarch, initiative,
  day/night. Commander tax derives from cast count.
- **Layout.** You at the bottom, opponents on top in sections that shrink and
  collapse. Playtest opponents are optional; solo goldfishing leaves
  no opponent trace. The player panel holds life, counters and a compact command zone
  (commander with tax badge). Library, graveyard and exile are piles at the edge
  of your area. Battlefield lanes (lands back, creatures front, others beside)
  are reorderable; identical permanents group until anything differs;
  attachments tuck under their host.
  Log, observations and tags live in a default-closed drawer.

## Phases

Saved playtest sessions stay readable across every phase: new fields get
defaults, older sessions are migrated or explicitly restarted, never misread.
The shared table, playtester depth, dummy opponents and hot-seat
opponents playing their own decks have landed.

3. **Live client on the table.** The live game renders on the shared table:
   supplied candidates light up, a click casts or targets, and one prompt bar
   holds the rest with a contextual Space action. Remaining: own-origin images,
   then lift the private-hand image restriction in the [client contract](game-client.md#package-privacy-and-presentation-boundaries);
   attack, block and payment by clicking; compact forms only for distribute,
   order and number (with images, never raw handles); phase stops, visible
   yields and an auto-pay preview. Agree SDK decision shapes with the engine
   lanes first.
4. **Engine on/off (future goal).** Build a board by hand, then let the engine
   resolve from it. Needs an engine entry point that loads a manual state (an
   engine plan item then). Two verbs as in Forge: *place* without triggers and
   *cast* through the stack; edits only at a priority boundary; manual-only facts
   (free P/T, custom counters) are rejected on import, never guessed. Keep
   playtest objects engine-shaped: zone, owner, controller, tapped,
   face, face-down, summoning sickness, counter kinds, attachments, commander.

## Working method

Fast design iteration: web typecheck, affected tests and one capture of changed
screens per round; Josh judges screenshots; full browser QA only before a
production promotion. PRs land against `main`, separate from engine lanes.
