# Play table plan

Kind: Active plan. Delete when phase 4 lands, moving lasting rules into
[game-ui](../packages/game-ui/AGENTS.md), [design](../packages/multiverse/web/DESIGN.md)
and [game-client](game-client.md).

**Goal (Josh, 2026-12-03).** A best-in-class solo playtester and one battlefield,
hand and control set shared with the rules-enforced client. Modes differ only where
necessary: live games show opponents and prompt responses; playtest allows free
leave/resume, undo and edits. Earlier table decisions are void. Josh's calls:
own-origin card images everywhere (so private hands show art without leaking it);
single click runs a battlefield card's primary action (double-click setting); dummy
opponents follow the shared table. References: Moxfield/Archidekt hotkeys and menus,
Forge prompts/yields/dev mode, MTGO multiplayer layout.

## Table design

- **One table, two adapters.** `game-ui` owns chrome and layout
  ([manual](../packages/game-ui/AGENTS.md)); hosts supply the table model and
  affordance adapter. Engine-off playtest records actions without enforcing rules;
  engine-on live games offer only legal candidates and turn gestures into answers.
  Opening hands never lock the playtest table. Drawing,
  playing a card or passing the turn keeps the hand. Bottom counts are hints. Attack
  and block marks leave life and commander damage to the player. The step menu
  controls whether marking an attack also taps the attacker (on by default).
- **Cards.** Image-first (text fallback + setting). Tapped rotates 90°; hover/focus
  shows live preview; Shift shows the other face.
- **Gestures.** Click = primary action; Ctrl/Cmd+click or drag-box selects;
  right-click/long-press opens card menu (on empty table space, the table's game actions
  menu); drag moves zones. Hotkeys act on hovered
  card else selection (Moxfield keys: T, F, G, E, H, B, C, L, Shift+L, X); shuffle
  and new game need a modifier; `?` lists keys.
- **Counters.** Card badges with hover +/-; Counters panel (+1/+1, −1/−1, loyalty,
  generic, then charge, shield, stun, oil, custom); +/- keys; proliferate. Always-visible player
  counters: poison, commander damage per commander, energy, experience, rad,
  monarch, initiative, day/night. The playtester counts commander casts. Live shows the owner’s next tax off the stack and the locked tax on it. A Card marks setting
  hides such marks on table cards (the preview keeps them).
- **Layout.** Seat bar at top: one black band with an uneven amber lower edge, one
  equal chip per player (life total, menu, then one tag line: hand count always
  first, cards attached to the player, the rest with skips to come after poison and crowns, and a "+N" opening the counters
  panel for what does not fit), yours first then
  opponents in turn order; chips don't move and count waiting choices. The turn
  player's name, dot and life are amber over an amber pulse on the edge (static under
  reduced motion, paused while unseen); the shown board's chip has a thin seat-colour
  line above it. The two cues are independent. During an attack the live table's attacked
  chips say what core forecasts combat damage will do; the client works nothing out, and
  shows nothing and no hint where core has no result (Josh, 2026-12-22). A picked board holds until the turn
  changes; unpicked, a player who is out sees the turn player's board and a finished
  game shows the winner's (Josh, 2026-12-14). When full chips need more rows than
  compact cells, the chips become cells (total, name and menu; stacked when narrow),
  which wrap only when a row can't hold them. The stack is a button in the
  top bar beside Log and Effects, in fixed room, so an object coming or going moves
  nothing in the bar or on the board. It shows the top object's art and the count; pointing
  at it or focusing it previews every object with its target arrows. Its drawer opens and
  closes only by the button, its close button or Esc, never by itself and never by an
  outside press, and stays open as the stack empties (Josh, 2026-12-21).
  Every open drawer pushes the board at every width: cards re-fit beside it, the hand keeps
  its drawer-closed size (fanning tighter), and nothing is ever under the drawer. Rail holds command zone (commander with nonzero tax badge) and library/graveyard/exile
  piles of the shown board (live totals are engine-owned, read-only). Live play starts focused. V or the layout button
  toggles Panorama, with your board and rail below up to three opponents. Changing
  views keeps the decision and assigned seats. A choice confined to a hidden
  battlefield borrows a mat until answered, undone or manually replaced.
  Blockers drop on attackers where
  shown; off-screen attackers against you, or blockers of yours, stand above your creatures. Centred reorderable battlefield
  rows split the board evenly whatever they hold (creatures front, others, lands
  back; the Rows setting's Auto puts others and lands side by side in a back row
  when three rows would hold unreadably small cards). Identical permanents group
  until anything but tapping differs (tapped copies lie across the untapped);
  attachments tuck under hosts. Log, observations and tags
  live in a default-closed drawer.
- **Bots' turns (Josh, 2026-12-23).** What a bot casts on its turn lines up as readable
  cards, then flies to a list left of the hand that stays until your first
  action on your own turn or a click on it. A crowded round shortens every card alike to
  about 3 s in all and drops none; an attack on you keeps its own time. Your own turn, and
  answers to your spells, play on the stack.
- **Large windows (Josh, 2026-12-21).** Past 1080p, board cards, hand and preview grow
  with the window; the hand only into height the rows can spare, so no board card shrinks for it:
  stacked attachments or a reveal can take that growth back. Attackers
  and blockers on your board shrink cards, never the hand; on your turn nothing moves before blocks (Josh, 2026-12-23). The
  playtester's opening hand is large, with every player's chip, until kept.
- **Width (Josh, 2026-12-13).** No phones or portrait: both tables need a
  landscape window at least 64rem (1024 px, a medium iPad held sideways).
  Otherwise `TableMinWidth` shows one shared message instead.

## Phases

Saved playtest sessions stay readable across every phase (new fields default; old
format-1 sessions migrate or restart explicitly, never misread).

3. **Live client on the table.** Live games render on the shared table: supplied
   candidates light up (mana-only sources don't), hover lists actions, click casts
   or targets, and attackers/blockers pair by clicking; an attacking stack carries its number, sent to the player clicked. In combat (Josh, 2026-12-23) a line joins each blocker to its attacker until damage, past eight only the pointed creature's; attackers and blockers show the fight keywords core reports. The decision bar above
   the hand (`TableDecisionBar`) holds the rest in zones: L source name,
   progress and prompt; C options in core's order; R secondaries, Cancel
   (wire `cancel` only), primary last on Space. At priority it lists no card; while it offers choices, Space never passes with the stack empty (Josh, 2026-12-24). The bottom bar stays centred
   and hugs its content, with no reserved space: when content changes it
   resizes and its controls glide, enter and leave over ~200 ms eased
   (instant under reduced motion), never jumping, clipping or overlapping.
   Overflow opens a tray upward at the bar's width when it opened. No draft errors: red only for a refused answer. A pick undoes
   by clicking it again; a stack of alike permanents carries the
   number chosen from it, and one click takes what an exact count still needs, else
   one; Clear only when max ≥ 3. Esc undoes in the order things were done, another
   seat's board opened since the last pick included; Space never declines while a
   creature waits for its partner, nor gives an attack up, nor casts without targets. Mana is always the real
   symbol: bright chosen or paid, dim owed, grey unpayable. Equivalent payments run immediately.
   Otherwise the cost strip preselects dotted advice. By hand, one owed symbol is
   always next (click another to change it, and sources that can't pay it go dark);
   a click on a source or reserve mana pays it. A source with a mana
   cost asks for it first, in the same strip: used mana moves there on a click,
   and a thin line joins the two. The strip shows only what is owed, each used
   card the mana it makes; reserve mana is spent only when clicked. All of it is core's count. Auto fills the rest and
   is off when it wouldn't cover the cost; Undo and Esc work until Pay (Space).
   Side effects, and taps of creatures without mana of their own, are labelled
   before commitment; Auto-pay lays such a plan out before it pays. The board holds still through
   casting, with staged sources dimmed in place and stacks intact. Stops govern
   priority after payment. Confirm losing floating mana by default. Scry, surveil,
   library orders, Brainstorm's put-back, inspected sets and picks among cards in
   a library, graveyard or exile under 5 cards (a
   live look counts every card it shows, dimming those not on offer, and
   waits to be answered even with none on offer), in
   both clients (playtester Look, Scry, Surveil), open `CenterStage` over the
   blurred table: View table or Esc hides the stage with its draft kept, one
   card submits from the bar, more than 3 rows (or 3 too wide) pick from a menu. Core's
   follow-up order is answered from the arrangement only on an exact candidate match. Pile browsing, searches and picks among five or more off-table
   cards open the shared `Gallery` on the stage: grown from its pile,
   eligibility only from core's decision (the playtester's from the recorded
   action), no opponent library, View table/Esc keeps its draft, search and
   scroll. A face-down exiled card shows its face,
   corner-marked, only to a viewer core lets look; on the battlefield its back carries its name, for that viewer. Top bar: Back; steps (independent stops, white dot your turn, orange others’; Combat ▾ opens its steps);
   primary button (Resolve/Pass, ▾ yields/Always pass/Full control, held yield with
   Cancel, or acting seat); auto-pass `↷` chip; Log, Effects and Settings (including game actions). The
   steps hold the bar's midline and never move: the turn grows leftward, the
   primary and notes rightward, and combat opens as a tray over the track. Host
   `autopilot.rs` owns stops (Standard; held Ctrl = full control), yields and
   Always pass rules; browser sends settings and draws status. `PlayLog` diffs seen views. Remaining: graveyard order (SDK-3),
   event list; Dice and Concede await client support.
4. **Rules on from a board.** A board built by hand starts a new game with the
   rules on; the playtest stays as it was. Switching the rules off ends that game,
   then opens the playtest: as it was, or with the game's board (after a rules
   error, its last main phase before that) taken as one undo step once the
   player has seen all it can't hold. While rules are on nothing is placed or
   cast by hand. Free-text counters load. Hand-set power/toughness and any other
   fact the engine can't take are refused, all at once, never guessed. Cards left
   out and opponents' decks are remembered with that playtest only. The player,
   never "Fix all", decides that a kept copy becomes a token.

## Working method

Fast iteration: web typecheck, affected tests and one screenshot capture of changed
screens per round (Josh judges screenshots); full browser QA only before production
promotion.
