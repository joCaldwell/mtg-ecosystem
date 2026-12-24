//! Snapshot validation for chosen-cost frames, paid objects, and copied payments.
use super::{CostOutcome, PaidObject, contribution, picks_payable};
use crate::engine::{
    CardKind, Casting, ChosenCostAction, ChosenObjectCost, CostCardZone, CostTerm, Definition,
    KeywordAbility, ObjectId, PlayerId, RulesTxn, StackInstance, Zone, replacement, triggers,
};
use ChosenCostAction::{Discard, Exile, ReturnToHand, Reveal, Sacrifice, Tap};
use mtg_contracts::KeywordList;
use mtg_contracts::kir::{Atom, Pred};

impl RulesTxn {
    #[inline]
    pub(in crate::engine) fn validate_chosen_cost_frame(
        &self,
        entry: &StackInstance,
        cast: &Casting,
        counter_source: Option<ObjectId>,
    ) -> Result<(), String> {
        validate_chosen_cost_frame(self, entry, cast, counter_source)
    }

    #[inline]
    pub(in crate::engine) fn validate_paid_chosen_cost(
        &self,
        entry: &StackInstance,
    ) -> Result<(), String> {
        validate_paid_chosen_cost(self, entry)
    }

    #[inline]
    pub(in crate::engine) fn valid_copied_payment(
        &self,
        definition: &Definition,
        caster: PlayerId,
        paid: &[PaidObject],
    ) -> Result<bool, String> {
        valid_copied_payment(self, definition, caster, paid)
    }

    #[inline]
    pub(in crate::engine) fn validate_paid_object(
        &self,
        player: PlayerId,
        paid: &PaidObject,
        action: ChosenCostAction,
    ) -> Result<(), String> {
        validate_paid_object(self, player, paid, action)
    }
}

fn validate_chosen_cost_frame(
    txn: &RulesTxn,
    entry: &StackInstance,
    cast: &Casting,
    counter_source: Option<ObjectId>,
) -> Result<(), String> {
    let terms = txn.choosing_terms(entry)?;
    let (Some(term), Some(settled)) = (terms.get(cast.picks.len()), terms.get(..cast.picks.len()))
    else {
        return Err("snapshot lacks chosen-object cost".into());
    };
    if !picks_payable(txn, entry, settled, &cast.picks, None)? {
        return Err("snapshot chosen-object picks invariant".into());
    }
    let spending = cast
        .spending
        .as_ref()
        .ok_or("snapshot lacks chosen-cost mana selection")?;
    txn.validate_announced_allocation(entry, &txn.mana_due(entry, cast)?, spending)?;
    if (counter_source.is_some()
        && (!matches!(term, CostTerm::RemoveChosenCounters { counter: None, .. })
            || txn.chosen_cost_request(counter_source)?.is_none()))
        || (txn
            .stack_cost_terms(entry)
            .is_some_and(|terms| terms.mana().is_none())
            && (!cast.mana_activations.is_empty() || cast.undo_mana))
    {
        return Err("snapshot chosen-object cost progress invariant".into());
    }
    Ok(())
}

fn validate_paid_chosen_cost(txn: &RulesTxn, entry: &StackInstance) -> Result<(), String> {
    let paid = &entry.declaration.paid;
    // CR 707.10. Only an ability copy stores its original controller in
    // copy_of. A spell copy carries the payer in its paid object facts.
    let spell_copy = txn.is_spell_copy(entry);
    let copy = spell_copy || entry.copy_of.is_some();
    // An unpaid entry may not have announced its X yet.
    let groups = if entry.payment.paid.is_some() || copy {
        txn.chosen_paid_objects(entry)?
    } else {
        vec![]
    };
    // CR 707.10: a copy retains a single object or a total-power cohort.
    if groups.is_empty()
        || copy && (groups.iter()).any(|(c, _)| c.minimum_power.is_none() && !c.single_object())
    {
        return if paid.is_empty() {
            Ok(())
        } else {
            Err("snapshot unexpected chosen-object cost payment".into())
        };
    }
    let reserve_source_tap = !copy && txn.chosen_tap_reservation(entry);
    if reserve_source_tap {
        let source = paid.first().ok_or("snapshot missing source tap payment")?;
        // CR 302.6: only a creature source's {T} needs summoning-sickness readiness.
        if source.before.object != entry.source_id()?
            || source.before.characteristics.has_type(CardKind::Creature)
                && !source.before.attack_ready
                && !source.before.keywords.has(KeywordAbility::Haste)
        {
            return Err("snapshot chosen-object source tap invariant".into());
        }
        txn.validate_paid_object(entry.controller, source, Tap)?;
    }
    let payer = (!spell_copy).then_some(entry.copy_of.unwrap_or(entry.controller));
    for (cost, chosen) in groups {
        let payable = if let Some(minimum) = cost.minimum_power {
            contribution::validate_receipt(txn, entry, minimum, chosen)?
        } else {
            (cost.takes_all() || u32::try_from(chosen.len()) == Ok(cost.locked_count()?))
                && chosen
                    .windows(2)
                    .all(|w| w[0].before.object.card < w[1].before.object.card)
        };
        if !payable {
            return Err("snapshot chosen-object cost count or order invariant".into());
        }
        validate_paid_objects(txn, entry.source, &cost, chosen, payer, reserve_source_tap)?;
    }
    Ok(())
}

/// CR 707.10: a copy announcement carries the original's one printed paid
/// object, paid by the original's caster.
fn valid_copied_payment(
    txn: &RulesTxn,
    definition: &Definition,
    caster: PlayerId,
    paid: &[PaidObject],
) -> Result<bool, String> {
    let cost = definition
        .printed_cost_object()
        .filter(|cost| cost.single_object());
    if paid.len() != usize::from(cost.is_some()) {
        return Ok(false);
    }
    let Some(cost) = cost else {
        return Ok(true);
    };
    if paid.iter().any(|object| paid_by(cost, object) != caster) {
        return Ok(false);
    }
    validate_paid_objects(txn, None, cost, paid, Some(caster), false)?;
    Ok(true)
}

/// CR 701.21a, 701.9a: a permanent's controller pays with it; a card's
/// owner pays with a card from their hand or graveyard.
fn paid_by(cost: &ChosenObjectCost, object: &PaidObject) -> PlayerId {
    match cost.action {
        Sacrifice | Tap | ReturnToHand => object.before.controller,
        _ if object.before.zone == Zone::Battlefield => object.before.controller,
        Discard | Exile { .. } | Reveal => object.before.owner,
    }
}

/// `payer` is None for a spell copy, which keeps the original's payer.
fn validate_paid_objects(
    txn: &RulesTxn,
    source: Option<ObjectId>,
    cost: &ChosenObjectCost,
    chosen: &[PaidObject],
    payer: Option<PlayerId>,
    reserve_source_tap: bool,
) -> Result<(), String> {
    let is_source = |object: &PaidObject| {
        source
            .map(|source| object.before.object == source)
            .ok_or("this invocation has no object source")
    };
    for object in chosen {
        if matches!(
            object.outcome,
            CostOutcome::Tapped {
                contribution: Some(_),
                ..
            }
        ) != cost.minimum_power.is_some()
        {
            return Err("unexpected contribution evidence".into());
        }
        let payer = payer.unwrap_or_else(|| paid_by(cost, object));
        let filter = paid_filter(&cost.filter, object)?;
        if cost.action == Sacrifice {
            // CR 608.2h: the permanent's characteristics just before payment.
            txn.validate_sacrificed_fact(&object.before, &filter)?;
            if cost.another && is_source(object)? {
                return Err("snapshot chosen-object filter invariant".into());
            }
            txn.validate_paid_object(payer, object, cost.action)?;
            continue;
        }
        let facts = triggers::Frozen {
            game: txn,
            facts: &object.before,
            token: txn.is_token_card(object.before.components()),
            commander: None,
            live: true,
        };
        if ((cost.another || reserve_source_tap && cost.action == Tap) && is_source(object)?)
            || !crate::query::matches_pred(&facts, payer, &filter).is_yes()
        {
            return Err("snapshot chosen-object filter invariant".into());
        }
        txn.validate_paid_object(payer, object, cost.action)?;
    }
    Ok(())
}

/// CR 506.4: a paid creature's combat atoms are its recorded attack; the
/// rest of the filter is checked against its last facts. The color it shared
/// with the spell (CR 702.78a) was the spell's as it was paid.
fn paid_filter(filter: &Pred, object: &PaidObject) -> Result<Pred, String> {
    // CR 607.2d: the source, which it was read from, may have been the payment.
    let (combat, rest): (Vec<_>, Vec<_>) = filter
        .without_answers()
        .0
        .iter()
        .filter(|atom| !atom.shares_source_color())
        .cloned()
        .partition(|atom| matches!(atom, Atom::Attacking { defender: None } | Atom::Unblocked));
    if !combat.is_empty() && object.attack.is_none() {
        return Err("snapshot paid attack invariant".into());
    }
    Ok(Pred(rest))
}

fn validate_paid_object(
    txn: &RulesTxn,
    player: PlayerId,
    paid: &PaidObject,
    action: ChosenCostAction,
) -> Result<(), String> {
    let id = paid.before.object;
    let live = txn.state.rules.objects.get(&id.card);
    if txn
        .state
        .rules
        .cards
        .get(&id.card)
        .is_none_or(|c| c.owner != paid.before.owner)
        || live.is_some_and(|o| o.id.incarnation < id.incarnation)
    {
        return Err("snapshot chosen-object payment identity invariant".into());
    }
    if paid.before.phased_out.is_some() {
        return Err("snapshot phased-out chosen-object payment".into());
    }
    txn.validate_fact_identity(&paid.before)?;
    // CR 400.2: every seat knew a public object; a hand card only its lookers.
    if !paid.hidden_origin() && paid.handles.iter().any(Option::is_none) {
        return Err("snapshot chosen-object payment handle invariant".into());
    }
    txn.check_issued_object_handles(id, &paid.handles)?;
    let valid = match (&paid.outcome, action) {
        (CostOutcome::Tapped { later_untapped, .. }, Tap) => {
            paid.before.zone == Zone::Battlefield
                && paid.before.controller == player
                && !paid.before.tapped
                && (live.is_none_or(|o| {
                    o.id != id || (o.zone == Zone::Battlefield && (o.tapped || *later_untapped))
                }))
        }
        // CR 701.20a-b: an owned hand card, still that object or since moved.
        (CostOutcome::Revealed, Reveal) => {
            paid.before.owner == player
                && paid.before.zone == (Zone::Hand { owner: player })
                && match live {
                    Some(o) => {
                        o.id.incarnation > id.incarnation
                            || o.id == id && o.zone == paid.before.zone
                    }
                    None => txn.is_rowless(id),
                }
        }
        (CostOutcome::Moved(movement), Discard | Exile { .. } | ReturnToHand | Sacrifice) => {
            let (from, to) = match action {
                ChosenCostAction::EXILE_FROM_BATTLEFIELD => {
                    return Err("invalid chosen exile origin".into());
                }
                // CR 701.21a: a permanent you control goes to its owner's graveyard.
                Sacrifice => (
                    Zone::Battlefield,
                    Zone::Graveyard {
                        owner: paid.before.owner,
                    },
                ),
                Discard => (
                    Zone::Hand { owner: player },
                    Zone::Graveyard { owner: player },
                ),
                Exile {
                    from: CostCardZone::Hand,
                } => (Zone::Hand { owner: player }, Zone::Exile),
                Exile {
                    from: CostCardZone::Graveyard,
                } => (Zone::Graveyard { owner: player }, Zone::Exile),
                Exile {
                    from: CostCardZone::BattlefieldOrGraveyard,
                } if paid.before.zone == Zone::Battlefield => (Zone::Battlefield, Zone::Exile),
                Exile {
                    from: CostCardZone::BattlefieldOrGraveyard,
                } => (Zone::Graveyard { owner: player }, Zone::Exile),
                // CR 400.3: a permanent you control goes to its owner's hand.
                _ => (
                    Zone::Battlefield,
                    Zone::Hand {
                        owner: paid.before.owner,
                    },
                ),
            };
            (if from == Zone::Battlefield {
                paid.before.controller == player
            } else {
                paid.before.owner == player
            }) && paid.before.zone == from
                && movement.previous == id
                && movement.from == from
                && replacement::paid_move_destination(txn, &paid.before, movement, to)?
                && movement.successor.card == id.card
                && id.incarnation.checked_add(1) == Some(movement.successor.incarnation)
                // CR 731.3: a commander among its cards may have gone alone.
                && match live.filter(|_| movement.components.is_empty()) {
                    Some(o) => {
                        o.id.incarnation > movement.successor.incarnation
                            || (o.id == movement.successor && o.zone == movement.destination)
                    }
                    // A resolving ability can retain its receipt after
                    // its controller and all cards they own have left. A
                    // sacrificed or returned token ceases to exist (CR 111.7).
                    None => {
                        !txn.is_live(player)
                            || !movement.components.is_empty()
                            || from == Zone::Battlefield && txn.is_rowless(id)
                    }
                }
        }
        _ => false,
    };
    if !valid {
        return Err("snapshot chosen-object cost outcome invariant".into());
    }
    Ok(())
}
