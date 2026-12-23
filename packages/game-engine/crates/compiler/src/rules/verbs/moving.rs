//! The four questions of every move (CR 400.3, 400.7): whose cards, which
//! cards, from where, and how they arrive. Every verb that moves cards asks
//! them here, so one text means one thing wherever it is printed.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner as Owner;
use ast::ObjectFilterZoneChangeHistoryFromZoneRefPosition as Position;

/// CR 401.1, 404.1, 608.2c: the player or players a printed zone owner
/// names. `resolved` is the account's answer to "that player's" or "their".
pub(super) fn whose(
    cx: &mut StepCx<'_>,
    owner: Option<&Owner>,
    resolved: Option<crate::references::Resolved>,
) -> Result<Option<PlayerExpr>, Failure> {
    Ok(Some(match owner {
        Some(Owner::Your) => PlayerExpr::you(cx.context),
        Some(Owner::EachPlayer | Owner::AllPlayers) => PlayerExpr::EachPlayer,
        Some(Owner::EachOpponent | Owner::AllOpponents) => PlayerExpr::opponents(cx.context),
        Some(Owner::PlayerRef(player)) => pilot_player(cx, player)?,
        Some(Owner::ThatPlayer | Owner::Their) if let Some(player) = resolved => {
            referent::answer(cx, &player)?
        }
        _ => return Ok(None),
    }))
}

/// CR 404.1, 406.2, 608.2f: every card of the graveyards `of` owns.
pub(super) fn whole_graveyard(of: PlayerExpr) -> SetExpr {
    let (zone, filter) = match of {
        PlayerExpr::EachPlayer => (kir::ZoneExpr::Graveyards, Pred::default()),
        of if of.is_opponents_of_you() => (
            kir::ZoneExpr::Graveyards,
            Pred(vec![Atom::OwnedBy { player: of }]),
        ),
        of => (kir::ZoneExpr::Graveyard { of }, Pred::default()),
    };
    SetExpr::Matching { zone, filter }
}

/// Which objects a move acts on, once no zone or earlier look supplied
/// them: the card the event's object became (CR 400.7e), the source (CR
/// 700.7: a source that left through its trigger is the event object), its
/// host, what a pronoun names, or a target or choice.
pub(super) fn which(
    cx: &mut StepCx<'_>,
    what: &ast::ObjectRef,
    to: &Destination,
    requirement: TargetRequirement,
) -> Result<SetExpr, Failure> {
    if let Some(object) = referent::successor(cx, what, to)? {
        return Ok(SetExpr::One { object });
    }
    if crate::references::names_source(what) && cx.context != Context::Spell {
        return Ok(SetExpr::source());
    }
    if let Some(object) = attached_host(cx, what, TargetRequirement::Permanent)? {
        return Ok(SetExpr::One { object });
    }
    if let Some(what) = referent::pronoun(cx, what)? {
        return Ok(what);
    }
    zoned_target(cx, what, requirement)
}

/// CR 400.3, 401.4, 401.7: the hand, graveyard or library place `to` prints,
/// when its owner word `names` the cards' owner. `None` for any other zone,
/// and for an order no place takes.
pub(super) fn place(
    to: &ast::ZoneRef,
    order: Option<ast::EffectMoveZoneOrder>,
    names: impl Fn(&Owner) -> bool,
) -> Option<Destination> {
    use ast::EffectMoveZoneOrder as Order;
    let ast::ZoneRef {
        zone,
        position,
        depth,
        owner: Some(owner),
    } = to
    else {
        return None;
    };
    if !names(owner) {
        return None;
    }
    Some(match (zone, position, depth, order) {
        (ast::Zone::Hand, None, None, None) => Destination::OwnerHand,
        (ast::Zone::Graveyard, None, None, None) => Destination::OwnerGraveyard,
        (ast::Zone::Library, Some(Position::Top), None, None | Some(Order::Any)) => {
            Destination::OwnerLibraryTop
        }
        (ast::Zone::Library, Some(Position::Top), Some(depth), None) => {
            Destination::OwnerLibraryNth {
                depth: u32::try_from(*depth).ok().filter(|depth| *depth > 1)?,
            }
        }
        (ast::Zone::Library, Some(Position::Bottom), None, None | Some(Order::Any)) => {
            Destination::OwnerLibraryBottom
        }
        (ast::Zone::Library, Some(Position::Bottom), None, Some(Order::Random)) => {
            Destination::OwnerLibraryBottomRandom
        }
        _ => return None,
    })
}

/// CR 110.2a, 508.4: how cards enter the battlefield under `controller`.
pub(super) fn entry(
    controller: PlayerExpr,
    tapped: bool,
    attacking: Option<kir::AttackEntry>,
) -> Destination {
    Destination::Battlefield {
        face: kir::EntryFace::Front,
        controller,
        tapped,
        counters: vec![],
        attacking,
    }
}

/// CR 122.6, 508.4, 712.11: the printed entry modifiers, over [`entry`].
pub(super) fn arrival(
    cx: &mut StepCx<'_>,
    controller: PlayerExpr,
    tapped: bool,
    modifiers: Option<&ast::BattlefieldEntryModifiers>,
) -> Result<Destination, Failure> {
    let (counters, attacking, face) = move_zone::entry_modifiers(cx, modifiers)?;
    Ok(Destination::Battlefield {
        face,
        controller,
        tapped,
        counters,
        attacking,
    })
}

/// CR 113.6m, 400.7: whether a printed zone is your graveyard, or your hand:
/// the zones an ability of a card there moves it from.
pub(super) fn from(zone: &ast::ZoneRef) -> Option<ast::Zone> {
    if crate::compose::costs::your_graveyard(zone) {
        Some(ast::Zone::Graveyard)
    } else if crate::compose::costs::your_hand(zone) {
        Some(ast::Zone::Hand)
    } else {
        None
    }
}
