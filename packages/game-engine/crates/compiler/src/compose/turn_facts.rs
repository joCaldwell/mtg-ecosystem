//! Lower printed temporal clauses into queries over committed occurrences.
use super::*;
use crate::resolution::{RefEntry, ResolvedRef, object_role_label};
use kir::{
    Cmp, HistoryAggregate, HistoryCast, HistoryCombatRole, HistoryEvent, HistoryField,
    HistoryPlayer, HistoryQuery, HistoryWindow, HistoryZone,
};
use mtg_contracts::{ManaTest, SourceMark};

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

fn turn_window(during: ast::ConditionLifeChangeDuring) -> HistoryWindow {
    match during {
        ast::ConditionLifeChangeDuring::ThisTurn => HistoryWindow::Turn,
        ast::ConditionLifeChangeDuring::LastTurn => HistoryWindow::PreviousTurn,
    }
}

fn actor(who: &ast::PlayerRef) -> Option<HistoryPlayer> {
    match who {
        ast::PlayerRef::You(_) => Some(HistoryPlayer::Controller),
        ast::PlayerRef::AnOpponent(_) => Some(HistoryPlayer::Opponents),
        ast::PlayerRef::APlayer(_) => Some(HistoryPlayer::Any),
        _ => None,
    }
}

// CR 119.3, 120.4: a single player's total can be tested by the
// maximum only for a positive lower bound. Every retained row is positive.
fn per_player_amount(cmp: Cmp, value: i64) -> Option<HistoryAggregate> {
    match (cmp, value) {
        (Cmp::AtLeast, 1) => Some(HistoryAggregate::Exists {}),
        (Cmp::AtLeast, 2..) => Some(HistoryAggregate::MaxPerPlayer {
            field: Some(HistoryField::Amount {}),
        }),
        _ => None,
    }
}

// CR 119.2–4, 120.3: life history measures settled changes, in points.
// For an existential positive test a single retained positive row suffices.
fn life(
    clause: &ast::ConditionLifeChange,
    reject: &dyn Fn(&str) -> Failure,
) -> Result<Check, Failure> {
    let ast::ConditionLifeChange {
        who,
        change,
        during,
        comparison,
    } = clause;
    let player = actor(who).ok_or_else(|| reject("life_change:who"))?;
    let (cmp, value) =
        fixed_comparison(comparison).ok_or_else(|| reject("life_change:comparison"))?;
    let query = HistoryQuery::life(
        turn_window(*during),
        player,
        *change == ast::PlayerFilterLifeChangeChange::Gained,
    );
    let aggregate = match player {
        HistoryPlayer::Controller => query.aggregate,
        _ => {
            per_player_amount(cmp, value).ok_or_else(|| reject("life_change:per_player_amount"))?
        }
    };
    Ok(Check {
        query: HistoryQuery { aggregate, ..query },
        cmp,
        value: value.into(),
    })
}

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

/// CR 508.1a, 508.4: the attackers one player, or anyone, declared.
fn attackers(
    during: ast::PlayerFilterDamageHistoryWindowDuringDuring,
    player: HistoryPlayer,
    defender: Option<HistoryPlayer>,
    aggregate: HistoryAggregate,
) -> HistoryQuery {
    use ast::PlayerFilterDamageHistoryWindowDuringDuring as During;
    HistoryQuery {
        window: match during {
            During::ThisTurn => HistoryWindow::Turn,
            During::ThisCombat => HistoryWindow::Combat,
        },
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

// CR 121.1, 701.7, 701.9: the ledger counts individual draws, discards
// and token creations. It does not retain their subjects' characteristics.
fn action(
    clause: &ast::ConditionPlayerActionHistory,
    reject: &dyn Fn(&str) -> Failure,
) -> Result<Check, Failure> {
    use ast::PlayerHistoryAction as Action;
    use ast::PlayerHistoryActionVariant0Action::Sacrifice;
    let ast::ConditionPlayerActionHistory {
        who,
        action,
        comparison,
        during,
    } = clause;
    let player = actor(who).ok_or_else(|| reject("player_action_history:who"))?;
    let event = match action.as_ref() {
        Action::PutCounters(put) => {
            return counters_placed(put, player, comparison, *during, reject);
        }
        Action::Variant0(action) if action.action == Sacrifice => {
            return sacrificed(&action.what, player, comparison, *during, reject);
        }
        action => counted_action(action)
            .map_err(|detail| reject(&format!("player_action_history:{detail}")))?,
    };
    count_occurrences(
        HistoryQuery::count(turn_window(*during), event, player),
        comparison,
        player != HistoryPlayer::Controller,
        &|detail| reject(&format!("player_action_history:{detail}")),
    )
}

/// CR 121.1, 701.9, 111.1: a draw, discard or token creation the ledger
/// counts one per occurrence. `Err` names the refused action.
fn counted_action(action: &ast::PlayerHistoryAction) -> Result<HistoryEvent, String> {
    use ast::PlayerHistoryActionVariant0Action::{CreateToken, Discard};
    use ast::{ObjectFilterCls as Class, PlayerHistoryAction as Action};
    Ok(match action {
        Action::Variant2(action)
            if action.action == ast::PlayerHistoryActionVariant2Action::Draw =>
        {
            HistoryEvent::Draw {}
        }
        Action::Variant0(action) => match action.action {
            Discard if unqualified(&action.what, Class::Card) => HistoryEvent::Discard {
                cycled: false,
                card: Pred::default(),
            },
            CreateToken if unqualified(&action.what, Class::Token) => HistoryEvent::CreateToken {},
            Discard | CreateToken => return Err("subject".into()),
            other => return Err(other.as_str().into()),
        },
        Action::Variant2(action) => return Err(action.action.as_str().into()),
        other => return Err(variant(other)),
    })
}

// CR 122.1, 122.6: "if you put a counter on a creature this turn" asks
// whether that player placed any counter on a permanent that matched as it
// was just after the placement (CR 608.2i); "if a counter was put on this
// creature" asks it of any player. Only existence this turn is read.
fn counters_placed(
    put: &ast::PlayerHistoryActionPutCounters,
    player: HistoryPlayer,
    comparison: &ast::Comparison,
    during: ast::ConditionLifeChangeDuring,
    reject: &dyn Fn(&str) -> Failure,
) -> Result<Check, Failure> {
    let reject = |detail: &str| reject(&format!("player_action_history:{detail}"));
    if !matches!(
        *put.counter,
        ast::ObjectFilterCounterConstraintsItemCounter::Any
    ) {
        return Err(reject("counter_kind"));
    }
    use ast::PlayerHistoryActionPutCountersOn as On;
    let holder = match put.on.as_ref() {
        On::Filter(on) => crate::operands::lower_event_filter(&on.filter)?,
        On::Object(on) if crate::references::names_source(&on.what) => Pred::source(),
        On::Object(_) => return Err(reject("counter_holder")),
    };
    if during != ast::ConditionLifeChangeDuring::ThisTurn {
        return Err(reject("counters_window"));
    }
    if fixed_comparison(comparison) != Some((Cmp::AtLeast, 1)) {
        return Err(reject("counter_count"));
    }
    Ok(Check::occurred(HistoryQuery {
        aggregate: HistoryAggregate::Exists {},
        ..HistoryQuery::count(
            HistoryWindow::Turn,
            HistoryEvent::CountersPlaced { holder },
            player,
        )
    }))
}

// CR 701.21a: "if you sacrificed a Food this turn" asks whether the
// controller sacrificed a permanent that matched as it last existed on the
// battlefield (CR 608.2h). Only existence this turn is read.
fn sacrificed(
    what: &ast::ObjectFilter,
    player: HistoryPlayer,
    comparison: &ast::Comparison,
    during: ast::ConditionLifeChangeDuring,
    reject: &dyn Fn(&str) -> Failure,
) -> Result<Check, Failure> {
    let reject = |detail: &str| reject(&format!("player_action_history:{detail}"));
    if player != HistoryPlayer::Controller {
        return Err(reject("sacrificer"));
    }
    let object = crate::operands::lower_event_filter(what)?;
    if during != ast::ConditionLifeChangeDuring::ThisTurn {
        return Err(reject("sacrifice_window"));
    }
    if fixed_comparison(comparison) != Some((Cmp::AtLeast, 1)) {
        return Err(reject("sacrifice_count"));
    }
    Ok(Check::occurred(HistoryQuery {
        aggregate: HistoryAggregate::Exists {},
        ..HistoryQuery::count(
            HistoryWindow::Turn,
            HistoryEvent::Sacrifice { object },
            player,
        )
    }))
}

fn unqualified(filter: &ast::ObjectFilter, class: ast::ObjectFilterCls) -> bool {
    filter.cls == Some(class) && present_fields(filter) == ["cls"]
}

fn count_occurrences(
    query: HistoryQuery,
    comparison: &ast::Comparison,
    per_player: bool,
    reject: &dyn Fn(&str) -> Failure,
) -> Result<Check, Failure> {
    let mut check = Check::compared(query, comparison).ok_or_else(|| reject("comparison"))?;
    if per_player && (check.cmp, &check.value) != (Cmp::AtLeast, &1.into()) {
        // The maximum only answers a positive lower bound for some player.
        // Equality and upper bounds would need to see individual totals.
        if check.cmp != Cmp::AtLeast || check.value < 1.into() {
            return Err(reject("per_player_count"));
        }
        check.query.aggregate = HistoryAggregate::MaxPerPlayer { field: None };
    }
    Ok(check)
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
            crate::operands::lower_event_filter(&source.filter).ok()?
        }
        _ => return None,
    })
}

/// CR 510.2: combat damage, or any damage.
fn combat_damage(damage: Option<ast::PlayerFilterDamageHistoryDamage>) -> Option<bool> {
    match damage {
        Some(ast::PlayerFilterDamageHistoryDamage::Combat) => Some(true),
        None => Some(false),
        _ => None,
    }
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
            let combat =
                combat_damage(history.damage).ok_or_else(|| reject("damage_history:damage"))?;
            Check::occurred(HistoryQuery {
                aggregate: HistoryAggregate::Exists {},
                ..HistoryQuery::count(window, HistoryEvent::Damage { source, combat }, player)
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

pub(super) fn lower(
    condition: &ast::Condition,
    reject: &dyn Fn(&str) -> Failure,
) -> Result<Option<Check>, Failure> {
    use ast::Condition::*;
    match condition {
        LifeChange(clause) => life(clause, reject).map(Some),
        PlayerActionHistory(clause) => action(clause, reject).map(Some),
        ZoneChangeHistory(clause) => zone_change(clause, None, reject),
        _ => Ok(other(condition)),
    }
}

fn other(condition: &ast::Condition) -> Option<Check> {
    use ast::Condition::*;
    match condition {
        Attacked(clause) => {
            let ast::ConditionAttacked {
                who,
                during: ast::PlayerFilterDamageHistoryWindowDuringDuring::ThisTurn,
                with,
                count,
                group_constraints: None,
            } = clause.as_ref()
            else {
                return None;
            };
            // CR 508.1a, 508.4: only creatures declared as attackers attacked.
            if !matches!(who.as_ref(), ast::PlayerRef::You(_))
                || with.as_deref().is_some_and(|f| {
                    present_fields(f) != ["types"]
                        || !matches!(f.types.as_deref(), Some([kind]) if kind == "creature")
                })
            {
                return None;
            }
            let query = HistoryQuery {
                window: HistoryWindow::Turn,
                player: HistoryPlayer::Controller,
                event: HistoryEvent::CombatDeclaration {
                    role: HistoryCombatRole::Attacker,
                    participant: Pred::default(),
                    defender: None,
                    counterpart: None,
                    candidate: false,
                },
                aggregate: HistoryAggregate::Exists {},
            };
            match count.as_deref() {
                None => Some(Check::occurred(query)),
                Some(comparison) if with.is_some() => Check::compared(
                    HistoryQuery {
                        aggregate: HistoryAggregate::DistinctParticipants {},
                        ..query
                    },
                    comparison,
                ),
                Some(_) => None,
            }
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
        _ => None,
    }
}

/// CR 601.2i, 602.2b, 608.2c, 608.2i: a resolving condition reads
/// committed occurrences this turn.
/// The block account proves whose life or actions the printed player names.
pub(super) fn resolving(
    condition: &ast::Condition,
    controller: impl Fn() -> Result<bool, Failure>,
) -> Result<Option<Check>, Failure> {
    use ast::{Condition as C, ObjectFilterCls as Class, PlayerRef};
    let reject = || unsupported("compose.control", "graveyard_history_shape");
    let (event, comparison) = match condition {
        C::LifeChange(clause)
            if matches!(clause.who.as_ref(), PlayerRef::You(_))
                && clause.during == ast::ConditionLifeChangeDuring::ThisTurn
                && clause.change == ast::PlayerFilterLifeChangeChange::Gained =>
        {
            if let Ok(check) = life(clause, &|_| reject()) {
                return Ok(controller()?.then_some(check));
            }
            return Ok(None);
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
        // CR 608.2h, 700.4: "if a creature died this turn", read as the
        // step is performed.
        C::ZoneChangeHistory(clause)
            if clause.controller_at_move.is_none()
                && clause.during == ast::PlayerFilterZoneChangeHistoryDuring::ThisTurn =>
        {
            return zone_change(clause, None, &|detail| {
                unsupported("compose.control", detail)
            });
        }
        C::Attacked(_) if controller()? => return Ok(other(condition)),
        C::DamageHistory(_) => return Ok(other(condition)),
        C::CastCount(clause)
            if matches!(
                clause.who.as_ref(),
                ast::AmountPlayerActionCountWho::AllPlayersCombined
            ) =>
        {
            return Ok(other(condition));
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
            if matches!(comparison.op, ast::ComparisonOp::Ge | ast::ComparisonOp::Gt)
                && let Some(player @ (HistoryPlayer::Any | HistoryPlayer::Opponents)) =
                    actor(who) =>
        {
            (player, HistoryAggregate::MaxPerPlayer { field: None })
        }
        _ => return None,
    };
    let filter = Filter::of(what).unwrap_or_default();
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
        // CR 702.185c: "a spell was warped" was cast for its warp cost.
        None if what.cls == Some(Spell)
            && present_fields(what) == ["cls", "cast_for_keyword_cost"] =>
        {
            let Some(ast::LitWarp::Warp) = what.cast_for_keyword_cost else {
                return None;
            };
            HistoryCast {
                paid_cost: Some(PaidOptions::Keyword(CastKeyword::Warp)),
                ..HistoryCast::default()
            }
        }
        // "A blue spell", "a creature spell", "a red instant or sorcery spell".
        None if (what.colors.is_some() || what.types.is_some())
            && what.cls == Some(Spell)
            && (present_fields(what).iter()).all(|field| {
                matches!(*field, "cls" | "colors" | "types" | "all_of" | "any_of")
            }) =>
        {
            let printed = ast::ObjectFilter {
                cls: None,
                ..what.as_ref().clone()
            };
            HistoryCast {
                spell: crate::operands::lower_event_filter(&printed).ok()?,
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

fn zone_change(
    clause: &ast::ConditionZoneChangeHistory,
    member: Option<HistoryPlayer>,
    reject: &dyn Fn(&str) -> Failure,
) -> Result<Option<Check>, Failure> {
    use ast::PlayerFilterZoneChangeHistoryDuring as During;
    let ast::ConditionZoneChangeHistory {
        event,
        subject,
        from,
        to,
        controller_at_move,
        during,
    } = clause;
    let ast::PlayerFilterZoneChangeHistorySubject::Filter(subject) = subject.as_ref() else {
        // The source-entry measure handles the existing singular source form.
        return Ok(None);
    };
    let reject = |detail: &str| reject(&format!("zone_change_history:{detail}"));
    let window = match during {
        During::ThisTurn => HistoryWindow::Turn,
        During::LastTurn => HistoryWindow::PreviousTurn,
        During::ThisCombat => return Err(reject("window")),
    };
    // CR 608.2h: a player filter's member is the controller at each move.
    let player = match (controller_at_move, member) {
        (None, None) => HistoryPlayer::Any,
        (None, Some(member)) => member,
        (Some(who), None) => actor(who).ok_or_else(|| reject("controller_at_move"))?,
        (Some(_), Some(_)) => return Err(reject("controller_at_move")),
    };
    let route =
        move_route(*event, from.as_deref(), to.as_deref()).ok_or_else(|| reject("route"))?;
    let query = move_count(window, route, &subject.filter, player, &reject)?;
    count_occurrences(
        query,
        &subject.comparison,
        controller_at_move.is_some() && player != HistoryPlayer::Controller,
        &reject,
    )
    .map(Some)
}

/// CR 603.6a, 603.10a, 608.2h: the recorded moves along `route` of objects
/// matching `object` as they entered or last existed, under `player` then.
fn move_count(
    window: HistoryWindow,
    (from, to): (HistoryZone, HistoryZone),
    object: &ast::ObjectFilter,
    player: HistoryPlayer,
    reject: &dyn Fn(&str) -> Failure,
) -> Result<HistoryQuery, Failure> {
    let object = crate::operands::lower_event_filter(object)?;
    let event = HistoryEvent::Move {
        from,
        to,
        object,
        candidate: false,
    };
    let query = HistoryQuery::count(window, event, player);
    query.check().map_err(|error| reject(&error.to_string()))?;
    Ok(query)
}

/// CR 700.4: "dies", or "put into a graveyard from the battlefield": a
/// move from the battlefield to a graveyard. A printed destination owner
/// must be `owner`.
pub(crate) fn departure(
    history: &ast::ObjectFilterZoneChangeHistory,
    owner: Option<&ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner>,
) -> bool {
    use ast::ObjectFilterZoneChangeHistoryEvent as Event;
    let ast::ObjectFilterZoneChangeHistory {
        event,
        from,
        to,
        controller_at_move: _,
        during: ast::LitThisTurn::ThisTurn,
        negated: None,
    } = history
    else {
        return false;
    };
    let from_battlefield = matches!(
        from.as_deref(),
        Some(ast::ObjectFilterZoneChangeHistoryFrom::ZoneRef(zone))
            if zone.zone == ast::Zone::Battlefield
                && zone.position.is_none()
                && zone.depth.is_none()
                && zone.owner.is_none()
    );
    let to_graveyard = match to.as_deref() {
        None => *event == Event::Dies,
        Some(zone) => {
            zone.zone == ast::Zone::Graveyard
                && zone.position.is_none()
                && zone.depth.is_none()
                && (zone.owner.is_none() || zone.owner.as_deref() == owner)
        }
    };
    matches!(event, Event::Dies | Event::PutIntoZone) && from_battlefield && to_graveyard
}

/// CR 608.2h-i, 700.4: "the number of [creatures] that died [under your
/// control] this turn", or that "you had enter": one count of recorded moves
/// read as the step is performed. `Ok(None)`: the filter counts no moves, as
/// "creatures you control that entered this turn" counts the board.
pub(crate) fn moves_this_turn(filter: &ast::ObjectFilter) -> Result<Option<kir::Amount>, Failure> {
    use ast::ObjectFilterZoneChangeHistoryEvent as Event;
    let Some(history) = filter.zone_change_history.as_deref() else {
        return Ok(None);
    };
    let arrival = history.event == Event::Enters;
    if filter.zone.is_some() || arrival && history.controller_at_move.is_none() {
        return Ok(None);
    }
    let reject = |detail: &str| {
        crate::operands::operand("amount", format!("count:zone_change_history:{detail}"))
    };
    let any_owner = ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner::Any;
    let route = match history {
        ast::ObjectFilterZoneChangeHistory {
            negated: Some(_), ..
        } => None,
        history if arrival => move_route(
            ast::PlayerFilterZoneChangeHistoryEvent::Enters,
            history.from.as_deref(),
            history.to.as_deref(),
        ),
        history => departure(history, Some(&any_owner))
            .then_some((HistoryZone::Battlefield, HistoryZone::Graveyard)),
    }
    .ok_or_else(|| reject("route"))?;
    let ast::LitThisTurn::ThisTurn = history.during;
    // CR 608.2h: "under your control" names the controller at each move.
    let player = match history.controller_at_move.as_deref() {
        None => HistoryPlayer::Any,
        Some(ast::PlayerRef::You(_)) => HistoryPlayer::Controller,
        Some(_) => return Err(reject("controller_at_move")),
    };
    let mut object = filter.clone();
    object.zone_change_history = None;
    let query = move_count(HistoryWindow::Turn, route, &object, player, &reject)?;
    Ok(Some(query.amount()))
}

// CR 603.6a, 603.10a, 700.4: an arrival reads the new permanent and a
// departure reads it just before leaving. The event word may fix a zone.
fn move_route(
    event: ast::PlayerFilterZoneChangeHistoryEvent,
    from: Option<&ast::ObjectFilterZoneChangeHistoryFrom>,
    to: Option<&ast::ZoneRef>,
) -> Option<(HistoryZone, HistoryZone)> {
    use HistoryZone::{Any, Battlefield, Graveyard};
    use ast::ObjectFilterZoneChangeHistoryFrom as From;
    use ast::PlayerFilterZoneChangeHistoryEvent::*;
    let from = match from {
        None => None,
        Some(From::ZoneRef(zone)) => Some(move_zone(
            zone.zone,
            zone.position,
            zone.depth,
            zone.owner.as_deref(),
        )?),
        // An explicit origin must name a zone. An unqualified arrival also
        // sees tokens, which enter without coming from another zone.
        Some(From::Anywhere) => return None,
    };
    let to = match to {
        None => None,
        Some(zone) => Some(move_zone(
            zone.zone,
            zone.position,
            zone.depth,
            zone.owner.as_deref(),
        )?),
    };
    let fixed = |printed: Option<HistoryZone>, implied| {
        printed
            .is_none_or(|zone| zone == implied)
            .then_some(implied)
    };
    Some(match event {
        Enters => (from.unwrap_or(Any), fixed(to, Battlefield)?),
        Dies => (fixed(from, Battlefield)?, fixed(to, Graveyard)?),
        LeavesBattlefield => (fixed(from, Battlefield)?, to.unwrap_or(Any)),
        LeavesZone => (from?, to.unwrap_or(Any)),
        PutIntoZone => (from.unwrap_or(Any), to?),
    })
}

fn move_zone(
    zone: ast::Zone,
    position: Option<ast::ObjectFilterZoneChangeHistoryFromZoneRefPosition>,
    depth: Option<i64>,
    owner: Option<&ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner>,
) -> Option<HistoryZone> {
    use ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner as Owner;
    if position.is_some() || depth.is_some() || !matches!(owner, None | Some(Owner::Any)) {
        return None;
    }
    Some(match zone {
        ast::Zone::Battlefield => HistoryZone::Battlefield,
        ast::Zone::Hand => HistoryZone::Hand,
        ast::Zone::Graveyard => HistoryZone::Graveyard,
        ast::Zone::Exile => HistoryZone::Exile,
        ast::Zone::Command => HistoryZone::Command,
        ast::Zone::Library | ast::Zone::Stack => return None,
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
        Some(source) => one_damage_source(source)?,
    };
    let combat = combat_damage(*damage)?;
    let window = match during {
        During::ThisTurn => HistoryWindow::Turn,
        During::ThisCombat => HistoryWindow::Combat,
        During::LastTurn => HistoryWindow::PreviousTurn,
        During::ObjectLifetime => return None,
    };
    let (cmp, value) = fixed_comparison(comparison)?;
    let aggregate = match quantity {
        Field::Total if player != HistoryPlayer::Controller => per_player_amount(cmp, value)?,
        Field::Total => HistoryAggregate::Sum {
            field: HistoryField::Amount {},
        },
        Field::PositiveEvent if (cmp, value) == (Cmp::AtLeast, 1) => HistoryAggregate::Exists {},
        Field::PositiveEvent => return None,
    };
    let query = HistoryQuery {
        window,
        player,
        event: HistoryEvent::Damage { source, combat },
        aggregate,
    };
    query.check().ok()?;
    Some(Check {
        query,
        cmp,
        value: value.into(),
    })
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
            cast_mana(mana).ok()
        }
        _ => None,
    }
}

/// CR 400.7d, 601.2h, 603.4, 608.2h: whose cast the mention at `at` of a
/// triggered ability names: its event's spell, or the source as the trigger
/// on its own cast or entry sees it.
pub(super) fn trigger_reads_cast(
    trigger: Option<&ast::Trigger>,
    refs: &[RefEntry],
    at: &str,
) -> bool {
    use ast::Trigger::{Cast, Enters};
    let own = || {
        matches!(
            reference(refs, "/trigger/what"),
            Some(ResolvedRef::Source(_))
        )
    };
    match reference(refs, at) {
        Some(ResolvedRef::EventObject(object)) => {
            object.role == object_role_label(kir::EventObjectRole::CastSpell)
                || object.role == object_role_label(kir::EventObjectRole::Entered) && own()
        }
        Some(ResolvedRef::Source(_)) => matches!(trigger, Some(Enters(_) | Cast(_))) && own(),
        _ => false,
    }
}

/// CR 601.2h: a condition on the mana spent to cast a spell. `cast` says
/// whether it knows the mention at a path, and which announced spell it is if
/// it isn't the reader's own. `None`: the clause is about something else.
pub(crate) fn mana_spent(
    clause: &ast::Condition,
    path: &str,
    cast: &dyn Fn(&str, &ast::ObjectRef) -> Option<Option<kir::Ref>>,
) -> Option<Result<kir::Cond, &'static str>> {
    let of = |query: HistoryQuery, named: Option<kir::Ref>| match named {
        Some(object) => query.of_cast(object),
        None => query,
    };
    match clause {
        ast::Condition::ManaSpentToCast(mana) => {
            let Some(named) = cast(&format!("{path}/what"), &mana.what) else {
                return Some(Err("mana_spent:subject"));
            };
            let check = cast_mana(mana);
            Some(check.map(|check| of(check.query, named).compare(check.cmp, check.value)))
        }
        ast::Condition::Compare(compare)
            if let ast::Amount::ManaSpent(spent) = compare.value.as_ref() =>
        {
            let read = || {
                let named =
                    cast(&format!("{path}/value/what"), &spent.what).ok_or("mana_spent:subject")?;
                let left = of(spent_amount(spent)?, named).amount();
                if let Some((cmp, value)) = fixed_comparison(&compare.comparison) {
                    let right = kir::Amount::fixed(value);
                    return Ok(kir::Cond::Compare { left, cmp, right });
                }
                let (what, stat) = crate::operands::measured_attribute(&compare.comparison.value)
                    .ok_or("mana_spent:comparison")?;
                let right = match (cast(&format!("{path}/comparison/value/of"), what), stat) {
                    // CR 202.3: a spell copy has a mana value and no cast.
                    (Some(Some(object)), kir::Stat::ManaValue) if named == Some(object) => {
                        kir::Amount::StatOf { object, stat }
                    }
                    (Some(None), kir::Stat::ManaValue) if named.is_none() => {
                        HistoryQuery::cast_value().amount()
                    }
                    (_, kir::Stat::Power | kir::Stat::Toughness)
                        if crate::references::names_source(what) =>
                    {
                        let object = kir::Ref::Source;
                        kir::Amount::SignedStatOf { object, stat }
                    }
                    _ => return Err("mana_spent:comparison"),
                };
                Ok(compared(left, compare.comparison.op, right))
            };
            Some(read())
        }
        _ => None,
    }
}

/// `left op right`, where an absent side leaves the test unmet.
pub(super) fn compared(left: kir::Amount, op: ast::ComparisonOp, right: kir::Amount) -> kir::Cond {
    use ast::ComparisonOp::*;
    let (cmp, negated) = match op {
        Ge => (Cmp::AtLeast, false),
        Le => (Cmp::AtMost, false),
        Eq => (Cmp::Exactly, false),
        Gt => (Cmp::AtMost, true),
        Lt => (Cmp::AtLeast, true),
    };
    let test = kir::Cond::Compare { left, cmp, right };
    if negated {
        kir::Cond::Not {
            condition: Box::new(test),
        }
    } else {
        test
    }
}

/// The block account's unscoped referent at `path`.
pub(super) fn reference<'a>(refs: &'a [RefEntry], path: &str) -> Option<&'a ResolvedRef> {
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

/// CR 702.33d, 702.174m: the cost the entering permanent's own cast paid;
/// "if the gift was promised" names no object and means that same cast.
pub(super) fn entry_paid(
    refs: &[RefEntry],
    path: &str,
    clause: &ast::Condition,
) -> Option<HistoryQuery> {
    let (what, query) = paid_cost_read(clause)?;
    let own = match what {
        Some(_) => names_own_entry(refs, path),
        None => matches!(
            reference(refs, "/trigger/what"),
            Some(ResolvedRef::Source(_))
        ),
    };
    own.then_some(query)
}

/// CR 400.7d, 601.2b, 603.4, 707.10: own entry reads the origin of the
/// cast or the paid cost of the completing spell. A cast trigger reads
/// the paid costs of its event's spell.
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
                && super::condition::own_hand_cast(cast) =>
        {
            Some(Check::occurred(HistoryQuery::own_cast_from(
                HistoryZone::OwnHand,
            )))
        }
        ast::Condition::Kicked(kicked)
            if matches!(pattern, kir::EventPattern::Cast { .. })
                && !pattern.casts_source()
                && matches!(reference(refs, &format!("{path}/what")), Some(ResolvedRef::EventObject(object))
                    if object.role == object_role_label(kir::EventObjectRole::CastSpell))
                && is_kicked(kicked) =>
        {
            // CR 702.33d: another spell's kicker is any it was printed with.
            let paid = PaidOptions::Keyword(CastKeyword::Kicker);
            Some(Check::occurred(HistoryQuery::paid_cost(paid)))
        }
        _ if *pattern == kir::EventPattern::self_enters() => {
            entry_paid(refs, path, clause).map(Check::occurred)
        }
        _ => None,
    }
}

/// CR 702.33d, 702.137a, 702.138b: the paid-cost read of a "kicked",
/// "[keyword] cost was paid" or "escaped" condition, and the object it names.
pub(crate) fn paid_cost_read(
    clause: &ast::Condition,
) -> Option<(Option<&ast::ObjectRef>, HistoryQuery)> {
    match clause {
        ast::Condition::Kicked(kicked) => {
            kicked_cost(kicked).map(|c| (Some(&*kicked.what), c.query))
        }
        ast::Condition::KeywordChoice(k) => {
            use ast::LinkedChoiceKeyword as Linked;
            let keyword = match k.keyword {
                Linked::Escape => CastKeyword::Escape,
                Linked::Spectacle => CastKeyword::Spectacle,
                Linked::Prowl => CastKeyword::Prowl,
                Linked::Surge => CastKeyword::Surge,
                Linked::Freerunning => CastKeyword::Freerunning,
                Linked::Sneak => CastKeyword::Sneak,
                Linked::Mayhem => CastKeyword::Mayhem,
                Linked::Gift => CastKeyword::Gift,
                _ => return None,
            };
            Some((k.what.as_deref(), own_paid(keyword)))
        }
        // "If the {1}{B} cost was paid": the one alternative cost printed.
        ast::Condition::AlternativeCostPaid(_) => {
            let paid = PaidOptions::Own(cast_options::own_alternative());
            Some((None, HistoryQuery::paid_cost(paid)))
        }
        _ => None,
    }
}

/// CR 607.2i: this card's own options with the keyword.
pub(crate) fn own_paid(keyword: CastKeyword) -> HistoryQuery {
    HistoryQuery::paid_cost(PaidOptions::Own(cast_options::own(keyword)))
}

/// CR 702.33d: this card's kicker, including multikicker.
pub(super) fn kicked_cost(kicked: &ast::ConditionKicked) -> Option<Check> {
    is_kicked(kicked).then(|| Check::occurred(own_paid(CastKeyword::Kicker)))
}

/// CR 702.33d: at least one payment of any kicker cost.
fn is_kicked(kicked: &ast::ConditionKicked) -> bool {
    kicked.kicker_cost.is_none()
        && kicked.comparison.op == ast::ComparisonOp::Ge
        && fixed_comparison(&kicked.comparison) == Some((Cmp::AtLeast, 1))
}

/// CR 106.1b, 106.3, 601.2h: "[at least N] [kind of] mana [from a source] was
/// spent".
pub(super) fn cast_mana(mana: &ast::ConditionManaSpentToCast) -> Result<Check, &'static str> {
    use ast::ConditionManaSpentToCastMana as Mana;
    let test = match mana.mana {
        Mana::Any | Mana::SameColor => ManaTest::ANY,
        Mana::White => ManaTest::color(Color::W),
        Mana::Blue => ManaTest::color(Color::U),
        Mana::Black => ManaTest::color(Color::B),
        Mana::Red => ManaTest::color(Color::R),
        Mana::Green => ManaTest::color(Color::G),
        Mana::Colorless => ManaTest::color(Color::C),
        Mana::Colored => ManaTest::colored(),
        Mana::Snow => ManaTest::from(SourceMark::Snow),
    };
    let mut query = spent_from(test, mana.source.as_deref())?;
    if mana.mana == Mana::SameColor {
        if mana.source.is_some() {
            return Err("mana_spent:source");
        }
        query.aggregate = HistoryAggregate::SameColor {};
    }
    Check::compared(query, &mana.comparison).ok_or("mana_spent:comparison")
}

/// The mana spent on one cast that passes `test` and was made by `source`.
fn spent_from(
    mut test: ManaTest,
    source: Option<&ast::ObjectFilter>,
) -> Result<HistoryQuery, &'static str> {
    if let Some(source) = source {
        if test.from.is_some() {
            return Err("mana_spent:source");
        }
        test.from = Some(source_mark(source)?);
    }
    Ok(HistoryQuery::mana_spent(test))
}

/// CR 106.3: the one thing a phrase like "mana from a Treasure" says of the
/// source.
pub(crate) fn source_mark(source: &ast::ObjectFilter) -> Result<SourceMark, &'static str> {
    let fields: Vec<_> = (crate::operands::present_fields(source).into_iter())
        .filter(|field| *field != "cls")
        .collect();
    let one = |names: &Option<Vec<String>>| match names.as_deref() {
        Some([name]) => name.clone(),
        _ => String::new(),
    };
    let name = match fields.as_slice() {
        ["subtypes"] => one(&source.subtypes),
        ["types"] => one(&source.types),
        _ => String::new(),
    };
    let class = matches!(
        source.cls,
        None | Some(ast::ObjectFilterCls::Source | ast::ObjectFilterCls::Permanent)
    );
    match name.as_str() {
        _ if !class => Err("mana:source-mark:class"),
        "Treasure" => Ok(SourceMark::Treasure),
        "Cave" => Ok(SourceMark::Cave),
        "Desert" => Ok(SourceMark::Desert),
        "artifact" => Ok(SourceMark::Artifact),
        "creature" => Ok(SourceMark::Creature),
        "land" => Ok(SourceMark::Land),
        _ => Err("mana:source-mark:unknown"),
    }
}

/// How much mana, or how many colors of it, one cast was paid with.
pub(crate) fn spent_amount(spent: &ast::AmountManaSpent) -> Result<HistoryQuery, &'static str> {
    let source = spent.source.as_deref();
    match spent.quantity {
        ast::AmountManaSpentQuantity::Total => spent_from(ManaTest::ANY, source),
        ast::AmountManaSpentQuantity::Snow => spent_from(ManaTest::from(SourceMark::Snow), source),
        ast::AmountManaSpentQuantity::DistinctColors if source.is_none() => {
            Ok(HistoryQuery::colors_spent())
        }
        ast::AmountManaSpentQuantity::DistinctColors => Err("mana_spent:source"),
    }
}
