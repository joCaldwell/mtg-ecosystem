//! Interactive chosen-object and counter-cost selection frames, offers, and stepping.
use super::{
    ChoosingTerm, activation_label, add_settled, choosing, counter_term_choices,
    counter_term_recipient, picks_payable, rivals, take_all, total_choices,
};
use crate::engine::payment::PaymentBinding;
use crate::engine::{
    Act, Candidate, Casting, CostChoiceAction, Decision, Frame, JointRule, LockedTerm, ObjectId,
    PlayerId, Quantity, Reason, Rules, RulesTxn, Shape, Slot, SlotRole, Things, optional_costs,
};
use Act::Sacrifice;
use mtg_contracts::kir::{CounterKind, Stat};
use mtg_contracts::{CostN, CostTerm, KeywordAbility};

impl RulesTxn {
    #[inline]
    pub(in crate::engine) fn chosen_cost_frame(cast: Casting) -> Frame {
        chosen_cost_frame(cast)
    }

    /// CR 601.2h: the term whose objects are being picked now.
    #[inline]
    pub(in crate::engine) fn asked_term(&self) -> Result<LockedTerm, String> {
        asked_term(self)
    }

    #[inline]
    pub(in crate::engine) fn chosen_cost_request(
        &self,
        counter_source: Option<ObjectId>,
    ) -> Result<Option<Decision<Rules>>, String> {
        chosen_cost_request(self, counter_source)
    }

    #[inline]
    pub(in crate::engine) fn chosen_cost_step(
        &mut self,
        cast: Casting,
        counter_source: Option<ObjectId>,
    ) -> Result<(), String> {
        chosen_cost_step(self, cast, counter_source)
    }

    #[inline]
    pub(in crate::engine) fn revalidate_chosen_cost_departure(&mut self) -> Result<(), String> {
        revalidate_chosen_cost_departure(self)
    }
}

/// CR 601.2h: ask which objects pay the next cost, or pay all of them once
/// each has its own.
pub(in crate::engine) fn pay_chosen_costs(
    txn: &mut RulesTxn,
    mut cast: Casting,
    counter: Option<CounterKind>,
) -> Result<(), String> {
    let entry = txn.top()?;
    let terms = choosing(txn, entry)?;
    add_settled(&mut cast.picks, &terms);
    if cast.picks.len() == terms.len() {
        let mut selected = std::mem::take(&mut cast.picks);
        take_all(txn, entry, &mut selected)?;
        return txn.payment_step_with_objects(cast, &PaymentBinding { selected, counter });
    }
    let terms: Vec<_> = terms.into_iter().map(|(term, _)| term).collect();
    let asked = &terms[..cast.picks.len()];
    if !picks_payable(txn, entry, asked, &cast.picks, None)? {
        return reverse_unpayable_choice(txn, cast, "chosen-object cost no longer payable");
    }
    // Its source is what the next cost names; only the kind may be asked.
    if (terms.get(cast.picks.len())).is_some_and(CostTerm::counters_on_source) {
        let source = entry.source_id()?;
        return take_counter_from(txn, cast, source);
    }
    txn.rules_mut().frame = RulesTxn::chosen_cost_frame(cast);
    Ok(())
}

/// CR 122.1, 601.2h: a counter of any kind comes off `object`; which kind is
/// asked when it has several.
fn take_counter_from(
    txn: &mut RulesTxn,
    mut cast: Casting,
    object: ObjectId,
) -> Result<(), String> {
    let kinds: Vec<_> = txn.current(object)?.counter_kinds().collect();
    let only = match kinds.as_slice() {
        [] => return reverse_unpayable_choice(txn, cast, "counter cost no longer payable"),
        [only] => only.clone(),
        _ => {
            txn.rules_mut().frame = Frame::ChosenObjectCost {
                cast,
                counter_source: Some(object),
            };
            return Ok(());
        }
    };
    cast.picks.push(vec![object]);
    pay_chosen_costs(txn, cast, Some(only))
}

/// The question that asks for the objects of a cost.
pub(in crate::engine) fn pick_reason(cost: &Things) -> Reason<Rules> {
    match cost.act {
        Sacrifice => Reason::SacrificeCost,
        _ => Reason::ChosenObjectCost {
            action: cost.into(),
        },
    }
}

fn asked_term(txn: &RulesTxn) -> Result<LockedTerm, String> {
    if let Frame::AdditionalCosts { .. } = &txn.state.rules.frame {
        let slot = optional_costs::open_pick(txn, txn.top()?)?.ok_or("no open pick")?;
        return Ok(CostTerm::Things(slot.cost.clone()));
    }
    let Frame::ChosenObjectCost { cast, .. } = &txn.state.rules.frame else {
        return Err("no chosen-object cost is being paid".into());
    };
    (txn.choosing_terms(txn.top()?)?.into_iter())
        .nth(cast.picks.len())
        .ok_or_else(|| "missing chosen-object cost".into())
}

fn chosen_cost_frame(cast: Casting) -> Frame {
    Frame::ChosenObjectCost {
        cast,
        counter_source: None,
    }
}

/// CR 601.2h, 122.1: after selecting the permanent, only distinct kinds
/// require another decision. Rebuild this same offer for a saved counter source.
fn counter_cost_request(
    txn: &RulesTxn,
    (player, source): (PlayerId, Option<ObjectId>),
    term: &LockedTerm,
    counter_source: Option<ObjectId>,
) -> Result<Option<Decision<Rules>>, String> {
    if let Some(object) = counter_source
        && matches!(
            term,
            CostTerm::Counters {
                kind: mtg_contracts::kir::CounterPick::Any,
                ..
            }
        )
        && counter_term_recipient(txn, player, object, term, None, source)
    {
        let candidates: Vec<_> = txn
            .current(object)?
            .counter_kinds()
            .map(|counter| Candidate::CounterKind { counter })
            .collect();
        return Ok((candidates.len() > 1).then(|| {
            txn.pick(
                player,
                Reason::ChooseValue {
                    kind: mtg_view::ChooseValueKind::CounterKind,
                },
                candidates,
                1,
                1,
            )
        }));
    }
    if counter_source.is_some() {
        return Ok(None);
    }
    let eligible = counter_term_choices(txn, player, term, source);
    let CostTerm::Counters {
        put,
        kind,
        n: CostN::Is(n),
        ..
    } = term
    else {
        return Err("counter cost term".into());
    };
    let action = match put {
        true => CostChoiceAction::PlaceCounters {
            counter: kind.named().cloned().ok_or("counters of no kind")?,
            amount: n.clone(),
        },
        false => CostChoiceAction::RemoveCounters {
            counter: kind.named().cloned(),
            amount: n.clone(),
        },
    };
    Ok((!eligible.is_empty())
        .then(|| txn.pick_objects(player, Reason::ChosenObjectCost { action }, eligible, 1)))
}

/// CR 601.2h: whether different objects can cover every group, each with the
/// objects it takes and how many it needs. By Hall's theorem, that is when no
/// set of groups needs more than its objects.
pub(in crate::engine) fn coverable(groups: &[(Vec<ObjectId>, usize)]) -> bool {
    super::payable::reservations(groups).all(|limit| limit.is_some())
}

pub(in crate::engine) struct Choices {
    pub objects: Vec<ObjectId>,
    later: Vec<(Vec<ObjectId>, usize)>,
}

/// CR 601.2h: the objects that may be picked for the choosing term `terms`
/// has at `picks.len()`, after `picks` were made for the ones before it: each
/// can be part of an answer that leaves the later costs payable.
pub(in crate::engine) fn open_choices(
    txn: &RulesTxn,
    (player, source): (PlayerId, Option<ObjectId>),
    reserved: bool,
    terms: &[ChoosingTerm],
    picks: &[Vec<ObjectId>],
) -> Result<Choices, String> {
    let cost = (terms.get(picks.len()).and_then(|(term, _)| term.things()))
        .ok_or("missing chosen-object cost")?;
    let eligible = |cost: &Things| {
        let mut eligible = txn.eligible_cost_objects(player, source, cost, reserved)?;
        for ((term, _), picked) in terms.iter().zip(picks) {
            if term.things().is_some_and(|prior| rivals(prior, cost)) {
                eligible.retain(|id| !picked.contains(id));
            }
        }
        Ok::<_, String>(eligible)
    };
    let mut choices = eligible(cost)?;
    let mut later = vec![];
    for (index, (term, settled)) in terms.iter().enumerate() {
        let Some(rival) = term.things().filter(|later| rivals(cost, later)) else {
            continue;
        };
        match settled {
            _ if index < picks.len() && !rival.random || index == picks.len() => {}
            Some(picked) if !picked.is_empty() => later.push((picked.clone(), picked.len())),
            _ => later.push((eligible(rival)?, rival.least_count())),
        }
    }
    if !later.is_empty() {
        let own = choices.clone();
        choices.retain(|id| {
            let without =
                |group: &[ObjectId]| group.iter().copied().filter(|other| other != id).collect();
            let mut groups = vec![(without(&own), cost.least_count().saturating_sub(1))];
            groups.extend(later.iter().map(|(group, count)| (without(group), *count)));
            coverable(&groups)
        });
    }
    Ok(Choices {
        objects: choices,
        later,
    })
}

/// CR 601.2h, 702.122a: any number of `eligible` that reach the least total;
/// none when they can't.
pub(in crate::engine) fn total_pick(
    txn: &RulesTxn,
    (player, reason): (PlayerId, Reason<Rules>),
    eligible: Choices,
    total: (Stat, u32),
    label: Option<KeywordAbility>,
) -> Result<Option<Decision<Rules>>, String> {
    Ok(
        total_offer(txn, &eligible.objects, total, label, &eligible.later)?.map(
            |(objects, shape)| {
                txn.decision(
                    player,
                    reason,
                    objects
                        .into_iter()
                        .map(|object| Candidate::Object { object })
                        .collect(),
                    shape,
                )
            },
        ),
    )
}

type TotalOffer = (Vec<ObjectId>, Shape<Rules>);

/// Use the same joint constraints when offering the cost and when paying it.
pub(super) fn total_offer(
    txn: &RulesTxn,
    eligible: &[ObjectId],
    total: (Stat, u32),
    label: Option<KeywordAbility>,
    later: &[(Vec<ObjectId>, usize)],
) -> Result<Option<TotalOffer>, String> {
    let Some(limits) = super::payable::reservations(later).collect::<Option<Vec<_>>>() else {
        return Ok(None);
    };
    let choices = total_choices(txn, eligible, total, label)?;
    if choices.is_empty() {
        return Ok(None);
    }
    let (objects, weights): (Vec<_>, Vec<_>) = choices.into_iter().unzip();
    // A shared pool covering the whole offer only needs a slot bound.
    let count = u32::try_from(objects.len()).map_err(|_| "too many choices")?;
    let mut max = objects.len();
    let mut partial = limits;
    partial.retain(|(pool, spare)| {
        if objects.iter().all(|id| pool.contains(id)) {
            max = max.min(*spare);
            false
        } else {
            true
        }
    });
    if max == 0 {
        return Ok(None);
    }
    let max = u32::try_from(max).map_err(|_| "too many choices")?;
    let slots = vec![Slot {
        role: SlotRole::Choice,
        subject: None,
        allowed: (0..count).collect(),
        min: 1,
        max,
        repeat: false,
    }];
    let mut rules = vec![JointRule::WeightAtLeast {
        weights,
        min: Quantity::from(i64::from(total.1)),
    }];
    rules.extend(super::payable::reservation_rules(&objects, &partial));
    if !later.is_empty() && !mtg_view::pick_feasible(&slots, &rules, &mut [vec![]], 0) {
        return Ok(None);
    }
    Ok(Some((objects, Shape::Pick { slots, rules })))
}

fn chosen_cost_request(
    txn: &RulesTxn,
    counter_source: Option<ObjectId>,
) -> Result<Option<Decision<Rules>>, String> {
    let Frame::ChosenObjectCost { cast, .. } = &txn.state.rules.frame else {
        return Err("no chosen-object cost is being paid".into());
    };
    let entry = txn.top()?;
    let player = entry.controller;
    let terms = choosing(txn, entry)?;
    let (term, _) = terms
        .get(cast.picks.len())
        .ok_or("missing chosen-object cost")?;
    let Some(cost) = term.things() else {
        return counter_cost_request(txn, (player, entry.source), term, counter_source);
    };
    let eligible = open_choices(
        txn,
        (player, entry.source),
        txn.chosen_tap_reservation(entry),
        &terms,
        &cast.picks,
    )?;
    let reason = pick_reason(cost);
    if let Some(total) = cost.total() {
        let label = activation_label(txn)?;
        return total_pick(txn, (player, reason), eligible, total, label);
    }
    let eligible = eligible.objects;
    let count = cost.locked_count()? as usize;
    Ok((eligible.len() >= count).then(|| txn.pick_objects(player, reason, eligible, count)))
}

fn chosen_cost_step(
    txn: &mut RulesTxn,
    mut cast: Casting,
    counter_source: Option<ObjectId>,
) -> Result<(), String> {
    // With no possible offer the engine advances without an answer.
    let Some(pending) = txn.rules_mut().pending.take() else {
        return reverse_unpayable_choice(txn, cast, "chosen-object cost no longer payable");
    };
    let terms = txn.choosing_terms(txn.top()?)?;
    let term = terms
        .get(cast.picks.len())
        .ok_or("missing chosen-object cost")?;
    let mut counter = None;
    if term.things().is_some() {
        let mut selected = pending.objects()?;
        selected.sort_unstable();
        cast.picks.push(selected);
    } else {
        let object = match (pending.one()?, term) {
            (
                Candidate::Object { object },
                CostTerm::Counters {
                    kind: mtg_contracts::kir::CounterPick::Any,
                    ..
                },
            ) => {
                let object = *object;
                return take_counter_from(txn, cast, object);
            }
            (Candidate::Object { object }, _) => *object,
            (Candidate::CounterKind { counter: kind }, _) => {
                counter = Some(kind.clone());
                counter_source.ok_or("missing counter source")?
            }
            _ => return Err("unexpected counter cost selection".into()),
        };
        cast.picks.push(vec![object]);
    }
    pay_chosen_costs(txn, cast, counter)
}

pub(in crate::engine) fn reverse_unpayable_choice(
    txn: &mut RulesTxn,
    cast: Casting,
    reason: &str,
) -> Result<(), String> {
    let undo = cast.undo_mana;
    let resumes = cast.resume.is_some();
    txn.reverse_cast(cast, reason, undo)?;
    if !resumes {
        txn.stabilize()?;
    }
    Ok(())
}

fn revalidate_chosen_cost_departure(txn: &mut RulesTxn) -> Result<(), String> {
    let Frame::ChosenObjectCost {
        cast,
        counter_source,
    } = &txn.state.rules.frame
    else {
        return Ok(());
    };
    let entry = txn.top()?;
    // CR 800.4a: an object already picked may have left with its owner.
    let terms = txn.choosing_terms(entry)?;
    let mut settled = vec![];
    add_settled(&mut settled, &choosing(txn, entry)?);
    let picked = picks_payable(txn, entry, &terms[..cast.picks.len()], &cast.picks, None)?;
    if !picked || counter_source.is_some() && txn.chosen_cost_request(*counter_source)?.is_none() {
        let mut cast = cast.clone();
        if !picked {
            cast.picks = settled;
        }
        let rules = txn.rules_mut();
        rules.frame = RulesTxn::chosen_cost_frame(cast);
        rules.pending = None;
    }
    Ok(())
}
