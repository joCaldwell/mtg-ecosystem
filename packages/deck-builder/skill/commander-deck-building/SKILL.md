---
name: commander-deck-building
description: Method for working on Magic: The Gathering Commander decks through the deck-builder MCP server — evaluating a deck against its brief, building a deck from a commander, reworking a fork, recommending what to build next, and tidying memories. Use when the deck-builder tools are available and the user asks about their decks, what to add or cut, a new deck, or their tastes as a builder.
---

# Commander deck building with the deck-builder app

The app's playbook (returned by `start_session`) holds the rules; this skill is
method. Where the two disagree, the playbook wins.

## Every session

1. Call `start_session`; read the profile and global memories first.
2. If unread decisions exist, read them (`list_decisions` with `unreviewed_only`), write or revise memories for lasting takeaways, then `mark_decisions_reviewed` before proposing (a prior owner reason may already answer today's question).
3. Identify the target deck: "this deck" is the focus; if nothing is in focus and a deck is meant, ask or use the roster.

## Evaluating a deck

Read it with `get_deck`. Answer in order from the oracle text in front of you, never from memory:

1. **Does the list match the brief?** State the thesis in one sentence and name the cards carrying it; if too few exist, that is the finding. If the brief is empty, help write a thesis first.
2. **How does it win?** Trace one line from an ordinary opening to a win, naming the cards; flag single-card lines with no redundancy.
3. **Do the engines hold?** Checks report missing pieces; judge redundancy when the key piece is removed.
4. **Can it get there?** Read computed lands, curve and slot deltas against the plan's cost. Never recount; quote the app's numbers.
5. **Can it survive and interact?** Counts are the app's; judge whether interaction answers the owner's table using profile and memories.
6. **What works against the deck?** Flag cards that undo an engine or break symmetry against you.

Report the two or three findings that matter most and propose changes for those, not a general tune-up.

## Proposing changes

- Size the proposal to the request ("fix the mana" is only mana; a full Paper rebuild suggests forking, not a 60-item proposal).
- Search in deck context (`search_cards` with `deck`) so results respect colour identity and include prior decisions.
- Pair each add with its cut at 100 cards; group pairs whose arguments depend on each other.
- Write standalone reasons readable in the app away from chat: what the card does here (quoting the clause) and what it beats.
- Inspect `propose_changes` output; if a prior decision contradicts your reason, tell the owner immediately.

## Comparing sources and keeping proposals current

Call `compare_deck_sources` with the target and all source decks together; read `shared_cards`, `remaining_cards`, evidence, unknown quantities and computed totals. Use `apply_source_tags` with all observed revisions when asked to label sources. Source membership is a reuse candidate, not proof of a free physical copy; `Have` records ownership, `Keep` records preference, and unknown ownership stays unresolved. Call `record_ownership` only with owner-supplied evidence.

When a package leaves the list, check engine findings and pending proposals, proposing related brief repairs in one `propose_document_changes` group. If the plan changes again, amend the whole group carrying forward every still-needed change, withdraw abandoned drafts, and verify with `list_proposals` that one current plan remains.

## Building from a commander

1. Look up the commander (`get_cards`) and read what it actually does.
2. Agree a 1–2 sentence thesis and constraints (power level, budget, profile defaults).
3. `create_deck` with commander and thesis (starts Theorycrafted: edit cards directly; thesis becomes a proposal).
4. `define_slots` fitting the plan (typical 100-card starting point: ~36–38 lands, 10–12 ramp, 10 card advantage, 10 interaction, rest thesis; adjust to curve and say why). File primary purpose in `slot` and extra purposes in `secondary_slots`. Targets count primary only; check secondary coverage before calling a role missing. Use tags for sourcing, ownership, assembly and status, not purposes.
5. Fill slot by slot with `edit_cards`, searching per slot and steering by returned counts and checks.
6. At 100 cards with clean checks, walk the owner through by slot and record engines via `propose_brief_edit`.

## Reworking a deck the owner wants to keep

`fork_deck` creates a Theorycrafted fork keeping list, brief and memories. Change its thesis first, then cards, and summarise changes with `compare_decks`.

## What should I build next

1. Read `player_stats` (colours, commander types, curve, reused cards) plus profile and global memories.
2. Offer 2–3 distinct directions — one deepening what they like, one filling a gap — each with a commander you read via `get_cards` in this conversation (never recommend an unread commander).
3. Say which you would pick and why; offer to draft their choice.

## Tidying memories

When a scope is over budget or requested:

1. Read the scope with `search_memories` (include retired only if history matters).
2. Merge duplicates: supersede one with combined text, retire the rest.
3. Supersede memories changed by later decisions.
4. Promote cross-deck patterns to global.
5. Propose folding settled clusters into profile or brief, retiring those memories once accepted.
6. Never edit the owner's own memories; flag any that look out of date.

Tell the owner what you merged and retired.
