use super::cell;
use super::programs::validate_program;
use crate::kir::PaidObjects;
use crate::*;

pub(super) fn check_printed_mana(d: &Definition) -> Result<(), String> {
    for a in &d.mana_abilities {
        kir::check_printed_mana(d, a)?;
        if let Some(p) = &a.then {
            validate_program(
                &d.cast_options,
                p,
                kir::Context::Activated,
                FunctioningZone::Battlefield,
                None,
                false,
                false,
                PaidObjects::None,
                false,
                false,
                false,
                kir::Links::of(d),
                false,
            )?;
        }
    }
    Ok(())
}

/// CR 106.6, 603.7a: a "when that mana is spent" trigger is the delayed
/// trigger one mana ability of this face creates for each unit it adds.
/// It exists only through that ability, carries no restriction of its own
/// and is named by exactly one ability; that ability names an existing one.
pub(super) fn mana_spent_triggers(d: &Definition) -> Result<(), String> {
    let creates = |m: &ManaAbility| match m
        .spend_restriction
        .as_ref()
        .and_then(|r| r.on_spend.as_ref())
    {
        Some(crate::ManaSpendEffect::Trigger { ability, .. }) => Some(*ability as usize),
        _ => None,
    };
    // CR 603.7e: the source is the activated permanent; a sacrificed one
    // would name a later incarnation.
    if d.mana_abilities
        .iter()
        .any(|m| creates(m).is_some() && m.cost().terms.source_act(kir::Act::Sacrifice))
    {
        return cell("trigger", "mana_spent:sacrifice");
    }
    // CR 603.7a, 106.6a: the printed creator adds one unit, and each
    // additional unit from a multiplier carries the same spend effect.
    let one_unit = |p: &ManaProduction| {
        p.instead.is_none()
            && p.options.iter().all(|option| {
                matches!(option.as_slice(), [output]
                    if output.amount.as_fixed() == Some(&Quantity::from(1))
                        && (output.split != ManaSplit::Each
                            || output.colors.listed().is_some_and(|symbols| symbols.len() == 1)))
            })
    };
    if d.mana_abilities
        .iter()
        .any(|m| creates(m).is_some() && !one_unit(&m.production))
    {
        return cell("trigger", "mana_spent:units");
    }
    for created in d.mana_abilities.iter().filter_map(creates) {
        if !d.triggered.get(created).is_some_and(|a| {
            matches!(
                a.condition.event(),
                Some(kir::EventPattern::ManaSpent { .. })
            )
        }) {
            return cell("trigger", "mana_spent:missing");
        }
    }
    for (index, a) in d.triggered.iter().enumerate() {
        let spent = matches!(
            a.condition.event(),
            Some(kir::EventPattern::ManaSpent { .. })
        );
        let creators = d
            .mana_abilities
            .iter()
            .filter(|m| creates(m) == Some(index))
            .count();
        if spent
            && (creators != 1
                || a.condition.once_each_turn()
                || a.condition.turn().is_some()
                || a.condition.intervening_if().is_some()
                || a.modal.is_some())
        {
            return cell("trigger", "mana_spent:creator");
        }
    }
    Ok(())
}
