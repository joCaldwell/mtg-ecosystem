//! CR 602.1b, 602.5, 602.5b-d, 307.5 and 508.1 (2026-09-25). The printed
//! restriction is a permission gate, separate from the cost and effect.
//! "Activate only if [condition]" reads the current game state as the
//! activation begins (CR 602.5). The block account proves the restriction
//! sentence is printed exactly when the typed restriction is present; this
//! module lowers that typed reading or rejects it.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;
use kir::{Atom, Cmp, Cond};

fn reject() -> Failure {
    unsupported("restriction", "unsupported activation restriction")
}

/// Binds a printed player path ("/restriction/condition/who") to a kernel
/// player through the block's resolution.
pub(super) type PlayerAt<'a> = dyn Fn(&str) -> Result<Option<PlayerExpr>, Failure> + 'a;

#[derive(Default)]
struct Terms {
    timing: Option<SpellTiming>,
    window: Option<ActivationWindow>,
    once_each_turn: bool,
    condition: Option<Cond>,
}

pub(super) fn lower(
    source: Option<serde_json::Value>,
    player: &PlayerAt<'_>,
) -> Result<(SpellTiming, Option<ActivationRestriction>), Failure> {
    let Some(source) = source else {
        return Ok((SpellTiming::Instant, None));
    };
    let source: ast::ActivationRestriction = typed(&source, "restriction").map_err(|_| reject())?;
    if let ast::ActivationRestriction::ActivationLimit(limit) = &source {
        // CR 602.5b: "no more than N times each turn"; once is its own term.
        let ast::ActivationRestrictionActivationLimit { maximum, period } = limit.as_ref();
        require(*period == ast::ActivationRestrictionActivationLimitPeriod::Turn)?;
        let n = u32::try_from(*maximum)
            .ok()
            .filter(|n| *n >= 2)
            .ok_or_else(reject)?;
        return Ok((
            SpellTiming::Instant,
            Some(ActivationRestriction {
                window: None,
                once_each_turn: false,
                times_each_turn: Some(n),
                condition: None,
            }),
        ));
    }
    let mut terms = Terms::default();
    if let ast::ActivationRestriction::AllOf(group) = &source {
        require(group.restrictions.len() >= 2)?;
        for (i, term) in group.restrictions.iter().enumerate() {
            lower_term(
                &format!("/restriction/restrictions/{i}"),
                term,
                &mut terms,
                player,
            )?;
        }
    } else {
        lower_term("/restriction", &source, &mut terms, player)?;
    }
    let timing = terms.timing.unwrap_or(SpellTiming::Instant);
    let restriction = (terms.window.is_some() || terms.once_each_turn || terms.condition.is_some())
        .then_some(ActivationRestriction {
            window: terms.window,
            once_each_turn: terms.once_each_turn,
            times_each_turn: None,
            condition: terms.condition,
        });
    Ok((timing, restriction))
}

fn lower_term(
    path: &str,
    term: &ast::ActivationRestriction,
    terms: &mut Terms,
    player: &PlayerAt<'_>,
) -> Result<(), Failure> {
    use ast::{ActivationRestriction as R, ActivationRestrictionTiming as Timing};
    use ast::{
        ActivationRestrictionTimingBefore::DeclareAttackers, ActivationRestrictionTimingTurn::Your,
    };
    let window = match term {
        R::OnceEachTurn(_) if !terms.once_each_turn => {
            terms.once_each_turn = true;
            return Ok(());
        }
        R::Sorcery(_) if terms.timing.is_none() && terms.window.is_none() => {
            terms.timing = Some(SpellTiming::MainPhase);
            return Ok(());
        }
        R::Timing(timing) => match timing.as_ref() {
            Timing {
                turn: Some(Your),
                phase: None,
                before: None,
                after: None,
            } => ActivationWindow::YourTurn,
            Timing {
                turn: Some(Your),
                phase: Some(ast::PhaseName::Upkeep),
                before: None,
                after: None,
            } => ActivationWindow::YourUpkeep,
            Timing {
                turn: Some(Your),
                phase: None,
                before: Some(DeclareAttackers),
                after: None,
            } => ActivationWindow::YourTurnBeforeAttackers,
            Timing {
                turn: None,
                phase: Some(ast::PhaseName::Combat),
                before: None,
                after: None,
            } => ActivationWindow::Combat,
            Timing {
                turn: None,
                phase: Some(ast::PhaseName::EndOfCombat),
                before: None,
                after: None,
            } => ActivationWindow::EndOfCombat,
            _ => return Err(reject()),
        },
        R::Condition(clause)
            if matches!(clause.condition.as_ref(), ast::Condition::NotYourTurn(_)) =>
        {
            ActivationWindow::NotYourTurn
        }
        R::Condition(clause) if terms.condition.is_none() => {
            terms.condition = Some(condition(
                &format!("{path}/condition"),
                &clause.condition,
                player,
            )?);
            return Ok(());
        }
        _ => return Err(reject()),
    };
    require(terms.window.is_none() && terms.timing.is_none())?;
    terms.window = Some(window);
    Ok(())
}

/// Lower one typed "if [condition]" read as the activation begins. Every
/// field of each admitted form is read; any other form rejects.
pub(super) fn condition(
    path: &str,
    clause: &ast::Condition,
    player: &PlayerAt<'_>,
) -> Result<Cond, Failure> {
    use ast::Condition as C;
    let you = || PlayerExpr::you(kir::Context::Activated);
    let activator =
        || -> Result<(), Failure> { require(player(&format!("{path}/who"))? == Some(you())) };
    if let Some(turn_facts::Check { fact, cmp, value }) = turn_facts::lower(clause) {
        if matches!(
            clause,
            C::Attacked(_) | C::LifeChange(_) | C::PlayerActionHistory(_) | C::CastCount(_)
        ) {
            activator()?;
        }
        return admitted(Cond::TurnHistory { fact, cmp, value });
    }
    let cond = match clause {
        // "if you control a [filter]" / "if an opponent controls a [filter]".
        C::Control(control) => {
            let ast::ConditionControl {
                who,
                what,
                time: None,
                as_of: None,
            } = control.as_ref()
            else {
                return Err(reject());
            };
            let ast::ObjectRef::Filter(what) = what.as_ref() else {
                return Err(reject());
            };
            let ast::ObjectRefFilter {
                filter,
                count,
                up_to: None,
                group_constraints: None,
                random: None,
            } = what.as_ref()
            else {
                return Err(reject());
            };
            require(fixed(count) == Some(1))?;
            match who.as_ref() {
                ast::PlayerRef::You(_) => {
                    activator()?;
                    controlled(filter, Cmp::AtLeast, 1.into())?
                }
                ast::PlayerRef::AnOpponent(_) => opponent_controls(filter, Cmp::AtLeast, 1.into())?,
                _ => return Err(reject()),
            }
        }
        C::ControlCount(count) => {
            let ast::ConditionControlCount {
                who,
                of,
                comparison,
            } = count.as_ref();
            match (who.as_ref(), comparison.value.as_ref()) {
                // "if you control N or more [filter]" / "no [filter]".
                (ast::PlayerRef::You(_), _) => {
                    activator()?;
                    let (cmp, n) = compared(comparison)?;
                    controlled(of, cmp, n)?
                }
                // CR 102.2-102.3: "if an opponent controls more [filter]
                // than you".
                (ast::PlayerRef::AnOpponent(_), ast::Amount::Count(mine))
                    if comparison.op == ast::ComparisonOp::Gt =>
                {
                    let ast::AmountCount { of: mine } = mine.as_ref();
                    require(of.control.is_none() && of.zone.is_none())?;
                    let mut yours = of.as_ref().clone();
                    yours.control = Some(ast::ObjectFilterControl::You);
                    require(**mine == yours)?;
                    let comparison = kir::BoardCountComparison {
                        filter: predicate(of)?,
                        player: kir::ComparedPlayer::Opponents { var: 0 },
                    };
                    comparison.condition(Context::Activated)
                }
                // CR 102.2-102.3, 109.5: "if an opponent controls N or more
                // [filter]", one opponent's permanents.
                (ast::PlayerRef::AnOpponent(_), _) => {
                    let (cmp, n) = compared(comparison)?;
                    opponent_controls(of, cmp, n)?
                }
                _ => return Err(reject()),
            }
        }
        // CR 400.7: "if this land entered this turn", the source itself.
        C::ZoneChangeHistory(history) => {
            let ast::ConditionZoneChangeHistory {
                event: ast::ConditionZoneChangeHistoryEvent::Enters,
                subject,
                from: None,
                to: Some(to),
                controller_at_move: None,
                during: ast::ConditionZoneChangeHistoryDuring::ThisTurn,
            } = history.as_ref()
            else {
                return Err(reject());
            };
            let ast::ConditionZoneChangeHistorySubject::Object(subject) = subject.as_ref() else {
                return Err(reject());
            };
            let ast::ConditionZoneChangeHistorySubjectObject { what } = subject.as_ref();
            require(is_source(what) && is_zone(to, ast::Zone::Battlefield, false))?;
            Cond::Measured {
                measure: kir::Measure::SourceEnteredThisTurn {},
                cmp: Cmp::AtLeast,
                value: 1.into(),
            }
        }
        C::Compare(compare) => {
            let ast::ConditionCompare { value, comparison } = compare.as_ref();
            let (cmp, n) = compared(comparison)?;
            match value.as_ref() {
                // CR 208.1, 107.1b: "if creatures you control have total
                // power N or greater"; the measure is zero when negative.
                ast::Amount::AttributeSum(sum) => {
                    let ast::AmountAttributeSum { attribute, among } = sum.as_ref();
                    let ast::ObjectRef::Each(among) = among.as_ref() else {
                        return Err(reject());
                    };
                    let ast::ObjectRefEach { filter } = among.as_ref();
                    require(
                        *attribute == ast::ObjectFilterImplicitComparisonAttribute::Power
                            && filter.control == Some(ast::ObjectFilterControl::You)
                            && cmp == Cmp::AtLeast
                            && n >= 1.into(),
                    )?;
                    let mut filter = filter.as_ref().clone();
                    filter.control = None;
                    Cond::Measured {
                        measure: kir::Measure::TotalPower {
                            filter: yours(&filter)?,
                        },
                        cmp,
                        value: n,
                    }
                }
                // CR 205.2a: "if there are N or more card types among cards
                // in your graveyard".
                ast::Amount::DistinctCount(distinct) => {
                    let ast::AmountDistinctCount {
                        characteristic,
                        among,
                    } = distinct.as_ref();
                    let ast::ObjectRef::Each(among) = among.as_ref() else {
                        return Err(reject());
                    };
                    let ast::ObjectRefEach { filter } = among.as_ref();
                    require(
                        *characteristic == ast::AmountDistinctCountCharacteristic::CardType
                            && present_fields(filter) == ["cls", "zone"]
                            && filter.cls == Some(ast::ObjectFilterCls::Card)
                            && filter
                                .zone
                                .as_ref()
                                .is_some_and(|zone| is_zone(zone, ast::Zone::Graveyard, true)),
                    )?;
                    Cond::Compare {
                        left: kir::Amount::Distinct {
                            set: kir::SetExpr::Matching {
                                zone: kir::ZoneExpr::Graveyard { of: you() },
                                filter: kir::Pred::default(),
                            },
                            characteristic: kir::DistinctCharacteristic::CardType,
                        },
                        cmp,
                        right: kir::Amount::fixed(n),
                    }
                }
                // CR 208.1: "if this creature's power is N or greater".
                ast::Amount::Attribute(attribute) => {
                    let ast::AmountAttribute { of, attribute } = attribute.as_ref();
                    require(is_source(of))?;
                    let value = kir::Amount::fixed(n);
                    source(kir::Pred(vec![match attribute {
                        ast::PropertyConstraintProperty::Power => Atom::Power { cmp, value },
                        ast::PropertyConstraintProperty::Toughness => {
                            Atom::Toughness { cmp, value }
                        }
                        _ => return Err(reject()),
                    }]))
                }
                _ => return Err(reject()),
            }
        }
        // CR 201.2: "if you control N or more [filter] with the same name".
        C::ControlsSubset(subset) => {
            let ast::ConditionControlsSubset {
                who,
                of,
                minimum,
                group_constraints,
            } = subset.as_ref();
            require(matches!(who.as_ref(), ast::PlayerRef::You(_)))?;
            activator()?;
            let [ast::GroupConstraint::SharedValue(shared)] = group_constraints.as_slice() else {
                return Err(reject());
            };
            let ast::GroupConstraintSharedValue { characteristic } = shared.as_ref();
            require(*characteristic == ast::SharedCharacteristic::Name)?;
            let n = fixed(minimum).filter(|n| *n >= 1).ok_or_else(reject)?;
            Cond::Measured {
                measure: kir::Measure::SharedName { filter: yours(of)? },
                cmp: Cmp::AtLeast,
                value: n.into(),
            }
        }
        // CR 103.4: "if you have at least N life more than your starting
        // life total"; the measure is zero when the total is not above it.
        C::LifeTotal(life) => {
            let ast::ConditionLifeTotal { who, comparison } = life.as_ref();
            require(matches!(who.as_ref(), ast::PlayerRef::You(_)))?;
            activator()?;
            let ast::Amount::Plus(plus) = comparison.value.as_ref() else {
                return Err(reject());
            };
            let ast::AmountPlus { a, b } = plus.as_ref();
            let ast::Amount::StartingLifeTotal(start) = a.as_ref() else {
                return Err(reject());
            };
            let ast::AmountStartingLifeTotal { of } = start.as_ref();
            require(matches!(of.as_ref(), ast::PlayerRef::You(_)))?;
            let (cmp, n) = bound(comparison.op, fixed(b).ok_or_else(reject)?)?;
            require(cmp == Cmp::AtLeast && n >= 1.into())?;
            Cond::Measured {
                measure: kir::Measure::LifeAboveStarting {},
                cmp,
                value: n,
            }
        }
        // "if there are N or more [type] cards in your graveyard".
        C::Count(count) => {
            let ast::ConditionCount { of, comparison } = count.as_ref();
            let mut filter = of.as_ref().clone();
            let (cls, zone) = (filter.cls.take(), filter.zone.take());
            require(
                cls == Some(ast::ObjectFilterCls::Card)
                    && zone.is_some_and(|zone| is_zone(&zone, ast::Zone::Graveyard, true)),
            )?;
            let (cmp, n) = compared(comparison)?;
            let set = kir::SetExpr::Matching {
                zone: kir::ZoneExpr::Graveyard { of: you() },
                filter: predicate(&filter)?,
            };
            count_of(set, cmp, n)
        }
        // "if you have no cards in hand" / "exactly seven cards in hand".
        C::CardsInHand(hand) => {
            let ast::ConditionCardsInHand { who, comparison } = hand.as_ref();
            require(matches!(who.as_ref(), ast::PlayerRef::You(_)))?;
            activator()?;
            let (cmp, n) = compared(comparison)?;
            let set = kir::SetExpr::Matching {
                zone: kir::ZoneExpr::Hand { of: you() },
                filter: kir::Pred::default(),
            };
            count_of(set, cmp, n)
        }
        // CR 506.4: "if this creature is attacking".
        C::Status(status) => source(kir::Pred(vec![source_status(status)?])),
        C::Conditions(group) => {
            let ast::ConditionConditions {
                condition: kind,
                conditions: parts,
            } = group.as_ref();
            require(parts.len() >= 2)?;
            let statuses = parts
                .iter()
                .map(|part| match part {
                    C::Status(status) => source_status(status).ok(),
                    _ => None,
                })
                .collect::<Option<Vec<_>>>();
            match (kind, statuses) {
                // "if this creature is attacking or blocking": one fact of
                // the source.
                (ast::ConditionConditionsCondition::AnyOf, Some(statuses)) => {
                    source(kir::Pred(vec![Atom::AnyOf {
                        alternatives: statuses
                            .into_iter()
                            .map(|atom| kir::Pred(vec![atom]))
                            .collect(),
                    }]))
                }
                (kind, _) => {
                    let mut conditions = parts
                        .iter()
                        .enumerate()
                        .map(|(i, part)| condition(&format!("{path}/conditions/{i}"), part, player))
                        .collect::<Result<Vec<_>, _>>()?;
                    match kind {
                        ast::ConditionConditionsCondition::AllOf => Cond::All { conditions },
                        // "A or B": at least one holds.
                        ast::ConditionConditionsCondition::AnyOf => {
                            for part in &mut conditions {
                                *part = Cond::Not {
                                    condition: Box::new(part.clone()),
                                };
                            }
                            Cond::Not {
                                condition: Box::new(Cond::All { conditions }),
                            }
                        }
                    }
                }
            }
        }
        _ => return Err(reject()),
    };
    admitted(cond)
}

/// The kernel admits only the audited activation conditions.
fn admitted(cond: Cond) -> Result<Cond, Failure> {
    kir::ActivationCondition::of(&cond).map_err(|_| reject())?;
    Ok(cond)
}

/// A fixed non-negative amount.
fn fixed(amount: &ast::Amount) -> Option<i64> {
    match amount {
        ast::Amount::Fixed(fixed) => Some(fixed.value).filter(|n| *n >= 0),
        _ => None,
    }
}

/// A comparison against a fixed non-negative amount, as an integer bound.
fn compared(comparison: &ast::Comparison) -> Result<(Cmp, Quantity), Failure> {
    let ast::Comparison { op, value } = comparison;
    bound(*op, fixed(value).ok_or_else(reject)?)
}

fn bound(op: ast::ComparisonOp, n: i64) -> Result<(Cmp, Quantity), Failure> {
    use ast::ComparisonOp::*;
    let (cmp, n) = match op {
        Ge => (Cmp::AtLeast, Some(n)),
        Gt => (Cmp::AtLeast, n.checked_add(1)),
        Le => (Cmp::AtMost, Some(n)),
        Lt => (Cmp::AtMost, n.checked_sub(1).filter(|n| *n >= 0)),
        Eq => (Cmp::Exactly, Some(n)),
    };
    Ok((cmp, n.ok_or_else(reject)?.into()))
}

/// "this [noun]" or the card's name: the ability's source.
fn is_source(what: &ast::ObjectRef) -> bool {
    matches!(
        what,
        ast::ObjectRef::This(_) | ast::ObjectRef::SelfObject(_)
    )
}

/// A whole zone, the activator's own when `yours`.
fn is_zone(zone: &ast::ZoneRef, expected: ast::Zone, yours: bool) -> bool {
    let ast::ZoneRef {
        zone,
        position: None,
        depth: None,
        owner,
    } = zone
    else {
        return false;
    };
    *zone == expected
        && match owner.as_deref() {
            None => !yours,
            Some(ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner::Your) => yours,
            Some(_) => false,
        }
}

/// "an opponent controls ... [filter]": the filter names no controller.
fn opponent_controls(filter: &ast::ObjectFilter, cmp: Cmp, n: Quantity) -> Result<Cond, Failure> {
    require(cmp == Cmp::AtLeast)?;
    Ok(Cond::Measured {
        measure: kir::Measure::OpponentControls {
            filter: controlled_pred(filter)?,
        },
        cmp,
        value: n,
    })
}

fn source(filter: kir::Pred) -> Cond {
    Cond::Satisfies {
        object: kir::Ref::Source,
        filter,
    }
}

/// CR 506.4: the source's current combat status.
fn source_status(status: &ast::ConditionStatus) -> Result<Atom, Failure> {
    let ast::ConditionStatus {
        what,
        status,
        time: None,
    } = status
    else {
        return Err(reject());
    };
    require(is_source(what))?;
    match status.as_str() {
        "attacking" => Ok(Atom::Attacking),
        "blocking" => Ok(Atom::Blocking),
        _ => Err(reject()),
    }
}

fn count_of(set: kir::SetExpr, cmp: Cmp, n: Quantity) -> Cond {
    Cond::Compare {
        left: kir::Amount::Count { set },
        cmp,
        right: kir::Amount::fixed(n),
    }
}

/// The permanents the activator controls matching a printed board filter.
fn controlled(filter: &ast::ObjectFilter, cmp: Cmp, n: Quantity) -> Result<Cond, Failure> {
    Ok(count_of(kir::SetExpr::battlefield(yours(filter)?), cmp, n))
}

/// A board filter's predicate restricted to the activator's permanents.
fn yours(filter: &ast::ObjectFilter) -> Result<kir::Pred, Failure> {
    let mut pred = controlled_pred(filter)?;
    pred.0.push(Atom::ControlledBy {
        player: PlayerExpr::you(kir::Context::Activated),
    });
    Ok(pred)
}

/// A board filter whose controller and zone the condition itself names.
fn controlled_pred(filter: &ast::ObjectFilter) -> Result<kir::Pred, Failure> {
    require(filter.control.is_none() && filter.zone.is_none())?;
    predicate(filter)
}

/// A printed filter's predicate; "a Plains or a Swamp" is one
/// [`Atom::AnyOf`] over the alternatives' own predicates.
fn predicate(filter: &ast::ObjectFilter) -> Result<kir::Pred, Failure> {
    if let Some(alternatives) = &filter.any_of {
        require(alternatives.len() >= 2 && present_fields(filter) == ["any_of"])?;
        let alternatives = alternatives
            .iter()
            .map(predicate)
            .collect::<Result<_, _>>()?;
        return Ok(kir::Pred(vec![Atom::AnyOf { alternatives }]));
    }
    lower_filter(filter, kir::Context::Activated)
}

fn require(ok: bool) -> Result<(), Failure> {
    ok.then_some(()).ok_or_else(reject)
}
