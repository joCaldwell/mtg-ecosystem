//! CR 601.2b/f and 702.33d/e: announcement declarations persist on this exact
//! invocation. A spell copy retains those decisions under CR 707.10.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;

/// CR 118.9a: a cast under a permission whose own cost is an alternative
/// takes no printed alternative.
pub(super) fn alternative_cost_in_zone<'d>(
    txn: &RulesTxn,
    definition: &'d Definition,
    zone: Zone,
    permission: Option<&casting::PlayPermissionId>,
) -> Option<&'d OptionalCostDeclaration> {
    let granted = permission.is_some_and(|id| {
        txn.permission_cost(id)
            .is_none_or(|cost| cost.alternative.is_none())
    });
    if matches!(zone, Zone::Hand { .. } | Zone::Command { .. })
        || ((zone == Zone::Exile || granted)
            && definition.alternative_cost.as_ref().is_some_and(|cost| {
                cost.identity == mtg_contracts::SPECTACLE_COST
                    || definition.alternative_spell.is_some()
            }))
    {
        definition
            .alternative_cost
            .as_ref()
            .filter(|cost| cost.identity != mtg_contracts::DISTURB_COST)
    } else {
        None
    }
}

/// CR 601.2b: each announcement must name a declaration offered by this
/// invocation. Only a repeatable declaration may occur more than once.
pub(super) fn validate_cost_selections<'a>(
    declarations: impl IntoIterator<Item = &'a OptionalCostDeclaration>,
    selected: &[String],
) -> Result<(), String> {
    let declarations = declarations.into_iter().collect::<Vec<_>>();
    let mut singles = BTreeSet::new();
    for identity in selected {
        let cost = declarations
            .iter()
            .find(|cost| cost.identity == *identity)
            .ok_or("foreign optional cost selection")?;
        if !cost.repeatable && !singles.insert(identity) {
            return Err("duplicate optional cost selection".into());
        }
    }
    Ok(())
}

impl RulesTxn {
    /// CR 601.2b: the alternative cost a proposed cast from `zone` could
    /// announce now, its printed condition read live (legality and quotes).
    #[inline]
    pub(super) fn alternative_cost_offer<'a>(
        &self,
        definition: &'a Definition,
        zone: Zone,
        player: PlayerId,
        permission: Option<&casting::PlayPermissionId>,
    ) -> Result<Option<&'a OptionalCostDeclaration>, String> {
        alternative_cost_offer(self, definition, zone, player, permission)
    }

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

    /// CR 118.9, 601.2b: the printed alternative cost an original cast may
    /// announce under its zone permission. A graveyard cast already uses
    /// its casting route (CR 118.9a). A copy retains the original's
    /// announcement (CR 707.10).
    #[inline]
    pub(super) fn offered_alternative_cost(
        &self,
        entry: &StackInstance,
    ) -> Result<Option<&OptionalCostDeclaration>, String> {
        offered_alternative_cost(self, entry)
    }

    /// CR 601.2b–c: a targetless alternative can be the only legal way to
    /// announce this spell. Offer its cost in a required slot in that case.
    #[inline]
    pub(super) fn required_alternative_cost<'a>(
        &'a self,
        entry: &StackInstance,
    ) -> Result<Option<&'a str>, String> {
        required_alternative_cost(self, entry)
    }

    /// CR 601.2b: every optional cost this invocation announces at once:
    /// its additional costs, then any offered alternative cost.
    #[inline]
    pub(super) fn optional_cost_declarations<'a>(
        &'a self,
        entry: &'a StackInstance,
    ) -> Result<Vec<&'a OptionalCostDeclaration>, String> {
        optional_cost_declarations(self, entry)
    }

    /// CR 601.2b, 601.2h: the declarations the caster may announce now.
    #[inline]
    pub(super) fn offered_optional_costs<'a>(
        &'a self,
        entry: &'a StackInstance,
    ) -> Result<Vec<&'a OptionalCostDeclaration>, String> {
        offered_optional_costs(self, entry, true)
    }

    /// Whether the announcement opens: the offer read over public facts
    /// only, so the caster's hand never shows through it.
    #[inline]
    pub(super) fn publicly_offered_optional_costs<'a>(
        &'a self,
        entry: &'a StackInstance,
    ) -> Result<Vec<&'a OptionalCostDeclaration>, String> {
        offered_optional_costs(self, entry, false)
    }

    #[inline]
    pub(super) fn validate_additional_cost_selection(
        &self,
        player: PlayerId,
        selected: &[String],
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
) -> Result<Vec<&'a OptionalCostDeclaration>, String> {
    let mut offered = Vec::new();
    // CR 601.2h: a payment binds one chosen cohort, so a graveyard route that
    // already chooses objects leaves none for an optional cost.
    let route_chooses = matches!(entry.cast_from, Zone::Graveyard { .. })
        && !txn.is_spell_copy(entry)
        && txn
            .graveyard_route_terms(txn.stack_definition(entry)?, entry.play_permission.as_ref())
            .iter()
            .any(|term| term.chosen_object().is_some());
    for cost in txn.optional_cost_declarations(entry)? {
        if route_chooses && cost.chosen_object().is_some()
            || !payable_in_full(txn, entry.controller, entry.source_id()?, cost, hand)?
            || target_payments(txn, entry, cost)? == Some(0)
        {
            continue;
        }
        if let Some((filter, ..)) = cost
            .terms
            .iter()
            .find_map(CostTerm::chosen_counter_placement)
            && (txn
                .counter_cost_choices(entry.controller, filter)
                .is_empty()
                || !txn.modal_allows_optional_cost(entry, &cost.identity)?)
        {
            continue;
        }
        offered.push(cost);
    }
    Ok(offered)
}

/// CR 119.4, 601.2h: a declaration is offered only if its life and chosen
/// objects can be paid in full.
pub(super) fn payable_in_full(
    txn: &RulesTxn,
    player: PlayerId,
    spell: ObjectId,
    cost: &OptionalCostDeclaration,
    hand: bool,
) -> Result<bool, String> {
    for amount in cost.terms.iter().filter_map(CostTerm::life) {
        if !txn.can_pay_life(player, amount)? {
            return Ok(false);
        }
    }
    Ok(object_payments(txn, player, spell, cost, hand)? != Some(0))
}

/// CR 601.2b, 601.2h: how often `player` has the objects to pay `cost`, each
/// payment choosing its own; none when no payment is bounded so. The spell is
/// on the stack as it pays (CR 601.2a), so it is never its own chosen object.
/// `hand` admits the caster's own hand cards, which only the caster's option
/// list and quote read.
fn object_payments(
    txn: &RulesTxn,
    player: PlayerId,
    spell: ObjectId,
    cost: &OptionalCostDeclaration,
    hand: bool,
) -> Result<Option<u32>, String> {
    let Some(chosen) = cost
        .chosen_object()
        .filter(|chosen| hand || !chosen.action.takes_hand_cards())
    else {
        return Ok(None);
    };
    let eligible = txn
        .eligible_cost_objects(player, spell, chosen, false, true)?
        .into_iter()
        .filter(|object| object.card != spell.card)
        .count();
    Ok(eligible
        .checked_div(chosen.least_count())
        .map(|payments| u32::try_from(payments).unwrap_or(u32::MAX)))
}

/// CR 601.2b-c: how many payments of `cost` leave a legal target for each one
/// they add. `None` when the target count does not read them.
fn target_payments(
    txn: &RulesTxn,
    entry: &StackInstance,
    cost: &OptionalCostDeclaration,
) -> Result<Option<u32>, String> {
    if !cost.repeatable || txn.modal_declaration(entry)?.is_some() {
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
        .filter(|count| count.identity == cost.identity && !program.has_optional_targets())
    else {
        return Ok(None);
    };
    let members = actions::entry_occurrence_members(txn, entry, &program.targets[0])?;
    let members = u32::try_from(members).unwrap_or(u32::MAX);
    Ok(members.saturating_sub(count.base).checked_div(count.each))
}

/// CR 702.157a: the most payments of each repeatable declaration the caster
/// may announce now, by its index in `offered`.
pub(super) fn repeat_limits(
    txn: &RulesTxn,
    entry: &StackInstance,
    offered: &[&OptionalCostDeclaration],
) -> Result<Vec<(u32, u32)>, String> {
    let mut limits = vec![];
    for (index, cost) in (0..).zip(offered) {
        if !cost.repeatable {
            continue;
        }
        let objects = object_payments(txn, entry.controller, entry.source_id()?, cost, true)?;
        let targets = target_payments(txn, entry, cost)?;
        limits.extend(
            objects
                .into_iter()
                .chain(targets)
                .min()
                .map(|n| (index, n)),
        );
    }
    Ok(limits)
}

fn alternative_cost_offer<'a>(
    txn: &RulesTxn,
    definition: &'a Definition,
    zone: Zone,
    player: PlayerId,
    permission: Option<&casting::PlayPermissionId>,
) -> Result<Option<&'a OptionalCostDeclaration>, String> {
    let Some(cost) = alternative_cost_in_zone(txn, definition, zone, permission) else {
        return Ok(None);
    };
    Ok(match &cost.condition {
        Some(condition) => txn
            .evaluate_condition(&modal::announcement_context(player), condition)?
            .then_some(cost),
        None => Some(cost),
    })
}
/// The printed condition an original cast reads as it announces.
fn announced_condition<'t>(
    txn: &'t RulesTxn,
    entry: &StackInstance,
) -> Result<Option<&'t mtg_contracts::kir::Cond>, String> {
    if !entry.kind.is_spell() || !entry.play_cost.is_printed() || txn.is_spell_copy(entry) {
        return Ok(None);
    }
    let definition = txn.stack_definition(entry)?;
    Ok(alternative_cost_in_zone(
        txn,
        definition,
        entry.cast_from,
        entry.play_permission.as_ref(),
    )
    .and_then(|cost| cost.condition.as_ref()))
}
fn record_alternative_condition(txn: &mut RulesTxn) -> Result<(), String> {
    let entry = txn.top()?;
    let Some(condition) = announced_condition(txn, entry)? else {
        return Ok(());
    };
    let evidence =
        txn.condition_evidence(&modal::announcement_context(entry.controller), condition)?;
    txn.rules_mut()
        .stack
        .last_mut()
        .ok_or("missing announced spell")?
        .alternative_condition = Some(evidence);
    Ok(())
}
fn validate_alternative_condition(txn: &RulesTxn, entry: &StackInstance) -> Result<(), String> {
    let (condition, evidence) = match (
        announced_condition(txn, entry)?,
        entry.alternative_condition.as_ref(),
    ) {
        (None, None) => return Ok(()),
        (Some(condition), Some(evidence)) => (condition, evidence),
        _ => return Err("alternative condition receipt presence invariant".into()),
    };
    let context = modal::announcement_context(entry.controller);
    txn.validate_condition_evidence(&context, condition, evidence)?;
    let definition = txn.stack_definition(entry)?;
    if !evidence.passed
        && entry
            .selected_additional_costs
            .as_ref()
            .is_some_and(|selected| {
                definition
                    .alternative_cost
                    .as_ref()
                    .is_some_and(|cost| selected.contains(&cost.identity))
            })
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
fn offered_alternative_cost<'txn>(
    txn: &'txn RulesTxn,
    entry: &StackInstance,
) -> Result<Option<&'txn OptionalCostDeclaration>, String> {
    if !entry.kind.is_spell() {
        return Ok(None);
    }
    let definition = txn.stack_definition(entry)?;
    Ok(if !entry.play_cost.is_printed() {
        // CR 118.9a: the resolving effect's cost is already this
        // spell's one alternative cost.
        None
    } else if txn.is_spell_copy(entry) {
        definition.alternative_cost.as_ref()
    } else {
        let Some(cost) = alternative_cost_in_zone(
            txn,
            definition,
            entry.cast_from,
            entry.play_permission.as_ref(),
        ) else {
            return Ok(None);
        };
        // CR 601.2b: the condition was read once, as the cast announced.
        match (&cost.condition, &entry.alternative_condition) {
            (None, None) => Some(cost),
            (Some(_), Some(evidence)) => evidence.passed.then_some(cost),
            _ => return Err("alternative condition receipt presence invariant".into()),
        }
    })
}
fn required_alternative_cost<'a>(
    txn: &'a RulesTxn,
    entry: &StackInstance,
) -> Result<Option<&'a str>, String> {
    let definition = txn.stack_definition(entry)?;
    if definition.alternative_spell.is_none() {
        return Ok(None);
    }
    let base = definition.spell.as_ref().ok_or("missing spell program")?;
    let alternative = txn.offered_alternative_cost(entry)?;
    if let Some(alternative) = alternative
        && txn
            .spell_proposal_obstacle(
                base,
                entry.controller,
                &definition.characteristics,
                entry.source_id()?,
            )?
            .is_some()
    {
        return Ok(Some(&alternative.identity));
    }
    Ok(None)
}
fn optional_cost_declarations<'a>(
    txn: &'a RulesTxn,
    entry: &'a StackInstance,
) -> Result<Vec<&'a OptionalCostDeclaration>, String> {
    let program = if entry.kind.is_spell() && txn.modal_declaration(entry)?.is_some() {
        txn.stack_definition(entry)?
            .spell
            .as_ref()
            .ok_or("missing modal base program")?
    } else {
        txn.program_for(entry)?
    };
    let mut declarations = program.optional_additional_costs.iter().collect::<Vec<_>>();
    declarations.extend(txn.offered_alternative_cost(entry)?);
    Ok(declarations)
}
fn validate_additional_cost_selection(
    txn: &RulesTxn,
    player: PlayerId,
    selected: &[String],
) -> Result<(), String> {
    let top = txn.top()?;
    let declarations = txn.optional_cost_declarations(top)?;
    if top.controller != player
        || !top.kind.is_spell()
        || declarations.is_empty()
        || top.selected_additional_costs.is_some()
    {
        return Err("stale optional cost selection".into());
    }
    if txn
        .required_alternative_cost(top)?
        .is_some_and(|id| !selected.iter().any(|selected| selected == id))
    {
        return Err("a legal announcement requires the alternative cost".into());
    }
    let offered = txn.offered_optional_costs(top)?;
    for (index, limit) in repeat_limits(txn, top, &offered)? {
        let identity = &offered[index as usize].identity;
        if selected.iter().filter(|id| *id == identity).count() > limit as usize {
            return Err("optional cost announced more often than it can be paid".into());
        }
    }
    validate_cost_selections(offered, selected)
}
fn bind_additional_costs(txn: &mut RulesTxn, cast: Casting) -> Result<(), String> {
    let input = txn
        .rules_mut()
        .pending
        .take()
        .ok_or("missing optional cost input")?;
    let selected = input.additional_costs()?;
    txn.validate_additional_cost_selection(input.player, &selected)?;
    txn.rules_mut()
        .stack
        .last_mut()
        .ok_or("missing optional cost invocation")?
        .selected_additional_costs = Some(selected);
    txn.rules_mut().frame = txn.spell_announcement_frame(cast)?;
    Ok(())
}
fn validate_additional_cost_entry(txn: &RulesTxn, entry: &StackInstance) -> Result<(), String> {
    let declarations = txn.optional_cost_declarations(entry)?;
    if declarations.is_empty() {
        return if entry.selected_additional_costs.is_none() {
            Ok(())
        } else {
            Err("optional cost selection without source declaration".into())
        };
    }
    let Some(selected) = &entry.selected_additional_costs else {
        return if entry.paid.is_none()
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
    validate_cost_selections(declarations, selected)
}
