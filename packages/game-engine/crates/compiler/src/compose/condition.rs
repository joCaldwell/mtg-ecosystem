//! The one lowering of a printed condition into a Kernel IR [`Cond`]
//! (CR 603.4 intervening "if", CR 602.5 activation restrictions, CR 604.1
//! and 611.3a static conditions, CR 614.1d entry replacements; rules of
//! 2026-11-06). The site supplies only who "you" is, how a printed player
//! and a printed counted set bind there, and the code a rejection carries.
//! What the site can answer is the contracts' to say ([`kir::Asker`]).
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
pub(crate) use players::{of_choice, who};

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
    let zone =
        crate::operands::counted_zone(filter.zone.take().as_deref(), you, controller.clone())?;
    if zone != kir::ZoneExpr::Battlefield {
        if zone.hidden() && present_fields(&filter) != ["cls"] {
            return Err(reject());
        }
        return Ok(kir::SetExpr::Matching {
            zone,
            filter: lower_card_filter(&filter)?,
        });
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
    pub(crate) fn at(previous: bool) -> Self {
        if previous { Self::Was } else { Self::Now }
    }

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

/// A printed number, at a path, that only this site reads its own way.
pub(crate) type AmountAt<'a> =
    dyn Fn(&str, &ast::Amount) -> Result<Option<kir::Amount>, Failure> + 'a;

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
    /// A number the site has, or reads its own way, printed at the path.
    pub(crate) amount: Option<&'a AmountAt<'a>>,
    /// A rejection naming the unread form.
    pub(crate) reject: &'a dyn Fn(&str) -> Failure,
    /// The objects the site binds to printed mentions.
    pub(crate) object: Option<&'a ObjectAt<'a>>,
    /// Who asks, where the lowered condition is checked at once: another
    /// condition is checked with the rule that holds it.
    pub(crate) asker: Option<kir::Asker<'a>>,
    pub(crate) leaf: Option<&'a LeafAt<'a>>,
    /// The ability's bound-variable ids.
    pub(crate) vars: &'a VarIds<'a>,
    /// CR 508.5: "defending player", in a rule read for each of them.
    pub(crate) defending: Option<PlayerExpr>,
}

/// Lower `clause`, printed at `path`. Every field of each form is read; any
/// other form rejects through the site.
pub(crate) fn lower(site: &Site<'_>, path: &str, clause: &ast::Condition) -> Result<Cond, Failure> {
    let cond = lower_part(site, path, clause)?;
    if let Some(asker) = &site.asker {
        (asker.check(&cond))
            .map_err(|error| (site.reject)(&format!("{}:{error}", variant(clause))))?;
    }
    Ok(cond)
}

/// CR 608.2i: a printed look back at what happened, as a query over the
/// committed record.
fn lower_history(
    site: &Site<'_>,
    path: &str,
    clause: &ast::Condition,
) -> Result<Option<Cond>, Failure> {
    use ast::Condition as C;
    let Some(turn_facts::Check {
        mut query,
        cmp,
        value,
        one,
    }) = turn_facts::lower(clause, site.reject)?
    else {
        return Ok(None);
    };
    // CR 102.2-102.3, 800.4i: what one player did, not all of them together.
    if one {
        let players = match query.player {
            kir::HistoryPlayer::Opponents => PlayerExpr::opponents_of(site.you.clone()),
            kir::HistoryPlayer::Any => PlayerExpr::EachPlayer,
            _ => return Err((site.reject)("history_player")),
        };
        let member = site.vars.bind();
        query.player = kir::HistoryPlayer::BoundVar { id: member.id() };
        let held = query.compare(cmp, value);
        return Ok(Some(Cond::some_player(member.id(), players, held)));
    }
    // The account binds "you". An existential names a domain of recorded
    // actors, with no scalar player to bind.
    if query.player == kir::HistoryPlayer::Controller
        && let Some(resolved) = site.resolved
        && let Some(field) = match clause {
            C::Attacked(_) | C::CastCount(_) | C::LifeChange(_) | C::PlayerActionHistory(_) => {
                Some("who")
            }
            C::ZoneChangeHistory(moved) if moved.controller_at_move.is_some() => {
                Some("controllerAtMove")
            }
            _ => None,
        }
    {
        let you = resolved(&format!("{path}/{field}"))? == Some(site.you.clone());
        require(site, you, field)?;
    }
    Ok(Some(query.compare(cmp, value)))
}

fn conditions_group(
    site: &Site<'_>,
    path: &str,
    group: &ast::ConditionConditions,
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
            lower_part(site, &format!("{path}/conditions/{i}"), part)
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
    Ok(Cond::source_entered())
}

fn lower_part(site: &Site<'_>, path: &str, clause: &ast::Condition) -> Result<Cond, Failure> {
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
            players: players::player(site, &format!("{path}/who"), &turn.who)?,
        },
        C::DayNight(now) => Cond::DayNight {
            is: match now.state {
                ast::ConditionDayNightState::Day => kir::DayNight::Day,
                ast::ConditionDayNightState::Night => kir::DayNight::Night,
                ast::ConditionDayNightState::Neither => return Err(reject("day_night")),
            },
        },
        C::CurrentPhase(now) => players::current_phase(site, path, now)?,
        C::Not(negated) => not(lower_part(site, &format!("{path}/of"), &negated.of)?),
        C::Conditions(group) => conditions_group(site, path, group)?,
        // CR 601.2: "if you cast it", of the source or the thing that
        // entered.
        C::WasCast(cast) => {
            let of = match board::named(site, &format!("{path}/what"), &cast.what, Read::Now)? {
                Ref::Source => Some(None),
                entered @ Ref::EventObject {
                    role: kir::EventObjectRole::Entered,
                } => Some(Some(entered)),
                _ => None,
            };
            of.and_then(|of| super::turn_facts::was_cast(cast, of))
                .ok_or_else(|| reject("was_cast"))?
        }
        C::Control(control) => {
            let ast::ConditionControl {
                who,
                what,
                time,
                as_of: None,
            } = control.as_ref()
            else {
                return Err(reject("control"));
            };
            board::control_one(site, path, who, what, Read::at(time.is_some()))?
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
        // CR 608.2: "if this is the second time this ability has resolved".
        C::AbilityResolutionOrdinal(time) => {
            let [nth] = time.ordinals.as_slice() else {
                return Err(reject("ability_resolution_ordinal"));
            };
            let made = kir::UseMade::Resolved;
            fixed_compare(
                kir::Amount::AbilityUses { made },
                Cmp::Exactly,
                (*nth).into(),
            )
        }
        C::AbilityActivationCount(times) => {
            let (cmp, n) = compared(site, &times.comparison)?;
            let made = kir::UseMade::Activated;
            fixed_compare(kir::Amount::AbilityUses { made }, cmp, n)
        }
        // CR 700.8c: one of each of the four types.
        C::FullParty(party) => fixed_compare(
            kir::Amount::Party {
                player: players::player(site, &format!("{path}/who"), &party.who)?,
            },
            Cmp::AtLeast,
            4.into(),
        ),
        C::MostCommonColor(most) => board::most_common_color(site, most)?,
        C::Compare(compare) => board::compare(site, path, compare)?,
        // CR 400.1: the cards in a zone or the permanents matching a filter.
        C::Count(count) => {
            let ast::ConditionCount { of, comparison } = count.as_ref();
            let (cmp, n) = compared(site, comparison)?;
            let count = |of_player: Option<PlayerExpr>| -> Result<Cond, Failure> {
                let set = (site.set)(of, of_player)?;
                Ok(fixed_compare(kir::Amount::Count { set }, cmp, n.clone()))
            };
            // CR 102.2-102.3: "an opponent has N or more cards in their
            // graveyard" is said of one of them.
            match zone_owner(of) {
                Some(owner @ (ast::PlayerRef::AnOpponent(_) | ast::PlayerRef::APlayer(_))) => {
                    let owner = players::one_of(site, path, owner)?;
                    players::those(site, owner, &|player| count(Some(player)))?
                }
                _ => count(None)?,
            }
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
        C::PlayerComparison(test) => players::comparison(site, path, test)?,
        C::LifeTotal(life) => players::life_total(site, path, life)?,
        C::PlayerCounters(counters) => players::player_counters(site, path, counters)?,
        C::ChoseOption(chosen) => players::chose_option(site, path, chosen)?,
        C::ZoneChangeHistory(history) => source_entered_this_turn(site, history)?,
        // CR 508.1a, 608.2i: what one thing attacked or blocked.
        C::CombatActionHistory(clause) => {
            let said =
                super::object_declared(clause).ok_or_else(|| reject("combat_action_history"))?;
            // What it did is the same of the thing there and of the one that left.
            let at = format!("{path}/what");
            let object = board::named(site, &at, &clause.what, Read::Now)
                .or_else(|_| board::named(site, &at, &clause.what, Read::Was))?;
            Cond::Satisfies {
                object,
                filter: kir::Pred(vec![said]),
            }
        }
        // CR 500.7, 508.1b: "if that player attacked you during their last turn".
        C::AttackedPlayer(attack) => {
            let ast::ConditionAttackedPlayer {
                who,
                defending,
                during: ast::LitOwnLastTurn::OwnLastTurn,
            } = attack.as_ref();
            require(
                site,
                matches!(**defending, ast::PlayerRef::You(_)),
                "attacked_player",
            )?;
            let attacked = |player| {
                kir::HistoryQuery {
                    aggregate: kir::HistoryAggregate::Exists {},
                    ..kir::HistoryQuery::count(
                        kir::HistoryWindow::OwnLastTurn,
                        kir::HistoryEvent::CombatDeclaration {
                            role: kir::HistoryCombatRole::Attacker,
                            participant: kir::Pred::default(),
                            defender: Some(kir::HistoryPlayer::Controller),
                            counterpart: None,
                            candidate: false,
                        },
                        player,
                    )
                }
                .compare(Cmp::AtLeast, 1.into())
            };
            // CR 800.4i: "a player" may have left since.
            if matches!(**who, ast::PlayerRef::APlayer(_)) {
                return Ok(attacked(kir::HistoryPlayer::Any));
            }
            let who = players::player(site, &format!("{path}/who"), who)?;
            let var = site.vars.bind().id();
            Cond::some_player(var, who, attacked(kir::HistoryPlayer::BoundVar { id: var }))
        }
        // CR 120.3, 608.2i: what one thing dealt or was dealt.
        C::DamageHistory(damage) => {
            let (at, what, said) =
                super::object_damage(damage).ok_or_else(|| reject("damage_history"))?;
            Cond::Satisfies {
                object: board::named(site, &format!("{path}/{at}"), what, Read::Was)?,
                filter: kir::Pred(vec![said]),
            }
        }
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
        C::CharacteristicRelation(shares) => board::characteristic_relation(site, path, shares)?,
        C::StrictAttributeExtremum(strict) if let Some(object) = site.object => {
            board::strict_extremum(
                site,
                object(&format!("{path}/what"), &strict.what, Read::Now)?,
                strict,
            )?
        }
        C::Designation(held) => players::designation(site, path, held)?,
        C::Status(status) => board::status_clause(site, path, status)?,
        C::HasKeyword(has) => {
            let keyword = crate::operands::held_keyword(&has.keyword)
                .ok_or_else(|| reject(&format!("has_keyword:{}", has.keyword)))?;
            let is = kir::Pred(vec![Atom::Keyword { keyword }]);
            board::about(site, path, &has.what, Read::Now, is)?
        }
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

/// The player whose zone `filter` counts in.
fn zone_owner(filter: &ast::ObjectFilter) -> Option<&ast::PlayerRef> {
    use ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner as Owner;
    match filter.zone.as_deref()?.owner.as_deref()? {
        Owner::PlayerRef(who) => Some(who),
        _ => None,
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

/// CR 107.1: two whole numbers compared; "more than N" is "at least N + 1".
fn compare_amounts(left: kir::Amount, op: ast::ComparisonOp, right: kir::Amount) -> Cond {
    use ast::ComparisonOp::{Eq, Ge, Gt, Le, Lt};
    let after = |amount: kir::Amount| match amount.as_fixed() {
        Some(n) => {
            let mut n = n.clone();
            n.add(&1.into());
            kir::Amount::fixed(n)
        }
        None => kir::Amount::Sum {
            terms: vec![amount, kir::Amount::fixed(1)],
        },
    };
    let (left, cmp, right) = match op {
        Ge => (left, Cmp::AtLeast, right),
        Gt => (left, Cmp::AtLeast, after(right)),
        Le => (left, Cmp::AtMost, right),
        Lt => (after(left), Cmp::AtMost, right),
        Eq => (left, Cmp::Exactly, right),
    };
    Cond::Compare { left, cmp, right }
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
