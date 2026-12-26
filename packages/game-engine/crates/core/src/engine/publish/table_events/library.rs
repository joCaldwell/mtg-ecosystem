//! Library ends, shuffles and tap status for the table log. Pinned
//! Comprehensive Rules 2026-11-06:
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use crate::engine::LibraryOrdering;

/// CR 401.4, 401.7: where a card put into a library went.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::engine) enum Place {
    End(LibraryEnd),
    /// Counted from the top, 2 or more.
    Nth(u32),
}

/// CR 401.4: the place a card put into a library went to, proven by the
/// event that put it there. A plain move lands at the bottom, a numbered
/// place counts from the top of the library `before` the event, or is its
/// bottom when too few cards are there (`events/occurrence.rs`). A replacement
/// that sent it there proves none; a later shuffle clears it in `finish_batch`.
pub(super) fn place(before: &RulesTxn, proposed: &ProposedEvent, m: &MoveOutcome) -> Option<Place> {
    let Zone::Library { owner } = m.destination else {
        return None;
    };
    if m.redirect.is_some() {
        return None;
    }
    match *proposed {
        ProposedEvent::PutInOwnerLibrary { depth: 1, .. } => Some(Place::End(LibraryEnd::Top)),
        ProposedEvent::PutInOwnerLibrary { depth, .. } => {
            let held = before.state.rules.libraries.get(&owner).map_or(0, Vec::len);
            let above = usize::try_from(depth.saturating_sub(1)).ok()?;
            Some(if held < above {
                Place::End(LibraryEnd::Bottom)
            } else {
                Place::Nth(depth)
            })
        }
        ProposedEvent::Move {
            destination: Zone::Library { .. },
            ..
        } => Some(Place::End(LibraryEnd::Bottom)),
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
        if let Beat::Move(_, Zone::Library { owner }, .., (place, _)) = &mut queued.beat
            && shuffled.contains(owner)
        {
            *place = None;
        }
    }
}

/// One occurrence's library placement, shuffle and tap beats.
pub(super) fn beats(
    before: &RulesTxn,
    cause: &BatchCause,
    facts: &OccurrenceResult,
    members: &[Actual],
    mover: impl Fn(ObjectId) -> Option<PlayerId>,
) -> Vec<Beat> {
    let mut beats: Vec<_> = placement(before, facts, mover).into_iter().collect();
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
/// or a scry's bottom (701.22a). Knowing a card's old position does not
/// reveal a private selection. Only the owner who arranged the cards
/// gets their order, and only if they can see every card.
fn placement(
    before: &RulesTxn,
    facts: &OccurrenceResult,
    mover: impl Fn(ObjectId) -> Option<PlayerId>,
) -> Option<Beat> {
    let change = facts.actual.library.as_ref()?;
    let (owner, end, cards, arranged) = match (&facts.proposed, &change.placed) {
        (ProposedEvent::PlaceInLibrary { owner, order, .. }, Some(placed)) => {
            let arranged = *order == LibraryOrdering::Owner;
            (*owner, placed.end, &placed.cards, arranged)
        }
        (ProposedEvent::PartitionLibraryTop { player, .. }, None) if !change.bottom.is_empty() => {
            (*player, LibraryEnd::Bottom, &change.bottom, true)
        }
        _ => return None,
    };
    let mut ordered = false;
    let names = before.seating().seats(|seat| {
        // CR 701.20d–e, 701.22a: only the player scrying sees the partition.
        if seat != owner && matches!(facts.proposed, ProposedEvent::PartitionLibraryTop { .. }) {
            return vec![];
        }
        let mut names: Vec<_> = cards
            .iter()
            .filter(|&&id| shown(before, seat, id, cards))
            .filter_map(|id| Some(before.card_definition(id.card).ok()?.oracle_id.clone()))
            .collect();
        if seat == owner && arranged && names.len() > 1 && names.len() == cards.len() {
            ordered = true;
        } else {
            names.sort();
        }
        names
    });
    let count = u32::try_from(cards.len()).unwrap_or(u32::MAX);
    let actor = cards.first().copied().and_then(mover);
    Some(Beat::Placed(
        owner,
        end,
        count,
        Box::new(names),
        ordered,
        actor,
    ))
}

/// CR 701.20a, 701.20e, 701.23a: a search or private selection names
/// cards only to those shown the choice, even with a visible library top.
fn shown(before: &RulesTxn, seat: PlayerId, id: ObjectId, placed: &[ObjectId]) -> bool {
    if before
        .active_kernel_task()
        .is_some_and(|task| task.searches_for(id) || task.private_subset(id, placed))
    {
        return before.inspection_visible(seat, id);
    }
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
