//! What a described thing did this turn, or had done to it (CR 400.7,
//! 608.2i).
use super::*;
use crate::compose::turn_facts::happened;

/// What the thing described did or had done to it. `graveyard` is the printed
/// zone of a graveyard set.
pub(super) fn did(
    said: &ast::Happened,
    graveyard: Option<&ast::ZoneRef>,
    at: &mut dyn Place,
) -> Result<Atom, Failure> {
    use ast::HappenedAct as Act;
    let refuse = |why: &str| operand("describe", happened::refusal(said, why));
    match said.act {
        Act::Attack | Act::Block | Act::BecomeBlocked => declared(said, at),
        Act::DealDamage => crate::compose::candidate_damage(said).ok_or_else(|| refuse("shape")),
        Act::Die | Act::Enter | Act::PutIntoZone => moved(said, graveyard),
        _ => Err(refuse("unrecorded")),
    }
}

/// CR 400.7, 603.6a, 700.4: the candidate's own move this turn. An entry
/// onto the battlefield, from anywhere, reads a battlefield candidate; a
/// move to a graveyard reads only a graveyard set, whose printed zone is
/// `graveyard`.
fn moved(said: &ast::Happened, graveyard: Option<&ast::ZoneRef>) -> Result<Atom, Failure> {
    let refuse = |why: &str| operand("describe", happened::refusal(said, why));
    if !happened::is_candidate(said.what.as_deref()) {
        return Err(refuse("subject"));
    }
    if happened::window(said) != Ok(kir::HistoryWindow::Turn) {
        return Err(refuse("window"));
    }
    if said.under.is_some() {
        return Err(refuse("under"));
    }
    let never = happened::never(said).ok_or_else(|| refuse("comparison"))?;
    match (said.act, graveyard) {
        (ast::HappenedAct::Enter, None) => {
            happened::only(said, &["what", "comparison"]).map_err(refuse)?;
            // "that didn't enter this turn": the same read finds no entry.
            Ok(Atom::entered_this_turn(!never))
        }
        // The candidate sits in its owner's graveyard (CR 404.1), so a
        // printed destination owner must be the set's own.
        (ast::HappenedAct::Die | ast::HappenedAct::PutIntoZone, Some(set)) => {
            let (from, _) = crate::compose::burial(said)
                .filter(|(_, owner)| owner.is_none() || *owner == set.owner.as_deref())
                .ok_or_else(|| refuse("route"))?;
            Ok(Atom::history(kir::HistoryQuery {
                aggregate: kir::HistoryAggregate::Exists {},
                ..kir::HistoryQuery::count(
                    kir::HistoryWindow::Turn,
                    kir::HistoryEvent::EnterGraveyard {
                        from,
                        card: Pred::default(),
                        candidate: true,
                    },
                    kir::HistoryPlayer::Any,
                )
            }))
        }
        (ast::HappenedAct::Enter, Some(_)) => Err(refuse("route")),
        _ => Err(refuse("departure")),
    }
}

/// CR 509.1g–h, 601.2c, 608.2b: read the committed pair in either role;
/// with no counterpart, CR 400.7, 508.1, 509.1: whether the candidate itself
/// attacked or blocked this turn.
fn declared(said: &ast::Happened, at: &mut dyn Place) -> Result<Atom, Failure> {
    use ast::{HappenedAct as Act, HappenedOtherRole as Role};
    use kir::{
        HistoryAggregate, HistoryCombatRole, HistoryEvent, HistoryPlayer, HistoryQuery,
        HistoryWindow,
    };

    let refuse = |why: &str| operand("describe", happened::refusal(said, why));
    happened::only(said, &["what", "other", "comparison"]).map_err(refuse)?;
    if !happened::is_candidate(said.what.as_deref()) {
        return Err(refuse("subject"));
    }
    let never = happened::never(said).ok_or_else(|| refuse("comparison"))?;
    let (role, counterpart) = match said.act {
        Act::Block => (
            HistoryCombatRole::Blocker,
            happened::other(said, Role::Attacker),
        ),
        Act::Attack => (HistoryCombatRole::Attacker, None),
        // A "was blocked" with no blocker reads the block, not a declaration
        // of the candidate.
        _ => match happened::other(said, Role::Blocker) {
            None => return Err(refuse("unproved_block_relation")),
            blocker => (HistoryCombatRole::Attacker, blocker),
        },
    };
    if said.other.is_some() && counterpart.is_none() {
        return Err(refuse("other"));
    }
    let window = match happened::window(said).map_err(refuse)? {
        HistoryWindow::Turn => HistoryWindow::Turn,
        HistoryWindow::Combat if counterpart.is_some() => HistoryWindow::Combat,
        _ => return Err(refuse("window")),
    };
    let declaration = |counterpart| {
        let query = HistoryQuery {
            window,
            event: HistoryEvent::CombatDeclaration {
                role,
                participant: Pred::default(),
                counterpart,
                defender: None,
                candidate: true,
            },
            player: HistoryPlayer::Any,
            aggregate: HistoryAggregate::Exists {},
        };
        match never {
            false => Atom::history(query),
            // "That didn't attack this turn".
            true => Atom::History {
                query: Box::new(query),
                cmp: Cmp::Exactly,
                value: 0.into(),
            },
        }
    };
    let Some(counterpart) = counterpart else {
        return Ok(declaration(None));
    };
    let counterpart =
        happened::described(Some(counterpart)).ok_or_else(|| refuse("unproved_block_relation"))?;
    Ok(declaration(Some(describe(
        counterpart,
        Thing::Permanent,
        at,
    )?)))
}
