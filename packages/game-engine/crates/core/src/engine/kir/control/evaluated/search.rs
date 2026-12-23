//! A checked search owns its picks and entry answers until settlement.
//! Library candidates use object order, independent of library position
//! (CR 401.2, 701.23a). Printed reveals precede settlement, each found
//! commander's owner chooses its destination, and the found group moves
//! together (CR 701.23e, 903.9b). A departing chooser's answer is withdrawn
//! before it can move their cards (CR 800.4a).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use crate::engine::kir::exec::library::{EntryQuestion, EntryReveals, SearchBounds};
use crate::engine::replacement::ReplacementChoice;
use mtg_contracts::kir::{EntryFace, SearchSpec, SelectionZone};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::engine::kir::control) struct SearchProgress {
    pub(in crate::engine::kir::control) chooser: PlayerId,
    from: SelectionZone,
    /// CR 608.2h: the most cards the search may find, determined once when
    /// it began and read from here for the rest of the search.
    maximum: u32,
    phase: SearchPhase,
    #[serde(default, skip_serializing_if = "SearchGroup::is_empty")]
    group: SearchGroup,
}

/// CR 101.4, 101.4a, 608.2f: a search by several players. Each live
/// searcher picks in APNAP order while earlier picks stay face down in
/// their owners' libraries. Then each owner answers their own entry
/// questions in that order, and every pick enters in one event.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SearchGroup {
    /// Nonempty picks so far, by owner in APNAP order.
    found: Vec<(PlayerId, Vec<ObjectId>)>,
    /// Finished owners' entry answers, by owner in APNAP order.
    answers: Vec<(PlayerId, EntryAnswers)>,
}

impl SearchGroup {
    fn is_empty(&self) -> bool {
        self.found.is_empty() && self.answers.is_empty()
    }
}

#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "phase", rename_all = "snake_case", deny_unknown_fields)]
enum SearchPhase {
    Pick {
        found: Vec<ObjectId>,
    },
    Split {
        found: [ObjectId; 2],
    },
    Settle {
        /// Top first for a library placement (CR 401.4). Other choices
        /// are unordered sets, stored in canonical object order.
        found: Vec<ObjectId>,
    },
    Entry {
        found: Vec<ObjectId>,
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
            SearchPhase::Settle { .. } => false,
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
        maximum: u32,
        phase: SearchPhase,
        group: SearchGroup,
    ) -> Result<(), String> {
        suspend_search(self, task, chooser, from, maximum, phase, group)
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
    fn complete_search(
        &mut self,
        task: Task,
        chooser: PlayerId,
        maximum: u32,
        found: Vec<ObjectId>,
        group: SearchGroup,
    ) -> Result<(), String> {
        complete_search(self, task, chooser, maximum, found, group)
    }

    #[inline]
    fn search_cause(&self, task: &Task) -> Result<BatchCause, String> {
        search_cause(self, task)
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
    fn settle_found_cards(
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
    fn search_entry_question(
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
    fn continue_search_entry(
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

/// CR 107.3a, 701.23a: use the same announced X for the offer,
/// the answer and recovery. Only the main filter can have a bound.
fn measured_search_bounds(
    txn: &RulesTxn,
    task: &Task,
    chooser: PlayerId,
    search: &SearchSpec,
    maximum: u32,
) -> Result<SearchBounds, String> {
    if search.filter.computed_bounds().next().is_none() {
        return txn.search_bounds(chooser, search, maximum);
    }
    let Resolved::Present(filter) = txn.measured_filter(task, &search.filter)? else {
        return Err("missing announced X in search filter".into());
    };
    txn.search_bounds(
        chooser,
        &SearchSpec {
            filter,
            ..search.clone()
        },
        maximum,
    )
}

fn begin_search(
    txn: &mut RulesTxn,
    task: Task,
    player: &PlayerExpr,
    search: &SearchSpec,
) -> Result<(), String> {
    if player.is_group() {
        let maximum = search_maximum(txn, &task, search)?;
        return next_searcher(txn, task, None, maximum, SearchGroup::default());
    }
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
    let maximum = search_maximum(txn, &task, search)?;
    start_pick(txn, task, chooser, maximum, search, SearchGroup::default())
}
/// CR 608.2h: a counted maximum ("up to X ..., where X is the number of
/// lands you control") is determined once, when the search begins, and
/// kept for every searcher. An absent operand counts nothing, so the
/// search finds nothing.
fn search_maximum(txn: &RulesTxn, task: &Task, search: &SearchSpec) -> Result<u32, String> {
    Ok(match txn.evaluated_amount(task, &search.maximum)? {
        Resolved::Present(count) => RulesTxn::search_count(&count),
        Resolved::Absent(_) => 0,
    })
}
fn start_pick(
    txn: &mut RulesTxn,
    task: Task,
    chooser: PlayerId,
    maximum: u32,
    search: &SearchSpec,
    group: SearchGroup,
) -> Result<(), String> {
    let bounds = measured_search_bounds(txn, &task, chooser, search, maximum)?;
    // CR 701.23a, d: nothing to choose when every card must be found,
    // including from an empty library. A search for zero cards finds none;
    // its maximum is public, so skipping the choice reveals nothing.
    if maximum == 0 {
        return txn.complete_search(task, chooser, maximum, vec![], group);
    }
    if !bounds.needs_choice(ordered_selection(search)) {
        return txn.complete_search(task, chooser, maximum, bounds.candidates, group);
    }
    txn.suspend_search(
        task,
        chooser,
        search.from,
        maximum,
        SearchPhase::Pick { found: vec![] },
        group,
    )
}
/// CR 101.4, 800.4a: the live players a group search still denotes after
/// `after`, in APNAP order. Denotation only shrinks as players leave.
fn later_searchers(
    txn: &RulesTxn,
    task: &Task,
    player: &PlayerExpr,
    after: Option<PlayerId>,
) -> Result<Vec<PlayerId>, String> {
    let Resolved::Present(denoted) = txn.denoted_players(task, player)? else {
        return Ok(vec![]);
    };
    let from = after.map_or(0, |after| apnap_rank(txn, after) + 1);
    Ok(txn
        .apnap_seats()
        .skip(from)
        .filter(|seat| denoted.contains(seat) && txn.is_live(*seat))
        .collect())
}
fn apnap_rank(txn: &RulesTxn, player: PlayerId) -> usize {
    txn.apnap_seats()
        .position(|seat| seat == player)
        .unwrap_or(usize::MAX)
}
/// CR 101.4: the next live searcher picks. After the last, entry questions
/// begin, so no searcher learns another's find before picking.
fn next_searcher(
    txn: &mut RulesTxn,
    task: Task,
    after: Option<PlayerId>,
    maximum: u32,
    group: SearchGroup,
) -> Result<(), String> {
    let (player, search) = txn.search_operands(&task)?;
    let (player, search) = (player.clone(), search.clone());
    match later_searchers(txn, &task, &player, after)?.first() {
        Some(&next) => start_pick(txn, task, next, maximum, &search, group),
        None => next_entry(txn, task, None, maximum, &search, group),
    }
}
/// CR 101.4, 303.4f, 614.1c, 614.12: each live owner after `after` answers
/// the entry questions for their own picks, in APNAP order. Then every
/// pick enters together.
fn next_entry(
    txn: &mut RulesTxn,
    task: Task,
    after: Option<PlayerId>,
    maximum: u32,
    search: &SearchSpec,
    group: SearchGroup,
) -> Result<(), String> {
    let from = match after {
        Some(after) => {
            1 + group
                .found
                .iter()
                .position(|(owner, _)| *owner == after)
                .ok_or("group search entry owner without picks")?
        }
        None => 0,
    };
    let mut next = None;
    for (owner, cards) in &group.found[from..] {
        if txn.is_live(*owner)
            && txn
                .search_entry_question(*owner, &search.to, cards, &EntryAnswers::default())?
                .is_some()
        {
            next = Some((*owner, cards.clone()));
            break;
        }
    }
    match next {
        Some((owner, found)) => txn.suspend_search(
            task,
            owner,
            search.from,
            maximum,
            SearchPhase::Entry {
                found,
                answers: EntryAnswers::default(),
            },
            group,
        ),
        None => settle_group(txn, &task, search, &group),
    }
}
fn evaluate_shuffle(
    txn: &mut RulesTxn,
    task: Task,
    player: &PlayerExpr,
    block: u32,
) -> Result<(), String> {
    if player.is_group() {
        // CR 701.24a: each denoted player still in the game shuffles their
        // own library, in APNAP order. Each library has its own random
        // stream, so the order changes no result.
        let mut children: Vec<_> = later_searchers(txn, &task, player, None)?
            .into_iter()
            .map(|player| EventGroup::Occurrence {
                proposed: ProposedEvent::ShuffleLibrary { player },
            })
            .collect();
        let group = match children.len() {
            0 => {
                return txn.complete_evaluated(
                    &task,
                    None,
                    [InstructionOutcome::Effect { actual: None }],
                );
            }
            1 => children.remove(0),
            _ => EventGroup::Ordered { children },
        };
        let cause = txn.instruction_cause(txn.kernel_root()?, block)?;
        let batch = txn.commit_batch(cause, group)?;
        let outcomes: Vec<_> = batch
            .occurrences
            .into_iter()
            .map(|occurrence| InstructionOutcome::Effect {
                actual: Some(occurrence.actual),
            })
            .collect();
        return txn.complete_evaluated(&task, None, outcomes);
    }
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
    maximum: u32,
    phase: SearchPhase,
    group: SearchGroup,
) -> Result<(), String> {
    task.stage = Stage::Step(StepProgress::Search {
        search: SearchProgress {
            chooser,
            from,
            maximum,
            phase,
            group,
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
            let mut bounds = measured_search_bounds(txn, task, chooser, search, progress.maximum)?;
            if let Some(group) = &search.group {
                txn.grouped_search_offer(chooser, group, found, &mut bounds)?;
            }
            if ordered_selection(search) {
                return Ok(Some(txn.order(
                    chooser,
                    Reason::OrderLibraryTop,
                    objects(&bounds.candidates),
                    bounds.maximum as u32,
                )));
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
        SearchPhase::Settle { .. } => None,
        SearchPhase::Entry { found, answers, .. } => txn
            .search_entry_question(chooser, &search.to, found, answers)?
            .map(|question| txn.entry_question_decision(chooser, question)),
    })
}
fn step_search(txn: &mut RulesTxn, task: Task, progress: SearchProgress) -> Result<(), String> {
    let SearchProgress {
        chooser,
        from,
        maximum,
        phase,
        group,
    } = progress;
    let input = txn.rules_mut().pending.take();
    if !txn.is_live(chooser) {
        // CR 800.4a: a departed searcher's cards left with them; the next
        // searcher, or the next owner with entry questions, continues.
        if txn.search_operands(&task)?.0.is_group() {
            return match phase {
                SearchPhase::Entry { .. } => {
                    let search = txn.search_operands(&task)?.1.clone();
                    next_entry(txn, task, Some(chooser), maximum, &search, group)
                }
                _ => next_searcher(txn, task, Some(chooser), maximum, group),
            };
        }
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
            let bounds = measured_search_bounds(txn, &task, chooser, &search, maximum)?;
            if !txn.valid_search_answer(chooser, &search, &bounds, &found)? {
                return Err("invalid search answer".into());
            }
            if search.group.is_some() && !stop && found.len() < bounds.maximum {
                return txn.suspend_search(
                    task,
                    chooser,
                    from,
                    maximum,
                    SearchPhase::Pick { found },
                    group,
                );
            }
            txn.complete_search(task, chooser, maximum, found, group)
        }
        SearchPhase::Split { mut found } => {
            let chosen = input.ok_or("missing search split")?.object()?;
            match found.iter().position(|card| *card == chosen) {
                Some(index) => found.swap(0, index),
                None => return Err("search split answer is outside the found cards".into()),
            }
            txn.route_found_cards(task, chooser, maximum, &search, found.to_vec())
        }
        SearchPhase::Settle { found } => {
            txn.settle_found_cards(&task, chooser, &search, &found, &EntryAnswers::default())
        }
        SearchPhase::Entry { found, mut answers } => {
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
            txn.continue_search_entry(task, chooser, maximum, &search, found, answers, group)
        }
    }
}
/// CR 401.4: an ordered selection names the new top card first. A
/// library search that shuffles around a single find has no such order.
fn ordered_selection(search: &SearchSpec) -> bool {
    search.from == SelectionZone::Hand && search.to == Destination::OwnerLibraryTop
}
fn complete_search(
    txn: &mut RulesTxn,
    task: Task,
    chooser: PlayerId,
    maximum: u32,
    found: Vec<ObjectId>,
    mut group: SearchGroup,
) -> Result<(), String> {
    let (player, search) = txn.search_operands(&task)?;
    let (is_group, search) = (player.is_group(), search.clone());
    if is_group {
        // CR 101.4a: the pick stays face down in its library until every
        // searcher has picked.
        let found = order_found_cards(txn, &search, found)?;
        if !found.is_empty() {
            group.found.push((chooser, found));
        }
        return next_searcher(txn, task, Some(chooser), maximum, group);
    }
    if ordered_selection(&search) {
        return txn.route_found_cards(task, chooser, maximum, &search, found);
    }
    let found = order_found_cards(txn, &search, found)?;
    if search.reveal && !found.is_empty() {
        txn.commit(
            ProposedEvent::RevealFound {
                player: chooser,
                objects: found.clone(),
                source: txn.entry(txn.kernel_root()?.stack_id)?.source,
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
            maximum,
            SearchPhase::Split {
                found: [*first, *second],
            },
            SearchGroup::default(),
        );
    }
    txn.route_found_cards(task, chooser, maximum, &search, found)
}

fn order_found_cards(
    txn: &RulesTxn,
    search: &SearchSpec,
    mut found: Vec<ObjectId>,
) -> Result<Vec<ObjectId>, String> {
    if matches!(search.to, Destination::Battlefield { .. })
        && search.from != SelectionZone::Graveyard
    {
        // CR 701.23, 614.12: the found set has no printed order. Use the
        // disclosure order for individual entry offers as well as arrival.
        actuals::unordered_visibility_order(txn, found.into_iter())
    } else {
        found.sort();
        Ok(found)
    }
}
fn search_cause(txn: &RulesTxn, task: &Task) -> Result<BatchCause, String> {
    let (_, block) = txn.node_at(task)?;
    Ok(txn.instruction_cause(txn.kernel_root()?, block)?)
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
        let source = txn.entry(txn.kernel_root()?.stack_id)?.source_id()?;
        for occurrence in &batch.occurrences {
            if let Some(movement) = &occurrence.actual.movement
                && movement.destination == Zone::Exile
            {
                let moved = Some(occurrence.id.clone());
                txn.link_exile_return(source, movement.successor, moved, true);
            }
        }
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
fn settle_group(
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
    let locked = mtg_contracts::kir::Amount::fixed(i64::from(maximum));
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
    let locked = mtg_contracts::kir::Amount::fixed(i64::from(maximum));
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
