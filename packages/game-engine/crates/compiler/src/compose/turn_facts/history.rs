//! Committed-history amounts, per-player history filters, combat declarations, and damage history.

use crate::operands::{Printed, Thing};
use mtg_contracts::kir::{
    self, Atom, Cmp, DamageKindFilter, HistoryAggregate, HistoryCast, HistoryCombatRole,
    HistoryDamageRole, HistoryEvent, HistoryField, HistoryPlayer, HistoryQuery, HistoryWindow,
    HistoryZone,
};

use super::casts::spent_amount;
use super::moves::zone_change;
use super::{Check, counted_action, fixed_comparison};
use crate::ast;
use crate::compose::{Failure, Pred, present_fields};

/// A number read from committed history: the life you or your opponents
/// gained or lost this turn (CR 119.3), the mana or colours of mana spent to
/// cast this spell (CR 105.1, 601.2h), or your spells cast this turn or
/// your commander casts from the command zone (CR 601.2i, 903.8), or the
/// creatures that attacked and the players you attacked (CR 508.1).
/// `Ok(None)`: the amount does not read history. `Err` names the refusal.
pub(crate) fn history_amount(amount: &ast::Amount) -> Result<Option<HistoryQuery>, &'static str> {
    let you = |who: &ast::AmountPlayerActionCountWho| {
        matches!(who, ast::AmountPlayerActionCountWho::PlayerRef(who)
            if matches!(who.as_ref(), ast::PlayerRef::You(_)))
    };
    Ok(Some(match amount {
        ast::Amount::LifeChange(life) => {
            let ast::LitThisTurn::ThisTurn = life.during;
            let player = match life.who.as_ref() {
                who if you(who) => HistoryPlayer::Controller,
                // CR 119.3: "your opponents" sums every opponent's change.
                ast::AmountPlayerActionCountWho::PlayerRef(who)
                    if matches!(who.as_ref(), ast::PlayerRef::EachOpponent(_)) =>
                {
                    HistoryPlayer::Opponents
                }
                _ => return Err("life_change:who"),
            };
            HistoryQuery::life(
                HistoryWindow::Turn,
                player,
                life.change == ast::PlayerFilterLifeChangeChange::Gained,
            )
        }
        ast::Amount::ManaSpent(spent) => {
            // CR 400.7d, 601.2h, 608.2h: the reader's own cast, or its
            // trigger's.
            let what = &*spent.what;
            if !(matches!(what, ast::ObjectRef::This(_))
                || crate::references::names_source(what)
                || matches!(
                    super::condition::event_role(what),
                    Some(kir::EventObjectRole::CastSpell | kir::EventObjectRole::Entered)
                ))
            {
                return Err("mana_spent:subject");
            }
            spent_amount(spent)?
        }
        ast::Amount::CastCount(count) => {
            let what = count.what.as_ref();
            let spells = what.cls == Some(ast::ObjectFilterCls::Spell);
            let this_turn = count.during == ast::AmountCastCountDuring::ThisTurn
                && count.from.is_none()
                && present_fields(what).as_slice() == ["cls"];
            // CR 903.8: commander casts from the command zone, for the tax.
            let commanders = count.during == ast::AmountCastCountDuring::ThisGame
                && matches!(
                    count.from.as_deref(),
                    Some(ast::ZoneRef {
                        zone: ast::Zone::Command,
                        depth: None,
                        position: None,
                        owner: None,
                    })
                )
                && what.commander.is_some()
                && matches!(what.own, None | Some(ast::ObjectFilterOwn::You))
                && present_fields(what)
                    .iter()
                    .all(|field| matches!(*field, "cls" | "commander" | "own"));
            if !you(&count.who) || count.not_from.is_some() || !spells || !(this_turn || commanders)
            {
                return Err("cast_count:shape");
            }
            let (window, from) = if commanders {
                (HistoryWindow::Game, Some(HistoryZone::Command))
            } else {
                (HistoryWindow::Turn, None)
            };
            HistoryQuery::casts(
                window,
                HistoryPlayer::Controller,
                HistoryCast {
                    from,
                    ..HistoryCast::default()
                },
            )
        }
        // CR 121.1: "the number of cards you've drawn this turn".
        ast::Amount::PlayerActionCount(count) => {
            let ast::LitThisTurn::ThisTurn = count.during;
            if !you(&count.who) {
                return Err("player_action_count:who");
            }
            let event = counted_action(&count.action).map_err(|_| "player_action_count:action")?;
            HistoryQuery::count(HistoryWindow::Turn, event, HistoryPlayer::Controller)
        }
        ast::Amount::AttackedPlayerCount(count) => {
            let ast::AmountAttackedPlayerCountWhich::During(which) = count.which.as_ref() else {
                return Err("attacked_player_count:being_attacked");
            };
            if !matches!(*which.by, ast::PlayerRef::You(_)) {
                return Err("attacked_player_count:by");
            }
            attackers(
                which.during,
                HistoryPlayer::Controller,
                match count.players {
                    ast::AmountAttackedPlayerCountPlayers::Players => None,
                    ast::AmountAttackedPlayerCountPlayers::Opponents => {
                        Some(HistoryPlayer::Opponents)
                    }
                },
                HistoryAggregate::DistinctDefenders {},
            )
        }
        ast::Amount::CombatHistoryCount(count) => attackers(
            count.during,
            match count.by.as_deref() {
                None => HistoryPlayer::Any,
                Some(ast::PlayerRef::You(_)) => HistoryPlayer::Controller,
                Some(_) => return Err("combat_history_count:by"),
            },
            None,
            HistoryAggregate::DistinctParticipants {},
        ),
        _ => return Ok(None),
    }))
}

pub(super) fn declared_window(
    during: ast::PlayerFilterDamageHistoryWindowDuringDuring,
) -> HistoryWindow {
    use ast::PlayerFilterDamageHistoryWindowDuringDuring as During;
    match during {
        During::ThisTurn => HistoryWindow::Turn,
        During::ThisCombat => HistoryWindow::Combat,
    }
}

/// CR 508.1a, 508.4: the attackers one player, or anyone, declared.
fn attackers(
    during: ast::PlayerFilterDamageHistoryWindowDuringDuring,
    player: HistoryPlayer,
    defender: Option<HistoryPlayer>,
    aggregate: HistoryAggregate,
) -> HistoryQuery {
    HistoryQuery {
        window: declared_window(during),
        player,
        event: HistoryEvent::CombatDeclaration {
            role: HistoryCombatRole::Attacker,
            participant: Pred::default(),
            defender,
            counterpart: None,
            candidate: false,
        },
        aggregate,
    }
}

/// CR 120.1: the damage's source: any, a printed one, or one of a printed
/// list ("~ or a Dragon").
fn damage_source(source: Option<&ast::PlayerFilterDamageHistorySource>) -> Option<Pred> {
    use ast::PlayerFilterDamageHistorySource::{Array, ObjectRef};
    match source {
        None => Some(Pred::default()),
        Some(ObjectRef(source)) => one_damage_source(source),
        Some(Array(sources)) => Some(Pred(vec![kir::Atom::AnyOf {
            alternatives: sources
                .iter()
                .map(one_damage_source)
                .collect::<Option<_>>()?,
        }])),
    }
}

/// This object, or one filtered source as it was when it dealt the damage.
fn one_damage_source(source: &ast::ObjectRef) -> Option<Pred> {
    Some(match source {
        ast::ObjectRef::This(_) => Pred::source(),
        // The card's own name, which a quoted ability's holder does not have.
        ast::ObjectRef::SelfObject(_) if crate::references::names_source(source) => Pred::source(),
        ast::ObjectRef::Filter(source)
            if !source.up_to.unwrap_or(false)
                && source.group_constraints.is_none()
                && source.random.is_none()
                && matches!(source.count.as_ref(), ast::Amount::Fixed(value) if value.value == 1)
                && source.filter.cls.is_none() =>
        {
            Printed::event()
                .describe(&source.filter, Thing::Permanent)
                .ok()?
        }
        _ => return None,
    })
}

/// CR 120.2: combat damage, noncombat damage or any damage.
fn damage_kind(damage: Option<ast::PlayerFilterDamageHistoryDamage>) -> DamageKindFilter {
    match damage {
        None => DamageKindFilter::All,
        Some(ast::PlayerFilterDamageHistoryDamage::Combat) => DamageKindFilter::Combat,
        Some(ast::PlayerFilterDamageHistoryDamage::Noncombat) => DamageKindFilter::Noncombat,
    }
}

/// CR 120.3: the players damage was dealt to.
fn damaged_player(player: &ast::PlayerRef) -> Option<HistoryPlayer> {
    Some(match player {
        ast::PlayerRef::You(_) => HistoryPlayer::Controller,
        ast::PlayerRef::AnOpponent(_) => HistoryPlayer::Opponents,
        ast::PlayerRef::APlayer(_) => HistoryPlayer::Any,
        _ => return None,
    })
}

/// CR 400.7, 608.2i: that the thing described was dealt damage, or dealt it.
pub(crate) fn dealt_or_received(history: &ast::DamageHistoryPredicate) -> Option<Atom> {
    use ast::DamageHistoryPredicate::{Recipient, Source};
    let turn = |window: &ast::PlayerFilterDamageHistoryWindow| {
        use ast::PlayerFilterDamageHistoryWindowDuringDuring as During;
        match window {
            ast::PlayerFilterDamageHistoryWindow::During(window) => Some(match window.during {
                During::ThisTurn => HistoryWindow::Turn,
                During::ThisCombat => HistoryWindow::Combat,
            }),
            _ => None,
        }
    };
    let term = |window, event, player| {
        Atom::history(HistoryQuery {
            aggregate: HistoryAggregate::Exists {},
            ..HistoryQuery::count(window, event, player)
        })
    };
    Some(match history {
        Recipient(hit) => {
            let event = HistoryEvent::ObjectDamage {
                candidate: HistoryDamageRole::Recipient,
                other: damage_source(hit.source.as_deref())?,
                kind: damage_kind(hit.damage),
                excess: false,
            };
            term(turn(&hit.window)?, event, HistoryPlayer::Any)
        }
        Source(dealt) => {
            use ast::DamageHistoryPredicateSourceTo::{ObjectRef, PlayerRef};
            let (window, kind) = (turn(&dealt.window)?, damage_kind(dealt.damage));
            let to_player = |player| {
                let event = HistoryEvent::Damage {
                    source: Pred::default(),
                    kind,
                    candidate: true,
                };
                term(window, event, player)
            };
            let to_object = |other| {
                let event = HistoryEvent::ObjectDamage {
                    candidate: HistoryDamageRole::Source,
                    other,
                    kind,
                    excess: false,
                };
                term(window, event, HistoryPlayer::Any)
            };
            match dealt.to.as_deref() {
                Some(PlayerRef(player)) => to_player(damaged_player(player)?),
                Some(ObjectRef(object)) => to_object(one_damage_source(object)?),
                None => Atom::AnyOf {
                    alternatives: vec![
                        Pred(vec![to_player(HistoryPlayer::Any)]),
                        Pred(vec![to_object(Pred::default())]),
                    ],
                },
            }
        }
    })
}

/// CR 120.3, 120.10, 608.2i: damage a clause says one thing was dealt, or
/// dealt: where the clause names it, how it is named, and what is said of it.
/// `None` where it only asks what a player was dealt.
pub(crate) fn object_damage(
    clause: &ast::ConditionDamageHistory,
) -> Option<(&'static str, &ast::ObjectRef, Atom)> {
    use ast::ConditionDamageHistoryQuantity as Field;
    use ast::DamageHistoryPredicateSourceTo::{ObjectRef, PlayerRef};
    let kind = damage_kind(clause.damage);
    let excess = clause.excess.is_some();
    let mut player = HistoryPlayer::Any;
    let (at, thing, event) = match (clause.source.as_deref(), clause.to.as_deref()?) {
        (Some(source), ObjectRef(to)) if matches!(**to, ast::ObjectRef::Filter(_)) => {
            let event = HistoryEvent::ObjectDamage {
                candidate: HistoryDamageRole::Source,
                other: one_damage_source(to)?,
                kind,
                excess,
            };
            ("source", source, event)
        }
        (source, ObjectRef(to)) if !matches!(**to, ast::ObjectRef::Filter(_)) => {
            let event = HistoryEvent::ObjectDamage {
                candidate: HistoryDamageRole::Recipient,
                other: source.map_or(Some(Pred::default()), one_damage_source)?,
                kind,
                excess,
            };
            ("to", &**to, event)
        }
        (Some(source), PlayerRef(to)) if one_damage_source(source).is_none() && !excess => {
            player = damaged_player(to)?;
            let event = HistoryEvent::Damage {
                source: Pred::default(),
                kind,
                candidate: true,
            };
            ("source", source, event)
        }
        _ => return None,
    };
    let query = HistoryQuery {
        aggregate: match clause.quantity {
            Field::Total => HistoryAggregate::Sum {
                field: HistoryField::Amount {},
            },
            Field::PositiveEvent => HistoryAggregate::Exists {},
        },
        ..HistoryQuery::count(damage_window(clause.during)?, event, player)
    };
    let (cmp, value) = fixed_comparison(&clause.comparison)?;
    let term = Atom::History {
        query: Box::new(query),
        cmp,
        value: value.into(),
    };
    Some((at, thing, term))
}

fn damage_window(during: ast::ConditionDamageHistoryDuring) -> Option<HistoryWindow> {
    use ast::ConditionDamageHistoryDuring as During;
    Some(match during {
        During::ThisTurn => HistoryWindow::Turn,
        During::ThisCombat => HistoryWindow::Combat,
        During::LastTurn => HistoryWindow::PreviousTurn,
        During::ObjectLifetime => return None,
    })
}

/// CR 608.2h: whether a player filter tests each member's own history
/// this turn ("each opponent who drew two or more cards this turn").
pub(crate) fn reads_player_history(filter: &ast::PlayerFilter) -> bool {
    filter.life_change.is_some()
        || filter.zone_change_history.is_some()
        || filter.damage_history.as_ref().is_some_and(|history| {
            matches!(
                history.window.as_ref(),
                ast::PlayerFilterDamageHistoryWindow::During(_)
            )
        })
        || filter.event_results.as_ref().is_some_and(|results| {
            matches!(results.of.relation.as_deref(), Some(ast::ObjectRelation::EventResult(event))
                if event.scope == ast::ObjectRelationEventResultScope::ThisTurn)
        })
}

/// CR 608.2h, 102.1: one member's own history this turn, as the condition
/// of a player filter whose member is `player`: draws (CR 121.1), life lost
/// or gained (CR 119.3), damage dealt to the member (CR 120.2a), and
/// permanents that entered under the member's control. `Err` names the
/// refusal; [`reads_player_history`] decides whether the filter is one.
pub(crate) fn player_history(
    filter: &ast::PlayerFilter,
    player: HistoryPlayer,
    reject: &dyn Fn(&str) -> Failure,
) -> Result<kir::Cond, Failure> {
    let reject = |detail: &str| reject(&format!("player_history:{detail}"));
    let fields = crate::operands::player_filter_fields(filter);
    let check = match fields.as_slice() {
        ["eventResults"] => {
            let results = filter.event_results.as_deref().expect("present field");
            let of = results.of.as_ref();
            let Some(ast::ObjectRelation::EventResult(event)) = of.relation.as_deref() else {
                return Err(reject("event_results:relation"));
            };
            if event.event != ast::ObjectRelationEventResultEvent::Draw
                || event.who.is_some()
                || present_fields(of)
                    .iter()
                    .any(|field| !matches!(*field, "cls" | "relation"))
                || !matches!(of.cls, None | Some(ast::ObjectFilterCls::Card))
            {
                return Err(reject("event_results:shape"));
            }
            Check::compared(
                HistoryQuery::count(HistoryWindow::Turn, HistoryEvent::Draw {}, player),
                &results.comparison,
            )
            .ok_or_else(|| reject("comparison"))?
        }
        ["lifeChange"] => {
            let change = filter.life_change.as_deref().expect("present field");
            let ast::LitThisTurn::ThisTurn = change.during;
            let query = HistoryQuery::life(
                HistoryWindow::Turn,
                player,
                change.change == ast::PlayerFilterLifeChangeChange::Gained,
            );
            match change.comparison.as_deref() {
                None => Check::occurred(query),
                Some(comparison) => {
                    Check::compared(query, comparison).ok_or_else(|| reject("comparison"))?
                }
            }
        }
        ["damageHistory"] => {
            let history = filter.damage_history.as_deref().expect("present field");
            let ast::PlayerFilterDamageHistoryWindow::During(window) = history.window.as_ref()
            else {
                return Err(reject("damage_history:window"));
            };
            let window = match window.during {
                ast::PlayerFilterDamageHistoryWindowDuringDuring::ThisTurn => HistoryWindow::Turn,
                ast::PlayerFilterDamageHistoryWindowDuringDuring::ThisCombat => {
                    return Err(reject("damage_history:window"));
                }
            };
            let source = damage_source(history.source.as_deref())
                .ok_or_else(|| reject("damage_history:source"))?;
            let event = HistoryEvent::Damage {
                source,
                kind: damage_kind(history.damage),
                candidate: false,
            };
            Check::occurred(HistoryQuery {
                aggregate: HistoryAggregate::Exists {},
                ..HistoryQuery::count(window, event, player)
            })
        }
        ["zoneChangeHistory"] => {
            let history = filter
                .zone_change_history
                .as_deref()
                .expect("present field");
            let clause = ast::ConditionZoneChangeHistory {
                event: history.event,
                subject: history.subject.clone(),
                from: history.from.clone(),
                to: history.to.clone(),
                controller_at_move: None,
                during: history.during,
            };
            zone_change(&clause, Some(player), &|detail| reject(detail))?
                .ok_or_else(|| reject("zone_change_history:subject"))?
        }
        _ => return Err(reject(&format!("filter:{}", fields.join("+")))),
    };
    check
        .query
        .check()
        .map_err(|error| reject(&error.to_string()))?;
    Ok(check.query.compare(check.cmp, check.value))
}

pub(super) fn combat_declaration(
    clause: &ast::ConditionCombatActionHistory,
) -> Option<HistoryQuery> {
    use ast::{
        ConditionCombatActionHistoryAction as Action, ConditionCombatActionHistoryDuring as During,
    };
    if matches!(clause.what.as_ref(), ast::ObjectRef::This(object) if object.noun == "spell")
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
    Some(source_declared(window, role))
}

/// CR 508.1a, 509.1a: what a clause says of the attacks or blocks of the one
/// thing it names.
pub(crate) fn object_declared(clause: &ast::ConditionCombatActionHistory) -> Option<Atom> {
    use ast::{
        ConditionCombatActionHistoryAction as Action, ConditionCombatActionHistoryDuring as During,
    };
    let role = match clause.action {
        Action::Attacked => HistoryCombatRole::Attacker,
        Action::Blocked => HistoryCombatRole::Blocker,
        // An effect can also make a creature blocked (CR 509.1h).
        Action::WasBlocked => return None,
    };
    let (window, player) = match clause.during.as_ref() {
        During::ThisTurn => (HistoryWindow::Turn, HistoryPlayer::Any),
        During::ThisCombat => (HistoryWindow::Combat, HistoryPlayer::Any),
        During::LastTurnOf(last) => {
            let player = match last.last_turn_of.as_ref() {
                ast::PlayerRef::You(_) => HistoryPlayer::Controller,
                ast::PlayerRef::Controller(one) if *one.of == *clause.what => {
                    HistoryPlayer::CandidateController
                }
                _ => return None,
            };
            (HistoryWindow::OwnLastTurn, player)
        }
    };
    let event = HistoryEvent::CombatDeclaration {
        role,
        participant: Pred::default(),
        defender: None,
        counterpart: None,
        candidate: true,
    };
    Some(Atom::history(HistoryQuery {
        aggregate: HistoryAggregate::Exists {},
        ..HistoryQuery::count(window, event, player)
    }))
}

/// CR 508.1a, 509.1a: the source itself was declared as that.
pub(super) fn source_declared(window: HistoryWindow, role: HistoryCombatRole) -> HistoryQuery {
    HistoryQuery {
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
    }
}

pub(super) fn damage(clause: &ast::ConditionDamageHistory) -> Option<Check> {
    use ast::ConditionDamageHistoryQuantity as Field;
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
    let player = damaged_player(player)?;
    let source = match source.as_deref() {
        None => Pred::default(),
        Some(source) => one_damage_source(source)?,
    };
    let window = damage_window(*during)?;
    let any = fixed_comparison(comparison)? == (Cmp::AtLeast, 1);
    let aggregate = match quantity {
        // CR 120.4: any damage at all is one event of it.
        Field::Total if any && player != HistoryPlayer::Controller => HistoryAggregate::Exists {},
        Field::Total => HistoryAggregate::Sum {
            field: HistoryField::Amount {},
        },
        Field::PositiveEvent if any => HistoryAggregate::Exists {},
        Field::PositiveEvent => return None,
    };
    let query = HistoryQuery {
        window,
        player,
        event: HistoryEvent::Damage {
            source,
            kind: damage_kind(*damage),
            candidate: false,
        },
        aggregate,
    };
    query.check().ok()?;
    Check::compared(query, comparison).map(Check::of_one)
}
