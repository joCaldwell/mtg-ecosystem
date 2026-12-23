//! Zone-change history conditions, departure checks, and move-route counts.

use mtg_contracts::kir::{
    self, HistoryEvent, HistoryPlayer, HistoryQuery, HistoryWindow, HistoryZone,
};

use super::{Check, actor, count_occurrences};
use crate::ast;
use crate::compose::Failure;

pub(super) fn zone_change(
    clause: &ast::ConditionZoneChangeHistory,
    member: Option<HistoryPlayer>,
    reject: &dyn Fn(&str) -> Failure,
) -> Result<Option<Check>, Failure> {
    use ast::PlayerFilterZoneChangeHistoryDuring as During;
    let ast::ConditionZoneChangeHistory {
        event,
        subject,
        from,
        to,
        controller_at_move,
        during,
    } = clause;
    let ast::PlayerFilterZoneChangeHistorySubject::Filter(subject) = subject.as_ref() else {
        // The source-entry measure handles the existing singular source form.
        return Ok(None);
    };
    let reject = |detail: &str| reject(&format!("zone_change_history:{detail}"));
    let window = match during {
        During::ThisTurn => HistoryWindow::Turn,
        During::LastTurn => HistoryWindow::PreviousTurn,
        During::ThisCombat => return Err(reject("window")),
    };
    // CR 608.2h: a player filter's member is the controller at each move.
    let player = match (controller_at_move, member) {
        (None, None) => HistoryPlayer::Any,
        (None, Some(member)) => member,
        (Some(who), None) => actor(who).ok_or_else(|| reject("controller_at_move"))?,
        (Some(_), Some(_)) => return Err(reject("controller_at_move")),
    };
    let route =
        move_route(*event, from.as_deref(), to.as_deref()).ok_or_else(|| reject("route"))?;
    let query = move_count(window, route, &subject.filter, player, &reject)?;
    count_occurrences(
        query,
        &subject.comparison,
        controller_at_move.is_some() && player != HistoryPlayer::Controller,
        &reject,
    )
    .map(Some)
}

/// CR 603.6a, 603.10a, 608.2h: the recorded moves along `route` of objects
/// matching `object` as they entered or last existed, under `player` then.
fn move_count(
    window: HistoryWindow,
    (from, to): (HistoryZone, HistoryZone),
    object: &ast::ObjectFilter,
    player: HistoryPlayer,
    reject: &dyn Fn(&str) -> Failure,
) -> Result<HistoryQuery, Failure> {
    let object = crate::operands::lower_event_filter(object)?;
    let event = HistoryEvent::Move {
        from,
        to,
        object,
        candidate: false,
    };
    let query = HistoryQuery::count(window, event, player);
    query.check().map_err(|error| reject(&error.to_string()))?;
    Ok(query)
}

/// CR 700.4: "dies", or "put into a graveyard from the battlefield": a
/// move from the battlefield to a graveyard. A printed destination owner
/// must be `owner`.
pub(crate) fn departure(
    history: &ast::ObjectFilterZoneChangeHistory,
    owner: Option<&ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner>,
) -> bool {
    use ast::ObjectFilterZoneChangeHistoryEvent as Event;
    let ast::ObjectFilterZoneChangeHistory {
        event,
        from,
        to,
        controller_at_move: _,
        during: ast::LitThisTurn::ThisTurn,
        negated: None,
    } = history
    else {
        return false;
    };
    let from_battlefield = matches!(
        from.as_deref(),
        Some(ast::ObjectFilterZoneChangeHistoryFrom::ZoneRef(zone))
            if zone.zone == ast::Zone::Battlefield
                && zone.position.is_none()
                && zone.depth.is_none()
                && zone.owner.is_none()
    );
    let to_graveyard = match to.as_deref() {
        None => *event == Event::Dies,
        Some(zone) => {
            zone.zone == ast::Zone::Graveyard
                && zone.position.is_none()
                && zone.depth.is_none()
                && (zone.owner.is_none() || zone.owner.as_deref() == owner)
        }
    };
    matches!(event, Event::Dies | Event::PutIntoZone) && from_battlefield && to_graveyard
}

/// CR 608.2h-i, 700.4: "the number of [creatures] that died [under your
/// control] this turn", or that "you had enter": one count of recorded moves
/// read as the step is performed. `Ok(None)`: the filter counts no moves, as
/// "creatures you control that entered this turn" counts the board.
pub(crate) fn moves_this_turn(filter: &ast::ObjectFilter) -> Result<Option<kir::Amount>, Failure> {
    use ast::ObjectFilterZoneChangeHistoryEvent as Event;
    let Some(history) = filter.zone_change_history.as_deref() else {
        return Ok(None);
    };
    let arrival = history.event == Event::Enters;
    if filter.zone.is_some() || arrival && history.controller_at_move.is_none() {
        return Ok(None);
    }
    let reject = |detail: &str| {
        crate::operands::operand("amount", format!("count:zone_change_history:{detail}"))
    };
    let any_owner = ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner::Any;
    let route = match history {
        ast::ObjectFilterZoneChangeHistory {
            negated: Some(_), ..
        } => None,
        history if arrival => move_route(
            ast::PlayerFilterZoneChangeHistoryEvent::Enters,
            history.from.as_deref(),
            history.to.as_deref(),
        ),
        history => departure(history, Some(&any_owner))
            .then_some((HistoryZone::Battlefield, HistoryZone::Graveyard)),
    }
    .ok_or_else(|| reject("route"))?;
    let ast::LitThisTurn::ThisTurn = history.during;
    // CR 608.2h: "under your control" names the controller at each move.
    let player = match history.controller_at_move.as_deref() {
        None => HistoryPlayer::Any,
        Some(ast::PlayerRef::You(_)) => HistoryPlayer::Controller,
        Some(_) => return Err(reject("controller_at_move")),
    };
    let mut object = filter.clone();
    object.zone_change_history = None;
    let query = move_count(HistoryWindow::Turn, route, &object, player, &reject)?;
    Ok(Some(query.amount()))
}

// CR 603.6a, 603.10a, 700.4: an arrival reads the new permanent and a
// departure reads it just before leaving. The event word may fix a zone.
fn move_route(
    event: ast::PlayerFilterZoneChangeHistoryEvent,
    from: Option<&ast::ObjectFilterZoneChangeHistoryFrom>,
    to: Option<&ast::ZoneRef>,
) -> Option<(HistoryZone, HistoryZone)> {
    use HistoryZone::{Any, Battlefield, Graveyard};
    use ast::ObjectFilterZoneChangeHistoryFrom as From;
    use ast::PlayerFilterZoneChangeHistoryEvent::*;
    let from = match from {
        None => None,
        Some(From::ZoneRef(zone)) => Some(move_zone(
            zone.zone,
            zone.position,
            zone.depth,
            zone.owner.as_deref(),
        )?),
        // An explicit origin must name a zone. An unqualified arrival also
        // sees tokens, which enter without coming from another zone.
        Some(From::Anywhere) => return None,
    };
    let to = match to {
        None => None,
        Some(zone) => Some(move_zone(
            zone.zone,
            zone.position,
            zone.depth,
            zone.owner.as_deref(),
        )?),
    };
    let fixed = |printed: Option<HistoryZone>, implied| {
        printed
            .is_none_or(|zone| zone == implied)
            .then_some(implied)
    };
    Some(match event {
        Enters => (from.unwrap_or(Any), fixed(to, Battlefield)?),
        Dies => (fixed(from, Battlefield)?, fixed(to, Graveyard)?),
        LeavesBattlefield => (fixed(from, Battlefield)?, to.unwrap_or(Any)),
        LeavesZone => (from?, to.unwrap_or(Any)),
        PutIntoZone => (from.unwrap_or(Any), to?),
    })
}

fn move_zone(
    zone: ast::Zone,
    position: Option<ast::ObjectFilterZoneChangeHistoryFromZoneRefPosition>,
    depth: Option<i64>,
    owner: Option<&ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner>,
) -> Option<HistoryZone> {
    use ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner as Owner;
    if position.is_some() || depth.is_some() || !matches!(owner, None | Some(Owner::Any)) {
        return None;
    }
    Some(match zone {
        ast::Zone::Battlefield => HistoryZone::Battlefield,
        ast::Zone::Hand => HistoryZone::Hand,
        ast::Zone::Graveyard => HistoryZone::Graveyard,
        ast::Zone::Exile => HistoryZone::Exile,
        ast::Zone::Command => HistoryZone::Command,
        ast::Zone::Library | ast::Zone::Stack => return None,
    })
}
