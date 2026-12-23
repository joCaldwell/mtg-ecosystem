//! Found-card routing, entry-question handling, and single or group search settlement.
use mtg_contracts::kir::{Destination, EntryFace, SearchSpec, StepDecision};

use super::{
    EntryAnswers, SearchGroup, SearchPhase, StepResult, Task, next_entry, ordered_selection,
};
use crate::engine::kir::exec::library::EntryQuestion;
use crate::engine::{
    AttachmentHost, CommittedBatch, EventGroup, Frame, InstructionOutcome, ObjectId, PlayerId,
    ProposedEvent, Quantity, RulesTxn, Zone, faces,
};

impl RulesTxn {
    #[inline]
    fn search_hand_cards<'a>(destination: &Destination, found: &'a [ObjectId]) -> &'a [ObjectId] {
        search_hand_cards(destination, found)
    }

    #[inline]
    pub(super) fn entry_cards<'a>(
        destination: &Destination,
        found: &'a [ObjectId],
    ) -> &'a [ObjectId] {
        entry_cards(destination, found)
    }

    #[inline]
    pub(super) fn search_enters(destination: &Destination) -> bool {
        search_enters(destination)
    }

    #[inline]
    pub(super) fn route_found_cards(
        &mut self,
        task: Task,
        chooser: PlayerId,
        maximum: u32,
        search: &SearchSpec,
        found: Vec<ObjectId>,
    ) -> Result<(), String> {
        route_found_cards(self, task, chooser, maximum, search, found)
    }

    /// CR 701.23a, e, 110.2, 303.4f, 614.1c, 903.9b: move the (already
    /// revealed, when printed) found cards together, each commander to the
    /// zone its owner chose. A battlefield search pays the chosen entry
    /// life first, then enters its entrants in one simultaneous batch, each
    /// Aura attached to its chosen host, tapped when printed (a shockland
    /// paid for still enters tapped then). Revealed cards that reach the
    /// hand stay publicly counted there by Oracle identity.
    #[inline]
    pub(super) fn settle_found_cards(
        &mut self,
        task: &Task,
        player: PlayerId,
        search: &SearchSpec,
        found: &[ObjectId],
        answers: &EntryAnswers,
    ) -> Result<(), String> {
        settle_found_cards(self, task, player, search, found, answers)
    }

    #[inline]
    pub(super) fn search_entry_question(
        &self,
        chooser: PlayerId,
        destination: &Destination,
        found: &[ObjectId],
        answers: &EntryAnswers,
    ) -> Result<Option<EntryQuestion>, String> {
        search_entry_question(self, chooser, destination, found, answers)
    }

    #[allow(clippy::too_many_arguments)]
    #[inline]
    pub(super) fn continue_search_entry(
        &mut self,
        task: Task,
        chooser: PlayerId,
        maximum: u32,
        search: &SearchSpec,
        found: Vec<ObjectId>,
        answers: EntryAnswers,
        group: SearchGroup,
    ) -> Result<(), String> {
        continue_search_entry(self, task, chooser, maximum, search, found, answers, group)
    }

    #[inline]
    pub(in crate::engine) fn revalidate_search_departure(&mut self) -> Result<(), String> {
        revalidate_search_departure(self)
    }
}

fn search_hand_cards<'a>(destination: &Destination, found: &'a [ObjectId]) -> &'a [ObjectId] {
    match destination {
        Destination::OwnerHand => found,
        Destination::OneTappedRestOwnerHand => found.get(1..).unwrap_or(&[]),
        _ => &[],
    }
}

/// The found cards whose front faces enter and may ask an entry question.
fn entry_cards<'a>(destination: &Destination, found: &'a [ObjectId]) -> &'a [ObjectId] {
    match destination {
        Destination::OneTappedRestOwnerHand => &found[..found.len().min(1)],
        // CR 701.40a, g: a face-down entry reads no front face.
        Destination::Battlefield {
            face: EntryFace::FaceDown(_),
            ..
        } => &[],
        _ => found,
    }
}

fn search_enters(destination: &Destination) -> bool {
    matches!(
        destination,
        Destination::Battlefield { .. } | Destination::OneTappedRestOwnerHand
    )
}

fn route_found_cards(
    txn: &mut RulesTxn,
    task: Task,
    chooser: PlayerId,
    maximum: u32,
    search: &SearchSpec,
    found: Vec<ObjectId>,
) -> Result<(), String> {
    if RulesTxn::search_enters(&search.to) {
        txn.continue_search_entry(
            task,
            chooser,
            maximum,
            search,
            found,
            EntryAnswers::default(),
            SearchGroup::default(),
        )
    } else if maximum == 0 && found.is_empty() {
        // CR 107.3c, 608.2h: a zero maximum leaves no move to suspend.
        // Complete the search normally before the following shuffle.
        txn.settle_found_cards(&task, chooser, search, &found, &EntryAnswers::default())
    } else {
        txn.suspend_search(
            task,
            chooser,
            search.from,
            maximum,
            SearchPhase::Settle { found },
            SearchGroup::default(),
        )
    }
}

fn settle_found_cards(
    txn: &mut RulesTxn,
    task: &Task,
    player: PlayerId,
    search: &SearchSpec,
    found: &[ObjectId],
    answers: &EntryAnswers,
) -> Result<(), String> {
    if txn.node_at(task)?.0.decided_search().is_some() {
        let decision = match found {
            [] => StepDecision::Declined,
            _ => StepDecision::Accepted,
        };
        txn.record_decision(task, decision)?;
    }
    let destination = &search.to;
    let battlefield = RulesTxn::search_enters(destination);
    let tapped = matches!(
        destination,
        Destination::Battlefield { tapped: true, .. } | Destination::OneTappedRestOwnerHand
    );
    let attacking = match destination {
        Destination::Battlefield { attacking, .. } => {
            txn.evaluated_entry_attack(task, attacking.as_ref())?
        }
        _ => None,
    };
    let split_hand = if *destination == Destination::OneTappedRestOwnerHand {
        RulesTxn::search_hand_cards(destination, found)
    } else {
        &[]
    };
    let face_down = match destination {
        Destination::Battlefield { face, .. } => face.face_down(),
        _ => None,
    };
    let entering: Vec<(ObjectId, Option<AttachmentHost>)> = if battlefield && face_down.is_none() {
        txn.search_entrants(
            RulesTxn::entry_cards(destination, found),
            &answers.hosts,
            None,
            faces::EnteringFace::Front,
        )?
    } else {
        found.iter().map(|o| (*o, None)).collect()
    };
    let mut result = search.result_zone().map(|_| StepResult {
        amount: Some(Quantity::zero()),
        ..StepResult::default()
    });
    if entering.is_empty() && split_hand.is_empty() {
        return txn.complete_evaluated(
            task,
            result,
            [InstructionOutcome::SetMoved { movements: vec![] }],
        );
    }
    let cause = txn.search_cause(task)?;
    let extra = split_hand
        .iter()
        .map(|object| ProposedEvent::Move {
            object: *object,
            destination: Zone::Hand { owner: player },
        })
        .collect();
    let batch = if let Some(entry) = face_down {
        crate::engine::face_down::commit_entry(txn, cause, player, entry, found)?
    } else if battlefield {
        txn.commit_entry_group(
            cause,
            Some(player),
            &entering,
            (tapped, attacking, faces::EnteringFace::Front),
            &[],
            None,
            &answers.paid,
            &answers.revealed,
            extra,
        )?
    } else if ordered_selection(search) {
        // CR 401.4: each occurrence prepends one card. Commit bottom
        // first in the same batch so replacements share the prior state.
        let occurrences = found
            .iter()
            .rev()
            .map(|&object| ProposedEvent::PutInOwnerLibrary { object, depth: 1 })
            .collect();
        txn.commit_batch(cause, EventGroup::Simultaneous { occurrences })?
    } else {
        let to = match destination {
            Destination::OwnerHand => Zone::Hand { owner: player },
            Destination::OwnerGraveyard => Zone::Graveyard { owner: player },
            Destination::Exile {
                counters,
                face_down: false,
            } if counters.is_empty() => Zone::Exile,
            Destination::ExileLinkedToSource { face_down: false } => Zone::Exile,
            _ => return Err("missing search destination".into()),
        };
        let mut occurrences: Vec<_> = entering
            .iter()
            .map(|(object, _)| ProposedEvent::Move {
                object: *object,
                destination: to,
            })
            .collect();
        occurrences.extend(extra);
        txn.commit_batch(cause, EventGroup::Simultaneous { occurrences })?
    };
    let movements = batch
        .occurrences
        .iter()
        .filter_map(|occurrence| occurrence.actual.movement.clone())
        .collect::<Vec<_>>();
    if movements.len() != entering.len() + split_hand.len() {
        return Err("search movement invariant".into());
    }
    if ordered_selection(search) {
        // CR 400.7, 614.6: only actual arrivals belong to this private order.
        let top: Vec<_> = movements
            .iter()
            .rev()
            .filter(|m| m.destination == (Zone::Library { owner: player }))
            .map(|m| m.successor)
            .collect();
        if !top.is_empty() {
            txn.remember_library_order(player, &top)?;
        }
    }
    // CR 607.2a, 608.2c: each card this choice actually put into exile is
    // linked to the ability's source; one a replacement sent elsewhere is not.
    if matches!(destination, Destination::ExileLinkedToSource { .. }) {
        txn.link_exiled_batch(&batch)?;
    }
    if search.reveal {
        let revealed: Vec<_> = movements
            .iter()
            .filter(|m| m.destination == (Zone::Hand { owner: player }))
            .map(|m| m.successor)
            .collect();
        if !revealed.is_empty() {
            txn.remember_revealed_hand(player, &revealed)?;
        }
    }
    record_entered(txn, &mut result, &batch, found, Some(player));
    txn.complete_evaluated(task, result, [InstructionOutcome::SetMoved { movements }])
}

/// CR 400.7j, 401.2, 614.6: only the chosen cards that actually arrived in
/// a public zone,
/// each under `searcher` or, for a group search, its owner (CR 110.2a).
/// No pre-move facts or other cards from the library.
fn record_entered(
    txn: &RulesTxn,
    result: &mut Option<StepResult>,
    batch: &CommittedBatch,
    found: &[ObjectId],
    searcher: Option<PlayerId>,
) {
    let Some(result) = result else {
        return;
    };
    for occurrence in &batch.occurrences {
        if let Some(movement) = &occurrence.actual.movement
            && matches!(movement.destination, Zone::Battlefield | Zone::Exile)
            && found.contains(&movement.previous)
        {
            let player =
                searcher.unwrap_or_else(|| txn.state.rules.cards[&movement.previous.card].owner);
            result.events.push(occurrence.id.clone());
            result.record_move(player, movement, None, None);
        }
    }
}

/// CR 110.2a, 608.2f, 800.4a: every live owner's picks enter in one event
/// with no payer, each under its searcher's control (its owner here, as
/// each searched their own library) and with that owner's entry answers.
/// A departed owner's picks left with them.
pub(super) fn settle_group(
    txn: &mut RulesTxn,
    task: &Task,
    search: &SearchSpec,
    group: &SearchGroup,
) -> Result<(), String> {
    let tapped = match &search.to {
        Destination::Battlefield {
            tapped,
            attacking: None,
            face: EntryFace::Front,
            counters,
            ..
        } if counters.is_empty() => *tapped,
        _ => return Err("group search enters only the battlefield".into()),
    };
    let none = EntryAnswers::default();
    let (mut entering, mut found, mut paid, mut revealed) = (vec![], vec![], vec![], vec![]);
    for (owner, cards) in group.found.iter().filter(|(owner, _)| txn.is_live(*owner)) {
        let answers = group
            .answers
            .iter()
            .find(|(answered, _)| answered == owner)
            .map_or(&none, |(_, answers)| answers);
        entering.extend(txn.search_entrants(
            cards,
            &answers.hosts,
            None,
            faces::EnteringFace::Front,
        )?);
        found.extend_from_slice(cards);
        paid.extend_from_slice(&answers.paid);
        revealed.extend_from_slice(&answers.revealed);
    }
    let mut result = search.result_zone().map(|_| StepResult {
        amount: Some(Quantity::zero()),
        ..StepResult::default()
    });
    if entering.is_empty() {
        return txn.complete_evaluated(
            task,
            result,
            [InstructionOutcome::SetMoved { movements: vec![] }],
        );
    }
    let cause = txn.search_cause(task)?;
    let batch = txn.commit_entry_group(
        cause,
        None,
        &entering,
        (tapped, None, faces::EnteringFace::Front),
        &[],
        None,
        &paid,
        &revealed,
        vec![],
    )?;
    let movements: Vec<_> = batch
        .occurrences
        .iter()
        .filter_map(|occurrence| occurrence.actual.movement.clone())
        .collect();
    if movements.len() != entering.len() {
        return Err("search movement invariant".into());
    }
    record_entered(txn, &mut result, &batch, &found, None);
    txn.complete_evaluated(task, result, [InstructionOutcome::SetMoved { movements }])
}

fn search_entry_question(
    txn: &RulesTxn,
    chooser: PlayerId,
    destination: &Destination,
    found: &[ObjectId],
    answers: &EntryAnswers,
) -> Result<Option<EntryQuestion>, String> {
    txn.next_entry_question(
        chooser,
        RulesTxn::entry_cards(destination, found),
        &answers.hosts,
        &answers.paid,
        &answers.revealed,
        None,
        faces::EnteringFace::Front,
    )
}

#[allow(clippy::too_many_arguments)]
fn continue_search_entry(
    txn: &mut RulesTxn,
    task: Task,
    chooser: PlayerId,
    maximum: u32,
    search: &SearchSpec,
    found: Vec<ObjectId>,
    answers: EntryAnswers,
    mut group: SearchGroup,
) -> Result<(), String> {
    if RulesTxn::search_enters(&search.to)
        && txn
            .search_entry_question(chooser, &search.to, &found, &answers)?
            .is_some()
    {
        return txn.suspend_search(
            task,
            chooser,
            search.from,
            maximum,
            SearchPhase::Entry { found, answers },
            group,
        );
    }
    if txn.search_operands(&task)?.0.is_group() {
        group.answers.push((chooser, answers));
        return next_entry(txn, task, Some(chooser), maximum, search, group);
    }
    txn.settle_found_cards(&task, chooser, search, &found, &answers)
}

fn revalidate_search_departure(txn: &mut RulesTxn) -> Result<(), String> {
    if let Frame::Kernel { task } = &txn.state.rules.frame
        && let Some(progress) = task.search_progress()
    {
        let chooser = progress.chooser;
        let settle = match &progress.phase {
            // CR 303.4g: losing the last host can remove the final
            // question. Settle now, leaving that Aura where it was.
            SearchPhase::Entry { found, answers, .. } if txn.is_live(chooser) => {
                let search = txn.search_operands(task)?.1;
                txn.search_entry_question(chooser, &search.to, found, answers)?
                    .is_none()
            }
            _ => false,
        };
        if settle {
            let (task, progress) = ((**task).clone(), progress.clone());
            txn.rules_mut().pending = None;
            txn.step_search(task, progress)?;
        }
    }
    Ok(())
}
