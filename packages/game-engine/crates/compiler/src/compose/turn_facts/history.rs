//! Combat declarations, damage, and what one thing did or had done to it.

use crate::operands::{Printed, Thing};
use mtg_contracts::kir::{
    self, Atom, Cmp, DamageKindFilter, HistoryAggregate, HistoryCombatRole, HistoryDamageRole,
    HistoryEvent, HistoryField, HistoryPlayer, HistoryQuery, HistoryWindow,
};

use super::{Check, happened, one_player};
use crate::ast::{self, HappenedAct as Act, HappenedOtherRole as Role, HappenedThing};
use crate::compose::{Pred, present_fields};

/// CR 508.1a, 508.4, 509.1a: declarations of attackers and blockers. Only
/// creatures declared as attackers attacked, each told of as it was then.
/// `Ok(None)`: the clause is about one thing or one attacked player the site
/// names.
pub(super) fn declared(
    said: &ast::Happened,
    member: Option<HistoryPlayer>,
) -> Result<Option<(HistoryQuery, bool)>, &'static str> {
    if let Some(what) = happened::named(said.what.as_deref()) {
        // CR 113.7: a spell has no combat of its own.
        let spell = matches!(what, ast::ObjectRef::This(this) if this.noun == "spell");
        let own = !spell && crate::references::names_source(what);
        let role = declared_role(said.act);
        return Ok(match (role, happened::window(said)) {
            (Some(role), Ok(window)) if own && happened::only(said, &["what"]).is_ok() => {
                Some((source_declared(window, role), false))
            }
            _ => None,
        });
    }
    if said.act != Act::Attack {
        return Err("subject");
    }
    let Ok(window) = happened::window(said) else {
        return Ok(None);
    };
    happened::only(
        said,
        &[
            "who",
            "what",
            "other",
            "measure",
            "comparison",
            "group_constraints",
        ],
    )?;
    let (player, one) = happened::player(said.who.as_deref(), member).ok_or("who")?;
    let participant = match said.what.as_deref() {
        None => Pred::default(),
        what => {
            let what = happened::described(what).ok_or("subject")?;
            let creature = present_fields(what) == ["types"]
                && matches!(what.types.as_deref(), Some([kind]) if kind == "creature");
            if creature {
                Pred::default()
            } else {
                (Printed::event().describe(what, Thing::Permanent)).map_err(|_| "subject")?
            }
        }
    };
    let aggregate = match (said.measure, said.group_constraints.as_deref()) {
        (None, None) if said.comparison.is_none() => HistoryAggregate::Exists {},
        // "Creatures with total power 6 or greater".
        (None, Some([ast::Compared::Total(sum)]))
            if sum.attribute == ast::ComparedRanksAttribute::Power && said.comparison.is_none() =>
        {
            HistoryAggregate::Sum {
                field: HistoryField::Power {},
            }
        }
        (Some(ast::HappenedMeasure::Attackers), None) => HistoryAggregate::DistinctParticipants {},
        (Some(ast::HappenedMeasure::Defenders), None) => {
            HistoryAggregate::DistinctDefenders { current: false }
        }
        _ => return Err("measure"),
    };
    let defender = match (said.other.as_deref(), happened::other(said, Role::Defender)) {
        (None, _) => None,
        (_, Some(HappenedThing::Player(attacked))) => match attacked.who.as_ref() {
            ast::PlayerRef::EachPlayer(_) => None,
            ast::PlayerRef::EachOpponent(_) => Some(HistoryPlayer::Opponents),
            _ => return Err("defender"),
        },
        _ => return Err("defender"),
    };
    let query = HistoryQuery {
        window,
        player,
        event: HistoryEvent::CombatDeclaration {
            role: HistoryCombatRole::Attacker,
            participant,
            defender,
            counterpart: None,
            candidate: false,
        },
        aggregate,
    };
    Ok(Some((query, one)))
}

/// CR 509.1h: an effect can also make a creature blocked, so that is no
/// declaration.
fn declared_role(act: Act) -> Option<HistoryCombatRole> {
    match act {
        Act::Attack => Some(HistoryCombatRole::Attacker),
        Act::Block => Some(HistoryCombatRole::Blocker),
        _ => None,
    }
}

/// "If this creature attacked or blocked this turn": one declaration in either
/// role, of the same thing in the same period.
pub(super) fn either_role(a: &ast::Happened, b: &ast::Happened) -> Option<HistoryQuery> {
    let (mut query, _) = declared(a, None).ok()??;
    let (other, _) = declared(b, None).ok()??;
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
    if happened::named(a.what.as_deref()).is_none()
        || query.window != other.window
        || *role == other_role
        || *participant != other_participant
    {
        return None;
    }
    *role = HistoryCombatRole::Either;
    Some(query)
}

/// CR 120.1: the damage's source: any, a printed one, or one of a printed
/// list ("~ or a Dragon").
fn damage_source(source: Option<&HappenedThing>) -> Option<Pred> {
    match source {
        None => Some(Pred::default()),
        Some(HappenedThing::AnyOf(sources)) => Some(Pred(vec![Atom::AnyOf {
            alternatives: (sources.things.iter())
                .map(|source| damage_source(Some(source)))
                .collect::<Option<_>>()?,
        }])),
        Some(source) => {
            if let Some(source) = happened::described(Some(source)) {
                // One filtered source as it was when it dealt the damage.
                return (source.cls.is_none())
                    .then(|| Printed::event().describe(source, Thing::Permanent).ok())?;
            }
            // The card's own name is no name of a quoted ability's holder.
            let source = happened::named(Some(source))?;
            let own = matches!(source, ast::ObjectRef::This(_))
                || matches!(source, ast::ObjectRef::SelfObject(_))
                    && crate::references::names_source(source);
            own.then(Pred::source)
        }
    }
}

/// CR 120.2: combat damage, noncombat damage or any damage.
fn damage_kind(damage: Option<ast::HappenedDamage>) -> DamageKindFilter {
    match damage {
        None => DamageKindFilter::All,
        Some(ast::HappenedDamage::Combat) => DamageKindFilter::Combat,
        Some(ast::HappenedDamage::Noncombat) => DamageKindFilter::Noncombat,
    }
}

/// CR 120.1, 120.3a: damage dealt to a player. `Ok(None)`: it is about one
/// thing the site names.
pub(super) fn damage(
    said: &ast::Happened,
    member: Option<HistoryPlayer>,
) -> Result<Option<(HistoryQuery, bool)>, &'static str> {
    let (player, one) = match happened::other(said, Role::Recipient) {
        Some(HappenedThing::Player(to)) => match to.who.as_ref() {
            ast::PlayerRef::EachOpponent(_) => (HistoryPlayer::Opponents, false),
            ast::PlayerRef::ThatPlayer(_)
            | ast::PlayerRef::They(_)
            | ast::PlayerRef::TargetPlayer(_)
            | ast::PlayerRef::TargetOpponent(_) => (member.ok_or("recipient")?, false),
            who => (one_player(who).ok_or("recipient")?, true),
        },
        Some(HappenedThing::Candidate(_)) if member.is_some() => {
            (member.ok_or("recipient")?, false)
        }
        _ => return Ok(None),
    };
    let Some(source) = damage_source(said.what.as_deref()) else {
        return Ok(None);
    };
    happened::only(said, &["what", "other", "damage", "measure", "comparison"])?;
    let aggregate = match said.measure {
        None if said.comparison.is_none() => HistoryAggregate::Exists {},
        Some(ast::HappenedMeasure::Amount) => HistoryAggregate::Sum {
            field: HistoryField::Amount {},
        },
        _ => return Err("measure"),
    };
    let query = HistoryQuery {
        window: happened::window(said)?,
        player,
        event: HistoryEvent::Damage {
            source,
            kind: damage_kind(said.damage),
            candidate: false,
        },
        aggregate,
    };
    Ok(Some((query, one)))
}

/// CR 400.7, 608.2i: that the thing described was dealt damage, or dealt it.
pub(crate) fn candidate_damage(said: &ast::Happened) -> Option<Atom> {
    happened::only(said, &["what", "other", "damage"]).ok()?;
    let window = match happened::window(said).ok()? {
        window @ (HistoryWindow::Turn | HistoryWindow::Combat) => window,
        _ => return None,
    };
    let kind = damage_kind(said.damage);
    let term = |event, player| {
        Atom::history(HistoryQuery {
            aggregate: HistoryAggregate::Exists {},
            ..HistoryQuery::count(window, event, player)
        })
    };
    let to = happened::other(said, Role::Recipient);
    if happened::is_candidate(to) {
        let event = HistoryEvent::ObjectDamage {
            candidate: HistoryDamageRole::Recipient,
            other: damage_source(said.what.as_deref())?,
            kind,
            excess: false,
        };
        return Some(term(event, HistoryPlayer::Any));
    }
    if !happened::is_candidate(said.what.as_deref()) {
        return None;
    }
    let to_player = |player| {
        let event = HistoryEvent::Damage {
            source: Pred::default(),
            kind,
            candidate: true,
        };
        term(event, player)
    };
    let to_object = |other| {
        let event = HistoryEvent::ObjectDamage {
            candidate: HistoryDamageRole::Source,
            other,
            kind,
            excess: false,
        };
        term(event, HistoryPlayer::Any)
    };
    Some(match (said.other.as_deref(), to) {
        (None, _) => Atom::AnyOf {
            alternatives: vec![
                Pred(vec![to_player(HistoryPlayer::Any)]),
                Pred(vec![to_object(Pred::default())]),
            ],
        },
        (_, Some(HappenedThing::Player(to))) => to_player(one_player(&to.who)?),
        (_, Some(to)) => to_object(damage_source(Some(to))?),
        _ => return None,
    })
}

/// Where a look back names what it is about, under its own path.
const WHAT: &str = "what/what";
const RECIPIENT: &str = "other/thing/what";

/// CR 120.3, 120.10, 608.2i: damage a clause says one thing was dealt, or
/// dealt: where the clause names it, how it is named, and what is said of it.
/// `None` where it only asks what a player was dealt.
pub(crate) fn named_damage(said: &ast::Happened) -> Option<(&'static str, &ast::ObjectRef, Atom)> {
    let read = ["what", "other", "damage", "excess", "measure", "comparison"];
    happened::only(said, &read).ok()?;
    let kind = damage_kind(said.damage);
    let excess = said.excess.is_some();
    let mut player = HistoryPlayer::Any;
    let source = said.what.as_deref();
    let to = happened::other(said, Role::Recipient)?;
    let (at, thing, event) = if let Some(it) = happened::named(Some(to)) {
        let event = HistoryEvent::ObjectDamage {
            candidate: HistoryDamageRole::Recipient,
            other: damage_source(source)?,
            kind,
            excess,
        };
        (RECIPIENT, it, event)
    } else {
        let dealt = happened::named(source)?;
        let event = match to {
            HappenedThing::Player(to) if !excess => {
                player = one_player(&to.who)?;
                HistoryEvent::Damage {
                    source: Pred::default(),
                    kind,
                    candidate: true,
                }
            }
            HappenedThing::Filter(_) => HistoryEvent::ObjectDamage {
                candidate: HistoryDamageRole::Source,
                other: damage_source(Some(to))?,
                kind,
                excess,
            },
            _ => return None,
        };
        (WHAT, dealt, event)
    };
    let query = HistoryQuery {
        aggregate: match said.measure {
            Some(ast::HappenedMeasure::Amount) => HistoryAggregate::Sum {
                field: HistoryField::Amount {},
            },
            None if said.comparison.is_none() => HistoryAggregate::Exists {},
            _ => return None,
        },
        ..HistoryQuery::count(happened::window(said).ok()?, event, player)
    };
    let asked = Check::asked(query, said).ok()?;
    let term = Atom::History {
        query: Box::new(asked.query),
        cmp: asked.cmp,
        value: asked.value,
    };
    Some((at, thing, term))
}

/// CR 508.1a, 509.1a: what a clause says of the attacks or blocks of the one
/// thing it names, and where it names it.
pub(crate) fn named_declaration(
    said: &ast::Happened,
) -> Option<(&'static str, &ast::ObjectRef, Atom)> {
    happened::only(said, &["what"]).ok()?;
    let what = happened::named(said.what.as_deref())?;
    let role = declared_role(said.act)?;
    let (window, player) = match said.during.as_deref()? {
        ast::HappenedPeriod::LastTurnOf(last) => {
            let player = match last.last_turn_of.as_ref() {
                ast::PlayerRef::You(_) => HistoryPlayer::Controller,
                ast::PlayerRef::Controller(one) if *one.of == *what => {
                    HistoryPlayer::CandidateController
                }
                _ => return None,
            };
            (HistoryWindow::OwnLastTurn, player)
        }
        _ => (happened::window(said).ok()?, HistoryPlayer::Any),
    };
    let event = HistoryEvent::CombatDeclaration {
        role,
        participant: Pred::default(),
        defender: None,
        counterpart: None,
        candidate: true,
    };
    let atom = Atom::history(HistoryQuery {
        aggregate: HistoryAggregate::Exists {},
        ..HistoryQuery::count(window, event, player)
    });
    Some((WHAT, what, atom))
}

/// CR 508.1b, 508.6: "you've been attacked": something was declared as an
/// attacker attacking you.
pub(crate) fn you_attacked(window: HistoryWindow, by: HistoryPlayer) -> kir::Cond {
    HistoryQuery {
        aggregate: HistoryAggregate::Exists {},
        ..HistoryQuery::count(
            window,
            HistoryEvent::CombatDeclaration {
                role: HistoryCombatRole::Attacker,
                participant: Pred::default(),
                defender: Some(HistoryPlayer::Controller),
                counterpart: None,
                candidate: false,
            },
            by,
        )
    }
    .compare(Cmp::AtLeast, 1.into())
}

/// Whether the clause says who attacked you, and nothing more.
pub(crate) fn says_you_attacked(said: &ast::Happened, read: &[&str]) -> bool {
    said.act == Act::Attack
        && happened::only(said, read).is_ok()
        && matches!(happened::other(said, Role::Defender), Some(HappenedThing::Player(attacked))
            if matches!(attacked.who.as_ref(), ast::PlayerRef::You(_)))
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
