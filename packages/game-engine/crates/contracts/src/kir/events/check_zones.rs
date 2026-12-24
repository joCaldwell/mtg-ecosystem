//! Admission checks for zone-change, cast, land-play, discard, and mill events.
use crate::kir::{Atom, HistoryZone, KirError, Pred, Ref};

use super::EventPattern;
use super::check::{ObjectReads, any_atom, event_players, event_pred, mentions};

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
        } if object.0.contains(&Atom::NotToken)
            && (object.0.iter()).all(|atom| {
                matches!(
                    atom,
                    Atom::NotToken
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
            || (from.is_none() && not_from.is_none() && !object.0.contains(&Atom::NotToken))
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

pub(super) fn check_cast_target(pattern: &EventPattern) -> Result<(), KirError> {
    // CR 601.2c: a cast spell's targeted permanent is read as the spell
    // becomes cast; "this permanent" is `targets_source`.
    if let EventPattern::Cast { target, .. } = pattern
        && !target.is_empty()
    {
        event_pred(target, 0, ObjectReads::default())?;
        if mentions(target, Ref::Source) || mentions(target, Ref::AttachedTo) {
            return Err(KirError::Unaudited("cast target identity".into()));
        }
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

pub(super) fn check_card_atoms(pattern: &EventPattern, object: &Pred) -> Result<(), KirError> {
    // CR 701.9a, 109.1: a discarded card in a graveyard or exile has
    // printed characteristics only. Moves also check card identity
    // and graveyard ownership. The source is the discarded card only
    // for "when you discard this card",
    // which functions from the graveyard (CR 702.29c); otherwise only
    // "another" names the source.
    if (matches!(pattern, EventPattern::Discards { .. }) && *object != Pred::source()
        || matches!(
            pattern,
            EventPattern::Moves { .. } | EventPattern::Mills { .. }
        ) && !pattern.puts_source_card())
        && any_atom(object, &|a| {
            if matches!(pattern, EventPattern::Moves { .. })
                && matches!(a, Atom::NotToken | Atom::OwnedBy { .. })
            {
                return false;
            }
            !matches!(
                a,
                Atom::Type { .. }
                    | Atom::NotType { .. }
                    | Atom::AnyType { .. }
                    | Atom::Subtype { .. }
                    | Atom::NotSubtype { .. }
                    | Atom::Color { .. }
                    | Atom::NotColor { .. }
                    | Atom::Legendary
                    | Atom::NotLegendary
                    | Atom::Basic
                    | Atom::NotBasic
                    | Atom::Snow
                    | Atom::ManaCostX {}
                    | Atom::ManaValue { .. }
                    | Atom::AnyOf { .. }
                    | Atom::IsNot {
                        object: Ref::Source
                    }
            )
        })
    {
        // A moved card is never "this card" (only "another" names it).
        return Err(KirError::Unaudited(
            if matches!(
                pattern,
                EventPattern::Moves { .. } | EventPattern::Mills { .. }
            ) {
                "moved card atom"
            } else {
                "discarded card atom"
            }
            .into(),
        ));
    }
    Ok(())
}
