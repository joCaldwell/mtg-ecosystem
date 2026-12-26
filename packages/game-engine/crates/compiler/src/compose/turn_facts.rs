//! Lower printed temporal clauses into queries over committed occurrences.
//!
//! - `happened`: what one printed look back says, part by part.
//! - `casts`: cast-history conditions, cast-mana checks, and paid-cost / kicker queries.
//! - `history`: combat declarations, damage, and what one thing did or had done to it.
//! - `moves`: zone changes, departure checks, and move-route counts.

mod casts;
pub(crate) mod happened;
mod history;
mod moves;

use super::*;
use crate::operands::{Printed, Thing};
use kir::{
    Cmp, HistoryAggregate, HistoryCombatRole, HistoryEvent, HistoryField, HistoryPlayer,
    HistoryQuery, HistoryWindow, HistoryZone,
};

pub(crate) use casts::{
    asks_tribute, command_casts_of, mana_spent, own_hand_cast, own_paid, paid_cost_read,
    reader_spent, spent_amount, was_cast_at_all,
};
pub(super) use casts::{
    entry_paid, kicked_cost, names_this_spell, own_cast, reference, spell_mana, spend_only,
    trigger_cast, trigger_reads_cast, was_cast,
};
pub(crate) use history::{
    candidate_damage, named_damage, named_declaration, says_you_attacked, you_attacked,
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
    /// `query` against what `said` compares it with: at least one, unprinted.
    fn asked(query: HistoryQuery, said: &ast::Happened) -> Result<Self, &'static str> {
        let comparison = match said.group_constraints.as_deref() {
            // "Creatures with total power 6 or greater".
            Some([ast::Compared::Total(sum)]) => Some(sum.comparison.as_ref()),
            _ => said.comparison.as_deref(),
        };
        match comparison {
            None => Ok(Self::occurred(query)),
            Some(comparison) => Self::compared(query, comparison).ok_or("comparison"),
        }
    }

    fn at_all(&self) -> bool {
        (self.cmp, &self.value) == (Cmp::AtLeast, &1.into())
    }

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
        let several = matches!(
            self.query.player,
            HistoryPlayer::Opponents | HistoryPlayer::Any
        );
        Self {
            one: several && !self.at_all(),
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

/// CR 603.2, 608.2h: resolve a pronoun where it was printed, before
/// reading the ledger. A filter's candidate already has its own binding.
fn participant(
    said: &ast::Happened,
    resolve: &mut dyn FnMut(&ast::PlayerRef) -> Result<PlayerExpr, Failure>,
) -> Result<Option<HistoryPlayer>, Failure> {
    let who = match said.who.as_deref() {
        Some(ast::HappenedWho::PlayerRef(who)) => who.as_ref(),
        None if said.act == ast::HappenedAct::DealDamage => {
            match happened::other(said, ast::HappenedOtherRole::Recipient) {
                Some(ast::HappenedThing::Player(to)) => to.who.as_ref(),
                _ => return Ok(None),
            }
        }
        _ => return Ok(None),
    };
    if !matches!(
        who,
        ast::PlayerRef::ThatPlayer(_)
            | ast::PlayerRef::They(_)
            | ast::PlayerRef::ThePlayer(_)
            | ast::PlayerRef::TargetPlayer(_)
            | ast::PlayerRef::TargetOpponent(_)
    ) {
        return Ok(None);
    }
    Ok(match resolve(who)? {
        PlayerExpr::Is {
            who: kir::Ref::Target { slot, member },
        } => Some(HistoryPlayer::Target { slot, member }),
        PlayerExpr::Is {
            who: kir::Ref::BoundVar { id },
        } => Some(HistoryPlayer::BoundVar { id }),
        PlayerExpr::Is {
            who: kir::Ref::EventPlayer { role },
        } => Some(HistoryPlayer::EventPlayer { role }),
        _ => None,
    })
}

/// What a clause, a description of a player or a number asks of the committed
/// record, before anything is compared: the query, and whether it is said of
/// some one of its players. `Ok(None)`: it asks about one thing the site names
/// ([`named_declaration`], [`named_damage`], [`was_cast`]).
fn recorded(
    said: &ast::Happened,
    member: Option<HistoryPlayer>,
    reject: &dyn Fn(&str) -> Failure,
) -> Result<Option<(HistoryQuery, bool)>, Failure> {
    use ast::HappenedAct as Act;
    use happened::{described, named, only, player, window};
    let refuse = |why: &str| reject(&happened::refusal(said, why));
    let by = || player(said.who.as_deref(), member).ok_or_else(|| refuse("who"));
    let what = said.what.as_deref();
    let when = || window(said).map_err(refuse);
    let counted = |event| {
        let (player, one) = by()?;
        Ok(Some((HistoryQuery::count(when()?, event, player), one)))
    };
    let once = |event| {
        // Only that it happened this turn is kept.
        if when()? != HistoryWindow::Turn {
            return Err(refuse("window"));
        }
        if !matches!(
            said.comparison.as_deref().map(fixed_comparison),
            None | Some(Some((Cmp::AtLeast, 1)))
        ) {
            return Err(refuse("count"));
        }
        let (player, _) = by()?;
        let query = HistoryQuery::count(HistoryWindow::Turn, event, player);
        Ok(Some((existing(query), false)))
    };
    let reads = |parts: &[&str]| only(said, parts).map_err(refuse);
    match said.act {
        // CR 119.2-4, 120.3: life history measures settled changes, in points.
        Act::GainLife | Act::LoseLife => {
            reads(&["who", "measure", "comparison"])?;
            let (player, one) = by()?;
            let gain = said.act == Act::GainLife;
            Ok(Some((HistoryQuery::life(when()?, player, gain), one)))
        }
        // CR 121.1, 701.7, 701.9, 305.2, 701.22, 701.25: the ledger counts
        // these one by one, and keeps nothing of what they were done to.
        Act::Draw => reads(&["who", "comparison"]).and_then(|()| counted(HistoryEvent::Draw {})),
        Act::PlayLand => {
            reads(&["who", "comparison"]).and_then(|()| counted(HistoryEvent::PlayLand {}))
        }
        Act::Discard | Act::CreateToken => {
            reads(&["who", "what", "comparison"])?;
            let (class, event) = match said.act {
                Act::Discard => (
                    ast::ObjectFilterCls::Card,
                    HistoryEvent::Discard {
                        cycled: false,
                        card: Pred::default(),
                    },
                ),
                _ => (ast::ObjectFilterCls::Token, HistoryEvent::CreateToken {}),
            };
            if !described(what).is_some_and(|what| unqualified(what, class)) {
                return Err(refuse("subject"));
            }
            counted(event)
        }
        Act::Activate => {
            reads(&["who", "what", "comparison"])?;
            if !described(what).is_some_and(activates_from_graveyard) {
                return Err(refuse("subject"));
            }
            counted(HistoryEvent::Activate {
                from: HistoryZone::Graveyard,
            })
        }
        // CR 701.21a, 608.2h: the sacrificed permanent as it last existed.
        Act::Sacrifice => {
            reads(&["who", "what", "comparison"])?;
            let what = described(what).ok_or_else(|| refuse("subject"))?;
            let object = Printed::event().describe(what, Thing::Permanent)?;
            counted(HistoryEvent::Sacrifice { object })
        }
        // CR 122.1, 122.6, 608.2i: any counter on a permanent that matched as
        // it was just after the placement.
        Act::PutCounters => {
            reads(&["who", "other", "counter", "comparison"])?;
            let counter = match said.counter.as_deref() {
                Some(ast::HappenedCounter::Any) => None,
                Some(ast::HappenedCounter::CounterSpec(spec)) => {
                    Some(crate::operands::object_counter_kind(&spec.r#type)?)
                }
                None => return Err(refuse("counter")),
            };
            let holder = happened::other(said, ast::HappenedOtherRole::Holder);
            let holder = match (described(holder), named(holder)) {
                (Some(holder), _) => Printed::event().describe(holder, Thing::Permanent)?,
                (_, Some(it)) if crate::references::names_source(it) => Pred::source(),
                _ => return Err(refuse("holder")),
            };
            once(HistoryEvent::CountersChanged { holder, counter })
        }
        Act::Cast | Act::Warp => {
            if named(what).is_some() {
                return Ok(None);
            }
            casts::cast(said, member).map_err(refuse).map(Some)
        }
        Act::Attack | Act::Block | Act::BecomeBlocked => {
            history::declared(said, member).map_err(refuse)
        }
        Act::DealDamage => history::damage(said, member).map_err(refuse),
        Act::Die | Act::Enter | Act::LeaveBattlefield | Act::LeaveZone | Act::PutIntoZone => {
            if named(what).is_some() {
                return Ok(None);
            }
            moves::moved(said, member, &refuse).map(Some)
        }
        // CR 700.13, 701.22a, 701.25a: one action regardless of how
        // many targets it had or cards it looked at.
        Act::CommitCrime | Act::Scry | Act::Surveil => {
            reads(&["who", "comparison"])?;
            let act = match said.act {
                Act::CommitCrime => kir::EventAct::CommitsCrime,
                Act::Scry => kir::EventAct::Scries,
                _ => kir::EventAct::Surveils,
            };
            counted(HistoryEvent::Acted { act })
        }
        // CR 702.29a: the discard that paid the cycling cost.
        Act::Cycle => {
            reads(&["who", "what", "comparison"])?;
            if what.is_some()
                && !described(what).is_some_and(|f| unqualified(f, ast::ObjectFilterCls::Card))
            {
                return Err(refuse("subject"));
            }
            counted(HistoryEvent::Discard {
                cycled: true,
                card: Pred::default(),
            })
        }
        _ => Err(refuse("unrecorded")),
    }
}

fn existing(query: HistoryQuery) -> HistoryQuery {
    HistoryQuery {
        aggregate: HistoryAggregate::Exists {},
        ..query
    }
}

/// CR 608.2i: a clause that something happened, or how much of it did.
pub(super) fn lower(
    condition: &ast::Condition,
    resolve: &mut dyn FnMut(&ast::PlayerRef) -> Result<PlayerExpr, Failure>,
    reject: &dyn Fn(&str) -> Failure,
) -> Result<Option<Check>, Failure> {
    use ast::Condition as C;
    match condition {
        C::Happened(clause) => said(&clause.of, participant(&clause.of, resolve)?, reject),
        C::Conditions(group) if group.condition == ast::ConditionConditionsCondition::AnyOf => {
            let [C::Happened(a), C::Happened(b)] = group.conditions.as_slice() else {
                return Ok(None);
            };
            Ok(history::either_role(&a.of, &b.of).map(Check::occurred))
        }
        // "No spell was cast" of the same players together.
        C::Not(clause) => {
            let C::Happened(clause) = clause.of.as_ref() else {
                return Ok(None);
            };
            if clause.of.act != ast::HappenedAct::Cast {
                return Ok(None);
            }
            Ok(said(&clause.of, participant(&clause.of, resolve)?, reject)?
                .filter(Check::at_all)
                .map(|check| Check {
                    cmp: Cmp::Exactly,
                    value: 0.into(),
                    ..check
                }))
        }
        _ => Ok(None),
    }
}

fn said(
    said: &ast::Happened,
    member: Option<HistoryPlayer>,
    reject: &dyn Fn(&str) -> Failure,
) -> Result<Option<Check>, Failure> {
    let refuse = |why: &str| reject(&happened::refusal(said, why));
    // "Each opponent lost life" is said of every one of them.
    if happened::together(said) {
        return Err(refuse("who"));
    }
    let Some((query, one)) = recorded(said, member, reject)? else {
        return Ok(None);
    };
    let mut check = Check::asked(query, said).map_err(refuse)?;
    if one {
        check = check.of_one();
    }
    // CR 120.4: any life or damage at all is one event of it.
    if check.at_all()
        && !matches!(check.query.player, HistoryPlayer::Controller)
        && matches!(
            check.query.aggregate,
            HistoryAggregate::Sum {
                field: HistoryField::Amount {}
            }
        )
    {
        check.query = existing(check.query);
    }
    Ok(Some(check))
}

/// CR 608.2h, 102.1: one member's own history, as the condition of a
/// description of players whose member is `player`.
pub(crate) fn of_member(
    said: &ast::Happened,
    player: HistoryPlayer,
    reject: &dyn Fn(&str) -> Failure,
) -> Result<kir::Cond, Failure> {
    let check = member_check(said, player, reject)?;
    Ok(check.query.compare(check.cmp, check.value))
}

/// CR 109.4, 608.2h: what a description of permanents says their current
/// controllers did or were done to: "whose controller was dealt combat damage
/// by ~ this turn".
pub(crate) fn of_controller(
    filter: &ast::PlayerFilter,
    reject: &dyn Fn(&str) -> Failure,
) -> Result<Vec<Atom>, Failure> {
    if crate::operands::player_filter_fields(filter) != ["happened"] {
        return Err(reject("controller_matches"));
    }
    (filter.happened.iter().flatten())
        .map(|said| {
            let check = member_check(said, HistoryPlayer::CandidateController, reject)?;
            Ok(Atom::History {
                query: Box::new(check.query),
                cmp: check.cmp,
                value: check.value,
            })
        })
        .collect()
}

fn member_check(
    said: &ast::Happened,
    player: HistoryPlayer,
    reject: &dyn Fn(&str) -> Failure,
) -> Result<Check, Failure> {
    let refuse = |why: &str| reject(&happened::refusal(said, why));
    let (query, _) = recorded(said, Some(player), reject)?
        .filter(|(query, _)| query.player == player)
        .ok_or_else(|| refuse("member"))?;
    Check::asked(query, said).map_err(refuse)
}

/// CR 608.2i: how many, or how much: the life you gained, the cards you've
/// drawn, the creatures that attacked. Nobody named is everyone together.
pub(crate) fn how_many(
    said: &ast::Happened,
    at: &mut dyn crate::operands::Place,
) -> Result<HistoryQuery, Failure> {
    let reject = |why: &str| crate::operands::operand("amount", why);
    let refuse = |why: &str| reject(&happened::refusal(said, why));
    if said.comparison.is_some() {
        return Err(refuse("comparison"));
    }
    let (query, one) = recorded(
        said,
        participant(said, &mut |who| crate::operands::player(who, at))?,
        &reject,
    )?
    .ok_or_else(|| refuse("subject"))?;
    // "An opponent" is no number until somebody says which.
    if one && query.player != HistoryPlayer::Controller {
        return Err(refuse("who"));
    }
    if query.aggregate == (HistoryAggregate::Exists {}) {
        return Err(refuse("count"));
    }
    Ok(query)
}

fn unqualified(filter: &ast::ObjectFilter, class: ast::ObjectFilterCls) -> bool {
    filter.cls == Some(class) && present_fields(filter) == ["cls"]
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
    }) if matches!(owner.as_ref(), ast::ZoneRefOwner::Any))
}
