//! Observing one event: the passes over abilities that wait, are held by
//! objects or are on emblems, and the triggers each match enqueues.
//!
//! Modules:
//! - `times`: how often an event makes an ability trigger (CR 603.2d).
//! - `tap_damage`: tap-damage prediction for mana-production triggers.
use super::invariants::Referents;
use super::*;
use crate::engine::deeds::{Bundle, DeedKey, Reader, Watched, repeats_placement};
use crate::engine::resolution_triggers::WaitingRow;

mod tap_damage;
mod times;

pub(in crate::engine) use tap_damage::{TapEffects, tap_damage_due, tap_effects};
pub(super) use times::TriggerStatics;

/// Whether an ability already saw a member of an occurrence.
pub(super) type SeenMembers = BTreeSet<(DeedKey, Option<ObjectId>, EffectiveTriggerAbility)>;

/// The committed publication an event is part of.
pub(super) struct Published<'a> {
    /// The game just before it.
    pub(super) prior: &'a RulesTxn,
    pub(super) occurrence: &'a OccurrenceResult,
    /// Everything it did, in the order its abilities are found.
    pub(super) all: &'a [Bundle],
    pub(super) public_order: &'a [ObjectId],
    pub(super) seen: &'a mut SeenMembers,
}

/// One event as one pass's observers see it.
#[derive(Clone, Copy)]
pub(super) struct Shown<'a> {
    event: &'a TriggerOccurrenceId,
    bundle: &'a Bundle,
    /// CR 603.10a: whether the observers are the game before the event.
    look_back: bool,
    before: &'a RulesTxn,
    after: &'a RulesTxn,
}

impl<'a> Shown<'a> {
    fn observers(&self) -> &'a RulesTxn {
        if self.look_back {
            self.before
        } else {
            self.after
        }
    }
}

impl PendingTrigger {
    /// Visits every committed occurrence id this trigger was captured with.
    pub(in crate::engine) fn visit_occurrences(&mut self, visit: &impl Fn(&mut OccurrenceId)) {
        if let TriggerOccurrenceId::Batch(id) = &mut self.event {
            visit(id);
        }
        self.deed.visit_occurrences(visit);
    }
}

impl RulesTxn {
    #[inline]
    pub(super) fn see(
        &mut self,
        published: Option<Published<'_>>,
        event: &TriggerOccurrenceId,
        bundle: &Bundle,
    ) -> Result<(), String> {
        observe(self, published, event, bundle)
    }
}

fn observe(
    txn: &mut RulesTxn,
    mut published: Option<Published<'_>>,
    event: &TriggerOccurrenceId,
    bundle: &Bundle,
) -> Result<(), String> {
    // Prepare the complete payload/history transaction off-state, lazily
    // forking only if a delayed trigger or normal trigger actually mutates
    // state. Even a direct collector failure publishes nothing.
    let mut staged: Option<RulesTxn> = None;
    let outcome = (|| -> Result<(), String> {
        // CR 603.7: the created abilities that wait observe first.
        let waiting = txn.waiting_rows(event, bundle);
        let waiting = waiting.collect::<Result<Vec<_>, _>>()?;
        for watching in [Watching::Created(&waiting), Watching::Held] {
            if matches!(watching, Watching::Created([])) {
                continue;
            }
            // CR 603.6c, 603.10a: "from anywhere" never looks back, even
            // when a permanent dies. The same move can also have look-back
            // observers, as can a card leaving a graveyard and entering play,
            // and a permanent put into exile.
            for look_back in [false, true] {
                if !(bundle.deeds.iter()).any(|deed| deed.looks_back() == look_back) {
                    continue;
                }
                let shown = Shown {
                    event,
                    bundle,
                    look_back,
                    before: published.as_ref().map_or(txn, |published| published.prior),
                    after: txn,
                };
                pass(shown, &mut staged, published.as_mut(), watching)?;
            }
        }
        Ok(staged.as_mut().unwrap_or(txn).check_history_capacity()?)
    })();
    match outcome {
        Ok(()) => {
            if let Some(out) = staged {
                txn.commit_staged_state(out);
            }
            Ok(())
        }
        Err(reason) => {
            if let Some(out) = staged {
                txn.rules_mut().typed_fault = out.state.rules.typed_fault.clone();
            }
            Err(reason)
        }
    }
}

/// The cards that can hold a triggered ability in `game`, in ascending order.
fn holder_cards(game: &RulesTxn) -> &[CardId] {
    let summary = game.static_summary();
    if summary.unresolved || summary.gives_triggers {
        game.state.rules.objects.outside_libraries()
    } else {
        intrinsic_trigger_cards(game)
    }
}

/// Cards in battlefield/graveyard/exile that carry at least one intrinsic or
/// copy-gained triggered ability, in ascending `CardId` order. Cached in
/// `LayerCache` so common trigger scans skip lands and triggerless permanents.
pub(in crate::engine) fn intrinsic_trigger_cards(observers: &RulesTxn) -> &[CardId] {
    observers
        .state
        .rules
        .intrinsic_trigger_cards_cache()
        .get_or_init(|| {
            let mut cards = Vec::new();
            for &card in observers.state.rules.objects.outside_libraries() {
                let Some(object) = observers.state.rules.objects.get(&card) else {
                    continue;
                };
                let interesting = match object.zone {
                    Zone::Graveyard { .. } => {
                        observers
                            .copiable_definition(object.id)
                            .map_or(true, |def| {
                                def.triggered
                                    .iter()
                                    .any(|a| a.functioning_zone == FunctioningZone::Graveyard)
                            })
                    }
                    Zone::Exile if object.exiled_face_down.is_none() => {
                        observers
                            .copiable_definition(object.id)
                            .map_or(true, |def| !def.triggered.is_empty())
                            || !observers.gained_abilities(object).is_empty()
                    }
                    Zone::Battlefield if object.present_on_battlefield() => {
                        observers
                            .copiable_definition(object.id)
                            .map_or(true, |def| !def.triggered.is_empty())
                            || !observers.gained_abilities(object).is_empty()
                    }
                    _ => false,
                };
                if interesting {
                    cards.push(card);
                }
            }
            cards.into()
        })
        .as_ref()
}

/// Whose abilities one collection pass visits.
#[derive(Clone, Copy)]
enum Watching<'a> {
    /// CR 603.7: abilities that resolutions created.
    Created(&'a [WaitingRow<'a>]),
    /// Those of cards and emblems.
    Held,
}

/// Who holds the abilities one step of a pass reads.
#[derive(Clone, Copy)]
enum Holder<'a> {
    Card(&'a Object),
    Emblem(&'a emblems::Emblem),
    Waiting(&'a WaitingRow<'a>),
}

/// The holder's object, its controller and the abilities it has as the
/// observers read it, printed and granted (CR 113.10, 603.10); `None` for one
/// that sees nothing.
type Observing<'a> = (
    Option<&'a Object>,
    PlayerId,
    Vec<ability_layers::HeldTrigger<'a>>,
);

fn observing<'a>(shown: Shown<'a>, holder: Holder<'a>) -> Result<Option<Observing<'a>>, String> {
    let observers = shown.observers();
    let first = shown.bundle.first();
    let names = |act, object: &Object| {
        first.is_some_and(|deed| deed.is(act) && deed.subject() == Some(object.id))
    };
    let object = match holder {
        Holder::Card(object) => object,
        // CR 109.4c: an emblem's owner controls its abilities.
        Holder::Emblem(emblem) => {
            let abilities = observers.emblem_triggered_abilities(emblem)?;
            return Ok(Some((None, emblem.owner, abilities)));
        }
        // CR 603.7d-e: its creator's controller controls it.
        Holder::Waiting(waiting) => {
            let held = ability_layers::HeldTrigger {
                ability: waiting.ability(),
                key: waiting.source_values(shown.after)?.1,
                definition: waiting.definition,
            };
            return Ok(Some((None, waiting.controller(), vec![held])));
        }
    };
    let you = match object.zone {
        // CR 113.6m, 702.29c: a card in a graveyard observes through its
        // graveyard abilities (a discarded card's among them), under its
        // owner's control (CR 108.4a, 603.3a).
        Zone::Graveyard { owner }
            if (observers.copiable_definition(object.id)?.triggered.iter())
                .any(|ability| ability.functioning_zone == FunctioningZone::Graveyard) =>
        {
            owner
        }
        // CR 702.62a, 108.4a: a face-up exiled card observes through its
        // exile abilities under its owner.
        Zone::Exile if object.exiled_face_down.is_none() => {
            (observers.card_owner(object.id.card)).ok_or("missing exiled card")?
        }
        // CR 603.11, 607.2a: a hand card observes only the event naming it,
        // under its owner.
        Zone::Hand { owner } if names(EventAct::StaticApplied, object) => owner,
        _ if object.present_on_battlefield() || names(EventAct::Casts, object) => object.controller,
        _ => return Ok(None),
    };
    let abilities = observers.object_triggered_abilities(object.id)?;
    Ok(Some((Some(object), you, abilities)))
}

/// One collection pass over the observers of `shown`.
fn pass(
    shown: Shown<'_>,
    staged: &mut Option<RulesTxn>,
    mut published: Option<&mut Published<'_>>,
    watching: Watching<'_>,
) -> Result<(), String> {
    let observers = shown.observers();
    // A spell on the stack and a card in a hand are no cached holders.
    let unlisted = [EventAct::Casts, EventAct::StaticApplied];
    let unlisted = (shown.bundle.deeds.iter()).any(|deed| unlisted.iter().any(|act| deed.is(*act)));
    if matches!(watching, Watching::Held) && !unlisted {
        let watched = Watched::by(observers)?;
        if !(shown.bundle.deeds.iter()).any(|deed| deed.act.is_some_and(|act| watched.has(act))) {
            return Ok(());
        }
    }
    let public_order = (published.as_deref()).map_or(&[][..], |published| published.public_order);
    let (waiting, held) = match watching {
        Watching::Created(rows) => (rows, false),
        Watching::Held => (&[][..], true),
    };
    let cards = if !held {
        &[]
    } else if unlisted {
        observers.state.rules.objects.outside_libraries()
    } else {
        holder_cards(observers)
    };
    // Visit the newly disclosed group as a block. Substituting its members
    // into the object table's slots would expose their former private IDs
    // through the positions of already public observers.
    let wave = (public_order.iter().filter(|_| held)).filter_map(|&id| observers.current(id).ok());
    let objects = (cards.iter())
        .filter_map(|card| observers.state.rules.objects.get(card))
        .filter(|object| {
            !matches!(object.zone, Zone::Library { .. } | Zone::Command { .. })
                && !public_order.contains(&object.id)
        })
        .chain(wave)
        .map(Holder::Card);
    // CR 114.4: each emblem observes from the command zone.
    let emblems = (observers.state.rules.emblems.iter())
        .filter(|_| held)
        .map(Holder::Emblem);
    // CR 603.2d: the statics on what triggers, read once per event.
    let mut statics = None;
    for holder in objects
        .chain(emblems)
        .chain(waiting.iter().map(Holder::Waiting))
    {
        let Some((object, you, abilities)) = observing(shown, holder)? else {
            continue;
        };
        let waiting = match holder {
            Holder::Waiting(waiting) => Some(waiting),
            _ => None,
        };
        let seat = Seat {
            object,
            waiting,
            source: match waiting {
                Some(waiting) => waiting.row.source(),
                None => object.map(|object| object.id),
            },
            you,
        };
        for held in abilities {
            notice(
                shown,
                staged,
                published.as_deref_mut(),
                &mut statics,
                &seat,
                &held,
            )?;
        }
    }
    Ok(())
}

/// Where one ability is held.
struct Seat<'a> {
    /// None for an emblem (CR 114.5) or a created ability.
    object: Option<&'a Object>,
    waiting: Option<&'a WaitingRow<'a>>,
    source: Option<ObjectId>,
    you: PlayerId,
}

impl Seat<'_> {
    fn identity(&self, reference: &Ref) -> Option<ObjectId> {
        match reference {
            Ref::Source => self.source,
            // CR 603.7c: by identity, whatever the object is by now.
            Ref::Past { .. } => Referents {
                this: self.source,
                taken: Some(self.waiting?.row.taken()),
            }
            .object(reference),
            Ref::AttachedTo => self.object?.attached_to?.object(),
            _ => None,
        }
    }

    /// The seats `pattern` compares players with; `None` when it names a
    /// player this holder has none of.
    fn players(&self, observers: &RulesTxn, pattern: &EventPattern) -> Option<PlayerView> {
        let enchanted_player = if pattern.names_enchanted_player() {
            match self.object?.attached_to? {
                AttachmentHost::Player { player } => Some(player),
                AttachmentHost::Object(_) => return None,
            }
        } else if pattern.names_host_controller() {
            // CR 603.2: a host this very event took away has none.
            let host = observers.current(self.identity(&Ref::AttachedTo)?).ok()?;
            Some(host.controller)
        } else {
            None
        };
        let kept = self.object.map(|object| observers.kept(object));
        Some(PlayerView {
            you: self.you,
            enchanted_player,
            chosen: kept.map(|kept| kept.players()).unwrap_or_default(),
        })
    }
}

fn stage<'s>(staged: &'s mut Option<RulesTxn>, after: &RulesTxn) -> &'s mut RulesTxn {
    staged.get_or_insert_with(|| {
        let mut fork = after.fork();
        fork.in_rule_step = after.in_rule_step;
        fork
    })
}

/// CR 603.2: whether `held` triggers on the event, and as often as it does.
fn notice<'a>(
    shown: Shown<'a>,
    staged: &mut Option<RulesTxn>,
    mut published: Option<&mut Published<'_>>,
    statics: &mut Option<TriggerStatics<'a>>,
    seat: &Seat<'_>,
    held: &ability_layers::HeldTrigger<'_>,
) -> Result<(), String> {
    let Shown {
        event,
        bundle,
        after,
        ..
    } = shown;
    let observers = shown.observers();
    let (ability, definition) = (held.ability, held.definition);
    let Seat {
        object,
        waiting,
        source,
        you,
    } = *seat;
    if (definition.condition.event_alternatives())
        .filter_map(EventPattern::happening)
        .all(|one| !bundle.deeds.iter().any(|deed| deed.is(one.act)))
        || definition.chapter.is_some_and(|chapter| {
            object.is_some_and(|object| chapter_skipped(observers, object, chapter))
        })
    {
        return Ok(());
    }
    let Some(whole) = definition.condition.event() else {
        return Ok(());
    };
    // CR 607.2d: what the observer keeps, for the events that read it.
    let linked = (object.filter(|object| !object.choices.is_empty())).map(|object| {
        let kept = observers.kept(object);
        whole.with_kept(&|link| kept.value(link).cloned())
    });
    let whole = linked.as_ref().unwrap_or(whole);
    for pattern in whole.alternatives() {
        let Some(one) = pattern.happening() else {
            continue;
        };
        // CR 603.7b: read from the live table, so that of simultaneous
        // events only one uses it up.
        let live = staged.as_ref().unwrap_or(after);
        if waiting.is_some_and(|waiting| live.waiting_row_used(waiting.key))
            || pattern.casts_source() != object.is_some_and(|object| object.zone == Zone::Stack)
            || one.act.looks_back() != shown.look_back
        {
            continue;
        }
        let Some(deed) = bundle.deeds.iter().find(|deed| deed.is(one.act)) else {
            continue;
        };
        let Some(players) = seat.players(observers, pattern) else {
            continue;
        };
        let identity = |reference: &Ref, _| seat.identity(reference);
        let reader = Reader {
            game: observers,
            players,
            turn: (live.state.rules.active).filter(|player| live.is_live(*player)),
            restored: false,
            identity: &identity,
        };
        let all = (published.as_deref()).map_or(std::slice::from_ref(bundle), |all| all.all);
        let matched = match one.together {
            Some(by) => {
                let leaves: Vec<_> = (whole.happenings())
                    .filter(|leaf| leaf.together == Some(by))
                    .collect();
                reader.group(&leaves, by, bundle, all)?
            }
            None => (reader.pick(one, deed)?)
                .filter(|_| !repeats_placement(&reader, one, bundle, all))
                .map(|kept| (kept, vec![bundle])),
        };
        let Some((mut matched, bundles)) = matched else {
            continue;
        };
        // "Triggers only once each turn": this incarnation's use, read
        // from the live ledger so simultaneous occurrences see it. Its
        // values are read where it was observed: a look-back observer
        // may have left with the event (CR 603.10a).
        let use_key = (definition.condition.once_each_turn())
            .then(|| {
                TriggerUse::of(object.map(|object| object.id), held.key, ability)
                    .ok_or("trigger limit outside a printed or granted ability")
            })
            .transpose()?;
        // CR 603.2h: "Do this only once each turn" triggers only if
        // the source's controller has not yet taken the action this
        // turn through this incarnation's ability. Accepting the
        // action at resolution records it.
        let action_taken = definition.condition.action_once_each_turn()
            && match (ability, object) {
                (EffectiveTriggerAbility::Intrinsic { index }, Some(object)) => {
                    live.state.rules.action_uses.contains(&ActionUse {
                        source: object.id,
                        key: (held.key).ok_or("printed trigger without its values key")?,
                        ability: index,
                        player: you,
                    })
                }
                _ => return Err("action limit outside a printed ability".into()),
            };
        let functions = match object {
            Some(object) => super::functions_in(definition, &object.zone),
            None => definition.functioning_zone == FunctioningZone::Command,
        };
        if action_taken
            || use_key.is_some_and(|key| live.state.rules.trigger_uses.contains(&key))
            || !functions
            || !waiting.map_or(observers, |_| after).is_live(you)
        {
            continue;
        }
        let statics = match statics {
            Some(statics) => statics,
            None => statics.insert(TriggerStatics::read(observers)?),
        };
        if statics.stops(object, shown, &bundles)? {
            continue;
        }
        if let Proof::Cast(cast) = &mut matched.proof
            && spell_copy::freezes_announcement(definition)
        {
            cast.announcement = Some(observers.freeze_spell_announcement(observers.top()?)?);
        }
        let source_facts = match (waiting, object) {
            (Some(waiting), _) => waiting.source_values(after)?.0.cloned(),
            (None, Some(object)) => Some(observers.object_before(object.id)?),
            (None, None) => None,
        };
        let member = (published.as_ref())
            .and_then(|_| bundle.first()?.key())
            .map(|member| {
                let source = source_facts.as_ref().map(|facts| facts.object);
                (member, source, ability)
            });
        // A single member can satisfy multiple alternatives (CR 603.2c).
        if let (Some(published), Some(member)) = (&published, &member)
            && published.seen.contains(member)
        {
            break;
        }
        // CR 603.2, 603.4: the condition read as the event occurs:
        // the occurrence's own condition, read only now, or the
        // first of an intervening "if"'s two reads.
        let mut binding = EventBinding::of(&matched, observers, after, &[])?;
        let each = one.counters().is_some_and(|(_, each)| each);
        let mut placed = None;
        if let (Some(change), Some(placer)) = (deed.shared_placement(), &one.who) {
            let published = published.as_deref().ok_or("missing counter occurrence")?;
            let amount = placed_by(published.occurrence, change, placer, players)?;
            if each {
                placed = Some(amount);
            } else {
                binding.amounts.insert(EventAmountRole::Occurrence, amount);
            }
        }
        // CR 603.2c, 608.2h: "that many" attackers are those the
        // matching declaration counts.
        if let Some(counted) = reader.counted(one, &matched) {
            if pattern.supplies_amount(EventAmountRole::Occurrence) {
                let count = Quantity::from(counted.len() as i64);
                binding.amounts.insert(EventAmountRole::Occurrence, count);
            }
            binding.attackers = counted;
        }
        let match_condition = choices::match_condition(definition)?
            .map(|condition| {
                observers.check_trigger_condition(
                    &condition,
                    &TriggerInstance {
                        ability,
                        source,
                        key: held.key,
                        controller: you,
                        source_facts: source_facts.as_ref(),
                        deed: &matched,
                        binding: &binding,
                    },
                    TriggerStage::Match,
                )
            })
            .transpose()?;
        if let Some(check) = &match_condition {
            // CR 114.5: a command-zone gate keeps its evidence on the
            // trigger, without inventing a card for the card trace.
            if let Some(facts) = &source_facts {
                stage(staged, after).record_event(Event::TriggerConditionChecked {
                    source: facts.object,
                    controller: you,
                    ability,
                    stage: InterveningStage::Match {
                        occurrence: event.clone(),
                    },
                    check: check.clone(),
                })?;
            }
            if !check.passed {
                // CR 603.7b: the event came all the same, unless
                // the condition is part of it.
                if let Some(waiting) = waiting.filter(|waiting| waiting.once)
                    && definition.condition.intervening_if().is_some()
                {
                    stage(staged, after).use_waiting_row(waiting.key)?;
                }
                continue;
            }
        }
        let txn = stage(staged, after);
        // CR 603.2c: the placement has one occurrence per
        // settled counter. A once-per-turn ability uses only one.
        let mut units = 1;
        if each && use_key.is_none() {
            let requested = placed.or_else(|| deed.much.clone());
            let requested = (requested.and_then(|count| count.to_usize())).unwrap_or(usize::MAX);
            txn.preflight_trigger_emission(requested)?;
            units = u32::try_from(requested)
                .map_err(|_| "counter trigger count outside stack capacity")?;
        }
        // CR 603.2d: each unit triggers once more per matching
        // additional-triggers static. "Triggers only once each
        // turn" caps that count at one (CR 101.2: the "can't"
        // beats the extra triggers). An emblem is no permanent, so no
        // additional-triggers static reaches it.
        let times = match (use_key, object) {
            (Some(_), _) | (None, None) => 1,
            (None, Some(object)) => 1 + statics.extra(object, ability, Some((shown, &bundles)))?,
        };
        let copies =
            (units.checked_mul(times)).ok_or("additional trigger count outside stack capacity")?;
        if times > 1 {
            txn.preflight_trigger_emission(copies as usize)?;
        }
        if let (Some(published), Some(member)) = (&mut published, member) {
            published.seen.insert(member);
        }
        // CR 603.4: only an ability that actually triggered uses its limit.
        if let Some(key) = use_key
            && !txn.rules_mut().trigger_uses.insert(key)
        {
            return Err("trigger limit already used".into());
        }
        binding.capture_handles(txn, event_object_handle_roles(definition))?;
        // CR 113.7a: what granted it, as the observers read it.
        let granted_by = (ability.granted())
            .map(|grant| ability_layers::GrantedBy::read(observers, grant))
            .transpose()?;
        let rows = (source_facts, granted_by, match_condition, matched, binding);
        for (index, row) in (0..copies).zip(std::iter::repeat_n(rows, copies as usize)) {
            let (source_facts, granted_by, match_condition, mut deed, binding) = row;
            if let Proof::Counters {
                ordinal: Some(ordinal),
                ..
            } = &mut deed.proof
            {
                *ordinal = index / times;
            }
            txn.enqueue_trigger(
                (ability, held.key),
                players,
                source_facts,
                granted_by,
                match_condition,
                (event.clone(), deed, binding, index % times),
            )?;
        }
        if let Some(waiting) = waiting.filter(|waiting| waiting.once) {
            txn.use_waiting_row(waiting.key)?;
        }
        break;
    }
    Ok(())
}

/// CR 603.2, 608.2h: "that many" on a qualified placement is the amount put
/// by the matching players. The commit authenticated this join and its whole
/// delta.
fn placed_by(
    occurrence: &OccurrenceResult,
    change: &CounterChange,
    placer: &kir::PlayerExpr,
    players: PlayerView,
) -> Result<Quantity, String> {
    let CounterHolder::Object { object: holder, .. } = change.holder else {
        return Err("counter placement on a player".into());
    };
    let damage = (occurrence.actual.damage.as_ref()).ok_or("missing shared damage placement")?;
    let mut amount = Quantity::zero();
    for (placement, application) in
        (damage.placements.iter()).zip(occurrence.counter_applications())
    {
        if application.holder == Some(holder)
            && application.counter.as_ref() == Some(&change.counter)
            && player_in(placer, Some(placement.placer), players)
        {
            amount.add(&application.amount);
        }
    }
    if amount <= Quantity::zero() {
        return Err("matching counter placement has no amount".into());
    }
    Ok(amount)
}

/// CR 702.155a: the turn a Saga with read ahead enters, only the chapter with
/// exactly its number of lore counters can trigger.
fn chapter_skipped(txn: &RulesTxn, saga: &Object, chapter: u32) -> bool {
    saga.battlefield_entry_turn == Some(txn.state.rules.turn.number)
        && saga.counter_count(&kir::CounterKind::Lore) != Quantity::from(i64::from(chapter))
        && (txn.copiable_keywords(saga.id))
            .is_ok_and(|keywords| keywords.has(KeywordAbility::ReadAhead))
}
