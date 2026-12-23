//! The one lowering of a printed condition into a Kernel IR [`Cond`]
//! (CR 603.4 intervening "if", CR 602.5 activation restrictions, CR 604.1
//! and 611.3a static conditions, CR 614.1d entry replacements; rules of
//! 2026-11-06). The site supplies only who "you" is, how a printed player
//! and a printed counted set bind there, and the code a rejection carries.
//! Each call site admits the result with [`kir::check_cond`] against its
//! own [`kir::CondSite`]. A trigger checks each part as it lowers so a later
//! unread clause can't hide the first one.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use kir::{Atom, Cmp, Cond};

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
    if let Some(turn_facts::Check { query, cmp, value }) = history {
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
        return Ok(query.compare(cmp, value));
    }
    Ok(match clause {
        // CR 508.5, 603.4: compare the individual attack's defender at
        // both checks of the intervening condition.
        C::IsDefendingPlayer(test)
            if site.event_pattern.is_some() && matches!(*test.who, ast::PlayerRef::You(_)) =>
        {
            Cond::Among {
                player: PlayerExpr::event(kir::EventPlayerRole::DefendingPlayer),
                players: player(site, &format!("{path}/who"), &test.who)?,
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
            players: turn_player(site, &format!("{path}/who"), &turn.who)?,
        },
        C::DayNight(now) => Cond::DayNight {
            is: match now.state {
                ast::ConditionDayNightState::Day => kir::DayNight::Day,
                ast::ConditionDayNightState::Night => kir::DayNight::Night,
                ast::ConditionDayNightState::Neither => return Err(reject("day_night")),
            },
        },
        // CR 500.8, 505.1, 603.4: "if it's [your / the first] combat phase
        // [of the turn]".
        C::CurrentPhase(now) => {
            let ast::ConditionCurrentPhase {
                phase,
                whose,
                ordinal,
            } = now.as_ref();
            let ordinal = ordinal
                .map(|n| u32::try_from(n).ok().and_then(std::num::NonZeroU32::new))
                .map(|n| n.ok_or_else(|| reject("current_phase:ordinal")))
                .transpose()?;
            let phase = Cond::CurrentPhase {
                phase: crate::operands::phase_kind(*phase),
                ordinal,
            };
            match whose {
                None => phase,
                Some(who) => Cond::All {
                    conditions: vec![
                        phase,
                        Cond::Among {
                            player: PlayerExpr::active(),
                            players: turn_player(site, &format!("{path}/whose"), who)?,
                        },
                    ],
                },
            }
        }
        C::Not(negated) => not(lower_part(
            site,
            &format!("{path}/of"),
            &negated.of,
            audit.map(|(checker, _)| (checker, true)),
        )?),
        C::Conditions(group) => {
            let ast::ConditionConditions {
                condition: kind,
                conditions: parts,
            } = group.as_ref();
            require(site, !parts.is_empty(), "conditions")?;
            let any = *kind == ast::ConditionConditionsCondition::AnyOf;
            // CR 506.4: "if this creature is attacking or blocking" is one
            // fact of the source.
            if any
                && parts.len() >= 2
                && let Some(statuses) = parts
                    .iter()
                    .map(|part| match part {
                        C::Status(status) => source_status(status),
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
            if any { not(all) } else { all }
        }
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
            control_one(site, path, who, what)?
        }
        C::ControlCount(count) => {
            let ast::ConditionControlCount {
                who,
                of,
                comparison,
            } = count.as_ref();
            control_count(site, path, who, of, comparison)?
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
        C::Compare(compare) => {
            let ast::ConditionCompare { value, comparison } = compare.as_ref();
            let (cmp, n) = compared(site, comparison)?;
            match value.as_ref() {
                // CR 208.1, 107.4: "if this creature's power is N or greater".
                ast::Amount::Attribute(attribute) => {
                    let ast::AmountAttribute { of, attribute } = attribute.as_ref();
                    let value = kir::Amount::fixed(n);
                    // CR 608.2h: a mentioned object's power or toughness,
                    // read through the object the resolution binds.
                    if !crate::references::names_source(of)
                        && site.at == ReadAt::Resolution
                        && let Some(object) = site.object
                    {
                        return Ok(Cond::Satisfies {
                            object: object(&format!("{path}/value/of"), of, Read::Now)?,
                            filter: kir::Pred(vec![match attribute {
                                ast::PropertyConstraintProperty::Power => {
                                    Atom::Power { cmp, value }
                                }
                                ast::PropertyConstraintProperty::Toughness => {
                                    Atom::Toughness { cmp, value }
                                }
                                _ => return Err(reject("attribute")),
                            }]),
                        });
                    }
                    require(site, crate::references::names_source(of), "attribute")?;
                    source(kir::Pred(vec![match attribute {
                        ast::PropertyConstraintProperty::Power => Atom::Power { cmp, value },
                        ast::PropertyConstraintProperty::Toughness => {
                            Atom::Toughness { cmp, value }
                        }
                        _ => return Err(reject("attribute")),
                    }]))
                }
                value => fixed_compare(amount(site, &format!("{path}/value"), value)?, cmp, n),
            }
        }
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
        // CR 402.3: a player's hand size is public.
        C::CardsInHand(hand) => {
            let ast::ConditionCardsInHand { who, comparison } = hand.as_ref();
            let hand_size = |of| kir::Amount::Count {
                set: kir::SetExpr::Matching {
                    zone: kir::ZoneExpr::Hand { of },
                    filter: kir::Pred::default(),
                },
            };
            if let ast::Amount::Count(count) = comparison.value.as_ref() {
                let of = &count.of;
                require(
                    site,
                    site.at == ReadAt::Resolution
                        && present_fields(of) == ["cls", "zone"]
                        && of.cls == Some(ast::ObjectFilterCls::Card)
                        && of
                            .zone
                            .as_deref()
                            .is_some_and(|z| is_zone(z, ast::Zone::Hand, true)),
                    "comparison",
                )?;
                return measured(site, path, who, comparison.op, |player| {
                    Ok(hand_size(player))
                });
            }
            let (cmp, n) = compared(site, comparison)?;
            fixed_compare(
                hand_size(player(site, &format!("{path}/who"), who)?),
                cmp,
                n,
            )
        }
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
        // CR 119.1, 603.4: "if that opponent has more life than another of
        // your opponents": some opponent has less. That player, who never
        // has less life than themself, needs no exclusion.
        C::LifeTotal(life)
            if site.at == ReadAt::Source
                && let ast::Amount::LifeTotal(total) = life.comparison.value.as_ref()
                && let Some(than) = another_opponent(&total.of) =>
        {
            let ast::ConditionLifeTotal { who, comparison } = life.as_ref();
            let subject = event_participant(site, who)?;
            require(
                site,
                comparison.op == ast::ComparisonOp::Gt && event_participant(site, than)? == subject,
                "comparison",
            )?;
            let member = site.vars.bind();
            Cond::AnyPlayer {
                var: member.id(),
                players: PlayerExpr::opponents_of(site.you.clone()),
                condition: Box::new(not(Cond::Compare {
                    left: kir::Amount::LifeOf {
                        player: PlayerExpr::Is {
                            who: kir::Ref::BoundVar { id: member.id() },
                        },
                    },
                    cmp: Cmp::AtLeast,
                    right: kir::Amount::LifeOf { player: subject },
                })),
            }
        }
        // CR 119.1, 603.4: "if [no] opponent has more life than that player":
        // some opponent of yours has more than the event's player.
        C::LifeTotal(life)
            if site.at == ReadAt::Source
                && matches!(*life.who, ast::PlayerRef::AnOpponent(_))
                && let ast::Amount::LifeTotal(total) = life.comparison.value.as_ref()
                && matches!(*total.of, ast::PlayerRef::ThatPlayer(_)) =>
        {
            require(
                site,
                life.comparison.op == ast::ComparisonOp::Gt,
                "comparison",
            )?;
            let than = event_participant(site, &total.of)?;
            let member = site.vars.bind();
            Cond::AnyPlayer {
                var: member.id(),
                players: PlayerExpr::opponents_of(site.you.clone()),
                condition: Box::new(not(Cond::Compare {
                    left: kir::Amount::LifeOf { player: than },
                    cmp: Cmp::AtLeast,
                    right: kir::Amount::LifeOf {
                        player: PlayerExpr::Is {
                            who: kir::Ref::BoundVar { id: member.id() },
                        },
                    },
                })),
            }
        }
        C::LifeTotal(life) => {
            let ast::ConditionLifeTotal { who, comparison } = life.as_ref();
            if let ast::Amount::LifeTotal(total) = comparison.value.as_ref() {
                require(
                    site,
                    site.at == ReadAt::Resolution && matches!(*total.of, ast::PlayerRef::You(_)),
                    "comparison",
                )?;
                return measured(site, path, who, comparison.op, |player| {
                    Ok(kir::Amount::LifeOf { player })
                });
            }
            if let Some(some) = some_player(site, who, comparison, |player| kir::Amount::LifeOf {
                player,
            })? {
                return Ok(some);
            }
            let who = player(site, &format!("{path}/who"), who)?;
            // CR 103.4: "at least N life more than your starting life
            // total"; the measure is zero when the total is not above it.
            if let ast::Amount::Plus(plus) = comparison.value.as_ref() {
                let ast::AmountPlus { a, b } = plus.as_ref();
                let ast::Amount::StartingLifeTotal(start) = a.as_ref() else {
                    return Err(reject("life_total"));
                };
                let ast::AmountStartingLifeTotal { of } = start.as_ref();
                require(
                    site,
                    who == site.you && matches!(of.as_ref(), ast::PlayerRef::You(_)),
                    "life_total",
                )?;
                let (cmp, n) = bound(site, comparison.op, fixed(b))?;
                require(site, cmp == Cmp::AtLeast && n >= 1.into(), "life_total")?;
                Cond::Measured {
                    measure: kir::Measure::LifeAboveStarting {},
                    cmp,
                    value: n,
                }
            } else {
                let (cmp, n) = compared(site, comparison)?;
                fixed_compare(kir::Amount::LifeOf { player: who }, cmp, n)
            }
        }
        // CR 122.1: the counters of one kind a player has.
        C::PlayerCounters(counters) => {
            let ast::ConditionPlayerCounters {
                who,
                counter,
                comparison,
            } = counters.as_ref();
            let counter = Some(
                crate::operands::named_player_counter(counter)
                    .ok_or_else(|| reject("player_counters:kind"))?,
            );
            let held = |player| kir::Amount::PlayerCounters { player, counter };
            if let Some(some) = some_player(site, who, comparison, held)? {
                return Ok(some);
            }
            require(
                site,
                !matches!(
                    who.as_ref(),
                    ast::PlayerRef::EachPlayer(_) | ast::PlayerRef::EachOpponent(_)
                ),
                "player_counters:each",
            )?;
            let who = turn_player(site, &format!("{path}/who"), who)?;
            let (cmp, n) = compared(site, comparison)?;
            fixed_compare(held(who), cmp, n)
        }
        // CR 400.7: "if this land entered this turn", the source itself.
        C::ZoneChangeHistory(history) => {
            let ast::ConditionZoneChangeHistory {
                event: ast::PlayerFilterZoneChangeHistoryEvent::Enters,
                subject,
                from: None,
                to: Some(to),
                controller_at_move: None,
                during: ast::PlayerFilterZoneChangeHistoryDuring::ThisTurn,
            } = history.as_ref()
            else {
                return Err(reject("zone_change_history"));
            };
            let ast::PlayerFilterZoneChangeHistorySubject::Object(subject) = subject.as_ref()
            else {
                return Err(reject("zone_change_history"));
            };
            let ast::PlayerFilterZoneChangeHistorySubjectObject { what } = subject.as_ref();
            require(
                site,
                crate::references::names_source(what) && is_zone(to, ast::Zone::Battlefield, false),
                "zone_change_history",
            )?;
            Cond::Measured {
                measure: kir::Measure::SourceEnteredThisTurn {},
                cmp: Cmp::AtLeast,
                value: 1.into(),
            }
        }
        // CR 201.2, 208.3, 613.4: a controlled group can share one name
        // or represent distinct values of current creature power.
        C::ControlsSubset(subset) => {
            let ast::ConditionControlsSubset {
                who,
                of,
                minimum,
                group_constraints,
            } = subset.as_ref();
            let who = player(site, &format!("{path}/who"), who)?;
            require(site, who == site.you, "controls_subset")?;
            let minimum = fixed(minimum)
                .filter(|n| *n >= 1)
                .ok_or_else(|| reject("controls_subset"))?;
            match group_constraints.as_slice() {
                [ast::GroupConstraint::SharedValue(shared)]
                    if shared.characteristic == ast::SharedCharacteristic::Name =>
                {
                    Cond::Measured {
                        measure: kir::Measure::SharedName {
                            filter: board_pred(site, of, Some(who))?,
                        },
                        cmp: Cmp::AtLeast,
                        value: minimum.into(),
                    }
                }
                [ast::GroupConstraint::PairwiseDifferent(distinct)]
                    if distinct.property
                        == ast::GroupConstraintPairwiseDifferentProperty::Power =>
                {
                    require(
                        site,
                        site.at != ReadAt::Resolution,
                        "distinct_power:resolution_site",
                    )?;
                    Cond::Compare {
                        left: kir::Amount::Distinct {
                            set: kir::SetExpr::battlefield(board_pred(site, of, Some(who))?),
                            characteristic: kir::DistinctCharacteristic::Power,
                        },
                        cmp: Cmp::AtLeast,
                        right: kir::Amount::fixed(minimum),
                    }
                }
                _ => return Err(reject("controls_subset")),
            }
        }
        // CR 400.7, 608.2h: "if it was a [filter]" / "if it's a [card
        // filter]": the characteristics of the object the site binds the
        // mention to, as it is now or as it last existed.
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
        C::IsFilter(is)
            if site.at == ReadAt::Resolution
                && is.time.is_none()
                && matches!(
                    is.what.as_ref(),
                    ast::ObjectRef::SelfObject(_) | ast::ObjectRef::This(_)
                )
                && is.filter.ring_bearer.is_some() =>
        {
            source(crate::operands::lower_object_filter(
                &is.filter,
                site.you.clone(),
            )?)
        }
        C::IsFilter(is) => {
            let ast::ConditionIsFilter { what, filter, .. } = is.as_ref();
            let object = site.object.ok_or_else(|| reject("is_filter"))?;
            let object = object(&format!("{path}/what"), what, Read::of(is))?;
            // CR 611.2c: a duration reads a fact only of its [`Ref::Recipient`]
            // (the checker admits which); an announced target binds it only as
            // an attachment host ([`attached`]).
            if site.at == ReadAt::Duration && object != Ref::Recipient {
                return Err(reject("is_filter"));
            }
            Cond::Satisfies {
                object,
                filter: match filter.cls {
                    Some(ast::ObjectFilterCls::Card) => crate::operands::lower_card_filter(filter)?,
                    _ => crate::operands::lower_object_filter(filter, site.you.clone())?,
                },
            }
        }
        C::StrictAttributeExtremum(strict)
            if site.at == ReadAt::Resolution
                && let Some(object) = site.object =>
        {
            strict_extremum(
                site,
                object(&format!("{path}/what"), &strict.what, Read::Now)?,
                strict,
            )?
        }
        // CR 726.3, 702.131c: test membership, even for a single holder.
        C::Designation(held) => {
            let ast::ConditionDesignation { who, designation } = held.as_ref();
            let designation = match designation {
                ast::PlayerDesignation::Monarch => kir::PlayerDesignation::Monarch,
                ast::PlayerDesignation::CitySBlessing => kir::PlayerDesignation::CitysBlessing,
                other @ (ast::PlayerDesignation::Initiative
                | ast::PlayerDesignation::EnduringStory) => {
                    return Err(reject(&format!("designation:{}", other.as_str())));
                }
            };
            Cond::Designated {
                designation,
                players: designation_players(site, &format!("{path}/who"), who)?,
            }
        }
        // CR 301.5a, 303.4b, 611.2b: "for as long as that creature is
        // enchanted": an Aura is attached to the object the duration binds.
        C::Status(status)
            if site.at == ReadAt::Duration
                && crate::compose::attachment_status(&status.status).is_some() =>
        {
            attached(site, path, status)?
        }
        // CR 110.5, 608.2h: a mentioned object's tap or combat status.
        C::Status(status)
            if site.at == ReadAt::Resolution
                && status.time.is_none()
                && !crate::references::names_source(&status.what)
                && let Some(object) = site.object =>
        {
            Cond::Satisfies {
                object: object(&format!("{path}/what"), &status.what, Read::Now)?,
                filter: kir::Pred(vec![
                    status_atom(&status.status).ok_or_else(|| reject("status"))?,
                ]),
            }
        }
        // CR 506.4: "if a white creature is attacking".
        C::Status(status)
            if status.time.is_none()
                && let ast::ObjectRef::Filter(what) = &*status.what
                && what.up_to.is_none()
                && what.group_constraints.is_none()
                && what.random.is_none()
                && fixed(&what.count) == Some(1) =>
        {
            let mut set = (site.set)(&what.filter, None)?;
            let kir::SetExpr::Matching {
                zone: kir::ZoneExpr::Battlefield,
                filter,
            } = &mut set
            else {
                return Err(reject("status"));
            };
            (filter.0).push(status_atom(&status.status).ok_or_else(|| reject("status"))?);
            Cond::Exists { set }
        }
        // CR 110.5, 506.4: the source's tap or combat status.
        C::Status(status) => source(kir::Pred(vec![
            source_status(status).ok_or_else(|| reject("status"))?,
        ])),
        other => return Err(reject(&variant(other))),
    })
}

/// CR 109.5: "if [player] controls a [filter]" or "your commander".
fn control_one(
    site: &Site<'_>,
    path: &str,
    who: &ast::PlayerRef,
    what: &ast::ObjectRef,
) -> Result<Cond, Failure> {
    let reject = || (site.reject)("control");
    match what {
        ast::ObjectRef::Filter(what) => {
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
            if fixed(count) != Some(1) {
                return Err(reject());
            }
            if filter.commander.is_some() {
                if site.at != ReadAt::SpellAnnouncement {
                    return Err((site.reject)("commander_at_announcement"));
                }
                // CR 903.3, 903.3d: the permanent's controller and its
                // designation as a commander are independent.
                let designation = crate::operands::lower_event_filter(filter)?;
                if !matches!(who, ast::PlayerRef::You(_))
                    || designation.0
                        != [Atom::CommanderOf {
                            player: PlayerExpr::EachPlayer,
                        }]
                {
                    return Err((site.reject)("commander_at_announcement"));
                }
                return Ok(Cond::Exists {
                    set: kir::SetExpr::battlefield(kir::Pred(vec![
                        Atom::ControlledBy {
                            player: player(site, &format!("{path}/who"), who)?,
                        },
                        Atom::CommanderOf {
                            player: PlayerExpr::EachPlayer,
                        },
                    ])),
                });
            }
            // CR 102.2-102.3: one opponent's permanents.
            if matches!(who, ast::PlayerRef::AnOpponent(_)) {
                return opponent_controls(site, filter, Cmp::AtLeast, 1.into());
            }
            let who = player(site, &format!("{path}/who"), who)?;
            if let Some(greatest) = crate::operands::greatest_among(filter)? {
                return controls_greatest(site, &greatest, who);
            }
            Ok(Cond::Exists {
                set: (site.set)(filter, Some(who))?,
            })
        }
        // CR 108.4, 611.2b: "[player] controls this [permanent]", read as a
        // fact of the source.
        what if crate::references::names_source(what) => {
            Ok(source(kir::Pred(vec![Atom::ControlledBy {
                player: player(site, &format!("{path}/who"), who)?,
            }])))
        }
        // CR 903.3: "if you control your commander".
        ast::ObjectRef::Commander(commander)
            if matches!(who, ast::PlayerRef::You(_))
                && matches!(*commander.owner, ast::PlayerRef::You(_))
                && fixed(&commander.count) == Some(1) =>
        {
            let you = player(site, &format!("{path}/who"), who)?;
            Ok(Cond::Exists {
                set: kir::SetExpr::battlefield(kir::Pred(vec![
                    Atom::ControlledBy {
                        player: you.clone(),
                    },
                    Atom::CommanderOf { player: you },
                ])),
            })
        }
        _ => Err(reject()),
    }
}

/// CR 208.1, 202.3, 603.4: "if you control the [kind] with the greatest
/// [stat]", among the entire population, the controller's own permanents
/// included. Ties qualify; a player with none has no such permanent.
fn controls_greatest(
    site: &Site<'_>,
    greatest: &crate::operands::GreatestAmong<'_>,
    who: PlayerExpr,
) -> Result<Cond, Failure> {
    greatest.check_population()?;
    let population = public_set(&greatest.population(), &site.you, None, || {
        (site.reject)("control")
    })?;
    let mut set = (site.set)(&greatest.rest, Some(who))?;
    let kir::SetExpr::Matching { filter, .. } = &mut set else {
        return Err((site.reject)("control"));
    };
    let member = site.vars.bind();
    filter.0.push(greatest.compare(member.id(), population)?);
    Ok(Cond::Exists { set })
}

/// CR 208.3, 608.2h: "if its power is greater than each other creature's
/// power": the object is a creature, and no other member of the printed set
/// matches or passes its stat. The first part also answers no when the
/// object is missing, which the negated part alone would not.
fn strict_extremum(
    site: &Site<'_>,
    object: kir::Ref,
    strict: &ast::ConditionStrictAttributeExtremum,
) -> Result<Cond, Failure> {
    use ast::ConditionStrictAttributeExtremumAttribute as Attribute;
    let reject = || (site.reject)("strict_attribute_extremum");
    let ast::ConditionStrictAttributeExtremum {
        what: _,
        attribute,
        extremum: ast::AmountAttributeExtremumExtremum::Maximum,
        among,
    } = strict
    else {
        return Err(reject());
    };
    let mut others = public_set(among, &site.you, None, reject)?;
    let kir::SetExpr::Matching { filter, .. } = &mut others else {
        return Err(reject());
    };
    if !filter.only_creatures() {
        return Err(reject());
    }
    let cmp = kir::Cmp::AtLeast;
    let stat = |stat| kir::Amount::StatOf { object, stat };
    filter.0.extend([
        Atom::IsNot { object },
        match attribute {
            Attribute::Power => Atom::Power {
                cmp,
                value: stat(kir::Stat::Power),
            },
            Attribute::Toughness => Atom::Toughness {
                cmp,
                value: stat(kir::Stat::Toughness),
            },
        },
    ]);
    Ok(Cond::All {
        conditions: vec![
            Cond::Satisfies {
                object,
                filter: kir::Pred(vec![Atom::Type {
                    kind: mtg_contracts::CardKind::Creature,
                }]),
            },
            not(Cond::Exists { set: others }),
        ],
    })
}

/// "if [player] controls N or more [filter]", and CR 102.2-102.3: "if an
/// opponent (that player) controls more [filter] than you".
fn control_count(
    site: &Site<'_>,
    path: &str,
    who: &ast::PlayerRef,
    of: &ast::ObjectFilter,
    comparison: &ast::Comparison,
) -> Result<Cond, Failure> {
    let reject = || (site.reject)("control_count");
    if let ast::Amount::Count(mine) = comparison.value.as_ref() {
        let ast::AmountCount { of: mine } = mine.as_ref();
        let mut yours = of.clone();
        yours.control = Some(ast::ObjectFilterControl::You);
        if comparison.op != ast::ComparisonOp::Gt
            || of.control.is_some()
            || of.zone.is_some()
            || **mine != yours
        {
            return Err(reject());
        }
        return measured(site, path, who, comparison.op, |player| {
            Ok(kir::Amount::Count {
                set: (site.set)(of, Some(player))?,
            })
        });
    }
    let (cmp, n) = compared(site, comparison)?;
    // CR 102.2-102.3, 109.5: one opponent's permanents.
    if matches!(who, ast::PlayerRef::AnOpponent(_)) {
        return opponent_controls(site, of, cmp, n);
    }
    let who = player(site, &format!("{path}/who"), who)?;
    let set = (site.set)(of, Some(who))?;
    // "one or more" and "no" are presence, the form "a [filter]" lowers to.
    Ok(match (cmp, n.to_u32()) {
        (Cmp::AtLeast, Some(1)) => Cond::Exists { set },
        (Cmp::Exactly | Cmp::AtMost, Some(0)) => not(Cond::Exists { set }),
        _ => fixed_compare(kir::Amount::Count { set }, cmp, n),
    })
}

/// CR 102.2-102.3, 608.2h: "an opponent controls N or more [filter]": the
/// most such permanents any one opponent controls, each bound in turn.
fn opponent_controls(
    site: &Site<'_>,
    filter: &ast::ObjectFilter,
    cmp: Cmp,
    n: Quantity,
) -> Result<Cond, Failure> {
    require(site, cmp == Cmp::AtLeast, "control")?;
    let member = site.vars.bind();
    let them = PlayerExpr::Is {
        who: kir::Ref::BoundVar { id: member.id() },
    };
    Ok(fixed_compare(
        kir::Amount::Greatest {
            var: member.id(),
            over: kir::Domain::Players {
                players: PlayerExpr::opponents_of(site.you.clone()),
            },
            of: Box::new(kir::Amount::Count {
                set: kir::SetExpr::battlefield(board_pred(site, filter, Some(them))?),
            }),
        },
        cmp,
        n,
    ))
}

/// The predicate of a printed board filter's counted set.
fn board_pred(
    site: &Site<'_>,
    filter: &ast::ObjectFilter,
    controller: Option<PlayerExpr>,
) -> Result<kir::Pred, Failure> {
    match (site.set)(filter, controller)? {
        kir::SetExpr::Matching {
            zone: kir::ZoneExpr::Battlefield,
            filter,
        } => Ok(filter),
        _ => Err((site.reject)("control")),
    }
}

/// A printed amount compared against a fixed bound.
fn amount(site: &Site<'_>, path: &str, value: &ast::Amount) -> Result<kir::Amount, Failure> {
    let reject = |what: &str| (site.reject)(what);
    Ok(match value {
        ast::Amount::Fixed(n) => kir::Amount::fixed(n.value),
        ast::Amount::Count(n) => kir::Amount::Count {
            set: (site.set)(&n.of, None)?,
        },
        // CR 208.1: "if creatures you control have total power N or greater".
        ast::Amount::AttributeSum(sum) => {
            let ast::AmountAttributeSum { attribute, among } = sum.as_ref();
            let ast::ObjectRef::Each(among) = among.as_ref() else {
                return Err(reject("amount:attribute_sum"));
            };
            let ast::ObjectRefEach { filter } = among.as_ref();
            require(
                site,
                *attribute == ast::ObjectFilterImplicitComparisonAttribute::Power
                    && filter.control == Some(ast::ObjectFilterControl::You),
                "amount:attribute_sum",
            )?;
            let mut filter = filter.as_ref().clone();
            filter.control = None;
            kir::Amount::Total {
                set: (site.set)(&filter, Some(site.you.clone()))?,
                stat: kir::Stat::Power,
            }
        }
        // CR 205.2a: "N or more card types among cards in your graveyard".
        ast::Amount::DistinctCount(distinct) => {
            let ast::AmountDistinctCount {
                characteristic,
                among,
            } = distinct.as_ref();
            let ast::ObjectRef::Each(among) = among.as_ref() else {
                return Err(reject("amount:distinct_count"));
            };
            let ast::ObjectRefEach { filter } = among.as_ref();
            require(
                site,
                *characteristic == ast::AmountDistinctCountCharacteristic::CardType
                    && present_fields(filter) == ["cls", "zone"]
                    && filter.cls == Some(ast::ObjectFilterCls::Card)
                    && filter
                        .zone
                        .as_ref()
                        .is_some_and(|zone| is_zone(zone, ast::Zone::Graveyard, true)),
                "amount:distinct_count",
            )?;
            kir::Amount::Distinct {
                set: kir::SetExpr::Matching {
                    zone: kir::ZoneExpr::Graveyard {
                        of: site.you.clone(),
                    },
                    filter: kir::Pred::default(),
                },
                characteristic: kir::DistinctCharacteristic::CardType,
            }
        }
        other => (site.amount)(path, other)?,
    })
}

/// A printed player at `path`: "you", each opponent or player, or "that
/// player" at a trigger whose event names one.
fn player(site: &Site<'_>, path: &str, who: &ast::PlayerRef) -> Result<PlayerExpr, Failure> {
    let lowered = match who {
        ast::PlayerRef::You(_) => site.you.clone(),
        ast::PlayerRef::EachOpponent(_) => PlayerExpr::opponents_of(site.you.clone()),
        ast::PlayerRef::EachPlayer(_) => PlayerExpr::EachPlayer,
        ast::PlayerRef::ThatPlayer(_) => event_participant(site, who)?,
        _ => return Err((site.reject)("player")),
    };
    if let Some(resolved) = site.resolved {
        require(site, resolved(path)? == Some(lowered.clone()), "player")?;
    }
    Ok(lowered)
}

/// "Another of your opponents" beside "that opponent": the player it sets
/// aside.
pub(super) fn another_opponent(who: &ast::PlayerRef) -> Option<&ast::PlayerRef> {
    let ast::PlayerRef::Filtered(who) = who else {
        return None;
    };
    let than = who.filter.other_than.as_deref()?;
    (who.random.is_none()
        && matches!(*who.base, ast::PlayerRef::AnOpponent(_))
        && crate::operands::player_filter_fields(&who.filter) == ["otherThan"]
        && matches!(than, ast::PlayerRef::ThatPlayer(_)))
    .then_some(than)
}

fn event_participant(site: &Site<'_>, who: &ast::PlayerRef) -> Result<PlayerExpr, Failure> {
    crate::references::player(who)
        .and_then(|answer| answer.event_role())
        .filter(|&role| {
            site.event_pattern
                .is_some_and(|pattern| pattern.supplies_player(role))
        })
        .map(PlayerExpr::event)
        .ok_or_else(|| (site.reject)("player"))
}

/// CR 102.1, 505.1, 603.4: the turn can be compared with the player
/// named by the account, including the recorded caster of a spell.
fn turn_player(site: &Site<'_>, path: &str, who: &ast::PlayerRef) -> Result<PlayerExpr, Failure> {
    if let Some(resolved) = site.resolved {
        return resolved(path)?.ok_or_else(|| (site.reject)("player"));
    }
    if matches!(who, ast::PlayerRef::They(_) | ast::PlayerRef::ThatPlayer(_))
        && site.event_pattern.is_some()
    {
        return event_participant(site, who);
    }
    player(site, path, who)
}

/// CR 726.3: the players a designation read tests. "an opponent" and "a
/// player" ask whether some member holds it, which is membership in the
/// domain; that reading is local to this leaf. "each ..." rejects: for a
/// designation several players can hold (CR 702.131c, 702.195b) it means all
/// of them do.
fn designation_players(
    site: &Site<'_>,
    path: &str,
    who: &ast::PlayerRef,
) -> Result<PlayerExpr, Failure> {
    match who {
        ast::PlayerRef::AnOpponent(_) => Ok(PlayerExpr::opponents_of(site.you.clone())),
        ast::PlayerRef::APlayer(_) => Ok(PlayerExpr::EachPlayer),
        ast::PlayerRef::EachOpponent(_) | ast::PlayerRef::EachPlayer(_) => {
            Err((site.reject)("designation:each"))
        }
        ast::PlayerRef::You(_) | ast::PlayerRef::ThatPlayer(_) => player(site, path, who),
        _ => Err((site.reject)("player")),
    }
}

/// CR 301.5a, 303.4b, 611.2c: some Aura ("enchanted") or Equipment
/// ("equipped") is attached to the object the duration binds the printed
/// mention to.
fn attached(site: &Site<'_>, path: &str, status: &ast::ConditionStatus) -> Result<Cond, Failure> {
    let ast::ConditionStatus {
        what,
        status,
        time: None,
    } = status
    else {
        return Err((site.reject)("status:attached"));
    };
    let (Some(kind), Some(object)) = (crate::compose::attachment_status(status), site.object)
    else {
        return Err((site.reject)("status:attached"));
    };
    let host = object(&format!("{path}/what"), what, Read::Now)?;
    Ok(Cond::Exists {
        set: kir::SetExpr::battlefield(kir::Pred(vec![
            Atom::Subtype {
                subtype: crate::compose::attachment_subtype(kind).into(),
            },
            Atom::AttachedTo { host },
        ])),
    })
}

/// CR 506.4, 110.5: the source's current combat or tap status.
fn source_status(status: &ast::ConditionStatus) -> Option<Atom> {
    let ast::ConditionStatus {
        what,
        status,
        time: None,
    } = status
    else {
        return None;
    };
    if !crate::references::names_source(what) {
        return None;
    }
    status_atom(status)
}

fn status_atom(status: &str) -> Option<Atom> {
    match status {
        "monstrous" => Some(Atom::Designated {
            designation: kir::ObjectDesignation::Monstrous,
        }),
        "goaded" => Some(Atom::Designated {
            designation: kir::ObjectDesignation::Goaded,
        }),
        "attacking" => Some(Atom::Attacking { defender: None }),
        "blocking" => Some(Atom::Blocking),
        "tapped" => Some(Atom::Tapped),
        "untapped" => Some(Atom::Untapped),
        _ => None,
    }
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

/// CR 102.2-102.3: "a player" or "an opponent" whose public measure passes
/// the comparison: some member of the domain. `None` for any other player.
fn some_player(
    site: &Site<'_>,
    who: &ast::PlayerRef,
    comparison: &ast::Comparison,
    read: impl Fn(PlayerExpr) -> kir::Amount,
) -> Result<Option<Cond>, Failure> {
    let players = match who {
        ast::PlayerRef::APlayer(_) => PlayerExpr::EachPlayer,
        ast::PlayerRef::AnOpponent(_) => PlayerExpr::opponents_of(site.you.clone()),
        _ => return Ok(None),
    };
    let (cmp, n) = compared(site, comparison)?;
    let member = site.vars.bind();
    let measure = read(PlayerExpr::Is {
        who: kir::Ref::BoundVar { id: member.id() },
    });
    Ok(Some(Cond::AnyPlayer {
        var: member.id(),
        players,
        condition: Box::new(fixed_compare(measure, cmp, n)),
    }))
}

/// CR 102.2–3, 608.2c,h: compare one player's measure with yours.
/// An indefinite player ranges over the domain,
/// whereas "that player" names the account's earlier choice.
fn measured(
    site: &Site<'_>,
    path: &str,
    who: &ast::PlayerRef,
    op: ast::ComparisonOp,
    read: impl Fn(PlayerExpr) -> Result<kir::Amount, Failure>,
) -> Result<Cond, Failure> {
    use crate::resolution::{RefEntry, ResolvedRef};
    use ast::ComparisonOp::*;
    let domain = match who {
        ast::PlayerRef::APlayer(_) if site.at == ReadAt::Resolution => Some(PlayerExpr::EachPlayer),
        ast::PlayerRef::AnOpponent(_) => Some(PlayerExpr::opponents_of(site.you.clone())),
        _ => None,
    };
    let member = domain.map(|players| (players, site.vars.bind()));
    let subject = if let Some((_, var)) = &member {
        PlayerExpr::Is {
            who: kir::Ref::BoundVar { id: var.id() },
        }
    } else if site.at == ReadAt::Resolution
        && matches!(who, ast::PlayerRef::ThatPlayer(_))
        && let Some(crate::references::Resolved {
            entry: RefEntry::Ref(row),
        }) = crate::references::player(who)
        && let ResolvedRef::BoundVar(bound) = row.r#ref.as_ref()
        && let Some(id) = site.vars.opponent_at(&bound.id)
    {
        PlayerExpr::Is {
            who: kir::Ref::BoundVar { id },
        }
    } else {
        player(site, &format!("{path}/who"), who)?
    };
    let mut left = read(subject)?;
    let mut right = read(site.you.clone())?;
    let test = if site.at == ReadAt::Resolution {
        // CR 107.1b: use the next integer for a strict bound. Keep both
        // reads positive in the condition tree so absence stays unknown.
        let cmp = match op {
            Ge => Cmp::AtLeast,
            Le => Cmp::AtMost,
            Eq => Cmp::Exactly,
            Gt | Lt => {
                if op == Lt {
                    std::mem::swap(&mut left, &mut right);
                }
                right = kir::Amount::Sum {
                    terms: vec![right, kir::Amount::fixed(1)],
                };
                Cmp::AtLeast
            }
        };
        Cond::Compare { left, cmp, right }
    } else {
        // CR 603.4, 611.3a: outside resolution only control_count calls
        // this helper. Both battlefield counts are always present and
        // these sites read counts directly, without arithmetic.
        require(site, op == Gt, "comparison")?;
        not(Cond::Compare {
            left,
            cmp: Cmp::AtMost,
            right,
        })
    };
    Ok(match member {
        Some((players, var)) => Cond::AnyPlayer {
            var: var.id(),
            players,
            condition: Box::new(test),
        },
        None => test,
    })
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
