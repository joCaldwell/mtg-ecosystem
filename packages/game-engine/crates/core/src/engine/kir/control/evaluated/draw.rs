use super::*;

impl RulesTxn {
    #[inline]
    pub(super) fn begin_draw_sequence(
        &mut self,
        task: Task,
        players: Vec<PlayerId>,
        amount: Quantity,
        chosen: Vec<Quantity>,
        result: StepResult,
    ) -> Result<(), String> {
        begin_draw_sequence(self, task, players, amount, chosen, result)
    }

    #[inline]
    pub(in crate::engine::kir::control) fn perform_optional_draws(
        &mut self,
        task: Task,
        choices: Vec<(PlayerId, Quantity)>,
    ) -> Result<(), String> {
        perform_optional_draws(self, task, choices)
    }

    #[inline]
    pub(in crate::engine::kir::control) fn optional_draw_count(
        &self,
        task: &Task,
        player: PlayerId,
    ) -> Result<Quantity, String> {
        optional_draw_count(self, task, player)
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
    pub(super) fn draw_cause(&self, task: &Task, player: PlayerId) -> Result<BatchCause, String> {
        draw_cause(self, task, player)
    }

    // CR 121.2, 121.4: one batch per attempt. The caller also persists its
    // projection and advances the sequence within this same RulesTxn.
    #[inline]
    pub(super) fn commit_draw(&mut self, task: Task) -> Result<(), String> {
        commit_draw(self, task)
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

    /// CR 121.2: the sequence after its latest recorded attempt.
    #[inline]
    pub(in crate::engine) fn advance_draws(&mut self, task: Task) -> Result<(), String> {
        advance_draws(self, task)
    }
}

fn draw_result(
    txn: &mut RulesTxn,
    mut task: Task,
    actual: Option<&Actual>,
    controller_before: Option<PlayerId>,
) -> Result<(), String> {
    record_draw(&mut task, actual, controller_before)?;
    advance_draws(txn, task)
}

fn begin_draw_sequence(
    txn: &mut RulesTxn,
    mut task: Task,
    players: Vec<PlayerId>,
    amount: Quantity,
    chosen: Vec<Quantity>,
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
        chosen,
        settled_counts,
        result,
        last: None,
    });
    txn.step_sequence(task)
}

/// CR 107.1c, 608.2d: the cards an optional draw's chooser may take, read
/// as the choices are made. `task` is the `Optional` node's. CR 121.2b,
/// 121.3: never more than `player` can still draw.
fn optional_draw_count(txn: &RulesTxn, task: &Task, player: PlayerId) -> Result<Quantity, String> {
    let draw = task.child(0);
    let Node::Do(Verb::Draw { amount, .. }) = txn.node_at(&draw)?.0 else {
        return Err("optional draw has no draw body".into());
    };
    let Resolved::Present(amount) = txn.number(&draw, amount)? else {
        return Ok(Quantity::zero());
    };
    let amount = amount.max(Quantity::zero());
    Ok(match txn.draws_left(player)? {
        Some(left) => amount.min(left),
        None => amount,
    })
}

/// CR 121.2c: the players who chose to draw, in APNAP order; one who chose
/// 0 drops out. Each keeps their own count.
fn perform_optional_draws(
    txn: &mut RulesTxn,
    task: Task,
    choices: Vec<(PlayerId, Quantity)>,
) -> Result<(), String> {
    let Node::Do(Verb::Draw { amount, .. }) = txn.node_at(&task)?.0 else {
        return Err("optional draw group has no draw body".into());
    };
    let Resolved::Present(amount) = txn.number(&task, amount)? else {
        return txn.return_kernel(task.resume);
    };
    let (players, chosen): (Vec<_>, Vec<_>) = choices
        .into_iter()
        .filter(|(player, count)| *count > Quantity::zero() && txn.is_live(*player))
        .unzip();
    if players.is_empty() || amount <= Quantity::zero() {
        return txn.return_kernel(task.resume);
    }
    txn.begin_draw_sequence(
        task,
        players,
        amount,
        chosen,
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
    // CR 608.2h: a member whose count was fixed at 0 draws nothing.
    if let Stage::Step(StepProgress::Sequence { total, result, .. }) = &task.stage
        && *total == Quantity::zero()
    {
        let result = result.clone();
        return txn.complete_evaluated(
            &task,
            Some(result),
            [InstructionOutcome::Effect { actual: None }],
        );
    }
    let player = RulesTxn::draw_player(&task)?;
    if !txn.is_live(player) {
        return txn.draw_result(task, None, None);
    }
    let cause = txn.draw_cause(&task, player)?;
    let Stage::Step(StepProgress::Sequence {
        at,
        total,
        chosen,
        settled_counts,
        ..
    }) = &mut task.stage
    else {
        return Err("missing draw sequence".into());
    };
    if settled_counts[*at].is_none() {
        // CR 121.2a, 121.6a: settle this player's count once, before
        // inspecting the library or offering an individual replacement.
        let count = chosen.get(*at).unwrap_or(total).clone();
        settled_counts[*at] = Some(txn.settle_draw_instruction(cause, player, count)?);
    }
    txn.commit_draw(task)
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

fn commit_draw(txn: &mut RulesTxn, mut task: Task) -> Result<(), String> {
    let player = RulesTxn::draw_player(&task)?;
    let cause = txn.draw_cause(&task, player)?;
    let controller_before = txn
        .top_library_card(player)
        .and_then(|card| txn.object_id(card))
        .map(|object| txn.current(object).map(|prior| prior.controller))
        .transpose()?;
    let Stage::Step(StepProgress::Sequence {
        at, settled_counts, ..
    }) = &mut task.stage
    else {
        return Err("missing draw progress".into());
    };
    let progress = settled_counts[*at]
        .as_mut()
        .ok_or("missing settled draw count")?;
    let original = progress.children.is_empty();
    let actual = progress.attempt(txn, player, cause)?;
    // CR 121.6c: only the original's card is one the instruction's later
    // text acts on. A child can still be the first card drawn this turn.
    if original {
        record_draw(&mut task, Some(&actual), controller_before)?;
    } else if matches!(
        actual.facet(FacetKind::Draw),
        Some(Facet::Draw {
            status: DrawStatus::Completed,
            ..
        })
    ) && let Stage::Step(StepProgress::Sequence { result, .. }) = &mut task.stage
    {
        // CR 608.2c, 614.6: "that many" is how many were really drawn.
        let amount = result.amount.as_mut().expect("draw projection");
        amount.add(&Quantity::from(1));
    }
    // CR 702.94a: a card revealed as it is drawn is offered before the
    // next attempt.
    match txn.offer_reveal_as_drawn(
        &actual,
        Frame::Kernel {
            task: Box::new(task),
        },
    )? {
        Some(Frame::Kernel { task }) => advance_draws(txn, *task),
        Some(_) => Err("draw resume changed".into()),
        None => Ok(()),
    }
}

fn record_draw(
    task: &mut Task,
    actual: Option<&Actual>,
    controller_before: Option<PlayerId>,
) -> Result<(), String> {
    let Stage::Step(StepProgress::Sequence {
        players,
        at,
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
                components: Vec::new(),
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
    Ok(())
}

fn advance_draws(txn: &mut RulesTxn, mut task: Task) -> Result<(), String> {
    let Stage::Step(StepProgress::Sequence {
        players,
        at,
        settled_counts,
        last,
        ..
    }) = &mut task.stage
    else {
        return Err("missing draw progress".into());
    };
    let one = Quantity::from(1);
    let skipped = matches!(last, Some(InstructionOutcome::PlayerActionSkipped { .. }));
    if skipped
        || settled_counts[*at].as_ref().is_some_and(|progress| {
            progress.children.is_empty() && progress.originals == players[*at].attempted
        })
    {
        *at += 1;
        if *at == players.len() {
            let (verb, _) = txn.node_at(&task)?;
            let Some((_, Evaluated::PlayerAmount { player, amount })) =
                verb.verb().and_then(|verb| verb.row().evaluated)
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
