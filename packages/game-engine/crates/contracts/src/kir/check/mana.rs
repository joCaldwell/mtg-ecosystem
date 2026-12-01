//! Immediate mana abilities (CR 106, 605).
//!
//! A mana ability resolves immediately, without the stack and without
//! targets (CR 605.1a, 605.3b). Its production and costs are typed
//! [`ManaAbility`](crate::ManaAbility) fields; the rest of its printed effect
//! is a list of checked riders performed after the mana is added.
//! A printed any-color ability may use the shared chosen-object cost for
//! its tap symbol and a written tap of one untapped creature its activator
//! controls (CR 302.6, 605.3a).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;
use crate::{ManaAbility, ManaProduction, ManaReplacementCondition};

fn controller(who: &Ref) -> bool {
    *who == Ref::controller(Context::Activated)
}

/// CR 605.1a, 605.3b: one rider a mana ability performs as it resolves.
/// Admitted riders read only the ability's source and controller, so they
/// need no target, event or announced value:
/// - CR 120.3a, 120.2b: "[this] deals N damage to you", N >= 1;
/// - CR 119.3: "you gain N life", N >= 1.
pub fn mana_rider(node: &Node) -> Result<(), KirError> {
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
        }) if controller(who) && positive(amount) => Ok(()),
        Node::Do(Verb::GainLife {
            player: PlayerExpr::Is { who },
            amount,
        }) if controller(who) && positive(amount) => Ok(()),
        _ => unaudited("mana ability rider"),
    }
}

/// Check production and riders, then qualify the activation executor.
/// Only the single-color and fixed-bundle production paths and their
/// reviewed payment routes have earned the capability's higher tiers.
pub fn mana_ability_tiers(a: &ManaAbility) -> Result<Tiers, KirError> {
    let reviewed_production = match &a.production {
        ManaProduction::Fixed { .. }
        | ManaProduction::AnyColor
        | ManaProduction::CommanderColor
        | ManaProduction::SourceChosenColor => true,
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
            false
        }
        ManaProduction::SourceCounters { .. } => {
            if a.costs
                != (crate::PermanentActivationCosts {
                    tap: true,
                    ..Default::default()
                })
                || a.chosen_cost.is_some()
                || !a.hybrid_mana.is_empty()
            {
                return unaudited("source-counter mana requires a tap-only cost");
            }
            false
        }
        ManaProduction::Instead { original, .. } => {
            if !mana_replacement(a) {
                return unaudited("conditional mana production");
            }
            matches!(original.as_ref(), ManaProduction::Fixed { .. })
        }
        ManaProduction::ChooseDevotion {}
        | ManaProduction::Choose { .. }
        | ManaProduction::Bundles { .. }
        | ManaProduction::LandsCouldProduce { .. } => false,
    };
    a.riders.iter().try_for_each(mana_rider)?;
    Ok(
        if reviewed_production
            && a.spend_restriction.is_none()
            && a.costs.mana.is_none()
            && a.hybrid_mana.is_empty()
            && a.costs.pay_life.is_none()
            && a.riders.is_empty()
        {
            Tiers::ALL
        } else {
            Tiers::EXECUTES
        },
    )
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
        // "if you control a [filter]", alone or joined: "an Urza's Mine and
        // an Urza's Power-Plant" (CR 205.3i).
        ManaReplacementCondition::Controlled { condition } => {
            check_cond(CondSite::Activation { source: false }, condition).is_ok()
                && controlled(condition)
        }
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

/// Each leaf counts battlefield permanents by control, type, subtype or
/// power, the facts the mana policy predicts (CR 205.3i).
fn controlled(condition: &Cond) -> bool {
    match condition {
        Cond::Not { condition } => controlled(condition),
        Cond::All { conditions } => conditions.iter().all(controlled),
        Cond::Exists {
            set:
                SetExpr::Matching {
                    zone: ZoneExpr::Battlefield,
                    filter,
                },
        }
        | Cond::Compare {
            left:
                Amount::Count {
                    set:
                        SetExpr::Matching {
                            zone: ZoneExpr::Battlefield,
                            filter,
                        },
                },
            right: Amount::Fixed { .. },
            ..
        } => filter.0.iter().all(|atom| {
            matches!(
                atom,
                Atom::ControlledBy { .. }
                    | Atom::Type { .. }
                    | Atom::Subtype { .. }
                    | Atom::Power { .. }
            )
        }),
        _ => false,
    }
}
