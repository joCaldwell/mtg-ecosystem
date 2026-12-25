//! Applying a turn transition: what ends as a step or turn ends, and what
//! begins with the next.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use mtg_contracts::kir::{TurnPart, Until};

pub(in crate::engine) fn apply(
    txn: &mut RulesTxn,
    advance: &TurnAdvance,
) -> Result<EventFacts, String> {
    if !matches!(txn.state.rules.frame, Frame::Transition) || order::advance(txn)? != *advance {
        return Err("invalid turn-transition event".into());
    }
    let TurnAdvance {
        next,
        owner,
        order,
        began,
        skipped,
    } = advance;
    // CR 510.4, 702.7b: capture eligibility atomically as the first damage
    // step begins, before any later departure boundary.
    if next.step == TurnStep::FirstStrikeDamage {
        txn.rules_mut().first_strike_participants = txn.first_strikers()?;
    }
    // CR 511.3: remove every combatant as the end of combat step ends, before
    // the separately budgeted postcombat entry unit. CR 500.5a, 511.2: the
    // combat phase ends with it, and so does every effect "until end of
    // combat". CR 725.1d: ending the turn in combat does the same.
    let turn = &txn.state.rules.turn;
    let leaves_combat =
        turn.step == TurnStep::EndCombat || turn.ending && turn.step.phase() == Phase::Combat;
    let mut expired_effects = if leaves_combat {
        txn.clear_combat();
        txn.rules_mut().history.combat = None;
        txn.expire_end_of_combat()
    } else {
        vec![]
    };
    let previous =
        (*std::mem::replace(&mut txn.rules_mut().turn, Shared::new(next.clone()))).clone();
    let previous_owner = std::mem::replace(&mut txn.rules_mut().turn_owner, *owner);
    txn.rules_mut().active = txn.is_live(*owner).then_some(*owner);
    expired_effects.extend(expire_at_step_start(txn, began));
    if txn.state.rules.turn_order != *order {
        txn.rules_mut().turn_order = order.clone();
    }
    // A turn is skipped before the one that begins, a step or phase in it.
    let (turns, parts): (Vec<_>, Vec<_>) = (skipped.iter())
        .partition(|part| matches!(part.what, TurnPart::Turn | TurnPart::ExtraTurn));
    let skip = |txn: &mut RulesTxn, parts: Vec<&order::SkippedPart>| {
        if let Some(events) = &mut txn.table_events {
            for part in parts {
                events.push(publish::table_events::Beat::Skipped(part.clone()));
            }
        }
    };
    skip(txn, turns);
    if !began.is_empty() {
        txn.rules_mut().previous_turn_owner = Some(previous_owner);
        begin_turn(txn, previous_owner, began);
        // CR 502.1: the turn begins before anything phases in.
        if let Some(events) = &mut txn.table_events {
            events.push(publish::table_events::Beat::TurnBegan(
                *owner,
                next.number,
                next.round,
                next.extra.is_some(),
            ));
        }
    }
    skip(txn, parts);
    txn.rules_mut().players[usize::from(owner.0)]
        .steps
        .begin(next);
    let phased_in = if next.step == TurnStep::Untap {
        txn.phase_in_for_next_untap(began)?
    } else {
        phasing::mark_due(txn, began);
        vec![]
    };
    Ok(EventFacts {
        turn: Some(TurnChange {
            phased_in,
            previous,
            current: next.clone(),
            previous_owner,
            owner: *owner,
        }),
        expired_effects,
        ..Default::default()
    })
}

/// What starts afresh with each turn. It reads the turn that begins.
fn begin_turn(txn: &mut RulesTxn, ended: PlayerId, began: &[PlayerId]) {
    let number = txn.state.rules.turn.number;
    stack_costs::end_turn_uses(txn);
    if !txn.state.rules.trigger_uses.is_empty() {
        txn.rules_mut().trigger_uses.clear();
    }
    if !txn.state.rules.action_uses.is_empty() {
        txn.rules_mut().action_uses.clear();
    }
    if !txn.state.rules.ability_uses.is_empty() {
        txn.rules_mut().ability_uses.clear();
    }
    txn.start_named_turn_watches();
    let gone: Vec<_> = (began.iter().copied())
        .filter(|&player| !txn.is_live(player))
        .collect();
    (txn.rules_mut().history).rotate(number, ended, gone.into_iter());
    txn.retire_random_outcomes(number);
    txn.retire_votes(number);
    let casts = &txn.state.rules.cast_uses;
    if casts.iter().any(|uses| !uses.is_empty()) {
        txn.rules_mut().cast_uses = std::array::from_fn(|_| vec![]);
    }
    let active = txn.state.rules.active;
    if active.is_some() {
        txn.rules_mut().objects.mutate_where(
            |o| o.zone == Zone::Battlefield && Some(o.controller) == active && !o.attack_ready,
            |o| o.attack_ready = true,
        );
    }
}

/// End what lasts until the step that begins now, or until its turn; `began`
/// is `TurnAdvance::began`. Returns the effects a named step ended, in
/// creation order.
///
/// CR 500.4: as a step begins, every effect "until your next <step>" whose
/// controller owns this turn ends. CR 800.4j: the turn is its owner's even
/// after they leave, so a departed controller's step still ends it.
/// CR 800.4m: if the controller left before their next turn began, an effect
/// lasting until that turn, until the end of it, or until a step in it, ends
/// when that turn would have begun. One whose controller leaves during that
/// turn ends at its step or in its cleanup step instead (CR 800.4j, 514.2;
/// `survives_cleanup`).
fn expire_at_step_start(txn: &mut RulesTxn, began: &[PlayerId]) -> Vec<EffectId> {
    // CR 701.15a, 800.4m: each goad ends at its own player's next turn, even
    // while the creature is phased out.
    if !began.is_empty() {
        txn.rules_mut().objects.mutate_where(
            |o| o.designations.goaders.iter().any(|p| began.contains(p)),
            |o| o.designations.goaders.retain(|p| !began.contains(p)),
        );
    }
    // CR 611.2a, 800.4m: an effect "during a player's next turn" ends with
    // that turn. A waiting one starts with it, or never does if the player
    // left before it.
    let during = |e: &ResolvedEffect| e.next_turn_of();
    if !began.is_empty() && txn.state.rules.effects.iter().any(|e| during(e).is_some()) {
        txn.rules_mut().effects.retain(|e| during(e).is_none());
    }
    let due = |e: &ResolvedEffect| during(e).is_some_and(|p| began.contains(&p));
    if txn.state.rules.pending_effects.iter().any(due) {
        let owner = txn.state.rules.turn_owner;
        let rules = txn.rules_mut();
        (rules.pending_effects).retain(|e| !due(e) || during(e) == Some(owner));
        effects::damage::start_pending(rules, due);
    }
    if txn.state.rules.effects.is_empty() && txn.state.rules.resolution_triggers.is_empty() {
        return vec![];
    }
    let (turn, owner) = (txn.state.rules.turn.clone(), txn.state.rules.turn_owner);
    let live: [bool; 4] = std::array::from_fn(|p| txn.is_live(PlayerId(p as u8)));
    let expires = |lasts: Lasts<'_>| -> (bool, bool) {
        let controller = lasts.controller;
        // CR 500.4, 800.4j: the step begins in a turn its controller owns.
        if let Until::ControllerNextStep { step } = *lasts.until
            && owner == controller
            && crate::engine::triggers::step_begins(step, &turn)
        {
            return (true, true);
        }
        let by_turn = match lasts.until {
            Until::ControllerNextTurn => true,
            // A live controller takes that turn, and its step or its cleanup
            // step ends the effect.
            Until::EndOfControllerNextTurn | Until::ControllerNextStep { .. } => {
                !live[controller.0 as usize]
            }
            _ => false,
        };
        (by_turn && began.contains(&controller), false)
    };
    txn.end_waiting_rows(|lasts| expires(lasts).0);
    let effects = &txn.state.rules.effects;
    if !effects.iter().any(|effect| expires(effect.lasts()).0) {
        return vec![];
    }
    let mut ended = vec![];
    txn.rules_mut().effects.retain(|effect| {
        let (remove, record) = expires(effect.lasts());
        if record {
            ended.push(effect.id);
        }
        !remove
    });
    ended
}
