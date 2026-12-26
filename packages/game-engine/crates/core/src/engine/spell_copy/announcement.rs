//! Freezing and validating what was announced for a spell or ability.
use super::{SpellAnnouncement, updates_for};
use crate::engine::{
    CastOccurrence, ChosenOption, Deed, RulesTxn, StackInstance, cast, chosen_cost, costs,
    last_known, optional_costs, publish, state,
};

impl RulesTxn {
    #[inline]
    pub(in crate::engine) fn freeze_spell_announcement(
        &self,
        entry: &StackInstance,
    ) -> Result<SpellAnnouncement, String> {
        freeze_spell_announcement(self, entry)
    }

    #[inline]
    pub(in crate::engine) fn validate_frozen_announcement(
        &self,
        deed: &Deed,
        cast: &CastOccurrence,
        needed: bool,
    ) -> Result<bool, String> {
        validate_frozen_announcement(self, deed, cast, needed)
    }
}

pub fn freeze_spell_announcement(
    txn: &RulesTxn,
    entry: &StackInstance,
) -> Result<SpellAnnouncement, String> {
    let paid = txn.copied_payment(entry)?;
    // An original that could announce none of its card's options has no list.
    let options = match &entry.declaration.options {
        Some(rows) => Some(rows.iter().map(ChosenOption::without_picks).collect()),
        None if entry.kind.is_spell() => {
            let named = optional_costs::nameable_options(txn.stack_definition(entry)?, &[]);
            (!named.is_empty()).then(Vec::new)
        }
        None => None,
    };
    // What paid for an option isn't copied, nor what was read from it.
    let bound =
        (entry.declaration.bound.clone()).filter(|_| !entry.kind.is_spell() || !paid.is_empty());
    Ok(SpellAnnouncement {
        declaration: cast::Declaration {
            // CR 707.10: a copy refers to the object the original paid.
            paid,
            options,
            bound,
            hybrid: costs::copied_hybrid(txn, entry)?,
            ..entry.declaration.clone()
        },
        targets: entry.targets.clone(),
    })
}

fn validate_frozen_announcement(
    txn: &RulesTxn,
    deed: &Deed,
    cast: &CastOccurrence,
    needed: bool,
) -> Result<bool, String> {
    let Some(announcement) = &cast.announcement else {
        return Ok(!needed);
    };
    let declared = &announcement.declaration;
    if !needed || declared.x != deed.x {
        return Ok(false);
    }
    let Some(receipt) = txn.state.rules.history.cast(cast.stack_id) else {
        return Ok(false);
    };
    if receipt.announcement_sha256.as_ref() != Some(&mtg_contracts::digest(announcement)?) {
        return Ok(false);
    }
    if let Some(live) = txn
        .state
        .rules
        .stack
        .iter()
        .find(|entry| entry.id == cast.stack_id)
    {
        let original = updates_for(txn, cast.stack_id)
            .next()
            .map(|(_, update)| Ok(update.before.clone()))
            .unwrap_or_else(|| txn.freeze_spell_announcement(live))?;
        return Ok(live.source == deed.subject() && original == *announcement);
    }
    let (Some(spell), Some(caster)) = (deed.facts(), deed.who) else {
        return Ok(false);
    };
    let definition = txn.fact_definition(spell)?;
    let program = state::spell_program(definition, declared.modes, declared.chosen())?;
    let mana_value = definition
        .characteristics
        .stack_mana_value(declared.x.as_ref());
    // The cast's own record adds the option that opened its zone, which a
    // copy never announces.
    let announced = (receipt.paid_costs.iter()).filter(|row| {
        (row.option.resolve(definition)).is_none_or(|option| option.opens.is_empty())
    });
    if mana_value != receipt.mana_value
        || declared.x.is_some() != definition.cost_announces_x()
        || declared.modes.is_some() != definition.modal_spell.is_some()
        || !announced.eq(declared.chosen())
        || !txn.valid_copied_payment(definition, caster, &declared.paid)?
    {
        return Ok(false);
    }
    let context = mtg_contracts::kir::Context::Spell;
    let term = chosen_cost::read_term(program, context)?;
    let group = term.unwrap_or(0);
    let mut paid = declared.paid.iter().filter(|paid| paid.group == group);
    let cost = (definition.required_objects().nth(usize::from(group))).filter(|cost| cost.single());
    let expected = match (paid.next(), cost) {
        (Some(paid), Some(cost)) => paid.bound_reads(txn, program, context, cost.act, term)?,
        _ => None,
    };
    publish::StackBound::validate(
        txn,
        declared.bound.as_deref(),
        expected.map(|reads| publish::StackBound::Payment(*reads)),
    )?;
    last_known::validate_paid(txn, &declared.convoked_by)?;
    Ok(cast.targets == announcement.targets.distinct()
        && txn.valid_picks(
            program,
            &announcement.targets,
            declared.x.as_ref(),
            Some(caster),
            caster,
            cast.stack_id,
        ))
}
