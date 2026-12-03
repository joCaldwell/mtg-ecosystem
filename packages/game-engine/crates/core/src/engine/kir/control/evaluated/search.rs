//! A checked search owns its picks and entry answers until settlement.
//! Library candidates use object order, independent of library position
//! (CR 401.2, 701.23a). Printed reveals precede settlement, each found
//! commander's owner chooses its destination, and the found group moves
//! together (CR 701.23e, 903.9b). A departing chooser's answer is withdrawn
//! before it can move their cards (CR 800.4a).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;
use crate::engine::kir::exec::library::{EntryQuestion, EntryReveals};
use mtg_contracts::kir::{SearchSpec, SelectionZone};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::engine::kir::control) struct SearchProgress {
    pub(in crate::engine::kir::control) chooser: PlayerId,
    from: SelectionZone,
    phase: SearchPhase,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "phase", rename_all = "snake_case", deny_unknown_fields)]
enum SearchPhase {
    Pick {
        found: Vec<ObjectId>,
    },
    Split {
        found: [ObjectId; 2],
    },
    Redirect {
        found: Vec<ObjectId>,
        choices: Vec<(ObjectId, bool)>,
    },
    Entry {
        found: Vec<ObjectId>,
        choices: Vec<(ObjectId, bool)>,
        answers: EntryAnswers,
    },
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct EntryAnswers {
    hosts: Vec<(ObjectId, AttachmentHost)>,
    paid: Vec<(ObjectId, bool)>,
    revealed: EntryReveals,
}

impl SearchProgress {
    fn library_visible(&self, object: ObjectId) -> bool {
        match &self.phase {
            SearchPhase::Pick { .. } => true,
            SearchPhase::Split { found } => found.contains(&object),
            SearchPhase::Entry { found, .. } => found.contains(&object),
            SearchPhase::Redirect { .. } => false,
        }
    }
}

impl RulesTxn {
    #[inline]
    pub(super) fn begin_search(
        &mut self,
        task: Task,
        player: &PlayerExpr,
        search: &SearchSpec,
    ) -> Result<(), String> {
        begin_search(self, task, player, search)
    }

    #[inline]
    pub(super) fn evaluate_shuffle(
        &mut self,
        task: Task,
        player: &PlayerExpr,
        block: u32,
    ) -> Result<(), String> {
        evaluate_shuffle(self, task, player, block)
    }

    #[inline]
    pub(super) fn search_operands(
        &self,
        task: &Task,
    ) -> Result<(&PlayerExpr, &SearchSpec), String> {
        search_operands(self, task)
    }

    #[inline]
    fn suspend_search(
        &mut self,
        task: Task,
        chooser: PlayerId,
        from: SelectionZone,
        phase: SearchPhase,
    ) -> Result<(), String> {
        suspend_search(self, task, chooser, from, phase)
    }

    #[inline]
    pub(in crate::engine::kir::control) fn search_request(
        &self,
        task: &Task,
        progress: &SearchProgress,
    ) -> Result<Option<Decision<Rules>>, String> {
        search_request(self, task, progress)
    }

    #[inline]
    pub(in crate::engine::kir::control) fn step_search(
        &mut self,
        task: Task,
        progress: SearchProgress,
    ) -> Result<(), String> {
        step_search(self, task, progress)
    }

    #[inline]
    pub(super) fn complete_search(
        &mut self,
        task: Task,
        chooser: PlayerId,
        found: Vec<ObjectId>,
    ) -> Result<(), String> {
        complete_search(self, task, chooser, found)
    }

    #[inline]
    fn search_cause(&self, task: &Task) -> Result<BatchCause, String> {
        search_cause(self, task)
    }

    #[inline]
    fn found_commanders<'a>(
        &'a self,
        destination: &Destination,
        found: &'a [ObjectId],
    ) -> impl Iterator<Item = ObjectId> + 'a {
        found_commanders(self, destination, found)
    }

    #[inline]
    fn search_hand_cards<'a>(destination: &Destination, found: &'a [ObjectId]) -> &'a [ObjectId] {
        search_hand_cards(destination, found)
    }

    #[inline]
    fn entry_cards<'a>(destination: &Destination, found: &'a [ObjectId]) -> &'a [ObjectId] {
        entry_cards(destination, found)
    }

    #[inline]
    fn search_enters(destination: &Destination) -> bool {
        search_enters(destination)
    }

    #[inline]
    fn route_found_cards(
        &mut self,
        task: Task,
        chooser: PlayerId,
        search: &SearchSpec,
        found: Vec<ObjectId>,
        choices: Vec<(ObjectId, bool)>,
    ) -> Result<(), String> {
        route_found_cards(self, task, chooser, search, found, choices)
    }

    /// CR 701.23a, e, 110.2, 303.4f, 614.1c, 903.9b: move the (already
    /// revealed, when printed) found cards together, each commander to the
    /// zone its owner chose. A battlefield search pays the chosen entry
    /// life first, then enters its entrants in one simultaneous batch, each
    /// Aura attached to its chosen host, tapped when printed (a shockland
    /// paid for still enters tapped then). Revealed cards that reach the
    /// hand stay publicly counted there by Oracle identity.
    #[inline]
    fn settle_found_cards(
        &mut self,
        task: &Task,
        player: PlayerId,
        search: &SearchSpec,
        found: &[ObjectId],
        choices: &[(ObjectId, bool)],
        answers: &EntryAnswers,
    ) -> Result<(), String> {
        settle_found_cards(self, task, player, search, found, choices, answers)
    }

    #[inline]
    fn search_entry_question(
        &self,
        chooser: PlayerId,
        destination: &Destination,
        found: &[ObjectId],
        answers: &EntryAnswers,
    ) -> Result<Option<EntryQuestion>, String> {
        search_entry_question(self, chooser, destination, found, answers)
    }

    #[inline]
    fn continue_search_entry(
        &mut self,
        task: Task,
        chooser: PlayerId,
        search: &SearchSpec,
        found: Vec<ObjectId>,
        choices: Vec<(ObjectId, bool)>,
        answers: EntryAnswers,
    ) -> Result<(), String> {
        continue_search_entry(self, task, chooser, search, found, choices, answers)
    }

    #[inline]
    pub(in crate::engine) fn revalidate_search_departure(&mut self) -> Result<(), String> {
        revalidate_search_departure(self)
    }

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

fn begin_search(
    txn: &mut RulesTxn,
    task: Task,
    player: &PlayerExpr,
    search: &SearchSpec,
) -> Result<(), String> {
    let chooser = match txn.captured_chooser(&task, player)? {
        Some(chooser) if txn.is_live(chooser) => chooser,
        Some(player) => {
            return txn.complete_evaluated(
                &task,
                None,
                [InstructionOutcome::PlayerActionSkipped { player }],
            );
        }
        None => {
            return txn.complete_evaluated(
                &task,
                None,
                [InstructionOutcome::Effect { actual: None }],
            );
        }
    };
    let bounds = txn.search_bounds(chooser, search)?;
    // CR 701.23a, d: nothing to choose when every card must be found,
    // including from an empty library.
    if !bounds.needs_choice() {
        return txn.complete_search(task, chooser, bounds.candidates);
    }
    txn.suspend_search(
        task,
        chooser,
        search.from,
        SearchPhase::Pick { found: vec![] },
    )
}
fn evaluate_shuffle(
    txn: &mut RulesTxn,
    task: Task,
    player: &PlayerExpr,
    block: u32,
) -> Result<(), String> {
    let outcome = match txn.captured_chooser(&task, player)? {
        Some(player) if txn.is_live(player) => {
            let cause = txn.instruction_cause(txn.kernel_root()?, block)?;
            let actual = txn.commit(ProposedEvent::ShuffleLibrary { player }, cause)?;
            InstructionOutcome::Effect {
                actual: Some(actual),
            }
        }
        Some(player) => InstructionOutcome::PlayerActionSkipped { player },
        None => InstructionOutcome::Effect { actual: None },
    };
    txn.complete_evaluated(&task, None, [outcome])
}
fn search_operands<'txn>(
    txn: &'txn RulesTxn,
    task: &Task,
) -> Result<(&'txn PlayerExpr, &'txn SearchSpec), String> {
    if let Node::Do(verb) = txn.node_at(task)?.0
        && let Some((_, Evaluated::Search { player, search })) = verb.evaluated()
    {
        return Ok((player, search));
    }
    Err("missing search operands".into())
}
fn suspend_search(
    txn: &mut RulesTxn,
    mut task: Task,
    chooser: PlayerId,
    from: SelectionZone,
    phase: SearchPhase,
) -> Result<(), String> {
    task.stage = Stage::Step(StepProgress::Search {
        search: SearchProgress {
            chooser,
            from,
            phase,
        },
    });
    txn.install_kernel(task);
    Ok(())
}
fn search_request(
    txn: &RulesTxn,
    task: &Task,
    progress: &SearchProgress,
) -> Result<Option<Decision<Rules>>, String> {
    let search = txn.search_operands(task)?.1;
    let chooser = progress.chooser;
    let objects = |cards: &[ObjectId]| {
        cards
            .iter()
            .map(|&object| Candidate::Object { object })
            .collect()
    };
    Ok(match &progress.phase {
        SearchPhase::Pick { found } => {
            let mut bounds = txn.search_bounds(chooser, search)?;
            if let Some(group) = &search.group {
                txn.grouped_search_offer(chooser, group, found, &mut bounds)?;
            }
            let reason = if search.from == SelectionZone::Library {
                Reason::SearchLibrary
            } else {
                Reason::ResolveCardChoice
            };
            Some(txn.pick(
                chooser,
                reason,
                objects(&bounds.candidates),
                bounds.minimum as u32,
                bounds.maximum as u32,
            ))
        }
        SearchPhase::Split { found } => Some(txn.pick(
            chooser,
            Reason::SearchSplitBattlefield,
            objects(found),
            1,
            1,
        )),
        SearchPhase::Redirect { found, choices } => {
            let commander = txn
                .found_commanders(&search.to, found)
                .nth(choices.len())
                .ok_or("missing found commander")?;
            Some(txn.commander_decision(commander, Zone::Hand { owner: chooser }, vec![]))
        }
        SearchPhase::Entry { found, answers, .. } => txn
            .search_entry_question(chooser, &search.to, found, answers)?
            .map(|question| txn.entry_question_decision(chooser, question)),
    })
}
fn step_search(txn: &mut RulesTxn, task: Task, progress: SearchProgress) -> Result<(), String> {
    let SearchProgress {
        chooser,
        from,
        phase,
    } = progress;
    let input = txn.rules_mut().pending.take();
    if !txn.is_live(chooser) {
        return txn.complete_evaluated(
            &task,
            None,
            [InstructionOutcome::PlayerActionSkipped { player: chooser }],
        );
    }
    if input.as_ref().is_some_and(|input| input.player != chooser) {
        return Err("search choice actor invariant".into());
    }
    let search = txn.search_operands(&task)?.1.clone();
    match phase {
        SearchPhase::Pick { mut found } => {
            let chosen = input.ok_or("missing search choice")?.objects()?;
            let stop = chosen.is_empty();
            found.extend(chosen);
            let bounds = txn.search_bounds(chooser, &search)?;
            if !txn.valid_search_answer(chooser, &search, &bounds, &found)? {
                return Err("invalid search answer".into());
            }
            if search.group.is_some() && !stop && found.len() < bounds.maximum {
                return txn.suspend_search(task, chooser, from, SearchPhase::Pick { found });
            }
            txn.complete_search(task, chooser, found)
        }
        SearchPhase::Split { mut found } => {
            let chosen = input.ok_or("missing search split")?.object()?;
            match found.iter().position(|card| *card == chosen) {
                Some(index) => found.swap(0, index),
                None => return Err("search split answer is outside the found cards".into()),
            }
            txn.route_found_cards(task, chooser, &search, found.to_vec(), vec![])
        }
        SearchPhase::Redirect { found, mut choices } => {
            let commander = txn
                .found_commanders(&search.to, &found)
                .nth(choices.len())
                .ok_or("missing found commander")?;
            let redirect = input
                .ok_or("missing search commander answer")?
                .flag(Flag::CommandZone)?;
            choices.push((commander, redirect));
            txn.route_found_cards(task, chooser, &search, found, choices)
        }
        SearchPhase::Entry {
            found,
            choices,
            mut answers,
        } => {
            if let Some(question) =
                txn.search_entry_question(chooser, &search.to, &found, &answers)?
            {
                let input = input.ok_or("missing search entry answer")?;
                RulesTxn::answer_entry_question(
                    question,
                    &input,
                    &mut answers.hosts,
                    &mut answers.paid,
                    &mut answers.revealed,
                )?;
            }
            txn.continue_search_entry(task, chooser, &search, found, choices, answers)
        }
    }
}
fn complete_search(
    txn: &mut RulesTxn,
    task: Task,
    chooser: PlayerId,
    mut found: Vec<ObjectId>,
) -> Result<(), String> {
    found.sort();
    let search = txn.search_operands(&task)?.1.clone();
    if search.reveal && !found.is_empty() {
        txn.commit(
            ProposedEvent::RevealFound {
                player: chooser,
                objects: found.clone(),
            },
            txn.search_cause(&task)?,
        )?;
    }
    if search.to == Destination::OwnerLibraryTop {
        let top = match found.as_slice() {
            [] => None,
            [object] => Some(*object),
            _ => return Err("a library-top search finds at most one card".into()),
        };
        let actual = txn.commit(
            ProposedEvent::ShuffleLibraryToTop {
                player: chooser,
                found: top,
            },
            txn.search_cause(&task)?,
        )?;
        if let Some(object) = top.filter(|_| search.reveal) {
            txn.remember_revealed_library_top(object);
        }
        return txn.complete_evaluated(
            &task,
            None,
            [InstructionOutcome::Effect {
                actual: Some(actual),
            }],
        );
    }
    if search.to == Destination::OneTappedRestOwnerHand
        && let [first, second] = found.as_slice()
    {
        return txn.suspend_search(
            task,
            chooser,
            search.from,
            SearchPhase::Split {
                found: [*first, *second],
            },
        );
    }
    txn.route_found_cards(task, chooser, &search, found, vec![])
}
fn search_cause(txn: &RulesTxn, task: &Task) -> Result<BatchCause, String> {
    let (_, block) = txn.node_at(task)?;
    Ok(txn.instruction_cause(txn.kernel_root()?, block)?)
}
fn found_commanders<'a>(
    txn: &'a RulesTxn,
    destination: &Destination,
    found: &'a [ObjectId],
) -> impl Iterator<Item = ObjectId> + 'a {
    RulesTxn::search_hand_cards(destination, found)
        .iter()
        .copied()
        .filter(|o| txn.state.rules.commanders.history(o.card).is_some())
}
fn search_hand_cards<'a>(destination: &Destination, found: &'a [ObjectId]) -> &'a [ObjectId] {
    match destination {
        Destination::OwnerHand => found,
        Destination::OneTappedRestOwnerHand => found.get(1..).unwrap_or(&[]),
        _ => &[],
    }
}
fn entry_cards<'a>(destination: &Destination, found: &'a [ObjectId]) -> &'a [ObjectId] {
    if *destination == Destination::OneTappedRestOwnerHand {
        &found[..found.len().min(1)]
    } else {
        found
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
    search: &SearchSpec,
    found: Vec<ObjectId>,
    choices: Vec<(ObjectId, bool)>,
) -> Result<(), String> {
    if txn
        .found_commanders(&search.to, &found)
        .nth(choices.len())
        .is_some()
    {
        return txn.suspend_search(
            task,
            chooser,
            search.from,
            SearchPhase::Redirect { found, choices },
        );
    }
    txn.continue_search_entry(
        task,
        chooser,
        search,
        found,
        choices,
        EntryAnswers::default(),
    )
}
fn settle_found_cards(
    txn: &mut RulesTxn,
    task: &Task,
    player: PlayerId,
    search: &SearchSpec,
    found: &[ObjectId],
    choices: &[(ObjectId, bool)],
    answers: &EntryAnswers,
) -> Result<(), String> {
    let destination = &search.to;
    let battlefield = RulesTxn::search_enters(destination);
    let tapped = matches!(
        destination,
        Destination::Battlefield { tapped: true, .. } | Destination::OneTappedRestOwnerHand
    );
    let split_hand = if *destination == Destination::OneTappedRestOwnerHand {
        RulesTxn::search_hand_cards(destination, found)
    } else {
        &[]
    };
    let entering: Vec<(ObjectId, Option<AttachmentHost>)> = if battlefield {
        txn.search_entrants(RulesTxn::entry_cards(destination, found), &answers.hosts)?
    } else {
        found.iter().map(|o| (*o, None)).collect()
    };
    if entering.is_empty() && split_hand.is_empty() {
        return txn.complete_evaluated(
            task,
            None,
            [InstructionOutcome::SetMoved {
                movements: vec![],
                destroyed_creatures: 0,
            }],
        );
    }
    let cause = txn.search_cause(task)?;
    let hand_destination = |object| {
        if choices.iter().any(|(o, yes)| *o == object && *yes) {
            Zone::Command { owner: player }
        } else {
            Zone::Hand { owner: player }
        }
    };
    let extra = split_hand
        .iter()
        .map(|object| ProposedEvent::Move {
            object: *object,
            destination: hand_destination(*object),
        })
        .collect();
    let batch = if battlefield {
        txn.commit_entry_group(
            cause,
            Some(player),
            &entering,
            tapped,
            None,
            &answers.paid,
            &answers.revealed,
            extra,
        )?
    } else {
        let to = match destination {
            Destination::OwnerHand => Zone::Hand { owner: player },
            Destination::OwnerGraveyard => Zone::Graveyard { owner: player },
            _ => return Err("missing search destination".into()),
        };
        let mut occurrences: Vec<_> = entering
            .iter()
            .map(|(object, _)| ProposedEvent::Move {
                object: *object,
                destination: if choices.iter().any(|(o, yes)| o == object && *yes) {
                    Zone::Command { owner: player }
                } else {
                    to
                },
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
    txn.complete_evaluated(
        task,
        None,
        [InstructionOutcome::SetMoved {
            movements,
            destroyed_creatures: 0,
        }],
    )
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
    )
}
fn continue_search_entry(
    txn: &mut RulesTxn,
    task: Task,
    chooser: PlayerId,
    search: &SearchSpec,
    found: Vec<ObjectId>,
    choices: Vec<(ObjectId, bool)>,
    answers: EntryAnswers,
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
            SearchPhase::Entry {
                found,
                choices,
                answers,
            },
        );
    }
    txn.settle_found_cards(&task, chooser, search, &found, &choices, &answers)
}
fn revalidate_search_departure(txn: &mut RulesTxn) -> Result<(), String> {
    if let Frame::Kernel { task } = &txn.state.rules.frame
        && let Some(progress) = task.search_progress()
    {
        let chooser = progress.chooser;
        let settle = match &progress.phase {
            // A commander prompt cannot outlive its owner or its card.
            SearchPhase::Redirect { .. } => !txn.is_live(chooser),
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
fn active_library_search(txn: &RulesTxn) -> Option<&SearchProgress> {
    let Frame::Kernel { task } = &txn.state.rules.frame else {
        return None;
    };
    let progress = task.search_progress()?;
    (txn.is_live(progress.chooser)
        && progress.from == SelectionZone::Library
        && !matches!(progress.phase, SearchPhase::Redirect { .. }))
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
    let Frame::Kernel { task } = &txn.state.rules.frame else {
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
        SearchPhase::Redirect { found, .. } | SearchPhase::Entry { found, .. } => found,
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
    if txn.captured_chooser(task, player)? != Some(chooser) || search.from != progress.from {
        return Err(invalid());
    }
    let valid_found =
        |found: &[ObjectId]| txn.valid_looked(txn.kernel_root()?, chooser, found, &search.maximum);
    let bounds = live
        .then(|| txn.search_bounds(chooser, search))
        .transpose()?;
    let lawful_answer = |found: &[ObjectId]| match &bounds {
        Some(bounds) => txn.valid_search_answer(chooser, search, bounds, found),
        None => valid_found(found),
    };
    let valid = match &progress.phase {
        SearchPhase::Pick { found } => {
            !search.random
                && bounds.as_ref().is_none_or(|bounds| bounds.needs_choice())
                && (found.is_empty()
                    || (search.group.is_some()
                        && match &bounds {
                            Some(bounds) => found.len() < bounds.maximum,
                            None => search
                                .maximum
                                .as_fixed()
                                .and_then(Quantity::to_u32)
                                .is_some_and(|max| found.len() < max as usize),
                        }
                        && lawful_answer(found)?))
        }
        SearchPhase::Split { found } => {
            search.to == Destination::OneTappedRestOwnerHand
                && found[0].card < found[1].card
                && lawful_answer(found)?
        }
        SearchPhase::Redirect { found, choices } => {
            let mut commanders = txn.found_commanders(&search.to, found);
            live && lawful_answer(found)?
                && (search.to == Destination::OneTappedRestOwnerHand
                    || found.windows(2).all(|w| w[0] < w[1]))
                && choices
                    .iter()
                    .map(|(object, _)| *object)
                    .all(|object| commanders.next() == Some(object))
                && commanders.next().is_some()
        }
        SearchPhase::Entry {
            found,
            choices,
            answers,
        } => {
            let maximum = search
                .maximum
                .as_fixed()
                .and_then(Quantity::to_u32)
                .ok_or("search maximum has no audited evaluation")?
                as usize;
            RulesTxn::search_enters(&search.to)
                && valid_found(found)?
                && choices
                    .iter()
                    .map(|(o, _)| *o)
                    .eq(txn.found_commanders(&search.to, found))
                && txn.valid_entry_answers(
                    chooser,
                    maximum,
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
