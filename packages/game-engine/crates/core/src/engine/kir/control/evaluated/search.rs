//! A checked search owns its picks and entry answers until settlement.
//! Library candidates use object order, independent of library position
//! (CR 401.2, 701.23a). Printed reveals precede settlement, each found
//! commander's owner chooses its destination, and the found group moves
//! together (CR 701.23e, 903.9b). A departing chooser's answer is withdrawn
//! before it can move their cards (CR 800.4a).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
//!
//! - `settle`: found-card routing, entry-question handling, and single or group settlement.
//! - `validate`: search visibility queries and snapshot invariant validation.
use super::*;
use crate::engine::kir::exec::library::{EntryReveals, SearchBounds};
use mtg_contracts::kir::{SearchSpec, SelectionZone};

mod settle;
mod validate;

use settle::settle_group;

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

    /// The cards found so far and the most there may be, of a grouped
    /// search asking for its next card (CR 701.23a).
    pub(in crate::engine) fn grouped_search_progress(&self) -> Option<(&[ObjectId], u32)> {
        let task = self.active_kernel_task()?;
        let Stage::Step(StepProgress::Search { search }) = &task.stage else {
            return None;
        };
        let SearchPhase::Pick { found } = &search.phase else {
            return None;
        };
        self.search_operands(task).ok()?.1.group.as_ref()?;
        Some((found, search.maximum))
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
        if let Some(object) = top {
            if search.reveal {
                txn.remember_revealed_library_top(object);
            } else {
                // CR 701.23a: the searcher alone knows what they put there.
                txn.remember_looked_library_cards(chooser, &[object]);
            }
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
