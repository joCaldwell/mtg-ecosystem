//! Restore and consistency invariants for the semantic history ledger.
use super::{
    CompletedSpell, CompletionCosts, ExilingInstruction, HistoryAppearance, HistoryCastFacts,
    HistoryFact, HistoryId, HistoryRecord, completion_owner, paid_options,
};
use crate::engine::actuals::CounterPlacementRoute;
use crate::engine::{
    ActionBinding, CardFace, CardKind, CompletedAction, CopiableView, CounterChange, CounterHolder,
    DamageRecipient, Definition, EventId, Frame, ObjectBefore, ObjectId, Phase, PlayerId, Quantity,
    RulesTxn, StackId, StackInstance, TurnStep, Zone, day_night, optional_costs,
    resolution_triggers, spell_copy, tokens,
};
use mtg_contracts::kir::{HistoryCombatRole, KeywordAction, Ref};
use std::collections::{BTreeMap, BTreeSet};

pub(super) fn validate_history_appearance(
    txn: &RulesTxn,
    fact: &HistoryAppearance,
    turn: u64,
) -> Result<(), String> {
    let sampled = txn
        .sampled_history_origin
        .is_some_and(|origin| turn <= origin);
    if fact.token && !sampled {
        return Err("snapshot history appearance states a live token".into());
    }
    let Some(object) = fact.object else {
        return if sampled && fact.face_down.is_none() && fact.transforms == 0 {
            Ok(())
        } else {
            Err("snapshot history appearance has no object identity".into())
        };
    };
    txn.validate_characteristic_identity(
        CopiableView::Fact {
            source: object,
            transforms: fact.transforms,
            face_down: fact.face_down,
            copy: fact.copy.as_ref(),
            // CR 709.5: any lock state a battlefield Room could have had.
            lock: None,
        },
        fact.zone,
        &fact.characteristics,
    )
}

/// CR 400.7d: the receipt stays with this incarnation past history rotation.
/// While its entry is retained it must be the exact same selection.
pub(in crate::engine) fn validate_receipt(
    txn: &RulesTxn,
    id: ObjectId,
    zone: Zone,
    costs: Option<&CompletionCosts>,
) -> Result<(), String> {
    let invalid = "snapshot history completing spell movement invariant";
    if let Some(costs) = costs {
        let (owner, face) = completion_owner(txn, id, false)?;
        if zone != Zone::Battlefield
            || costs.selected.is_empty()
            || owner.oracle_id != costs.oracle_id
            || face != costs.face && !(costs.face.is_front() && day_night::may_enter_turned(owner))
        {
            return Err(invalid.into());
        }
        validate_selections(txn, costs)?;
    }
    // Current objects are checked against their entries in the single
    // history pass below. Only departed source facts need a lookup.
    if let Ok(live) = txn.current(id) {
        if live.completion_costs.as_deref() != costs {
            return Err(invalid.into());
        }
    } else if zone == Zone::Battlefield {
        for row in txn.state.rules.history.records.iter().rev() {
            if let HistoryFact::Moved {
                to: Some(Zone::Battlefield),
                appearance,
                completing_spell,
                ..
            } = &row.fact
                && appearance.object == Some(id)
                && completing_spell
                    .as_ref()
                    .map(|s| &s.costs)
                    .filter(|c| !c.selected.is_empty())
                    != costs
            {
                return Err(invalid.into());
            }
        }
    }
    Ok(())
}

fn validate_selections(txn: &RulesTxn, costs: &CompletionCosts) -> Result<(), String> {
    let invalid = || "snapshot history completing spell movement invariant".to_owned();
    let face_down = crate::query::face_down_definition();
    let root = if costs.oracle_id == face_down.oracle_id {
        face_down
    } else {
        txn.prepared
            .catalog
            .definition_by_oracle_id(&costs.oracle_id)
            .ok_or_else(invalid)?
    };
    let face = root.face(costs.face).ok_or_else(invalid)?;
    // CR 702.138b: a cast also records the option that opened its zone, once.
    let (opened, declared): (Vec<_>, Vec<_>) = (costs.selected.iter().cloned())
        .partition(|row| (row.option.resolve(face)).is_some_and(|option| !option.opens.is_empty()));
    let nameable = optional_costs::nameable_options(face, &declared);
    optional_costs::validate_cost_selections(&nameable, &declared).map_err(|_| invalid())?;
    optional_costs::validate_gifts(txn, face, &declared)?;
    if opened.len() > 1 || opened.iter().any(|row| row.times != 1) {
        return Err(invalid());
    }
    Ok(())
}

fn validate_completion(
    txn: &RulesTxn,
    spell: &CompletedSpell,
    appearance: &HistoryAppearance,
    cast: Option<(u64, &HistoryCastFacts)>,
    turn: u64,
) -> Result<(), String> {
    let invalid = || "snapshot history completing spell movement invariant".to_owned();
    let costs = &spell.costs;
    validate_selections(txn, costs)?;
    let mut convoked = BTreeSet::new();
    if !spell.convoked_by.iter().all(|&object| {
        convoked.insert(object) && resolution_triggers::valid_capture_incarnation(txn, object)
    }) {
        return Err(invalid());
    }
    let matches_owner = |definition: &Definition, face: CardFace| {
        definition.oracle_id == costs.oracle_id && face == costs.face
    };

    if let Some((cast_turn, cast)) = cast {
        let (previous, entrant) = cast
            .spell
            .object
            .zip(appearance.object)
            .ok_or_else(invalid)?;
        let (owner, face) = completion_owner(txn, previous, cast.spell.face_down.is_some())?;
        let mana_value = cast.spell.characteristics.stack_mana_value(Some(&spell.x));
        if cast_turn != turn
            || previous.card != entrant.card
            || previous.incarnation.checked_add(1) != Some(entrant.incarnation)
            || !matches_owner(owner, face)
            || cast.paid_costs != costs.selected
            || cast.mana_value != mana_value
        {
            return Err(invalid());
        }
    } else if let Some(entrant) = appearance.object
        && let Some(token) = txn.state.rules.tokens.get(&entrant.card)
    {
        // CR 707.10: a copy keeps the decision but has no cast record.
        // Check its entry and declaration structurally. Verified journal
        // replay proves which valid selection was actually copied.
        let tokens::TokenTemplate::SpellCopy {
            original,
            original_face_down,
            stack_id,
            ..
        } = token.spec
        else {
            return Err(invalid());
        };
        let (owner, face) = completion_owner(txn, original, original_face_down)?;
        if stack_id != spell.stack_id || entrant.incarnation != 1 || !matches_owner(owner, face) {
            return Err(invalid());
        }
    } else if txn
        .sampled_history_origin
        .is_none_or(|origin| turn > origin)
    {
        // A native entrant came from a retained cast or a spell copy.
        // Search's public rows have their own IDs for casts and completions.
        return Err(invalid());
    }
    Ok(())
}

fn validate_cast_record<'a>(
    txn: &RulesTxn,
    record: &'a HistoryRecord,
    id: StackId,
    cast: &'a HistoryCastFacts,
    valid_player: impl Fn(PlayerId) -> bool,
    casts: &mut BTreeMap<StackId, (u64, &'a HistoryCastFacts)>,
    seen: &mut BTreeSet<(&'a HistoryId, u8)>,
) -> Result<bool, String> {
    let rules = &txn.state.rules;
    txn.validate_history_appearance(&cast.spell, record.turn)?;
    if let Some(units) = cast.spend_triggers.last()
        && Quantity::from_u64(u64::from(units.end)) > cast.spent.total()
    {
        return Err("snapshot mana trigger units exceed committed payment".into());
    }
    casts.insert(id, (record.turn, cast));
    Ok(id.0 < rules.next_stack_id
        && cast.spell.zone == Zone::Stack
        && cast.spell.controller == record.player
        && txn.seating().has(record.player)
        && valid_player(cast.active)
        && (cast.announcement_sha256.is_none() || txn.has_frozen_cast(id))
        && !cast.mana_value.is_negative()
        && cast.spent == cast.spent.remembered()
        && {
            let mut start = 0;
            cast.spend_triggers.iter().all(|units| {
                let valid = units.end > start
                    && txn
                        .face_definition(units.key)
                        .ok()
                        .and_then(|face| face.triggered.get(units.ability as usize))
                        .is_some_and(|trigger| {
                            matches!(
                                trigger.condition.event(),
                                Some(mtg_contracts::kir::EventPattern::ManaSpent { .. })
                            )
                        });
                start = units.end;
                valid
            })
        }
        && seen.insert((&record.id, 0)))
}

fn validate_declared_record<'a>(
    txn: &RulesTxn,
    record: &'a HistoryRecord,
    id: &EventId,
    role: HistoryCombatRole,
    participant: &HistoryAppearance,
    defender: Option<PlayerId>,
    counterparts: &[HistoryAppearance],
    valid_player: impl Fn(PlayerId) -> bool,
    seen: &mut BTreeSet<(&'a HistoryId, u8)>,
) -> Result<bool, String> {
    let rules = &txn.state.rules;
    let invalid = || "snapshot history occurrence invariant".to_owned();
    txn.validate_history_appearance(participant, record.turn)?;
    for counterpart in counterparts {
        txn.validate_history_appearance(counterpart, record.turn)?;
        // CR 508.1a, 509.1a: each declared attacker and blocker is a creature.
        if counterpart.zone != Zone::Battlefield
            || !valid_player(counterpart.controller)
            || !counterpart.characteristics.has_type(CardKind::Creature)
            || counterpart.object.is_some_and(|other| {
                participant
                    .object
                    .is_some_and(|object| object.card == other.card)
            })
        {
            return Err(invalid());
        }
    }
    Ok(record
        .combat
        .is_some_and(|batch| batch <= id.occurrence.batch)
        && id.occurrence.batch < rules.next_batch_id
        && participant.zone == Zone::Battlefield
        && participant.controller == record.player
        && role != HistoryCombatRole::Either
        && (role == HistoryCombatRole::Blocker) != counterparts.is_empty()
        // Sampled rows can retain several anonymous public
        // appearances. Identified members remain canonical.
        && counterparts
            .iter()
            .filter_map(|appearance| appearance.object.map(|object| object.card))
            .is_sorted_by(|left, right| left < right)
        && defender.is_none_or(|player| role == HistoryCombatRole::Attacker && valid_player(player))
        && seen.insert((&record.id, 0)))
}

#[allow(clippy::too_many_arguments)]
fn validate_moved_fact<'a>(
    txn: &RulesTxn,
    record: &'a HistoryRecord,
    id: &'a EventId,
    from: Option<Zone>,
    to: Option<Zone>,
    appearance: &'a HistoryAppearance,
    completed_cast: Option<StackId>,
    completing_spell: Option<&CompletedSpell>,
    exiling_instruction: Option<&ExilingInstruction>,
    casts: &BTreeMap<StackId, (u64, &'a HistoryCastFacts)>,
    carriers: &mut BTreeSet<StackId>,
    departures: &mut BTreeMap<&'a EventId, (&'a HistoryAppearance, u64, Option<u64>)>,
) -> Result<(), String> {
    let rules = &txn.state.rules;
    txn.validate_history_appearance(appearance, record.turn)?;
    if let Some(origin) = exiling_instruction
        && (from != Some(Zone::Battlefield)
            || to != Some(Zone::Exile)
            || origin.stack_id.0 >= rules.next_stack_id
            || !rules.cards.contains_key(&origin.source.card)
            || origin.successors.len() != appearance.components().len()
            || !origin.successors.iter().all(|successor| {
                successor.face.is_front()
                    && appearance.components().iter().any(|prior| {
                        prior.card == successor.card
                            && prior.incarnation.checked_add(1) == Some(successor.incarnation)
                    })
            }))
    {
        return Err("snapshot history exiling instruction invariant".into());
    }
    // CR 608.3f, 707.10: exactly a Stack-to-battlefield
    // entry names its completing spell, once, and a
    // retained cast join names the same spell.
    let resolved = from == Some(Zone::Stack) && to == Some(Zone::Battlefield);
    let carrier = completing_spell.as_ref().is_some_and(|spell| {
        spell.stack_id.0 < rules.next_stack_id
            && !spell.x.is_negative()
            && completed_cast.is_none_or(|cast| cast == spell.stack_id && casts.contains_key(&cast))
            && carriers.insert(spell.stack_id)
    });
    if resolved != carrier
        || (!resolved && (completed_cast.is_some() || completing_spell.is_some()))
    {
        return Err("snapshot history completing spell movement invariant".into());
    }
    if to == Some(Zone::Battlefield)
        && let Some(object) = appearance.object.and_then(|id| txn.current(id).ok())
        && object.completion_costs.as_deref()
            != completing_spell
                .map(|s| &s.costs)
                .filter(|c| !c.selected.is_empty())
    {
        return Err("snapshot history completing spell movement invariant".into());
    }
    if let Some(spell) = completing_spell {
        validate_completion(
            txn,
            spell,
            appearance,
            casts.get(&spell.stack_id).copied(),
            record.turn,
        )?;
    }
    if from == Some(Zone::Battlefield) {
        departures.insert(id, (appearance, record.turn, record.combat));
    }
    Ok(())
}

fn validate_keyword_action_fact<'a>(
    txn: &RulesTxn,
    record: &'a HistoryRecord,
    action: mtg_contracts::kir::KeywordAction,
    completion: Option<&'a CompletedAction>,
    completed: &mut BTreeSet<&'a crate::engine::StepInstance>,
    action_placements: &mut BTreeMap<&'a crate::engine::StepInstance, (&'a ActionBinding, EventId)>,
) -> Result<(), String> {
    let invalid = || "snapshot history occurrence invariant".to_owned();
    if let Some(CompletedAction::Player {
        origin,
        player,
        action: completed_action,
        chosen,
    }) = completion
    {
        if *player != record.player
            || action != *completed_action
            || !matches!(
                action,
                mtg_contracts::kir::KeywordAction::Tempt
                    | mtg_contracts::kir::KeywordAction::ManifestDread
                    | mtg_contracts::kir::KeywordAction::WinClash
            )
            || chosen.is_some() && !action.chooses_object()
            || !completed.insert(origin)
            || chosen.is_some_and(|id| !txn.state.rules.cards.contains_key(&id.card))
        {
            return Err(invalid());
        }
    } else if let Some(CompletedAction::Object {
        binding,
        placements,
    }) = completion
    {
        let object = &binding.participant;
        txn.validate_fact_identity(object)?;
        let placed = action_placements.remove(&binding.origin);
        if binding.action != action
            || !matches!(
                action,
                mtg_contracts::kir::KeywordAction::Explore
                    | mtg_contracts::kir::KeywordAction::Connive
                    | mtg_contracts::kir::KeywordAction::Exploit
            )
            || !matches!(
                binding.role,
                Ref::Source
                    | Ref::Target { .. }
                    | Ref::BoundVar { .. }
                    | Ref::EventObject {
                        role: mtg_contracts::kir::EventObjectRole::Entered
                            | mtg_contracts::kir::EventObjectRole::Attacked
                            | mtg_contracts::kir::EventObjectRole::DealtDamage
                            | mtg_contracts::kir::EventObjectRole::Subject
                    }
            )
            || object.zone != Zone::Battlefield
            || object.controller != record.player
            || !completed.insert(&binding.origin)
            || match placed {
                None => !placements.is_empty(),
                Some((parent, member)) => parent != binding || *placements != [member],
            }
        {
            return Err(invalid());
        }
    } else if let Some(CompletedAction::Paid {
        object,
        action: paid,
        ..
    }) = completion
    {
        txn.validate_fact_identity(object)?;
        if *paid != action
            || !matches!(action, KeywordAction::Exert | KeywordAction::Behold)
            || object.zone != Zone::Battlefield
            || object.controller != record.player
        {
            return Err(invalid());
        }
    } else if !action.stands_alone()
        && txn
            .sampled_history_origin
            .is_none_or(|origin| record.turn > origin)
    {
        return Err(invalid());
    }
    Ok(())
}

type CounterPlacementFacts<'a> = (
    &'a CounterChange,
    &'a Option<Box<ObjectBefore>>,
    &'a CounterPlacementRoute,
    u64,
    Option<u64>,
);

#[allow(clippy::too_many_arguments)]
fn validate_counters_placed_fact<'a>(
    txn: &RulesTxn,
    record: &'a HistoryRecord,
    id: &'a EventId,
    change: &'a CounterChange,
    holder: &'a Option<Box<ObjectBefore>>,
    route: &'a CounterPlacementRoute,
    action: Option<&'a ActionBinding>,
    valid_player: impl Fn(PlayerId) -> bool,
    completed: &BTreeSet<&'a crate::engine::StepInstance>,
    action_placements: &mut BTreeMap<&'a crate::engine::StepInstance, (&'a ActionBinding, EventId)>,
    counter_placements: &mut BTreeMap<&'a EventId, (CounterPlacementFacts<'a>, BTreeSet<PlayerId>)>,
) -> Result<(), String> {
    let rules = &txn.state.rules;
    let invalid = || "snapshot history occurrence invariant".to_owned();
    if let Some(binding) = action
        && (*route != CounterPlacementRoute::Instruction
            || binding.participant.controller != record.player
            || !matches!(change.holder, CounterHolder::Object { object, .. } if object == binding.participant.object)
            || change.counter != mtg_contracts::kir::CounterKind::PlusOnePlusOne
            || completed.contains(&binding.origin)
            || action_placements
                .insert(&binding.origin, (binding, id.clone()))
                .is_some())
    {
        return Err(invalid());
    }
    let valid_holder = match (change.holder, holder.as_deref()) {
        (CounterHolder::Object { object, controller }, Some(facts)) => {
            txn.validate_fact_identity(facts)?;
            object == facts.object
                && valid_player(controller)
                && match facts.zone {
                    Zone::Battlefield => {
                        *route != CounterPlacementRoute::Entry || record.player == controller
                    }
                    Zone::Exile => {
                        controller == facts.owner
                            && facts.controller == facts.owner
                            && change.counter.admitted()
                            && matches!(
                                route,
                                CounterPlacementRoute::Entry | CounterPlacementRoute::Instruction
                            )
                    }
                    _ => false,
                }
        }
        (CounterHolder::Player { player }, None) => {
            valid_player(player)
                && matches!(
                    route,
                    CounterPlacementRoute::Instruction | CounterPlacementRoute::Damage
                )
        }
        _ => false,
    };
    use mtg_contracts::kir::CounterKind;
    let valid_kind = match route {
        CounterPlacementRoute::MainPhaseLore => change.counter == CounterKind::Lore,
        CounterPlacementRoute::Megamorph => change.counter == CounterKind::PlusOnePlusOne,
        CounterPlacementRoute::Cost => {
            matches!(change.holder, CounterHolder::Object { .. })
                && (change.counter == CounterKind::Loyalty || change.counter.admitted())
        }
        CounterPlacementRoute::Entry | CounterPlacementRoute::Instruction => true,
        CounterPlacementRoute::Damage => {
            let recipient = match change.holder {
                CounterHolder::Object { object, .. } => DamageRecipient::Permanent { object },
                CounterHolder::Player { player } => DamageRecipient::Player { player },
            };
            change.counter == recipient.damage_counter()
        }
    };
    if !valid_holder
        || !valid_kind
        || !change.placed_by.contains(&record.player)
        || !change.placed_by.is_sorted_by(|left, right| left < right)
        || (*route != CounterPlacementRoute::Damage && change.placed_by != [record.player])
        || change.previous.is_negative()
        || change.current <= change.previous
        || change
            .timestamp
            .is_some_and(|t| !rules.timestamps.contains(t))
        || (change.with_entry.is_some() != (*route == CounterPlacementRoute::Entry))
        || change.with_entry.as_ref().is_some_and(|entry| {
            change.previous != Quantity::zero()
                || entry.occurrence != id.occurrence
                || entry.member >= id.member
        })
    {
        return Err(invalid());
    }
    let facts = (change, holder, route, record.turn, record.combat);
    let (prior, players) = counter_placements
        .entry(id)
        .or_insert_with(|| (facts, BTreeSet::new()));
    if *prior != facts || !players.insert(record.player) {
        return Err(invalid());
    }
    Ok(())
}

pub(super) fn validate_history(txn: &RulesTxn) -> Result<(), String> {
    let rules = &txn.state.rules;
    let history = &rules.history;
    let turn = rules.turn.number;
    let valid_player = |id: PlayerId| usize::from(id.0) < rules.players.len();
    let positive = |amount: &Quantity| !amount.is_negative() && *amount != Quantity::zero();
    let invalid = || "snapshot history occurrence invariant".to_owned();
    if history
        .combat
        .is_some_and(|id| id >= rules.next_batch_id || rules.turn.step.phase() != Phase::Combat)
        || history
            .draw_step
            .is_some_and(|id| id >= rules.next_batch_id || rules.turn.step != TurnStep::Draw)
    {
        return Err(invalid());
    }
    if (history.last_turns.iter()).any(|(player, last)| *last >= turn || !valid_player(*player)) {
        return Err(invalid());
    }
    let mut previous_turn = 0;
    let mut seen = BTreeSet::new();
    let mut casts = BTreeMap::new();
    let mut counter_placements = BTreeMap::new();
    let mut completed = BTreeSet::new();
    let mut action_placements = BTreeMap::new();
    let mut carriers = BTreeSet::new();
    let mut graveyard_cards = BTreeSet::new();
    let mut departures = BTreeMap::new();
    for record in history.records.iter() {
        let kept = record.turn >= turn.saturating_sub(1)
            || super::in_last_turn(&history.last_turns, record);
        if !kept
            || record.turn < previous_turn
            || record.turn > turn
            || !valid_player(record.player)
        {
            return Err(invalid());
        }
        previous_turn = record.turn;
        if record.combat.is_some_and(|id| id >= rules.next_batch_id) {
            return Err(invalid());
        }
        let valid = match (&record.id, &record.fact) {
            (HistoryId::Cast(id), HistoryFact::Cast { cast }) => {
                validate_cast_record(txn, record, *id, cast, valid_player, &mut casts, &mut seen)?
            }
            (HistoryId::TargetUpdate(id), HistoryFact::TargetUpdate { update }) => {
                seen.insert((&record.id, 0))
                    && spell_copy::valid_target_update(txn, *id, record.player, update)?
            }
            (HistoryId::Targeting(id), HistoryFact::Targeted { objects, .. }) => {
                id.targeting.0 < rules.next_stack_id
                    && seen.insert((&record.id, 0))
                    && !objects.is_empty()
                    && objects.is_sorted_by(|left, right| left < right)
                    && (objects.iter()).all(|id| rules.cards.contains_key(&id.card))
            }
            (HistoryId::Activation(id), HistoryFact::Activated { from, payment }) => {
                id.0 < rules.next_stack_id
                    && seen.insert((&record.id, 0))
                    && match payment {
                        Some(payment) => {
                            *from == Zone::Battlefield && payment.valid(txn, *id, record.player)?
                        }
                        None => true,
                    }
            }
            (
                HistoryId::Declaration(id),
                HistoryFact::Declared {
                    role,
                    participant,
                    defender,
                    counterparts,
                },
            ) => validate_declared_record(
                txn,
                record,
                id,
                *role,
                participant,
                *defender,
                counterparts,
                valid_player,
                &mut seen,
            )?,
            (HistoryId::Actual(id), fact) if id.occurrence.batch < rules.next_batch_id => {
                let kind = match fact {
                    HistoryFact::Moved {
                        from,
                        to,
                        appearance,
                        completed_cast,
                        completing_spell,
                        exiling_instruction,
                        ..
                    } if (from == &Some(Zone::Battlefield)) != (to == &Some(Zone::Battlefield))
                        && appearance.zone == Zone::Battlefield
                        && appearance.controller == record.player =>
                    {
                        validate_moved_fact(
                            txn,
                            record,
                            id,
                            *from,
                            *to,
                            appearance,
                            *completed_cast,
                            completing_spell.as_ref(),
                            exiling_instruction.as_ref(),
                            &casts,
                            &mut carriers,
                            &mut departures,
                        )?;
                        0
                    }
                    // CR 701.21a: a sacrifice follows its own departure row,
                    // by the controller, with the same appearance.
                    HistoryFact::Sacrificed { appearance }
                        if appearance.controller == record.player
                            && departures.get(id)
                                == Some(&(appearance, record.turn, record.combat)) =>
                    {
                        6
                    }
                    HistoryFact::Damaged { source, amount, .. } if positive(amount) => {
                        txn.validate_history_appearance(source, record.turn)?;
                        1
                    }
                    HistoryFact::EnteredGraveyard { card, .. }
                    | HistoryFact::LeftGraveyard { card }
                        if card.zone
                            == (Zone::Graveyard {
                                owner: record.player,
                            })
                            && card.controller == record.player =>
                    {
                        txn.validate_history_appearance(card, record.turn)?;
                        // CR 731.3: one row for each card of a merged permanent.
                        if !graveyard_cards.insert((&record.id, card.object)) {
                            return Err(invalid());
                        }
                        continue;
                    }
                    HistoryFact::ObjectDamaged {
                        object,
                        source,
                        amount,
                        excess,
                        ..
                    } if positive(amount)
                        && !excess.is_negative()
                        && object.zone == Zone::Battlefield
                        && object.controller == record.player =>
                    {
                        txn.validate_history_appearance(object, record.turn)?;
                        txn.validate_history_appearance(source, record.turn)?;
                        8
                    }
                    HistoryFact::Life { amount, .. } if positive(amount) => 2,
                    HistoryFact::Drew {} => 3,
                    HistoryFact::Discarded { .. } => 4,
                    HistoryFact::CreatedToken {} => 5,
                    HistoryFact::KeywordAction { action, completion } => {
                        validate_keyword_action_fact(
                            txn,
                            record,
                            *action,
                            completion.as_deref(),
                            &mut completed,
                            &mut action_placements,
                        )?;
                        7
                    }
                    HistoryFact::CountersPlaced {
                        change,
                        holder,
                        route,
                        action,
                    } => {
                        validate_counters_placed_fact(
                            txn,
                            record,
                            id,
                            change,
                            holder,
                            route,
                            action.as_deref(),
                            valid_player,
                            &completed,
                            &mut action_placements,
                            &mut counter_placements,
                        )?;
                        continue;
                    }
                    _ => return Err(invalid()),
                };
                seen.insert((&record.id, kind))
            }
            _ => false,
        };
        if !valid {
            return Err(invalid());
        }
    }
    for (binding, _) in action_placements.values() {
        if !rules.all_frames().any(
            |frame| matches!(frame, Frame::Kernel { task } if task.pending_action() == Some(*binding)),
        ) {
            return Err(invalid());
        }
    }
    if counter_placements.values().any(|((change, ..), players)| {
        !players.iter().copied().eq(change.placed_by.iter().copied())
    }) {
        return Err(invalid());
    }
    Ok(())
}

pub(super) fn validate_stack_cast_history(
    txn: &RulesTxn,
    entry: &StackInstance,
) -> Result<(), String> {
    if !entry.kind.is_spell() {
        return Ok(());
    }
    let cast = txn.state.rules.history.cast(entry.id);
    let valid = if entry.payment.paid.is_none() || txn.is_spell_copy(entry) {
        cast.is_none()
    } else {
        cast.is_some_and(|cast| {
            entry.source.is_some()
                && entry.source == cast.spell.object
                && entry.controller == cast.spell.controller
                && entry.cast_zone() == Some(cast.from)
                && paid_options(txn, entry) == cast.paid_costs
                && txn
                    .stack_mana_value(entry)
                    .is_ok_and(|amount| amount == cast.mana_value)
        })
    };
    if !valid {
        return Err("snapshot history occurrence invariant".into());
    }
    Ok(())
}
