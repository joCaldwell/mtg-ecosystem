use super::*;

impl RulesTxn {
    #[inline]
    pub(super) fn begin_draw_sequence(
        &mut self,
        task: Task,
        players: Vec<PlayerId>,
        amount: Quantity,
        result: StepResult,
    ) -> Result<(), String> {
        begin_draw_sequence(self, task, players, amount, result)
    }

    #[inline]
    pub(in crate::engine::kir::control) fn perform_optional_draws(
        &mut self,
        task: Task,
        players: Vec<PlayerId>,
    ) -> Result<(), String> {
        perform_optional_draws(self, task, players)
    }

    #[inline]
    pub(super) fn draw_player(task: &Task) -> Result<PlayerId, String> {
        draw_player(task)
    }

    #[inline]
    pub(in crate::engine::kir::control) fn step_sequence(
        &mut self,
        task: Task,
    ) -> Result<(), String> {
        step_sequence(self, task)
    }

    #[inline]
    pub(in crate::engine) fn saved_draw_player(&self, link: FrameLink) -> Result<PlayerId, String> {
        saved_draw_player(self, link)
    }

    #[inline]
    pub(in crate::engine) fn finish_commander_draw(
        &mut self,
        link: FrameLink,
        to_command: Option<bool>,
    ) -> Result<(), String> {
        finish_commander_draw(self, link, to_command)
    }

    #[inline]
    pub(super) fn draw_cause(&self, task: &Task, player: PlayerId) -> Result<BatchCause, String> {
        draw_cause(self, task, player)
    }

    // CR 121.2, 121.4: one batch per attempt. The caller also persists its
    // projection and advances the sequence within this same RulesTxn.
    #[inline]
    pub(super) fn commit_draw(&mut self, task: Task, to_command: bool) -> Result<(), String> {
        commit_draw(self, task, to_command)
    }

    #[inline]
    pub(super) fn draw_result(
        &mut self,
        task: Task,
        actual: Option<&Actual>,
        controller_before: Option<PlayerId>,
    ) -> Result<(), String> {
        draw_result(self, task, actual, controller_before)
    }
}

fn begin_draw_sequence(
    txn: &mut RulesTxn,
    mut task: Task,
    players: Vec<PlayerId>,
    amount: Quantity,
    result: StepResult,
) -> Result<(), String> {
    let settled_counts = vec![None; players.len()];
    task.stage = Stage::Step(StepProgress::Sequence {
        players: players
            .into_iter()
            .map(|player| PlayerDrawAttempts {
                player,
                attempted: Quantity::zero(),
                failed: Quantity::zero(),
            })
            .collect(),
        at: 0,
        total: amount,
        settled_counts,
        result,
        last: None,
    });
    txn.step_sequence(task)
}

fn perform_optional_draws(
    txn: &mut RulesTxn,
    task: Task,
    mut players: Vec<PlayerId>,
) -> Result<(), String> {
    let Node::Do(Verb::Draw { amount, .. }) = txn.node_at(&task)?.0 else {
        return Err("optional draw group has no draw body".into());
    };
    let Resolved::Present(amount) = txn.evaluated_amount(&task, amount)? else {
        return txn.return_kernel(task.resume);
    };
    players.retain(|&player| txn.is_live(player));
    if players.is_empty() || amount <= Quantity::zero() {
        return txn.return_kernel(task.resume);
    }
    txn.begin_draw_sequence(
        task,
        players,
        amount,
        StepResult {
            amount: Some(Quantity::zero()),
            ..StepResult::default()
        },
    )
}

fn draw_player(task: &Task) -> Result<PlayerId, String> {
    let Stage::Step(StepProgress::Sequence { players, at, .. }) = &task.stage else {
        return Err("missing draw sequence".into());
    };
    players
        .get(*at)
        .map(|p| p.player)
        .ok_or("missing draw player".into())
}

fn step_sequence(txn: &mut RulesTxn, mut task: Task) -> Result<(), String> {
    let player = RulesTxn::draw_player(&task)?;
    if !txn.is_live(player) {
        return txn.draw_result(task, None, None);
    }
    let cause = txn.draw_cause(&task, player)?;
    let Stage::Step(StepProgress::Sequence {
        at,
        total,
        settled_counts,
        ..
    }) = &mut task.stage
    else {
        return Err("missing draw sequence".into());
    };
    if settled_counts[*at].is_none() {
        // CR 121.2a, 121.6a: settle this player's count once, before
        // inspecting the library or offering an individual replacement.
        settled_counts[*at] = Some(txn.settle_draw_instruction(cause, player, total.clone())?);
    }
    let object = txn
        .top_library_card(player)
        .and_then(|card| txn.object_id(card));
    if let Some(object) = object
        && txn.state.rules.commanders.history(object.card).is_some()
    {
        let resume = txn.save_frame(Frame::Kernel {
            task: Box::new(task),
        });
        txn.rules_mut().frame = Frame::CommanderReturn {
            object,
            destination: Zone::Hand { owner: player },
            continuation: CommanderContinuation::ResolutionDraw { resume },
        };
        return Ok(());
    }
    txn.commit_draw(task, false)
}

fn saved_draw_player(txn: &RulesTxn, link: FrameLink) -> Result<PlayerId, String> {
    let Frame::Kernel { task } = txn.saved_frame(link)? else {
        return Err("missing saved draw sequence".into());
    };
    RulesTxn::draw_player(task)
}

fn finish_commander_draw(
    txn: &mut RulesTxn,
    link: FrameLink,
    to_command: Option<bool>,
) -> Result<(), String> {
    let Frame::Kernel { task } = txn.saved_frame(link)?.clone() else {
        return Err("missing saved draw sequence".into());
    };
    match to_command {
        Some(to_command) => txn.commit_draw(*task, to_command),
        None => txn.draw_result(*task, None, None),
    }
}

fn draw_cause(txn: &RulesTxn, task: &Task, player: PlayerId) -> Result<BatchCause, String> {
    let step = txn.step_instance(task)?;
    let (_, source_block) = txn.node_at(task)?;
    Ok(BatchCause::InstructionDraw {
        stack_id: step.stack,
        source: txn.entry(step.stack)?.source,
        cursor: step.instruction,
        player,
        source_block,
    })
}

fn commit_draw(txn: &mut RulesTxn, task: Task, to_command: bool) -> Result<(), String> {
    let player = RulesTxn::draw_player(&task)?;
    let cause = txn.draw_cause(&task, player)?;
    let controller_before = txn
        .top_library_card(player)
        .and_then(|card| txn.object_id(card))
        .map(|object| txn.current(object).map(|prior| prior.controller))
        .transpose()?;
    let (_, journal) = txn.with_actual_journal(|this| {
        this.commit(ProposedEvent::DrawAttempt { player, to_command }, cause)
    })?;
    let [actual] = journal.actuals.as_slice() else {
        return Err("unexpected draw actual count".into());
    };
    txn.draw_result(task, Some(actual), controller_before)
}

fn draw_result(
    txn: &mut RulesTxn,
    mut task: Task,
    actual: Option<&Actual>,
    controller_before: Option<PlayerId>,
) -> Result<(), String> {
    let Stage::Step(StepProgress::Sequence {
        players,
        at,
        settled_counts,
        result,
        last,
        ..
    }) = &mut task.stage
    else {
        return Err("missing draw progress".into());
    };
    let player = players[*at].player;
    let one = Quantity::from(1);
    if let Some(actual) = actual {
        let Some(Facet::Draw {
            player: drawn_for,
            status,
        }) = actual.facet(FacetKind::Draw)
        else {
            return Err("missing draw settlement".into());
        };
        if *drawn_for != player {
            return Err("draw settlement player changed".into());
        }
        let movement = actual.zone_change().cloned();
        players[*at].attempted.add(&one);
        result.events.push(actual.id.occurrence.clone());
        if *status == DrawStatus::Failed {
            players[*at].failed.add(&one);
        }
        if *status == DrawStatus::Completed {
            let movement = movement.as_ref().ok_or("missing completed draw movement")?;
            result.amount.as_mut().expect("draw projection").add(&one);
            result.objects.push(ResultObject {
                prior: movement.previous,
                successor: Some(movement.successor),
                controller_before: controller_before.ok_or("missing draw prior controller")?,
                destination: Some(movement.destination),
                public_card: None,
                last_known: None,
            });
            if !result.players.contains(&player) {
                result.players.push(player);
            }
        }
        *last = Some(InstructionOutcome::Drawn {
            player,
            movement,
            failed: *status == DrawStatus::Failed,
        });
    } else {
        *last = Some(InstructionOutcome::PlayerActionSkipped { player });
    }
    if actual.is_none() || settled_counts[*at].as_ref() == Some(&players[*at].attempted) {
        *at += 1;
        if *at == players.len() {
            let (verb, _) = txn.node_at(&task)?;
            let Some((_, Evaluated::PlayerAmount { player, amount })) =
                verb.verb().and_then(Verb::evaluated)
            else {
                return Err("missing admitted draw".into());
            };
            let Stage::Step(StepProgress::Sequence {
                players,
                result,
                last,
                ..
            }) = task.stage.clone()
            else {
                unreachable!("completed sequence");
            };
            let outcome = if *player == PlayerExpr::EachPlayer {
                InstructionOutcome::EachPlayerDrawAttempts { players }
            } else if matches!(player, PlayerExpr::Is { .. })
                && amount.as_fixed() == Some(&one)
                && players.iter().all(|row| row.attempted <= one)
            {
                last.ok_or("missing single draw outcome")?
            } else if let [row] = players.as_slice() {
                InstructionOutcome::DrawAttempts {
                    player: row.player,
                    attempted: row.attempted.clone(),
                    failed: row.failed.clone(),
                }
            } else {
                InstructionOutcome::EachPlayerDrawAttempts { players }
            };
            return txn.complete_evaluated(&task, Some(result), [outcome]);
        }
    }
    txn.install_kernel(task);
    Ok(())
}
