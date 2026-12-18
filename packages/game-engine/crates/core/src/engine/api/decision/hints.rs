//! Viewer-only hints. An announcement is still legal before its payment
//! is known (CR 601.2). An unknown source or quote leaves the card alone.
use super::*;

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

// CR 601.2h, 602.2b: compare the quote with the most the player could
// produce. A surplus in one colour cannot cover another colour's deficit.
fn bound_short(
    cost: &ManaCost,
    (total, mut colors): (usize, [usize; 6]),
    grave: usize,
) -> Option<bool> {
    let generic = cost.generic.to_usize()?.saturating_sub(grave);
    Some(
        generic.saturating_add(cost.colored.len()) > total
            || cost.colored.iter().any(|c| {
                let n = &mut colors[*c as usize];
                if *n == 0 {
                    return true;
                }
                *n -= 1;
                false
            }),
    )
}

pub(super) fn mana_hint(txn: &RulesTxn, d: &Decision<Rules>) -> Option<ManaHint> {
    let player = d.player;
    let spell = match (&d.reason, &txn.state.rules.frame) {
        (Reason::Mana { source: None }, Frame::Mana { cast }) if cast.origin.is_spell() => {
            let entry = txn.top().ok()?;
            let def = txn.stack_definition(entry).ok()?;
            if txn.delve_decision(cast).ok()?.is_some() {
                return Some(ManaHint::Delve);
            }
            let Shape::Pay { cost, .. } = &d.shape else {
                return None;
            };
            Some((def, payments::spell_tap_keywords(txn, entry).ok()?, cost))
        }
        (Reason::ManaCostChoices, Frame::HybridCost { cast }) => {
            return cost_outcomes(txn, d, cast);
        }
        (Reason::Priority, _) => None,
        _ => return None,
    };
    let ceiling = chosen_cost::mana_ceiling(txn, player)?;
    let mana = ceiling.all;
    if let Some((def, keywords, cost)) = spell {
        return short(txn, player, def, keywords, cost, mana)?.then_some(ManaHint::Insufficient);
    }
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
                let available = if activated.cost.taps_source() {
                    ceiling.reserving(*object)
                } else {
                    mana
                };
                return bound_short(&cost, available, 0)?.then_some(i as u32);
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
    let mana = chosen_cost::mana_ceiling(txn, player)?.all;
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
