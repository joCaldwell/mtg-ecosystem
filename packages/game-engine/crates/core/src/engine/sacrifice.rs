//! P6.9 finite sacrifice programs. Pinned CR 118.8, 601.2c/h, 602.2b,
//! 603.2c/10a, 608.2h, 700.4, 701.21a, 101.4, 800.4a and 509.1b.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;
impl RulesTxn {
    pub(crate) fn sacrifice_candidates(
        &self,
        player: PlayerId,
        filter: &SacrificeFilter,
    ) -> Vec<ObjectId> {
        self.state
            .rules
            .objects
            .values()
            .filter(|o| {
                crate::query::matches_sacrifice_filter(&self.object_facts(o), player, filter)
                    .is_yes()
            })
            .map(|o| o.id)
            .collect()
    }
    /// CR 109.1, 701.21a: the permanents `player` could sacrifice for a
    /// cost, excluding `source` when the cost says "another".
    pub(crate) fn sacrifice_cost_candidates(
        &self,
        player: PlayerId,
        filter: &SacrificeFilter,
        another_than: Option<ObjectId>,
    ) -> Vec<ObjectId> {
        let mut candidates = self.sacrifice_candidates(player, filter);
        if let Some(source) = another_than {
            candidates.retain(|id| id.card != source.card);
        }
        candidates
    }
    pub(super) fn invocation_sacrifice<'a>(
        &'a self,
        entry: &'a StackInstance,
    ) -> Option<(&'a SacrificeFilter, u32, Option<ObjectId>)> {
        match entry.kind {
            StackKind::Spell => {
                if entry.uses_printed_graveyard_route()
                    && let Some(mtg_contracts::GraveyardPayment::Sacrifice { filter, count }) =
                        &self.stack_definition(entry).ok()?.graveyard_payment
                {
                    return Some((filter, *count, None));
                }
                self.program_for(entry)
                    .ok()?
                    .additional_sacrifice
                    .as_ref()
                    .map(|f| (f, 1, None))
            }
            StackKind::Activated { ability, .. } => match &self
                .stack_definition(entry)
                .ok()?
                .activated
                .get(ability as usize)?
                .cost
            {
                ActivationCost::SacrificePermanent {
                    filter,
                    count,
                    another,
                    ..
                } => Some((filter, *count, entry.source.filter(|_| *another))),
                _ => None,
            },
            _ => None,
        }
    }

    /// Present each unordered payment exactly once. An offered object must
    /// leave enough higher identities to finish the selected prefix.
    fn next_sacrifices(
        &self,
        stack: &StackInstance,
        prefix: &[ObjectId],
    ) -> Result<Vec<ObjectId>, String> {
        let (filter, count, another_than) = self
            .invocation_sacrifice(stack)
            .ok_or("missing sacrifice cost")?;
        let mut eligible = self.sacrifice_cost_candidates(stack.controller, filter, another_than);
        // Never allocate from a declared count. Only the actual permanents
        // bound selection work, including on narrower hosts.
        let Ok(count) = usize::try_from(count) else {
            return Ok(vec![]);
        };
        if count > eligible.len()
            || prefix.len() >= count
            || !prefix.windows(2).all(|w| w[0] < w[1])
            || !prefix.iter().all(|id| eligible.binary_search(id).is_ok())
        {
            return Ok(vec![]);
        }
        if let Some(last) = prefix.last() {
            eligible.retain(|id| id > last);
        }
        let needed_after = count - prefix.len() - 1;
        eligible.truncate(eligible.len().saturating_sub(needed_after));
        Ok(eligible)
    }
    pub(super) fn check_sacrifice_payment(
        &self,
        stack: &StackInstance,
        cast: &Casting,
    ) -> Result<(), String> {
        if let Some((filter, count, another_than)) = self.invocation_sacrifice(stack) {
            let eligible = self.sacrifice_cost_candidates(stack.controller, filter, another_than);
            if u32::try_from(cast.sacrifices.len()) != Ok(count)
                || !cast.sacrifices.windows(2).all(|w| w[0] < w[1])
                || !cast
                    .sacrifices
                    .iter()
                    .all(|id| eligible.binary_search(id).is_ok())
            {
                return Err("sacrifice cost is not payable".into());
            }
        } else if !cast.sacrifices.is_empty() {
            return Err("unexpected sacrifice cost selection".into());
        }
        Ok(())
    }
    pub(super) fn sacrifice_payment_group(
        &self,
        stack: &StackInstance,
        selected: &[ObjectId],
    ) -> Result<Option<EventGroup>, String> {
        let leaf = |object| ProposedEvent::Sacrifice {
            object,
            player: stack.controller,
        };
        if selected.len() > 1 {
            return Ok(Some(EventGroup::Simultaneous {
                occurrences: selected.iter().copied().map(leaf).collect(),
            }));
        }
        let self_cost = match stack.kind {
            StackKind::Activated { ability, .. } => {
                self.stack_definition(stack)?.activated[ability as usize].cost
                    == ActivationCost::SacrificeSource
            }
            _ => false,
        };
        Ok(selected
            .first()
            .copied()
            .or(self_cost.then_some(stack.source_id()?))
            .map(|object| EventGroup::Occurrence {
                proposed: leaf(object),
            }))
    }

    pub(super) fn pay_sacrifice_cost(
        &mut self,
        stack: &StackInstance,
        selected: &[ObjectId],
    ) -> Result<(), String> {
        let Some(group) = self.sacrifice_payment_group(stack, selected)? else {
            return Ok(());
        };
        let fact = match &group {
            EventGroup::Occurrence {
                proposed: ProposedEvent::Sacrifice { object, .. },
            } => Some(self.object_before(*object)?),
            _ => None,
        };
        self.commit_batch(
            BatchCause::Payment {
                stack_id: stack.id,
                player: stack.controller,
            },
            group,
        )?;
        let entry = self
            .rules_mut()
            .stack
            .last_mut()
            .ok_or("missing sacrifice invocation")?;
        if let Some(fact) = fact {
            entry.sacrificed = Some(fact);
        } else {
            entry.sacrificed_set = selected.to_vec();
        }
        Ok(())
    }

    pub(super) fn sacrifice_request(&self) -> Result<Option<Decision<Rules>>, String> {
        Ok(match &self.state.rules.frame {
            Frame::SacrificeCost { cast } => {
                let stack = self.top()?;
                let choices = self.next_sacrifices(stack, &cast.sacrifices)?;
                (!choices.is_empty())
                    .then(|| self.pick_objects(stack.controller, Reason::SacrificeCost, choices, 1))
            }
            _ => None,
        })
    }

    pub(super) fn sacrifice_step(&mut self, frame: Frame) -> Result<(), String> {
        match frame {
            Frame::SacrificeCost { mut cast } => {
                let stack = self.top()?.clone();
                if self.next_sacrifices(&stack, &cast.sacrifices)?.is_empty() {
                    let undo = cast.undo_mana;
                    return self.reverse_cast(cast, "sacrifice no longer payable", undo);
                }
                let input = self
                    .rules_mut()
                    .pending
                    .take()
                    .ok_or("missing sacrifice cost input")?;

                let object = input.object()?;
                cast.sacrifices.push(object);
                let (_, count, _) = self.invocation_sacrifice(&stack).ok_or("missing cost")?;
                if u32::try_from(cast.sacrifices.len()) != Ok(count) {
                    self.rules_mut().frame = Frame::SacrificeCost { cast };
                    return Ok(());
                }
                self.payment_step(cast)
            }

            _ => Err("sacrifice frame invariant".into()),
        }
    }
    // A departure can invalidate a privately selected prefix before payment.
    // Cancel the unpaid activation when the complete cost is impossible,
    // otherwise reoffer the whole selection if the old prefix cannot finish.
    pub(super) fn revalidate_sacrifice_departure(&mut self) -> Result<(), String> {
        let Frame::SacrificeCost { cast } = &self.state.rules.frame else {
            return Ok(());
        };
        let stack = self.top()?;
        let Some((_, count, _)) = self.invocation_sacrifice(stack) else {
            return Err("missing sacrifice cost".into());
        };
        if count <= 1 || !self.next_sacrifices(stack, &cast.sacrifices)?.is_empty() {
            return Ok(());
        }
        let mut cast = cast.clone();
        if self.next_sacrifices(stack, &[])?.is_empty() {
            let undo = cast.undo_mana;
            return self.reverse_cast(cast, "departure made artifact sacrifice unpayable", undo);
        }
        cast.sacrifices.clear();
        self.rules_mut().pending = None;
        self.rules_mut().frame = Frame::SacrificeCost { cast };
        Ok(())
    }
}
impl RulesTxn {
    pub(super) fn validate_sacrificed_fact(&self, fact: &ObjectBefore) -> Result<(), String> {
        if fact.zone != Zone::Battlefield
            || self
                .state
                .rules
                .cards
                .get(&fact.object.card)
                .is_none_or(|card| card.owner != fact.owner)
        {
            return Err("snapshot sacrificed cost facts invariant".into());
        }
        self.validate_fact_identity(fact)
    }

    pub(super) fn validate_sacrifice_state(&self) -> Result<(), String> {
        for e in &self.state.rules.stack {
            if let Some(f) = &e.sacrificed {
                // CR 707.10: a copy can read an original paid object whose
                // controller is different from the copier.
                if (f.controller != e.controller && !self.is_spell_copy(e))
                    || (!matches!(e.kind, StackKind::Activated { .. })
                        && self.invocation_sacrifice(e).is_none())
                {
                    return Err("snapshot sacrificed cost facts invariant".into());
                }
                self.validate_sacrificed_fact(f)?;
            }
            let count = self
                .invocation_sacrifice(e)
                .map_or(0, |(_, count, _)| count);
            if self.stack_entry_complete(e) && count == 1 && e.sacrificed.is_none() {
                return Err("snapshot missing sacrifice cost facts".into());
            }
            let expected = if count > 1 && self.stack_entry_complete(e) {
                count
            } else {
                0
            };
            if u32::try_from(e.sacrificed_set.len()) != Ok(expected)
                || count > 1 && e.sacrificed.is_some()
                || !e.sacrificed_set.windows(2).all(|w| w[0] < w[1])
            {
                return Err("snapshot fixed sacrifice cost facts".into());
            }
        }
        if let Frame::SacrificeCost { cast } = &self.state.rules.frame
            && (self.invocation_sacrifice(self.top()?).is_none()
                || cast.spending.is_none()
                || (!cast.sacrifices.is_empty()
                    && self
                        .next_sacrifices(self.top()?, &cast.sacrifices)?
                        .is_empty()))
        {
            return Err("snapshot sacrifice cost frame invariant".into());
        }
        Ok(())
    }
}
