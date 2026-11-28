//! Mana ability cells (CR 106, 605).
//!
//! A mana ability resolves immediately, without the stack and without
//! targets (CR 605.1a, 605.3b). Its production and costs are typed
//! [`ManaAbility`](crate::ManaAbility) fields; the rest of its printed effect
//! is a list of rider nodes, each admitted here under its own cell and
//! performed by the mana activation executor after the mana is added.
//! A printed any-color ability may use the shared chosen-object cost for
//! its tap symbol and a written tap of one untapped creature its activator
//! controls (CR 302.6, 605.3a).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;
use crate::{Definition, ManaAbility, ManaProduction, ManaReplacementCondition};

fn controller(who: &Ref) -> bool {
    *who == Ref::controller(Context::Activated)
}

/// CR 605.1a, 605.3b: one rider a mana ability performs as it resolves.
/// Admitted riders read only the ability's source and controller, so they
/// need no target, event or announced value:
/// - CR 120.3a, 120.2b: "[this] deals N damage to you", N >= 1;
/// - CR 119.3: "you gain N life", N >= 1.
pub fn mana_rider(node: &Node) -> Result<Cell, KirError> {
    let positive = |amount: &Amount| {
        amount
            .as_fixed()
            .is_some_and(|value| *value >= Quantity::from(1))
    };
    match node {
        Node::Do(Verb::Damage {
            source: Ref::Source,
            to: DamageTo::Ref { who },
            amount,
        }) if controller(who) && positive(amount) => Ok(Cell::ManaRiderDamageController),
        Node::Do(Verb::GainLife {
            player: PlayerExpr::Is { who },
            amount,
        }) if controller(who) && positive(amount) => Ok(Cell::ManaRiderGainLifeController),
        _ => unaudited("mana ability rider"),
    }
}

/// The cells a printed mana ability occupies beyond the reviewed tap-only
/// fixed, any-color and commander-color surface (`PermanentManaV1`).
pub fn mana_ability_cells(d: &Definition, a: &ManaAbility) -> Result<BTreeSet<Cell>, KirError> {
    let mut cells = BTreeSet::new();
    match &a.production {
        ManaProduction::Fixed { .. }
        | ManaProduction::AnyColor
        | ManaProduction::CommanderColor
        | ManaProduction::SourceChosenColor => {}
        ManaProduction::Counted {
            zone,
            filter,
            factor,
            ..
        } => {
            if *factor < Quantity::from(1) {
                return unaudited("counted mana factor");
            }
            match zone {
                ZoneExpr::Battlefield | ZoneExpr::Graveyards => {
                    super::Walk::audited_filter(zone, filter)?;
                }
                ZoneExpr::Graveyard { of } if *of == PlayerExpr::you(Context::Activated) => {
                    super::Walk::audited_filter(&ZoneExpr::Graveyards, filter)?;
                }
                _ => return unaudited("counted mana zone"),
            }
            cells.insert(Cell::ManaCounted);
        }
        ManaProduction::ChooseDevotion {} => {
            cells.insert(Cell::ManaChooseDevotion);
        }
        ManaProduction::Choose { .. } | ManaProduction::Bundles { .. } => {
            cells.insert(Cell::ManaChoose);
        }
        ManaProduction::LandsCouldProduce { .. } => {
            cells.insert(Cell::ManaLandsCouldProduce);
        }
        ManaProduction::Instead { original, .. } => {
            if !mana_replacement(a) {
                return unaudited("conditional mana production");
            }
            if !matches!(original.as_ref(), ManaProduction::Fixed { .. }) {
                cells.insert(Cell::ManaChoose);
            }
        }
    }
    if a.spend_restriction.is_some() {
        cells.insert(Cell::ManaSpendRestriction);
    }
    if a.costs.mana.is_some() || !a.hybrid_mana.is_empty() {
        cells.insert(Cell::ManaAbilityManaCost);
    }
    if !a.hybrid_mana.is_empty() {
        cells.insert(Cell::HybridManaCost);
    }
    if a.costs.pay_life.is_some() {
        cells.insert(Cell::ManaAbilityPayLife);
    }
    // CR 605.3a: the player chooses which of the source's mana abilities to
    // activate.
    if d.mana_abilities.len() > 1 {
        cells.insert(Cell::ManaAbilitySelection);
    }
    for rider in &a.riders {
        cells.insert(mana_rider(rider)?);
    }
    Ok(cells)
}

/// CR 614.15: a tap ability may replace its fixed bundle or its amount of
/// one chosen color. Both branches offer the same kind of announcement.
pub(crate) fn mana_replacement(a: &ManaAbility) -> bool {
    use ManaProduction::{AnyColor, Choose, Fixed, Instead};
    let Instead {
        condition,
        original,
        replacement,
    } = &a.production
    else {
        return false;
    };
    let condition_supported = match condition {
        ManaReplacementCondition::Controlled { condition } => matches!(
            ActivationCondition::of(condition),
            Ok(ActivationCondition::Controlled { filter, .. }) if filter.0.iter().all(|atom| {
                matches!(atom, Atom::ControlledBy { .. } | Atom::Type { .. } | Atom::Power { .. })
            })
        ),
        ManaReplacementCondition::LandPlayedThisTurn => true,
    };
    let colors = |p: &ManaProduction| match p {
        AnyColor => Some(vec![
            crate::Color::W,
            crate::Color::U,
            crate::Color::B,
            crate::Color::R,
            crate::Color::G,
        ]),
        Choose { colors, .. } => Some(colors.clone()),
        _ => None,
    };
    condition_supported
        && a.costs
            == (crate::PermanentActivationCosts {
                tap: true,
                ..Default::default()
            })
        && a.chosen_cost.is_none()
        && a.hybrid_mana.is_empty()
        && a.condition.is_none()
        && a.restriction.is_none()
        && a.riders.is_empty()
        && a.spend_restriction.is_none()
        && super::super::tiers::mana_production_supported(original)
        && super::super::tiers::mana_production_supported(replacement)
        && (matches!(
            (original.as_ref(), replacement.as_ref()),
            (Fixed { .. }, Fixed { .. })
        ) || colors(original).is_some_and(|first| colors(replacement) == Some(first)))
}
