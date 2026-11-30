# Engine mechanics: core, casting and stack

Every executable card lowers completely from the registered archive cut (R7) to
schema-1 KIR.
`crates/contracts/src/kir/tiers/executes.rs` validates the card shell and
ability context, `kir::check` the nodes and bindings, and `kir::tiers` derives
the [tiers](#derived-capability-tiers) the card earns. Admission requires a
fresh complete lowering and a matching catalog identity; match profiles
independently select decks and consumer features. Every shape outside the
contracts below rejects explicitly with a named detail. Those contracts record
**current support status**, not design limits: a listed subset (one verb, one
count, one wording) is where support stops today. Extend it through general
composable primitives per the [foundation plan](game-engine-rework.md#work-rules),
never a single-keyword or single-wording KIR variant, checker arm or parallel
authority. This file owns runtime
invariants, turns, card shells, Commander and hidden information, mana, casting,
costs, targets, the stack, tiers and admission; [board mechanics](game-engine-board-mechanics.md)
owns combat, permanents, entry, keywords, attachments and triggers.

The rules baseline is the frozen [2026-09-25 Comprehensive Rules](https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt),
SHA-256 `8d860e451f20f38865b725b42d82feb714c725373dd8f3b32b8652b3eeb070ca`.
Use exact `tests/fixtures` records/provenance under `packages/game-engine`,
never card facts from memory or live refresh. No name/ID/profile dispatch: card
names identify source witnesses, never mechanics.

## Runtime invariants

Compile complete exact archived source or reject; Rust contracts own executable
IR and [catalog/profile admission](game-engine-catalogs.md) is separate. Core
imports only the IR and permitted-view contracts: no compiler/parser, I/O,
clocks, OS randomness, async inference or unsafe code. Keep physical IDs, zone
incarnations, stack IDs, owners, default control and explicit grants distinct;
quantities are exact and structural arithmetic checked. Frames, inputs, events
and outcomes serialize as data; clones are independent and restore proves
accepted-input replay with exact identity.

- **Randomness.** Each shuffle or seat-local random event draws from its own
  ChaCha20 stream keyed by match seed, domain, seat and ordinal
  (`engine/setup.rs`). A private board shuffles only with a scenario seed. A
  paired substitution occupies the removed copy's physical slot.
- **Tracing.** `Game::with_trace` selects Off/Compact/Stream/Detailed; every
  mode charges the same retained payload and none changes rules behavior.
  Diagnostics enter neither semantic hashes nor permitted views. `trace()`
  exposes trusted native evidence. Detailed retains the same batch and
  diagnostic records that Stream drains.
- **Atomicity.** Stage complete rule mutations atomically. Simultaneous groups
  permit only independent read/write footprints; unsupported composition faults.
  Freeze all loss candidates before simultaneous departures, cleanup and
  adjudication. Restore proves fault reachability. Capacity/budget suspension
  never invents a win/draw, truncation or partial mutation. The proposal
  identifies the operation, and the native settlement records its committed
  facts for tracing and procedure validation.
- **Canonical actuals (E1 contract).** Every rules occurrence is one actual
  (`engine/actuals.rs`: `EventId`, `GroupId`, `Origin`, `Lineage`, `Facet`)
  with a member identity, simultaneous group, origin root and lineage; member
  indices carry no public order. `publish_actuals` is the single writer: it
  commits state and last-known facts, reduces history to one `LedgerDelta`,
  reconciles control and zones, matches triggers and delayed watchers, and binds
  step results, in that order and with or without a listener; trace and views
  project afterwards. Creation, entry, movement, counters, discard, sacrifice,
  mill, life changes, tap status, draws and settled damage use it. Positive
  damage members drive damage triggers, resolving results and combat history.
  - *Origin and lineage.* The root is the cost of a spell, activation, mana
    ability, loyalty ability, resolution payment or entry, or else a resolving
    effect, turn-based, state-based, special action or other rule; it answers
    cost accounting (CR 118.11, 606.4). Lineage lists the original proposed fact
    and applied replacements in order, the last being the immediate producer.
    "Produced by an effect" means an effect root or any applied replacement
    (CR 614.16).
  - *Facets.* A member carries at most one facet per kind (`Moved`, `Created`,
    `Entered`, `Counters`), so an entry counts once whether it arrived by move
    or by creation. Entry counters start at zero on the new incarnation (CR
    122.2, 122.6); annihilation publishes both removals in one group; damage
    that removes loyalty uses the counter facet for the clamped balance (CR
    120.3c); a zero loyalty payment stamps the use (CR 606.3–4).
    Procedural leaves such as setup, shuffle, mana and cleanup retain their
    settlement facts in the native trace. `ObjectBefore` captures the complete reversible prior row; a
    consumer outliving its batch retains its prior facts, charged in every
    trace mode.
    Discard and sacrifice attach the action to the movement member. Cycling
    adds a predicate to the discard member (CR 702.29d). Milling publishes
    one action with its player and settled count, grouped with any card
    movements (CR 701.17). Life gain and loss both publish settled balances
    (CR 119.2–10). Lifelink publishes one gain per source (CR 702.15e). A draw
    instruction publishes its settled count, and each attempt publishes its
    own completed, replaced or failed status (CR 121.2, 121.6). Tap
    status publishes changes including combat taps and regeneration. Entering
    tapped and removing a stun counter instead of untapping are separate events
    (CR 122.1d, 508.1f, 701.19a, 701.26).
  - *Settlement.* Ordered siblings settle in order; simultaneous siblings share
    one prior. Mana costs bind members and ledger change through an
    `ActualJournal`, and mana reversal inverts that delta and restores counter
    balances. Counter step results and migrated match witnesses come from the
    published members ([event witnesses](game-engine-board-mechanics.md#trigger-families-and-event-witnesses)).
    The reducer owns both the number and total amount of life gains and the
    counts of cycles and completed draws. The reducer
    runs identically when nothing matches, in every trace mode, under
    `assert_recoverable`.
- **Replacement before commit (E2 contract).** A replacement is proposed,
  matched, ordered, transformed and recomputed before one atomic commit; nothing
  is repaired after commit. `engine/replacement.rs` chooses an eligible effect
  for each member. Destruction shields and destination redirects use this
  choice against the common prior, as do token-creation and counter-placement
  quantity replacements:
  resolving placements and proliferate, entry counters, megamorph, loyalty
  costs and every token creation. The same quantity fold settles draw counts
  and positive life gains. The proposed event stays the original fact,
  so instruction checks still validate it, and the live state is the common
  prior. [Battlefield entry](game-engine-board-mechanics.md#battlefield-entry-replacements)
  adds the prospective-entrant rules. Each step is one rule unit:
  1. **Propose** the member with its count read once: counters of one kind on
     one incarnation (an entrant's new one) or one creation for its creator,
     originating at an effect root or a replacement's own placement (entry and
     megamorph counters, CR 614.1c, 614.1e).
  2. **Match** each functioning instance (one static of one permanent) whose
     event holds and that has not applied to the member (CR 614.5); an
     effect-only clause also matches after any application (CR 614.16).
  3. **Choose.** When eligible instances include an addition and a
     multiplication, the affected object's controller picks one (CR 616.1e,
     `Reason::ReplacementOrder`); same-kind changes commute and apply in
     instance order without a question. The asking step is discarded unwritten;
     `Frame::ReplacementOrder` keeps its frame, consumed input and earlier
     answers, then replays it. Simultaneous members choose in APNAP order (CR
     101.4, 616.1); after a departure replay derives a fresh offer (CR 800.4a).
     Only the chooser sees the offer. Conditional quantity replacements reject.
  4. **Transform** the count.
  5. **Record** the original count and applied instances in
     `OccurrenceResult::quantities` as the actual's lineage; the committed
     counter delta must equal the fold.
  6. **Recompute** eligibility for that member (CR 616.1f, 616.2).
  7. **Commit** the group as one batch. A replaced creation must fit token
     capacity before any token exists; a failed replay faults with no write.
     Damage keeps its specialist authority until E3.
- **Invocations.** An invocation has one owner holding the source's last-known
  facts: its stack entry, or `rules.detached` while a frame still resolves it
  (CR 608.2m, 113.7a). Frames name invocations by `StackId` and hold progress
  only; `engine/frame.rs` matches every variant without a wildcard.
- **Transactions.** Each rule step or accepted input runs on a copy-on-write
  `RulesTxn` stage; `Game::transact` publishes each seat's knowledge before
  installing it, and failure discards it. Debug builds check every cached
  publication, history charge and transaction against a full projection.
- **Hosting boundary.** The host owns auth, HTTP, OS/SQLite, clocks and
  resources; Rust DTOs generate the SDK. Viewers derive from authorization;
  seeds, snapshots, receipts, raw IDs, sidecars, internal traces, another seat's
  history and global private counters are never exposed. Host faults stay
  distinct from rules outcomes; [hosting](game-engine-server.md) owns transport.

## Execution, turns and queries

`advance(Budget)` suspends without changing rules meaning. A complete response
is checked before acceptance; illegal responses are atomic. Priority,
announcement, payment and resolving frames are separate states, with no priority
during announcement or resolution. Land plays and ordinary creature timing need
active-player main-phase priority and an empty stack; supported flash is
explicit. Land usage resets each turn. Cleanup discards to the active player's
current maximum hand size, then clears temporary effects and marked damage
atomically (CR 402.2, 514.1). Concessions are trusted recorded inputs processed
before work or queries.

Under Protocol 2 the acting viewer's `Observation` carries the `Decision`
inline; its shape (`Pick`, `Order`, `Distribute`, `Number` or `Pay`) defines
legal answers ([decision controls](game-client.md#decision-controls)). Clients
submit an `Answer` with decision-local candidate indices; the host checks it and
submits the opaque `ValidatedResponse`, whose receipts stay private and bound to
executor and state. Raw IDs, `decision_for`, full-state getters and snapshots
are trusted host APIs. Public reads mint no handles and publish no history, and
public revisions change only with permitted information. Real restore rejects
sampled origins ([search](game-engine-search.md) owns hypothetical origins).

<a id="modal-double-faced-cards"></a>
<a id="double-faced-cards-and-adventurers"></a>

## Two-part cards

The layout allowlist admits Scryfall `normal`, `modal_dfc`, `transform`, `adventure` and
`split`. Both Archive R5 parts must lower completely; the card requires
both parts' capabilities and keeps one frozen color identity (CR 903.4d).
For double-faced cards and adventurers, deck construction, commander eligibility
and zones other than the stack or battlefield use the front or normal
characteristics. Every zone change creates a fresh front-face incarnation
(CR 400.7, 712.8a, 712.14, 715.4).

A split instant/sorcery has both names, types and colors and the sum of its mana
costs outside the stack. Each cast offers only legal halves and uses the chosen
half alone through resolution (CR 709.3–4). Rooms, Fuse and Aftermath reject
(CR 709.5, 702.102, 702.127).

A modal card offers each legal face as its own cast or land play, with that
face's timing, targets, costs and entry rules; the cast face stays up
(CR 712.11b–c, 712.12–13, 202.3).

A transforming card normally casts and enters front face up. Fixed-mana
disturb permits casting its creature or Aura back face from its owner's graveyard
at that face's timing. The permanent enters with its back face up, and the
back face's printed replacement redirects moves to a graveyard to exile
(CR 614.1a, 702.146). Its own activated or
triggered ability, plain, optional or conditional, turns the same object
over, keeping effects, counters, damage and status (CR 701.27a, 712.18), and
only if it has not transformed since the ability was stacked or the delayed
trigger created (CR 701.27f). Abilities, delayed triggers and activation limits
keep the face they came from (CR 113.7a). The back face's mana value uses the
front cost (CR 202.3b). Both faces must be permanents. In-place transformation
requires the faces to agree on creature status. Transforming gives a fresh rules
timestamp (CR 613.7g).

An adventurer may be cast as its Adventure, which has only the inset spell's
characteristics on the stack (CR 715.3a–b). A resolving Adventure is exiled;
its controller may cast or play the card normally from exile until it leaves
(CR 715.3d). A countered or fizzled Adventure goes to the graveyard.

Identifying viewers see the layout, part names, active face and adventure
exile; hidden zones show neither part (CR 712.6–7). Decision context names
the chosen part after restore. Snapshots reject a face, transform count,
permission, ability face or baseline the card or zone cannot have.

Support is provisional at `Executes`. Flip, meld, prototype and Omen layouts,
battle faces and two-part planeswalker cards, daybound, craft, transform-event
triggers and two-part flashback stay rejected.

## Face-down casting

Fixed-mana morph and megamorph lower to `Definition::face_down` on single-face
permanent cards (CR 702.37a-b). `CastFaceDown` casts from hand or the command
zone (a commander only from there, since its public damage tally would name it,
CR 903.10a) as a face-down creature spell with that spell's timing,
prohibitions and cost changes; {3} is its one alternative cost (CR 702.37c,
118.9a, 708.4), priced by `Game::quote_face_down_cast_cost`. It is its own
action because the card turns face down before it is stacked. `Object::face_down`
gives the CR 708.2a values: a colorless 2/2 creature with no name, subtypes,
mana cost or abilities; captured facts keep them. A reversed cast returns the
card face up and unrevealed (CR 733.1). [Face-down permanents](game-engine-board-mechanics.md#face-down-permanents)
own turning face up and privacy. Provisional at `Executes`. Rejected: disguise
(ward), nonmana or X morph costs, "as turned face up", others' turned-face-up
events, manifest and cloak.

## Commander and hidden information

Four-seat pod admission enforces 100 cards including commander, singleton names,
commander eligibility, color identity, basic-land mana and the selected frozen
ban policy, independently of executable support. Shuffles, mulligans and
bottoming are deterministic from trusted seed and input; seeds and library rows
never enter public streams. Open decklists are a chosen information policy.

Command tax is physical and per caster, incremented only after a completed
command-origin cast; failed casts restore zone and incarnation. Graveyard/exile
return is an owner SBA choice after actual movement (CR 903.9a); hand/library
return replaces movement (CR 903.9b); declining consumes that incarnation's
opportunity. These are resumable continuations, never priority windows;
concessions drain and owner choices revalidate before queries. Commander combat
damage tracks physical source and recipient across control and zone changes. A
replaced draw of a tucked commander completes once and preserves the next card.

**Library choices** are private to their chooser and replay-proven: only the
chooser sees the cards looked at (a searcher its whole library, CR 701.23a).
Other seats see only identities and counts a printed reveal makes public,
without library order. Scry picks bottom cards, then orders both groups;
surveil picks graveyard cards, then orders the rest (CR 701.22a, 701.25a);
orders are asked only for two or more cards. Each manipulation is one atomic
event, and other seats forget remembered positions in that library. Scry,
surveil and mill clamp short libraries; mill of zero emits nothing, while
positive scry or surveil of an empty library emits an empty event (CR 701.17,
701.22d, 701.25d). Declined optional shuffles consume no randomness.
Library-top events preserve order and cannot compose with a conflicting order
write. "Look at the top N, then put them back in any order" orders the clamped
prefix, even one card (CR 701.20e); positions beyond it stay public. All of these
finish before Commander SBAs; departure never redirects attempts.

**Draw, discard and mill.** A draw instruction settles count replacements
before any individual attempt (CR 121.2a). The attempts run sequentially
without clamping to library size. Each player finishes their draws before the
next in APNAP order (CR 121.2c). A replacement can consume an attempt even
from an empty library (CR 121.6). Only an unreplaced attempt from an empty
library marks the player for a state-based loss, and only completed draws
count toward draw history and triggers (CR 121.4, 704.5b).
The discarding player chooses from their own hand; per-player choices occur in
APNAP order, earlier choices staying private while others choose (CR 701.9a–b,
101.4a). Random discard samples without replacement from the affected seat's
seeded stream. Discard clamps to hand size, a whole-hand instruction needs no
choice, and all selected cards move in one event. Mill reads each affected
player's prefix before moving any cards in the same event and mills as many as
possible from a short library (CR 701.17a–b). Result counts and characteristic
predicates read the actual moved cards through the [step result](game-engine-catalogs.md#verb-signatures).

Spells keep the printed order of fixed library, life, removal and
land-allowance instructions across blocks; fixed library steps also compose in
self-entry and attack triggers and paid source-sacrifice activations. Optional
blocks decide at resolution (CR 603.5, 608.2d). An exile spell's basic-land
search for its target's controller binds that player before exile; acceptance
searches privately and always shuffles (CR 701.24a); declining skips both.

Departures preserve seating and Commander history; simultaneous losers all leave
before cleanup and adjudication, and their objects and mana never return.
Surviving activators keep paid abilities when a borrowed source's owner leaves;
personal effects for a departed invocation controller skip rather than redirect.
Information about a specific player uses their current state or their last known
state immediately before departure (CR 800.4i), including hand size, public
graveyard facts, life and devotion. Targets still need to be legal at the start
of resolution (CR 608.2b).

Typed nonbasic lands derive intrinsic mana. Fetch activations atomically tap,
pay life and sacrifice the source before the typed search, which keeps LKI
through source-owner departure.

### Mana abilities

An admitted mana ability (CR 605.1a) pays its source tap and any supported
source counter removal, life or nested mana cost, then performs one production:
fixed symbols, any color, commander color, a color linked to an entry choice,
N mana of one color chosen from a printed list, one of the printed fixed bundles, up to five mana in any
combination of colors, or one mana of a type the controller's or opponents'
lands could produce. A printed one-type bundle may multiply by an audited
battlefield or public graveyard count read after the activation costs
(CR 605.3b, 608.2h); the planner applies earlier simulated taps and the
source's own tap before reading the permitted view, and a zero count adds no
mana. A tap-only ability may also add one mana of its printed type per named
counter on its source. A phase trigger that reads the same counter count uses
the stack (CR 605.1b, 608.2h). When quoting a spell with convoke or improvise, a reserved permanent
contributes only if it matches both before and after its reserved tap, since
mana production precedes those costs (CR 601.2g–h). A bundle is chosen in full
as the ability resolves. A devotion choice offers all five colors, then reads
devotion to the chosen color (CR 700.5). CR 106.7 is the least fixed point over
battlefield lands, each read relative to its own controller from intrinsic,
printed and granted abilities, ignoring costs and object order; if a departure
leaves no defined type while the color is chosen, the ability adds nothing. A
source with several mana abilities first asks which to activate (CR 605.3a).
Riders follow in order: damage to the controller or life gain (CR 605.3b). A
nested payment rechecks outer costs.

Printed mana abilities may use the shared [chosen-object cost](../packages/game-engine/crates/contracts/src/kir/check/mana.rs).
The written tap may choose a summoning-sick creature (CR 302.6). Reversal
restores both taps on their exact incarnations (CR 733.1). The simulator
reserves the chosen creature before planning further payments.

Statics may grant quoted mana abilities in layer 6 (CR 113.10a, 613.1f). The
recipient taps for its activator (CR 109.5, 302.6); printed then granted
abilities drive activation, views, planning and saves. Grants admit only tap and
life costs, without riders, restrictions, conditions or tapped-status filters.

Reversal (CR 733.1) restores receipt-recorded unrestricted and restricted
mana and taps, and puts a sacrificed source back as the complete prior row it
captured. An activation that paid life or performed riders is kept with every
activation of that attempt; `kept` is the explicit rules flag `!reversible()`,
set from the ability alone, never inferred from a ledger difference. The
receipt stores the `EventId`s and `LedgerDelta` its costs published
(`cost_events`, `ledger`); a reversible cost that changes a turn fact outside
that delta is refused. Reversal applies the exact inverse delta, removes
pending triggers and watcher firings of those occurrences and restores each
prior row exactly, creating no untap, gain, placement or movement trigger. A
loyalty cost is a `Counters` facet with a loyalty-cost root (CR 606.4):
`pay_loyalty_counters` changes the balance exactly (or the cost is refused) and
`stamp_loyalty_use` records the turn's activation (CR 606.3); a `[0]` cost
stamps the use and emits no facet.

CR 106.6 spending predicates distinguish spells, activated abilities and
resolution payments. The spend decision offers only eligible buckets and
validates the exact unrestricted and bucket allocation. Pools are public
(CR 106.4a–b): every seat sees the unrestricted row and the canonical restricted
buckets, and the encoded player row counts both, its restricted part in
column 20. Outside a payment the own-pool globals (19–24) also include
restricted mana; payment globals count only what that payment may spend.
`mana` keeps its unrestricted meaning because funding treats it as freely
spendable. Each `ManaUnitRule` carries purchase permissions and an optional
spend effect. Spell and activated-ability source filters use KIR characteristic
predicates. A spend effect protects the paid spell only when that allocation
spends a unit whose effect matches it. The legendary permission restricts the
payment itself. A unit with an instant-or-sorcery spend effect and unrestricted
permissions can pay other costs without protecting them. Linked creature-type permissions
capture the public choice when mana is produced, then test the purchased spell
or creature ability source at payment, even in a zone such as the hand; mana
carrying the uncounterable rider applies it when actually spent on the eligible
spell (CR 106.6, 607.2d). A "when that mana is spent to cast" rider is a
triggered ability the face carries: each unit spent on a matching spell
triggers once as the spell becomes cast, under the caster's control, with its
producer's last known information if that permanent has left (CR 106.6a,
603.7a, 608.2h); "shares a creature type with your commander" reads the
commanders' types as cast (CR 903.3). Mana empties at step and phase boundaries
(CR 106.4, 500.4).

## Casting, costs, targets and stack

Targets precede costs. Casting always offers a mana window and cannot cancel a
payable spell; reversal refunds only receipt-recorded mana and taps and restores
living players' passes. Costs never guess colors. Base cost, X, additional costs
and increases compose in that order and freeze at CR 601.2f; additional costs
never change mana value. Only the caster answers targets and casting mana. Stack
projections run bottom to top; saved announcement handles never bind successor
incarnations.

Activated abilities use a separate stack ID and historical source handle. Tap
costs enforce readiness and continuous control; failed payment reverses
recorded mana activations; sacrifice costs use ordinary post-activation SBAs.
Divided counters bind shares before costs and commit surviving shares together.

Object target slots share one candidate set, so unequal per-slot filters reject.
Stack targets use public handles and exclude incomplete entries and the
targeting invocation. Spell filters read types, exclusions and stack mana
value, including announced X. Uncounterable spells remain legal targets.
Countered abilities leave the stack; countered spells go to their owners'
graveyards, with flashback and jump-start exile applied on departure. An
audited fixed generic tax offers the target spell's controller payment (CR
118.12a, 701.6, 702.34a, 702.133a).
Paid costs stay spent. Spell copies are counterable nonlegendary token spells.

Target legality is checked at proposal and resolution start; losing it during
payment does not reverse casting (CR 601.6). If every target is illegal at
resolution, the whole program is skipped, including compensation and draws. A
target incarnation never rebinds after bounce or reentry. Target-controller
compensation reads the announced incarnation's controller, still executes when
a legal target survives destruction, and ignores owner and zone successors.

A spell can deal damage as its own source; operands that modify or counter the
source need a permanent ability. Mana-producing spells, including per-permanent
multipliers, count once on resolution and credit a staged mana event. A library
play window follows the face-up exile successors of one exact resolution with
ordinary priority, timing, costs and land allowance; leaving exile ends it, an
undone cast restores the original incarnation, and a next-turn window expires
in cleanup of the beneficiary's next actual turn (CR 400.7j, 514.2, 611.2a).

### Cost keywords and variable costs

Cost keywords with dedicated announcement or payment cells are `Executes`-only.

- **Mana symbols**: one leading `{X}`, announced nonnegative before targets
  and frozen (CR 107.3a, 601.2b); two-color or monocolored `{2/C}` hybrid,
  announced as one alternative; single-color Phyrexian, payable with 2 life
  unless below 2 life (CR 107.4e–f, 119.4). Mana value counts each hybrid
  symbol's largest component (CR 202.3f–g). Battlefield activated abilities
  announce the same symbols, hybrid then X, before targets (CR 602.2b);
  `ActivatedAbility::announced_cost` is the one total the engine locks and
  Develop plans; spell announcements are quoted in lock order, before
  reductions. Announcements that leave no mana open no mana window (CR
  601.2g). Printed mana abilities admit only two-color hybrid, announced
  before their nested payment (CR 605.3a); granted ones admit none. Several
  X, colorless or hybrid Phyrexian and snow symbols reject, as do Phyrexian
  beside "Pay N life" and announcements on modal, chosen-object,
  sacrifice-choice or off-battlefield activations.
- **Affinity** reduces generic mana by the caster's matching phased-in
  permanents at CR 601.2f (CR 702.41), each instance using the stack-static
  cost lock. Parameters: artifact, creature, artifact creature, enchantment,
  token, supported subtypes, historic permanents and outlaws.
- **Undaunted** reduces generic mana by one per live opponent for each printed
  instance at the same cost lock (CR 702.125). Develop quotes that total.
- **Outlast** is a sorcery-speed activation that pays fixed mana and taps its
  source to put a +1/+1 counter on it (CR 702.107, 602.5d). The usual
  restrictions on tapping a creature to activate an ability apply.
- **Split second** restricts casting and nonmana activations while its spell
  is anywhere on the stack (CR 702.61a–c). Mana abilities, special actions
  and triggered abilities continue normally.
- **Cost changes** "costs {N} less/more [for each ...] [if ...]" apply as the
  total locks (CR 601.2f): spells' static changes and an activated ability's own
  `cost_changes`, read from the source like its statics and locked on the
  activation (CR 602.2b). Counts include counters of one named kind on the
  source (a count of all kinds, in a cost change or static condition, rejects as
  `all-kinds-counter-count`), the controller's unfiltered hand size and, for "{X} less, where X is", the greatest
  or total power or toughness of public permanents (`Amount::Total`); generic
  mana never goes below zero (CR 118.7d). Maximum-reduction, colored-only and
  other qualifiers reject.
- **Delve** exiles cards from the caster's graveyard for generic mana after
  the cost locks, committed with the remaining payment (CR 601.2h, 702.66).
- **Convoke** taps the caster's untapped creatures after the mana ability
  window for generic mana or mana of each creature’s color; summoning sickness
  does not limit it (CR 601.2h, 702.51). **Improvise** taps untapped artifacts
  for generic mana likewise (CR 702.126).
- **Assist** reports `keyword:assist`: it needs a second player’s mana ability
  window and generic allocation before the caster pays (CR 702.132).
- **Cycling** is a hand activation on any card type paying fixed mana and
  discarding the card, then drawing one (CR 702.29a). **Typecycling** pays the
  same, then searches for one card of its type (basic land, or an allowlisted
  land or creature subtype), reveals it, puts it into hand and shuffles (CR
  702.29e–f).
- **Kicker and multikicker** announce one linked, fixed mana cost once or
  repeatedly before targets (CR 601.2b, 702.33a, c–e). The cost stacks with
  the spell's other costs before increases and reductions, and leaves the
  spell's mana value unchanged. "If this spell was kicked" is
  `Cond::CostPaid`. A linked entry replacement reads the resolving spell's
  exact payments for conditional or per-payment counters (CR 400.7d,
  614.12). A new entry from another zone carries no such payments.
  Develop quotes the total before planning a repeatable payment.
- **Entwine and escalate** add fixed mana for the mode announcement
  (CR 601.2b/f, 702.42, 702.120). Entwine offers all modes alongside the
  printed choice. Escalate prices each selected mode beyond the first.
  The selection sets the targets before payment, and its instructions
  run in printed order. Develop chooses a free selection.
- **Overload** (CR 702.96, 612) offers a fixed alternative cost. Paying
  it replaces the checked spell program's single battlefield target with
  a matching set. The admitted effects destroy, move to exile or owners'
  hands, or deal fixed damage. The overloaded program can be announced
  with no legal targets for the ordinary program and uses the same stack
  mana value. More complex text changes reject at the keyword.
- **Devoid** uses the card's colorless characteristics everywhere while
  retaining the printed mana symbols and color identity (CR 604.3,
  702.114, 903.4).
- **Buyback** (instant/sorcery) is an optional fixed additional mana cost; on
  successful resolution the paid spell goes to its owner’s hand. A copy ceases
  to exist and flashback still exiles the original on departure (CR 702.27a,
  702.34a, 707.10a).
- **Spectacle** offers a fixed alternative mana cost after any opponent
  has actually lost life that turn, including an opponent who has since
  left. The cast and simulator quote read the same turn ledger
  (CR 118.9, 601.2f, 702.137).
- **Storm** repeats a copy instruction using the cast event's turn count
  for all players, minus the triggering cast. Each copy can keep its
  original targets or choose new ones. Copies are put directly on the stack
  and do not increase the cast count (CR 702.40a, 707.10).
- **Evoke** (permanent without X or hybrid) is a fixed alternative mana cost
  announced with the optional costs on hand or command-zone casts; it replaces
  the mana cost, not the mana value, and a copy keeps it (CR 118.9, 702.74a,
  707.10). The entry trigger reads the completed cast and its controller
  sacrifices that exact permanent (`SacrificeSource`, CR 603.4, 701.21a).
  Develop evokes only when the full cost cannot be funded.
- **Unearth** (permanent, fixed mana) is a sorcery-speed graveyard ability
  whose delayed trigger returns the exact card, captures the move and exiles
  that permanent at the next end step. The returned incarnation has haste and
  is exiled instead of leaving the battlefield for any other zone; a card
  that left the graveyard returns nothing (CR 400.7, 603.7, 614.1a, 702.84a).
- **Dash** (creature without X or hybrid) is a fixed alternative mana cost
  announced like evoke (CR 702.109a). The paid cost registers a
  [delayed body](game-engine-board-mechanics.md#delayed-and-reflexive-triggers)
  and grants haste to the permanent the spell becomes. The
  [keyword lowerer](../packages/game-engine/crates/compiler/src/compose/keywords.rs)
  lists the machinery still needed by madness, bestow, foretell, cascade
  and rebound.
- **Flashback** (instant/sorcery without X or hybrid) casts from its owner's
  graveyard at normal timing (CR 702.34a, 118.9). Its alternative cost supports
  fixed mana, fixed life payment or sacrificing a fixed number of creatures
  or lands of one basic land type. A nonmana payment can also accompany fixed
  mana. The public stack entry marks it and the spell is exiled on departure.
  An abandoned cast returns it to the graveyard (CR 733.1).
- **Jump-start** casts from its owner's graveyard at normal timing for its
  mana cost and discarding one card as a private chosen-object cost. The
  cast requires a card to discard and exiles the spell on departure
  (CR 702.133a, 601.2h).
- **Retrace** (instant/sorcery without X or flashback) also casts from its
  owner's graveyard at normal timing for its mana cost, discarding one land
  card from hand as a chosen-object cost after mana; it is not offered without
  one, and the spell leaves the stack normally (CR 702.81a, 601.2h).
- **Escape** ("Escape—[mana], Exile N other cards from your graveyard", no X,
  hybrid, delve or other graveyard route) is a graveyard cast whose fixed mana
  replaces the mana cost and whose exile picks N other own graveyard cards
  after mana; it is not offered with fewer, and the spell leaves the stack
  normally (CR 118.9, 702.138a). Other escape costs and "escapes with" reject.
  Develop plans chosen-payment graveyard casts from the engine quote.
- **Play permissions** use the same proposal check for exile, Adventure,
  and the owner's graveyard. A permission specifies the origin zone,
  whether it permits playing lands, and either exact card incarnations
  or a filter over the proposed spell face. A static permission can
  require a live condition or limit uses per turn. A completed cast spends
  one use of the permission it chose. These permissions use the card's
  ordinary timing and costs (CR 400.7, 601.2, 611.2–3, 514.2, 715.3d).
- **Additional sacrifice** ("As an additional cost to cast this spell,
  sacrifice a/an [quality]") is paid after mana and not offered with nothing to
  sacrifice (CR 601.2b, 701.21a). Other additional costs reject as
  `kind:additional-cost:<term>`; ward rejects.
- **Activation costs** combine tap, mana, source sacrifice, life and removing
  fixed admitted counters from the source. The exact removal belongs to the
  same atomic cost batch as the tap, with the previous counter balance and
  timestamp kept by the ordinary mana reversal receipt. Unpayable abilities
  are not offered (CR
  119.4), and one without mana skips the mana window. A chosen sacrifice can
  take several permanents, any permanent or "another", optionally also tapping
  the source (CR 701.21a). Its quality is one card type or a union of types, a
  subtype alone or with its one type, one color (CR 105.2) and token or
  nontoken status (CR 111.1); conjoined types ("an artifact creature") reject.
- **Graveyard source**: "[Mana], Exile this card from your graveyard" works only
  in its owner's graveyard and for that owner; the card stays the source through
  announcement and is exiled after mana (CR 113.6j, 602.2a–b, 701.13a).
- **Chosen objects** (`ChosenObjectCost`, CR 601.2g–h, 701.9, 701.13, 701.26): a
  fixed number of cards to discard from the controller's hand (any or one card
  type), untapped controlled permanents to tap (any, one type, one subtype, or
  artifact or creature), or own graveyard cards to exile (any, one type or one
  subtype), combinable with mana and `{T}`. A summoning-sick creature can pay a
  written tap cost, but its own `{T}` needs control since turn start or haste,
  and one tap cannot pay both (CR 302.6). Picks follow targets and mana in
  object order and commit in one rule step; discard picks stay private until the
  move (CR 400.2). The ability is offered only if enough objects remain after
  funding mana. Random or whole-hand discard, variable counts, other
  graveyards, self-exile from hand and chosen-object mana abilities reject.
- **Crew** (CR 702.122a) uses priority and the stack; its cost chooses other
  untapped creatures the activator controls with enough combined current
  power, and summoning sickness does not prevent paying it.
- **Restrictions** are permission gates. "As a sorcery" is main-phase timing;
  your turn, your upkeep, your turn before attackers, combat, end of combat and
  not your turn are typed windows. "Only once each turn" and "no more than
  N times each turn" (stack abilities only) number each use per source
  incarnation and ability, surviving control changes (CR 400.7, 602.5b–d).
  "Activate only if" is read once as activation begins (CR 602.5): an audited
  `kir::ActivationCondition` counts permanents you control, your graveyard or
  hand, the source's facts, your turn facts (tokens created, spells cast,
  instant/sorcery spells, attacks, life gained, artifacts or creatures
  entering under your control; any creature died), one opponent's matching
  permanents or more matching permanents than you, your
  largest same-name group (CR 201.2; nameless objects share no name), card
  types in your graveyard, your creatures' total power (negative powers count,
  CR 107.1b), whether the source entered this turn, or life above your starting
  total, kept on the stack entry for restore. "If A or if B" is one
  disjunction and "A and B" one conjunction. Thresholds fit `u32` and clamped measures (life gained, total
  power, life above start) compare only "at least". A reversed mana activation
  clears the turn facts its costs set (CR 733.1). Develop's mana plans leave
  sources with the newer conditions out.

### Targets, selection and tap/untap

Battlefield targets use one legality check for castability, announcement and
resolution (CR 601.2c, 608.2b). Criteria can combine card types, subtypes
(including changeling), supertypes, colors, supported keywords, token status,
control, tapped/untapped and attacking/blocking status, and fixed stat bounds.
A creature target can name subtype alternatives, each requiring a creature in
the admitted card types (CR 205.3d). An ability with one target occurrence can
exclude its source with “another.” Library-top placement can target a permanent
by alternative card types (CR 400.3, 401.4).

Graveyard targets check the announced incarnation, its owner's graveyard and
its printed criteria, including secondary card types, multicolored cards and
fixed mana-value bounds or the spell’s announced X (CR 400.7). Exile, return to
the owner's hand and placement on top of the owner's library can target a card
in any or an opponent's graveyard. A permanent returned from your graveyard
uses the battlefield entry procedure for Aura attachment and land entry
choices. A creature can enter from any or an opponent’s graveyard under the
specified controller while retaining its owner (CR 110.2, 110.2a). A following
life-loss instruction can read that card’s last-known mana value (CR 202.3,
608.2h), and an exiled target's printed creature type can govern a later “if it
was a creature card” instruction. A certified "it" or "that" can reuse the
block's sole announced incarnation, and "this [permanent]" names the current
source for tap, untap and owner-zone moves (CR 400.7).

One optional battlefield or own-graveyard target can bind independent destroy,
tap, untap, move, counter and end-of-turn leaves; zero targets skips the
instruction. A life or draw step may read that target only as a whole operand
("that creature's power", "its controller"), which skips the step when absent;
the target inside a sum or product rejects (CR 608.2b, 608.2h).

A counted occurrence ("two target", "up to three target", two through seven) is
the program's only occurrence: one `Pick` of exactly or up to N distinct
objects (CR 115.3, 601.2c). Exactly N requires N legal objects to cast or
place. Battlefield destroy, exile, return to hand, tap and untap affect legal
members in one simultaneous event using a `Targets` set. P/T, keyword and
combat-restriction leaves, a spell's own damage and graveyard returns to hand
or exile can run per member. An unchosen or illegal member skips its leaves.
If chosen targets are all illegal, the spell or ability does not resolve
(CR 608.2b). Per-member damage uses separate events. A required resolution
sacrifice gating a return of announced graveyard targets returns the legal
targets tapped simultaneously once payment starts (CR 118.11–12). A single battlefield tap, untap,
destroy, exile or return-to-hand batch can announce any number of distinct
legal targets, exactly the announced X, or up to it (CR 115.3, 601.2b–c);
exact X is bounded by the candidates offered at announcement, and zero targets
still lets untargeted actions resolve. Other graveyard group entries, derived X
counts, mixed required and optional occurrences and optional permanent spells
reject. "Target player or planeswalker" announces either entity (CR 115.1,
120.3). Already-matching tap status emits no event and combat membership is
preserved. "Put a +1/+1 counter on each [creature filter]" applies
simultaneously to the current set; “Tap all creatures target player controls”
reads that player’s creatures at resolution.

`ChooseObject` returns one controlled permanent chosen at resolution (CR
608.2d); departures that change the offer invalidate pending answers, empty sets
skip the move, and commander owners may choose the command zone (CR 903.9b).
Hidden hand choices and untargeted multi-object selections reject.

## Derived capability tiers

Each definition earns the tiers shared by all of its checked execution paths
and required capabilities. `kir::check` derives kernel qualification as it
proves each operation and its operands. `kir::surface_tiers` provides the
reviews earned by the named capabilities. New execution paths start at
`Executes`. A card name, Oracle ID or profile has no role in this decision.

| Tier | Earned when | Admits to |
| --- | --- | --- |
| `Executes` | the operation has an executor and a rules test | dynamic headless pods; a runtime fault is the pod's `RulesFault` |
| `HeadlessQualified` | it ran in the pod parity corpus with state validation and snapshot round trips | `--analytics-out` and paired runs |
| `Search` | its hidden-information behaviour is reviewed for the sampler | profiles requesting search |
| `Hosting` | every decision it raises has source labels and a client control | profiles requesting hosting |

The three reviews above `Executes` are independent. A rejected hosting or search
request names the capabilities that need review (`UnreviewedCapabilities`)
or the definitions with an unqualified execution path (`UnqualifiedExecution`).

Foundation work is gated only on `Executes`; higher tiers are earned when
training or hosting resumes. Today a few shapes keep earlier higher-tier
reviews, for example fixed draws of one or two cards (`StepProgress::Sequence`
settles one draw attempt per rules transaction, CR 121.2). Such shape-specific
carve-outs are current status, not design.

**Current behavior (transitional).** `Executes` is still decided per surface, each
row independent (CR 113.3, 602.1, 603.1, 608.2), and a surface without a row
rejects under `cell:<surface>:<detail>`. The direction is to admit any
well-typed composition the checker resolves and retire this matrix
([open debt](game-engine-rework.md#open-engineering-debt)):

| Surface | Executes |
| --- | --- |
| Instruction × stack object | A checked KIR node with operands bound in its spell, activated or triggered context. |
| Target route × stack object | Battlefield permanents/creatures and any-damage targets everywhere; players and own-graveyard cards for spells and triggers; stack targets for spells and activations. |
| Cost × route | The [costs](#cost-keywords-and-variable-costs) above, only where that announcement route pays the complete cost (CR 602.2b). |
| Event | An admitted `kir::EventPattern` on a battlefield permanent, with at most one audited intervening condition; reviewed patterns keep their capabilities, others use `EventTriggerV1`. |
| Static, mana, keyword | Own entry tapped, scoped continuous changes, mana grants, rule statics and P/T CDAs (`characteristic_power_toughness_v1`); the [mana abilities](#mana-abilities) (`kir::mana_ability_tiers`); evergreen keywords without parameters. |
| Kernel node | A [kernel node](game-engine-catalogs.md#kernel-ir) with checked children, bindings and an executor for its stack context. |
| Card shell | Normal cards and [two-part cards](#two-part-cards) whose parts have complete bound source and supported spell costs and keywords. |

Sentences resolve in printed order (CR 608.2c); sorcery-speed activations use
main-phase timing (CR 602.5d); tokens recover from the creating recipe.
[Compositional lowering](game-engine-catalogs.md#compositional-lowering) owns
the source, pronoun and reference checks.

## Admission and policy boundaries

The Foundations profile supplies the retained hosted and search decklists; other
R5 fixture catalogs exercise private rules and compiler tests.

Develop policy uses permitted observations and public IR features; it may
estimate value but never determines legality or inspects hidden state. Core and
policy share the `mtg_core::query` filter and board-wide predicates: core reads
derived state through a private adapter, a policy reads only `VisibleObject` and
`PermittedView`, and an unpublished fact answers `Unknown`. Core's own target
legality remains the authority. Paid accepted-pod prefixes, private board
setups, synthetic IR controls and fixed-index completion games stay separately
labeled ([historical evidence](game-engine-storage.md#historical-evidence));
[catalogs](game-engine-catalogs.md) own reproduction.
