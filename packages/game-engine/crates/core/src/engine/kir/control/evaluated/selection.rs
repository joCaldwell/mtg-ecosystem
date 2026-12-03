//! A checked step owns its captured prefix and all answers until settlement.
//! Ordering the whole capture and selecting into hand share the same task,
//! projection, response checks and completion (CR 401.2, 401.4, 608.2c–d).
//! Only an explicit reveal publishes identities, and commander redirects precede
//! the grouped move without releasing the captured complement (CR 701.20e, 903.9b).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;
use mtg_contracts::kir::LookSelection;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::engine) struct CapturedSelection {
    pub(in crate::engine) chooser: PlayerId,
    pub(in crate::engine) pool: Vec<ObjectId>,
    phase: SelectionPhase,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "phase", rename_all = "snake_case", deny_unknown_fields)]
enum SelectionPhase {
    Pick,
    Order {
        selected: Vec<ObjectId>,
    },
    Redirect {
        selected: Vec<ObjectId>,
        ordered: Vec<ObjectId>,
        choices: Vec<(ObjectId, bool)>,
    },
}

impl RulesTxn {
    #[inline]
    pub(in crate::engine::kir::control) fn begin_captured_selection(
        &mut self,
        task: Task,
        player: &PlayerExpr,
        amount: &Amount,
        selection: Option<&LookSelection>,
    ) -> Result<(), String> {
        begin_captured_selection(self, task, player, amount, selection)
    }

    #[inline]
    pub(super) fn captured_chooser(
        &self,
        task: &Task,
        player: &PlayerExpr,
    ) -> Result<Option<PlayerId>, String> {
        captured_chooser(self, task, player)
    }

    #[inline]
    pub(super) fn read_captured_prefix(
        &self,
        task: &Task,
        chooser: PlayerId,
        amount: &Amount,
        selection: Option<&LookSelection>,
    ) -> Result<Vec<ObjectId>, String> {
        read_captured_prefix(self, task, chooser, amount, selection)
    }

    #[inline]
    fn captured_spec<'a>(
        &'a self,
        task: &Task,
    ) -> Result<(&'a PlayerExpr, &'a Amount, Option<&'a LookSelection>), String> {
        captured_spec(self, task)
    }

    #[inline]
    fn suspend_selection(&mut self, task: Task, captured: CapturedSelection) -> Result<(), String> {
        suspend_selection(self, task, captured)
    }

    #[inline]
    fn selection_candidates(
        &self,
        captured: &CapturedSelection,
        spec: &LookSelection,
    ) -> (Vec<ObjectId>, usize, usize) {
        selection_candidates(self, captured, spec)
    }

    #[inline]
    fn selection_commanders(&self, selected: &[ObjectId]) -> impl Iterator<Item = ObjectId> {
        selection_commanders(self, selected)
    }

    #[inline]
    pub(in crate::engine::kir::control) fn captured_request(
        &self,
        task: &Task,
        captured: &CapturedSelection,
    ) -> Result<Decision<Rules>, String> {
        captured_request(self, task, captured)
    }

    #[inline]
    pub(in crate::engine::kir::control) fn step_captured_selection(
        &mut self,
        task: Task,
        captured: CapturedSelection,
        block: u32,
    ) -> Result<(), String> {
        step_captured_selection(self, task, captured, block)
    }

    #[inline]
    pub(in crate::engine::kir::control) fn validate_captured_selection(
        &self,
        task: &Task,
        captured: &CapturedSelection,
    ) -> Result<(), String> {
        validate_captured_selection(self, task, captured)
    }

    #[inline]
    pub(in crate::engine) fn active_captured_selection(
        &self,
    ) -> Option<(&Task, &CapturedSelection)> {
        active_captured_selection(self)
    }

    #[inline]
    pub(in crate::engine) fn captured_reveals(
        &self,
    ) -> Result<Option<(PlayerId, &[ObjectId])>, String> {
        captured_reveals(self)
    }

    #[inline]
    fn commit_look_selection(
        &mut self,
        task: &Task,
        captured: CapturedSelection,
        block: u32,
        spec: &LookSelection,
    ) -> Result<(), String> {
        commit_look_selection(self, task, captured, block, spec)
    }

    /// CR 401.2, 701.20e: the completed reorder retains the exact private
    /// prefix so that state validation can check the permutation after
    /// later instructions change that library.
    #[inline]
    pub(in crate::engine) fn validate_library_reorder_outcome(
        &self,
        frame: &Resolving,
        instruction: Option<&Instruction>,
        outcome: &InstructionOutcome,
    ) -> Result<(), String> {
        validate_library_reorder_outcome(self, frame, instruction, outcome)
    }

    /// CR 401.4, 701.20e: a completed selection can retain its bottomed
    /// complement or, if empty, a singleton movement or no specialist leaf.
    #[inline]
    pub(in crate::engine) fn validate_look_selection_outcome(
        &self,
        frame: &Resolving,
        instruction: &Instruction,
        outcome: &InstructionOutcome,
    ) -> Result<(), String> {
        validate_look_selection_outcome(self, frame, instruction, outcome)
    }
}

fn begin_captured_selection(
    txn: &mut RulesTxn,
    task: Task,
    player: &PlayerExpr,
    amount: &Amount,
    selection: Option<&LookSelection>,
) -> Result<(), String> {
    let chooser = txn.captured_chooser(&task, player)?;
    let outcome = match chooser {
        Some(chooser) if txn.is_live(chooser) => {
            let pool = txn.read_captured_prefix(&task, chooser, amount, selection)?;
            if !pool.is_empty() {
                return txn.suspend_selection(
                    task,
                    CapturedSelection {
                        chooser,
                        pool,
                        phase: if selection.is_some() {
                            SelectionPhase::Pick
                        } else {
                            // Even a singleton is a mandatory private look.
                            SelectionPhase::Order { selected: vec![] }
                        },
                    },
                );
            }
            InstructionOutcome::Effect { actual: None }
        }
        Some(player) => InstructionOutcome::PlayerActionSkipped { player },
        None => InstructionOutcome::Effect { actual: None },
    };
    txn.complete_evaluated(&task, None, [outcome])
}
fn captured_chooser(
    txn: &RulesTxn,
    task: &Task,
    player: &PlayerExpr,
) -> Result<Option<PlayerId>, String> {
    match txn.denoted_players(task, player)? {
        Resolved::Present(players) if players.len() == 1 => Ok(players.first().copied()),
        Resolved::Present(_) => Err("captured selection requires one chooser".into()),
        Resolved::Absent(_) => Ok(None),
    }
}
fn read_captured_prefix(
    txn: &RulesTxn,
    task: &Task,
    chooser: PlayerId,
    amount: &Amount,
    selection: Option<&LookSelection>,
) -> Result<Vec<ObjectId>, String> {
    let Resolved::Present(amount) = txn.evaluated_amount(task, amount)? else {
        return Err("captured selection requires a count".into());
    };
    if selection.is_some() {
        txn.library_cards_prefix(chooser, &amount)
    } else {
        txn.library_prefix(chooser, &amount)
    }
}
fn captured_spec<'a>(
    txn: &'a RulesTxn,
    task: &Task,
) -> Result<(&'a PlayerExpr, &'a Amount, Option<&'a LookSelection>), String> {
    let Node::Do(verb) = txn.node_at(task)?.0 else {
        return Err("missing captured selection".into());
    };
    let Some((
        _,
        Evaluated::CapturedPrefix {
            player,
            amount,
            selection,
        },
    )) = verb.evaluated()
    else {
        return Err("missing captured selection operands".into());
    };
    Ok((player, amount, selection))
}
fn suspend_selection(
    txn: &mut RulesTxn,
    mut task: Task,
    captured: CapturedSelection,
) -> Result<(), String> {
    task.stage = Stage::Step(StepProgress::SelectCaptured { captured });
    txn.install_kernel(task);
    Ok(())
}
fn selection_candidates(
    txn: &RulesTxn,
    captured: &CapturedSelection,
    spec: &LookSelection,
) -> (Vec<ObjectId>, usize, usize) {
    let eligible: Vec<_> = captured
        .pool
        .iter()
        .copied()
        .filter(|id| {
            txn.current(*id).is_ok_and(|object| {
                crate::query::matches_pred(
                    &txn.object_facts(object),
                    captured.chooser,
                    &spec.filter,
                )
                .is_yes()
            })
        })
        .collect();
    let maximum = (spec.maximum as usize).min(eligible.len());
    (eligible, if spec.optional { 0 } else { maximum }, maximum)
}
fn selection_commanders(txn: &RulesTxn, selected: &[ObjectId]) -> impl Iterator<Item = ObjectId> {
    selected
        .iter()
        .copied()
        .filter(|id| txn.state.rules.commanders.history(id.card).is_some())
}
fn captured_request(
    txn: &RulesTxn,
    task: &Task,
    captured: &CapturedSelection,
) -> Result<Decision<Rules>, String> {
    let (_, _, spec) = txn.captured_spec(task)?;
    let chooser = captured.chooser;
    let candidates = |objects: Vec<ObjectId>| {
        objects
            .into_iter()
            .map(|object| Candidate::Object { object })
            .collect()
    };
    Ok(match &captured.phase {
        SelectionPhase::Pick => {
            let spec = spec.ok_or("missing selection bounds")?;
            let (eligible, min, max) = txn.selection_candidates(captured, spec);
            txn.pick(
                chooser,
                Reason::LookChooseHand,
                candidates(eligible),
                min as u32,
                max as u32,
            )
        }
        SelectionPhase::Order { selected } => {
            let remaining = RulesTxn::rest(&captured.pool, selected);
            let count = remaining.len() as u32;
            let reason = if spec.is_some() {
                Reason::OrderLibraryBottom
            } else {
                Reason::OrderLibraryTop
            };
            txn.order(chooser, reason, candidates(remaining), count)
        }
        SelectionPhase::Redirect {
            selected, choices, ..
        } => {
            let commander = txn
                .selection_commanders(selected)
                .nth(choices.len())
                .ok_or("missing selected commander")?;
            txn.commander_decision(commander, Zone::Hand { owner: chooser }, vec![])
        }
    })
}
fn step_captured_selection(
    txn: &mut RulesTxn,
    task: Task,
    mut captured: CapturedSelection,
    block: u32,
) -> Result<(), String> {
    let input = txn.rules_mut().pending.take();
    let chooser = captured.chooser;
    if !txn.is_live(chooser) {
        return txn.complete_evaluated(
            &task,
            None,
            [InstructionOutcome::PlayerActionSkipped { player: chooser }],
        );
    }
    let input = input.ok_or("missing captured selection answer")?;
    if input.player != chooser {
        return Err("captured selection chooser invariant".into());
    }
    let spec = txn.captured_spec(&task)?.2.cloned();
    match captured.phase {
        SelectionPhase::Pick => {
            let spec = spec.as_ref().ok_or("missing selection bounds")?;
            let chosen = input.objects()?;
            let (eligible, min, max) = txn.selection_candidates(&captured, spec);
            if !(min..=max).contains(&chosen.len()) || !RulesTxn::subset(&eligible, &chosen) {
                return Err("invalid captured selection answer".into());
            }
            // The answer denotes a subset, so its serialization order
            // cannot change the order of reveals or commander questions.
            let selected = RulesTxn::rest(&captured.pool, &RulesTxn::rest(&captured.pool, &chosen));
            if spec.reveal && !selected.is_empty() {
                txn.commit(
                    ProposedEvent::RevealFound {
                        player: chooser,
                        objects: selected.clone(),
                    },
                    txn.instruction_cause(txn.kernel_root()?, block)?,
                )?;
            }
            let ordered = RulesTxn::rest(&captured.pool, &selected);
            if !spec.random_bottom && ordered.len() > 1 {
                captured.phase = SelectionPhase::Order { selected };
                return txn.suspend_selection(task, captured);
            }
            captured.phase = SelectionPhase::Redirect {
                selected,
                ordered,
                choices: vec![],
            };
        }
        SelectionPhase::Order { selected } => {
            let ordered = input.objects()?;
            if !RulesTxn::same_cards(&RulesTxn::rest(&captured.pool, &selected), &ordered) {
                return Err("captured order must permute the offered cards".into());
            }
            if spec.is_none() {
                let actual = txn.commit(
                    ProposedEvent::ReorderLibraryTop {
                        player: chooser,
                        looked: captured.pool,
                        top: ordered,
                    },
                    txn.instruction_cause(txn.kernel_root()?, block)?,
                )?;
                return txn.complete_evaluated(
                    &task,
                    None,
                    [InstructionOutcome::Effect {
                        actual: Some(actual),
                    }],
                );
            }
            captured.phase = SelectionPhase::Redirect {
                selected,
                ordered,
                choices: vec![],
            };
        }
        SelectionPhase::Redirect {
            selected,
            ordered,
            mut choices,
        } => {
            let commander = txn
                .selection_commanders(&selected)
                .nth(choices.len())
                .ok_or("missing selected commander")?;
            choices.push((commander, input.flag(Flag::CommandZone)?));
            captured.phase = SelectionPhase::Redirect {
                selected,
                ordered,
                choices,
            };
        }
    }
    let SelectionPhase::Redirect {
        ref selected,
        ref choices,
        ..
    } = captured.phase
    else {
        return Err("missing captured selection settlement".into());
    };
    if txn
        .selection_commanders(selected)
        .nth(choices.len())
        .is_some()
    {
        return txn.suspend_selection(task, captured);
    }
    txn.commit_look_selection(
        &task,
        captured,
        block,
        &spec.ok_or("missing selection settlement")?,
    )
}
fn validate_captured_selection(
    txn: &RulesTxn,
    task: &Task,
    captured: &CapturedSelection,
) -> Result<(), String> {
    let (player, amount, spec) = txn.captured_spec(task)?;
    let chooser = captured.chooser;
    let pool = &captured.pool;
    let live = txn.is_live(chooser);
    let invalid = || "snapshot captured selection invariant".to_owned();
    if txn.captured_chooser(task, player)? != Some(chooser)
        || !txn.valid_looked(txn.kernel_root()?, chooser, pool, amount)?
        || (live && txn.read_captured_prefix(task, chooser, amount, spec)? != *pool)
    {
        return Err(invalid());
    }
    let valid_pick = |selected: &[ObjectId], spec: &LookSelection| {
        if !RulesTxn::subset(pool, selected)
            || RulesTxn::rest(pool, &RulesTxn::rest(pool, selected)) != selected
        {
            return false;
        }
        if live {
            let (eligible, min, max) = txn.selection_candidates(captured, spec);
            (min..=max).contains(&selected.len()) && RulesTxn::subset(&eligible, selected)
        } else {
            selected.len() <= spec.maximum as usize
        }
    };
    let valid = match (&captured.phase, spec) {
        (SelectionPhase::Pick, Some(_)) => true,
        (SelectionPhase::Order { selected }, None) => selected.is_empty(),
        (SelectionPhase::Order { selected }, Some(spec)) => {
            !spec.random_bottom && valid_pick(selected, spec) && pool.len() - selected.len() > 1
        }
        (
            SelectionPhase::Redirect {
                selected,
                ordered,
                choices,
            },
            Some(spec),
        ) => {
            let remaining = RulesTxn::rest(pool, selected);
            let mut commanders = txn.selection_commanders(selected);
            valid_pick(selected, spec)
                && (if spec.random_bottom {
                    remaining == *ordered
                } else {
                    RulesTxn::same_cards(&remaining, ordered)
                })
                && choices
                    .iter()
                    .all(|(answered, _)| commanders.next() == Some(*answered))
                && commanders.next().is_some()
        }
        _ => false,
    };
    if !valid {
        return Err(invalid());
    }
    Ok(())
}
fn active_captured_selection(txn: &RulesTxn) -> Option<(&Task, &CapturedSelection)> {
    let Frame::Kernel { task } = &txn.state.rules.frame else {
        return None;
    };
    let captured = task.captured_selection()?;
    txn.is_live(captured.chooser).then_some((task, captured))
}
fn captured_reveals(txn: &RulesTxn) -> Result<Option<(PlayerId, &[ObjectId])>, String> {
    let Some((task, captured)) = txn.active_captured_selection() else {
        return Ok(None);
    };
    let revealed = txn.captured_spec(task)?.2.is_some_and(|spec| spec.reveal);
    Ok(match &captured.phase {
        SelectionPhase::Order { selected } | SelectionPhase::Redirect { selected, .. }
            if revealed =>
        {
            Some((captured.chooser, selected))
        }
        _ => None,
    })
}
fn commit_look_selection(
    rules_txn: &mut RulesTxn,
    task: &Task,
    captured: CapturedSelection,
    block: u32,
    spec: &LookSelection,
) -> Result<(), String> {
    let CapturedSelection {
        chooser: player,
        pool,
        phase:
            SelectionPhase::Redirect {
                selected,
                ordered: bottom,
                choices,
            },
    } = captured
    else {
        return Err("missing captured partition".into());
    };
    let before_bottom = RulesTxn::rest(&pool, &selected);
    let moves: Vec<_> = selected
        .iter()
        .map(|object| ProposedEvent::Move {
            object: *object,
            destination: if choices.contains(&(*object, true)) {
                Zone::Command { owner: player }
            } else {
                Zone::Hand { owner: player }
            },
        })
        .collect();
    let mut children = vec![];
    match moves.as_slice() {
        [] => {}
        [one] => children.push(EventGroup::Occurrence {
            proposed: one.clone(),
        }),
        _ => children.push(EventGroup::Simultaneous { occurrences: moves }),
    }
    if !bottom.is_empty() {
        children.push(EventGroup::Occurrence {
            proposed: ProposedEvent::PutLibraryPrefixOnBottom {
                player,
                looked: before_bottom,
                bottom,
                random: spec.random_bottom,
            },
        });
    }
    let cause = rules_txn.instruction_cause(rules_txn.kernel_root()?, block)?;
    let (actual, journal) = rules_txn.with_actual_journal(|txn| {
        let result_at = vec![(children.len() - 1) as u32];
        let (group, path) = if children.len() == 1 {
            (children.pop().unwrap(), vec![])
        } else {
            (EventGroup::Ordered { children }, result_at)
        };
        let result = txn.commit_batch(cause, group)?;
        Ok(result.result(&path).cloned())
    })?;
    if spec.reveal {
        let hand: Vec<_> = journal
            .actuals
            .iter()
            .filter_map(|actual| {
                let movement = actual.zone_change()?;
                (movement.destination == (Zone::Hand { owner: player }))
                    .then_some(movement.successor)
            })
            .collect();
        if !hand.is_empty() {
            rules_txn.remember_revealed_hand(player, &hand)?;
        }
    }
    rules_txn.complete_evaluated(task, None, [InstructionOutcome::Effect { actual }])
}
fn validate_library_reorder_outcome(
    txn: &RulesTxn,
    frame: &Resolving,
    instruction: Option<&Instruction>,
    outcome: &InstructionOutcome,
) -> Result<(), String> {
    let invalid = || "snapshot completed library reorder invariant".to_owned();
    let result = match outcome {
        InstructionOutcome::Effect {
            actual:
                Some(EventFacts {
                    player: Some(player),
                    library:
                        Some(LibraryChange {
                            prefix: Some(LibraryPrefixChange::Top { looked, top }),
                            ..
                        }),
                    ..
                }),
        } => Some((player, looked, top)),
        InstructionOutcome::Damage {
            actual:
                Some(EventFacts {
                    library:
                        Some(LibraryChange {
                            prefix: Some(LibraryPrefixChange::Top { .. }),
                            ..
                        }),
                    ..
                }),
        }
        | InstructionOutcome::Life {
            actual:
                Some(EventFacts {
                    library:
                        Some(LibraryChange {
                            prefix: Some(LibraryPrefixChange::Top { .. }),
                            ..
                        }),
                    ..
                }),
        } => return Err(invalid()),
        InstructionOutcome::Kernel { outcomes } => {
            for child in outcomes {
                txn.validate_library_reorder_outcome(frame, None, child)?;
            }
            None
        }
        _ => None,
    };
    if let Some(Verb::ReorderLibraryTop { amount, .. }) = instruction.and_then(Instruction::verb) {
        let controller = txn.entry(frame.stack_id)?.controller;
        if let Some((player, looked, top)) = result {
            if *player == controller
                && txn.valid_looked(frame, *player, looked, amount)?
                && RulesTxn::same_cards(looked, top)
                && looked.iter().all(|id| {
                    txn.state.rules.objects.get(&id.card).map_or_else(
                        || !txn.is_live(*player),
                        |current| {
                            // A later move can create a successor. If the
                            // same incarnation lives, it still belongs to
                            // this library (CR 400.7).
                            current.id.incarnation > id.incarnation
                                || (current.id == *id
                                    && current.zone == (Zone::Library { owner: *player }))
                        },
                    )
                })
            {
                return Ok(());
            }
        } else if matches!(outcome, InstructionOutcome::Effect { actual: None })
            || matches!(outcome, InstructionOutcome::PlayerActionSkipped { player }
                    if *player == controller && !txn.is_live(*player))
        {
            return Ok(());
        }
        return Err(invalid());
    }
    if result.is_some() {
        return Err(invalid());
    }
    Ok(())
}
fn validate_look_selection_outcome(
    txn: &RulesTxn,
    frame: &Resolving,
    instruction: &Instruction,
    outcome: &InstructionOutcome,
) -> Result<(), String> {
    let result = match outcome {
        InstructionOutcome::Effect { actual } => actual.as_ref(),
        _ => None,
    };
    let Some(Verb::LookChooseHand {
        amount, selection, ..
    }) = instruction.verb()
    else {
        return if matches!(
            result,
            Some(EventFacts {
                library: Some(LibraryChange {
                    prefix: Some(LibraryPrefixChange::Bottom { .. }),
                    ..
                }),
                ..
            })
        ) {
            Err("snapshot bottom placement on another instruction".into())
        } else {
            Ok(())
        };
    };
    let player = txn.entry(frame.stack_id)?.controller;
    let prefix_size = txn.kernel_amount(frame, amount)?;
    let valid = match result {
        Some(EventFacts {
            player: Some(actor),
            library:
                Some(LibraryChange {
                    prefix: Some(LibraryPrefixChange::Bottom { looked, bottom }),
                    ..
                }),
            ..
        }) => {
            let count = Quantity::from(looked.len() as i64);
            *actor == player
                && txn.valid_looked(frame, player, looked, amount)?
                && (selection.optional || count < prefix_size)
                && RulesTxn::same_cards(looked, bottom)
        }
        Some(EventFacts {
            movement: Some(movement),
            ..
        }) => {
            movement.from == (Zone::Library { owner: player })
                && (movement.destination == (Zone::Hand { owner: player })
                    || (movement.destination == (Zone::Command { owner: player })
                        && txn
                            .state
                            .rules
                            .commanders
                            .history(movement.previous.card)
                            .is_some()))
        }
        None => {
            matches!(outcome, InstructionOutcome::Effect { actual: None })
                || matches!(outcome, InstructionOutcome::PlayerActionSkipped { player: actor }
                    if *actor == player && !txn.is_live(player))
        }
        _ => false,
    };
    if valid {
        Ok(())
    } else {
        Err("snapshot completed library selection invariant".into())
    }
}
