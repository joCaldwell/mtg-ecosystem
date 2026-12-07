//! Immediate mana abilities (CR 106, 605).
//!
//! A mana ability resolves immediately, without the stack and without
//! targets (CR 605.1a, 605.3b). Its production and costs are typed
//! [`ManaAbility`](crate::ManaAbility) fields; the rest of its printed effect
//! is a list of checked riders performed after the mana is added.
//! A tap symbol can accompany a chosen-object cost. Written taps work
//! with any-color production, and sacrifices work with fixed production
//! (CR 302.6, 605.3a, 701.21).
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
            hits,
        }) if matches!(hits.as_slice(), [DamageHit { to, amount }]
            if matches!(to.as_slice(), [DamageTo::Ref { who }] if controller(who))
                && positive(amount)) =>
        {
            Ok(())
        }
        Node::Do(Verb::GainLife {
            player: PlayerExpr::Is { who },
            amount,
        }) if controller(who) && positive(amount) => Ok(()),
        _ => unaudited("mana ability rider"),
    }
}

/// CR 605.1b, 605.4a: these occurrences happen independently of
/// activating or resolving a mana ability or adding mana.
fn stack_mana_trigger(pattern: &EventPattern) -> bool {
    pattern.alternatives().all(|event| {
        matches!(
            event,
            EventPattern::StepBegins { .. }
                | EventPattern::Attacks { .. }
                | EventPattern::AttackDeclaration { .. }
                | EventPattern::AttacksAlone { .. }
                | EventPattern::AttacksWithGreaterPower { .. }
                | EventPattern::AttacksUnblocked { .. }
        )
    })
}

impl Walk<'_, '_> {
    /// CR 608.2h: the production reads a public count or a named counter
    /// balance once. An immediate producer cannot read its departed source.
    fn mana_count(
        &self,
        symbols: &[Color],
        count: &Amount,
        immediate: Option<&ManaAbility>,
    ) -> Result<(), KirError> {
        if symbols.is_empty() {
            return unaudited("empty repeated mana bundle");
        }
        let operand = match count {
            Amount::Times { factor, of } if *factor > Quantity::from(1) => of,
            count => count,
        };
        match operand {
            Amount::Count {
                set: SetExpr::Matching { zone, filter },
            } if immediate.is_some() => match zone {
                ZoneExpr::Battlefield | ZoneExpr::Graveyards => Self::audited_filter(zone, filter)?,
                ZoneExpr::Graveyard { of } if *of == PlayerExpr::you(Context::Activated) => {
                    Self::audited_filter(&ZoneExpr::Graveyards, filter)?;
                }
                _ => return unaudited("counted mana zone"),
            },
            Amount::Count { .. } => {}
            Amount::CountersOn {
                object: Ref::Source,
                counter: Some(counter),
            } if counter.admitted() => {
                if let Some(a) = immediate
                    && (a.costs.0.as_slice() != [crate::CostTerm::TapSource]
                        || !a.hybrid_mana.is_empty())
                {
                    return unaudited("source-counter mana requires a tap-only cost");
                }
            }
            _ => return unaudited("mana amount"),
        };
        self.audit_verb_amount(count)
    }

    pub(super) fn stack_mana_output(
        &self,
        player: &PlayerExpr,
        production: &ManaProduction,
        rule: Option<&crate::ManaUnitRule>,
    ) -> Result<(), KirError> {
        if self
            .env
            .event
            .is_some_and(|event| event.pattern().taps_for_mana())
        {
            // CR 605.4a, 608.2c: the one player instructed to add mana
            // is the chooser. All role expressions are checked by the walk.
            let recipient = player.is_you()
                || matches!(
                    player,
                    PlayerExpr::Is {
                        who: Ref::EventPlayer {
                            role: EventPlayerRole::ActivatingPlayer
                                | EventPlayerRole::ControllerOfEventObject
                        }
                    }
                );
            return if recipient
                && rule.is_none()
                && matches!(
                    production,
                    ManaProduction::AnyColor
                        | ManaProduction::Fixed { .. }
                        | ManaProduction::EventProducedType {}
                ) {
                Ok(())
            } else {
                unaudited("mana-production:immediate-body")
            };
        }
        if *player != PlayerExpr::you(self.env.context) {
            return unaudited("unbound mana recipient");
        }
        if self.env.context == Context::Triggered
            && !self
                .env
                .event
                .is_some_and(|event| stack_mana_trigger(event.pattern()))
        {
            return unaudited("trigger mana origin");
        }
        if let Some(rule) = rule
            && (!rule.valid_production()
                || rule.reads_creature_type_choice()
                || matches!(&rule.on_spend, Some(crate::ManaSpendEffect::Trigger { .. })))
        {
            return unaudited("unbound mana unit rule");
        }
        match production {
            ManaProduction::Fixed { symbols } if !symbols.is_empty() => Ok(()),
            ManaProduction::Repeated { symbols, count } => self.mana_count(symbols, count, None),
            _ => unaudited("unbound mana production choice"),
        }
    }
}

/// Check production and riders, then qualify the activation executor.
/// Only the single-color and fixed-bundle production paths and their
/// reviewed payment routes have earned the capability's higher tiers.
pub fn mana_ability_tiers(a: &ManaAbility) -> Result<Tiers, KirError> {
    let chosen_counter_removal = a.costs.chosen_counter_removal().is_some();
    if chosen_counter_removal
        && (!a.costs.validate_terms(FunctioningZone::Battlefield, true)
            || !a.hybrid_mana.is_empty()
            || a.production.counter_removal_color().is_none())
    {
        return unaudited("chosen counter removal mana activation");
    }
    let reviewed_production = match &a.production {
        ManaProduction::Fixed { .. }
        | ManaProduction::AnyColor
        | ManaProduction::CommanderColor
        | ManaProduction::SourceChosenColor => true,
        ManaProduction::Repeated { symbols, count } => {
            let env = Env {
                in_combat: false,
                granted: false,
                context: Context::Activated,
                source_zone: FunctioningZone::Battlefield,
                targets: &[],
                event: None,
                announced_x: false,
                single_cost_object: false,
                chosen_counter_removal,
            };
            let mut walk = Walk::new(&env);
            Walk::amount(&mut walk, count)?;
            if !chosen_counter_removal {
                walk.mana_count(symbols, count, Some(a))?;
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
        ManaProduction::EventProducedType {} => return unaudited("unbound event mana production"),
    };
    a.riders.iter().try_for_each(mana_rider)?;
    Ok(
        if reviewed_production
            && a.spend_restriction.is_none()
            && a.costs.mana().is_none()
            && a.hybrid_mana.is_empty()
            && a.costs.life().is_none()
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
        && a.costs.0.as_slice() == [crate::CostTerm::TapSource]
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
