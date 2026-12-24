//! P6.10. Pinned rules-20261106.txt: CR 101.2, 104.4a, 107.3a/c,
//! 113.6g, 118.7a, 120.4, 202.3e, 601.2b/f,
//! 603.2c/10a, 608.2c/h, 611.2c, 614.1a/6, 701.8a, 903.9a/b, 514.2.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;

impl RulesTxn {
    #[inline]
    pub(crate) fn stack_mana_value(&self, entry: &StackInstance) -> Result<Quantity, String> {
        stack_mana_value(self, entry)
    }

    /// CR 107.3, 202.3e: the X announced for `object` while it is a spell
    /// on the stack, read from its own entry (or the detached entry a frame
    /// still resolves), never from another invocation's X (CR 107.3k).
    /// None for any other object: off the stack each X is 0.
    #[inline]
    pub(crate) fn spell_x_on_stack(&self, object: ObjectId) -> Option<&Quantity> {
        spell_x_on_stack(self, object)
    }

    /// CR 202.3e: the mana value of `object`, whose characteristics are `c`.
    #[inline]
    pub(crate) fn mana_value_of(&self, object: ObjectId, c: &Characteristics) -> Quantity {
        mana_value_of(self, object, c)
    }

    // Before X is bound, the shared legality check evaluates all the
    // printed criteria except its upper bound (CR 601.2b-c).
    #[inline]
    pub(super) fn x_target_selection_minimum(&self) -> Result<Quantity, String> {
        x_target_selection_minimum(self)
    }

    // CR 601.2b-c: an exact X choice must leave that many legal objects.
    #[inline]
    pub(super) fn x_target_selection_limit(&self) -> Result<Option<Quantity>, String> {
        x_target_selection_limit(self)
    }

    #[inline]
    pub(super) fn bind_x(&mut self, cast: Casting) -> Result<(), String> {
        bind_x(self, cast)
    }

    #[inline]
    pub(super) fn destroy_board_objects(
        &mut self,
        frame: Resolving,
        objects: Vec<ObjectId>,
        block: u32,
    ) -> Result<(), String> {
        destroy_board_objects(self, frame, objects, block)
    }
}

fn mana_value_of(txn: &RulesTxn, object: ObjectId, c: &Characteristics) -> Quantity {
    c.stack_mana_value(txn.spell_x_on_stack(object))
}

fn stack_mana_value(txn: &RulesTxn, entry: &StackInstance) -> Result<Quantity, String> {
    Ok(txn
        .stack_definition(entry)?
        .characteristics
        .stack_mana_value(entry.declaration.x.as_ref()))
}
fn spell_x_on_stack(txn: &RulesTxn, object: ObjectId) -> Option<&Quantity> {
    let rules = &txn.state.rules;
    rules
        .stack
        .iter()
        .chain(rules.detached.values())
        .find(|entry| entry.kind.is_spell() && entry.source == Some(object))
        .and_then(|entry| entry.declaration.x.as_ref())
}
fn x_target_selection_minimum(txn: &RulesTxn) -> Result<Quantity, String> {
    let entry = txn.top()?;
    let by = targets::Targeting::entry(txn, entry).before_x();
    let mut minimum = Quantity::zero();
    for spec in &txn.program()?.targets {
        if spec.number.is_optional() || spec.announced_x_mana_value().is_none() {
            continue;
        }
        // With no qualifying card, target announcement rejects the cast.
        let least = (txn.legal_targets(&by, spec, None)?.into_iter())
            .filter_map(|target| match target {
                Candidate::Object { object } => txn.graveyard_mana_value(object),
                _ => None,
            })
            .min();
        minimum = minimum.max(least.unwrap_or_else(Quantity::zero));
    }
    Ok(minimum)
}
fn x_target_selection_limit(txn: &RulesTxn) -> Result<Option<Quantity>, String> {
    let entry = txn.top()?;
    let mut limit = None;
    // Exactly X targets: a required group of X.
    for spec in &txn.program()?.targets {
        if spec.number.is_x() && !spec.number.is_optional() {
            let eligible = Quantity::from(i64::from(txn.count_legal_targets(entry, spec)?));
            limit = limit.into_iter().chain([eligible]).min();
        }
    }
    Ok(limit)
}
fn bind_x(txn: &mut RulesTxn, cast: Casting) -> Result<(), String> {
    let input = txn.rules_mut().pending.take().ok_or("missing X input")?;

    let Answer::Number { value } = input.answer.clone() else {
        return Err("X response invariant".into());
    };
    let top = txn.rules_mut().stack.last_mut().ok_or("missing X spell")?;
    if top.declaration.x.is_some() {
        return Err("X already announced".into());
    }
    top.declaration.x = Some(value.clone());

    let stack_id = top.id;
    txn.record_event(Event::XAnnounced {
        stack_id,
        player: input.player,
        value,
    })?;
    txn.continue_announcement(cast)?;
    Ok(())
}
fn destroy_board_objects(
    txn: &mut RulesTxn,
    frame: Resolving,
    objects: Vec<ObjectId>,
    block: u32,
) -> Result<(), String> {
    let occurrences: Vec<_> = objects
        .into_iter()
        .filter(|object| {
            txn.current(*object)
                .is_ok_and(Object::present_on_battlefield)
        })
        .map(|object| ProposedEvent::DestroyPermanent { object })
        .collect();
    if occurrences.is_empty() {
        return txn.finish_destruction(frame, None);
    }
    txn.settle_event_batch(
        txn.instruction_cause(&frame, block)?,
        occurrences,
        BatchCompletion::Instruction { frame },
    )
}
