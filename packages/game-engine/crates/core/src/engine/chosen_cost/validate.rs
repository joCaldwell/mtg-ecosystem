//! Snapshot validation for chosen-cost frames, paid objects, and copied payments.
use super::counters::Taken;
use super::{CostOutcome, PaidObject, contribution, picks_payable};
use crate::engine::targets;
use crate::engine::{
    Act, CardKind, Casting, CostCardZone, Definition, KeywordAbility, ObjectId, PlayerId, Quantity,
    RulesTxn, StackInstance, Things, Zone, replacement, triggers,
};
use Act::{Behold, Discard, Exert, Exile, Return, Reveal, Sacrifice, Tap, Untap};
use mtg_contracts::KeywordList;
use mtg_contracts::kir::{Atom, Pred, Stat};

impl RulesTxn {
    #[inline]
    pub(in crate::engine) fn validate_chosen_cost_frame(
        &self,
        entry: &StackInstance,
        cast: &Casting,
        taken: &[Taken],
    ) -> Result<(), String> {
        validate_chosen_cost_frame(self, entry, cast, taken)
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
        action: Act,
    ) -> Result<(), String> {
        validate_paid_object(self, player, paid, action)
    }
}

fn validate_chosen_cost_frame(
    txn: &RulesTxn,
    entry: &StackInstance,
    cast: &Casting,
    taken: &[Taken],
) -> Result<(), String> {
    let terms = txn.choosing_terms(entry)?;
    let (Some(term), Some(settled)) = (terms.get(cast.picks.len()), terms.get(..cast.picks.len()))
    else {
        return Err("snapshot lacks chosen-object cost".into());
    };
    if !picks_payable(txn, entry, settled, &cast.picks, &[])? {
        return Err("snapshot chosen-object picks invariant".into());
    }
    let spending = cast
        .spending
        .as_ref()
        .ok_or("snapshot lacks chosen-cost mana selection")?;
    txn.validate_announced_allocation(entry, &txn.mana_due(entry, cast)?, spending)?;
    if !taken.is_empty() && (!term.takes_counters() || txn.chosen_cost_request(taken)?.is_none())
        || (entry.kind.activated().is_some()
            && txn.entry_activated(entry)?.cost().mana.is_none()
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
    if groups.is_empty() {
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
        let payable = if let Some((stat, least)) = cost.total() {
            if stat == Stat::Power && entry.kind.activated().is_some() {
                contribution::validate_receipt(txn, entry, least, chosen)?
            } else {
                let mut total = Quantity::zero();
                (chosen.iter()).for_each(|paid| total.add(&txn.stat_of(&paid.before, stat)));
                total >= Quantity::from(i64::from(least))
            }
        } else {
            (cost.takes_all() || u32::try_from(chosen.len()) == Ok(cost.locked_count()?))
                && chosen
                    .windows(2)
                    .all(|w| w[0].before.object.card < w[1].before.object.card)
                && match cost.compared() {
                    Some(together) => {
                        targets::facts_compare(txn, together, chosen.iter().map(|one| &one.before))?
                    }
                    None => true,
                }
        };
        if !payable {
            return Err("snapshot chosen-object cost count or order invariant".into());
        }
        validate_paid_objects(txn, entry.source, &cost, chosen, payer, reserve_source_tap)?;
    }
    Ok(())
}

/// CR 707.10: a copy announcement carries what the original's printed costs
/// took, paid by the original's caster.
fn valid_copied_payment(
    txn: &RulesTxn,
    definition: &Definition,
    caster: PlayerId,
    paid: &[PaidObject],
) -> Result<bool, String> {
    if paid.iter().any(|object| paid_by(object) != caster) {
        return Ok(false);
    }
    let mut rest = paid;
    for (group, cost) in (0..).zip(definition.required_objects()) {
        let (mine, later) = rest.split_at(rest.partition_point(|row| row.group <= group));
        if mine.iter().any(|row| row.group != group) || cost.single() && mine.len() != 1 {
            return Ok(false);
        }
        validate_paid_objects(txn, None, cost, mine, Some(caster), false)?;
        rest = later;
    }
    if !rest.is_empty() {
        return Ok(false);
    }
    Ok(true)
}

/// CR 701.21a, 701.9a: a permanent's controller pays with it; a card's
/// owner pays with a card from their hand or graveyard.
fn paid_by(object: &PaidObject) -> PlayerId {
    match object.before.zone {
        Zone::Battlefield => object.before.controller,
        _ => object.before.owner,
    }
}

/// `payer` is None for a spell copy, which keeps the original's payer.
fn validate_paid_objects(
    txn: &RulesTxn,
    source: Option<ObjectId>,
    cost: &Things,
    chosen: &[PaidObject],
    payer: Option<PlayerId>,
    reserve_source_tap: bool,
) -> Result<(), String> {
    // CR 707.10: a copy has no source of its own to compare.
    let is_source = |object: &PaidObject| Some(object.before.object) == source;
    for object in chosen {
        if matches!(
            object.outcome,
            CostOutcome::Tapped {
                contribution: Some(_),
                ..
            }
        ) && !(cost.act == Tap && cost.total().is_some())
        {
            return Err("unexpected contribution evidence".into());
        }
        let payer = payer.unwrap_or_else(|| paid_by(object));
        let facts = triggers::Frozen {
            mana_value: None,
            game: txn,
            facts: &object.before,
            token: txn.is_token_card(object.before.components()),
            commander: None,
            live: true,
        };
        let mut fits = false;
        for part in &cost.any_of {
            let own = part.excludes_source() || reserve_source_tap && cost.act == Tap;
            let filter = paid_filter(&part.filter, object)?;
            fits |= !(own && is_source(object))
                && zone_holds(part.zone, object.before.zone, payer)
                && match cost.act {
                    // CR 608.2h: its characteristics just before payment.
                    Sacrifice => (txn.validate_sacrificed_fact(&object.before, &filter)).is_ok(),
                    _ => crate::query::matches_pred(&facts, payer, &filter).is_yes(),
                };
        }
        if !fits {
            return Err("snapshot chosen-object filter invariant".into());
        }
        txn.validate_paid_object(payer, object, cost.act)?;
    }
    Ok(())
}

fn zone_holds(zone: CostCardZone, at: Zone, payer: PlayerId) -> bool {
    let graveyard = at == Zone::Graveyard { owner: payer };
    match zone {
        CostCardZone::Battlefield => at == Zone::Battlefield,
        CostCardZone::BattlefieldOrGraveyard => at == Zone::Battlefield || graveyard,
        CostCardZone::Graveyard => graveyard,
        CostCardZone::AnyGraveyard => matches!(at, Zone::Graveyard { .. }),
        CostCardZone::Hand => matches!(at, Zone::Hand { .. }),
    }
}

/// CR 506.4: a paid creature's combat atoms are its recorded attack; the
/// rest of the filter is checked against its last facts. What another object
/// answered was asked as it was paid: that object may have changed since.
fn paid_filter(filter: &Pred, object: &PaidObject) -> Result<Pred, String> {
    // CR 607.2d: the source, which it was read from, may have been the payment.
    let (combat, rest): (Vec<_>, Vec<_>) = filter
        .of_itself()
        .0
        .into_iter()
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
    action: Act,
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
    let everyone = |handles: &mtg_view::Seats<_>| handles.iter().all(Option::is_some);
    if !paid.hidden_origin() && !paid.handles.as_ref().is_some_and(everyone) {
        return Err("snapshot chosen-object payment handle invariant".into());
    }
    if let Some(handles) = &paid.handles {
        txn.check_issued_object_handles(id, handles)?;
    }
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
        (CostOutcome::Stayed, Untap | Exert | Behold) => {
            paid.before.zone == Zone::Battlefield
                && paid.before.controller == player
                && (action != Untap || paid.before.tapped)
        }
        (CostOutcome::Revealed, Reveal | Behold) => {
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
        (CostOutcome::Moved(movement), Discard | Exile | Return | Sacrifice) => {
            let (from, to) = match action {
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
                // Where the cost takes it from was checked with its filter.
                Exile => (paid.before.zone, Zone::Exile),
                // CR 400.3: a permanent you control goes to its owner's hand.
                _ => (
                    Zone::Battlefield,
                    Zone::Hand {
                        owner: paid.before.owner,
                    },
                ),
            };
            (match from {
                Zone::Battlefield => paid.before.controller == player,
                // Whose graveyard it was in was checked with its filter.
                Zone::Graveyard { .. } => true,
                _ => paid.before.owner == player,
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
                            || !txn.is_live(paid.before.owner)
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
