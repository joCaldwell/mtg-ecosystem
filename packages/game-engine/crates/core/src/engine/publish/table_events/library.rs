//! Library ends, shuffles and tap status for the table log. Pinned
//! Comprehensive Rules 2026-11-06:
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;

/// CR 401.4: the end a card put into a library went to, proven by the
/// event that put it there. A plain move lands at the bottom
/// (`events/occurrence.rs`), a top move on top, a numbered place is neither end. A replacement
/// that sent it there proves neither; a later shuffle clears it in `finish_batch`.
pub(super) fn position(proposed: &ProposedEvent, m: &MoveOutcome) -> Option<LibraryEnd> {
    if m.redirect.is_some() || !matches!(m.destination, Zone::Library { .. }) {
        return None;
    }
    match proposed {
        ProposedEvent::PutInOwnerLibrary { depth: 1, .. } => Some(LibraryEnd::Top),
        ProposedEvent::Move {
            destination: Zone::Library { .. },
            ..
        } => Some(LibraryEnd::Bottom),
        _ => None,
    }
}

/// CR 701.24a: a shuffle of a library in the same batch hides where the
/// cards moved into it went.
pub(super) fn unproven_after_shuffle(batch: &mut [Queued]) {
    let shuffled: Vec<_> = batch
        .iter()
        .filter_map(|queued| match queued.beat {
            Beat::Shuffled(player) => Some(player),
            _ => None,
        })
        .collect();
    for queued in batch {
        if let Beat::Move(_, Zone::Library { owner }, .., position) = &mut queued.beat
            && shuffled.contains(owner)
        {
            *position = None;
        }
    }
}

/// One occurrence's library placement, shuffle and tap beats.
pub(super) fn beats(
    before: &RulesTxn,
    cause: &BatchCause,
    facts: &OccurrenceResult,
    members: &[Actual],
) -> Vec<Beat> {
    let mut beats: Vec<_> = placement(before, facts).into_iter().collect();
    if let Some(LibraryChange {
        shuffles: Some(_), ..
    }) = &facts.actual.library
        && let Some(player) = facts.actual.player
    {
        beats.push(Beat::Shuffled(player));
    }
    if !untap_silent(cause, &facts.proposed) {
        for status in [true, false] {
            let objects: Vec<_> = members
                .iter()
                .filter_map(|member| match member.facet(FacetKind::TapStatus) {
                    Some(Facet::TapStatus { object, tapped, .. }) if *tapped == status => {
                        Some(*object)
                    }
                    _ => None,
                })
                .collect();
            if !objects.is_empty() {
                beats.push(Beat::Tap(objects, status));
            }
        }
    }
    beats
}

/// CR 401.4: cards already in a library put on one end, from a placement
/// or a scry's bottom (701.22a). Each seat gets the oracle ids, sorted, of
/// only the cards it was already shown, never the order they went in.
fn placement(before: &RulesTxn, facts: &OccurrenceResult) -> Option<Beat> {
    let change = facts.actual.library.as_ref()?;
    let (owner, end, cards) = match (&facts.proposed, &change.placed) {
        (ProposedEvent::PlaceInLibrary { owner, .. }, Some(placed)) => {
            (*owner, placed.end, &placed.cards)
        }
        (ProposedEvent::PartitionLibraryTop { player, .. }, None) if !change.bottom.is_empty() => {
            (*player, LibraryEnd::Bottom, &change.bottom)
        }
        _ => return None,
    };
    let names = std::array::from_fn(|seat| {
        let seat = PlayerId(seat as u8);
        let mut names: Vec<_> = cards
            .iter()
            .filter(|&&id| shown(before, seat, id))
            .filter_map(|id| Some(before.card_definition(id.card).ok()?.oracle_id.clone()))
            .collect();
        names.sort();
        names
    });
    let count = u32::try_from(cards.len()).unwrap_or(u32::MAX);
    Some(Beat::Placed(owner, end, count, Box::new(names)))
}

/// CR 701.20a, 701.20e: a library card this seat sees now (an inspection,
/// its own scry or search, a visible top), or one revealed to it or looked
/// at by it that it still knows in place.
fn shown(before: &RulesTxn, seat: PlayerId, id: ObjectId) -> bool {
    let known = &before.state.knowledge.visibility[seat.0 as usize];
    known.public_tucked_cards.contains(&id)
        || known.looked_library.contains(&id)
        || before
            .current(id)
            .is_ok_and(|object| before.visible_to(seat, object))
}

/// CR 502.3, 508.1f, 605.3a: the untap step, the taps of an attack
/// declaration and a mana ability's own {T} are not logged.
fn untap_silent(cause: &BatchCause, proposed: &ProposedEvent) -> bool {
    match (cause, proposed) {
        (BatchCause::UntapStep, _) | (_, ProposedEvent::DeclareAttackers { .. }) => true,
        (BatchCause::ManaActivation { source, .. }, ProposedEvent::Tap { object }) => {
            object == source
        }
        _ => false,
    }
}
