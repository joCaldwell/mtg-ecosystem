//! Zone-change history conditions, departure checks, and move-route counts.

use crate::operands::{Printed, Thing};
use mtg_contracts::kir::{
    self, HistoryEvent, HistoryPlayer, HistoryQuery, HistoryWindow, HistoryZone,
};

use super::{Check, one_player, count_occurrences};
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
    if member.is_none()
        && let Some((event, player)) = graveyard_cards(clause, &subject.filter)?
    {
        let query = HistoryQuery::count(window, event, player);
        (query.check()).map_err(|error| reject(&error.to_string()))?;
        return count_occurrences(query, &subject.comparison, false, &reject).map(Some);
    }
    // CR 608.2h: a player filter's member is the controller at each move.
    let player = match (controller_at_move, member) {
        (None, None) => HistoryPlayer::Any,
        (None, Some(member)) => member,
        (Some(who), None) => one_player(who).ok_or_else(|| reject("controller_at_move"))?,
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
    let object = Printed::event().describe(object, Thing::Permanent)?;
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

/// CR 404.1, 700.4: "dies", or "put into a graveyard" from somewhere: the zone
/// it came from, and whose graveyard, if one is named.
pub(crate) fn burial(
    history: &ast::ObjectFilterZoneChangeHistory,
) -> Option<(
    HistoryZone,
    Option<&ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner>,
)> {
    use ast::ObjectFilterZoneChangeHistoryEvent as Event;
    use ast::ObjectFilterZoneChangeHistoryFrom as From;
    let ast::ObjectFilterZoneChangeHistory {
        event,
        from,
        to,
        controller_at_move: _,
        during: ast::LitThisTurn::ThisTurn,
        negated: None,
    } = history
    else {
        return None;
    };
    let from = match from.as_deref() {
        Some(From::ZoneRef(zone)) => card_origin(&origin(zone))?,
        Some(From::Anywhere) => HistoryZone::Any,
        None if *event == Event::Dies => HistoryZone::Battlefield,
        None => return None,
    };
    let owner = match to.as_deref() {
        None if *event == Event::Dies => None,
        Some(zone) if zone.zone == ast::Zone::Graveyard => graveyard_owner(zone)?,
        _ => return None,
    };
    let dies = matches!(event, Event::Dies | Event::PutIntoZone)
        && (*event == Event::PutIntoZone || from == HistoryZone::Battlefield);
    dies.then_some((from, owner))
}

/// The zone something is said to have come from.
fn origin(zone: &ast::ObjectFilterZoneChangeHistoryFromZoneRef) -> ast::ZoneRef {
    ast::ZoneRef {
        zone: zone.zone,
        position: zone.position,
        depth: zone.depth,
        owner: zone.owner.clone(),
    }
}

/// CR 404.1: where a card put into a graveyard came from. A card in a library
/// or hand has the owner of the graveyard it goes to.
fn card_origin(zone: &ast::ZoneRef) -> Option<HistoryZone> {
    use ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner as Owner;
    if zone.zone == ast::Zone::Library
        && zone.position.is_none()
        && zone.depth.is_none()
        && matches!(
            zone.owner.as_deref(),
            None | Some(Owner::Any | Owner::Their | Owner::ItsOwner)
        )
    {
        return Some(HistoryZone::Library);
    }
    move_zone(zone.zone, zone.position, zone.depth, zone.owner.as_deref())
}

/// The player a whole graveyard is said to be of; `Some(None)` for anyone's.
fn graveyard_owner(
    zone: &ast::ZoneRef,
) -> Option<Option<&ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner>> {
    let whole = zone.position.is_none() && zone.depth.is_none();
    let any = ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner::Any;
    whole.then(|| zone.owner.as_deref().filter(|owner| **owner != any))
}

/// CR 404.1, 700.11: a card put into, or gone from, one player's graveyard.
/// `Ok(None)` where the clause speaks of permanents, tokens among them.
fn graveyard_cards(
    clause: &ast::ConditionZoneChangeHistory,
    subject: &ast::ObjectFilter,
) -> Result<Option<(HistoryEvent, HistoryPlayer)>, Failure> {
    use ast::ObjectFilterZoneChangeHistoryFrom as From;
    use ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner as Owner;
    use ast::PlayerFilterZoneChangeHistoryEvent::{LeavesZone, PutIntoZone};
    if subject.cls != Some(ast::ObjectFilterCls::Card) || clause.controller_at_move.is_some() {
        return Ok(None);
    }
    let graveyard = |zone: &ast::ZoneRef| {
        if zone.zone != ast::Zone::Graveyard {
            return None;
        }
        Some(match graveyard_owner(zone)? {
            None => HistoryPlayer::Any,
            Some(Owner::Your) => HistoryPlayer::Controller,
            Some(Owner::AnOpponent) => HistoryPlayer::Opponents,
            Some(_) => return None,
        })
    };
    let card = || Printed::event().describe(subject, Thing::Card(subject.zone.as_deref()));
    Ok(
        match (clause.event, clause.from.as_deref(), clause.to.as_deref()) {
            (LeavesZone, Some(From::ZoneRef(from)), None) => match graveyard(&origin(from)) {
                Some(player) => Some((HistoryEvent::LeaveGraveyard { card: card()? }, player)),
                None => None,
            },
            (PutIntoZone, from, Some(to)) if let Some(player) = graveyard(to) => {
                let from = match from {
                    None | Some(From::Anywhere) => Some(HistoryZone::Any),
                    Some(From::ZoneRef(from)) => card_origin(&origin(from)),
                };
                let Some(from) = from else { return Ok(None) };
                let event = HistoryEvent::EnterGraveyard {
                    from,
                    card: card()?,
                    candidate: false,
                };
                Some((event, player))
            }
            _ => None,
        },
    )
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
    let route = match history {
        ast::ObjectFilterZoneChangeHistory {
            negated: Some(_), ..
        } => None,
        history if arrival => move_route(
            ast::PlayerFilterZoneChangeHistoryEvent::Enters,
            history.from.as_deref(),
            history.to.as_deref(),
        ),
        history => (burial(history) == Some((HistoryZone::Battlefield, None)))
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
        Some(zone) if let Some(yours) = your_zone(zone) => Some(yours),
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

/// CR 109.5: "your hand" or "your graveyard", as where a permanent went.
fn your_zone(zone: &ast::ZoneRef) -> Option<HistoryZone> {
    use ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner as Owner;
    if zone.position.is_some()
        || zone.depth.is_some()
        || zone.owner.as_deref() != Some(&Owner::Your)
    {
        return None;
    }
    match zone.zone {
        ast::Zone::Hand => Some(HistoryZone::YourHand),
        ast::Zone::Graveyard => Some(HistoryZone::YourGraveyard),
        _ => None,
    }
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
