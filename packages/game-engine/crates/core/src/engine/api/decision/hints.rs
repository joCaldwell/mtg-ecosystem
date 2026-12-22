//! Viewer-only hints. An announcement is still legal before its payment
//! is known (CR 601.2). An unknown source or quote leaves the card alone.
use super::*;
use chosen_cost::{Bound, bound_short};
use face_down::SpecialActionKind;
use mtg_contracts::mana_spend::payable;

// An upper bound: each source counts once toward every set of colours
// that holds one it offers. Overlap (a creature that both convokes and
// makes mana) can only hide a hint.
fn short(
    txn: &RulesTxn,
    player: PlayerId,
    def: &Definition,
    keywords: payments::TapKeywords,
    cost: &ManaCost,
    mut available: Bound,
) -> Option<bool> {
    let taps = payments::tap_candidates_for(txn, player, keywords).ok()?;
    for (_, pays) in &taps {
        let colors: Vec<_> = (pays.iter())
            .filter_map(|pay| match pay.symbol {
                CostPart::Color(color) => Some(color),
                CostPart::Generic => None,
            })
            .collect();
        available.add(Bound::tap(&colors))?;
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
    bound_short(cost, available, grave)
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
        (Reason::AdditionalCosts, Frame::AdditionalCosts { .. }) => {
            return alternative_short(txn, d);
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
            let (card, face, face_down) = match *action {
                Action::Cast { card } => (card, CardFace::Front, false),
                Action::CastBackFace { card } => (card, CardFace::Back, false),
                Action::CastFused { card } => (card, CardFace::Fused, false),
                Action::CastFaceDown { card } => (card, CardFace::Front, true),
                _ => return None,
            };
            cast_short(txn, player, &ceiling, card, face, face_down)?.then_some(i as u32)
        })
        .collect();
    (!candidates.is_empty()).then_some(ManaHint::ShortCasts { candidates })
}

/// The mana a player could pay for one spell, against its totals.
struct CastBound<'a> {
    player: PlayerId,
    def: &'a Definition,
    keywords: payments::TapKeywords,
    spend: Option<mtg_contracts::kir::SpendAs>,
    mana: Bound,
}

impl<'a> CastBound<'a> {
    /// The bound for `source` cast from `from`, or `None` when a total
    /// quoted before its targets, or what may pay it, is unknown.
    fn new(
        txn: &RulesTxn,
        (player, source, from): (PlayerId, ObjectId, Zone),
        permission: Option<&casting::PlayPermissionId>,
        (def, face_down): (&'a Definition, bool),
        keywords: payments::TapKeywords,
        mana: Bound,
    ) -> Option<Self> {
        match from {
            // CR 903.8: a commander is offered from its owner's command zone,
            // and its quote already holds the tax.
            Zone::Hand { owner } | Zone::Command { owner } if owner == player => {}
            // CR 609.4b, 611.2a: a resolved permission says how mana pays.
            Zone::Exile if matches!(permission?, casting::PlayPermissionId::Resolved(_)) => {}
            _ => return None,
        }
        // CR 601.2c, 601.2f: targets are announced before the total, so a
        // reduction that counts them can still drop this bound; leave the cast
        // unmarked, as `activation_quote` does for abilities. A face-down spell
        // has no targets (CR 708.4).
        if !def.characteristics.hybrid_mana.is_empty()
            || (!face_down && txn.cost_reduced_by_targets(source, player, from).ok()?)
        {
            return None;
        }
        Some(Self {
            player,
            def,
            keywords,
            spend: txn.permission_spend(permission),
            mana,
        })
    }

    fn short(&self, txn: &RulesTxn, total: &ManaCost) -> Option<bool> {
        let total = payable(total, self.spend);
        short(txn, self.player, self.def, self.keywords, &total, self.mana)
    }
}

/// CR 601.2b, 601.2f, 118.9: marks a spell's alternative cost when the bound
/// proves its total can't be paid even with nothing else announced.
fn alternative_short(txn: &RulesTxn, d: &Decision<Rules>) -> Option<ManaHint> {
    let player = d.player;
    let entry = txn.top().ok()?;
    let def = txn.stack_definition(entry).ok()?;
    let (key, alternative) = txn.offered_alternative_cost(entry).ok()??;
    let name = alternative.wire_name(key);
    let index = d
        .candidates
        .iter()
        .position(|c| matches!(c, Candidate::AdditionalCost { id, .. } if *id == name))?;
    alternative.mana.as_ref()?;
    let mana = chosen_cost::mana_ceiling(txn, player)?
        .for_use(|| txn.announced_mana_use(entry))
        .all;
    CastBound::new(
        txn,
        (player, entry.source_id().ok()?, entry.cast_from),
        entry.play_permission.as_ref(),
        (def, false),
        payments::spell_tap_keywords(txn, entry).ok()?,
        mana,
    )?
    .short(txn, &txn.alternative_cost_quote(entry, key).ok()?)?
    .then(|| ManaHint::ShortCasts {
        candidates: vec![index as u32],
    })
}

/// CR 601.2b, 601.2f, 118.9: whether every way to pay for this offered cast
/// is short: its mana cost and, when offered, its alternative cost.
fn cast_short(
    txn: &RulesTxn,
    player: PlayerId,
    ceiling: &chosen_cost::ManaCeiling,
    card: ObjectId,
    face: CardFace,
    face_down: bool,
) -> Option<bool> {
    let object = txn.current(card).ok()?;
    let permission = match object.zone {
        Zone::Exile => {
            txn.priority_spell_announcement(player, card.card, face, face_down)
                .ok()?
                .play_permission
        }
        _ => None,
    };
    let source = ObjectId { face, ..card };
    let def = txn.proposal_definition(source, face_down).ok()?;
    let printed = &def.characteristics;
    let values = || casting::proposal_values(txn, object, face, face_down, player, printed);
    let mana = ceiling
        .for_use(|| {
            Ok(payments::ManaUse::Spell {
                spell: values()?.into_owned(),
                x_cost: def.announces_x(),
            })
        })
        .all;
    let bound = CastBound::new(
        txn,
        (player, source, object.zone),
        permission.as_ref(),
        (def, face_down),
        // CR 611.2f, 611.3a: the tap keywords it would have as cast now.
        payments::proposed_tap_keywords(txn, player, card, def).ok()?,
        mana,
    )?;
    let handle = txn.handle_for(player, card).ok()?;
    let blocked = |program: &SpellProgram| {
        txn.spell_proposal_obstacle(def, program, player, &*values().ok()?, card)
            .ok()
            .map(|obstacle| obstacle.is_some())
    };
    let mut costs = vec![];
    if face_down {
        costs.push(txn.quote_face_down_cast_cost(player, &handle).ok()?);
    } else {
        // CR 601.2c: with no target for the ordinary spell, only its
        // alternative (such as overload) can be cast.
        if !optional_costs::has_other_program(def) || !blocked(def.spell.as_ref()?)? {
            costs.push(txn.quote_face_cast_cost(player, &handle, face, None).ok()?);
        }
        if let Some((_, alternative)) = def.alternative()
            && let Some((_, cost)) = txn
                .quote_face_alternative_cast_cost(player, &handle, face)
                .ok()?
            && !match alternative.program() {
                Some(program) => blocked(program)?,
                None => false,
            }
        {
            alternative.mana.as_ref()?;
            costs.push(cost);
        }
    }
    for cost in &costs {
        if !bound.short(txn, cost)? {
            return Some(false);
        }
    }
    Some(!costs.is_empty())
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
    let spend = txn.permission_spend(entry.play_permission.as_ref());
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
        let total = payable(&total, spend);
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
