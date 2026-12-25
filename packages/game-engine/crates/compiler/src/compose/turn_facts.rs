//! Lower printed temporal clauses into queries over committed occurrences.
//!
//! - `casts`: cast-history conditions, cast-mana checks, and paid-cost / kicker queries.
//! - `history`: committed-history amounts, player-filter history, combat declarations, and damage history.
//! - `moves`: zone-change history conditions, departure checks, and move-route counts.

mod casts;
mod history;
mod moves;

use super::*;
use crate::operands::{Printed, Thing};
use kir::{
    Cmp, HistoryAggregate, HistoryCombatRole, HistoryEvent, HistoryField, HistoryPlayer,
    HistoryQuery, HistoryWindow, HistoryZone,
};

pub(crate) use casts::{asks_tribute, mana_spent, own_paid, paid_cost_read, spent_amount};
pub(super) use casts::{
    entry_paid, kicked_cost, names_this_spell, reference, spell_mana, spend_only, trigger_cast,
    trigger_reads_cast, was_cast,
};
pub(crate) use history::{
    dealt_or_received, history_amount, object_damage, object_declared, player_history,
    reads_player_history,
};
pub(crate) use moves::{burial, moves_this_turn};

pub(super) struct Check {
    pub query: HistoryQuery,
    pub cmp: Cmp,
    pub value: Quantity,
    /// CR 102.2-102.3: said of some one player among those of the query.
    pub one: bool,
}

impl Check {
    fn compared(query: HistoryQuery, comparison: &ast::Comparison) -> Option<Self> {
        let (cmp, value) = fixed_comparison(comparison)?;
        Some(Self {
            query,
            cmp,
            value: value.into(),
            one: false,
        })
    }

    /// Said of some one of its players. That something happened at all is
    /// the same said of them together.
    fn of_one(self) -> Self {
        let any = (self.cmp, &self.value) == (Cmp::AtLeast, &1.into());
        let several = matches!(
            self.query.player,
            HistoryPlayer::Opponents | HistoryPlayer::Any
        );
        Self {
            one: several && !any,
            ..self
        }
    }

    fn occurred(query: HistoryQuery) -> Self {
        Self {
            query,
            cmp: Cmp::AtLeast,
            value: 1.into(),
            one: false,
        }
    }
}

/// CR 702.142a, 508.1a: the source was declared as an attacker this turn.
pub(super) fn source_attacked() -> kir::Cond {
    history::source_declared(HistoryWindow::Turn, HistoryCombatRole::Attacker)
        .compare(Cmp::AtLeast, 1.into())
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

/// CR 109.5, 608.2i: whom a look back asks about: "you", "an opponent", "a
/// player".
fn one_player(who: &ast::PlayerRef) -> Option<HistoryPlayer> {
    use crate::operands::Who;
    match crate::operands::players(who, &mut crate::operands::Printed::rule()).ok()? {
        Who::One(you) if you.is_you() => Some(HistoryPlayer::Controller),
        Who::Some(PlayerExpr::EachPlayer) => Some(HistoryPlayer::Any),
        Who::Some(PlayerExpr::OpponentsOf { player }) if player.is_you() => {
            Some(HistoryPlayer::Opponents)
        }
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
    let player = one_player(who).ok_or_else(|| reject("life_change:who"))?;
    let query = HistoryQuery::life(
        turn_window(*during),
        player,
        *change == ast::PlayerFilterLifeChangeChange::Gained,
    );
    let mut check = Check::compared(query, comparison)
        .ok_or_else(|| reject("life_change:comparison"))?
        .of_one();
    if player != HistoryPlayer::Controller && !check.one {
        check.query.aggregate = HistoryAggregate::Exists {};
    }
    Ok(check)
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
    let player = one_player(who).ok_or_else(|| reject("player_action_history:who"))?;
    let event = match action.as_ref() {
        Action::PutCounters(put) => {
            return counters_placed(put, player, comparison, *during, reject);
        }
        Action::Activate(ability) if activates_from_graveyard(&ability.what) => {
            HistoryEvent::Activate {
                from: HistoryZone::Graveyard,
            }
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
        On::Filter(on) => Printed::event().describe(&on.filter, Thing::Permanent)?,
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
            HistoryEvent::CountersChanged {
                holder,
                counter: None,
            },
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
    let object = Printed::event().describe(what, Thing::Permanent)?;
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
    let check = Check::compared(query, comparison).ok_or_else(|| reject("comparison"))?;
    Ok(if per_player { check.of_one() } else { check })
}

pub(super) fn lower(
    condition: &ast::Condition,
    reject: &dyn Fn(&str) -> Failure,
) -> Result<Option<Check>, Failure> {
    use ast::Condition::*;
    match condition {
        LifeChange(clause) => life(clause, reject).map(Some),
        PlayerActionHistory(clause) => action(clause, reject).map(Some),
        ZoneChangeHistory(clause) => moves::zone_change(clause, None, reject),
        _ => Ok(other(condition)),
    }
}

fn other(condition: &ast::Condition) -> Option<Check> {
    use ast::Condition::*;
    match condition {
        Attacked(clause) => {
            let ast::ConditionAttacked {
                who,
                during,
                with,
                count,
                group_constraints,
            } = clause.as_ref();
            // CR 508.1a, 508.4: only creatures declared as attackers attacked.
            if !matches!(who.as_ref(), ast::PlayerRef::You(_)) {
                return None;
            }
            // CR 608.2i: an attacker is told of as it was when declared.
            let participant = match with.as_deref() {
                Some(f)
                    if present_fields(f) != ["types"]
                        || !matches!(f.types.as_deref(), Some([kind]) if kind == "creature") =>
                {
                    Printed::event().describe(f, Thing::Permanent).ok()?
                }
                _ => Pred::default(),
            };
            let query = HistoryQuery {
                window: history::declared_window(*during),
                player: HistoryPlayer::Controller,
                event: HistoryEvent::CombatDeclaration {
                    role: HistoryCombatRole::Attacker,
                    participant,
                    defender: None,
                    counterpart: None,
                    candidate: false,
                },
                aggregate: HistoryAggregate::Exists {},
            };
            // "Creatures with total power 6 or greater".
            if let Some(constraints) = group_constraints {
                let [ast::GroupConstraint::AttributeSum(sum)] = constraints.as_slice() else {
                    return None;
                };
                let whole = sum.attribute == ast::ObjectFilterImplicitComparisonAttribute::Power
                    && count.is_none();
                return whole
                    .then(|| {
                        let field = HistoryField::Power {};
                        Check::compared(
                            HistoryQuery {
                                aggregate: HistoryAggregate::Sum { field },
                                ..query
                            },
                            &sum.comparison,
                        )
                    })
                    .flatten();
            }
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
        CastCount(clause) => casts::cast(clause),
        CombatActionHistory(clause) => Some(Check::occurred(history::combat_declaration(clause)?)),
        Conditions(clause) if clause.condition == ast::ConditionConditionsCondition::AnyOf => {
            let [CombatActionHistory(a), CombatActionHistory(b)] = clause.conditions.as_slice()
            else {
                return None;
            };
            let mut query = history::combat_declaration(a)?;
            let other = history::combat_declaration(b)?;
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
        DamageHistory(clause) => history::damage(clause),
        Not(clause) => {
            let CastCount(casts) = clause.of.as_ref() else {
                return None;
            };
            let check = casts::cast(casts)?;
            if check.cmp != Cmp::AtLeast || check.value != 1.into() {
                return None;
            }
            Some(Check {
                cmp: Cmp::Exactly,
                value: 0.into(),
                ..check
            })
        }
        _ => None,
    }
}

/// CR 602.2b: "an ability of a card in a graveyard".
fn activates_from_graveyard(what: &ast::ObjectFilter) -> bool {
    use ast::ObjectFilterCls as Class;
    let Some(ast::ObjectRef::Filter(source)) = what.ability_source.as_deref() else {
        return false;
    };
    what.cls == Some(Class::Ability)
        && present_fields(what) == ["cls", "ability_source"]
        && source.filter.cls == Some(Class::Card)
        && present_fields(&source.filter) == ["cls", "zone"]
        && any_graveyard(source.filter.zone.as_deref())
        && matches!(source.count.as_ref(), ast::Amount::Fixed(one) if one.value == 1)
        && source.up_to.is_none()
        && source.group_constraints.is_none()
        && source.random.is_none()
}

fn any_graveyard(zone: Option<&ast::ZoneRef>) -> bool {
    matches!(zone, Some(ast::ZoneRef {
        zone: ast::Zone::Graveyard,
        owner: Some(owner),
        position: None,
        depth: None,
    }) if matches!(owner.as_ref(), ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner::Any))
}
