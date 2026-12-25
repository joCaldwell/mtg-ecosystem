//! Trigger witness observer passes, occurrence visitation, and trigger enqueuing.
//!
//! Modules:
//! - `pattern`: `pattern_holds` and milled-card matching.
//! - `times`: how often an event makes an ability trigger (CR 603.2d).
//! - `tap_damage`: tap-damage prediction for mana-production triggers.
use super::invariants::Referents;
use super::*;
use crate::engine::resolution_triggers::WaitingRow;

mod pattern;
mod tap_damage;
mod times;

use pattern::{first_milled, pattern_holds};
pub(in crate::engine) use tap_damage::{TapEffects, tap_damage_due, tap_effects};
pub(super) use times::TriggerStatics;

impl PendingTrigger {
    /// Visits every committed occurrence id this trigger was captured with.
    pub(in crate::engine) fn visit_occurrences(&mut self, visit: &impl Fn(&mut OccurrenceId)) {
        match &mut self.event {
            TriggerOccurrenceId::Batch(id) => visit(id),
            TriggerOccurrenceId::Cast(_)
            | TriggerOccurrenceId::Target(_)
            | TriggerOccurrenceId::Copy(_)
            | TriggerOccurrenceId::ManaSpent(_)
            | TriggerOccurrenceId::Activation(_)
            | TriggerOccurrenceId::Random(_)
            | TriggerOccurrenceId::State(_) => {}
        }
        self.witness.visit_occurrences(visit);
    }
}

impl TriggerEventWitness {
    /// The witness's share of [`PendingTrigger::visit_occurrences`].
    fn visit_occurrences(&mut self, visit: &impl Fn(&mut OccurrenceId)) {
        match self {
            Self::Grouped { members, .. } => {
                for member in members {
                    visit(&mut member.id.occurrence);
                    member.witness.visit_occurrences(visit);
                }
            }
            Self::CounterChanged { member, change, .. } => {
                visit(&mut member.occurrence);
                if let Some(entry) = &mut change.with_entry {
                    visit(&mut entry.occurrence);
                }
            }
            Self::ManaProduced {
                member, production, ..
            } => {
                visit(&mut member.occurrence);
                if let Some(tap) = production.activation.as_mut().and_then(|a| a.tap.as_mut()) {
                    visit(&mut tap.occurrence);
                }
            }
            Self::Tapped { payment, .. } => {
                if let Some(proof) = payment {
                    visit(&mut proof.member.occurrence);
                }
            }
            Self::CardDrawn { member, .. }
            | Self::LifeChanged { member, .. }
            | Self::Discarded { member, .. }
            | Self::Milled { member, .. }
            | Self::StaticApplied { member, .. }
            | Self::KeywordAction { member, .. }
            | Self::LandPlayed { member, .. }
            | Self::ZoneChange { member, .. } => visit(&mut member.occurrence),
            Self::Entered { .. }
            | Self::State
            | Self::DamageDealt { .. }
            | Self::DamagePrevented { .. }
            | Self::CreatureAttacked { .. }
            | Self::AttackDeclared { .. }
            | Self::AttackerUnblocked { .. }
            | Self::BecameTarget { .. }
            | Self::PlayerBecameTarget { .. }
            | Self::AttachmentChanged { .. }
            | Self::CoinFlip { .. }
            | Self::Blocked { .. }
            | Self::BecameBlocked { .. }
            | Self::BlockedCreature { .. }
            | Self::BlockedByCreature { .. }
            | Self::PermanentDamaged { .. }
            | Self::Sacrificed { .. }
            | Self::SpellCast { .. }
            | Self::SpellCopied { .. }
            | Self::AbilityActivated { .. }
            | Self::TokenEntered { .. }
            | Self::BecameStatus { .. }
            | Self::MarkGained { .. }
            | Self::PermanentLeftGame { .. }
            | Self::ResolutionPaid { .. }
            | Self::ResolutionPerformed { .. }
            | Self::DayNightChanged { .. }
            | Self::StepBegan { .. } => {}
        }
    }
}

impl RulesTxn {
    #[inline]
    pub(super) fn collect_trigger_witness(
        &mut self,
        before: Option<ActualTriggerContext<'_>>,
        event: TriggerOccurrenceId,
        witness: TriggerEventWitness,
    ) -> Result<(), String> {
        collect_trigger_witness(self, before, event, witness)
    }
}

fn collect_trigger_witness(
    txn: &mut RulesTxn,
    mut before: Option<ActualTriggerContext<'_>>,
    event: TriggerOccurrenceId,
    witness: TriggerEventWitness,
) -> Result<(), String> {
    // Prepare the complete payload/history transaction off-state, lazily
    // forking only if a delayed trigger or normal trigger actually mutates
    // state. Even a direct collector failure publishes nothing.
    let mut staged: Option<RulesTxn> = None;
    let outcome = (|| -> Result<(), String> {
        // CR 603.6c, 603.10a: "from anywhere" never looks back, even
        // when a permanent dies. The same move can also have look-back
        // observers, as can a card leaving a graveyard and entering play,
        // and a permanent put into exile.
        let passes: &[Option<bool>] = if witness.leaves_graveyard()
            || witness.dies()
            || (witness.leaves() && witness.reaches_exile() && collect::watches_exile(txn)?)
        {
            &[Some(false), Some(true)]
        } else {
            &[None]
        };
        // CR 603.7: the created abilities that wait observe first.
        let waiting = txn.waiting_rows(&event, &witness);
        let waiting = waiting.collect::<Result<Vec<_>, _>>()?;
        for watching in [Watching::Created(&waiting), Watching::Held] {
            if matches!(watching, Watching::Created([])) {
                continue;
            }
            for &split in passes {
                let before = before.as_mut();
                collect_pass(
                    txn,
                    &mut staged,
                    before,
                    (&event, &witness),
                    split,
                    watching,
                )?;
            }
        }
        if let Some(out) = staged.as_mut() {
            out.check_history_capacity()?;
        } else {
            txn.check_history_capacity()?;
        }
        Ok(())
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

/// Cards in battlefield/graveyard/exile that carry at least one intrinsic or
/// copy-gained triggered ability, in ascending `CardId` order. Cached in
/// `LayerCache` so common trigger scans skip lands and triggerless permanents.
fn intrinsic_trigger_cards(observers: &RulesTxn) -> &[CardId] {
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

/// One collection pass: with `split`, only the patterns that do (`true`) or
/// don't look back.
fn collect_pass(
    after: &RulesTxn,
    staged: &mut Option<RulesTxn>,
    mut before: Option<&mut ActualTriggerContext<'_>>,
    (event, witness): (&TriggerOccurrenceId, &TriggerEventWitness),
    split: Option<bool>,
    watching: Watching<'_>,
) -> Result<(), String> {
    let dies = witness.dies();
    let enters = witness.enters();

    let subject = witness.subject();
    // CR 603.2d: the statics on what triggers, read once per event.
    let mut statics = None;
    let look_back = split.unwrap_or_else(|| witness.looks_back());
    // CR 400.7e, 603.6c: even a post-event observer of a death
    // binds the departed permanent from before and the successor from after.
    let event_objects = if look_back || dies {
        before
            .as_deref()
            .ok_or("leave trigger requires actual pre-event lookback")?
            .prior
    } else {
        after
    };
    let observers = if look_back { event_objects } else { after };
    // CR 700.4, 603.10a: a dying object is read on the battlefield
    // immediately before the event.
    let dying = if dies || witness.leaves() {
        let subject = subject.ok_or("missing object trigger subject")?;
        event_objects
            .current(subject)
            .ok()
            .filter(|o| o.present_on_battlefield())
    } else {
        None
    };
    // Filled once per actual entry, only for observers that need it.
    let mut reads = EventReads::default();
    let cast_source = match &witness {
        TriggerEventWitness::SpellCast { cast } => Some(cast.spell.object),
        _ => None,
    };
    let public_order = before
        .as_deref()
        .map_or(&[][..], |context| context.public_order);
    let wave = public_order
        .iter()
        .filter_map(|&id| observers.current(id).ok());
    let seen = EventSeen {
        observers,
        after,
        witness,
        look_back,
        enters,
        subject,
        dying,
    };
    // Visit the newly disclosed group as a block. Substituting its members
    // into the object table's slots would expose their former private IDs
    // through the positions of already public observers.
    let status_change = matches!(&witness, TriggerEventWitness::BecameStatus { .. });
    let source_status = matches!(&witness, TriggerEventWitness::BecameStatus { status, .. }
        if !status.watched_by_others());
    enum Holder<'a> {
        Card(&'a Object),
        Emblem(&'a emblems::Emblem),
        Waiting(&'a WaitingRow<'a>),
    }
    let (waiting, held) = match watching {
        Watching::Created(rows) => (rows, false),
        Watching::Held => (&[][..], true),
    };
    let summary = observers.static_summary();
    let may_have_granted_triggers =
        summary.unresolved || summary.grant_ability || !observers.state.rules.effects.is_empty();
    let use_intrinsic_cache = !may_have_granted_triggers
        && !status_change
        && !matches!(&witness, TriggerEventWitness::MarkGained { .. })
        && cast_source.is_none()
        && !matches!(&witness, TriggerEventWitness::StaticApplied { .. });
    let candidate_cards: &[CardId] = if !held {
        &[]
    } else if use_intrinsic_cache {
        intrinsic_trigger_cards(observers)
    } else {
        observers.state.rules.objects.outside_libraries()
    };
    let objects = candidate_cards
        .iter()
        .filter_map(|card| observers.state.rules.objects.get(card))
        .filter(|object| {
            !matches!(object.zone, Zone::Library { .. } | Zone::Command { .. })
                && (!source_status || Some(object.id) == subject)
                && !public_order.contains(&object.id)
        })
        .chain(wave.filter(|o| held && (!source_status || Some(o.id) == subject)))
        .map(Holder::Card);
    // CR 114.4: each emblem observes from the command zone.
    let emblems = observers
        .state
        .rules
        .emblems
        .iter()
        .filter(|_| held && !status_change)
        .map(Holder::Emblem);
    // CR 707.9a: a copy can trigger even when its base face cannot.
    let no_triggers = |object: &Object| -> Result<bool, String> {
        Ok(!may_have_granted_triggers
            && observers
                .copiable_definition(object.id)?
                .triggered
                .is_empty()
            && observers.gained_abilities(object).is_empty())
    };
    let waiting = waiting.iter().map(Holder::Waiting);
    for holder in objects.chain(emblems).chain(waiting) {
        let (object, you, abilities) = match holder {
            // CR 113.6m, 702.29c: a card in a graveyard observes through its
            // graveyard abilities (a discarded card's among them), under its
            // owner's control (CR 108.4a, 603.3a).
            Holder::Card(object) => {
                let you = match object.zone {
                    Zone::Graveyard { owner }
                        if observers
                            .copiable_definition(object.id)?
                            .triggered
                            .iter()
                            .any(|ability| {
                                ability.functioning_zone == FunctioningZone::Graveyard
                            }) =>
                    {
                        owner
                    }
                    // CR 702.62a, 108.4a: a face-up exiled card observes
                    // through its exile abilities under its owner.
                    Zone::Exile if object.exiled_face_down.is_none() => {
                        if no_triggers(object)? {
                            continue;
                        }
                        observers
                            .card_owner(object.id.card)
                            .ok_or("missing exiled card")?
                    }
                    // CR 603.11, 607.2a: a hand card observes only the
                    // event naming it, under its owner.
                    Zone::Hand { owner }
                        if matches!(&witness, TriggerEventWitness::StaticApplied { object: applied, .. }
                            if *applied == object.id) =>
                    {
                        owner
                    }
                    _ if object.present_on_battlefield() || Some(object.id) == cast_source => {
                        if object.zone != Zone::Stack && no_triggers(object)? {
                            continue;
                        }
                        object.controller
                    }
                    _ => continue,
                };
                // CR 113.10, 603.10: the abilities the object has when the
                // observers read it, printed and granted.
                (
                    Some(object),
                    you,
                    observers.object_triggered_abilities(object.id)?,
                )
            }
            // CR 109.4c: an emblem's owner controls its abilities.
            Holder::Emblem(emblem) => (
                None,
                emblem.owner,
                observers.emblem_triggered_abilities(emblem)?,
            ),
            // CR 603.7d-e: its creator's controller controls it.
            Holder::Waiting(waiting) => (
                None,
                waiting.controller(),
                vec![ability_layers::HeldTrigger {
                    ability: waiting.ability(),
                    key: waiting.source_values(after)?.1,
                    definition: waiting.definition,
                }],
            ),
        };
        let waiting = match holder {
            Holder::Waiting(waiting) => Some(waiting),
            _ => None,
        };
        let source = match waiting {
            Some(waiting) => waiting.row.source(),
            None => object.map(|object| object.id),
        };
        // CR 603.7b: read from the live table, so that of simultaneous
        // events only one uses it up.
        let used = |staged: &Option<RulesTxn>| {
            waiting.is_some_and(|waiting| {
                let live = staged.as_ref().unwrap_or(after);
                live.waiting_row_used(waiting.key)
            })
        };
        let attached_player = match object.and_then(|object| object.attached_to) {
            Some(AttachmentHost::Player { player }) => Some(player),
            _ => None,
        };
        let identity = |r: &Ref| match r {
            Ref::Source => source,
            // CR 603.7c: by identity, whatever the object is by now.
            Ref::Past { .. } => waiting.and_then(|waiting| {
                let referents = Referents {
                    this: source,
                    taken: Some(waiting.row.taken()),
                };
                referents.object(r)
            }),
            Ref::AttachedTo => object
                .and_then(|object| object.attached_to)
                .and_then(AttachmentHost::object),
            _ => None,
        };
        // CR 607.2d: what the observer keeps, for the events that read it.
        let kept = (object.filter(|object| !object.choices.is_empty())).map(|o| observers.kept(o));
        for held in abilities {
            let (ability, definition) = (held.ability, held.definition);
            if let Some(chapter) = definition.chapter
                && object.is_some_and(|object| chapter_skipped(observers, object, chapter))
            {
                continue;
            }
            let printed = || held.key.ok_or("printed trigger without its values key");
            for pattern in definition.condition.event_alternatives() {
                if used(staged)
                    || pattern.casts_source()
                        != object.is_some_and(|object| object.zone == Zone::Stack)
                    || split.is_some_and(|back| pattern.looks_back() != back)
                {
                    continue;
                }
                let linked = kept.map(|kept| pattern.with_kept(&|link| kept.value(link).cloned()));
                let players = PlayerView {
                    you,
                    enchanted_player: if pattern.names_enchanted_player() {
                        let Some(player) = attached_player else {
                            continue;
                        };
                        Some(player)
                    } else if pattern.names_host_controller() {
                        let Some(host) = identity(&Ref::AttachedTo) else {
                            continue;
                        };
                        // CR 603.2: a host this very event took away has none.
                        let Ok(host) = observers.current(host) else {
                            continue;
                        };
                        Some(host.controller)
                    } else {
                        None
                    },
                    chosen: kept.map(|kept| kept.players()).unwrap_or_default(),
                };
                let (matches, matched_member) = pattern_holds(
                    &seen,
                    &mut reads,
                    before.as_deref(),
                    linked.as_ref().unwrap_or(pattern),
                    &Observer {
                        object,
                        players,
                        entered_role: event_object_handle_roles(definition, witness)
                            .contains(&EventObjectRole::Entered),
                    },
                    &identity,
                )?;
                // "Triggers only once each turn": this incarnation's use, read
                // from the live ledger so simultaneous occurrences see it. Its
                // values are read where it was observed: a look-back observer
                // may have left with the event (CR 603.10a).
                let use_key = definition
                    .condition
                    .once_each_turn()
                    .then(|| {
                        TriggerUse::of(object.map(|object| object.id), held.key, ability)
                            .ok_or("trigger limit outside a printed or granted ability")
                    })
                    .transpose()?;
                // CR 603.2h: "Do this only once each turn" triggers only if
                // the source's controller has not yet taken the action this
                // turn through this incarnation's ability. Accepting the
                // action at resolution records it.
                let live_txn = staged.as_ref().unwrap_or(after);
                let action_taken = definition.condition.action_once_each_turn()
                    && match (ability, object) {
                        (EffectiveTriggerAbility::Intrinsic { index }, Some(object)) => {
                            live_txn.state.rules.action_uses.contains(&ActionUse {
                                source: object.id,
                                key: printed()?,
                                ability: index,
                                player: you,
                            })
                        }
                        _ => return Err("action limit outside a printed ability".into()),
                    };
                if matches
                    && !action_taken
                    && use_key.is_none_or(|key| !live_txn.state.rules.trigger_uses.contains(&key))
                    // CR 102.1, 500.1: "during your turn" or an opponent's.
                    && super::in_turn_window(live_txn, definition.condition.turn(), you)
                    && match object {
                        Some(object) => super::functions_in(definition, &object.zone),
                        None => definition.functioning_zone == FunctioningZone::Command,
                    }
                    && waiting.map_or(observers, |_| after).is_live(you)
                {
                    let mut matched_witness = matched_member.unwrap_or_else(|| witness.clone());
                    let statics = match &mut statics {
                        Some(statics) => statics,
                        None => statics.insert(TriggerStatics::read(observers)?),
                    };
                    if statics.stops(object, &seen, &matched_witness)? {
                        continue;
                    }
                    if pattern.matches_each_counter_placed()
                        && let TriggerEventWitness::CounterChanged { ordinal, .. } =
                            &mut matched_witness
                    {
                        *ordinal = Some(0);
                    }
                    if let TriggerEventWitness::CardDrawn {
                        controller_at_match,
                        ..
                    }
                    | TriggerEventWitness::AttackerUnblocked {
                        controller_at_match,
                        ..
                    }
                    | TriggerEventWitness::LifeChanged {
                        controller_at_match,
                        ..
                    }
                    | TriggerEventWitness::DamagePrevented {
                        controller_at_match,
                        ..
                    }
                    | TriggerEventWitness::Discarded {
                        controller_at_match,
                        ..
                    }
                    | TriggerEventWitness::Milled {
                        controller_at_match,
                        ..
                    }
                    | TriggerEventWitness::CoinFlip {
                        controller_at_match,
                        ..
                    }
                    | TriggerEventWitness::StaticApplied {
                        controller_at_match,
                        ..
                    }
                    | TriggerEventWitness::KeywordAction {
                        controller_at_match,
                        ..
                    }
                    | TriggerEventWitness::LandPlayed {
                        controller_at_match,
                        ..
                    }
                    | TriggerEventWitness::Sacrificed {
                        controller_at_match,
                        ..
                    }
                    | TriggerEventWitness::Blocked {
                        controller_at_match,
                        ..
                    }
                    | TriggerEventWitness::BlockedCreature {
                        controller_at_match,
                        ..
                    }
                    | TriggerEventWitness::BlockedByCreature {
                        controller_at_match,
                        ..
                    }
                    | TriggerEventWitness::BecameBlocked {
                        controller_at_match,
                        ..
                    }
                    | TriggerEventWitness::PermanentDamaged {
                        controller_at_match,
                        ..
                    } = &mut matched_witness
                    {
                        *controller_at_match = you;
                    }
                    if let TriggerEventWitness::SpellCast { cast } = &mut matched_witness
                        && spell_copy::freezes_announcement(definition)
                    {
                        cast.announcement =
                            Some(observers.freeze_spell_announcement(observers.top()?)?);
                    }
                    if let TriggerEventWitness::SpellCast { cast } = &mut matched_witness
                        && matches!(pattern, EventPattern::Cast { spell, .. } if spell.reads_targets())
                    {
                        let facts = observers
                            .present_targets(cast)
                            .map(|o| observers.object_before(o.id))
                            .collect::<Result<_, _>>()?;
                        cast.target_facts = facts;
                    }
                    // CR 509.3e: so are the creatures on the other side.
                    if let TriggerEventWitness::Blocked {
                        attackers: others, ..
                    }
                    | TriggerEventWitness::BecameBlocked {
                        blockers: others, ..
                    } = &mut matched_witness
                        && !matches!(
                            pattern,
                            EventPattern::Blocks {
                                attackers: Some(_),
                                ..
                            } | EventPattern::BecomesBlocked {
                                blockers: Some(_),
                                ..
                            }
                        )
                    {
                        others.clear();
                    }
                    // The discarded card is evidence only when the pattern
                    // read its characteristics.
                    if let TriggerEventWitness::Discarded { movement, card, .. } =
                        &mut matched_witness
                        && pattern.object().is_some_and(Pred::reads_characteristics)
                    {
                        *card = Some(Box::new(observers.object_before(movement.successor)?));
                    }
                    if let TriggerEventWitness::Milled {
                        movements, card, ..
                    } = &mut matched_witness
                        && let EventPattern::Mills { card: pred, .. } = pattern
                        && pred.reads_characteristics()
                    {
                        let milled = first_milled(observers, pred, movements, players, &identity)
                            .ok_or("missing matched milled card")?;
                        *card = Some(Box::new(observers.object_before(milled)?));
                    }
                    if let TriggerEventWitness::LandPlayed { movement, land, .. } =
                        &mut matched_witness
                        && pattern.object().is_some_and(Pred::reads_characteristics)
                    {
                        *land = Some(Box::new(observers.object_before(movement.successor)?));
                    }
                    if let TriggerEventWitness::DamageDealt {
                        match_recipient, ..
                    } = &mut matched_witness
                        && matches!(
                            pattern,
                            EventPattern::DealsDamage {
                                permanent_recipient: Some(_),
                                ..
                            }
                        )
                    {
                        *match_recipient = reads.damage_match_recipient.clone();
                    }
                    let source_facts = match (waiting, object) {
                        (Some(waiting), _) => waiting.source_values(after)?.0.cloned(),
                        (None, Some(object)) => Some(observers.object_before(object.id)?),
                        (None, None) => None,
                    };
                    let member_key = before.as_deref().and_then(|context| {
                        context.member.as_ref().map(|member| {
                            (
                                member.clone(),
                                source_facts.as_ref().map(|facts| facts.object),
                                ability,
                            )
                        })
                    });
                    if let (Some(context), Some(key)) = (&before, &member_key)
                        && context.seen.contains(key)
                    {
                        break;
                    }
                    // CR 603.2, 603.4: the condition read as the event occurs:
                    // the occurrence's own condition, read only now, or the
                    // first of an intervening "if"'s two reads.
                    let mut binding = EventBinding::from_witness(
                        &matched_witness,
                        definition.condition.event(),
                        event_objects,
                        after,
                        &[],
                    )?;
                    let mut placed = None;
                    if let EventPattern::CountersChanged {
                        by: Some(placer), ..
                    } = pattern
                        && let TriggerEventWitness::CounterChanged { change, .. } = &matched_witness
                        && change.placed_by.len() > 1
                        && let CounterHolder::Object { object: holder, .. } = change.holder
                    {
                        let occurrence = before
                            .as_deref()
                            .ok_or("missing counter occurrence")?
                            .occurrence;
                        let damage = occurrence
                            .actual
                            .damage
                            .as_ref()
                            .ok_or("missing shared damage placement")?;
                        // CR 603.2, 608.2h: "that many" on a qualified
                        // placement is the amount put by the matching players.
                        // The commit authenticated this join and its whole delta.
                        let mut amount = Quantity::zero();
                        for (placement, application) in damage
                            .placements
                            .iter()
                            .zip(occurrence.counter_applications())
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
                        if pattern.matches_each_counter_placed() {
                            placed = Some(amount);
                        } else {
                            binding.amounts.insert(EventAmountRole::Occurrence, amount);
                        }
                    }
                    // CR 603.2c, 608.2h: "that many" attackers are those the
                    // matching declaration counts.
                    if let Some(counted) =
                        counted_attackers(pattern, &matched_witness, players, |attacker, pred| {
                            holds(
                                pred,
                                Some(&observers.frozen_event_fact(attacker)),
                                players,
                                attacker.object,
                                &identity,
                            )
                        })
                    {
                        if pattern.supplies_amount(EventAmountRole::Occurrence) {
                            let count = Quantity::from(counted.len() as i64);
                            binding.amounts.insert(EventAmountRole::Occurrence, count);
                        }
                        binding.attackers = counted;
                    }
                    let condition = choices::match_condition(definition)?;
                    let match_condition = condition
                        .as_ref()
                        .map(|condition| {
                            observers.check_trigger_condition(
                                condition,
                                &TriggerInstance {
                                    ability,
                                    source,
                                    key: held.key,
                                    controller: you,
                                    source_facts: source_facts.as_ref(),
                                    witness: &matched_witness,
                                    binding: &binding,
                                },
                                TriggerStage::Match,
                            )
                        })
                        .transpose()?;
                    let death_controller = if binds_death_controller(definition) {
                        Some(
                            observers
                                .current(subject.ok_or("missing object trigger subject")?)?
                                .controller,
                        )
                    } else {
                        None
                    };
                    if let Some(check) = &match_condition {
                        // CR 114.5: a command-zone gate keeps its evidence on the
                        // trigger, without inventing a card for the card trace.
                        if let Some(facts) = &source_facts {
                            let txn = staged.get_or_insert_with(|| {
                                let mut s = after.fork();
                                s.in_rule_step = after.in_rule_step;
                                s
                            });
                            txn.record_event(Event::TriggerConditionChecked {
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
                                let txn = staged.get_or_insert_with(|| {
                                    let mut s = after.fork();
                                    s.in_rule_step = after.in_rule_step;
                                    s
                                });
                                txn.use_waiting_row(waiting.key)?;
                            }
                            continue;
                        }
                    }
                    let txn = staged.get_or_insert_with(|| {
                        let mut s = after.fork();
                        s.in_rule_step = after.in_rule_step;
                        s
                    });
                    // CR 603.2c: the placement has one occurrence per
                    // settled counter. A once-per-turn ability uses only one.
                    let mut units = 1;
                    if let TriggerEventWitness::CounterChanged {
                        ordinal: Some(_),
                        change,
                        ..
                    } = &matched_witness
                        && use_key.is_none()
                    {
                        let requested = (placed.unwrap_or_else(|| change.delta()))
                            .to_usize()
                            .unwrap_or(usize::MAX);
                        txn.preflight_trigger_emission(requested)?;
                        units = u32::try_from(requested)
                            .map_err(|_| "counter trigger count outside stack capacity")?;
                    }
                    // CR 603.2d: each unit triggers once more per matching
                    // additional-triggers static. "Triggers only once each
                    // turn" caps that count at one (CR 101.2: the "can't"
                    // beats the extra triggers).
                    // CR 603.2d: an emblem is no permanent, so no
                    // additional-triggers static reaches it.
                    let times = match (use_key, object) {
                        (Some(_), _) | (None, None) => 1,
                        (None, Some(object)) => {
                            1 + statics.extra(object, ability, Some((&seen, &matched_witness)))?
                        }
                    };
                    let copies = units
                        .checked_mul(times)
                        .ok_or("additional trigger count outside stack capacity")?;
                    if times > 1 {
                        txn.preflight_trigger_emission(copies as usize)?;
                    }
                    if let (Some(context), Some(key)) = (&mut before, member_key) {
                        context.seen.insert(key);
                    }
                    // CR 603.4: only an ability that actually triggered uses its limit.
                    if let Some(key) = use_key
                        && !txn.rules_mut().trigger_uses.insert(key)
                    {
                        return Err("trigger limit already used".into());
                    }
                    binding.capture_handles(txn, event_object_handle_roles(definition, witness))?;
                    // CR 113.7a: what granted it, as the observers read it.
                    let granted_by = ability
                        .granted()
                        .map(|grant| ability_layers::GrantedBy::read(observers, grant))
                        .transpose()?;
                    let rows = std::iter::repeat_n(
                        (
                            source_facts,
                            granted_by,
                            match_condition,
                            matched_witness,
                            binding,
                        ),
                        copies as usize,
                    );
                    for (
                        index,
                        (source_facts, granted_by, match_condition, mut witness, binding),
                    ) in (0..copies).zip(rows)
                    {
                        if let TriggerEventWitness::CounterChanged {
                            ordinal: Some(ordinal),
                            ..
                        } = &mut witness
                        {
                            *ordinal = index / times;
                        }
                        txn.enqueue_trigger(
                            (ability, held.key),
                            players,
                            source_facts,
                            granted_by,
                            death_controller,
                            match_condition,
                            (event.clone(), witness, binding, index % times),
                        )?;
                    }

                    if let Some(waiting) = waiting.filter(|waiting| waiting.once) {
                        txn.use_waiting_row(waiting.key)?;
                    }

                    // A single witness can satisfy multiple alternatives (CR 603.2c).
                    break;
                }
            }
        }
    }
    Ok(())
}

/// What one event shows every observer: the facts its patterns read.
#[derive(Clone, Copy)]
pub(super) struct EventSeen<'a> {
    observers: &'a RulesTxn,
    /// The game just after the event.
    after: &'a RulesTxn,
    witness: &'a TriggerEventWitness,
    /// CR 603.10a: the observers are the game before the event.
    look_back: bool,
    enters: bool,
    subject: Option<ObjectId>,
    dying: Option<&'a Object>,
}

/// Facts read at most once per event, for the observers that need them.
#[derive(Default)]
struct EventReads {
    entry_facts: Option<ObjectBefore>,
    damage_match_recipient: Option<Box<ObjectBefore>>,
}

/// The permanent or card a pattern is tested for, and its controller.
struct Observer<'a> {
    /// `None` for an emblem (CR 114.5).
    object: Option<&'a Object>,
    players: PlayerView,
    /// The pattern's ability binds the entering object (CR 603.6a).
    entered_role: bool,
}

/// CR 702.155a: the turn a Saga with read ahead enters, only the chapter with
/// exactly its number of lore counters can trigger.
fn chapter_skipped(txn: &RulesTxn, saga: &Object, chapter: u32) -> bool {
    saga.battlefield_entry_turn == Some(txn.state.rules.turn.number)
        && saga.counter_count(&kir::CounterKind::Lore) != Quantity::from(i64::from(chapter))
        && (txn.copiable_keywords(saga.id))
            .is_ok_and(|keywords| keywords.has(KeywordAbility::ReadAhead))
}
