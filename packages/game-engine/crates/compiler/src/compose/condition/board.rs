//! Board, permanent-control, status, object-filter, extremum, and amount-comparison clauses.

use mtg_contracts::Quantity;
use mtg_contracts::kir::{self, Atom, Cmp, Cond, PlayerExpr, Ref};

use super::players::{measured, player};
use super::{
    Read, ReadAt, Site, compared, fixed, fixed_compare, is_zone, not, public_set, require, source,
};
use crate::ast;
use crate::compose::{Failure, present_fields};

pub(super) fn compare(
    site: &Site<'_>,
    path: &str,
    compare: &ast::ConditionCompare,
) -> Result<Cond, Failure> {
    let reject = |what: &str| (site.reject)(what);
    let ast::ConditionCompare { value, comparison } = compare;
    let (cmp, n) = match compared(site, comparison) {
        Ok(fixed) => fixed,
        Err(refused) => return between(site, path, compare).map_err(|_| refused),
    };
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
                        ast::PropertyConstraintProperty::Power => Atom::Power {
                            cmp,
                            value,
                            base: false,
                        },
                        ast::PropertyConstraintProperty::Toughness => Atom::Toughness {
                            cmp,
                            value,
                            base: false,
                        },
                        _ => return Err(reject("attribute")),
                    }]),
                });
            }
            require(site, crate::references::names_source(of), "attribute")?;
            Ok(source(kir::Pred(vec![match attribute {
                ast::PropertyConstraintProperty::Power => Atom::Power {
                    cmp,
                    value,
                    base: false,
                },
                ast::PropertyConstraintProperty::Toughness => Atom::Toughness {
                    cmp,
                    value,
                    base: false,
                },
                _ => return Err(reject("attribute")),
            }])))
        }
        value => Ok(fixed_compare(
            amount(site, &format!("{path}/value"), value)?,
            cmp,
            n,
        )),
    }
}

/// CR 107.1b, 608.2h: "if its power is less than the number of ...": both
/// read as the condition is.
fn between(site: &Site<'_>, path: &str, compare: &ast::ConditionCompare) -> Result<Cond, Failure> {
    use ast::ComparisonOp::{Eq, Ge, Gt, Le, Lt};
    let reject = |what: &str| (site.reject)(what);
    let ast::ConditionCompare { value, comparison } = compare;
    require(site, site.at == ReadAt::Resolution, "comparison")?;
    let side = |path: String, value: &ast::Amount| match (value, site.object) {
        (ast::Amount::Attribute(attribute), Some(object)) => {
            let ast::AmountAttribute { of, attribute } = attribute.as_ref();
            let object = if crate::references::names_source(of) {
                Ref::Source
            } else {
                object(&format!("{path}/of"), of, Read::Now)?
            };
            Ok(kir::Amount::StatOf {
                object,
                stat: match attribute {
                    ast::PropertyConstraintProperty::Power => kir::Stat::Power,
                    ast::PropertyConstraintProperty::Toughness => kir::Stat::Toughness,
                    ast::PropertyConstraintProperty::ManaValue => kir::Stat::ManaValue,
                    _ => return Err(reject("attribute")),
                },
            })
        }
        _ => amount(site, &path, value),
    };
    let left = side(format!("{path}/value"), value)?;
    let right = side(format!("{path}/comparison/value"), &comparison.value)?;
    let after = |amount| kir::Amount::Sum {
        terms: vec![amount, kir::Amount::fixed(1)],
    };
    let (left, cmp, right) = match comparison.op {
        Ge => (left, Cmp::AtLeast, right),
        Gt => (left, Cmp::AtLeast, after(right)),
        Le => (left, Cmp::AtMost, right),
        Lt => (after(left), Cmp::AtMost, right),
        Eq => (left, Cmp::Exactly, right),
    };
    Ok(Cond::Compare { left, cmp, right })
}

/// CR 201.2, 208.3, 613.4: a controlled group can share one name
/// or represent distinct values of current creature power.
pub(super) fn controls_subset(
    site: &Site<'_>,
    path: &str,
    subset: &ast::ConditionControlsSubset,
) -> Result<Cond, Failure> {
    let reject = |what: &str| (site.reject)(what);
    let ast::ConditionControlsSubset {
        who,
        of,
        minimum,
        group_constraints,
    } = subset;
    let who = player(site, &format!("{path}/who"), who)?;
    require(site, who == site.you, "controls_subset")?;
    let minimum = fixed(minimum)
        .filter(|n| *n >= 1)
        .ok_or_else(|| reject("controls_subset"))?;
    match group_constraints.as_slice() {
        [ast::GroupConstraint::SharedValue(shared)]
            if shared.characteristic == ast::SharedCharacteristic::Name =>
        {
            Ok(Cond::Measured {
                measure: kir::Measure::SharedName {
                    filter: board_pred(site, of, Some(who))?,
                },
                cmp: Cmp::AtLeast,
                value: minimum.into(),
            })
        }
        [ast::GroupConstraint::PairwiseDifferent(distinct)]
            if distinct.property == ast::GroupConstraintPairwiseDifferentProperty::Power =>
        {
            require(
                site,
                site.at != ReadAt::Resolution,
                "distinct_power:resolution_site",
            )?;
            Ok(Cond::Compare {
                left: kir::Amount::Distinct {
                    set: kir::SetExpr::battlefield(board_pred(site, of, Some(who))?),
                    characteristic: kir::DistinctCharacteristic::Power,
                },
                cmp: Cmp::AtLeast,
                right: kir::Amount::fixed(minimum),
            })
        }
        _ => Err(reject("controls_subset")),
    }
}

/// CR 400.7, 608.2h: "if it was a [filter]" / "if it's a [card
/// filter]": the characteristics of the object the site binds the
/// mention to, as it is now or as it last existed.
pub(super) fn is_filter(
    site: &Site<'_>,
    path: &str,
    is: &ast::ConditionIsFilter,
) -> Result<Cond, Failure> {
    let reject = |what: &str| (site.reject)(what);
    if site.at == ReadAt::Resolution
        && is.time.is_none()
        && matches!(
            is.what.as_ref(),
            ast::ObjectRef::SelfObject(_) | ast::ObjectRef::This(_)
        )
        && is.filter.ring_bearer.is_some()
    {
        return Ok(source(crate::operands::lower_object_filter(
            &is.filter,
            site.you.clone(),
        )?));
    }
    let ast::ConditionIsFilter { what, filter, .. } = is;
    let object = site.object.ok_or_else(|| reject("is_filter"))?;
    let object = object(&format!("{path}/what"), what, Read::of(is))?;
    // CR 611.2c: a duration reads a fact only of its [`Ref::Recipient`]
    // (the checker admits which); an announced target binds it only as
    // an attachment host ([`attached`]).
    if site.at == ReadAt::Duration && object != Ref::Recipient {
        return Err(reject("is_filter"));
    }
    let filter = match filter.cls {
        Some(ast::ObjectFilterCls::Card) => crate::operands::lower_card_filter(filter)?,
        _ => crate::operands::lower_object_filter(filter, site.you.clone())?,
    };
    // CR 607.2d: "if it's controlled by the chosen player".
    if site.at == ReadAt::Resolution
        && let [kir::Atom::ControlledBy { player }] = filter.0.as_slice()
        && player.answer_link().is_some()
    {
        return Ok(Cond::Among {
            player: kir::PlayerExpr::ControllerOf { object },
            players: player.clone(),
        });
    }
    Ok(Cond::Satisfies { object, filter })
}

pub(super) fn status_clause(
    site: &Site<'_>,
    path: &str,
    status: &ast::ConditionStatus,
) -> Result<Cond, Failure> {
    let reject = |what: &str| (site.reject)(what);
    // CR 301.5a, 303.4b, 611.2b: "for as long as that creature is
    // enchanted": an Aura is attached to the object the duration binds.
    if site.at == ReadAt::Duration && crate::compose::attachment_status(&status.status).is_some() {
        return attached(site, path, status);
    }
    // CR 110.5, 608.2h: a mentioned object's tap or combat status.
    if site.at == ReadAt::Resolution
        && status.time.is_none()
        && !crate::references::names_source(&status.what)
        && let Some(object) = site.object
    {
        return Ok(Cond::Satisfies {
            object: object(&format!("{path}/what"), &status.what, Read::Now)?,
            filter: kir::Pred(vec![
                status_atom(&status.status).ok_or_else(|| reject("status"))?,
            ]),
        });
    }
    // CR 506.4: "if a white creature is attacking".
    if status.time.is_none()
        && let ast::ObjectRef::Filter(what) = &*status.what
        && what.up_to.is_none()
        && what.group_constraints.is_none()
        && what.random.is_none()
        && fixed(&what.count) == Some(1)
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
        return Ok(Cond::Exists { set });
    }
    // CR 110.5, 506.4: the source's tap or combat status.
    Ok(source(kir::Pred(vec![
        source_status(status).ok_or_else(|| reject("status"))?,
    ])))
}

/// CR 109.5: "if [player] controls a [filter]" or "your commander".
pub(super) fn control_one(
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
pub(super) fn strict_extremum(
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
                base: false,
            },
            Attribute::Toughness => Atom::Toughness {
                cmp,
                value: stat(kir::Stat::Toughness),
                base: false,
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
pub(super) fn control_count(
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
            over: kir::Domain::players(PlayerExpr::opponents_of(site.you.clone())),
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
pub(super) fn source_status(status: &ast::ConditionStatus) -> Option<Atom> {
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

/// CR 110.5, 506.4, 509.1g-h, 701.27h: a permanent's status, its part in
/// combat, or what is attached to it.
pub(crate) fn status_atom(status: &str) -> Option<Atom> {
    Some(match status {
        "monstrous" => Atom::Designated {
            designation: kir::ObjectDesignation::Monstrous,
        },
        "goaded" => Atom::Designated {
            designation: kir::ObjectDesignation::Goaded,
        },
        "attacking" => Atom::Attacking { defender: None },
        "blocking" => Atom::Blocking { attacker: None },
        "blocked" => Atom::Blocked { by: None },
        "unblocked" => Atom::Unblocked,
        "tapped" => Atom::Tapped,
        "untapped" => Atom::Untapped,
        "face-up" => Atom::FaceUp,
        "face-down" => Atom::FaceDown,
        // CR 700.9.
        "modified" => Atom::Modified,
        "equipped" => Atom::Equipped,
        "enchanted" => Atom::Enchanted,
        "transformed" => Atom::BackFaceUp,
        _ => return None,
    })
}
