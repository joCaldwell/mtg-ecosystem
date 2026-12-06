//! CR 608.2d: a random card selection captures its eligible pool at first read.
use super::*;
use crate::engine::seat_sample::SeatSampleProgress;
use mtg_contracts::kir::SearchSpec;

impl RulesTxn {
    #[inline]
    pub(super) fn begin_sampled_cards(
        &mut self,
        task: Task,
        player: &PlayerExpr,
        search: &SearchSpec,
    ) -> Result<(), String> {
        begin_sampled_cards(self, task, player, search)
    }

    #[inline]
    fn sampled_card_player(
        &self,
        task: &Task,
        expression: &PlayerExpr,
    ) -> Result<Option<PlayerId>, String> {
        sampled_card_player(self, task, expression)
    }

    #[inline]
    fn sampled_cards_invocation_paid(&self) -> Result<bool, String> {
        sampled_cards_invocation_paid(self)
    }

    #[inline]
    fn sampled_card_spec(&self, task: &Task) -> Result<(&PlayerExpr, &SearchSpec), String> {
        sampled_card_spec(self, task)
    }

    #[inline]
    pub(in crate::engine::kir::control) fn step_sampled_cards(
        &mut self,
        task: Task,
    ) -> Result<(), String> {
        step_sampled_cards(self, task)
    }

    #[inline]
    fn sample_cards(
        &mut self,
        task: Task,
        player: PlayerId,
        pool: Vec<ObjectId>,
        count: &Quantity,
        sampling: Option<SeatSampleProgress>,
    ) -> Result<(), String> {
        sample_cards(self, task, player, pool, count, sampling)
    }

    #[inline]
    pub(in crate::engine::kir::control) fn validate_sampled_cards(
        &self,
        task: &Task,
    ) -> Result<(), String> {
        validate_sampled_cards(self, task)
    }

    #[inline]
    pub(in crate::engine) fn revalidate_sampled_search_departure(
        &mut self,
        leaving: PlayerId,
    ) -> Result<(), String> {
        revalidate_sampled_search_departure(self, leaving)
    }
}

fn begin_sampled_cards(
    txn: &mut RulesTxn,
    task: Task,
    player: &PlayerExpr,
    search: &SearchSpec,
) -> Result<(), String> {
    let Some(player) = txn.sampled_card_player(&task, player)? else {
        return txn.complete_evaluated(&task, None, [InstructionOutcome::Effect { actual: None }]);
    };
    if !txn.is_live(player) {
        return txn.complete_evaluated(
            &task,
            None,
            [InstructionOutcome::PlayerActionSkipped { player }],
        );
    }
    if txn.state.rules.match_state.is_none() {
        return Err("random selection requires a seeded match".into());
    }
    if !txn.sampled_cards_invocation_paid()? {
        return Err("random selection requires a paid invocation".into());
    }
    let count = search.maximum.as_fixed().ok_or("nonfixed sample count")?;
    let pool = txn
        .search_bounds(player, search, RulesTxn::search_count(count))?
        .candidates;
    txn.sample_cards(task, player, pool, count, None)
}
fn sampled_card_player(
    txn: &RulesTxn,
    task: &Task,
    expression: &PlayerExpr,
) -> Result<Option<PlayerId>, String> {
    match txn.denoted_players(task, expression)? {
        Resolved::Present(players) => match players.as_slice() {
            [player] => Ok(Some(*player)),
            [] => Ok(None),
            _ => Err("random selection requires one player".into()),
        },
        Resolved::Absent(_) => Ok(None),
    }
}
fn sampled_cards_invocation_paid(txn: &RulesTxn) -> Result<bool, String> {
    let entry = txn.entry(txn.kernel_root()?.stack_id)?;
    Ok(entry.paid.as_ref() == Some(&entry.total_cost))
}
fn sampled_card_spec<'txn>(
    txn: &'txn RulesTxn,
    task: &Task,
) -> Result<(&'txn PlayerExpr, &'txn SearchSpec), String> {
    let operands = txn.search_operands(task)?;
    if operands.1.random {
        return Ok(operands);
    }
    Err("missing random card-selection operands".into())
}
fn step_sampled_cards(txn: &mut RulesTxn, mut task: Task) -> Result<(), String> {
    let Stage::Step(StepProgress::SampleCards {
        player,
        pool,
        sampling,
    }) = std::mem::take(&mut task.stage)
    else {
        return Err("missing sampled card progress".into());
    };
    if !txn.is_live(player) {
        return txn.complete_evaluated(
            &task,
            None,
            [InstructionOutcome::PlayerActionSkipped { player }],
        );
    }
    let count = txn
        .sampled_card_spec(&task)?
        .1
        .maximum
        .as_fixed()
        .ok_or("nonfixed sample count")?
        .clone();
    txn.sample_cards(task, player, pool, &count, Some(sampling))
}
fn sample_cards(
    txn: &mut RulesTxn,
    mut task: Task,
    player: PlayerId,
    pool: Vec<ObjectId>,
    count: &Quantity,
    mut sampling: Option<SeatSampleProgress>,
) -> Result<(), String> {
    if let Some(found) = txn.advance_seat_sample(player, pool.clone(), count, &mut sampling)? {
        return txn.complete_search(task, player, RulesTxn::search_count(count), found);
    }
    task.stage = Stage::Step(StepProgress::SampleCards {
        player,
        pool,
        sampling: sampling.ok_or("sample paused without progress")?,
    });
    txn.install_kernel(task);
    Ok(())
}
fn validate_sampled_cards(txn: &RulesTxn, task: &Task) -> Result<(), String> {
    let Stage::Step(StepProgress::SampleCards {
        player,
        pool,
        sampling,
    }) = &task.stage
    else {
        return Err("snapshot search sample missing progress".into());
    };
    let (expression, search) = txn.sampled_card_spec(task)?;
    let frame = txn.kernel_root()?;
    let count = search.maximum.as_fixed().ok_or("nonfixed sample count")?;
    if !txn.sampled_cards_invocation_paid()?
        || txn.sampled_card_player(task, expression)? != Some(*player)
        || txn
            .search_bounds(*player, search, RulesTxn::search_count(count))?
            .candidates
            != *pool
        || (!frame.legal_targets.is_empty() && !frame.legal_targets.iter().any(|legal| *legal))
    {
        return Err("snapshot search sample invariant".into());
    }
    txn.validate_seat_sample(*player, pool, count, sampling)
}
fn revalidate_sampled_search_departure(
    txn: &mut RulesTxn,
    leaving: PlayerId,
) -> Result<(), String> {
    if let Frame::Kernel { task } = &txn.state.rules.frame
        && matches!(task.stage, Stage::Step(StepProgress::SampleCards { player, .. }) if player == leaving)
    {
        // CR 800.4a: the seat's cards and open stream left the game.
        txn.step_sampled_cards((**task).clone())?;
    }
    Ok(())
}
