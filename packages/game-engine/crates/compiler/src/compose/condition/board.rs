//! Board, permanent-control, status, object-filter, extremum, and amount-comparison clauses.

use mtg_contracts::Quantity;
use mtg_contracts::kir::{self, Atom, Cmp, Cond, PlayerExpr, Ref};

use super::players::{measured, player};
use super::{
    Read, Site, compared, fixed, fixed_compare, is_zone, not, public_set, require, source,
};
use crate::ast;
use crate::compose::{Failure, present_fields};

pub(super) fn compare(
    site: &Site<'_>,
    path: &str,
    compare: &ast::ConditionCompare,
) -> Result<Cond, Failure> {
    let ast::ConditionCompare { value, comparison } = compare;
    let (cmp, n) = match compared(site, comparison) {
        Ok(fixed) => fixed,
        Err(refused) => return between(site, path, compare).map_err(|_| refused),
    };
    match value.as_ref() {
        // CR 208.1, 608.2h: "if this creature's power is N or greater".
        ast::Amount::Attribute(attribute)
            if matches!(
                attribute.attribute,
                ast::PropertyConstraintProperty::Power | ast::PropertyConstraintProperty::Toughness
            ) =>
        {
            let ast::AmountAttribute { of, attribute } = attribute.as_ref();
            let (value, base) = (kir::Amount::fixed(n), false);
            let is = match attribute {
                ast::PropertyConstraintProperty::Power => Atom::Power { cmp, value, base },
                _ => Atom::Toughness { cmp, value, base },
            };
            Ok(Cond::Satisfies {
                object: named(site, &format!("{path}/value/of"), of, Read::Now)?,
                filter: kir::Pred(vec![is]),
            })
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
    let ast::ConditionCompare { value, comparison } = compare;
    let left = amount(site, &format!("{path}/value"), value)?;
    let right = amount(site, &format!("{path}/comparison/value"), &comparison.value)?;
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

/// CR 201.5, 608.2h: the thing a mention names where the site stands.
pub(super) fn named(
    site: &Site<'_>,
    path: &str,
    what: &ast::ObjectRef,
    read: Read,
) -> Result<Ref, Failure> {
    match site.object {
        Some(object) => object(path, what, read),
        None if read == Read::Now && crate::references::names_source(what) => Ok(Ref::Source),
        None => Err((site.reject)("is_filter")),
    }
}

/// CR 400.7, 608.2h: that the thing `what` names, or one of those it
/// describes, `is` something.
pub(super) fn about(
    site: &Site<'_>,
    path: &str,
    what: &ast::ObjectRef,
    read: Read,
    is: kir::Pred,
) -> Result<Cond, Failure> {
    let ast::ObjectRef::Filter(some) = what else {
        return Ok(Cond::Satisfies {
            object: named(site, &format!("{path}/what"), what, read)?,
            filter: is,
        });
    };
    require(
        site,
        read != Read::Was
            && some.up_to.is_none()
            && some.group_constraints.is_none()
            && some.random.is_none()
            && fixed(&some.count) == Some(1),
        "some_object",
    )?;
    let mut set = (site.set)(&some.filter, None)?;
    match &mut set {
        kir::SetExpr::Matching { zone, filter } if !zone.hidden() => filter.0.extend(is.0),
        kir::SetExpr::LinkedExile { filter } => filter.0.extend(is.0),
        _ => return Err((site.reject)("some_object")),
    }
    Ok(Cond::Exists { set })
}

/// CR 400.7, 608.2h: "if it was a [filter]" / "if it's a [card
/// filter]": the characteristics of the object the site binds the
/// mention to, as it is now or as it last existed.
pub(super) fn is_filter(
    site: &Site<'_>,
    path: &str,
    is: &ast::ConditionIsFilter,
) -> Result<Cond, Failure> {
    let ast::ConditionIsFilter { what, filter, .. } = is;
    let read = Read::of(is);
    if !matches!(**what, ast::ObjectRef::Filter(_)) {
        let object = named(site, &format!("{path}/what"), what, read)?;
        // CR 122.1: "if it has N or more [kind] counters on it".
        if let Some(constraint) = super::counter_comparison(is) {
            let (counter, cmp, value) =
                crate::operands::lower_counter_comparison(constraint, "condition")
                    .map_err(|_| (site.reject)("counter_comparison"))?;
            return Ok(fixed_compare(
                kir::Amount::CountersOn { object, counter },
                cmp,
                value,
            ));
        }
        if object == Ref::Source && read != Read::Was {
            match present_fields(filter).as_slice() {
                // CR 400.7: "if this creature is on the battlefield".
                ["zone"]
                    if (filter.zone.as_deref())
                        .is_some_and(|zone| is_zone(zone, ast::Zone::Battlefield, false)) =>
                {
                    return Ok(Cond::Exists {
                        set: kir::SetExpr::One { object },
                    });
                }
                // CR 301.5a: the source has a host matching the printed quality.
                ["attached_to"]
                    if let Some(ast::DamageHistoryPredicateSourceTo::ObjectRef(node)) =
                        filter.attached_to.as_deref()
                        && let Some(host) = crate::operands::one_filter(node) =>
                {
                    let mut set = (site.set)(host, None)?;
                    let kir::SetExpr::Matching { filter, .. } = &mut set else {
                        return Err((site.reject)("is_filter"));
                    };
                    filter.0.push(Atom::Is {
                        object: Ref::AttachedTo,
                    });
                    return Ok(Cond::Exists { set });
                }
                _ => {}
            }
        }
    }
    let is = match filter.cls {
        Some(ast::ObjectFilterCls::Card) => crate::operands::lower_card_filter(filter)?,
        _ => crate::operands::lower_object_filter(filter, site.you.clone())?,
    };
    about(site, path, what, read, is)
}

/// CR 110.5, 506.4, 608.2h: a thing's tap, face or combat status.
pub(super) fn status_clause(
    site: &Site<'_>,
    path: &str,
    status: &ast::ConditionStatus,
) -> Result<Cond, Failure> {
    let ast::ConditionStatus { what, status, time } = status;
    let reject = || (site.reject)("status");
    // CR 506.5: the only attacker, or the only blocker.
    let (status, alone) = match status.strip_suffix("-alone") {
        Some(status) => (status, true),
        None => (status.as_str(), false),
    };
    let atom = status_atom(status).ok_or_else(reject)?;
    let is = kir::Pred(vec![atom]);
    let read = Read::at(time.is_some());
    // CR 110.5, 506.4: the source's own, wherever the condition stands.
    let itself = if read == Read::Now && crate::references::names_source(what) {
        source(is.clone())
    } else {
        about(site, path, what, read, is.clone())?
    };
    if !alone {
        return Ok(itself);
    }
    // Nothing records who else attacked when it left.
    require(site, read == Read::Now, "status:was_alone")?;
    let only = fixed_compare(
        kir::Amount::Count {
            set: kir::SetExpr::battlefield(is),
        },
        Cmp::Exactly,
        1.into(),
    );
    Ok(Cond::All {
        conditions: vec![itself, only],
    })
}

/// CR 109.5: "if [player] controls a [filter]" or "your commander".
pub(super) fn control_one(
    site: &Site<'_>,
    path: &str,
    who: &ast::PlayerRef,
    what: &ast::ObjectRef,
    read: Read,
) -> Result<Cond, Failure> {
    let reject = || (site.reject)("control");
    match what {
        ast::ObjectRef::Filter(what) if read == Read::Now => {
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
        what if read == Read::Now && crate::references::names_source(what) => {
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
        ast::ObjectRef::Filter(_) | ast::ObjectRef::Commander(_) => Err(reject()),
        // CR 608.2h: "if you controlled that permanent".
        what => {
            let player = player(site, &format!("{path}/who"), who)?;
            let is = kir::Pred(vec![Atom::ControlledBy { player }]);
            about(site, path, what, read, is)
        }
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

/// The numbers a condition names, each thing and player as its site knows it.
struct At<'a>(&'a Site<'a>);

impl crate::operands::Place for At<'_> {
    fn you(&self) -> PlayerExpr {
        self.0.you.clone()
    }
    fn member(&self) -> u32 {
        self.0.vars.bind().id()
    }
    fn object(&mut self, what: &ast::ObjectRef) -> Result<Ref, Failure> {
        let path = crate::references::path(what).unwrap_or_default();
        named(self.0, &path, what, Read::Now)
    }
    fn player(&mut self, who: &ast::PlayerRef) -> Result<PlayerExpr, Failure> {
        let path = crate::references::player_path(who).unwrap_or_default();
        player(self.0, &path, who)
    }
    fn count(&mut self, of: &ast::ObjectFilter) -> Result<kir::Amount, Failure> {
        Ok(match crate::compose::moves_this_turn(of)? {
            Some(moves) => moves,
            None => kir::Amount::Count {
                set: (self.0.set)(of, None)?,
            },
        })
    }
}

/// A number a condition compares, printed at `path`.
fn amount(site: &Site<'_>, path: &str, value: &ast::Amount) -> Result<kir::Amount, Failure> {
    if let Some(own) = site.amount
        && let Some(amount) = own(path, value)?
    {
        return Ok(amount);
    }
    crate::operands::lower_number(&mut At(site), value)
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
