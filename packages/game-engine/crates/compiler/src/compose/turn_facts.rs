//! The complete current-turn observations measured by
//! `TurnCastHistory::measure` (CR 500, 601.2i, 508.1, 700.4). The caller
//! supplies the controller. Shapes measuring a different subject, window,
//! or a finer-grained fact than the ledger records are declined.

use super::*;
use kir::{Cmp, TurnFact};

pub(super) struct Check {
    pub fact: TurnFact,
    pub cmp: Cmp,
    pub value: Quantity,
}

impl Check {
    fn compared(fact: TurnFact, comparison: &ast::Comparison) -> Option<Self> {
        let (cmp, value) = fixed_comparison(comparison)?;
        Some(Self {
            fact,
            cmp,
            value: value.into(),
        })
    }

    fn occurred(fact: TurnFact) -> Self {
        Self {
            fact,
            cmp: Cmp::AtLeast,
            value: 1.into(),
        }
    }
}

fn fixed_comparison(comparison: &ast::Comparison) -> Option<(Cmp, i64)> {
    use ast::ComparisonOp::*;
    let ast::Amount::Fixed(fixed) = comparison.value.as_ref() else {
        return None;
    };
    let n = fixed.value;
    if n < 0 {
        return None;
    }
    Some(match comparison.op {
        Ge => (Cmp::AtLeast, n),
        Gt => (Cmp::AtLeast, n.checked_add(1)?),
        Le => (Cmp::AtMost, n),
        Lt if n > 0 => (Cmp::AtMost, n - 1),
        Eq => (Cmp::Exactly, n),
        Lt => return None,
    })
}

pub(super) fn lower(condition: &ast::Condition) -> Option<Check> {
    use TurnFact::*;
    use ast::Condition::*;
    match condition {
        ast::Condition::Attacked(clause) => {
            let ast::ConditionAttacked {
                who,
                during,
                with: None,
                count: None,
                group_constraints: None,
            } = clause.as_ref()
            else {
                return None;
            };
            (matches!(who.as_ref(), ast::PlayerRef::You(_))
                && *during == ast::PlayerFilterDamageHistoryWindowDuringDuring::ThisTurn)
                .then(|| Check::occurred(TurnFact::Attacked))
        }
        LifeChange(clause) => {
            let ast::ConditionLifeChange {
                who,
                change,
                during,
                comparison,
            } = clause.as_ref();
            if !matches!(who.as_ref(), ast::PlayerRef::You(_))
                || *during != ast::ConditionLifeChangeDuring::ThisTurn
                || *change != ast::PlayerFilterLifeChangeChange::Gained
            {
                return None;
            }
            Check::compared(LifeGained, comparison)
        }
        PlayerActionHistory(clause) => {
            let ast::ConditionPlayerActionHistory {
                who,
                action,
                comparison,
                during,
            } = clause.as_ref();
            if !matches!(who.as_ref(), ast::PlayerRef::You(_))
                || *during != ast::ConditionLifeChangeDuring::ThisTurn
            {
                return None;
            }
            let fact = match action.as_ref() {
                ast::PlayerHistoryAction::Variant2(action)
                    if action.action == ast::PlayerHistoryActionVariant2Action::Draw =>
                {
                    CardsDrawn
                }
                ast::PlayerHistoryAction::Variant0(action)
                    if action.action == ast::PlayerHistoryActionVariant0Action::CreateToken
                        && Filter::of(&action.what)?
                            == Filter::class(ast::ObjectFilterCls::Token) =>
                {
                    TokensCreated
                }
                _ => return None,
            };
            Check::compared(fact, comparison)
        }
        CastCount(clause) => cast(clause),
        Not(clause) => {
            let CastCount(casts) = clause.of.as_ref() else {
                return None;
            };
            let check = cast(casts)?;
            if check.cmp != Cmp::AtLeast || check.value != 1.into() {
                return None;
            }
            Some(Check {
                fact: check.fact,
                cmp: Cmp::Exactly,
                value: 0.into(),
            })
        }
        ZoneChangeHistory(clause) => zone_change(clause),
        _ => None,
    }
}

// Restrict large object filters to the fields the ledger can distinguish.
#[derive(Default, PartialEq, Eq)]
struct Filter {
    cls: Option<ast::ObjectFilterCls>,
    types: Option<Vec<String>>,
    non_types: Option<Vec<String>>,
    all_of: Option<Vec<Self>>,
    any_of: Option<Vec<Self>>,
}

impl Filter {
    fn of(filter: &ast::ObjectFilter) -> Option<Self> {
        if present_fields(filter)
            .iter()
            .any(|field| !matches!(*field, "cls" | "types" | "non_types" | "all_of" | "any_of"))
        {
            return None;
        }
        fn children(filters: Option<&[ast::ObjectFilter]>) -> Option<Option<Vec<Filter>>> {
            match filters {
                None => Some(None),
                Some(filters) => filters
                    .iter()
                    .map(Filter::of)
                    .collect::<Option<_>>()
                    .map(Some),
            }
        }
        Some(Self {
            cls: filter.cls,
            types: filter.types.clone(),
            non_types: filter.non_types.clone(),
            all_of: children(filter.all_of.as_deref())?,
            any_of: children(filter.any_of.as_deref())?,
        })
    }

    fn class(cls: ast::ObjectFilterCls) -> Self {
        Self {
            cls: Some(cls),
            ..Self::default()
        }
    }

    fn kind(kind: &str) -> Self {
        Self {
            types: Some(vec![kind.into()]),
            ..Self::default()
        }
    }
}

fn cast(clause: &ast::ConditionCastCount) -> Option<Check> {
    use ast::ObjectFilterCls::Spell;
    use kir::TurnFact::*;
    let ast::ConditionCastCount {
        who,
        what,
        comparison,
        during,
        from,
    } = clause;
    let ast::AmountPlayerActionCountWho::PlayerRef(player) = who.as_ref() else {
        return None;
    };
    if !matches!(player.as_ref(), ast::PlayerRef::You(_))
        || *during != ast::ConditionCastCountDuring::ThisTurn
    {
        return None;
    }
    let filter = Filter::of(what)?;
    let fact = match from.as_deref() {
        Some(ast::ZoneRef {
            zone: ast::Zone::Hand,
            owner: Some(owner),
            position: None,
            depth: None,
        }) if matches!(
            owner.as_ref(),
            ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner::Your
        ) && filter == Filter::class(Spell) =>
        {
            SpellsCastFromHand
        }
        None if filter == Filter::class(Spell) => SpellsCast,
        None if filter
            == (Filter {
                non_types: Some(vec!["creature".into()]),
                ..Filter::class(Spell)
            }) =>
        {
            NoncreatureSpellsCast
        }
        None if filter
            == (Filter {
                all_of: Some(vec![Filter {
                    any_of: Some(vec![Filter::kind("instant"), Filter::kind("sorcery")]),
                    ..Filter::default()
                }]),
                ..Filter::class(Spell)
            }) =>
        {
            InstantOrSorcerySpellsCast
        }
        _ => return None,
    };
    Check::compared(fact, comparison)
}

fn zone_change(clause: &ast::ConditionZoneChangeHistory) -> Option<Check> {
    use ast::ConditionZoneChangeHistoryEvent::*;
    use ast::Zone::{Battlefield, Graveyard};
    use kir::TurnFact::*;
    let ast::ConditionZoneChangeHistory {
        event,
        subject,
        from,
        to,
        controller_at_move,
        during,
    } = clause;
    let ast::ConditionZoneChangeHistorySubject::Filter(subject) = subject.as_ref() else {
        return None;
    };
    if *during != ast::ConditionZoneChangeHistoryDuring::ThisTurn {
        return None;
    }
    let filter = Filter::of(&subject.filter)?;
    let cmp = fixed_comparison(&subject.comparison)?;
    let you = matches!(controller_at_move.as_deref(), Some(ast::PlayerRef::You(_)));
    let from_battlefield = matches!(from.as_deref(),
    Some(ast::ObjectFilterZoneChangeHistoryFrom::ZoneRef(zone))
    if matches!(zone.as_ref(), ast::ObjectFilterZoneChangeHistoryFromZoneRef {
        zone: Battlefield, position: None, depth: None, owner: None,
    }));
    let destination = match to.as_deref() {
        Some(ast::ZoneRef {
            zone,
            position: None,
            depth: None,
            owner: None,
        }) => Some(*zone),
        None => None,
        _ => return None,
    };
    let fact = match (event, destination) {
        (Enters, Some(Battlefield)) if from.is_none() => match filter {
            f if you && f == Filter::kind("artifact") => ArtifactsEnteredUnderYourControl,
            f if you && f == Filter::kind("creature") => CreaturesEnteredUnderYourControl,
            f if f == Filter::kind("creature")
                && matches!(controller_at_move.as_deref(), Some(ast::PlayerRef::AnOpponent(_)))
                // A count across opponents proves only the existential clause.
                && cmp == (Cmp::AtLeast, 1) =>
            {
                CreaturesEnteredUnderOpponentsControl
            }
            f if you
                && f == (Filter {
                    non_types: Some(vec!["land".into()]),
                    ..Filter::class(ast::ObjectFilterCls::Permanent)
                }) =>
            {
                NonlandPermanentsEnteredUnderYourControl
            }
            _ => return None,
        },
        (Dies, Some(Graveyard)) if from_battlefield && filter == Filter::kind("creature") => {
            // The ledger records whether a creature died, not how many.
            match cmp {
                (Cmp::AtLeast, 1) if you => CreatureDiedUnderYourControl,
                (Cmp::AtLeast, 1) | (Cmp::Exactly, 0) if controller_at_move.is_none() => {
                    CreatureDied
                }
                _ => return None,
            }
        }
        (LeavesBattlefield, None)
            if from_battlefield
                && you
                && cmp == (Cmp::AtLeast, 1)
                && filter == Filter::class(ast::ObjectFilterCls::Permanent) =>
        {
            PermanentLeftUnderYourControl
        }
        _ => return None,
    };
    Some(Check {
        fact,
        cmp: cmp.0,
        value: cmp.1.into(),
    })
}
