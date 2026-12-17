//! P6.9 finite sacrifice programs. Pinned CR 118.8, 601.2c/h, 602.2b,
//! 603.2c/10a, 608.2h, 700.4, 701.21a, 101.4, 800.4a and 509.1b.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use mtg_contracts::kir::Pred;
impl RulesTxn {
    #[inline]
    pub(crate) fn sacrifice_candidates(&self, player: PlayerId, filter: &Pred) -> Vec<ObjectId> {
        sacrifice_candidates(self, player, filter)
    }

    /// CR 109.1, 701.21a: the permanents `player` could sacrifice for a
    /// cost, excluding `source` when the cost says "another".
    #[inline]
    pub(crate) fn sacrifice_cost_candidates(
        &self,
        player: PlayerId,
        filter: &Pred,
        another_than: Option<ObjectId>,
    ) -> Vec<ObjectId> {
        sacrifice_cost_candidates(self, player, filter, another_than)
    }

    #[inline]
    pub(super) fn invocation_sacrifice(
        &self,
        entry: &StackInstance,
    ) -> Option<(Pred, u32, Option<ObjectId>)> {
        invocation_sacrifice(self, entry)
    }

    #[inline]
    pub(super) fn sacrifice_payable(&self, stack: &StackInstance, cast: &Casting) -> bool {
        sacrifice_payable(self, stack, cast)
    }

    #[inline]
    pub(super) fn sacrifice_request(&self) -> Result<Option<Decision<Rules>>, String> {
        sacrifice_request(self)
    }

    #[inline]
    pub(super) fn sacrifice_step(&mut self, frame: Frame) -> Result<(), String> {
        sacrifice_step(self, frame)
    }
}

fn sacrifice_candidates(txn: &RulesTxn, player: PlayerId, filter: &Pred) -> Vec<ObjectId> {
    txn.state
        .rules
        .objects
        .values()
        .filter(|o| {
            let facts = txn.object_facts(o);
            crate::query::is_controlled_permanent(&facts, player)
                && crate::query::matches_battlefield_pred(&facts, player, filter).is_yes()
        })
        .map(|o| o.id)
        .collect()
}
fn sacrifice_cost_candidates(
    txn: &RulesTxn,
    player: PlayerId,
    filter: &Pred,
    another_than: Option<ObjectId>,
) -> Vec<ObjectId> {
    let mut candidates = txn.sacrifice_candidates(player, filter);
    if let Some(source) = another_than {
        candidates.retain(|id| id.card != source.card);
    }
    candidates
}
fn invocation_sacrifice(
    txn: &RulesTxn,
    entry: &StackInstance,
) -> Option<(Pred, u32, Option<ObjectId>)> {
    match entry.kind {
        StackKind::Spell => {
            txn.spell_cost_terms(entry)
                .ok()?
                .into_iter()
                .find_map(|term| match term {
                    CostTerm::Object {
                        cost: ObjectCost::Chosen(cost),
                    } if cost.action == ChosenCostAction::Sacrifice => {
                        let count = cost.fixed_count()?;
                        Some((cost.filter, count, None))
                    }
                    _ => None,
                })
        }
        // CR 601.2f: an X count sacrifices the announced X.
        StackKind::Activated { .. } => txn
            .locked_activation_chosen(entry)
            .ok()?
            .filter(|cost| cost.action == ChosenCostAction::Sacrifice)
            .and_then(|cost| {
                Some((
                    cost.filter.clone(),
                    cost.fixed_count()?,
                    entry.source.filter(|_| cost.another),
                ))
            }),
        _ => None,
    }
}
fn sacrifice_payable(txn: &RulesTxn, stack: &StackInstance, cast: &Casting) -> bool {
    let Some((filter, count, another_than)) = txn.invocation_sacrifice(stack) else {
        return cast.sacrifices.is_empty();
    };
    let eligible = txn.sacrifice_cost_candidates(stack.controller, &filter, another_than);
    u32::try_from(cast.sacrifices.len()) == Ok(count)
        && chosen_cost::valid_selection_prefix(&cast.sacrifices, &eligible)
}
fn sacrifice_request(txn: &RulesTxn) -> Result<Option<Decision<Rules>>, String> {
    if !matches!(txn.state.rules.frame, Frame::SacrificeCost { .. }) {
        return Ok(None);
    }
    let stack = txn.top()?;
    let (filter, count, another_than) = txn
        .invocation_sacrifice(stack)
        .ok_or("missing sacrifice cost")?;
    let choices = txn.sacrifice_cost_candidates(stack.controller, &filter, another_than);
    Ok((choices.len() >= count as usize).then(|| {
        txn.pick_objects(
            stack.controller,
            Reason::SacrificeCost,
            choices,
            count as usize,
        )
    }))
}
fn sacrifice_step(txn: &mut RulesTxn, frame: Frame) -> Result<(), String> {
    let Frame::SacrificeCost { mut cast } = frame else {
        return Err("sacrifice frame invariant".into());
    };
    let Some(input) = txn.rules_mut().pending.take() else {
        let undo = cast.undo_mana;
        return txn.reverse_cast(cast, "sacrifice no longer payable", undo);
    };
    cast.sacrifices = input.objects()?;
    cast.sacrifices.sort_unstable();
    txn.payment_step(cast)
}

impl RulesTxn {
    #[inline]
    pub(super) fn validate_sacrificed_fact(
        &self,
        fact: &ObjectBefore,
        filter: &Pred,
    ) -> Result<(), String> {
        validate_sacrificed_fact(self, fact, filter)
    }

    #[inline]
    pub(super) fn validate_sacrifice_state(&self) -> Result<(), String> {
        validate_sacrifice_state(self)
    }
}

fn validate_sacrificed_fact(
    txn: &RulesTxn,
    fact: &ObjectBefore,
    filter: &Pred,
) -> Result<(), String> {
    if fact.zone != Zone::Battlefield
        || fact.phased_out.is_some()
        || txn
            .state
            .rules
            .cards
            .get(&fact.object.card)
            .is_none_or(|card| card.owner != fact.owner)
    {
        return Err("snapshot sacrificed cost facts invariant".into());
    }
    txn.validate_fact_identity(fact)?;
    // CR 608.2h: read the permanent's characteristics just before
    // payment moved it. Token identity survives in the registry.
    let frozen = txn.frozen_event_fact(fact);
    if !crate::query::matches_battlefield_pred(&frozen, fact.controller, filter).is_yes() {
        return Err("snapshot sacrificed cost predicate invariant".into());
    }
    Ok(())
}
/// Paid sacrifices are validated with every chosen-object payment.
fn validate_sacrifice_state(txn: &RulesTxn) -> Result<(), String> {
    if let Frame::SacrificeCost { cast } = &txn.state.rules.frame
        && (txn.invocation_sacrifice(txn.top()?).is_none() || cast.spending.is_none())
    {
        return Err("snapshot sacrifice cost frame invariant".into());
    }
    Ok(())
}
