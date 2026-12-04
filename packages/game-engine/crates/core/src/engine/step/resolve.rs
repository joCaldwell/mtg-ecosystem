//! Completing a resolving spell or ability, and the payment pool arithmetic
//! the announcement stages share.
use crate::engine::*;

impl RulesTxn {
    #[inline]
    pub(in crate::engine) fn finish_spell(
        &mut self,
        id: StackId,
        resolved: bool,
    ) -> Result<(), RuleError> {
        finish_spell(self, id, resolved)
    }

    /// CR 608.3, 707.10: a spell copy retains the alternative cost paid
    /// for the original and the consequences of that choice.
    #[inline]
    pub(in crate::engine) fn paid_permanent_completion(
        &self,
        spell: &StackInstance,
    ) -> Result<Option<&mtg_contracts::PermanentCompletion>, String> {
        paid_permanent_completion(self, spell)
    }

    #[inline]
    pub(in crate::engine) fn complete_spell_resolution(
        &mut self,
        id: StackId,
        resolved: bool,
    ) -> Result<(), RuleError> {
        complete_spell_resolution(self, id, resolved)
    }

    #[cfg(any(test, feature = "testkit"))]
    #[inline]
    pub(crate) fn payment_pool(
        &self,
        player: PlayerId,
        cost: &ManaCost,
    ) -> Result<BTreeMap<Color, Quantity>, payments::PaymentError> {
        payment_pool(self, player, cost)
    }

    #[inline]
    pub(in crate::engine) fn deduct_payment_cost(
        pool: BTreeMap<Color, Quantity>,
        cost: &ManaCost,
    ) -> Result<BTreeMap<Color, Quantity>, payments::PaymentError> {
        deduct_payment_cost(pool, cost)
    }

    #[inline]
    pub(crate) fn stabilize(&mut self) -> Result<(), RuleError> {
        stabilize(self)
    }
}

fn finish_spell(txn: &mut RulesTxn, id: StackId, resolved: bool) -> Result<(), RuleError> {
    // CR 611.2b: an "as long as" effect whose bound never held during
    // its resolution does nothing.
    if !txn.state.rules.pending_effects.is_empty() {
        txn.rules_mut().pending_effects.clear();
    }
    let stack = txn.entry(id)?;
    if !stack.kind.is_spell() {
        return Ok(txn.finish_ability(id, resolved)?);
    }
    let (source, controller) = (stack.source_id()?, stack.controller);
    let owner = txn.state.rules.cards[&source.card].owner;
    if txn.current(source).is_ok() {
        let index = txn
            .resolving_entry_index(id)?
            .ok_or("missing resolving spell")?;
        // CR 608.3a: a resolving permanent spell becomes a permanent;
        // targetless spells do not fail the targeted-spell legality test.
        // https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
        let program = txn.program_for(stack)?;
        // CR 715.3d: a resolving Adventure is exiled instead of going to
        // its owner's graveyard; a countered or fizzled one is not.
        let adventure = resolved && txn.cast_as_adventure(stack)?;
        let destination = if resolved && program.resolution == SpellResolution::Permanent {
            Zone::Battlefield
        } else if adventure {
            Zone::Exile
        } else {
            // CR 702.27a, 707.10a: buyback changes successful completion
            // for the original spell. Flashback still exiles it on departure.
            let destination = if resolved
                && !txn.is_spell_copy(stack)
                && stack.paid.is_some()
                && stack
                    .selected_additional_costs
                    .as_ref()
                    .is_some_and(|costs| {
                        costs.iter().any(|cost| cost == mtg_contracts::BUYBACK_COST)
                    }) {
                Zone::Hand { owner }
            } else {
                Zone::Graveyard { owner }
            };
            txn.stack_departure(stack, destination)
        };
        if destination == Zone::Battlefield
            && txn
                .copiable_definition(source)?
                .characteristics
                .has_supported_aura_subtypes()
        {
            let target = if let Some(&player) = stack.player_targets.first() {
                AttachmentHost::Player { player }
            } else {
                AttachmentHost::Object(*stack.targets.first().ok_or("missing Aura target")?)
            };
            txn.finish_spell_aura_entry(source, controller, target, id)?;
        } else {
            let completion =
                destination == Zone::Battlefield && txn.paid_permanent_completion(stack)?.is_some();
            let facts = completion.then(|| txn.object_before(source)).transpose()?;
            let movement = txn.move_object_for(
                source,
                destination,
                BatchCause::SpellCompletion {
                    stack_id: id,
                    player: controller,
                    source,
                },
            )?;
            if let Some(facts) = facts
                && movement.destination == Zone::Battlefield
                && txn.current(movement.successor).map(|o| o.id) == Ok(movement.successor)
            {
                txn.register_permanent_completion(id, controller, facts, movement.clone())?;
            }
            // CR 715.3d: for as long as it remains exiled, its controller
            // may play it, though not as an Adventure.
            if adventure && movement.destination == Zone::Exile {
                txn.rules_mut()
                    .objects
                    .get_mut(&movement.successor.card)
                    .ok_or("missing exiled adventurer")?
                    .adventure_player = Some(controller);
            }
        }
        txn.unstack(index)?;
    } else if txn.invocation_lives(stack) || txn.state.rules.stack.iter().any(|s| s.id == id) {
        return Err("unsupported resolving-source movement".into());
    }
    txn.complete_spell_resolution(id, resolved)
}
fn paid_permanent_completion<'txn>(
    txn: &'txn RulesTxn,
    spell: &StackInstance,
) -> Result<Option<&'txn mtg_contracts::PermanentCompletion>, String> {
    if spell.paid.is_none() && !txn.is_spell_copy(spell) {
        return Ok(None);
    }
    Ok(txn
        .copiable_definition(spell.source_id()?)?
        .alternative_cost
        .as_ref()
        .filter(|cost| {
            spell
                .selected_additional_costs
                .as_ref()
                .is_some_and(|paid| paid.contains(&cost.identity))
        })
        .and_then(|cost| cost.permanent_completion.as_ref()))
}
fn complete_spell_resolution(
    txn: &mut RulesTxn,
    id: StackId,
    resolved: bool,
) -> Result<(), RuleError> {
    txn.record_event(Event::SpellCompleted {
        stack_id: id,
        resolved,
    })?;
    txn.rules_mut().frame = Frame::Priority;
    txn.rules_mut().priority = txn
        .state
        .rules
        .active
        .or_else(|| txn.next_live(txn.state.rules.turn_owner))
        .ok_or("no live player after resolution")?;
    txn.stabilize()
}
#[cfg(any(test, feature = "testkit"))]
fn payment_pool(
    txn: &RulesTxn,
    player: PlayerId,
    cost: &ManaCost,
) -> Result<BTreeMap<Color, Quantity>, payments::PaymentError> {
    use payments::PaymentError;
    let pool = txn
        .state
        .rules
        .players
        .get(player.0 as usize)
        .ok_or(PaymentError::Invariant("missing paying player"))?
        .mana
        .clone();
    RulesTxn::deduct_payment_cost(pool, cost)
}
fn deduct_payment_cost(
    mut pool: BTreeMap<Color, Quantity>,
    cost: &ManaCost,
) -> Result<BTreeMap<Color, Quantity>, payments::PaymentError> {
    use payments::PaymentError;
    if cost.generic.is_negative() {
        return Err(PaymentError::Invariant("negative mana cost"));
    }
    if pool.values().any(Quantity::is_negative) {
        return Err(PaymentError::Invariant("negative mana pool"));
    }
    for color in &cost.colored {
        let n = pool.entry(*color).or_default();
        if *n < Quantity::from(1) {
            return Err(PaymentError::InsufficientMana);
        }
        n.subtract(&Quantity::from(1));
    }
    let mut generic = cost.generic.clone();
    for n in pool.values_mut() {
        let spent = std::cmp::min(n.clone(), generic.clone());
        n.subtract(&spent);
        generic.subtract(&spent);
    }
    if generic > Quantity::zero() {
        return Err(PaymentError::InsufficientMana);
    }
    Ok(pool)
}
fn stabilize(txn: &mut RulesTxn) -> Result<(), RuleError> {
    if matches!(txn.state.rules.frame, Frame::Priority) {
        txn.schedule_stabilization(Frame::Priority, false);
    }
    Ok(())
}
