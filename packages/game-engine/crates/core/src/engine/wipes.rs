//! P6.10. Pinned rules-20260925.txt: CR 101.2, 104.4a, 107.3a/c,
//! 113.6g, 118.7a, 120.4, 202.3e, 601.2b/f,
//! 603.2c/10a, 608.2c/h, 611.2c, 614.1a/6, 701.8a, 903.9a/b, 514.2.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;

/// What a board-wide movement does with each member (CR 701.8, 400.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SetMove {
    Destroy,
    Exile,
    Hand,
}
// Set semantics: docs/game-engine-architecture.md#runtime-invariants.
// Shared resource bounds: docs/game-engine-architecture.md#capacity-faults.

impl RulesTxn {
    #[inline]
    pub(crate) fn stack_mana_value(&self, entry: &StackInstance) -> Result<Quantity, String> {
        stack_mana_value(self, entry)
    }

    // Before X is bound, the shared legality check evaluates all the
    // printed criteria except its upper bound (CR 601.2b-c).
    #[inline]
    pub(super) fn x_target_selection_minimum(&self) -> Result<Quantity, String> {
        x_target_selection_minimum(self)
    }

    // CR 601.2b-c: an exact X choice must leave that many legal objects.
    #[inline]
    pub(super) fn x_target_selection_limit(&self) -> Result<Option<Quantity>, String> {
        x_target_selection_limit(self)
    }

    #[inline]
    pub(super) fn bind_x(&mut self, cast: Casting) -> Result<(), String> {
        bind_x(self, cast)
    }

    // CR 608.2h: `objects` is the set as read when the instruction is performed.
    #[inline]
    pub(super) fn move_board_objects(
        &mut self,
        frame: Resolving,
        objects: Vec<ObjectId>,
        action: SetMove,
        block: u32,
        from_graveyards: bool,
    ) -> Result<(), String> {
        move_board_objects(self, frame, objects, action, block, from_graveyards)
    }

    #[inline]
    fn commit_board_moves(
        &mut self,
        frame: Resolving,
        objects: Vec<ObjectId>,
        action: SetMove,
        choices: Vec<(ObjectId, bool)>,
        block: u32,
        from_graveyards: bool,
    ) -> Result<(), String> {
        commit_board_moves(
            self,
            frame,
            objects,
            action,
            choices,
            block,
            from_graveyards,
        )
    }

    #[inline]
    fn commit_set_moves(
        &mut self,
        frame: Resolving,
        occurrences: Vec<ProposedEvent>,
        action: SetMove,
        block: u32,
    ) -> Result<(), String> {
        commit_set_moves(self, frame, occurrences, action, block)
    }

    #[inline]
    pub(super) fn continue_board_return(
        &mut self,
        frame: Resolving,
        objects: Vec<ObjectId>,
        remaining: Vec<ObjectId>,
        choices: Vec<(ObjectId, bool)>,
        source_block: u32,
    ) -> Result<(), String> {
        continue_board_return(self, frame, objects, remaining, choices, source_block)
    }

    #[inline]
    pub(super) fn validate_board_return(
        &self,
        frame: &Resolving,
        objects: &[ObjectId],
        remaining: &[ObjectId],
        choices: &[(ObjectId, bool)],
        block: u32,
    ) -> Result<(), String> {
        validate_board_return(self, frame, objects, remaining, choices, block)
    }
}

fn stack_mana_value(txn: &RulesTxn, entry: &StackInstance) -> Result<Quantity, String> {
    let mut q = txn
        .stack_definition(entry)?
        .characteristics
        .printed_mana_value();
    if let Some(x) = &entry.x {
        q.add(x);
    }
    Ok(q)
}
fn x_target_selection_minimum(txn: &RulesTxn) -> Result<Quantity, String> {
    let program = txn.program()?;
    let Some(spec) = program
        .targets
        .first()
        .filter(|spec| !program.has_optional_targets() && spec.mana_value_at_most_announced_x())
    else {
        return Ok(Quantity::zero());
    };
    let entry = txn.top()?;
    // With no qualifying card, target announcement rejects the cast.
    let mut least: Option<Quantity> = None;
    for object in txn.state.rules.objects.values() {
        if txn.object_target_legal_before_x(entry, object.id, spec)?
            && let Some(value) = txn.graveyard_mana_value(object.id)
        {
            least = Some(least.map_or(value.clone(), |l| l.min(value)));
        }
    }
    Ok(least.unwrap_or_else(Quantity::zero))
}
fn x_target_selection_limit(txn: &RulesTxn) -> Result<Option<Quantity>, String> {
    let program = txn.program()?;
    if program.variable_target_count() != Some(mtg_contracts::kir::VariableTargetCount::ExactlyX) {
        return Ok(None);
    }
    let entry = txn.top()?;
    let spec = &program.targets[0];
    let mut eligible = 0usize;
    for object in txn.state.rules.objects.values() {
        eligible += usize::from(txn.object_target_legal_before_x(entry, object.id, spec)?);
    }
    Ok(Some(
        i64::try_from(eligible)
            .map_err(|_| "target choice limit")?
            .into(),
    ))
}
fn bind_x(txn: &mut RulesTxn, cast: Casting) -> Result<(), String> {
    let input = txn.rules_mut().pending.take().ok_or("missing X input")?;

    let Answer::Number { value } = input.answer.clone() else {
        return Err("X response invariant".into());
    };
    let top = txn.rules_mut().stack.last_mut().ok_or("missing X spell")?;
    if top.x.is_some() {
        return Err("X already announced".into());
    }
    top.x = Some(value.clone());

    let stack_id = top.id;
    txn.record_event(Event::XAnnounced {
        stack_id,
        player: input.player,
        value,
    })?;
    txn.continue_announcement(cast)?;
    Ok(())
}
fn move_board_objects(
    txn: &mut RulesTxn,
    frame: Resolving,
    objects: Vec<ObjectId>,
    action: SetMove,
    block: u32,
    from_graveyards: bool,
) -> Result<(), String> {
    if action == SetMove::Hand {
        let mut remaining = vec![];
        for n in 0..4 {
            let p = PlayerId((txn.state.rules.turn_owner.0 + n) % 4);
            remaining.extend(objects.iter().copied().filter(|o| {
                txn.state.rules.cards[&o.card].owner == p
                    && txn.state.rules.commanders.history(o.card).is_some()
            }));
        }
        return txn.continue_board_return(frame, objects, remaining, vec![], block);
    }
    txn.commit_board_moves(frame, objects, action, vec![], block, from_graveyards)
}
fn commit_board_moves(
    txn: &mut RulesTxn,
    frame: Resolving,
    objects: Vec<ObjectId>,
    action: SetMove,
    choices: Vec<(ObjectId, bool)>,
    block: u32,
    from_graveyards: bool,
) -> Result<(), String> {
    let occurrences = objects
        .into_iter()
        .filter(|o| {
            txn.current(*o).is_ok_and(|o| {
                if from_graveyards {
                    matches!(o.zone, Zone::Graveyard { .. })
                } else {
                    o.present_on_battlefield()
                }
            })
        })
        .map(|object| {
            let owner = txn.state.rules.cards[&object.card].owner;
            match action {
                SetMove::Destroy => ProposedEvent::DestroyPermanent { object },
                SetMove::Exile => ProposedEvent::Move {
                    object,
                    destination: Zone::Exile,
                },
                SetMove::Hand => ProposedEvent::Move {
                    object,
                    destination: if choices.contains(&(object, true)) {
                        Zone::Command { owner }
                    } else {
                        Zone::Hand { owner }
                    },
                },
            }
        })
        .collect::<Vec<_>>();
    txn.commit_set_moves(frame, occurrences, action, block)
}
fn commit_set_moves(
    txn: &mut RulesTxn,
    frame: Resolving,
    occurrences: Vec<ProposedEvent>,
    action: SetMove,
    block: u32,
) -> Result<(), String> {
    if !occurrences.is_empty() && action == SetMove::Destroy {
        return txn.settle_event_batch(
            txn.instruction_cause(&frame, block)?,
            occurrences,
            BatchCompletion::Instruction { frame },
        );
    }
    let mut movements = vec![];
    if !occurrences.is_empty() {
        let batch = txn.commit_batch(
            txn.instruction_cause(&frame, block)?,
            EventGroup::Simultaneous { occurrences },
        )?;
        for r in batch.occurrences {
            if let EventFacts {
                movement: Some(movement),
                ..
            } = r.actual
            {
                movements.push(movement);
            }
        }
    }
    txn.finish_instruction(
        frame,
        InstructionOutcome::SetMoved {
            movements,
            destroyed_creatures: 0,
        },
    )
}
fn continue_board_return(
    txn: &mut RulesTxn,
    frame: Resolving,
    objects: Vec<ObjectId>,
    mut remaining: Vec<ObjectId>,
    choices: Vec<(ObjectId, bool)>,
    source_block: u32,
) -> Result<(), String> {
    remaining.retain(|o| {
        txn.current(*o).is_ok_and(|v| v.zone == Zone::Battlefield)
            && txn.is_live(txn.state.rules.cards[&o.card].owner)
    });
    if let Some(object) = remaining.first().copied() {
        txn.rules_mut().frame = Frame::CommanderReturn {
            object,
            destination: Zone::Hand {
                owner: txn.state.rules.cards[&object.card].owner,
            },
            continuation: CommanderContinuation::BoardReturn {
                frame,
                objects,
                remaining,
                choices,
                source_block,
            },
        };
        Ok(())
    } else {
        txn.commit_board_moves(frame, objects, SetMove::Hand, choices, source_block, false)
    }
}
fn validate_board_return(
    txn: &RulesTxn,
    frame: &Resolving,
    objects: &[ObjectId],
    remaining: &[ObjectId],
    choices: &[(ObjectId, bool)],
    block: u32,
) -> Result<(), String> {
    txn.validate_resolving(frame)?;
    let entry = txn.entry(frame.stack_id)?;
    let instruction = txn
        .program_for(entry)?
        .instructions
        .get(frame.cursor as usize);
    let valid_source = match instruction {
        Some(
            kernel!(MoveCapturedPermanent {
                to: mtg_contracts::kir::CapturedPermanentDestination::OwnersHand,
            } @ source_block),
        ) => {
            *source_block == block
                && {
                    let captured = txn.captured_battlefield_objects(frame)?;
                    objects.len() == captured.len()
                        && objects.iter().all(|object| captured.contains(object))
                }
        }
        _ => false,
    };
    if !valid_source
        || objects.len() > txn.event_group_limit()
        || objects.iter().collect::<BTreeSet<_>>().len() != objects.len()
        || remaining.iter().any(|o| !objects.contains(o))
        || choices
            .iter()
            .any(|(o, _)| !objects.contains(o) || remaining.contains(o))
    {
        return Err("invalid mass return continuation".into());
    }
    Ok(())
}
