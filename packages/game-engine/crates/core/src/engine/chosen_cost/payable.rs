//! CR 118.3, 601.2b, 601.2h: whether a spell's costs can all be paid, each
//! with objects of its own.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;

/// The objects a cost can be paid with, and the rules for picking them.
type EarlyPicks = (Vec<ObjectId>, Vec<JointRule>);

/// The player paying for a spell, and what every cast of it from there gives
/// up, whatever else is announced.
#[derive(Clone)]
pub(in crate::engine) struct SpellPayer {
    player: PlayerId,
    spell: ObjectId,
    /// The cast proposed, until the spell is on the stack.
    proposed: Option<casting::SpellAnnouncement>,
    owed: Vec<Things>,
}

impl SpellPayer {
    /// `route`: what the zone it is cast from takes (CR 702.133a, 702.138a).
    pub(in crate::engine) fn new(
        player: PlayerId,
        spell: ObjectId,
        definition: &Definition,
        route: &[LockedTerm],
    ) -> Self {
        let owed = (definition.required_objects())
            .chain(route.iter().filter_map(CostTerm::things))
            .cloned()
            .collect();
        Self {
            player,
            spell,
            proposed: None,
            owed,
        }
    }

    /// The payer of a cast from where its card is.
    pub(in crate::engine) fn proposed(
        txn: &RulesTxn,
        cast: &casting::SpellAnnouncement,
        definition: &Definition,
    ) -> Self {
        let route = txn.route_terms(
            definition,
            (cast.cast_from, None),
            cast.play_permission.as_ref(),
            cast.price.as_ref(),
        );
        Self {
            proposed: Some(cast.clone()),
            ..Self::new(cast.player, cast.original_object, definition, &route)
        }
    }

    /// The payer of a spell on the stack.
    pub(in crate::engine) fn of(txn: &RulesTxn, entry: &StackInstance) -> Result<Self, String> {
        let definition = txn.stack_definition(entry)?;
        let route = match entry.cast_zone() {
            Some(from) => {
                let at = (from, entry.declaration.x.as_ref());
                txn.route_terms(definition, at, entry.permission(), entry.effect_price())
            }
            None => vec![],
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
            let beside = &self.owed[index + 1..];
            if self.payments(txn, cost, beside, true, None)? == Some(0) {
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
        let terms = option.fixed_terms();
        for amount in terms.iter().filter_map(|term| term.life()?.fixed()) {
            if !life_in_reach(txn, self.player, amount, false)?
                && !life_in_reach(txn, self.player, amount, self.asks_mana(txn, Some(option))?)?
            {
                return Ok(false);
            }
        }
        for term in option.cost().terms.iter() {
            if term.places_on_one() && !counters::payable(txn, (self.player, None), term)? {
                return Ok(false);
            }
        }
        Ok(self.times(txn, option, hand)? != Some(0))
    }

    /// CR 118.5, 601.2g: whether a cast, with `option` if any, leaves mana to
    /// pay, and so time for mana abilities. A resolving instruction's cast does
    /// not say before it is on the stack.
    fn asks_mana(&self, txn: &RulesTxn, option: Option<&CastOption>) -> Result<bool, String> {
        if let Some(option) = option.filter(|o| o.alternative() || o.cost().mana.is_some()) {
            return Ok(option.cost().mana.is_some());
        }
        let stack = &txn.state.rules.stack;
        let total = if let Some(entry) =
            (stack.iter()).find(|entry| entry.kind.is_spell() && entry.source == Some(self.spell))
        {
            txn.quote_declared(entry, |_| ())?.0
        } else if let Some(cast) = &self.proposed {
            let (source, from) = (cast.source(), cast.cast_from);
            let none = &cast::Declaration::default();
            let permission = cast.play_permission.as_ref();
            costs::price_cast(
                txn,
                source,
                self.player,
                from,
                permission,
                cast.price.as_ref(),
                none,
            )?
            .1
        } else {
            return Ok(false);
        };
        Ok(total != zero_mana_cost())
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
        match option.things() {
            Some(cost) => self.payments(txn, cost, &self.owed, hand, Some(option)),
            None => Ok(None),
        }
    }

    /// CR 601.2b, 601.2h: the objects that can be picked for `slot`, and the
    /// rules that leave enough of them for the spell's other costs; none when
    /// not even one can.
    pub(in crate::engine) fn early(
        &self,
        txn: &RulesTxn,
        entry: &StackInstance,
        slot: &optional_costs::PickSlot<'_>,
    ) -> Result<Option<EarlyPicks>, String> {
        let cost = slot.cost;
        let mut own = self.eligible(txn, cost)?;
        let mut beside = vec![];
        for rival in self.owed.iter().filter(|rival| rivals(cost, rival)) {
            beside.push((self.eligible(txn, rival)?, rival.least_count()));
        }
        let slots = optional_costs::pick_slots(txn, entry)?;
        for other in slots.iter().filter(|other| !other.same(slot)) {
            if !rivals(cost, other.cost) {
                continue;
            }
            beside.push(match other.picked {
                Some(picked) => (picked.objects.clone(), picked.objects.len()),
                None => (self.eligible(txn, other.cost)?, other.cost.least_count()),
            });
        }
        let definition = txn.stack_definition(entry)?;
        for other in entry.declaration.chosen() {
            let option = (other.option.priced(definition)).ok_or("foreign additional cost")?;
            let rival = option.things().filter(|_| !option.picks_early());
            if let Some(rival) = rival.filter(|rival| rivals(cost, rival)) {
                let count = rival.least_count() * other.times as usize;
                beside.push((self.eligible(txn, rival)?, count));
            }
        }
        beside.retain(|(_, count)| *count > 0);
        let Some(limits) = reservations(&beside).collect::<Option<Vec<_>>>() else {
            return Ok(None);
        };
        own.retain(|id| {
            !limits
                .iter()
                .any(|(pool, spare)| *spare == 0 && pool.contains(id))
        });
        let rules = reservation_rules(&own, &limits);
        Ok((!own.is_empty()).then_some((own, rules)))
    }

    /// CR 601.2a: the spell is on the stack as it is paid for, so it is never
    /// its own chosen object.
    pub(in crate::engine) fn eligible(
        &self,
        txn: &RulesTxn,
        cost: &Things,
    ) -> Result<Vec<ObjectId>, String> {
        let mut eligible = txn.eligible_cost_objects(self.player, self.spell, cost, false)?;
        eligible.retain(|object| object.card != self.spell.card);
        Ok(eligible)
    }

    /// How often `cost`, of `option` or owed, can be paid beside the others:
    /// with the objects there are, or else with those that mana abilities used
    /// in the payment could add (CR 601.2g-h).
    fn payments(
        &self,
        txn: &RulesTxn,
        cost: &Things,
        beside: &[Things],
        hand: bool,
        option: Option<&CastOption>,
    ) -> Result<Option<u32>, String> {
        let now = self.payments_from(txn, cost, beside, hand, false)?;
        let settled = match now {
            None => true,
            Some(times) => times > 0 && !option.is_some_and(CastOption::repeats),
        };
        if settled || option.is_some_and(CastOption::picks_early) || !self.asks_mana(txn, option)? {
            return Ok(now);
        }
        self.payments_from(txn, cost, beside, hand, true)
    }

    /// [`Self::payments`] with the objects there are, and those `to_come`.
    fn payments_from(
        &self,
        txn: &RulesTxn,
        cost: &Things,
        beside: &[Things],
        hand: bool,
        to_come: bool,
    ) -> Result<Option<u32>, String> {
        let judged = |cost: &Things| hand || !cost.takes_hand_cards();
        let least = cost.least_count();
        // CR 107.3a: an X count may be announced as 0.
        if !judged(cost) || least == 0 {
            return Ok(None);
        }
        let pool = |cost: &Things| {
            let now = self.eligible(txn, cost)?;
            if to_come {
                reach::with_objects_to_come(txn, self.player, cost, now, Some(self.spell), hand)
            } else {
                Ok(Some(now))
            }
        };
        let Some(own) = pool(cost)? else {
            return Ok(None);
        };
        let most = own.len() / least;
        let mut groups = vec![];
        for rival in beside.iter().filter(|c| judged(c) && rivals(cost, c)) {
            let Some(objects) = pool(rival)? else {
                return Ok(None);
            };
            groups.push((objects, rival.least_count()));
        }
        if let Some(total) = cost.total() {
            let reached = choose::total_offer(txn, &own, total, None, &groups)?.is_some();
            return Ok(Some(u32::from(reached)));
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

/// CR 118.10, 601.2h: whether the chosen things of an activation's `terms` can
/// each have objects of their own. A cost short of objects now is judged by
/// what the others may bring ([`reach::count_in_reach`]).
pub(in crate::engine) fn apart(
    txn: &RulesTxn,
    player: PlayerId,
    source: ObjectId,
    terms: &Terms<Amount>,
) -> Result<bool, String> {
    if terms.all_things().nth(1).is_none() {
        return Ok(true);
    }
    let mut costs = vec![];
    for cost in terms.all_things() {
        let pool = txn.eligible_cost_objects(player, source, cost, terms.taps_source())?;
        if pool.len() >= cost.least_count() {
            costs.push((cost, (pool, cost.least_count())));
        }
    }
    Ok((0..costs.len()).all(|first| {
        let rival = |(cost, _): &&(&Things, _)| rivals(costs[first].0, cost);
        let groups = costs[first..].iter().filter(rival);
        coverable(&groups.map(|(_, group)| group.clone()).collect::<Vec<_>>())
    }))
}

/// CR 601.2h: by Hall's theorem each union of rival pools must retain
/// enough objects to pay every cost in that subset.
pub(super) fn reservations(
    beside: &[(Vec<ObjectId>, usize)],
) -> impl Iterator<Item = Option<(BTreeSet<ObjectId>, usize)>> {
    debug_assert!(beside.len() < u8::BITS as usize);
    (1_u32..1 << beside.len()).map(move |set| {
        let members = (0..)
            .zip(beside)
            .filter(|(index, _)| set & (1 << index) != 0);
        let mut needs = 0;
        let mut takes = BTreeSet::new();
        for (_, (eligible, count)) in members {
            needs += count;
            takes.extend(eligible.iter().copied());
        }
        let spare = takes.len().checked_sub(needs)?;
        Some((takes, spare))
    })
}

/// Limit picks from shared pools to the surplus over rival costs.
pub(super) fn reservation_rules(
    own: &[ObjectId],
    shared: &[(BTreeSet<ObjectId>, usize)],
) -> Vec<JointRule> {
    (shared.iter())
        .filter(|(takes, spare)| own.iter().filter(|id| takes.contains(id)).count() > *spare)
        .map(|(takes, spare)| JointRule::WeightAtLeast {
            weights: (own.iter())
                .map(|id| Quantity::from(-i64::from(takes.contains(id))))
                .collect(),
            min: Quantity::from(-(*spare as i64)),
        })
        .collect()
}
