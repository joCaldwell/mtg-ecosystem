---
name: commander-deck-building
description: Method for MTG Commander decks via the deck-builder MCP server — evaluating against a brief, building from a commander, reworking a fork, recommending what to build next, and tidying memories. Use when deck-builder tools are available and the user asks about their decks, adds/cuts, new decks, or builder tastes.
---

# Commander deck building with the deck-builder app

The playbook (`start_session`) holds the rules; this skill is method. Playbook wins on conflict.

## Every session

1. `start_session`: read profile and global memories first.
2. Unread decisions: `list_decisions` (`unreviewed_only`) → update lasting memories → `mark_decisions_reviewed` before proposing.
3. Target deck: `"this deck"` is focus; else use roster or ask.

## Evaluating a deck

Read via `get_deck`. Evaluate in order from oracle text, never memory:

1. **Brief:** State thesis in one sentence and name cards carrying it (write one first if empty).
2. **Win line:** Trace an ordinary opening to a win; flag unredundant single-card lines.
3. **Engines:** Judge redundancy under key-piece removal.
4. **Mana & curve:** Check app lands, curve and slot deltas against plan cost.
5. **Interaction:** Use the app's counts and judge whether the interaction answers the owner's table (profile + memories).
6. **Anti-synergies:** Flag cards undoing engines or breaking symmetry against you.

Report the top 2–3 findings and propose only for those.

## Proposing changes

- Size to request (suggest forking over a 60-item Paper rebuild).
- Search via `search_cards` (`deck` set) for identity and prior decisions.
- At 100 cards, pair each add with a cut; group coupled pairs.
- Write standalone reasons (quote clause + what it beats); surface prior-decision contradictions immediately.

## Comparing sources and keeping proposals current

Call `compare_deck_sources` with target and all sources together (`apply_source_tags: true` with observed revisions only when asked to label). When a package leaves, propose related brief repairs together via `propose_document_changes`; amend/withdraw stale drafts so `list_proposals` shows one plan.

## Building from a commander

1. Read commander (`get_cards`); agree 1–2 sentence thesis and constraints.
2. `create_deck` with commander and thesis.
3. Plan ~36–38 lands separately, then `define_slots` for 10–12 ramp, 10 card advantage, 10 interaction and the thesis. Adjust to curve and say why. Check secondary coverage before calling a role missing.
4. Fill slot by slot via `edit_cards`, steering by returned counts/checks.
5. At 100 cards with clean checks, walk through by slot and record engines (`propose_brief_edit`).

## Reworking a deck the owner wants to keep

`fork_deck` → update thesis first → edit cards → summarise via `compare_decks`.

## What should I build next

1. Read `player_stats`, profile and global memories.
2. Offer 2–3 distinct directions (deepen tastes + fill a gap), each with a commander read via `get_cards`.
3. Recommend one and offer to draft it.

## Tidying memories

`search_memories` for scope → merge duplicates (supersede one, retire rest) and supersede stale entries → promote cross-deck patterns / propose folding settled clusters into profile or brief → flag (never edit) owner memories and report changes.
