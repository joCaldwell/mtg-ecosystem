//! CR 118.3, 601.2b, 601.2h: whether a spell's costs can all be paid, each
//! with objects of its own.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;

/// The player paying for a spell, and what every cast of it from there gives
/// up, whatever else is announced.
#[derive(Clone)]
pub(in crate::engine) struct SpellPayer {
    player: PlayerId,
    spell: ObjectId,
    owed: Vec<ChosenObjectCost>,
}

impl SpellPayer {
    /// `route`: what the zone it is cast from takes (CR 702.133a, 702.138a).
    pub(in crate::engine) fn new(
        player: PlayerId,
        spell: ObjectId,
        definition: &Definition,
        route: &[CostTerm],
    ) -> Self {
        let owed = (definition.required_objects())
            .chain(route.iter().filter_map(CostTerm::chosen_object))
            .cloned()
            .collect();
        Self {
            player,
            spell,
            owed,
        }
    }

    /// The payer of a spell on the stack.
    pub(in crate::engine) fn of(txn: &RulesTxn, entry: &StackInstance) -> Result<Self, String> {
        let definition = txn.stack_definition(entry)?;
        let route = match entry.cast_zone() {
            Some(Zone::Graveyard { .. }) => {
                txn.graveyard_route_terms(definition, entry.permission())
            }
            _ => std::borrow::Cow::Borrowed(&[][..]),
        };
        Ok(Self::new(
            entry.controller,
            entry.source_id()?,
            definition,
            &route,
        ))
    }

    /// Whether every cast's own objects can be paid.
    pub(in crate::engine) fn pays_owed(&self, txn: &RulesTxn) -> Result<bool, String> {
        // Rival costs form classes, so each one with the later ones covers
        // every class.
        for (index, cost) in self.owed.iter().enumerate() {
            if self.payments(txn, cost, &self.owed[index + 1..], true)? == Some(0) {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// CR 119.4, 601.2h: whether the life and chosen objects of `option` can
    /// be paid in full beside what the cast owes. Only the caster's own
    /// offers read their `hand`.
    pub(in crate::engine) fn pays(
        &self,
        txn: &RulesTxn,
        option: &CastOption,
        hand: bool,
    ) -> Result<bool, String> {
        for amount in option.fixed_terms().iter().filter_map(CostTerm::life) {
            if !txn.can_pay_life(self.player, amount)? {
                return Ok(false);
            }
        }
        let placeable = |term: &SpellCostTerm| {
            (term.chosen_counter_placement()).is_none_or(|(filter, ..)| {
                !txn.counter_cost_choices(self.player, filter).is_empty()
            })
        };
        Ok(option.terms.iter().all(placeable) && self.times(txn, option, hand)? != Some(0))
    }

    /// CR 601.2b, 601.2h: how often the payer has the objects to pay
    /// `option`, each payment choosing its own; none when no payment is
    /// bounded so.
    pub(in crate::engine) fn times(
        &self,
        txn: &RulesTxn,
        option: &CastOption,
        hand: bool,
    ) -> Result<Option<u32>, String> {
        match option.chosen_object() {
            Some(cost) => self.payments(txn, cost, &self.owed, hand),
            None => Ok(None),
        }
    }

    /// CR 601.2a: the spell is on the stack as it is paid for, so it is never
    /// its own chosen object.
    fn eligible(&self, txn: &RulesTxn, cost: &ChosenObjectCost) -> Result<Vec<ObjectId>, String> {
        let mut eligible = txn.eligible_cost_objects(self.player, self.spell, cost, false, true)?;
        eligible.retain(|object| object.card != self.spell.card);
        Ok(eligible)
    }

    fn payments(
        &self,
        txn: &RulesTxn,
        cost: &ChosenObjectCost,
        beside: &[ChosenObjectCost],
        hand: bool,
    ) -> Result<Option<u32>, String> {
        let judged = |cost: &ChosenObjectCost| hand || !cost.action.takes_hand_cards();
        let least = cost.least_count();
        // CR 107.3a: an X count may be announced as 0.
        if !judged(cost) || least == 0 {
            return Ok(None);
        }
        let own = self.eligible(txn, cost)?;
        let most = own.len() / least;
        let mut groups = vec![];
        for rival in beside.iter().filter(|c| judged(c) && rivals(cost, c)) {
            groups.push((self.eligible(txn, rival)?, rival.least_count()));
        }
        let payments = if groups.is_empty() {
            most
        } else {
            groups.push((own, 0));
            let last = groups.len() - 1;
            (1..=most)
                .take_while(|times| {
                    groups[last].1 = least * times;
                    coverable(&groups)
                })
                .last()
                .unwrap_or(0)
        };
        Ok(Some(u32::try_from(payments).unwrap_or(u32::MAX)))
    }
}
