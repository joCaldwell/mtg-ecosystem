//! Viewer-only hints. An announcement is still legal before its payment
//! is known (CR 601.2). An unknown source or quote leaves the card alone.
use super::*;
use chosen_cost::bound_short;
use face_down::SpecialActionKind;

// An upper bound: a flexible source counts toward every colour it offers.
// Overlap (including a creature also making mana) can only hide a hint.
fn short(
    txn: &RulesTxn,
    player: PlayerId,
    def: &Definition,
    keywords: payments::TapKeywords,
    cost: &ManaCost,
    (total, mut colors): (usize, [usize; 6]),
) -> Option<bool> {
    let taps = payments::tap_candidates_for(txn, player, keywords).ok()?;
    for (_, pays) in &taps {
        for pay in pays {
            if let TapSymbol::Color(color) = pay.symbol {
                colors[color as usize] = colors[color as usize].saturating_add(1);
            }
        }
    }
    let grave = if def.delve {
        txn.state
            .rules
            .objects
            .values()
            .filter(|o| o.zone == (Zone::Graveyard { owner: player }))
            .count()
    } else {
        0
    };
    bound_short(cost, (total.saturating_add(taps.len()), colors), grave)
}

pub(super) fn mana_hint(txn: &RulesTxn, d: &Decision<Rules>) -> Option<ManaHint> {
    let player = d.player;
    if let Shape::Pay { cost, .. } = &d.shape {
        // CR 605.3a, 608.2g: the payment belongs to the player asked,
        // even during resolution. Only a spell can use its tap keywords or delve.
        let spell = match (&d.reason, &txn.state.rules.frame) {
            (Reason::Mana { source: None }, Frame::Mana { cast }) if cast.origin.is_spell() => {
                if txn.delve_decision(cast).ok()?.is_some() {
                    return Some(ManaHint::Delve);
                }
                true
            }
            _ => false,
        };
        let mana = chosen_cost::mana_ceiling(txn, player)?
            .for_use(|| payments::payment_use(txn))
            .all;
        let insufficient = if spell {
            let entry = txn.top().ok()?;
            let def = txn.stack_definition(entry).ok()?;
            let keywords = payments::spell_tap_keywords(txn, entry).ok()?;
            short(txn, player, def, keywords, cost, mana)?
        } else {
            bound_short(cost, mana, 0)?
        };
        return insufficient.then_some(ManaHint::Insufficient);
    }
    match (&d.reason, &txn.state.rules.frame) {
        (Reason::ManaCostChoices, Frame::HybridCost { cast }) => {
            return cost_outcomes(txn, d, cast);
        }
        (Reason::Priority, _) => {}
        _ => return None,
    }
    let ceiling = chosen_cost::mana_ceiling(txn, player)?;
    let candidates: Vec<_> = d
        .candidates
        .iter()
        .enumerate()
        .filter_map(|(i, c)| {
            let Candidate::Action { action } = c else {
                return None;
            };
            if let Action::ActivateAbility { object, ability } = action {
                let activated = txn.object_activated(*object, *ability).ok()?;
                if !activated
                    .cost
                    .0
                    .iter()
                    .all(|term| matches!(term, CostTerm::Mana { .. } | CostTerm::TapSource))
                {
                    return None;
                }
                let cost = txn.activation_quote(*object, player, activated).ok()??;
                let supply = ceiling.for_use(|| {
                    payments::activation_mana_use(txn, *object, None, activated.x_mana > 0)
                });
                let available = if activated.cost.taps_source() {
                    supply.reserving(*object)
                } else {
                    supply.all
                };
                return bound_short(&cost, available, 0)?.then_some(i as u32);
            }
            // CR 116.2: the quote leaves out hybrid and Phyrexian symbols,
            // so it can only be too low.
            let special = match *action {
                Action::TurnFaceUp { object, route } => {
                    Some((SpecialActionKind::TurnFaceUp { route }, object))
                }
                Action::ExileFromHand { card } => Some((SpecialActionKind::ExileFromHand, card)),
                Action::UnlockDoor { permanent, half } => {
                    Some((SpecialActionKind::Unlock { half: half.into() }, permanent))
                }
                _ => None,
            };
            if let Some((kind, object)) = special {
                let cost = txn.special_action_cost(kind, player, object).ok()?;
                let supply = ceiling.for_use(|| face_down::special_action_use(txn, kind, object));
                return bound_short(&cost, supply.all, 0)?.then_some(i as u32);
            }
            let Action::Cast { card } = action else {
                return None;
            };
            // CR 903.8: a commander is offered from its owner's command
            // zone, and its quote already holds the tax.
            if !matches!(
                txn.current(*card).ok()?.zone,
                Zone::Hand { owner } | Zone::Command { owner } if owner == player
            ) {
                return None;
            }
            let def = txn.proposal_definition(*card, false).ok()?;
            if !def.characteristics.hybrid_mana.is_empty()
                || def.alternative_spell.is_some()
                || def.alternative_cost.is_some()
            {
                return None;
            }
            let handle = txn.handle_for(player, *card).ok()?;
            let cost = txn.quote_cast_cost(player, &handle, None).ok()?;
            let mana = ceiling
                .for_use(|| {
                    Ok(payments::ManaUse::Spell {
                        spell: txn.derived_characteristics_with_sources(*card, None)?,
                        x_cost: def.announces_x(),
                    })
                })
                .all;
            // CR 611.2f, 611.3a: the tap keywords it would have as cast now.
            let keywords = payments::proposed_tap_keywords(txn, player, *card, def).ok()?;
            // CR 601.2c, 601.2f: targets are announced before the total, so a
            // reduction that counts them can still drop this bound; leave the
            // cast unmarked, as `activation_quote` does for abilities.
            (short(txn, player, def, keywords, &cost, mana)?
                && !txn
                    .cast_cost_reduced_by_targets(player, &handle, CardFace::Front)
                    .ok()?)
            .then_some(i as u32)
        })
        .collect();
    (!candidates.is_empty()).then_some(ManaHint::ShortCasts { candidates })
}

/// CR 601.2b, 601.2f, 119.4: the announced outcomes the bound proves this
/// player can't pay, and, for a cancellable spell, the one left when every
/// other is short and it pays no life.
fn cost_outcomes(txn: &RulesTxn, d: &Decision<Rules>, cast: &Casting) -> Option<ManaHint> {
    let player = d.player;
    let entry = txn.top().ok()?;
    let def = txn.stack_definition(entry).ok()?;
    let keywords = payments::spell_tap_keywords(txn, entry).ok()?;
    let mana = chosen_cost::mana_ceiling(txn, player)?
        .for_use(|| txn.announced_mana_use(entry))
        .all;
    let outcomes = mtg_contracts::hybrid_outcomes(txn.entry_hybrid_symbols(entry).ok()?).ok()?;
    let mut unpayable = vec![];
    let mut open = vec![];
    for (i, candidate) in d.candidates.iter().enumerate() {
        let Candidate::CostOutcome { cost, life } = candidate else {
            return None;
        };
        let outcome = outcomes
            .iter()
            .find(|o| &o.cost == cost && &o.life == life)?;
        let (mut total, reducible) = txn.hybrid_quote(entry, &outcome.payments).ok()?;
        if reducible {
            total.generic = Quantity::zero();
        }
        if !txn.can_pay_life(player, life).ok()? || short(txn, player, def, keywords, &total, mana)?
        {
            unpayable.push(i as u32);
        } else {
            open.push((i as u32, life));
        }
    }
    let only = match open[..] {
        [(i, life)]
            if *life == Quantity::zero()
                && cast.origin.is_spell()
                && cast.resume.is_none()
                && txn.cancellable().ok()? =>
        {
            Some(i)
        }
        _ => None,
    };
    Some(ManaHint::CostOutcomes {
        short: unpayable,
        only,
    })
}
