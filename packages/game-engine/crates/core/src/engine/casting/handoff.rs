//! Locking spell cost into the mana frame, casting-window intrinsic mana activation, and CR 734 cast reversal.

use super::ResolutionCastEnd;
use super::announcement::set_spell_rules_spent_by;
use crate::engine::mana_permanents::units_made;
use crate::engine::{
    AcceptedInput, BatchCause, Casting, Color, EffectId, Event, Frame, LedgerDelta,
    ManaAbilityIdentity, ManaActivationReceipt, ManaChildren, ManaUnits, ManaUntil, ObjectId,
    PlayerId, Quantity, ResolvedEffectKind, RulesTxn, SmallPlayers, Zone, publish,
};
use std::collections::BTreeSet;

pub(super) fn announcement_mana_frame(txn: &mut RulesTxn, cast: Casting) -> Result<Frame, String> {
    txn.lock_spell_cost()?;
    Ok(Frame::Mana { cast })
}

pub(super) fn validate_mana_activation(
    txn: &RulesTxn,
    player: PlayerId,
    object: ObjectId,
) -> Result<(), String> {
    if txn.is_permanent_mana(object)? {
        return txn.validate_permanent_mana_activation(player, object);
    }
    if txn.reserved_mana_source(object)? {
        return Err("mana source is already announcing".into());
    }
    txn.intrinsic_choice_colors(player, object)?;
    Ok(())
}
pub(super) fn activate_selected_intrinsic_mana(
    txn: &mut RulesTxn,
    input: &AcceptedInput,
    object: ObjectId,
    color: Color,
    resume: Frame,
) -> Result<(), String> {
    txn.validate_intrinsic_choice(input.player, object, color)?;
    let ability = ManaAbilityIdentity::Intrinsic { color };
    let source = txn.object_before(object)?;
    let made = vec![(color, Quantity::from(1))];
    let units = units_made(txn, object, None, None, ManaUntil::Step, made)?;
    let row = txn
        .credit_mana_production(
            input.player,
            object,
            BatchCause::ManaActivation {
                decision_id: input.decision_id,
                player: input.player,
                source: object,
            },
            units,
            Some((ability, None)),
        )?
        .ok_or("intrinsic mana did not produce")?;
    let own_tap = row
        .actual
        .mana
        .as_ref()
        .and_then(|m| m.production.as_ref())
        .and_then(|p| p.activation.as_ref())
        .and_then(|a| a.tap.clone())
        .ok_or("intrinsic mana cost did not tap")?;
    let mut receipt = ManaActivationReceipt {
        player: input.player,
        source,
        ability_use: None,
        previously_used: false,
        condition: None,
        credits: vec![],
        pending_triggers: vec![],
        child_uses: BTreeSet::new(),
        own_tap: Some(own_tap.clone()),
        own_tap_facts: row
            .actual
            .mana
            .as_ref()
            .and_then(|mana| mana.production.as_ref())
            .and_then(|production| production.producer_at_tap.clone()),
        spent: ManaUnits::new(),
        sacrificed: false,
        sacrifice_handles: None,
        chosen_sacrifice: None,
        written_taps: vec![],
        counter_removal: None,
        energy_payment: None,
        ability,
        cost_events: vec![own_tap],
        replaced: false,
        kept: false,
        ledger: LedgerDelta::default(),
    };
    receipt.retain_production(&row, None)?;
    let children = txn.take_mana_children(&row.id, &mut receipt)?;
    let resume = txn.save_frame(resume);
    txn.continue_mana_children(
        ManaChildren::new(receipt, Vec::new(), resume, children),
        None,
    )
}

pub(super) fn reverse_cast(
    txn: &mut RulesTxn,
    cast: Casting,
    reason: &str,
    undo_mana: bool,
) -> Result<(), String> {
    let stack = txn.top()?.clone();
    if stack.id != cast.stack_id || !txn.is_live(stack.controller) {
        return Err("casting reversal source/player invariant".into());
    }
    // CR 734.1: each reversible activation is undone; a kept one (life
    // paid, riders, or mana it consumed) stays.
    let kept = if undo_mana {
        txn.undo_cast_mana(stack.controller, cast.stack_id, &cast.mana_activations)?
    } else {
        cast.mana_activations.clone()
    };
    if let Some(events) = &mut txn.table_events {
        use publish::table_events::{Beat, Exit};
        events.push(Beat::Depart(
            stack.id,
            Exit::Withdrawn,
            stack.cast_zone(),
            None,
        ));
    }
    txn.rules_mut().stack.pop();
    // CR 734.1: the reversed spell spent no rule.
    let spent: Vec<EffectId> = txn
        .state
        .rules
        .effects
        .iter()
        .filter(|e| {
            matches!(e.kind, ResolvedEffectKind::SpellRule { spent_by: Some(by), .. } if by == cast.stack_id)
        })
        .map(|e| e.id)
        .collect();
    set_spell_rules_spent_by(txn, &spent, None);
    if let Some(from) = stack.cast_zone() {
        let owner = txn.state.rules.cards[&cast.original_object.card].owner;
        // CR 734.1: the card returns as it was. A hand, library or command
        // zone row holds only its identity: face up and unrevealed.
        if let Some(before) = cast.before {
            before.restore(txn);
        } else {
            let o = txn
                .rules_mut()
                .objects
                .get_mut(&cast.original_object.card)
                .ok_or("missing reversal object")?;
            o.id = cast.original_object;
            o.zone = from;
            o.face_down = None;
            o.controller = owner;
            o.default_controller = owner;
            o.tapped = false;
        }
        // CR 734.1: the card returns to its place in the pile it left.
        if let Some(slot) = cast.pile_slot {
            let rules = txn.rules_mut();
            if from == (Zone::Graveyard { owner }) {
                let pile = &mut rules.graveyards[usize::from(owner.0)];
                if slot > pile.len() {
                    return Err("invalid cast reversal graveyard slot".into());
                }
                pile.insert(slot, cast.original_object);
            } else {
                let pile = rules.libraries.entry(owner).or_default();
                if from != (Zone::Library { owner }) || slot > pile.len() {
                    return Err("invalid cast reversal library slot".into());
                }
                pile.insert(slot, cast.original_object.card);
            }
        }
        // The card returns publicly to the hand it was announced from.
        if cast.revealed_hand_consumed {
            if !matches!(from, Zone::Hand { owner: p } if p == owner) {
                return Err("known hand reversal outside its owner's hand".into());
            }
            txn.restore_known_hand_copy(cast.original_object.card);
        }
    }
    txn.rules_mut().pending = None;
    // CR 608.2g, 734.1: an illegal cast during resolution rewinds; the
    // resolution continues as if it had not been cast.
    if let Some(resume) = cast.resume {
        let rules = txn.rules_mut();
        let owner = rules
            .stack
            .iter_mut()
            .chain(rules.cold.detached.values_mut())
            .find(|entry| entry.cast_children.last() == Some(&cast.stack_id))
            .ok_or("missing resolving cast owner")?;
        owner.cast_children.pop();
        txn.record_event(Event::CastReversed {
            stack_id: cast.stack_id,
            reason: reason.into(),
        })?;
        return txn
            .resume_resolution_cast(resume, ResolutionCastEnd::Reversed(cast.original_object));
    }
    txn.rules_mut().priority = stack.controller;
    // CR 117.4: keeping a legal mana activation interrupts the old pass
    // round. Undoing all activations restores the pre-attempt live passes.
    let live = txn.live_players();
    txn.rules_mut().passes = if kept.is_empty() {
        cast.prior_passes
            .into_iter()
            .filter(|p| live.contains(p))
            .collect()
    } else {
        SmallPlayers::new()
    };
    txn.rules_mut().frame = Frame::Priority;
    txn.record_event(Event::CastReversed {
        stack_id: cast.stack_id,
        reason: reason.into(),
    })?;
    Ok(())
}
