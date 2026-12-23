//! CR 601.2b/f and 702.33d/e: announcement declarations persist on this exact
//! invocation. A spell copy retains those decisions under CR 707.10.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use cast::OptionRef;
use chosen_cost::SpellPayer;
use std::borrow::Cow;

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
    (key, option): PrintedOption<'_>,
    caster: PlayerId,
) -> impl Iterator<Item = KeyedOption<'_>> {
    let opponents = (option.opponent.then_some(0..4).into_iter().flatten())
        .map(PlayerId)
        .filter(move |player| *player != caster)
        .map(move |opponent| OptionRef::Choosing { key, opponent });
    let plain = (!option.opponent).then_some(OptionRef::Printed(key));
    (plain.into_iter().chain(opponents)).map(|name| (name, Cow::Borrowed(option)))
}

/// The options `chosen` may name: the printed ones a spell announces and
/// those it was given and took.
pub(super) fn nameable_options<'a>(
    definition: &'a Definition,
    chosen: &'a [ChosenOption],
) -> Vec<KeyedOption<'a>> {
    (definition.keyed_cast_options())
        .filter(|(_, option)| option.announced() && !option.opponent)
        .map(printed)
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
    let own = (permission.and_then(|id| txn.permission_cost(id)))
        .is_some_and(|cost| cost.alternative.is_some());
    definition.alternative().filter(|(_, cost)| {
        matches!(zone, Zone::Hand { .. } | Zone::Command { .. })
            || ((zone == Zone::Exile || permission.is_some())
                && !own
                && cost.usable_from.is_empty())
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
    if chosen_branches(declarations, selected) > 1 {
        return Err("more than one of a required choice of costs".into());
    }
    Ok(())
}

fn chosen_branches(declarations: &[KeyedOption<'_>], selected: &[ChosenOption]) -> usize {
    (declarations.iter())
        .filter(|(key, option)| option.branch() && selected.iter().any(|row| row.option == *key))
        .count()
}

/// CR 118.8, 601.2b: a finished announcement names one branch of a required
/// choice between costs.
fn validate_announced_options(
    declarations: &[KeyedOption<'_>],
    selected: &[ChosenOption],
) -> Result<(), String> {
    if declarations.iter().any(|(_, option)| option.branch())
        && chosen_branches(declarations, selected) == 0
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

    /// CR 601.2b-c: the option this spell can't be announced without: the
    /// one whose program is the only one with legal targets, or the
    /// extra that lets the spell choose the only number of modes it can.
    #[inline]
    pub(super) fn required_option(
        &self,
        entry: &StackInstance,
    ) -> Result<Option<CastOptionKey>, String> {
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
    for (key, cost) in &declarations {
        if blocked.is_some_and(|blocked| key.is(blocked))
            || !key.opponent().is_none_or(|player| txn.is_live(player))
        {
            continue;
        }
        let placed = (cost.terms.iter()).any(|term| term.chosen_counter_placement().is_some());
        if payer.pays(txn, cost, hand)?
            && target_payments(txn, entry, key, cost)? != Some(0)
            && (!placed || txn.modal_allows_optional_cost(entry, key)?)
        {
            offered.push((key.clone(), cost.clone()));
        }
    }
    // CR 601.2h: one branch has to be named even when none can be paid, and
    // the payment then reverses the cast.
    if !offered.iter().any(|(_, cost)| cost.branch()) {
        offered.extend(declarations.into_iter().filter(|(_, cost)| cost.branch()));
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
    let Some(mtg_contracts::kir::VariableTargetCount::Computed { count }) =
        program.variable_target_count()
    else {
        return Ok(None);
    };
    let Some(count) = count
        .per_payment()
        .filter(|count| key.is_any(&count.options) && !program.has_optional_targets())
    else {
        return Ok(None);
    };
    let members = actions::entry_occurrence_members(txn, entry, &program.targets[0])?;
    let members = u32::try_from(members).unwrap_or(u32::MAX);
    Ok(members.saturating_sub(count.base).checked_div(count.each))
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
fn required_option(txn: &RulesTxn, entry: &StackInstance) -> Result<Option<CastOptionKey>, String> {
    let definition = txn.stack_definition(entry)?;
    if let Some(key) = late_option(definition, entry) {
        return Ok(Some(key));
    }
    let (player, source) = (entry.controller, entry.source_id()?);
    if let Some((key, _)) = other_program(definition) {
        let base = definition.spell.as_ref().ok_or("missing spell program")?;
        let options = txn.optional_cost_declarations(entry)?;
        if options.iter().any(|(option, _)| option.is(key)) && program_obstacle(txn, entry, base)? {
            return Ok(Some(key));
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
            return Ok(Some(key));
        }
    }
    Ok(None)
}
/// CR 601.3b: the option that lets a spell begun out of time be cast.
fn late_option(definition: &Definition, entry: &StackInstance) -> Option<CastOptionKey> {
    let late = entry.cast.as_ref().is_some_and(|cast| cast.late);
    Some(late.then(|| proposals::timed_option(definition))??.0)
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
    let printed = &txn.stack_definition(entry)?.characteristics;
    let (player, source) = (entry.controller, entry.source_id()?);
    Ok((txn.spell_proposal_obstacle(program, player, printed, source)?).is_some())
}
fn optional_cost_declarations<'a>(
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
    let mut options = if effect {
        // CR 118.9a: the resolving effect's cost is already this
        // spell's one alternative cost.
        (definition.keyed_cast_options())
            .filter(|(_, option)| option.announced_extra())
            .flat_map(|option| offers(option, entry.controller))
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
        };
        proposals::options_for(txn, definition, &place, holds)?
    };
    if !spell_gifts::options_ahead(txn, entry) {
        options.extend(taken_gifts(chosen));
    } else if spell_gifts::any_static(txn)
        && let Some(reads) = spell_gifts::SpellCast::of(txn, entry)?
    {
        // CR 118.9a: beside no other alternative.
        let instead =
            cast.base == cast::BasePrice::Printed && !txn.is_face_down(entry.source_id()?);
        options.extend(spell_gifts::given_options(
            txn, &reads, definition, instead,
        )?);
    }
    Ok(options)
}
/// CR 601.2b: the announced option, by its row, whose "any number" of objects
/// is still to be picked. A copy picks none (CR 707.10).
pub(super) fn open_pick<'t>(
    txn: &'t RulesTxn,
    entry: &'t StackInstance,
) -> Result<Option<(usize, &'t CastOption)>, String> {
    if entry.declaration.chosen().is_empty() || txn.is_spell_copy(entry) {
        return Ok(None);
    }
    let definition = txn.stack_definition(entry)?;
    let mut open = (entry.declaration.chosen().iter().enumerate())
        .filter(|(_, row)| row.picked.is_none())
        .filter_map(|(index, row)| Some((index, row.option.resolve(definition)?)));
    Ok(open.find(|(_, option)| picks_early(option)))
}

fn picks_early(option: &CastOption) -> bool {
    (option.chosen_object()).is_some_and(ChosenObjectCost::any_number)
}

/// CR 601.2b, 601.2h: the pick that is open, among objects that leave the
/// spell's other costs payable; none when there is no such object.
pub(super) fn open_pick_decision(
    txn: &RulesTxn,
    entry: &StackInstance,
) -> Result<Option<Decision<Rules>>, String> {
    let (row, option) = open_pick(txn, entry)?.ok_or("no cost is being picked")?;
    let cost = option.chosen_object().ok_or("missing picked cost")?;
    let Some((objects, rules)) = SpellPayer::of(txn, entry)?.any_number(txn, entry, (row, cost))?
    else {
        return Ok(None);
    };
    let count = objects.len();
    let mut decision = txn.pick_objects(
        entry.controller,
        chosen_cost::pick_reason(cost.action),
        objects,
        count,
    );
    if let Shape::Pick { slots, rules: own } = &mut decision.shape {
        slots[0].min = 1;
        *own = rules;
    }
    Ok(Some(decision))
}

/// CR 601.2f: what `objects`, picked for `option`, take off the price.
fn picked_reduction(option: &CastOption, objects: &[ObjectId]) -> Quantity {
    match option.less {
        Some(PaidReduction::Each(less)) => {
            let mut total = Quantity::from(objects.len() as i64);
            total.multiply(&Quantity::from(i64::from(less)));
            total
        }
        None => Quantity::zero(),
    }
}

fn bind_open_pick(txn: &mut RulesTxn, cast: Casting) -> Result<(), String> {
    let Some(input) = txn.rules_mut().pending.take() else {
        return chosen_cost::reverse_unpayable_choice(txn, cast, "additional cost not payable");
    };
    let mut objects = input.objects()?;
    objects.sort_unstable();
    let (row, option) = open_pick(txn, txn.top()?)?.ok_or("no cost is being picked")?;
    let less = picked_reduction(option, &objects);
    (txn.rules_mut().stack.last_mut())
        .and_then(|entry| entry.declaration.options.as_mut()?.get_mut(row))
        .ok_or("missing picked cost")?
        .picked = Some(cast::EarlyPick { objects, less });
    txn.rules_mut().frame = txn.spell_announcement_frame(cast)?;
    Ok(())
}

/// CR 601.2b: each announced "any number" has its objects, and no other
/// option does.
fn validate_picks(txn: &RulesTxn, entry: &StackInstance) -> Result<(), String> {
    let definition = txn.stack_definition(entry)?;
    for row in entry.declaration.chosen() {
        let option = (row.option.resolve(definition)).ok_or("foreign optional cost selection")?;
        let valid = row.picked.as_ref().is_none_or(|picked| {
            picks_early(option)
                && !txn.is_spell_copy(entry)
                && !picked.objects.is_empty()
                && picked.objects.windows(2).all(|pair| pair[0] < pair[1])
                && picked.less == picked_reduction(option, &picked.objects)
        });
        if !valid {
            return Err("optional cost pick invariant".into());
        }
    }
    let picking = matches!(&txn.state.rules.frame,
        Frame::AdditionalCosts { cast } if cast.stack_id == entry.id);
    let stopped = entry.payment.paid.is_none()
        && matches!(
            txn.state.rules.frame,
            Frame::Fault { .. } | Frame::Finished { .. }
        );
    if open_pick(txn, entry)?.is_some() != picking && !stopped {
        return Err("optional cost pick is missing".into());
    }
    Ok(())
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
        .is_some_and(|key| !selected.iter().any(|row| row.option.is(key)))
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
    validate_announced_options(&offered, selected)
}
fn bind_additional_costs(txn: &mut RulesTxn, cast: Casting) -> Result<(), String> {
    if txn.top()?.declaration.options.is_some() {
        return bind_open_pick(txn, cast);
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
    let base = announced_base(txn, txn.top()?)?;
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
        cast::BasePrice::Effect(cost) => cost,
        _ => &PlayCost::Printed,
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
        OptionRef::Choosing { opponent, .. } => opponent.0 < 4,
        OptionRef::Printed(_) => true,
    };
    if !selected.iter().all(valid) {
        return Err("a given cast option differs from its card's".into());
    }
    Ok(())
}

fn validate_additional_cost_entry(txn: &RulesTxn, entry: &StackInstance) -> Result<(), String> {
    let declarations = txn.optional_cost_declarations(entry)?;
    let Some(selected) = &entry.declaration.options else {
        return if declarations.is_empty()
            || entry.payment.paid.is_none()
                && !txn.is_spell_copy(entry)
                && (matches!(&txn.state.rules.frame, Frame::AdditionalCosts {cast} if cast.stack_id == entry.id)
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
    validate_picks(txn, entry)?;
    let definition = txn.stack_definition(entry)?;
    validate_gifts(txn, definition, selected)?;
    if late_option(definition, entry).is_some_and(|key| !entry.declaration.chose(key)) {
        return Err("a spell cast out of time lacks the option that allows it".into());
    }
    validate_announced_options(&declarations, selected)
}
