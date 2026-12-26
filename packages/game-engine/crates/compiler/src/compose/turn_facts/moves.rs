//! Zone-change history conditions, departure checks, and move-route counts.

use crate::operands::{Printed, Thing};
use mtg_contracts::kir::{
    self, HistoryEvent, HistoryPlayer, HistoryQuery, HistoryWindow, HistoryZone,
};

use super::happened;
use crate::ast::{self, HappenedAct as Act};
use crate::compose::Failure;

/// CR 603.6a, 603.10a, 608.2i: how many matching things moved so, each with
/// whoever controlled it at its move.
pub(super) fn moved(
    said: &ast::Happened,
    member: Option<HistoryPlayer>,
    refuse: &dyn Fn(&str) -> Failure,
) -> Result<(HistoryQuery, bool), Failure> {
    happened::only(said, &["what", "under", "from", "to", "comparison"]).map_err(refuse)?;
    let what = happened::described(said.what.as_deref()).ok_or_else(|| refuse("subject"))?;
    let window = match happened::window(said).map_err(refuse)? {
        recent @ (HistoryWindow::Turn | HistoryWindow::PreviousTurn) => recent,
        _ => return Err(refuse("window")),
    };
    if let Some((event, player)) = graveyard_cards(said, what)? {
        return Ok((HistoryQuery::count(window, event, player), false));
    }
    let (player, one) =
        happened::player(said.under.as_deref(), member).ok_or_else(|| refuse("under"))?;
    let query = move_count(
        window,
        route(said).ok_or_else(|| refuse("route"))?,
        what,
        player,
        refuse,
    )?;
    Ok((query, one))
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

/// CR 404.1, 700.4: "dies", or "put into a graveyard" from somewhere this turn:
/// the zone it came from, and whose graveyard, if one is named.
pub(crate) fn burial(said: &ast::Happened) -> Option<(HistoryZone, Option<&ast::ZoneRefOwner>)> {
    use ast::ObjectRelationZoneChangeFrom::{Anywhere, ZoneRef};
    happened::only(said, &["what", "under", "from", "to"]).ok()?;
    if happened::window(said) != Ok(HistoryWindow::Turn) {
        return None;
    }
    match (said.act, said.from.as_deref(), said.to.as_deref()) {
        (Act::Die, None, None) => Some((HistoryZone::Battlefield, None)),
        (Act::PutIntoZone, Some(from), Some(to)) if to.zone == ast::Zone::Graveyard => {
            let from = match from {
                ZoneRef(_) => card_origin(&origin(from)?)?,
                Anywhere => HistoryZone::Any,
            };
            Some((from, graveyard_owner(to)?))
        }
        _ => None,
    }
}

/// The zone something is said to have come from.
pub(super) fn origin(from: &ast::ObjectRelationZoneChangeFrom) -> Option<ast::ZoneRef> {
    match from {
        ast::ObjectRelationZoneChangeFrom::ZoneRef(zone) => Some(ast::ZoneRef {
            zone: zone.zone,
            position: zone.position,
            depth: zone.depth,
            owner: zone.owner.clone(),
        }),
        ast::ObjectRelationZoneChangeFrom::Anywhere => None,
    }
}

/// CR 404.1: where a card put into a graveyard came from. A card in a library
/// or hand has the owner of the graveyard it goes to.
pub(super) fn card_origin(zone: &ast::ZoneRef) -> Option<HistoryZone> {
    use ast::ZoneRefOwner as Owner;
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
fn graveyard_owner(zone: &ast::ZoneRef) -> Option<Option<&ast::ZoneRefOwner>> {
    let whole = zone.position.is_none() && zone.depth.is_none();
    let any = ast::ZoneRefOwner::Any;
    whole.then(|| zone.owner.as_deref().filter(|owner| **owner != any))
}

/// CR 404.1, 700.11: a card put into, or gone from, one player's graveyard.
/// `Ok(None)` where the clause speaks of permanents, tokens among them.
fn graveyard_cards(
    said: &ast::Happened,
    what: &ast::ObjectFilter,
) -> Result<Option<(HistoryEvent, HistoryPlayer)>, Failure> {
    use ast::ObjectRelationZoneChangeFrom::Anywhere;
    use ast::ZoneRefOwner as Owner;
    if what.cls != Some(ast::ObjectFilterCls::Card) || said.under.is_some() {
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
    let card = || Printed::event().describe(what, Thing::Card(what.zone.as_deref()));
    Ok(match (said.act, said.from.as_deref(), said.to.as_deref()) {
        (Act::LeaveZone, Some(from), None) => match origin(from).as_ref().and_then(graveyard) {
            Some(player) => Some((HistoryEvent::LeaveGraveyard { card: card()? }, player)),
            None => None,
        },
        (Act::PutIntoZone, from, Some(to)) if let Some(player) = graveyard(to) => {
            let from = match from {
                None | Some(Anywhere) => Some(HistoryZone::Any),
                Some(from) => origin(from).as_ref().and_then(card_origin),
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
    })
}

/// CR 608.2h-i, 700.4: "the number of [creatures] that died [under your
/// control] this turn", or that "you had enter": one count of recorded moves
/// read as the step is performed. `Ok(None)`: the filter counts no moves, as
/// "creatures you control that entered this turn" counts the board.
pub(crate) fn moves_this_turn(filter: &ast::ObjectFilter) -> Result<Option<kir::Amount>, Failure> {
    // CR 400.3, 700.4: the destination identifies the owner, even for
    // a permanent that died under another player's control.
    if let Some(ast::ObjectRelation::ZoneChange(change)) = filter.relation.as_deref()
        && change.period.is_some()
        && change.who.is_none()
        && change.scope.is_none()
        && change.from.as_deref().and_then(origin).is_some_and(|from| {
            crate::compose::condition::is_zone(&from, ast::Zone::Battlefield, false)
        })
        && crate::compose::condition::is_zone(&change.to, ast::Zone::Graveyard, true)
    {
        let mut object = filter.clone();
        object.relation = None;
        let query = move_count(
            HistoryWindow::Turn,
            (HistoryZone::Battlefield, HistoryZone::YourGraveyard),
            &object,
            HistoryPlayer::Any,
            &|why| crate::operands::operand("amount", why),
        )?;
        return Ok(Some(query.amount()));
    }
    let Some([said]) = filter.happened.as_deref() else {
        return Ok(None);
    };
    let arrival = said.act == Act::Enter;
    let moves = matches!(
        said.act,
        Act::Die | Act::Enter | Act::LeaveBattlefield | Act::LeaveZone | Act::PutIntoZone
    ) && happened::is_candidate(said.what.as_deref());
    if !moves || filter.zone.is_some() || arrival && said.under.is_none() {
        return Ok(None);
    }
    let refuse = |why: &str| crate::operands::operand("amount", happened::refusal(said, why));
    if said.comparison.is_some() {
        return Err(refuse("comparison"));
    }
    if happened::window(said) != Ok(HistoryWindow::Turn) {
        return Err(refuse("window"));
    }
    // A move to a graveyard counts cards or permanents: only "from the
    // battlefield" says which.
    let died = said.act == Act::PutIntoZone;
    if died && burial(said) != Some((HistoryZone::Battlefield, None)) {
        return Err(refuse("route"));
    }
    let route = route(said).ok_or_else(|| refuse("route"))?;
    // CR 608.2h: "under your control" names the controller at each move.
    let (player, one) =
        happened::player(said.under.as_deref(), None).ok_or_else(|| refuse("under"))?;
    if one && player != HistoryPlayer::Controller {
        return Err(refuse("under"));
    }
    let mut object = filter.clone();
    object.happened = None;
    let query = move_count(HistoryWindow::Turn, route, &object, player, &refuse)?;
    Ok(Some(query.amount()))
}

// CR 603.6a, 603.10a, 700.4: an arrival reads the new permanent and a
// departure reads it just before leaving. The act may fix a zone.
fn route(said: &ast::Happened) -> Option<(HistoryZone, HistoryZone)> {
    use HistoryZone::{Any, Battlefield, Graveyard};
    use ast::ObjectRelationZoneChangeFrom as From;
    let from = match said.from.as_deref() {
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
    let to = match said.to.as_deref() {
        None => None,
        Some(zone) if let Some(yours) = your_zone(zone) => Some(yours),
        Some(zone) => Some(move_zone(
            zone.zone,
            zone.position,
            zone.depth,
            zone.owner.as_deref(),
        )?),
    };
    Some(match (said.act, from, to) {
        (Act::Enter, from, None) => (from.unwrap_or(Any), Battlefield),
        (Act::Die, None, None) => (Battlefield, Graveyard),
        (Act::LeaveBattlefield, None, to) => (Battlefield, to.unwrap_or(Any)),
        (Act::LeaveZone, Some(from), to) => (from, to.unwrap_or(Any)),
        (Act::PutIntoZone, from, Some(to)) => (from.unwrap_or(Any), to),
        _ => return None,
    })
}

/// CR 109.5: "your hand" or "your graveyard", as where a permanent went.
fn your_zone(zone: &ast::ZoneRef) -> Option<HistoryZone> {
    use ast::ZoneRefOwner as Owner;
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
    position: Option<ast::ZoneRefPosition>,
    depth: Option<i64>,
    owner: Option<&ast::ZoneRefOwner>,
) -> Option<HistoryZone> {
    use ast::ZoneRefOwner as Owner;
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
