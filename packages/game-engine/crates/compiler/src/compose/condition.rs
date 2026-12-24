//! The one lowering of a printed condition into a Kernel IR [`Cond`]
//! (CR 603.4 intervening "if", CR 602.5 activation restrictions, CR 604.1
//! and 611.3a static conditions, CR 614.1d entry replacements; rules of
//! 2026-11-06). The site supplies only who "you" is, how a printed player
//! and a printed counted set bind there, and the code a rejection carries.
//! Each call site admits the result with [`kir::check_cond`] against its
//! own [`kir::CondSite`]. A trigger checks each part as it lowers so a later
//! unread clause can't hide the first one.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
//!
//! - `board`: permanent control, status, object filters, extremum, and amount comparisons.
//! - `players`: player, turn/phase, hand-size, life-total, player-counter, and designation clauses.

mod board;
pub(crate) use board::status_atom;
mod players;

use super::*;
use kir::{Atom, Cmp, Cond};

pub(super) use players::another_opponent;

/// The block's resolution of a printed player path.
pub(crate) type PlayerAt<'a> = dyn Fn(&str) -> Result<Option<PlayerExpr>, Failure> + 'a;

/// A printed object filter's counted set, optionally limited to the
/// permanents a player or domain controls.
pub(crate) type SetAt<'a> =
    dyn Fn(&ast::ObjectFilter, Option<PlayerExpr>) -> Result<kir::SetExpr, Failure> + 'a;

/// CR 109.5, 201.5, 404.2 and 613: trigger and activation conditions count
/// permanents as they are now or cards in the ability controller's graveyard.
/// Their condition checker bounds the predicates the readers can evaluate.
pub(super) fn public_set(
    filter: &ast::ObjectFilter,
    you: &PlayerExpr,
    controller: Option<PlayerExpr>,
    reject: impl Fn() -> Failure,
) -> Result<kir::SetExpr, Failure> {
    // CR 607.2a: the cards exiled with the condition's own source.
    if controller.is_none()
        && let Some(set) = super::linked_exile::counted(filter)?
    {
        return Ok(set);
    }
    let printed = filter;
    let mut filter = printed.clone();
    match filter.zone.take() {
        None => {}
        Some(zone) if is_zone(&zone, ast::Zone::Battlefield, false) => {}
        Some(zone)
            if is_zone(&zone, ast::Zone::Graveyard, true)
                && controller.is_none()
                && filter.cls == Some(ast::ObjectFilterCls::Card) =>
        {
            return Ok(kir::SetExpr::Matching {
                zone: kir::ZoneExpr::Graveyard { of: you.clone() },
                filter: lower_card_filter(&filter)?,
            });
        }
        Some(_) => return Err(reject()),
    }
    if controller.is_some() && filter.control.is_some() {
        return Err(reject());
    }
    let filter = crate::references::copied(printed, filter);
    let mut filter = lower_permanent_filter(&filter, you)?;
    if let Some(player) = controller {
        filter.0.push(Atom::ControlledBy { player });
    }
    Ok(kir::SetExpr::battlefield(filter))
}

/// CR 608.2c, 608.2h: the object a printed mention at a path names, where
/// the site binds one; any other mention rejects.
pub(crate) type ObjectAt<'a> =
    dyn Fn(&str, &ast::ObjectRef, Read) -> Result<kir::Ref, Failure> + 'a;

/// How a condition reads the object it names.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Read {
    Now,
    /// CR 400.7e: "is an instant card" asks the card a permanent became.
    CardNow,
    /// A printed "was": the object as it last existed, wherever it went since.
    Was,
}

impl Read {
    pub(crate) fn of(is: &ast::ConditionIsFilter) -> Self {
        match is.filter.cls {
            _ if is.time.is_some() => Self::Was,
            Some(ast::ObjectFilterCls::Card) => Self::CardNow,
            _ => Self::Now,
        }
    }
}

/// A printed condition only this site reads, tried at every level before the
/// shared forms; `None` when the clause is not one of them.
pub(crate) type LeafAt<'a> = dyn Fn(&str, &ast::Condition) -> Result<Option<Cond>, Failure> + 'a;

/// The timing of the printed condition determines which history it reads.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ReadAt {
    /// Trigger, activation, static and entry conditions share the source
    /// and turn queries. CR 601.2: "if you cast it" names the source's own
    /// cast, admitted by the checker only on the source's own entry.
    Source,
    /// CR 608.2c: a resolving condition reads the block's operands,
    /// life gained this turn, and the supported origin of casts and activations.
    Resolution,
    /// CR 601.2b: a spell's mode count is chosen before its targets or payment.
    SpellAnnouncement,
    /// CR 611.2b: a duration condition reads the live game state.
    Duration,
}

/// Where a printed condition is read.
pub(crate) struct Site<'a> {
    /// CR 109.5: "you".
    pub(crate) you: PlayerExpr,
    /// The block's resolution of each printed player, where the site has one;
    /// a bound player must resolve to the lowered one.
    pub(crate) resolved: Option<&'a PlayerAt<'a>>,
    /// CR 603.2: the event that must supply any accounted event role.
    pub(crate) event_pattern: Option<&'a kir::EventPattern>,
    pub(crate) set: &'a SetAt<'a>,
    /// Any other printed amount the site reads, printed at the given path.
    pub(crate) amount: &'a dyn Fn(&str, &ast::Amount) -> Result<kir::Amount, Failure>,
    /// A rejection naming the unread form.
    pub(crate) reject: &'a dyn Fn(&str) -> Failure,
    /// The objects the site binds to printed mentions.
    pub(crate) object: Option<&'a ObjectAt<'a>>,
    pub(crate) at: ReadAt,
    pub(crate) leaf: Option<&'a LeafAt<'a>>,
    /// The ability's bound-variable ids.
    pub(crate) vars: &'a VarIds,
}

/// Lower `clause`, printed at `path`. Every field of each form is read; any
/// other form rejects through the site.
pub(crate) fn lower(site: &Site<'_>, path: &str, clause: &ast::Condition) -> Result<Cond, Failure> {
    lower_part(site, path, clause, None)
}

pub(super) fn lower_checked(
    site: &Site<'_>,
    path: &str,
    clause: &ast::Condition,
    checker: kir::CondSite<'_>,
) -> Result<Cond, Failure> {
    lower_part(site, path, clause, Some((checker, false)))
}

fn lower_part(
    site: &Site<'_>,
    path: &str,
    clause: &ast::Condition,
    audit: Option<(kir::CondSite<'_>, bool)>,
) -> Result<Cond, Failure> {
    let cond = lower_clause(site, path, clause, audit)?;
    if let Some((checker, negated)) = audit {
        let checked = if negated {
            kir::check_cond(checker, &not(cond.clone()))
        } else {
            kir::check_cond(checker, &cond)
        };
        checked.map_err(|error| (site.reject)(&format!("{}:{error}", variant(clause))))?;
    }
    Ok(cond)
}

fn lower_history(
    site: &Site<'_>,
    path: &str,
    clause: &ast::Condition,
) -> Result<Option<Cond>, Failure> {
    use ast::Condition as C;
    let history = match site.at {
        ReadAt::Source | ReadAt::SpellAnnouncement => turn_facts::lower(clause, site.reject)?,
        ReadAt::Resolution => turn_facts::resolving(clause, || {
            site.resolved
                .map(|resolved| resolved(&format!("{path}/who")))
                .transpose()?
                .flatten()
                .map(|player| player.is_you())
                .ok_or_else(|| unsupported("compose.control", "unbound_player"))
        })?,
        ReadAt::Duration => None,
    };
    let Some(turn_facts::Check { query, cmp, value }) = history else {
        return Ok(None);
    };
    if site.at == ReadAt::Source
        && let Some(resolved) = site.resolved
    {
        let reading = match clause {
            C::Attacked(_) | C::CastCount(_) => Some(("who", true)),
            C::LifeChange(_) | C::PlayerActionHistory(_) => {
                Some(("who", query.player == kir::HistoryPlayer::Controller))
            }
            C::ZoneChangeHistory(move_) if move_.controller_at_move.is_some() => Some((
                "controllerAtMove",
                query.player == kir::HistoryPlayer::Controller,
            )),
            _ => None,
        };
        if let Some((field, controller)) = reading {
            // The account binds "you". An existential names a domain
            // of recorded actors, with no scalar player to bind.
            let expected = controller.then(|| site.you.clone());
            require(
                site,
                resolved(&format!("{path}/{field}"))? == expected,
                field,
            )?;
        }
    }
    Ok(Some(query.compare(cmp, value)))
}

fn conditions_group(
    site: &Site<'_>,
    path: &str,
    group: &ast::ConditionConditions,
    audit: Option<(kir::CondSite<'_>, bool)>,
) -> Result<Cond, Failure> {
    use ast::Condition as C;
    let ast::ConditionConditions {
        condition: kind,
        conditions: parts,
    } = group;
    require(site, !parts.is_empty(), "conditions")?;
    let any = *kind == ast::ConditionConditionsCondition::AnyOf;
    // CR 506.4: "if this creature is attacking or blocking" is one
    // fact of the source.
    if any
        && parts.len() >= 2
        && let Some(statuses) = parts
            .iter()
            .map(|part| match part {
                C::Status(status) => board::source_status(status),
                _ => None,
            })
            .collect::<Option<Vec<_>>>()
    {
        return Ok(source(kir::Pred(vec![Atom::AnyOf {
            alternatives: statuses
                .into_iter()
                .map(|atom| kir::Pred(vec![atom]))
                .collect(),
        }])));
    }
    let conditions = parts
        .iter()
        .enumerate()
        .map(|(i, part)| {
            lower_part(
                site,
                &format!("{path}/conditions/{i}"),
                part,
                audit.map(|(checker, negated)| (checker, negated || any)),
            )
            .map(|cond| if any { not(cond) } else { cond })
        })
        .collect::<Result<Vec<_>, _>>()?;
    // "A or B": at least one holds.
    let all = Cond::All { conditions };
    Ok(if any { not(all) } else { all })
}

/// CR 400.7: "if this land entered this turn", the source itself.
fn source_entered_this_turn(
    site: &Site<'_>,
    history: &ast::ConditionZoneChangeHistory,
) -> Result<Cond, Failure> {
    let reject = |what: &str| (site.reject)(what);
    let ast::ConditionZoneChangeHistory {
        event: ast::PlayerFilterZoneChangeHistoryEvent::Enters,
        subject,
        from: None,
        to: Some(to),
        controller_at_move: None,
        during: ast::PlayerFilterZoneChangeHistoryDuring::ThisTurn,
    } = history
    else {
        return Err(reject("zone_change_history"));
    };
    let ast::PlayerFilterZoneChangeHistorySubject::Object(subject) = subject.as_ref() else {
        return Err(reject("zone_change_history"));
    };
    let ast::PlayerFilterZoneChangeHistorySubjectObject { what } = subject.as_ref();
    require(
        site,
        crate::references::names_source(what) && is_zone(to, ast::Zone::Battlefield, false),
        "zone_change_history",
    )?;
    Ok(Cond::Measured {
        measure: kir::Measure::SourceEnteredThisTurn {},
        cmp: Cmp::AtLeast,
        value: 1.into(),
    })
}

fn lower_clause(
    site: &Site<'_>,
    path: &str,
    clause: &ast::Condition,
    audit: Option<(kir::CondSite<'_>, bool)>,
) -> Result<Cond, Failure> {
    use ast::Condition as C;
    let reject = |what: &str| (site.reject)(what);
    if let Some(leaf) = site.leaf
        && let Some(cond) = leaf(path, clause)?
    {
        return Ok(cond);
    }
    if let Some(cond) = lower_history(site, path, clause)? {
        return Ok(cond);
    }
    Ok(match clause {
        // CR 508.5, 603.4: compare the individual attack's defender at
        // both checks of the intervening condition.
        C::IsDefendingPlayer(test)
            if site.event_pattern.is_some() && matches!(*test.who, ast::PlayerRef::You(_)) =>
        {
            Cond::Among {
                player: PlayerExpr::event(kir::EventPlayerRole::DefendingPlayer),
                players: players::player(site, &format!("{path}/who"), &test.who)?,
            }
        }
        // CR 505.1: whose turn it is.
        C::YourTurn(_) => Cond::Among {
            player: PlayerExpr::active(),
            players: site.you.clone(),
        },
        C::NotYourTurn(_) => not(Cond::Among {
            player: PlayerExpr::active(),
            players: site.you.clone(),
        }),
        C::TurnOf(turn) => Cond::Among {
            player: PlayerExpr::active(),
            players: players::turn_player(site, &format!("{path}/who"), &turn.who)?,
        },
        C::DayNight(now) => Cond::DayNight {
            is: match now.state {
                ast::ConditionDayNightState::Day => kir::DayNight::Day,
                ast::ConditionDayNightState::Night => kir::DayNight::Night,
                ast::ConditionDayNightState::Neither => return Err(reject("day_night")),
            },
        },
        C::CurrentPhase(now) => players::current_phase(site, path, now)?,
        C::Not(negated) => not(lower_part(
            site,
            &format!("{path}/of"),
            &negated.of,
            audit.map(|(checker, _)| (checker, true)),
        )?),
        C::Conditions(group) => conditions_group(site, path, group, audit)?,
        // CR 601.2: "if you cast it", this permanent's own committed cast.
        C::WasCast(cast) => match cast.as_ref() {
            ast::ConditionWasCast {
                what,
                by: Some(by),
                from: None,
                not_from: None,
                when: None,
            } if site.at == ReadAt::Source
                && matches!(**what, ast::ObjectRef::It(_))
                && matches!(**by, ast::PlayerRef::You(_)) =>
            {
                kir::HistoryQuery::own_cast().compare(Cmp::AtLeast, 1.into())
            }
            _ => return Err(reject("was_cast")),
        },
        C::Control(control) => {
            let ast::ConditionControl {
                who,
                what,
                time: None,
                as_of: None,
            } = control.as_ref()
            else {
                return Err(reject("control"));
            };
            board::control_one(site, path, who, what)?
        }
        C::ControlCount(count) => {
            let ast::ConditionControlCount {
                who,
                of,
                comparison,
            } = count.as_ref();
            board::control_count(site, path, who, of, comparison)?
        }
        // CR 102.3: the number of opponents.
        C::OpponentCount(count) => {
            require(site, matches!(*count.who, ast::PlayerRef::You(_)), "player")?;
            let (cmp, n) = compared(site, &count.comparison)?;
            fixed_compare(
                kir::Amount::CountPlayers {
                    players: PlayerExpr::opponents_of(site.you.clone()),
                },
                cmp,
                n,
            )
        }
        C::Compare(compare) => board::compare(site, path, compare)?,
        // CR 400.1: the cards in a zone or the permanents matching a filter.
        C::Count(count) => {
            let ast::ConditionCount { of, comparison } = count.as_ref();
            let (cmp, n) = compared(site, comparison)?;
            fixed_compare(
                kir::Amount::Count {
                    set: (site.set)(of, None)?,
                },
                cmp,
                n,
            )
        }
        C::CardsInHand(hand) => players::cards_in_hand(site, path, hand)?,
        // CR 508.6, 603.4: the creatures of the triggering declaration.
        C::DeclaredAttackers(test) => {
            let ast::ConditionDeclaredAttackers {
                read,
                defenders,
                comparison,
            } = test.as_ref();
            let (cmp, n) = compared(site, comparison)?;
            Cond::DeclaredAttackers {
                defender: crate::operands::attacked_player(defenders, &site.you)?,
                read: match read {
                    ast::ConditionDeclaredAttackersRead::Declared => kir::AttackRead::Declared,
                    ast::ConditionDeclaredAttackersRead::Current => kir::AttackRead::Current,
                },
                cmp,
                count: n.to_u32().ok_or_else(|| reject("comparison-bound"))?,
            }
        }
        C::LifeTotal(life) => players::life_total(site, path, life)?,
        C::PlayerCounters(counters) => players::player_counters(site, path, counters)?,
        C::ZoneChangeHistory(history) => source_entered_this_turn(site, history)?,
        C::ControlsSubset(subset) => board::controls_subset(site, path, subset)?,
        C::RingTempted(t) if matches!(t.who.as_ref(), ast::PlayerRef::You(_)) => {
            let (cmp, value) = compared(site, &t.comparison)?;
            kir::HistoryQuery::temptations().compare(cmp, value)
        }
        C::RingBearerChoice(c) if matches!(c.who.as_ref(), ast::PlayerRef::You(_)) => {
            // CR 701.54a: the creature chosen as Ring-bearer, as chosen.
            Cond::Satisfies {
                object: Ref::EventObject {
                    role: kir::EventObjectRole::Chosen,
                },
                filter: crate::operands::lower_static_filter(&c.chosen)?,
            }
        }
        C::IsFilter(is) => board::is_filter(site, path, is)?,
        C::StrictAttributeExtremum(strict)
            if site.at == ReadAt::Resolution
                && let Some(object) = site.object =>
        {
            board::strict_extremum(
                site,
                object(&format!("{path}/what"), &strict.what, Read::Now)?,
                strict,
            )?
        }
        C::Designation(held) => players::designation(site, path, held)?,
        C::Status(status) => board::status_clause(site, path, status)?,
        other => return Err(reject(&variant(other))),
    })
}

/// A whole zone, the controller's own when `yours`.
pub(crate) fn is_zone(zone: &ast::ZoneRef, expected: ast::Zone, yours: bool) -> bool {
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
            Some(ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner::PlayerRef(who)) => {
                yours && matches!(who.as_ref(), ast::PlayerRef::You(_))
            }
            Some(_) => false,
        }
}

fn source(filter: kir::Pred) -> Cond {
    Cond::Satisfies {
        object: kir::Ref::Source,
        filter,
    }
}

fn not(condition: Cond) -> Cond {
    Cond::Not {
        condition: Box::new(condition),
    }
}

fn fixed_compare(left: kir::Amount, cmp: Cmp, n: Quantity) -> Cond {
    Cond::Compare {
        left,
        cmp,
        right: kir::Amount::fixed(n),
    }
}

/// A fixed non-negative amount.
fn fixed(amount: &ast::Amount) -> Option<i64> {
    match amount {
        ast::Amount::Fixed(fixed) => Some(fixed.value).filter(|n| *n >= 0),
        _ => None,
    }
}

/// A comparison against a fixed non-negative amount, as an integer bound.
fn compared(site: &Site<'_>, comparison: &ast::Comparison) -> Result<(Cmp, Quantity), Failure> {
    let ast::Comparison { op, value } = comparison;
    bound(site, *op, fixed(value))
}

fn bound(
    site: &Site<'_>,
    op: ast::ComparisonOp,
    n: Option<i64>,
) -> Result<(Cmp, Quantity), Failure> {
    use ast::ComparisonOp::*;
    let n = n.ok_or_else(|| (site.reject)("comparison"))?;
    let (cmp, n) = match op {
        Ge => (Cmp::AtLeast, Some(n)),
        Gt => (Cmp::AtLeast, n.checked_add(1)),
        Le => (Cmp::AtMost, Some(n)),
        Lt => (Cmp::AtMost, n.checked_sub(1).filter(|n| *n >= 0)),
        Eq => (Cmp::Exactly, Some(n)),
    };
    Ok((
        cmp,
        n.ok_or_else(|| (site.reject)("comparison-bound"))?.into(),
    ))
}

fn require(site: &Site<'_>, ok: bool, what: &str) -> Result<(), Failure> {
    ok.then_some(()).ok_or_else(|| (site.reject)(what))
}

/// CR 603.2, 700.7: the event role an unscoped event-object account row of
/// `what` names, if any.
pub(super) fn event_role(what: &ast::ObjectRef) -> Option<kir::EventObjectRole> {
    use crate::resolution::{RefEntry, ResolvedRef, object_role};
    let crate::references::Resolved {
        entry: RefEntry::Ref(entry),
    } = crate::references::object(what)?
    else {
        return None;
    };
    if entry.scope.is_none()
        && let ResolvedRef::EventObject(event) = *entry.r#ref
    {
        return object_role(&event.role);
    }
    None
}

/// CR 113.7a, 603.4, 608.2c: whether `what` names the triggered ability's
/// own source: a row [`crate::references::names_source`] accepts, or "it"
/// naming an event role that `roles` proves is the source in every
/// alternative ([`crate::operands::EventRoles::source_object`]). The one
/// referent proof of the trigger and resolution sites' source reads; each
/// site keeps its own zone and tense rules.
pub(super) fn names_own_source(what: &ast::ObjectRef, roles: crate::operands::EventRoles) -> bool {
    crate::references::names_source(what)
        || (matches!(what, ast::ObjectRef::It(_))
            && event_role(what).is_some_and(|role| roles.source_object(role)))
}

/// CR 122.1: the one counter constraint of a standalone counter comparison
/// ("if it has N or more [kind] counters on it"), when `is` prints nothing
/// else in its filter.
pub(crate) fn counter_comparison(
    is: &ast::ConditionIsFilter,
) -> Option<&ast::ObjectFilterCounterConstraintsItem> {
    match is.filter.counter_constraints.as_deref() {
        Some([constraint])
            if crate::operands::present_fields(&is.filter) == ["counter_constraints"] =>
        {
            Some(constraint)
        }
        _ => None,
    }
}

/// CR 400.7d, 601.2a: "you cast it from your hand" on this entrant.
pub(crate) fn own_hand_cast(cast: &ast::ConditionWasCast) -> bool {
    matches!(cast.what.as_ref(), ast::ObjectRef::It(_))
        && matches!(cast.by.as_deref(), Some(ast::PlayerRef::You(_)))
        && cast
            .from
            .as_deref()
            .is_some_and(|zone| is_zone(zone, ast::Zone::Hand, true))
        && cast.not_from.is_none()
        && cast.when.is_none()
}
