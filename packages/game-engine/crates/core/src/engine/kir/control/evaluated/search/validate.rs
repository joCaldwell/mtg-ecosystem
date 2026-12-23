//! Search visibility queries and snapshot invariant validation.
use mtg_contracts::kir::{Amount, Destination, PlayerExpr, Resolved, SearchSpec, SelectionZone};

use super::{
    EntryAnswers, SearchPhase, SearchProgress, Task, apnap_rank, measured_search_bounds,
    order_found_cards, ordered_selection,
};
use crate::engine::replacement::ReplacementChoice;
use crate::engine::{Frame, ObjectId, PlayerId, RulesTxn};

impl RulesTxn {
    #[inline]
    fn active_library_search(&self) -> Option<&SearchProgress> {
        active_library_search(self)
    }

    #[inline]
    pub(in crate::engine) fn search_library_viewer(&self) -> Option<PlayerId> {
        search_library_viewer(self)
    }

    #[inline]
    pub(in crate::engine) fn search_library_visible(
        &self,
        viewer: PlayerId,
        object: ObjectId,
    ) -> bool {
        search_library_visible(self, viewer, object)
    }

    #[inline]
    pub(in crate::engine) fn revealed_search_cards(
        &self,
    ) -> Result<Option<(PlayerId, &[ObjectId])>, String> {
        revealed_search_cards(self)
    }

    #[inline]
    pub(in crate::engine::kir::control) fn validate_search(
        &self,
        task: &Task,
        progress: &SearchProgress,
    ) -> Result<(), String> {
        validate_search(self, task, progress)
    }
}

fn active_library_search(txn: &RulesTxn) -> Option<&SearchProgress> {
    let Frame::Kernel { task } = &txn.state.rules.frame else {
        return None;
    };
    let progress = task.search_progress()?;
    (txn.is_live(progress.chooser)
        && progress.from == SelectionZone::Library
        && !matches!(progress.phase, SearchPhase::Settle { .. }))
    .then_some(progress)
}

fn search_library_viewer(txn: &RulesTxn) -> Option<PlayerId> {
    txn.active_library_search().map(|progress| progress.chooser)
}

fn search_library_visible(txn: &RulesTxn, viewer: PlayerId, object: ObjectId) -> bool {
    txn.active_library_search()
        .is_some_and(|progress| progress.chooser == viewer && progress.library_visible(object))
}

fn revealed_search_cards(txn: &RulesTxn) -> Result<Option<(PlayerId, &[ObjectId])>, String> {
    let Some(task) = txn.active_kernel_task() else {
        return Ok(None);
    };
    let Some(progress) = task.search_progress() else {
        return Ok(None);
    };
    if !txn.is_live(progress.chooser) {
        return Ok(None);
    }
    let found: &[_] = match &progress.phase {
        SearchPhase::Pick { .. } => return Ok(None),
        SearchPhase::Split { found } => found,
        SearchPhase::Settle { found, .. } | SearchPhase::Entry { found, .. } => found,
    };
    let search = txn.search_operands(task)?.1;
    // Split selections explicitly publish the found identities through
    // settlement. Other reveals remain in the published event history.
    Ok(
        (search.reveal && search.to == Destination::OneTappedRestOwnerHand)
            .then_some((progress.chooser, found)),
    )
}

fn validate_search(txn: &RulesTxn, task: &Task, progress: &SearchProgress) -> Result<(), String> {
    let (player, search) = txn.search_operands(task)?;
    let chooser = progress.chooser;
    let live = txn.is_live(chooser);
    let invalid = || "snapshot search continuation invariant".to_owned();
    // CR 608.2h: a printed maximum is locked as printed. A counted one was
    // determined when the search began; a search for zero cards never waits.
    let maximum = progress.maximum;
    let locked = match search.maximum.as_fixed() {
        Some(printed) => printed.to_u32() == Some(maximum),
        None => maximum > 0,
    };
    let chooser_valid = if player.is_group() {
        valid_group(txn, task, player, search, progress)?
    } else {
        progress.group.is_empty() && txn.captured_chooser(task, player)? == Some(chooser)
    };
    if !chooser_valid || search.from != progress.from || !locked {
        return Err(invalid());
    }
    let locked = Amount::fixed(i64::from(maximum));
    let valid_found =
        |found: &[ObjectId]| txn.valid_looked(txn.kernel_root()?, chooser, found, &locked);
    let bounds = live
        .then(|| measured_search_bounds(txn, task, chooser, search, maximum))
        .transpose()?;
    let lawful_answer = |found: &[ObjectId]| match &bounds {
        Some(bounds) => txn.valid_search_answer(chooser, search, bounds, found),
        None => valid_found(found),
    };
    let valid = match &progress.phase {
        SearchPhase::Pick { found } => {
            bounds
                .as_ref()
                .is_none_or(|bounds| bounds.needs_choice(ordered_selection(search)))
                && (found.is_empty()
                    || (search.group.is_some()
                        && match &bounds {
                            Some(bounds) => found.len() < bounds.maximum,
                            None => found.len() < maximum as usize,
                        }
                        && lawful_answer(found)?))
        }
        SearchPhase::Split { found } => {
            search.to == Destination::OneTappedRestOwnerHand
                && found[0].card < found[1].card
                && lawful_answer(found)?
        }
        SearchPhase::Settle { found } => {
            // The pending move must still name one of the frozen picks.
            if let Frame::ReplacementOrder { order } = &txn.state.rules.frame
                && let Some(request) = &order.request
                && matches!(request.choice, ReplacementChoice::Move { .. })
                && txn
                    .active_kernel_task()
                    .is_some_and(|saved| std::ptr::eq(saved, task))
                && !request
                    .object()
                    .is_some_and(|holder| found.contains(&holder))
            {
                return Err(invalid());
            }
            !RulesTxn::search_enters(&search.to)
                && lawful_answer(found)?
                && (ordered_selection(search)
                    || (search.to != Destination::OwnerLibraryTop
                        && found.windows(2).all(|w| w[0] < w[1])))
        }
        SearchPhase::Entry { found, answers } => {
            // Found cards stay in their origin zone until entry choices
            // finish. Host and other entry answers are saved separately.
            RulesTxn::search_enters(&search.to)
                && valid_found(found)?
                && (search.to == Destination::OneTappedRestOwnerHand
                    || order_found_cards(txn, search, found.clone())? == *found)
                && txn.valid_entry_answers(
                    chooser,
                    maximum as usize,
                    RulesTxn::entry_cards(&search.to, found),
                    &answers.hosts,
                    &answers.paid,
                    &answers.revealed,
                )?
                && (!live
                    || (lawful_answer(found)?
                        && txn
                            .search_entry_question(chooser, &search.to, found, answers)
                            .is_ok_and(|next| next.is_some())))
        }
    };
    if !valid {
        return Err(invalid());
    }
    Ok(())
}

/// CR 101.4, 101.4a, 800.4a: a group search's current searcher is a
/// denoted seat, or one who has since left. Its saved picks belong to
/// denoted owners in APNAP order: only earlier ones while searchers still
/// pick, all of them once entry questions begin. Each part is checked on
/// its own: the picks against the owner's library and bounds, the answers
/// against that owner's picks, and no earlier owner's question is left
/// unanswered. A departed owner's part is ignored.
fn valid_group(
    txn: &RulesTxn,
    task: &Task,
    player: &PlayerExpr,
    search: &SearchSpec,
    progress: &SearchProgress,
) -> Result<bool, String> {
    let Resolved::Present(denoted) = txn.denoted_players(task, player)? else {
        return Ok(false);
    };
    let (chooser, maximum, group) = (progress.chooser, progress.maximum, &progress.group);
    let rank = |player: PlayerId| apnap_rank(txn, player);
    let entry = match &progress.phase {
        SearchPhase::Pick { .. } => None,
        SearchPhase::Entry { found, .. } => Some(found),
        SearchPhase::Split { .. } | SearchPhase::Settle { .. } => return Ok(false),
    };
    let increasing = |owners: &mut dyn Iterator<Item = PlayerId>| {
        let owners: Vec<_> = owners.collect();
        owners.windows(2).all(|w| rank(w[0]) < rank(w[1]))
    };
    if (txn.is_live(chooser) && !denoted.contains(&chooser))
        || !increasing(&mut group.found.iter().map(|(owner, _)| *owner))
        || !increasing(&mut group.answers.iter().map(|(owner, _)| *owner))
        || (entry.is_none()
            && (!group.answers.is_empty()
                || group
                    .found
                    .iter()
                    .any(|(owner, _)| rank(*owner) >= rank(chooser))))
        || group
            .answers
            .iter()
            .any(|(owner, _)| rank(*owner) >= rank(chooser))
    {
        return Ok(false);
    }
    if let Some(found) = entry
        && txn.is_live(chooser)
        && !group.found.contains(&(chooser, found.clone()))
    {
        return Ok(false);
    }
    let root = txn.kernel_root()?;
    let locked = Amount::fixed(i64::from(maximum));
    let none = EntryAnswers::default();
    for (owner, cards) in group.found.iter().filter(|(owner, _)| txn.is_live(*owner)) {
        let bounds = measured_search_bounds(txn, task, *owner, search, maximum)?;
        let answers = group.answers.iter().find(|(answered, _)| answered == owner);
        let earlier = entry.is_some() && rank(*owner) < rank(chooser);
        if cards.is_empty()
            || !denoted.contains(owner)
            || !txn.valid_looked(root, *owner, cards, &locked)?
            || !txn.valid_search_answer(*owner, search, &bounds, cards)?
            || order_found_cards(txn, search, cards.clone())? != *cards
        {
            return Ok(false);
        }
        let answers = match answers {
            Some((_, answers)) => {
                if !txn.valid_entry_answers(
                    *owner,
                    maximum as usize,
                    RulesTxn::entry_cards(&search.to, cards),
                    &answers.hosts,
                    &answers.paid,
                    &answers.revealed,
                )? {
                    return Ok(false);
                }
                answers
            }
            None => &none,
        };
        if earlier
            && txn
                .search_entry_question(*owner, &search.to, cards, answers)?
                .is_some()
        {
            return Ok(false);
        }
    }
    Ok(true)
}
