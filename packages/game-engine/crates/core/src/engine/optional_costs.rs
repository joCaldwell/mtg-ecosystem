//! CR 601.2b/f and 702.33d/e: announcement declarations persist on this exact
//! invocation. A spell copy retains those decisions under CR 707.10.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;

pub(super) fn alternative_cost_in_zone(
    definition: &Definition,
    zone: Zone,
    ordinary_graveyard: bool,
) -> Option<&OptionalCostDeclaration> {
    if matches!(zone, Zone::Hand { .. } | Zone::Command { .. })
        || ((zone == Zone::Exile || ordinary_graveyard)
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
    /// CR 702.137a, 800.4: count settled loss by any opponent this turn,
    /// including one who has subsequently left the game.
    /// https://magic.wizards.com/en/news/feature/ravnica-remastered-release-notes
    #[inline]
    pub(super) fn alternative_cost_offer<'a>(
        &self,
        definition: &'a Definition,
        zone: Zone,
        player: PlayerId,
        ordinary_graveyard: bool,
    ) -> Option<&'a OptionalCostDeclaration> {
        alternative_cost_offer(self, definition, zone, player, ordinary_graveyard)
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

    #[inline]
    pub(super) fn offered_optional_costs<'a>(
        &'a self,
        entry: &'a StackInstance,
    ) -> Result<Vec<&'a OptionalCostDeclaration>, String> {
        offered_optional_costs(self, entry)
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
) -> Result<Vec<&'a OptionalCostDeclaration>, String> {
    let mut offered = Vec::new();
    for cost in txn.optional_cost_declarations(entry)? {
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

fn alternative_cost_offer<'a>(
    txn: &RulesTxn,
    definition: &'a Definition,
    zone: Zone,
    player: PlayerId,
    ordinary_graveyard: bool,
) -> Option<&'a OptionalCostDeclaration> {
    alternative_cost_in_zone(definition, zone, ordinary_graveyard).filter(|cost| {
        cost.identity != mtg_contracts::SPECTACLE_COST
            || txn
                .read_history(
                    &mtg_contracts::kir::HistoryQuery {
                        aggregate: mtg_contracts::kir::HistoryAggregate::Exists {},
                        ..mtg_contracts::kir::HistoryQuery::count(
                            mtg_contracts::kir::HistoryWindow::Turn,
                            mtg_contracts::kir::HistoryEvent::Life { gain: false },
                            mtg_contracts::kir::HistoryPlayer::Opponents,
                        )
                    },
                    history_query::HistoryContext::for_controller(player),
                )
                .is_ok_and(|count| count > Quantity::zero())
    })
}
fn offered_alternative_cost<'txn>(
    txn: &'txn RulesTxn,
    entry: &StackInstance,
) -> Result<Option<&'txn OptionalCostDeclaration>, String> {
    if !entry.kind.is_spell() {
        return Ok(None);
    }
    let definition = txn.stack_definition(entry)?;
    Ok(if entry.without_mana_cost {
        // CR 118.9a: casting without paying the mana cost is already
        // this spell's one alternative cost.
        None
    } else if txn.is_spell_copy(entry) {
        definition.alternative_cost.as_ref()
    } else {
        txn.alternative_cost_offer(
            definition,
            entry.cast_from,
            entry.controller,
            entry.play_permission.is_some(),
        )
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
            .spell_proposal_obstacle(base, entry.controller, &definition.characteristics)?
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
    validate_cost_selections(txn.offered_optional_costs(top)?, selected)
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
