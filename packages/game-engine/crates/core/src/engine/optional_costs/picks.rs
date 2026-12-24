//! CR 601.2b, 601.2f: the objects picked while a spell is announced, because
//! how many or which they are sets its price.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use cast::EarlyPick;

/// Where the pick for an option is kept.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PickPlace {
    /// In the row of the announced option.
    Row(usize),
    /// In the cast's own facts: the option that opened its zone is no
    /// announced one.
    Route,
}

/// A cost whose objects are picked early, with those already picked.
pub(in crate::engine) struct PickSlot<'t> {
    place: PickPlace,
    pub option: &'t CastOption,
    pub cost: &'t Things,
    pub picked: Option<&'t EarlyPick>,
}

impl PickSlot<'_> {
    /// The fewest objects that answer it.
    fn least(&self) -> usize {
        self.cost.least_count()
    }

    fn most(&self) -> usize {
        most_count(self.cost)
    }

    pub(in crate::engine) fn same(&self, other: &Self) -> bool {
        self.place == other.place
    }

    fn valid(&self, picked: &EarlyPick) -> bool {
        (self.least()..=self.most()).contains(&picked.objects.len())
            && picked.objects.windows(2).all(|pair| pair[0] < pair[1])
    }
}

/// The most objects that answer `cost`.
fn most_count(cost: &Things) -> usize {
    match cost.n {
        CostN::UpTo(most) => most as usize,
        _ if cost.picked_count() => usize::MAX,
        _ => cost.least_count(),
    }
}

/// CR 601.2b: every early pick of `entry`, those of its announced options
/// first. A copy picks none (CR 707.10).
pub(in crate::engine) fn pick_slots<'t>(
    txn: &'t RulesTxn,
    entry: &'t StackInstance,
) -> Result<Vec<PickSlot<'t>>, String> {
    let Some(cast) = &entry.cast else {
        return Ok(vec![]);
    };
    let slot = |place, option: &'t CastOption, picked| {
        let cost = option.things().filter(|_| option.picks_early())?;
        Some(PickSlot {
            place,
            option,
            cost,
            picked,
        })
    };
    let mut slots = vec![];
    if let Some(rows) = &entry.declaration.options {
        let definition = txn.stack_definition(entry)?;
        for (index, row) in rows.iter().enumerate() {
            let option =
                (row.option.resolve(definition)).ok_or("foreign optional cost selection")?;
            slots.extend(slot(PickPlace::Row(index), option, row.picked.as_ref()));
        }
    }
    let route = casting::opened_graveyard(txn, entry);
    slots.extend(route.and_then(|option| slot(PickPlace::Route, option, cast.picked.as_ref())));
    Ok(slots)
}

/// CR 601.2b: the pick the spell is waiting for, once its options are
/// announced.
pub(in crate::engine) fn open_pick<'t>(
    txn: &'t RulesTxn,
    entry: &'t StackInstance,
) -> Result<Option<PickSlot<'t>>, String> {
    let slots = pick_slots(txn, entry)?;
    let open = slots.into_iter().find(|slot| slot.picked.is_none());
    if open.is_none()
        || entry.declaration.options.is_none() && !txn.optional_cost_declarations(entry)?.is_empty()
    {
        return Ok(None);
    }
    Ok(open)
}

/// CR 601.2b, 601.2h: the pick that is open, among objects that leave the
/// spell's other costs payable; none when there is no such object.
pub(in crate::engine) fn open_pick_decision(
    txn: &RulesTxn,
    entry: &StackInstance,
) -> Result<Option<Decision<Rules>>, String> {
    let slot = open_pick(txn, entry)?.ok_or("no cost is being picked")?;
    let Some((objects, rules)) = SpellPayer::of(txn, entry)?.early(txn, entry, &slot)? else {
        return Ok(None);
    };
    let count = objects.len().min(slot.most());
    let mut decision = txn.pick_objects(
        entry.controller,
        chosen_cost::pick_reason(slot.cost),
        objects,
        count,
    );
    if let Shape::Pick { slots, rules: own } = &mut decision.shape {
        slots[0].min = slot.least() as u32;
        *own = rules;
    }
    Ok(Some(decision))
}

/// CR 601.2f: what `objects`, picked for `option`, take off the price now.
fn picked_reduction(
    txn: &RulesTxn,
    option: &CastOption,
    objects: &[ObjectId],
) -> Result<Quantity, String> {
    let mut total = Quantity::zero();
    let counted = match option.less {
        Some(PaidReduction::Once(_)) => objects.len().min(1),
        _ => objects.len(),
    };
    for &object in &objects[..counted] {
        total.add(&object_reduction(txn, option, object)?);
    }
    Ok(total)
}

/// CR 601.2f, 702.119a, 702.180a: what `object` alone takes off the price. A
/// negative power takes nothing off.
pub(in crate::engine) fn object_reduction(
    txn: &RulesTxn,
    option: &CastOption,
    object: ObjectId,
) -> Result<Quantity, String> {
    let values = || txn.derived_characteristics_with_sources(object, None);
    Ok(match option.less {
        None => Quantity::zero(),
        Some(PaidReduction::Each(less) | PaidReduction::Once(less)) => {
            Quantity::from(i64::from(less))
        }
        Some(PaidReduction::ManaValue) => txn.mana_value_of(object, &values()?),
        Some(PaidReduction::Power) => {
            let power = values()?.power.unwrap_or_default();
            power.max(Quantity::zero())
        }
    })
}

/// CR 601.2f, 702.119a, 702.180a: the most that objects still to pick for
/// `option` could take off the generic mana of `entry`. They are picked, and
/// what they take off is set, before any mana ability of the payment.
pub(in crate::engine) fn most_reduction(
    txn: &RulesTxn,
    entry: &StackInstance,
    option: &CastOption,
) -> Result<Quantity, String> {
    let Some(cost) = option.things().filter(|_| option.less.is_some()) else {
        return Ok(Quantity::zero());
    };
    let objects = SpellPayer::of(txn, entry)?.eligible(txn, cost)?;
    let mut each = (objects.into_iter())
        .map(|object| object_reduction(txn, option, object))
        .collect::<Result<Vec<_>, _>>()?;
    each.sort_unstable_by(|a, b| b.cmp(a));
    let mut most = Quantity::zero();
    let counted = match option.less {
        Some(PaidReduction::Once(_)) => 1,
        _ => most_count(cost),
    };
    for less in each.iter().take(counted) {
        most.add(less);
    }
    Ok(most)
}

/// CR 605.3a, 702.180a: whether mana abilities used before the cast could
/// raise what objects take off for `option`: one could have more power, or a
/// bestowed Aura become a creature as what it enchants leaves (CR 702.103f).
pub(in crate::engine) fn reduction_may_rise(
    txn: &RulesTxn,
    entry: &StackInstance,
    option: &CastOption,
) -> Result<bool, String> {
    let Some(cost) = option.things().filter(|_| option.less.is_some()) else {
        return Ok(false);
    };
    let player = entry.controller;
    let mut permanents = (txn.state.rules.objects.values()).filter(|o| o.present_on_battlefield());
    if permanents.any(|object| object.bestowed && object.controller == player) {
        return Ok(true);
    }
    let creatures = SpellPayer::of(txn, entry)?.eligible(txn, cost)?;
    Ok(option.less == Some(PaidReduction::Power)
        && !creatures.is_empty()
        && chosen_cost::power_may_rise(txn, player, &creatures)?)
}

/// CR 601.2h, 800.4a: whether each object picked for `slot` can still pay.
fn payable(txn: &RulesTxn, entry: &StackInstance, slot: &PickSlot<'_>) -> Result<bool, String> {
    let Some(picked) = slot.picked else {
        return Ok(true);
    };
    let (player, source) = (entry.controller, entry.source_id()?);
    let eligible = txn.eligible_cost_objects(player, source, slot.cost, false)?;
    Ok(chosen_cost::valid_selection(&picked.objects, &eligible))
}

fn set_pick(txn: &mut RulesTxn, place: PickPlace, pick: Option<EarlyPick>) -> Result<(), String> {
    let entry = txn.rules_mut().stack.last_mut();
    let kept = entry.and_then(|entry| match place {
        PickPlace::Row(row) => {
            let row = entry.declaration.options.as_mut()?.get_mut(row)?;
            Some(&mut row.picked)
        }
        PickPlace::Route => Some(&mut entry.cast.as_mut()?.picked),
    });
    *kept.ok_or("missing picked cost")? = pick;
    Ok(())
}

pub(super) fn bind_open_pick(txn: &mut RulesTxn, cast: Casting) -> Result<(), String> {
    let input = txn.rules_mut().pending.take();
    let slot = open_pick(txn, txn.top()?)?.ok_or("no cost is being picked")?;
    let mut objects = match input {
        Some(input) => input.objects()?,
        None if slot.least() == 0 => vec![],
        None => {
            return chosen_cost::reverse_unpayable_choice(txn, cast, "additional cost not payable");
        }
    };
    objects.sort_unstable();
    let less = picked_reduction(txn, slot.option, &objects)?;
    set_pick(txn, slot.place, Some(EarlyPick { objects, less }))?;
    txn.rules_mut().frame = txn.spell_announcement_frame(cast)?;
    Ok(())
}

/// CR 601.2b, 800.4a: a player who left can have taken a picked object along,
/// or what gave it its value. Returns `cast` if it has to be reversed: once
/// its price is locked it can't be paid. Before that the pick is made again,
/// with all that is announced after it, or its value read again. An open
/// question about the options is asked again from those that remain.
pub(in crate::engine) fn revise_after_departure(
    txn: &mut RulesTxn,
    cast: Casting,
) -> Result<Option<Casting>, String> {
    let entry = txn.top()?;
    let locked = entry.payment.lock.is_some();
    let mut revised = vec![];
    let mut lost = false;
    for slot in pick_slots(txn, entry)? {
        let Some(picked) = slot.picked else { continue };
        if !payable(txn, entry, &slot)? {
            lost = true;
            revised.push((slot.place, None));
        } else if !locked {
            let less = picked_reduction(txn, slot.option, &picked.objects)?;
            let objects = picked.objects.clone();
            revised.push((slot.place, Some(EarlyPick { objects, less })));
        }
    }
    if lost && locked {
        return Ok(Some(cast));
    }
    for (place, pick) in revised {
        set_pick(txn, place, pick)?;
    }
    let options = matches!(txn.state.rules.frame, Frame::AdditionalCosts { .. })
        && cast.origin.is_spell()
        && txn.state.rules.pending.is_none();
    if lost {
        let entry = (txn.rules_mut().stack.last_mut()).ok_or("missing announced spell")?;
        entry.unannounce_after_options();
    }
    if lost || options {
        let frame = txn.spell_announcement_frame(cast)?;
        let rules = txn.rules_mut();
        rules.frame = frame;
        rules.pending = None;
    }
    Ok(None)
}

/// CR 601.2b: each early pick has as many objects as its cost takes and no
/// other option has any.
pub(super) fn validate_picks(txn: &RulesTxn, entry: &StackInstance) -> Result<(), String> {
    let slots = pick_slots(txn, entry)?;
    let kept = entry.declaration.chosen().iter().map(|row| &row.picked);
    let kept = kept.chain(entry.cast.iter().map(|cast| &cast.picked));
    let picked = || slots.iter().filter_map(|slot| Some((slot, slot.picked?)));
    if kept.flatten().count() != picked().count()
        || !picked().all(|(slot, picked)| slot.valid(picked))
    {
        return Err("optional cost pick invariant".into());
    }
    let stopped = entry.payment.paid.is_none()
        && matches!(
            txn.state.rules.frame,
            Frame::Fault { .. } | Frame::Finished { .. }
        );
    if entry.payment.lock.is_none() && entry.payment.paid.is_none() && !stopped {
        for (slot, picked) in picked() {
            if picked.less != picked_reduction(txn, slot.option, &picked.objects)? {
                return Err("optional cost pick value invariant".into());
            }
        }
    }
    let asked = matches!(&txn.state.rules.frame,
        Frame::AdditionalCosts { cast } if cast.stack_id == entry.id);
    let picking = asked
        && (entry.declaration.options.is_some()
            || txn.optional_cost_declarations(entry)?.is_empty());
    if open_pick(txn, entry)?.is_some() != picking && !stopped {
        return Err("optional cost pick is missing".into());
    }
    Ok(())
}
