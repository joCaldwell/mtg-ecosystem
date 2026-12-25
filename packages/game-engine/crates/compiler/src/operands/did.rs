//! What a described thing did this turn, or had done to it (CR 400.7,
//! 608.2i).
use super::*;

/// CR 400.7, 603.6a, 700.4: the candidate's own move this turn. An entry
/// onto the battlefield, from anywhere, reads a battlefield candidate; a
/// move to a graveyard reads only a graveyard set, whose printed zone is
/// `graveyard`.
pub(super) fn moved(
    history: &ast::ObjectFilterZoneChangeHistory,
    graveyard: Option<&ast::ZoneRef>,
) -> Result<Atom, Failure> {
    use ast::ObjectFilterZoneChangeHistoryEvent as Event;
    let ast::ObjectFilterZoneChangeHistory {
        event,
        from,
        to,
        controller_at_move,
        during: ast::LitThisTurn::ThisTurn,
        negated,
    } = history;
    let unsupported = |why: &str| operand("describe", format!("zone_change_history:{why}"));
    match (event, graveyard) {
        (Event::Enters, None) => {
            if from.is_some()
                || to.as_deref().is_some_and(|zone| {
                    zone.zone != ast::Zone::Battlefield
                        || zone.position.is_some()
                        || zone.depth.is_some()
                        || zone.owner.is_some()
                })
            {
                return Err(unsupported("route"));
            }
        }
        // The candidate sits in its owner's graveyard (CR 404.1), so a
        // printed destination owner must be the set's own.
        (Event::Dies | Event::PutIntoZone, Some(set)) => {
            let (from, _) = crate::compose::burial(history)
                .filter(|(_, owner)| owner.is_none() || *owner == set.owner.as_deref())
                .ok_or_else(|| unsupported("route"))?;
            if controller_at_move.is_some() {
                return Err(unsupported("controller_at_move"));
            }
            return Ok(Atom::history(kir::HistoryQuery {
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
            }));
        }
        (Event::Enters, Some(_)) => return Err(unsupported("route")),
        (Event::Dies | Event::PutIntoZone, None) => return Err(unsupported("departure")),
    }
    if controller_at_move.is_some() {
        return Err(unsupported("controller_at_move"));
    }
    // "that didn't enter this turn": the same read finds no entry.
    Ok(Atom::entered_this_turn(negated.is_none()))
}

/// CR 509.1g–h, 601.2c, 608.2b: read the committed pair in either role;
/// with no counterpart, CR 400.7, 508.1, 509.1: whether the candidate itself
/// attacked or blocked this turn.
pub(super) fn declared(
    history: &ast::ObjectFilterCombatHistory,
    at: &mut dyn Place,
) -> Result<Atom, Failure> {
    use ast::{
        ObjectFilterCombatHistory as History, PlayerFilterDamageHistoryWindowDuringDuring as During,
    };
    use kir::{
        HistoryAggregate, HistoryCombatRole, HistoryEvent, HistoryPlayer, HistoryQuery,
        HistoryWindow,
    };

    let unsupported = |why: &str| operand("describe", format!("combat_history:{why}"));
    let mut never = false;
    let (role, during, counterpart) = match history {
        History::Blocked(clause) => {
            let ast::ObjectFilterCombatHistoryBlocked { during, attacker } = clause.as_ref();
            (HistoryCombatRole::Blocker, *during, attacker.as_deref())
        }
        History::WasBlocked(clause) => {
            let ast::ObjectFilterCombatHistoryWasBlocked { during, blocker } = clause.as_ref();
            // A "was blocked" with no blocker reads the block, not a
            // declaration of the candidate.
            let Some(blocker) = blocker.as_deref() else {
                return Err(unsupported("unproved_block_relation"));
            };
            (HistoryCombatRole::Attacker, *during, Some(blocker))
        }
        History::Attacked(clause) => {
            let ast::ObjectFilterCombatHistoryAttacked { during, negated } = clause.as_ref();
            never = negated.is_some();
            (HistoryCombatRole::Attacker, *during, None)
        }
    };
    let window = match during {
        During::ThisTurn => HistoryWindow::Turn,
        During::ThisCombat if counterpart.is_some() => HistoryWindow::Combat,
        During::ThisCombat => return Err(unsupported("this_combat")),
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
    let ast::ObjectRef::Filter(counterpart) = counterpart else {
        return Err(unsupported("unproved_block_relation"));
    };
    let ast::ObjectRefFilter {
        filter,
        count,
        up_to,
        group_constraints,
        random,
    } = counterpart.as_ref();
    if fixed_count(count) != Some(1)
        || up_to.is_some()
        || group_constraints.is_some()
        || random.is_some()
    {
        return Err(unsupported("unproved_block_relation"));
    }
    Ok(declaration(Some(describe(filter, Thing::Permanent, at)?)))
}
