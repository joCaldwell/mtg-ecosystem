//! Lower printed temporal clauses into queries over committed occurrences.
use super::*;
use crate::resolution::{RefEntry, ResolvedRef, object_role_label};
use kir::{
    Cmp, HistoryAggregate, HistoryCast, HistoryCombatRole, HistoryEvent, HistoryField,
    HistoryPlayer, HistoryQuery, HistoryWindow, HistoryZone,
};

pub(super) struct Check {
    pub query: HistoryQuery,
    pub cmp: Cmp,
    pub value: Quantity,
}

impl Check {
    fn compared(query: HistoryQuery, comparison: &ast::Comparison) -> Option<Self> {
        let (cmp, value) = fixed_comparison(comparison)?;
        Some(Self {
            query,
            cmp,
            value: value.into(),
        })
    }

    fn occurred(query: HistoryQuery) -> Self {
        Self {
            query,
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

fn life_gained(clause: &ast::ConditionLifeChange) -> Option<Check> {
    let ast::ConditionLifeChange {
        who,
        change,
        during,
        comparison,
    } = clause;
    if !matches!(who.as_ref(), ast::PlayerRef::You(_))
        || *during != ast::ConditionLifeChangeDuring::ThisTurn
        || *change != ast::PlayerFilterLifeChangeChange::Gained
    {
        return None;
    }
    Check::compared(
        HistoryQuery {
            aggregate: HistoryAggregate::Sum {
                field: HistoryField::Amount {},
            },
            ..HistoryQuery::count(
                HistoryWindow::Turn,
                HistoryEvent::Life { gain: true },
                HistoryPlayer::Controller,
            )
        },
        comparison,
    )
}

pub(super) fn lower(condition: &ast::Condition) -> Option<Check> {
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
                .then(|| {
                    Check::occurred(HistoryQuery {
                        aggregate: HistoryAggregate::Exists {},
                        ..HistoryQuery::count(
                            HistoryWindow::Turn,
                            HistoryEvent::CombatDeclaration {
                                role: HistoryCombatRole::Attacker,
                                participant: Pred::default(),
                                defender: None,
                                counterpart: None,
                                candidate: false,
                            },
                            HistoryPlayer::Controller,
                        )
                    })
                })
        }
        LifeChange(clause) => life_gained(clause),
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
            let event = match action.as_ref() {
                ast::PlayerHistoryAction::Variant2(action)
                    if action.action == ast::PlayerHistoryActionVariant2Action::Draw =>
                {
                    HistoryEvent::Draw {}
                }
                ast::PlayerHistoryAction::Variant0(action)
                    if action.action == ast::PlayerHistoryActionVariant0Action::CreateToken
                        && Filter::of(&action.what)?
                            == Filter::class(ast::ObjectFilterCls::Token) =>
                {
                    HistoryEvent::CreateToken {}
                }
                _ => return None,
            };
            Check::compared(
                HistoryQuery::count(HistoryWindow::Turn, event, HistoryPlayer::Controller),
                comparison,
            )
        }
        CastCount(clause) => cast(clause),
        CombatActionHistory(clause) => Some(Check::occurred(combat_declaration(clause)?)),
        Conditions(clause) if clause.condition == ast::ConditionConditionsCondition::AnyOf => {
            let [CombatActionHistory(a), CombatActionHistory(b)] = clause.conditions.as_slice()
            else {
                return None;
            };
            let mut query = combat_declaration(a)?;
            let other = combat_declaration(b)?;
            let (
                HistoryEvent::CombatDeclaration {
                    role, participant, ..
                },
                HistoryEvent::CombatDeclaration {
                    role: other_role,
                    participant: other_participant,
                    ..
                },
            ) = (&mut query.event, other.event)
            else {
                return None;
            };
            if query.window != other.window
                || *role == other_role
                || *participant != other_participant
            {
                return None;
            }
            *role = HistoryCombatRole::Either;
            Some(Check::occurred(query))
        }
        DamageHistory(clause) => damage(clause),
        Not(clause) => {
            let CastCount(casts) = clause.of.as_ref() else {
                return None;
            };
            let check = cast(casts)?;
            if check.cmp != Cmp::AtLeast || check.value != 1.into() {
                return None;
            }
            Some(Check {
                query: check.query,
                cmp: Cmp::Exactly,
                value: 0.into(),
            })
        }
        ZoneChangeHistory(clause) => zone_change(clause),
        _ => None,
    }
}

/// CR 601.2i, 602.2b, 608.2c: the resolving condition reads committed
/// life gains and casts or activations from a graveyard this turn.
/// The block account proves whose life or actions the printed player names.
pub(super) fn resolving(
    condition: &ast::Condition,
    controller: impl Fn() -> Result<bool, Failure>,
) -> Result<Option<Check>, Failure> {
    use ast::{Condition as C, ObjectFilterCls as Class, PlayerRef};
    let reject = || unsupported("compose.control", "graveyard_history_shape");
    let (event, comparison) = match condition {
        C::LifeChange(clause) => {
            let Some(check) = life_gained(clause) else {
                return Ok(None);
            };
            return Ok(controller()?.then_some(check));
        }
        C::CastCount(clause)
            if matches!(
                clause.who.as_ref(),
                ast::AmountPlayerActionCountWho::PlayerRef(player)
                    if matches!(player.as_ref(), PlayerRef::You(_))
            ) && clause.during == ast::ConditionCastCountDuring::ThisTurn
                && controller()? =>
        {
            if clause.what.cls != Some(Class::Spell)
                || present_fields(&clause.what) != ["cls"]
                || !any_graveyard(clause.from.as_deref())
            {
                return Err(reject());
            }
            let filter = HistoryCast {
                from: Some(HistoryZone::Graveyard),
                ..HistoryCast::default()
            };
            (HistoryEvent::Cast { filter }, &clause.comparison)
        }
        C::PlayerActionHistory(clause)
            if matches!(clause.who.as_ref(), PlayerRef::You(_))
                && clause.during == ast::ConditionLifeChangeDuring::ThisTurn
                && controller()? =>
        {
            let ast::PlayerHistoryAction::Activate(action) = clause.action.as_ref() else {
                return Err(reject());
            };
            let Some(ast::ObjectRef::Filter(source)) = action.what.ability_source.as_deref() else {
                return Err(reject());
            };
            if action.what.cls != Some(Class::Ability)
                || present_fields(&action.what) != ["cls", "ability_source"]
                || source.filter.cls != Some(Class::Card)
                || present_fields(&source.filter) != ["cls", "zone"]
                || !any_graveyard(source.filter.zone.as_deref())
                || !matches!(source.count.as_ref(), ast::Amount::Fixed(one) if one.value == 1)
                || source.up_to.is_some()
                || source.group_constraints.is_some()
                || source.random.is_some()
            {
                return Err(reject());
            }
            (
                HistoryEvent::Activate {
                    from: HistoryZone::Graveyard,
                },
                &clause.comparison,
            )
        }
        _ => return Ok(None),
    };
    let (cmp, value) = super::control::compare_fixed(comparison)?;
    Ok(Some(Check {
        query: HistoryQuery::count(HistoryWindow::Turn, event, HistoryPlayer::Controller),
        cmp,
        value,
    }))
}

fn any_graveyard(zone: Option<&ast::ZoneRef>) -> bool {
    matches!(zone, Some(ast::ZoneRef {
        zone: ast::Zone::Graveyard,
        owner: Some(owner),
        position: None,
        depth: None,
    }) if matches!(owner.as_ref(), ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner::Any))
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
    let ast::ConditionCastCount {
        who,
        what,
        comparison,
        during,
        from,
    } = clause;
    use ast::{AmountPlayerActionCountWho as Who, ConditionCastCountDuring as During, PlayerRef};
    let window = match during {
        During::ThisTurn => HistoryWindow::Turn,
        During::LastTurn => HistoryWindow::PreviousTurn,
        During::ThisGame => return None,
    };
    let (player, aggregate) = match who.as_ref() {
        Who::PlayerRef(who) if matches!(who.as_ref(), PlayerRef::You(_)) => {
            (HistoryPlayer::Controller, HistoryAggregate::Count {})
        }
        Who::AllPlayersCombined => (HistoryPlayer::Any, HistoryAggregate::Count {}),
        Who::PlayerRef(who)
            if matches!(who.as_ref(), PlayerRef::APlayer(_))
                && matches!(comparison.op, ast::ComparisonOp::Ge | ast::ComparisonOp::Gt) =>
        {
            (HistoryPlayer::Any, HistoryAggregate::MaxCountPerPlayer {})
        }
        _ => return None,
    };
    let filter = Filter::of(what)?;
    let cast = match from.as_deref() {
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
            HistoryCast {
                from: Some(HistoryZone::OwnHand),
                ..HistoryCast::default()
            }
        }
        None if filter == Filter::class(Spell) => HistoryCast::default(),
        None if filter
            == (Filter {
                non_types: Some(vec!["creature".into()]),
                ..Filter::class(Spell)
            }) =>
        {
            HistoryCast {
                spell: Pred(vec![kir::Atom::NotType {
                    kind: CardKind::Creature,
                }]),
                ..HistoryCast::default()
            }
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
            HistoryCast {
                spell: Pred(vec![kir::Atom::AnyType {
                    kinds: vec![CardKind::Instant, CardKind::Sorcery],
                }]),
                ..HistoryCast::default()
            }
        }
        _ => return None,
    };
    if cast.from == Some(HistoryZone::OwnHand) && player != HistoryPlayer::Controller {
        return None;
    }
    Check::compared(
        HistoryQuery {
            aggregate,
            ..HistoryQuery::casts(window, player, cast)
        },
        comparison,
    )
}

fn zone_change(clause: &ast::ConditionZoneChangeHistory) -> Option<Check> {
    use ast::ConditionZoneChangeHistoryEvent::*;
    use ast::Zone::{Battlefield, Graveyard};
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
    let kind = |kind| Pred(vec![kir::Atom::Type { kind }]);
    let (from, to, object, player) = match (event, destination) {
        (Enters, Some(Battlefield)) if from.is_none() => {
            let (object, player) = match filter {
                f if you && f == Filter::kind("artifact") => {
                    (kind(CardKind::Artifact), HistoryPlayer::Controller)
                }
                f if you && f == Filter::kind("creature") => {
                    (kind(CardKind::Creature), HistoryPlayer::Controller)
                }
                f if f == Filter::kind("creature")
                    && matches!(
                        controller_at_move.as_deref(),
                        Some(ast::PlayerRef::AnOpponent(_))
                    )
                    && cmp == (Cmp::AtLeast, 1) =>
                {
                    (kind(CardKind::Creature), HistoryPlayer::Opponents)
                }
                f if you
                    && f == (Filter {
                        non_types: Some(vec!["land".into()]),
                        ..Filter::class(ast::ObjectFilterCls::Permanent)
                    }) =>
                {
                    (
                        Pred(vec![kir::Atom::NotType {
                            kind: CardKind::Land,
                        }]),
                        HistoryPlayer::Controller,
                    )
                }
                _ => return None,
            };
            (HistoryZone::Any, HistoryZone::Battlefield, object, player)
        }
        (Dies, Some(Graveyard)) if from_battlefield && filter == Filter::kind("creature") => {
            let player = if you {
                HistoryPlayer::Controller
            } else if controller_at_move.is_none() {
                HistoryPlayer::Any
            } else {
                return None;
            };
            (
                HistoryZone::Battlefield,
                HistoryZone::Graveyard,
                kind(CardKind::Creature),
                player,
            )
        }
        (LeavesBattlefield, None)
            if from_battlefield
                && you
                && filter == Filter::class(ast::ObjectFilterCls::Permanent) =>
        {
            (
                HistoryZone::Battlefield,
                HistoryZone::Any,
                Pred::default(),
                HistoryPlayer::Controller,
            )
        }
        _ => return None,
    };
    Some(Check {
        query: HistoryQuery::count(
            HistoryWindow::Turn,
            HistoryEvent::Move { from, to, object },
            player,
        ),
        cmp: cmp.0,
        value: cmp.1.into(),
    })
}

fn combat_declaration(clause: &ast::ConditionCombatActionHistory) -> Option<HistoryQuery> {
    use ast::{
        ConditionCombatActionHistoryAction as Action, ConditionCombatActionHistoryDuring as During,
    };
    if !matches!(clause.what.as_ref(), ast::ObjectRef::This(object) if object.noun != "spell")
        || !crate::references::names_source(&clause.what)
    {
        return None;
    }
    let role = match clause.action {
        Action::Attacked => HistoryCombatRole::Attacker,
        Action::Blocked => HistoryCombatRole::Blocker,
        Action::WasBlocked => return None,
    };
    let window = match clause.during.as_ref() {
        During::ThisTurn => HistoryWindow::Turn,
        During::ThisCombat => HistoryWindow::Combat,
        During::LastTurnOf(_) => return None,
    };
    Some(HistoryQuery {
        window,
        player: HistoryPlayer::Any,
        event: HistoryEvent::CombatDeclaration {
            role,
            participant: Pred(vec![kir::Atom::Is {
                object: kir::Ref::Source,
            }]),
            defender: None,
            counterpart: None,
            candidate: false,
        },
        aggregate: HistoryAggregate::Exists {},
    })
}

fn damage(clause: &ast::ConditionDamageHistory) -> Option<Check> {
    use ast::{ConditionDamageHistoryDuring as During, ConditionDamageHistoryQuantity as Field};
    let ast::ConditionDamageHistory {
        source,
        to,
        damage,
        quantity,
        comparison,
        excess: None,
        during,
    } = clause
    else {
        return None;
    };
    let Some(ast::DamageHistoryPredicateSourceTo::PlayerRef(player)) = to.as_deref() else {
        return None;
    };
    let player = match player.as_ref() {
        ast::PlayerRef::You(_) => HistoryPlayer::Controller,
        ast::PlayerRef::AnOpponent(_) => HistoryPlayer::Opponents,
        ast::PlayerRef::APlayer(_) => HistoryPlayer::Any,
        _ => return None,
    };
    let source = match source.as_deref() {
        None => Pred::default(),
        Some(ast::ObjectRef::This(_)) => Pred(vec![kir::Atom::Is {
            object: kir::Ref::Source,
        }]),
        Some(ast::ObjectRef::Filter(source))
            if !source.up_to.unwrap_or(false)
                && source.group_constraints.is_none()
                && source.random.is_none()
                && matches!(source.count.as_ref(), ast::Amount::Fixed(value) if value.value == 1)
                && source.filter.cls.is_none() =>
        {
            crate::operands::lower_event_filter(&source.filter).ok()?
        }
        _ => return None,
    };
    let combat = match damage {
        Some(ast::PlayerFilterDamageHistoryDamage::Combat) => true,
        None => false,
        _ => return None,
    };
    let window = match during {
        During::ThisTurn => HistoryWindow::Turn,
        During::ThisCombat => HistoryWindow::Combat,
        During::LastTurn => HistoryWindow::PreviousTurn,
        During::ObjectLifetime => return None,
    };
    let aggregate = match quantity {
        Field::Total => HistoryAggregate::Sum {
            field: HistoryField::Amount {},
        },
        Field::PositiveEvent if fixed_comparison(comparison)? == (Cmp::AtLeast, 1) => {
            HistoryAggregate::Exists {}
        }
        Field::PositiveEvent => return None,
    };
    let query = HistoryQuery {
        window,
        player,
        event: HistoryEvent::Damage { source, combat },
        aggregate,
    };
    query.check().ok()?;
    Check::compared(query, comparison)
}

pub(super) fn spell_cast(clause: &ast::Condition, window: HistoryWindow) -> Option<Check> {
    use ast::{Condition as C, PhaseName};
    let this_spell =
        |what: &ast::ObjectRef| matches!(what, ast::ObjectRef::This(this) if this.noun == "spell");
    match clause {
        C::WasCast(cast) => {
            let ast::ConditionWasCast {
                what,
                by: Some(by),
                from: None,
                not_from: None,
                when: Some(when),
            } = cast.as_ref()
            else {
                return None;
            };
            if !this_spell(what)
                || !matches!(by.as_ref(), ast::PlayerRef::You(_))
                || !matches!(when.whose.as_ref(), ast::PlayerRef::You(_))
            {
                return None;
            }
            let phase = match when.phase {
                PhaseName::Main => kir::HistoryPhase::Main,
                PhaseName::PrecombatMain => kir::HistoryPhase::PrecombatMain,
                PhaseName::PostcombatMain => kir::HistoryPhase::PostcombatMain,
                PhaseName::Combat => kir::HistoryPhase::Combat,
                _ => return None,
            };
            Some(Check::occurred(HistoryQuery::casts(
                window,
                HistoryPlayer::Controller,
                HistoryCast {
                    phase: Some(phase),
                    own_turn: true,
                    ..HistoryCast::default()
                },
            )))
        }
        C::ManaSpentToCast(mana)
            if window == HistoryWindow::CommittedCast && this_spell(&mana.what) =>
        {
            cast_mana(mana)
        }
        _ => None,
    }
}

/// CR 400.7d, 603.6a: both the event subject and the condition's own
/// object mention name this permanent. At a self-entry the Entered role
/// and the source denote the same incarnation.
pub(super) fn entry_mana(
    trigger: Option<&ast::Trigger>,
    refs: &[RefEntry],
    path: &str,
    clause: &ast::Condition,
) -> Option<Check> {
    let ast::Condition::ManaSpentToCast(mana) = clause else {
        return None;
    };
    if !matches!(trigger, Some(ast::Trigger::Enters(_))) || !names_own_entry(refs, path) {
        return None;
    }
    cast_mana(mana).filter(|check| check.cmp == Cmp::AtLeast && check.value == Quantity::from(1))
}

fn reference<'a>(refs: &'a [RefEntry], path: &str) -> Option<&'a ResolvedRef> {
    refs.iter().find_map(|entry| match entry {
        RefEntry::Ref(row) if row.path == path && row.scope.is_none() => Some(row.r#ref.as_ref()),
        _ => None,
    })
}

fn names_own_entry(refs: &[RefEntry], path: &str) -> bool {
    matches!(
        reference(refs, "/trigger/what"),
        Some(ResolvedRef::Source(_))
    ) && match reference(refs, &format!("{path}/what")) {
        Some(ResolvedRef::Source(_)) => true,
        Some(ResolvedRef::EventObject(object)) => {
            object.role == object_role_label(kir::EventObjectRole::Entered)
        }
        _ => false,
    }
}

/// CR 400.7d, 601.2, 603.4: origin belongs to the cast that became
/// the permanent; a cast trigger reads the paid costs of its event's spell.
pub(super) fn trigger_cast(
    pattern: &kir::EventPattern,
    refs: &[RefEntry],
    path: &str,
    clause: &ast::Condition,
) -> Option<Check> {
    match clause {
        ast::Condition::WasCast(cast)
            if *pattern == kir::EventPattern::self_enters()
                && names_own_entry(refs, path)
                && matches!(cast.what.as_ref(), ast::ObjectRef::It(_))
                && matches!(cast.by.as_deref(), Some(ast::PlayerRef::You(_)))
                && cast
                    .from
                    .as_deref()
                    .is_some_and(|zone| super::condition::is_zone(zone, ast::Zone::Hand, true))
                && cast.not_from.is_none()
                && cast.when.is_none() =>
        {
            Some(Check::occurred(HistoryQuery::own_cast_from(
                HistoryZone::OwnHand,
            )))
        }
        ast::Condition::Kicked(kicked)
            if matches!(pattern, kir::EventPattern::Cast { .. })
                && !pattern.casts_source()
                && matches!(reference(refs, &format!("{path}/what")), Some(ResolvedRef::EventObject(object))
                    if object.role == object_role_label(kir::EventObjectRole::CastSpell)) =>
        {
            kicked_cost(kicked)
        }
        _ => None,
    }
}

/// CR 702.33d: at least one payment of the declared kicker, including multikicker.
pub(super) fn kicked_cost(kicked: &ast::ConditionKicked) -> Option<Check> {
    (kicked.kicker_cost.is_none()
        && kicked.comparison.op == ast::ComparisonOp::Ge
        && fixed_comparison(&kicked.comparison) == Some((Cmp::AtLeast, 1)))
    .then(|| Check::occurred(HistoryQuery::paid_cost(mtg_contracts::KICKER_COST)))
}

fn cast_mana(mana: &ast::ConditionManaSpentToCast) -> Option<Check> {
    use ast::ConditionManaSpentToCastMana as Mana;
    if mana.source.is_some() {
        return None;
    }
    let color = match mana.mana {
        Mana::White => Color::W,
        Mana::Blue => Color::U,
        Mana::Black => Color::B,
        Mana::Red => Color::R,
        Mana::Green => Color::G,
        Mana::Colorless => Color::C,
        _ => return None,
    };
    Check::compared(HistoryQuery::mana_spent(color), &mana.comparison)
}
