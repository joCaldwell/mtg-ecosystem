//! Board, permanent-control, status, object-filter, extremum, and amount-comparison clauses.

use crate::operands::{Printed, Thing};
use mtg_contracts::kir::{self, Atom, Cmp, Cond, PlayerExpr, Ref};

use super::players::{one_of, player, those};
use super::{
    Read, Site, compare_amounts, compared, fixed, fixed_compare, is_zone, not, public_set, require,
    source,
};
use crate::ast;
use crate::compose::{Failure, present_fields};
use crate::operands::Who;

pub(super) fn compare(
    site: &Site<'_>,
    path: &str,
    compare: &ast::ConditionCompare,
) -> Result<Cond, Failure> {
    let ast::ConditionCompare { value, comparison } = compare;
    // CR 102.2-102.3: "an opponent controls two or more" is said of one.
    if let ast::Amount::Count(count) = value.as_ref()
        && let Some(who) = &count.who
    {
        let at = format!("{path}/value");
        return if super::players::whole_hand(&count.of).is_some_and(|owner| owner.is_none()) {
            super::players::cards_in_hand(site, &at, who, comparison)
        } else {
            control_count(site, &at, who, &count.of, comparison)
        };
    }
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

/// CR 105.2: "[color] is the most common color among [set] or is tied for
/// most common": something is that color, and no color is on more of them.
pub(super) fn most_common_color(
    site: &Site<'_>,
    most: &ast::ConditionMostCommonColor,
) -> Result<Cond, Failure> {
    let ast::ConditionMostCommonColor { color, among, ties } = most;
    let ast::ObjectRef::All(all) = among.as_ref() else {
        return Err((site.reject)("most_common_color:set"));
    };
    require(
        site,
        *ties == ast::ConditionMostCommonColorTies::Included,
        "most_common_color:alone",
    )?;
    let set = (site.set)(&all.filter, None)?;
    let mut of_color = set.clone();
    let kir::SetExpr::Matching { filter, .. } = &mut of_color else {
        return Err((site.reject)("most_common_color:set"));
    };
    filter.0.push(Atom::Color {
        color: crate::operands::color(color),
    });
    let count = kir::Amount::Count { set: of_color };
    Ok(Cond::All {
        conditions: vec![
            fixed_compare(count.clone(), Cmp::AtLeast, 1.into()),
            compare_amounts(
                count,
                ast::ComparisonOp::Ge,
                kir::Amount::MostAlike {
                    set,
                    sharing: kir::SharedCharacteristic::Color,
                },
            ),
        ],
    })
}

/// CR 107.1b, 608.2h: "if its power is less than the number of ...": both
/// read as the condition is.
fn between(site: &Site<'_>, path: &str, compare: &ast::ConditionCompare) -> Result<Cond, Failure> {
    let ast::ConditionCompare { value, comparison } = compare;
    let left = amount(site, &format!("{path}/value"), value)?;
    Ok(compare_amounts(
        left,
        comparison.op,
        limit(site, path, comparison)?,
    ))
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
    let minimum = fixed(minimum)
        .filter(|n| *n >= 1)
        .ok_or_else(|| reject("controls_subset"))?;
    let [constraint] = group_constraints.as_slice() else {
        return Err(reject("controls_subset"));
    };
    those(site, controller(site, path, who)?, &|who| {
        let set = kir::SetExpr::battlefield(board_pred(site, of, Some(who))?);
        let most = match constraint {
            ast::Compared::Shares(shared)
                if let Some(sharing) = crate::operands::characteristic(shared.characteristic) =>
            {
                kir::Amount::MostAlike { set, sharing }
            }
            ast::Compared::Differs(distinct)
                if distinct.characteristic == ast::ComparedDiffersCharacteristic::Power =>
            {
                kir::Amount::Distinct {
                    set,
                    characteristic: kir::DistinctCharacteristic::Power,
                }
            }
            _ => return Err(reject("controls_subset")),
        };
        Ok(fixed_compare(most, Cmp::AtLeast, minimum.into()))
    })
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
        kir::SetExpr::Past {
            of: kir::Past::Linked { .. },
            filter,
            ..
        } => filter.0.extend(is.0),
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
                kir::Amount::CountersOn {
                    on: kir::SetExpr::One { object },
                    counter: counter.into(),
                },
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
                    if let Some(ast::ObjectFilterAttachedTo::ObjectRef(node)) =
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
    // CR 608.2c: "that creature" after "if enchanted Equipment is attached to
    // a creature" is the one it is attached to, which no reference names.
    if !matches!(**what, ast::ObjectRef::Filter(_))
        && let Some(ast::ObjectFilterAttachedTo::ObjectRef(host)) = filter.attached_to.as_deref()
        && crate::operands::one_filter(host).is_some()
    {
        return Err((site.reject)("attached_host"));
    }
    let is = Printed::by(site.you.clone())
        .naming(site.vars)
        .describe(filter, Thing::said(filter))?;
    // CR 607.2d: "if it's controlled by the chosen player".
    if let [Atom::ControlledBy { player }] = is.0.as_slice()
        && player.answer_link().is_some()
        && !matches!(**what, ast::ObjectRef::Filter(_))
    {
        let object = named(site, &format!("{path}/what"), what, read)?;
        return Ok(Cond::Among {
            player: PlayerExpr::ControllerOf { object },
            players: player.clone(),
        });
    }
    about(site, path, what, read, is)
}

/// CR 201.2a, 205.2a, 205.3m, 105.2: "if it shares a creature type with this
/// creature", "if it doesn't have the same name as another creature you
/// control": what the thing has in common with the others, all read now.
pub(super) fn compared_with(
    site: &Site<'_>,
    path: &str,
    said: &ast::ConditionCompared,
) -> Result<Cond, Failure> {
    use ast::Compared;
    let reject = || (site.reject)("compared");
    let ast::ConditionCompared { what, is } = said;
    let (at, shared, denied) = match is.as_ref() {
        Compared::Shares(shared) => (format!("{path}/is"), shared, false),
        Compared::Not(inner) if let Compared::Shares(shared) = inner.of.as_ref() => {
            (format!("{path}/is/of"), shared, true)
        }
        Compared::Extremum(strict) if let Some(object) = site.object => {
            let what = object(&format!("{path}/what"), what, Read::Now)?;
            return strict_extremum(site, what, strict);
        }
        _ => return Err(reject()),
    };
    require(site, shared.among.is_none(), "compared")?;
    let characteristic =
        crate::operands::characteristic(shared.characteristic).ok_or_else(reject)?;
    let inspected = crate::references::shown(what);
    let object = match inspected {
        Some(_) => None,
        None => Some(named(site, &format!("{path}/what"), what, Read::Now)?),
    };
    let set = |filter: &ast::ObjectFilter| (site.set)(filter, None);
    let sets = match shared.with.as_ref() {
        ast::CharacteristicOperand::Object(with)
            if let ast::CharacteristicOperandObjectWhat::ObjectRef(with) = with.what.as_ref() =>
        {
            let object = named(site, &format!("{at}/with/what"), with, Read::Now)?;
            vec![kir::SetExpr::One { object }]
        }
        ast::CharacteristicOperand::MatchingSet(with)
            if with.quantifier == ast::CharacteristicOperandMatchingSetQuantifier::Any =>
        {
            match (present_fields(&with.filter).as_slice(), &with.filter.any_of) {
                (["any_of"], Some(either)) => either.iter().map(set).collect::<Result<_, _>>()?,
                _ => vec![set(&with.filter)?],
            }
        }
        _ => return Err(reject()),
    };
    let mut shares = (sets.into_iter())
        .map(|set| {
            kir::Pred(vec![Atom::SharesValue {
                characteristic,
                set,
            }])
        })
        .collect::<Vec<_>>();
    let filter = match shares.len() {
        1 => shares.remove(0),
        _ => kir::Pred(vec![Atom::AnyOf {
            alternatives: shares,
        }]),
    };
    let does = match (inspected, object) {
        // CR 701.20e: with no card looked at, nothing is shared.
        (Some(crate::references::Shown { var, .. }), _) => Cond::Exists {
            set: kir::SetExpr::shown(var, filter),
        },
        (None, Some(object)) => Cond::Satisfies { object, filter },
        (None, None) => return Err(reject()),
    };
    Ok(match denied {
        true => not(does),
        false => does,
    })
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
                let designation = Printed::event().describe(filter, Thing::Permanent)?;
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
            those(site, controller(site, path, who)?, &|who| {
                Ok(Cond::Exists {
                    set: (site.set)(filter, Some(who))?,
                })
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
        what => those(site, controller(site, path, who)?, &|player| {
            let is = kir::Pred(vec![Atom::ControlledBy { player }]);
            about(site, path, what, read, is)
        }),
    }
}

/// CR 208.3, 608.2h: "if its power is greater than each other creature's
/// power": the object is a creature, and no other member of the printed set
/// matches or passes its stat. The first part also answers no when the
/// object is missing, which the negated part alone would not.
fn strict_extremum(
    site: &Site<'_>,
    object: kir::Ref,
    strict: &ast::ComparedExtremum,
) -> Result<Cond, Failure> {
    use ast::ComparedRanksAttribute as Attribute;
    let reject = || (site.reject)("compared:extremum");
    let ast::ComparedExtremum {
        attribute,
        extremum: ast::ComparedExtremumExtremum::Maximum,
        among,
    } = strict
    else {
        return Err(reject());
    };
    let mut others = public_set(among, &site.you, None, site.vars)?;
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
            Attribute::ManaValue => Atom::ManaValue {
                cmp,
                value: stat(kir::Stat::ManaValue),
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
    let who = controller(site, path, who)?;
    if fixed(&comparison.value).is_none() {
        let limit = limit(site, path, comparison)?;
        return those(site, who, &|who| {
            let set = (site.set)(of, Some(who))?;
            Ok(compare_amounts(
                kir::Amount::Count { set },
                comparison.op,
                limit.clone(),
            ))
        });
    }
    let (cmp, n) = compared(site, comparison)?;
    those(site, who, &|who| {
        let set = (site.set)(of, Some(who))?;
        // "one or more" and "no" are presence, the form "a [filter]" lowers to.
        Ok(match (cmp, n.to_u32()) {
            (Cmp::AtLeast, Some(1)) => Cond::Exists { set },
            (Cmp::Exactly | Cmp::AtMost, Some(0)) => not(Cond::Exists { set }),
            _ => fixed_compare(kir::Amount::Count { set }, cmp, n.clone()),
        })
    })
}

/// Whose permanents: "your opponents control" is of them all together.
fn controller(site: &Site<'_>, path: &str, who: &ast::PlayerRef) -> Result<Who, Failure> {
    let path = format!("{path}/who");
    Ok(match one_of(site, &path, who)? {
        Who::Each(players) => Who::One(players),
        one => one,
    })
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
    fn known(&mut self, who: &ast::PlayerRef) -> Result<Option<PlayerExpr>, Failure> {
        let path = crate::references::player_path(who).unwrap_or_default();
        Ok(Some(player(self.0, &path, who)?))
    }
    fn count(&mut self, of: &ast::ObjectFilter) -> Result<kir::Amount, Failure> {
        if let Some(moves) = crate::compose::moves_this_turn(of)? {
            return Ok(moves);
        }
        let set = match of.controlled_by.as_deref() {
            None => (self.0.set)(of, None)?,
            Some(who) => {
                let who = player(self.0, "", who)?;
                let mut held = of.clone();
                held.controlled_by = None;
                let held = crate::references::copied(of, held);
                (self.0.set)(&held, Some(who))?
            }
        };
        Ok(kir::Amount::Count { set })
    }
}

/// A number a condition compares, printed at `path`.
pub(super) fn amount(
    site: &Site<'_>,
    path: &str,
    value: &ast::Amount,
) -> Result<kir::Amount, Failure> {
    if let Some(own) = site.amount
        && let Some(amount) = own(path, value)?
    {
        return Ok(amount);
    }
    crate::operands::lower_number(&mut At(site), value)
}

/// What the clause at `path` compares a whole number with. CR 107.1: at
/// most an unrounded half is at most that half rounded down.
pub(super) fn limit(
    site: &Site<'_>,
    path: &str,
    comparison: &ast::Comparison,
) -> Result<kir::Amount, Failure> {
    use ast::{AmountHalfRound as Round, ComparisonOp as Op};
    let path = format!("{path}/comparison/value");
    match comparison.value.as_ref() {
        ast::Amount::Half(half) if half.round == Round::Exact && comparison.op != Op::Eq => {
            Ok(kir::Amount::Fraction {
                of: Box::new(amount(site, &format!("{path}/of"), &half.of)?),
                divisor: 2,
                round_up: matches!(comparison.op, Op::Ge | Op::Lt),
            })
        }
        value => amount(site, &path, value),
    }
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

fn marked(name: kir::MarkName) -> Atom {
    Atom::Marked { name, is: None }
}

/// CR 110.5, 506.4, 509.1g-h, 701.27h: a permanent's status, its part in
/// combat, or what is attached to it.
pub(crate) fn status_atom(status: &str) -> Option<Atom> {
    Some(match status {
        "monstrous" => marked(kir::MarkName::Monstrous),
        "goaded" => marked(kir::MarkName::Goaded),
        "prepared" => marked(kir::MarkName::Prepared),
        "renowned" => marked(kir::MarkName::Renowned),
        "suspected" => marked(kir::MarkName::Suspected),
        "saddled" => marked(kir::MarkName::Saddled),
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
