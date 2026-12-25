//! Admission checks for zone-change, cast, land-play, discard, and mill events.
use crate::kir::{Atom, HistoryZone, KirError, Pred, Ref};

use super::EventPattern;
use super::check::{event_players, mentions};

pub(super) fn check_shape(pattern: &EventPattern) -> Result<(), KirError> {
    match pattern {
        EventPattern::Enters {
            from: Some(_),
            created: true,
            ..
        } => {
            return Err(KirError::Scope("created entry with an origin zone".into()));
        }
        EventPattern::Enters {
            object,
            from: Some(zone),
            ..
        } => {
            if !zone.is_entry_origin() {
                return Err(KirError::Unaudited("entry origin".into()));
            }
            if mentions(object, Ref::AttachedTo) {
                return Err(KirError::Unaudited(
                    "entry origin on an attachment host".into(),
                ));
            }
        }
        // CR 601.2a, 305.4: one zone match, or its negation.
        EventPattern::Cast {
            from: Some(_),
            not_from: Some(_),
            ..
        }
        | EventPattern::LandPlayed {
            from: Some(_),
            not_from: Some(_),
            ..
        }
        | EventPattern::Moves {
            from: Some(_),
            not_from: Some(_),
            ..
        } => {
            return Err(KirError::Scope("competing cast-origin zones".into()));
        }
        // CR 406.3: what is put into exile is asked only whose card it is.
        EventPattern::Moves {
            object,
            not_from: None,
            to: Some(HistoryZone::Exile),
            ..
        } if object.asks_nontoken()
            && (object.0.iter()).all(|atom| {
                matches!(
                    atom.stripped(),
                    Atom::Token
                        | Atom::OwnedBy { .. }
                        | Atom::IsNot {
                            object: Ref::Source
                        }
                )
            }) => {}
        // CR 113.6k: a card's own ability, from the graveyard it reached.
        EventPattern::Moves {
            object,
            from,
            not_from: None,
            to: Some(to),
        } if *object == Pred::source()
            && to.is_graveyard()
            && matches!(from, None | Some(HistoryZone::Library)) => {}
        EventPattern::Discards {
            cause: Some(cause), ..
        } if !event_players(cause) => {
            return Err(KirError::Unaudited("discard cause".into()));
        }
        // CR 400.2, 603.6c: read a public graveyard. Without any origin
        // restriction even a dying token could reach it (CR 111.7).
        EventPattern::Moves {
            object,
            from,
            not_from,
            to,
        } if *from == Some(HistoryZone::Battlefield)
            || not_from.is_some_and(|zone| zone != HistoryZone::Battlefield)
            || (from.is_none() && not_from.is_none() && !object.asks_nontoken())
            || !from.is_some_and(HistoryZone::is_graveyard)
                && !to.is_some_and(HistoryZone::is_graveyard)
            || to.is_some_and(|to| !to.is_graveyard()) =>
        {
            return Err(KirError::Unaudited("moves zones".into()));
        }
        // CR 603.6c, 700.4: a leave into exile or a hand; a death is `Dies`,
        // and "without dying" names no destination.
        EventPattern::LeavesBattlefield {
            to: Some(to),
            without_dying,
            ..
        } if !matches!(
            to,
            HistoryZone::Exile | HistoryZone::Hand | HistoryZone::OwnHand
        ) || *without_dying =>
        {
            return Err(KirError::Unaudited("leave destination".into()));
        }
        _ => {}
    }
    Ok(())
}

pub(super) fn check_cast_identity(pattern: &EventPattern, object: &Pred) -> Result<(), KirError> {
    // CR 601.2i: a spell is never this permanent or its host.
    if matches!(
        pattern,
        EventPattern::Cast { .. } | EventPattern::Copy { .. } | EventPattern::ManaSpent { .. }
    ) && !pattern.casts_source()
        && (mentions(object, Ref::Source) || mentions(object, Ref::AttachedTo))
    {
        return Err(KirError::Unaudited("cast event identity".into()));
    }
    Ok(())
}

