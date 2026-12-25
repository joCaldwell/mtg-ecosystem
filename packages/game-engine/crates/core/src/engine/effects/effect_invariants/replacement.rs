//! Invariants for installed replacement effects and their object/player bindings.
use super::valid_set_effect_targets;
use crate::engine::{
    ObjectId, Quantity, ResolvedEffect, RulesTxn, TargetEntity, TargetUse, Zone, history_query,
    replacement,
};
use mtg_contracts::kir::{
    InstallableRule, Lasts, Ref, ReplacedEvent, Replacement, ReplacementUses, Until,
};

pub(super) fn validate_replacement_effect(
    txn: &RulesTxn,
    e: &ResolvedEffect,
    once: bool,
    replacement: &Replacement,
    until: &Until,
    saved: &Replacement,
    bound: &replacement::Bindings,
    remaining: Option<&Quantity>,
) -> bool {
    once && e.duration.until == *until
        && if replacement.each_destroyed().is_some() {
            *saved == replacement.for_recipient()
        } else {
            *saved == *replacement
        }
        && match (&saved.uses, remaining) {
            (ReplacementUses::Amount { amount }, Some(left)) => {
                *left > Quantity::zero() && left <= amount
            }
            (ReplacementUses::Each | ReplacementUses::Next, None) => true,
            _ => false,
        }
        && valid_bindings(txn, e, &saved.event, &saved.named(), bound)
}

pub(super) fn validate_cant_be_replaced(
    txn: &RulesTxn,
    e: &ResolvedEffect,
    once: bool,
    rule: &InstallableRule,
    event: &ReplacedEvent,
    until: &Until,
    saved: &ReplacedEvent,
    bound: &replacement::Bindings,
) -> bool {
    once && *until == e.duration.until
        && until.admits(&Lasts::Rule(rule))
        && event == saved
        && valid_bindings(txn, e, event, &event.named(), bound)
}

/// CR 400.7, 608.2h: each name of an installed replacement effect is bound
/// to what the instruction could name, with 4 handles for each object.
fn valid_bindings(
    txn: &RulesTxn,
    effect: &ResolvedEffect,
    event: &ReplacedEvent,
    named: &[Ref],
    bound: &replacement::Bindings,
) -> bool {
    // These bind permanents, and a permanent that left is still authentic.
    let departs = matches!(
        event,
        ReplacedEvent::Destroy { .. } | ReplacedEvent::Move { .. }
    );
    bound.cover(named)
        && txn.handles_fit(&effect.target_handles, bound.objects().len())
        && bound.iter().all(|binding| match &binding.to {
            // CR 609.7a: the source a player chose, or what an earlier
            // instruction affected.
            replacement::Bound::Value { .. } => matches!(binding.of, Ref::Answer { .. }),
            replacement::Bound::Objects { objects } if !departs => {
                matches!(binding.of, Ref::BoundVar { .. } | Ref::Past { .. })
                    && !objects.is_empty()
                    && objects
                        .iter()
                        .all(|id| txn.state.rules.cards.contains_key(&id.card))
            }
            replacement::Bound::Objects { objects } => {
                matches!(binding.of, Ref::Past { .. })
                    && !objects.is_empty()
                    && valid_set_effect_targets(txn, effect, objects)
                    && objects
                        .iter()
                        .enumerate()
                        .all(|(i, id)| valid_move_incarnation(txn, effect, *id, i))
            }
            replacement::Bound::One {
                entity: TargetEntity::Player { player },
            } => match binding.of {
                Ref::Controller { .. } => *player == effect.origin.controller,
                _ => txn.state.rules.original_seating.contains(player),
            },
            replacement::Bound::One {
                entity: TargetEntity::Object { object },
            } => {
                if matches!(binding.of, Ref::Past { .. } | Ref::Controller { .. })
                    || binding.of == Ref::Source && *object != effect.origin.source
                {
                    return false;
                }
                match event {
                    _ if !departs => txn.state.rules.cards.contains_key(&object.card),
                    // A regeneration shield ends as its permanent leaves.
                    ReplacedEvent::Destroy { .. } => {
                        txn.zone(*object) == Some(Zone::Battlefield)
                            && valid_move_incarnation(txn, effect, *object, 0)
                    }
                    _ => match binding.of {
                        Ref::Target { slot, member } => {
                            let at = TargetUse { slot, member };
                            valid_move_replacement_target(txn, effect, *object, at)
                        }
                        _ => valid_move_incarnation(txn, effect, *object, 0),
                    },
                }
            }
        })
}

fn valid_move_replacement_target(
    txn: &RulesTxn,
    effect: &ResolvedEffect,
    target: ObjectId,
    at: TargetUse,
) -> bool {
    let announced = txn
        .entry(effect.origin.stack_id)
        .map(|entry| entry.targets.object(at) == Some(target));
    announced.unwrap_or(true) && valid_move_incarnation(txn, effect, target, 0)
}

pub(super) fn valid_move_incarnation(
    txn: &RulesTxn,
    effect: &ResolvedEffect,
    target: ObjectId,
    index: usize,
) -> bool {
    if txn
        .current(target)
        .is_ok_and(|object| object.zone == Zone::Battlefield)
    {
        return txn.seating().all().all(|viewer| {
            let handle = txn.object_handle_id(viewer, target).ok();
            handle.is_some() && handle == effect.member_handle(txn.seating(), index, viewer)
        });
    }
    // CR 800.4a: what left with its owner made no move.
    if (txn.state.rules.cards.get(&target.card)).is_some_and(|card| !txn.is_live(card.owner)) {
        return true;
    }
    // CR 400.7: the alias persists when its incarnation leaves. The journal
    // replays the installation to authenticate all four retired aliases.
    txn.state.rules.history.records.iter().any(|record| {
        matches!(&record.fact, history_query::HistoryFact::Moved {
            from: Some(Zone::Battlefield), appearance, ..
        } if appearance.object == Some(target))
            && record.turn >= effect.duration.turn
    })
}
