//! CR 601.2b/f and 702.33d/e: announcement declarations persist on this exact
//! invocation. A spell copy retains those decisions under CR 707.10.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use cast::OptionRef;
use chosen_cost::SpellPayer;
use spell_gifts::GivenOptions;
use std::borrow::Cow;

mod picks;
pub(super) use picks::{
    PickSlot, most_reduction, object_reduction, open_pick, open_pick_decision, pick_slots,
    reduction_may_rise, revise_after_departure,
};

/// One of a face's cast options with the key that names it.
pub(super) type PrintedOption<'d> = (CastOptionKey, &'d CastOption);

/// An option a cast may announce, printed or given, with what names it.
pub(super) type KeyedOption<'d> = (OptionRef, Cow<'d, CastOption>);

pub(super) fn printed((key, option): PrintedOption<'_>) -> KeyedOption<'_> {
    (OptionRef::Printed(key), Cow::Borrowed(option))
}

/// CR 702.174a: `option` as a cast by `caster` may name it: once, or once for
/// each opponent. One who left is still an answer given before (CR 702.174k).
pub(super) fn offers(
    seating: Seating,
    (key, option): PrintedOption<'_>,
    caster: PlayerId,
) -> impl Iterator<Item = KeyedOption<'_>> {
    let opponents = (seating.all())
        .filter(move |player| option.opponent && *player != caster)
        .map(move |opponent| OptionRef::Choosing { key, opponent });
    let one = !option.opponent && !option.choice();
    let plain = one.then_some(OptionRef::Printed(key));
    (plain.into_iter().chain(opponents)).map(|name| (name, Cow::Borrowed(option)))
}

/// CR 118.8, 601.2b: a row for each cost of the required choices.
pub(super) fn choices_of_cost(definition: &Definition) -> impl Iterator<Item = KeyedOption<'_>> {
    (definition.choices_of_cost()).map(|(key, one)| (OptionRef::Printed(key), Cow::Owned(one)))
}

/// The options `chosen` may name: the printed ones a spell announces and
/// those it was given and took.
pub(super) fn nameable_options<'a>(
    definition: &'a Definition,
    chosen: &'a [ChosenOption],
) -> Vec<KeyedOption<'a>> {
    (definition.keyed_cast_options())
        .filter(|(_, option)| option.announced() && !option.opponent && !option.choice())
        .map(printed)
        .chain(choices_of_cost(definition))
        .chain((chosen.iter()).filter_map(|row| {
            row.option.opponent()?;
            let option = row.option.resolve(definition)?;
            (option.opponent).then(|| (row.option.clone(), Cow::Borrowed(option)))
        }))
        .chain(taken_gifts(chosen))
        .collect()
}

fn taken_gifts(chosen: &[ChosenOption]) -> impl Iterator<Item = KeyedOption<'_>> {
    chosen.iter().filter_map(|row| {
        let given = row.option.given()?;
        Some((row.option.clone(), Cow::Borrowed(&given.option)))
    })
}

/// CR 118.9a: a cast under a permission whose own cost is an alternative
/// takes no printed alternative.
pub(super) fn alternative_cost_in_zone<'d>(
    txn: &RulesTxn,
    definition: &'d Definition,
    zone: Zone,
    permission: Option<&casting::PlayPermissionId>,
) -> Option<PrintedOption<'d>> {
    if let Some(keyword) = casting::permission_keyword(txn, permission) {
        return (definition.alternative()).filter(|(_, cost)| cost.keyword == Some(keyword));
    }
    let own = (permission.and_then(|id| txn.permission_cost(id))).is_some_and(PlayPrice::replaces);
    definition.alternative().filter(|(_, cost)| {
        matches!(zone, Zone::Hand { .. })
            || cost.usable_from.is_empty()
                && (matches!(zone, Zone::Command { .. })
                    || (zone == Zone::Exile || permission.is_some()) && !own)
    })
}

/// CR 601.2b: each announcement must name an option offered to this
/// invocation. Only a repeatable option may occur more than once.
pub(super) fn validate_cost_selections(
    declarations: &[KeyedOption<'_>],
    selected: &[ChosenOption],
) -> Result<(), String> {
    for (index, row) in selected.iter().enumerate() {
        let (_, cost) = (declarations.iter())
            .find(|(option, _)| *option == row.option)
            .ok_or("foreign optional cost selection")?;
        if row.times == 0
            || row.times > 1 && !cost.repeats()
            || selected[..index]
                .iter()
                .any(|other| other.option.same(&row.option))
        {
            return Err("duplicate optional cost selection".into());
        }
    }
    if count_chosen(declarations, selected, |(key, _)| key.one_of()) > 1 {
        return Err("more than one of a required choice of costs".into());
    }
    // CR 118.9a.
    if count_chosen(declarations, selected, |(_, option)| option.alternative()) > 1 {
        return Err("more than one alternative cost".into());
    }
    Ok(())
}

fn count_chosen(
    declarations: &[KeyedOption<'_>],
    selected: &[ChosenOption],
    is: impl Fn(&KeyedOption<'_>) -> bool,
) -> usize {
    (declarations.iter())
        .filter(|row| is(row) && selected.iter().any(|chosen| chosen.option == row.0))
        .count()
}

/// CR 118.8, 601.2b: a finished announcement names one cost of a required
/// choice.
fn validate_announced_options(
    declarations: &[KeyedOption<'_>],
    selected: &[ChosenOption],
) -> Result<(), String> {
    if declarations.iter().any(|(key, _)| key.one_of())
        && count_chosen(declarations, selected, |(key, _)| key.one_of()) == 0
    {
        return Err("a required choice of costs is missing".into());
    }
    validate_cost_selections(declarations, selected)
}

impl RulesTxn {
    /// CR 601.2b: an original cast reads its alternative cost's printed
    /// condition once, when it is put on the stack, before it announces.
    #[inline]
    pub(super) fn record_alternative_condition(&mut self) -> Result<(), String> {
        record_alternative_condition(self)
    }

    /// Snapshot validation: the read-once record exists exactly when the
    /// entry's alternative cost has a printed condition (`passed` when it
    /// was selected). Replay authenticates it before any mana activation.
    #[inline]
    pub(super) fn validate_alternative_condition(
        &self,
        entry: &StackInstance,
    ) -> Result<(), String> {
        validate_alternative_condition(self, entry)
    }

    /// CR 118.9, 601.2b: the alternative costs the spell may announce.
    #[inline]
    pub(super) fn offers_alternative(&self, entry: &StackInstance) -> Result<bool, String> {
        offers_alternative(self, entry)
    }

    /// CR 601.2b-c: the options of which this spell needs one: those that let
    /// it be cast out of time (CR 601.3b), the one whose program is the only one with legal targets, or the
    /// extra that lets the spell choose the only number of modes it can.
    #[inline]
    pub(super) fn required_option(
        &self,
        entry: &StackInstance,
    ) -> Result<Option<Vec<OptionRef>>, String> {
        required_option(self, entry)
    }

    /// CR 118.9, 601.2b: every option this invocation announces at once, as
    /// its zone, permission and recorded condition allow. An option's place
    /// here is its name in the question. A copy keeps its original's choices
    /// (CR 707.10).
    #[inline]
    pub(super) fn optional_cost_declarations<'a>(
        &'a self,
        entry: &'a StackInstance,
    ) -> Result<Vec<KeyedOption<'a>>, String> {
        optional_cost_declarations(self, entry)
    }

    /// CR 601.2b, 601.2h: the declarations the caster may announce now.
    #[inline]
    pub(super) fn offered_optional_costs<'a>(
        &'a self,
        entry: &'a StackInstance,
    ) -> Result<Vec<KeyedOption<'a>>, String> {
        offered_optional_costs(self, entry, true)
    }

    /// Whether the announcement opens: the offer read over public facts
    /// only, so the caster's hand never shows through it.
    #[inline]
    pub(super) fn publicly_offered_optional_costs<'a>(
        &'a self,
        entry: &'a StackInstance,
    ) -> Result<Vec<KeyedOption<'a>>, String> {
        offered_optional_costs(self, entry, false)
    }

    #[inline]
    pub(super) fn validate_additional_cost_selection(
        &self,
        player: PlayerId,
        selected: &[ChosenOption],
    ) -> Result<(), String> {
        validate_additional_cost_selection(self, player, selected)
    }

    #[inline]
    pub(super) fn bind_additional_costs(&mut self, cast: Casting) -> Result<(), String> {
        bind_additional_costs(self, cast)
    }

    #[inline]
    pub(super) fn validate_additional_cost_entry(
        &self,
        entry: &StackInstance,
    ) -> Result<(), String> {
        validate_additional_cost_entry(self, entry)
    }
}

/// CR 601.2b, 702.103b: what permanents give the spell being announced, read
/// for each spell its options can still make it. None once they are announced.
fn open_gifts(
    txn: &RulesTxn,
    entry: &StackInstance,
    own: &[KeyedOption<'_>],
) -> Result<Option<GivenOptions>, String> {
    let Some(cast) = (entry.cast.as_ref()).filter(|_| spell_gifts::options_ahead(txn, entry))
    else {
        return Ok(None);
    };
    let definition = txn.stack_definition(entry)?;
    let forms = spell_gifts::Forms::open(definition, cast.late, own);
    // CR 118.9a: beside no other alternative.
    let instead = cast.base == cast::BasePrice::Printed && !txn.is_face_down(entry.source_id()?);
    let reads = |aura| match aura {
        true => spell_gifts::SpellCast::of_aura(txn, entry),
        false => spell_gifts::SpellCast::of(txn, entry),
    };
    GivenOptions::read(txn, definition, forms, instead, reads).map(Some)
}

/// [`open_gifts`] with no list of its own options at hand.
fn gifts(txn: &RulesTxn, entry: &StackInstance) -> Result<Option<GivenOptions>, String> {
    open_gifts(txn, entry, &own_options(txn, entry)?)
}

/// CR 601.2b, 702.103b: what only the bestowed Aura is given goes with the
/// option that makes it one, and what only the creature is given goes without
/// it: a rule for each such option in `offered`.
pub(super) fn aura_rules(
    txn: &RulesTxn,
    entry: &StackInstance,
    offered: &[KeyedOption<'_>],
) -> Result<Vec<JointRule>, String> {
    let (Some(bestow), Some(gifts)) = (
        offered.iter().position(|(_, option)| option.makes_aura()),
        gifts(txn, entry)?,
    ) else {
        return Ok(vec![]);
    };
    let rule = |(at, (key, option)): (usize, &KeyedOption<'_>)| {
        let (card, aura) = (gifts.has(false, key), gifts.has(true, key));
        // CR 118.9a: an alternative is apart from it already.
        if card == aura || option.alternative() {
            return None;
        }
        // Each payment takes one away from what bestow makes room for.
        let most = if option.repeats() {
            i64::from(u32::MAX)
        } else {
            1
        };
        let mut weights = vec![Quantity::zero(); offered.len()];
        weights[at] = (-1).into();
        weights[bestow] = if aura { most } else { -most }.into();
        let min = if aura { 0 } else { -most }.into();
        Some(JointRule::WeightAtLeast { weights, min })
    };
    Ok(offered.iter().enumerate().filter_map(rule).collect())
}

/// CR 601.2f, 702.103b: the game with `declared` announced for `entry`, when
/// that makes the spell an Aura, which changes what else applies to it.
pub(super) fn as_announced(
    txn: &RulesTxn,
    entry: &StackInstance,
    declared: &cast::Declaration,
) -> Result<Option<RulesTxn>, String> {
    if entry.declaration.options.is_some()
        || !entry.kind.is_spell()
        || !attachments::chooses_aura(txn.stack_definition(entry)?, declared.chosen())
    {
        return Ok(None);
    }
    let mut fork = txn.fork();
    let spell = (fork.rules_mut().stack.iter_mut())
        .find(|other| other.id == entry.id)
        .ok_or("missing announced spell")?;
    spell.declaration.options.clone_from(&declared.options);
    casting::respend_next_spell_rules(&mut fork, entry.id)?;
    Ok(Some(fork))
}

fn offered_optional_costs<'a>(
    txn: &'a RulesTxn,
    entry: &'a StackInstance,
    hand: bool,
) -> Result<Vec<KeyedOption<'a>>, String> {
    let payer = SpellPayer::of(txn, entry)?;
    let mut offered = Vec::new();
    let declarations = txn.optional_cost_declarations(entry)?;
    // CR 601.2c: nor one whose program lacks a target.
    let other = other_program(txn.stack_definition(entry)?);
    let blocked = match other {
        Some((key, program)) => program_obstacle(txn, entry, program)?.then_some(key),
        None => None,
    };
    // CR 118.9a: nothing stands beside an alternative cost the spell needs.
    let only = txn.required_option(entry)?.filter(|required| {
        let mut needed = (declarations.iter()).filter(|(key, _)| required.contains(key));
        !required.is_empty() && needed.all(|(_, cost)| cost.alternative())
    });
    let counted = txn.modal_declaration(entry)?.and_then(mode_count_option);
    for (key, cost) in &declarations {
        if blocked.is_some_and(|blocked| key.is(blocked))
            || cost.alternative() && only.as_ref().is_some_and(|only| !only.contains(key))
            || !key.opponent().is_none_or(|player| txn.is_live(player))
        {
            continue;
        }
        // CR 700.2: nor one that asks for more modes than can be chosen.
        let modes = counted.is_some_and(|counted| key.is(counted));
        if payer.pays(txn, cost, hand)?
            && target_payments(txn, entry, key, cost)? != Some(0)
            && (!modes || txn.modal_allows_optional_cost(entry, key)?)
        {
            offered.push((key.clone(), cost.clone()));
        }
    }
    // CR 601.2h: one of a choice has to be named even when none can be paid, and
    // the payment then reverses the cast.
    if !offered.iter().any(|(key, _)| key.one_of()) {
        offered.extend(declarations.into_iter().filter(|(key, _)| key.one_of()));
    }
    // CR 702.103b: what only the Aura is given needs a way to be one.
    if let Some(gifts) = gifts(txn, entry)? {
        let aura = offered.iter().any(|(_, cost)| cost.makes_aura());
        offered.retain(|(key, _)| {
            key.given().is_none() || gifts.has(false, key) || aura && gifts.has(true, key)
        });
    }
    Ok(offered)
}

/// CR 601.2b-c: how many payments of `cost` leave a legal target for each one
/// they add. `None` when the target count does not read them.
fn target_payments(
    txn: &RulesTxn,
    entry: &StackInstance,
    key: &OptionRef,
    cost: &CastOption,
) -> Result<Option<u32>, String> {
    if !cost.repeats() || txn.modal_declaration(entry)?.is_some() {
        return Ok(None);
    }
    let program = txn.program_for(entry)?;
    let mut limit: Option<u32> = None;
    for spec in &program.targets {
        let Some(count) = (spec.number.computed_count())
            .filter(|_| !spec.number.is_optional())
            .and_then(|count| count.per_payment())
            .filter(|count| key.is_any(count.options))
        else {
            continue;
        };
        let members = txn.count_legal_targets(entry, spec)?;
        let most = members.saturating_sub(count.base).checked_div(count.each);
        limit = limit.into_iter().chain(most).min();
    }
    Ok(limit)
}

/// CR 601.2h, 702.157a: the most payments of each repeatable declaration the
/// caster may announce now, by its index in `offered`.
pub(super) fn repeat_limits(
    txn: &RulesTxn,
    entry: &StackInstance,
    offered: &[KeyedOption<'_>],
) -> Result<Vec<(u32, u32)>, String> {
    let payer = SpellPayer::of(txn, entry)?;
    let mut limits = vec![];
    for (index, (key, cost)) in (0..).zip(offered) {
        if !cost.repeats() {
            continue;
        }
        let objects = payer.times(txn, cost, true)?;
        let targets = target_payments(txn, entry, key, cost)?;
        let mana = api::most_payments(txn, entry, key);
        let symbols = costs::most_symbol_payments(txn, entry, key)?;
        let limits_met = [objects, targets, mana, symbols];
        let least = limits_met.into_iter().flatten().min();
        limits.extend(least.map(|n| (index, n)));
    }
    Ok(limits)
}

/// The printed condition an original cast reads as it announces.
fn announced_condition<'t>(
    txn: &'t RulesTxn,
    entry: &StackInstance,
) -> Result<Option<&'t mtg_contracts::kir::Cond>, String> {
    let Some(cast) = &entry.cast else {
        return Ok(None);
    };
    if matches!(cast.base, cast::BasePrice::Effect(_)) {
        return Ok(None);
    }
    let definition = txn.stack_definition(entry)?;
    Ok(
        alternative_cost_in_zone(txn, definition, cast.from, cast.permission.as_ref())
            .and_then(|(_, cost)| cost.when.as_ref()),
    )
}
fn record_alternative_condition(txn: &mut RulesTxn) -> Result<(), String> {
    let entry = txn.top()?;
    let Some(condition) = announced_condition(txn, entry)? else {
        return Ok(());
    };
    let values = txn.targeting_characteristics(entry)?;
    let context = modal::announcement_context(entry.controller, Some(&values));
    let evidence = txn.condition_evidence(&context, condition)?;
    txn.rules_mut()
        .stack
        .last_mut()
        .and_then(|entry| entry.cast.as_mut())
        .ok_or("missing announced spell")?
        .option_condition = Some(evidence);
    Ok(())
}
fn validate_alternative_condition(txn: &RulesTxn, entry: &StackInstance) -> Result<(), String> {
    let (condition, evidence) = match (
        announced_condition(txn, entry)?,
        (entry.cast.as_ref()).and_then(|cast| cast.option_condition.as_ref()),
    ) {
        (None, None) => return Ok(()),
        (Some(condition), Some(evidence)) => (condition, evidence),
        _ => return Err("alternative condition receipt presence invariant".into()),
    };
    let values = txn.targeting_characteristics(entry)?;
    let context = modal::announcement_context(entry.controller, Some(&values));
    txn.validate_condition_evidence(&context, condition, evidence)?;
    let definition = txn.stack_definition(entry)?;
    if !evidence.passed
        && let Some((key, _)) = definition.alternative()
        && entry.declaration.chose(key)
    {
        return Err("alternative cost selected under a failed condition".into());
    }
    // As for a mode condition: until the first mana activation (CR
    // 601.2g) or a departure (CR 800.4a) the board is the one read, so
    // replay authenticates the record; afterwards the receipt stands.
    // Turn history only grows, and nothing records a history event
    // before the first mana activation of this announcement.
    if modal::announcement_unchanged(txn, entry)
        && txn.condition_evidence(&context, condition)? != *evidence
    {
        return Err("alternative condition differs from the announcement board".into());
    }
    Ok(())
}
fn offers_alternative(txn: &RulesTxn, entry: &StackInstance) -> Result<bool, String> {
    let options = txn.optional_cost_declarations(entry)?;
    Ok(options.iter().any(|(_, option)| option.alternative()))
}
fn required_option(
    txn: &RulesTxn,
    entry: &StackInstance,
) -> Result<Option<Vec<OptionRef>>, String> {
    let definition = txn.stack_definition(entry)?;
    let declared = |is: &dyn Fn(&KeyedOption<'_>) -> bool| {
        let options = txn.optional_cost_declarations(entry)?;
        let names = options.into_iter().filter(is).map(|(name, _)| name);
        Ok(Some(names.collect()))
    };
    let late = entry.cast.as_ref().is_some_and(|cast| cast.late);
    if definition.characteristics.payable_cost().is_none()
        && entry
            .cast_facts()?
            .base
            .is_mana_cost(txn, entry.permission())
    {
        return declared(&|(_, option)| {
            option.alternative() && (!late || proposals::allows_late(option))
        });
    }
    if late {
        return declared(&|(_, option)| proposals::allows_late(option));
    }
    // CR 118.9a: the way its permission says it is cast.
    if let Some(keyword) = casting::permission_keyword(txn, entry.permission()) {
        return declared(&|(_, option)| option.keyword == Some(keyword));
    }
    let (player, source) = (entry.controller, entry.source_id()?);
    if let Some((key, _)) = other_program(definition) {
        let base = definition.spell.as_ref().ok_or("missing spell program")?;
        let options = txn.optional_cost_declarations(entry)?;
        if options.iter().any(|(option, _)| option.is(key)) && program_obstacle(txn, entry, base)? {
            return declared(&|(name, _)| name.is(key));
        }
    }
    if let Some(modal) = &definition.modal_spell
        && let Some(key) = mode_count_option(modal)
        && entry.declaration.options.is_none()
    {
        let values = txn.targeting_characteristics(entry)?;
        let selection = |chosen: &[ChosenOption]| {
            txn.modal_has_selection(modal, player, &values, Some(source), chosen, Some(entry))
        };
        if !selection(&[])? && selection(&[ChosenOption::printed(key)])? {
            return declared(&|(name, _)| name.is(key));
        }
    }
    Ok(None)
}
/// CR 700.2, 702.33d: the one option that changes how many modes are chosen.
pub(super) fn mode_count_option(modal: &mtg_contracts::ModalSpell) -> Option<CastOptionKey> {
    match &modal.conditional_count.as_ref()?.condition {
        mtg_contracts::ModalCountCondition::ChosenOption { chosen_options } => {
            match chosen_options[..] {
                [key] => Some(key),
                _ => None,
            }
        }
        mtg_contracts::ModalCountCondition::Board(_) => None,
    }
}
/// CR 601.2c, 612: the one option that gives the spell another program, which
/// can have targets when the printed one has none.
pub(super) fn other_program(definition: &Definition) -> Option<(CastOptionKey, &SpellProgram)> {
    (definition.keyed_cast_options()).find_map(|(key, option)| Some((key, option.program()?)))
}
/// Whether the spell being announced couldn't choose targets for `program`.
fn program_obstacle(
    txn: &RulesTxn,
    entry: &StackInstance,
    program: &SpellProgram,
) -> Result<bool, String> {
    let definition = txn.stack_definition(entry)?;
    let printed = &definition.characteristics;
    let (player, source) = (entry.controller, entry.source_id()?);
    let aura = attachments::as_bestowed(txn.current(source)?, definition)
        .filter(|_| definition.spell.as_ref() != Some(program));
    let values = match &aura {
        Some(aura) => txn.proposal_characteristics(aura, printed)?,
        None => std::borrow::Cow::Borrowed(printed),
    };
    Ok((txn.spell_proposal_obstacle(program, player, &values, source)?).is_some())
}
fn optional_cost_declarations<'a>(
    txn: &'a RulesTxn,
    entry: &'a StackInstance,
) -> Result<Vec<KeyedOption<'a>>, String> {
    let mut options = own_options(txn, entry)?;
    if entry.kind.is_spell() && entry.cast.is_some() {
        match open_gifts(txn, entry, &options)? {
            Some(gifts) => options.extend(gifts.either()),
            None => options.extend(taken_gifts(entry.declaration.chosen())),
        }
    }
    Ok(options)
}
/// [`optional_cost_declarations`] without what permanents give the spell.
fn own_options<'a>(
    txn: &'a RulesTxn,
    entry: &'a StackInstance,
) -> Result<Vec<KeyedOption<'a>>, String> {
    if !entry.kind.is_spell() {
        return Ok(vec![]);
    }
    let definition = txn.stack_definition(entry)?;
    let chosen = entry.declaration.chosen();
    let Some(cast) = &entry.cast else {
        return Ok(nameable_options(definition, chosen));
    };
    let effect = matches!(cast.base, cast::BasePrice::Effect(_));
    Ok(if effect {
        // CR 118.9a: the resolving effect's cost is already this
        // spell's one alternative cost.
        (definition.keyed_cast_options())
            .filter(|(_, option)| option.announced_extra())
            .flat_map(|option| offers(txn.seating(), option, entry.controller))
            .chain(choices_of_cost(definition))
            .collect()
    } else {
        // CR 601.2b: the condition was read once, as the cast announced.
        let holds = |_: &_| {
            let read = cast.option_condition.as_ref();
            read.map(|evidence| evidence.passed)
                .ok_or_else(|| "alternative condition receipt presence invariant".into())
        };
        let place = proposals::CastPlace {
            player: entry.controller,
            from: cast.from,
            permission: cast.permission.as_ref(),
            late: cast.late,
            as_printed: cast.as_printed,
        };
        proposals::options_for(txn, definition, &place, holds)?
    })
}
fn validate_additional_cost_selection(
    txn: &RulesTxn,
    player: PlayerId,
    selected: &[ChosenOption],
) -> Result<(), String> {
    let top = txn.top()?;
    if top.controller != player || !top.kind.is_spell() || top.declaration.options.is_some() {
        return Err("stale optional cost selection".into());
    }
    if txn
        .required_option(top)?
        .is_some_and(|needed| !selected.iter().any(|row| needed.contains(&row.option)))
    {
        return Err("a legal announcement requires another option".into());
    }
    let offered = txn.offered_optional_costs(top)?;
    for (index, limit) in repeat_limits(txn, top, &offered)? {
        let (key, _) = &offered[index as usize];
        if (selected.iter()).any(|row| row.option == *key && row.times > limit) {
            return Err("optional cost announced more often than it can be paid".into());
        }
    }
    // CR 702.103b: each gift is one to the spell these options make it.
    if let Some(gifts) = gifts(txn, top)? {
        let aura = attachments::chooses_aura(txn.stack_definition(top)?, selected);
        let stray =
            |row: &ChosenOption| row.option.given().is_some() && !gifts.has(aura, &row.option);
        if selected.iter().any(stray) {
            return Err("an option another form of this spell is given".into());
        }
    }
    validate_announced_options(&offered, selected)
}
fn bind_additional_costs(txn: &mut RulesTxn, cast: Casting) -> Result<(), String> {
    if open_pick(txn, txn.top()?)?.is_some() {
        return picks::bind_open_pick(txn, cast);
    }
    let input = txn
        .rules_mut()
        .pending
        .take()
        .ok_or("missing optional cost input")?;
    // The answer names each option as the offer did.
    let declarations = txn.optional_cost_declarations(txn.top()?)?;
    let selected = (input.cast_options()?.into_iter())
        .map(|id| {
            (declarations.get(id as usize).map(|(key, _)| key.clone()))
                .ok_or("foreign optional cost selection")
        })
        .collect::<Result<Vec<_>, _>>()?;
    let selected = ChosenOption::rows(selected);
    txn.validate_additional_cost_selection(input.player, &selected)?;
    declare_options(txn, selected)?;
    txn.rules_mut().frame = txn.spell_announcement_frame(cast)?;
    Ok(())
}
/// CR 601.2b: write the chosen options, and the price they stand in place of.
pub(super) fn declare_options(
    txn: &mut RulesTxn,
    selected: Vec<ChosenOption>,
) -> Result<(), String> {
    let entry = (txn.rules_mut().stack.last_mut()).ok_or("missing optional cost invocation")?;
    entry.declaration.options = Some(selected);
    let entry = txn.top()?;
    let (id, base) = (entry.id, announced_base(txn, entry)?);
    if attachments::chooses_aura(txn.stack_definition(entry)?, entry.declaration.chosen()) {
        casting::respend_next_spell_rules(txn, id)?;
    }
    (txn.rules_mut().stack.last_mut())
        .and_then(|entry| entry.cast.as_mut())
        .ok_or("missing optional cost invocation")?
        .base = base;
    Ok(())
}

/// CR 118.9a: the base price of `entry` with the options chosen so far.
pub(super) fn announced_base(
    txn: &RulesTxn,
    entry: &StackInstance,
) -> Result<cast::BasePrice, String> {
    let cast = entry.cast_facts()?;
    let effect = match &cast.base {
        cast::BasePrice::Effect(cost) => Some(cost),
        _ => None,
    };
    costs::base_price(
        txn,
        entry.source_id()?,
        cast.from,
        cast.permission.as_ref(),
        effect,
        entry.declaration.chosen(),
    )
}
/// Each option a permanent gave is the one its card gives such a spell, and
/// each chosen opponent is a player.
pub(super) fn validate_gifts(
    txn: &RulesTxn,
    definition: &Definition,
    selected: &[ChosenOption],
) -> Result<(), String> {
    let valid = |row: &ChosenOption| match &row.option {
        OptionRef::Granted(given) => given.valid(txn, definition),
        OptionRef::Choosing { opponent, .. } => txn.seating().has(*opponent),
        OptionRef::Printed(_) => true,
    };
    if !selected.iter().all(valid) {
        return Err("a given cast option differs from its card's".into());
    }
    Ok(())
}

fn validate_additional_cost_entry(txn: &RulesTxn, entry: &StackInstance) -> Result<(), String> {
    let declarations = txn.optional_cost_declarations(entry)?;
    picks::validate_picks(txn, entry)?;
    let Some(selected) = &entry.declaration.options else {
        return if declarations.is_empty()
            || entry.payment.paid.is_none()
                && !txn.is_spell_copy(entry)
                && (matches!(&txn.state.rules.frame, Frame::AdditionalCosts {cast} | Frame::ChooseModes {cast} if cast.stack_id == entry.id)
                    || matches!(
                        txn.state.rules.frame,
                        Frame::Fault { .. } | Frame::Finished { .. }
                    ))
        {
            Ok(())
        } else {
            Err("missing optional cost announcement identity".into())
        };
    };
    if !entry.kind.is_spell() {
        return Err("optional cost declaration/selection/locked total invariant".into());
    }
    let definition = txn.stack_definition(entry)?;
    validate_gifts(txn, definition, selected)?;
    if entry.cast.as_ref().is_some_and(|cast| cast.late)
        && !(selected.iter())
            .filter_map(|row| row.option.resolve(definition))
            .any(proposals::allows_late)
    {
        return Err("a spell cast out of time lacks the option that allows it".into());
    }
    validate_announced_options(&declarations, selected)
}
