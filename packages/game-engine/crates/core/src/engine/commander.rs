use super::*;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "continuation", rename_all = "snake_case", deny_unknown_fields)]
pub enum CommanderContinuation {
    BoardReturn {
        frame: Resolving,
        objects: Vec<ObjectId>,
        remaining: Vec<ObjectId>,
        choices: Vec<(ObjectId, bool)>,
        source_block: u32,
    },
    SpellMove {
        frame: Resolving,
        source_block: u32,
    },
    ResolutionDraw {
        resume: FrameLink,
    },
    Draw {
        player: PlayerId,
        remaining: Quantity,
    },
    StateBased {
        resume: FrameLink,
    },
    StateBasedBatch {
        remaining: Vec<ObjectId>,
        choices: Vec<(ObjectId, bool)>,
        resume: FrameLink,
    },
}

impl RulesTxn {
    #[inline]
    pub(super) fn previous_commander_choices(&self) -> Vec<(ObjectId, bool)> {
        previous_commander_choices(self)
    }

    #[inline]
    pub(super) fn visible_commander_choices(
        &self,
        viewer: PlayerId,
    ) -> Result<Vec<VisibleCommanderReturnChoice>, String> {
        visible_commander_choices(self, viewer)
    }

    #[inline]
    pub(super) fn commander_designation(
        &self,
        viewer: PlayerId,
        card: CardId,
    ) -> Result<String, String> {
        commander_designation(self, viewer, card)
    }

    // CR 903.8 / 601.2f: use completed prior command-origin casts of this
    // physical commander by this caster. Pinned official rules:
    // https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
    #[inline]
    pub(crate) fn casting_cost(
        &self,
        source: ObjectId,
        caster: PlayerId,
        from: Zone,
        x: Option<&Quantity>,
        without_mana_cost: bool,
        ordinary_graveyard: bool,
    ) -> Result<ManaCost, String> {
        casting_cost(
            self,
            source,
            caster,
            from,
            x,
            without_mana_cost,
            ordinary_graveyard,
        )
    }

    // CR 903.9a / 704.3: consume a fresh graveyard/exile incarnation's next
    // SBA opportunity even if declined. Historical pools permit at most one.
    // Match pods preserve every simultaneous fresh opportunity and process
    // owner choices APNAP before one simultaneous move wave and trigger placement.
    #[inline]
    pub(crate) fn offer_commander_sba(&mut self, resume: Frame) -> Result<bool, String> {
        offer_commander_sba(self, resume)
    }

    // CR 903.9b applies from any zone, including drawing a tucked commander.
    // No library row becomes visible and no hidden object handle is minted.
    #[inline]
    pub(super) fn offer_commander_draw(
        &mut self,
        player: PlayerId,
        card: CardId,
        remaining: &Quantity,
    ) -> Result<bool, String> {
        offer_commander_draw(self, player, card, remaining)
    }

    #[inline]
    pub(super) fn answer_commander_return(
        &mut self,
        object: ObjectId,
        destination: Zone,
        continuation: CommanderContinuation,
    ) -> Result<(), String> {
        answer_commander_return(self, object, destination, continuation)
    }

    #[inline]
    fn resume_commander_return(
        &mut self,
        object: ObjectId,
        destination: Zone,
        continuation: CommanderContinuation,
        to_command: bool,
    ) -> Result<(), String> {
        resume_commander_return(self, object, destination, continuation, to_command)
    }

    #[inline]
    pub(super) fn revalidate_commander_departure(&mut self) -> Result<(), String> {
        revalidate_commander_departure(self)
    }

    #[inline]
    pub(super) fn validate_commander_state(&self) -> Result<(), String> {
        validate_commander_state(self)
    }
}

fn previous_commander_choices(txn: &RulesTxn) -> Vec<(ObjectId, bool)> {
    match &txn.state.rules.frame {
        Frame::CommanderReturn {
            continuation:
                CommanderContinuation::StateBasedBatch { choices, .. }
                | CommanderContinuation::BoardReturn { choices, .. },
            ..
        } => choices.clone(),
        _ => vec![],
    }
}
fn visible_commander_choices(
    txn: &RulesTxn,
    viewer: PlayerId,
) -> Result<Vec<VisibleCommanderReturnChoice>, String> {
    txn.previous_commander_choices()
        .into_iter()
        .map(|(id, to_command)| {
            Ok(VisibleCommanderReturnChoice {
                designation: txn.commander_designation(viewer, id.card)?,
                owner: txn
                    .state
                    .rules
                    .cards
                    .get(&id.card)
                    .ok_or("missing commander choice card")?
                    .owner,
                to_command,
            })
        })
        .collect()
}
fn commander_designation(txn: &RulesTxn, viewer: PlayerId, card: CardId) -> Result<String, String> {
    txn.state
        .rules
        .commanders
        .records
        .keys()
        .position(|id| *id == card)
        .map(|index| format!("v{}-c{index}", viewer.0))
        .ok_or_else(|| "physical card is not designated".into())
}
fn casting_cost(
    txn: &RulesTxn,
    source: ObjectId,
    caster: PlayerId,
    from: Zone,
    x: Option<&Quantity>,
    without_mana_cost: bool,
    ordinary_graveyard: bool,
) -> Result<ManaCost, String> {
    let lock = txn.cost_lock_inputs(source, caster, from)?;
    txn.construct_spell_cost(
        source,
        from,
        x,
        costs::SpellCostChoices {
            without_mana_cost,
            ordinary_graveyard,
            ..Default::default()
        },
        None,
        &lock,
    )
}
fn offer_commander_sba(txn: &mut RulesTxn, resume: Frame) -> Result<bool, String> {
    let eligible = txn
        .state
        .rules
        .commander_returns
        .iter()
        .copied()
        .find(|id| {
            txn.current(*id)
                .is_ok_and(|o| matches!(o.zone, Zone::Graveyard { .. } | Zone::Exile))
                && txn.is_live(txn.state.rules.cards[&id.card].owner)
        });
    if txn.state.rules.commander_returns.len() > 1 {
        let mut objects = txn
            .state
            .rules
            .commander_returns
            .iter()
            .copied()
            .filter(|id| {
                txn.current(*id)
                    .is_ok_and(|o| matches!(o.zone, Zone::Graveyard { .. } | Zone::Exile))
                    && txn.is_live(txn.state.rules.cards[&id.card].owner)
            })
            .collect::<Vec<_>>();
        objects.sort_by_key(|id| {
            (
                (txn.state.rules.cards[&id.card].owner.0 + 4 - txn.state.rules.turn_owner.0) % 4,
                *id,
            )
        });
        txn.rules_mut().commander_returns.clear();
        if !objects.is_empty() {
            let object = objects.remove(0);
            txn.rules_mut().frame = Frame::CommanderReturn {
                object,
                destination: txn.current(object)?.zone,
                continuation: CommanderContinuation::StateBasedBatch {
                    remaining: objects,
                    choices: vec![],
                    resume: txn.save_frame(resume),
                },
            };
            return Ok(true);
        }
        return Ok(false);
    }
    txn.rules_mut().commander_returns.clear();
    if let Some(object) = eligible {
        txn.rules_mut().frame = Frame::CommanderReturn {
            object,
            destination: txn.current(object)?.zone,
            continuation: CommanderContinuation::StateBased {
                resume: txn.save_frame(resume),
            },
        };
        Ok(true)
    } else {
        Ok(false)
    }
}
fn offer_commander_draw(
    txn: &mut RulesTxn,
    player: PlayerId,
    card: CardId,
    remaining: &Quantity,
) -> Result<bool, String> {
    if txn.state.rules.commanders.history(card).is_none() {
        return Ok(false);
    }
    let object = txn.object_id(card).ok_or("missing commander draw source")?;
    if txn.current(object)?.zone != (Zone::Library { owner: player }) {
        return Err("commander draw source invariant".into());
    }
    txn.rules_mut().frame = Frame::CommanderReturn {
        object,
        destination: Zone::Hand { owner: player },
        continuation: CommanderContinuation::Draw {
            player,
            remaining: remaining.clone(),
        },
    };
    Ok(true)
}
fn answer_commander_return(
    txn: &mut RulesTxn,
    object: ObjectId,
    destination: Zone,
    continuation: CommanderContinuation,
) -> Result<(), String> {
    let input = txn
        .rules_mut()
        .pending
        .take()
        .ok_or("missing commander return choice")?;
    let to_command = input.flag(Flag::CommandZone)?;
    if input.player != txn.state.rules.cards[&object.card].owner {
        return Err("commander return owner invariant".into());
    }
    txn.resume_commander_return(object, destination, continuation, to_command)
}
fn resume_commander_return(
    txn: &mut RulesTxn,
    object: ObjectId,
    destination: Zone,
    continuation: CommanderContinuation,
    to_command: bool,
) -> Result<(), String> {
    let owner = txn.state.rules.cards[&object.card].owner;
    let present = txn.current(object).is_ok() && txn.is_live(owner);
    let actual_destination = if to_command {
        Zone::Command { owner }
    } else {
        destination
    };
    match continuation {
        CommanderContinuation::BoardReturn {
            frame,
            objects,
            mut remaining,
            mut choices,
            source_block,
        } => {
            if remaining.first() != Some(&object) {
                return Err("mass return choice order".into());
            }
            remaining.remove(0);
            if present {
                choices.push((object, to_command));
            }
            txn.continue_board_return(frame, objects, remaining, choices, source_block)?;
        }
        CommanderContinuation::SpellMove {
            frame,
            source_block,
        } => {
            // CR 400.3, 903.9b: the object a resolution choice selected.
            let outcome = if !present {
                InstructionOutcome::ObjectNoLongerPresent { target: object }
            } else {
                let cause = txn.instruction_cause(&frame, source_block)?;
                InstructionOutcome::Moved {
                    movement: txn.move_instruction_object(object, actual_destination, cause)?,
                }
            };
            txn.finish_instruction(frame, outcome)?;
        }
        CommanderContinuation::ResolutionDraw { resume } => {
            txn.finish_commander_draw(resume, present.then_some(to_command))?;
        }
        CommanderContinuation::Draw { player, remaining } => {
            if present {
                txn.finish_turn_draw_attempt(player, remaining, to_command)?;
            } else {
                txn.grant_turn_priority()?;
            }
        }
        CommanderContinuation::StateBasedBatch {
            mut remaining,
            mut choices,
            resume,
        } => {
            // CR101.4/101.4b and704.3: APNAP choices are public in sequence,
            // but no commander moves until every applicable owner chose.
            if present {
                choices.push((object, to_command));
            }
            remaining.retain(|id| {
                txn.current(*id)
                    .is_ok_and(|o| matches!(o.zone, Zone::Graveyard { .. } | Zone::Exile))
                    && txn.is_live(txn.state.rules.cards[&id.card].owner)
            });
            if !remaining.is_empty() {
                let object = remaining.remove(0);
                txn.rules_mut().frame = Frame::CommanderReturn {
                    object,
                    destination: txn.current(object)?.zone,
                    continuation: CommanderContinuation::StateBasedBatch {
                        remaining,
                        choices,
                        resume,
                    },
                };
            } else {
                let occurrences = choices
                    .iter()
                    .filter(|(id, yes)| {
                        *yes && txn.current(*id).is_ok()
                            && txn.is_live(txn.state.rules.cards[&id.card].owner)
                    })
                    .map(|(id, _)| ProposedEvent::Move {
                        object: *id,
                        destination: Zone::Command {
                            owner: txn.state.rules.cards[&id.card].owner,
                        },
                    })
                    .collect::<Vec<_>>();
                if !occurrences.is_empty() {
                    txn.commit_batch(
                        BatchCause::CommanderReturn,
                        EventGroup::Simultaneous { occurrences },
                    )?;
                    if let Frame::Stabilize { changed, .. } = txn.saved_frame_mut(resume)? {
                        *changed = true;
                    }
                }
                txn.rules_mut().frame = txn.saved_frame(resume)?.clone();
            }
        }
        CommanderContinuation::StateBased { resume } => {
            if present && to_command {
                txn.move_object_for(object, Zone::Command { owner }, BatchCause::CommanderReturn)?;
                if let Frame::Stabilize { changed, .. } = txn.saved_frame_mut(resume)? {
                    *changed = true;
                }
            }
            txn.rules_mut().frame = txn.saved_frame(resume)?.clone();
        }
    }
    Ok(())
}
fn revalidate_commander_departure(txn: &mut RulesTxn) -> Result<(), String> {
    let rules = txn.rules_mut();
    let objects = &rules.objects;
    rules
        .commander_returns
        .retain(|id| objects.get(&id.card).is_some_and(|o| o.id == *id));
    if let Frame::CommanderReturn {
        object,
        destination,
        continuation,
    } = &txn.state.rules.frame
        && (txn.current(*object).is_err()
            || !txn.is_live(txn.state.rules.cards[&object.card].owner))
    {
        let (object, destination) = (*object, *destination);
        let continuation = CommanderContinuation::clone(continuation);
        txn.rules_mut().pending = None;
        txn.resume_commander_return(object, destination, continuation, false)?;
    }
    Ok(())
}
fn validate_commander_state(txn: &RulesTxn) -> Result<(), String> {
    for id in &txn.state.rules.commander_returns {
        if txn.state.rules.commanders.history(id.card).is_none()
            || !matches!(txn.current(*id)?.zone, Zone::Graveyard { .. } | Zone::Exile)
        {
            return Err("snapshot commander return eligibility invariant".into());
        }
    }
    if let Frame::CommanderReturn {
        object,
        destination,
        continuation,
    } = &txn.state.rules.frame
    {
        let owner = txn
            .state
            .rules
            .cards
            .get(&object.card)
            .ok_or("snapshot commander physical identity invariant")?
            .owner;
        if txn.state.rules.commanders.history(object.card).is_none() || !txn.is_live(owner) {
            return Err("snapshot commander choice designation invariant".into());
        }
        let current = txn.current(*object)?;
        match continuation {
            CommanderContinuation::BoardReturn {
                frame,
                objects,
                remaining,
                choices,
                source_block,
            } => {
                txn.validate_board_return(frame, objects, remaining, choices, *source_block)?;
                if remaining.first() != Some(object) || *destination != (Zone::Hand { owner }) {
                    return Err("mass return current choice".into());
                }
            }
            CommanderContinuation::SpellMove {
                frame,
                source_block,
            } => {
                let program = txn.program_for(txn.entry(frame.stack_id)?)?;
                let Some(Instruction::Kernel {
                    node:
                        mtg_contracts::kir::Node::ChooseSubjects {
                            action: mtg_contracts::kir::SubjectChoiceAction::ReturnToOwnerHand,
                            ..
                        },
                    source_block: expected_block,
                }) = program.instructions.get(frame.cursor as usize)
                else {
                    return Err("snapshot commander instruction continuation invariant".into());
                };
                let expected_destination = Zone::Hand { owner };
                // The chooser has already acted. Concession may change
                // control before the commander owner answers. Replay
                // authenticates the exact earlier selection (CR 800.4a).
                let valid_object = current.present_on_battlefield();
                if !valid_object
                    || *destination != expected_destination
                    || source_block != expected_block
                    || frame.stack_id.0 >= txn.state.rules.next_stack_id
                    || frame.outcomes.len() != frame.cursor as usize
                {
                    return Err("snapshot commander spell continuation invariant".into());
                }
                txn.validate_resolving(frame)?;
            }
            CommanderContinuation::ResolutionDraw { resume } => {
                if current.zone != (Zone::Library { owner })
                    || *destination != (Zone::Hand { owner })
                    || txn.top_library_card(owner) != Some(object.card)
                    || txn.saved_draw_player(*resume)? != owner
                {
                    return Err("invalid commander draw continuation".into());
                }
            }
            CommanderContinuation::Draw { player, remaining } => {
                if *player != owner
                    || *remaining <= Quantity::zero()
                    || txn.state.rules.active != Some(*player)
                    || txn.state.rules.turn.step != TurnStep::Draw
                    || current.zone != (Zone::Library { owner })
                    || *destination != (Zone::Hand { owner })
                    || txn.top_library_card(*player) != Some(object.card)
                {
                    return Err("snapshot commander draw continuation invariant".into());
                }
            }
            CommanderContinuation::StateBasedBatch {
                remaining,
                choices,
                resume,
            } => {
                let ids = choices
                    .iter()
                    .map(|(id, _)| *id)
                    .chain(std::iter::once(*object))
                    .chain(remaining.iter().copied())
                    .collect::<Vec<_>>();
                if ids.len() > txn.state.rules.commanders.records.len()
                    || ids.iter().collect::<BTreeSet<_>>().len() != ids.len()
                    || !matches!(txn.saved_frame(*resume)?, Frame::Stabilize { .. })
                    || current.zone != *destination
                    || !matches!(destination, Zone::Graveyard { .. } | Zone::Exile)
                {
                    return Err("snapshot commander SBA group invariant".into());
                }
                let mut keys = vec![];
                for id in ids {
                    let owner = txn
                        .state
                        .rules
                        .cards
                        .get(&id.card)
                        .ok_or("snapshot commander group card")?
                        .owner;
                    if txn.state.rules.commanders.history(id.card).is_none() {
                        return Err("snapshot commander group designation".into());
                    }
                    if txn.is_live(owner)
                        && !txn
                            .current(id)
                            .is_ok_and(|o| matches!(o.zone, Zone::Graveyard { .. } | Zone::Exile))
                    {
                        return Err("snapshot commander group incarnation".into());
                    }
                    keys.push(((owner.0 + 4 - txn.state.rules.turn_owner.0) % 4, id));
                }
                if !keys.windows(2).all(|w| w[0] < w[1]) {
                    return Err("snapshot commander group APNAP order".into());
                }
            }
            CommanderContinuation::StateBased { resume } => {
                if current.zone != *destination
                    || !matches!(destination, Zone::Graveyard { .. } | Zone::Exile)
                    || !matches!(txn.saved_frame(*resume)?, Frame::Stabilize { .. })
                {
                    return Err("snapshot commander SBA continuation invariant".into());
                }
            }
        }
    }
    Ok(())
}
