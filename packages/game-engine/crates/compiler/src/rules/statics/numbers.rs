//! CR 604.1, 611.3a: the numbers and sets a static ability reads. What each
//! place can read of them is the table's (`kir::Amount::row`).
use super::*;
use ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner as Owner;

/// CR 400.2, 401.3, 402.3, 404.2: the permanents or cards a static ability
/// counts. How many cards a hand or library has is public, which ones is not.
/// "Your" is the source's controller's, or its owner's outside the
/// battlefield and the stack (CR 109.4-109.5).
pub(super) fn counted_set(
    filter: &ast::ObjectFilter,
    controller: Option<PlayerExpr>,
) -> Result<SetExpr, Failure> {
    // Another object is read from the printed node, not from a copy.
    let related = relations(filter, standing_object).map_err(|_| gap("count:relation"))?;
    let mut terms = filter.clone();
    take_relations(&mut terms);
    let zone = match terms.zone.take().as_deref() {
        None
        | Some(ast::ZoneRef {
            zone: ast::Zone::Battlefield,
            depth: None,
            position: None,
            owner: None,
        }) => ZoneExpr::Battlefield,
        Some(ast::ZoneRef {
            zone: zone @ (ast::Zone::Graveyard | ast::Zone::Hand | ast::Zone::Library),
            depth: None,
            position: None,
            owner,
        }) => {
            let you = PlayerExpr::static_controller();
            let of = match owner.as_deref() {
                Some(Owner::Your) => you,
                Some(Owner::AllOpponents | Owner::EachOpponent) => PlayerExpr::opponents_of(you),
                Some(Owner::AllPlayers | Owner::EachPlayer | Owner::Any) => PlayerExpr::EachPlayer,
                None if *zone == ast::Zone::Graveyard => PlayerExpr::EachPlayer,
                _ => return Err(gap("count:zone-owner")),
            };
            match zone {
                ast::Zone::Hand => ZoneExpr::Hand { of },
                ast::Zone::Library => ZoneExpr::Library { of },
                _ if of == PlayerExpr::EachPlayer => ZoneExpr::Graveyards,
                _ => ZoneExpr::Graveyard { of },
            }
        }
        Some(_) => return Err(gap("count:zone")),
    };
    // CR 110.4a: off the battlefield "permanent" is a card's type.
    let mut permanent = None;
    if zone != ZoneExpr::Battlefield {
        if terms.cls == Some(ast::ObjectFilterCls::Card) {
            terms.cls = None;
        }
        permanent = terms.permanent.take().map(|_| Atom::permanent_card());
        if controller.is_some() {
            return Err(gap("count:control-zone"));
        }
        // A quoted static's source is its holder, which no count binds.
        if !related.is_empty() {
            return Err(gap("count:relation"));
        }
    } else if !related.is_empty() && crate::references::in_quoted() {
        return Err(gap("count:relation"));
    }
    let terms = crate::references::copied(filter, terms);
    let mut filter = static_filter(&terms)?;
    filter.0.extend(permanent);
    if zone.hidden() && !filter.0.is_empty() {
        return Err(gap("count:hidden-cards"));
    }
    filter
        .0
        .extend(controller.map(|player| Atom::ControlledBy { player }));
    filter.0.extend(related);
    Ok(SetExpr::Matching { zone, filter })
}

/// A static ability's place: its source as it stands.
struct Standing;

impl crate::operands::Place for Standing {
    fn you(&self) -> PlayerExpr {
        PlayerExpr::static_controller()
    }
    // A static ability's own allocator: no enclosing binder.
    fn member(&self) -> u32 {
        0
    }
    fn object(&mut self, what: &ast::ObjectRef) -> Result<kir::Ref, Failure> {
        standing_object(what)
    }
    fn player(&mut self, who: &ast::PlayerRef) -> Result<PlayerExpr, Failure> {
        player(who)
    }
    fn count(&mut self, of: &ast::ObjectFilter) -> Result<Amount, Failure> {
        Ok(match crate::compose::moves_this_turn(of)? {
            Some(moves) => moves,
            None => Amount::Count {
                set: counted_set(of, None)?,
            },
        })
    }
}

/// A number a static ability reads.
pub(in crate::rules) fn number(value: &ast::Amount) -> Result<Amount, Failure> {
    crate::operands::lower_number(&mut Standing, value)
}
