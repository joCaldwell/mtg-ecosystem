//! CR 608.2d: a random card selection captures its eligible pool at first read.
use super::*;
use crate::engine::seat_sample::SeatSampleProgress;
use mtg_contracts::kir::SearchSpec;

impl RulesTxn {
    pub(super) fn begin_sampled_cards(
        &mut self,
        task: Task,
        player: &PlayerExpr,
        search: &SearchSpec,
    ) -> Result<(), String> {
        let Some(player) = self.sampled_card_player(&task, player)? else {
            return self.complete_evaluated(
                &task,
                None,
                [InstructionOutcome::Effect { actual: None }],
            );
        };
        if !self.is_live(player) {
            return self.complete_evaluated(
                &task,
                None,
                [InstructionOutcome::PlayerActionSkipped { player }],
            );
        }
        if self.state.rules.match_state.is_none() {
            return Err("random selection requires a seeded match".into());
        }
        if !self.sampled_cards_invocation_paid()? {
            return Err("random selection requires a paid invocation".into());
        }
        let pool = self.search_bounds(player, search)?.candidates;
        let count = search.maximum.as_fixed().ok_or("nonfixed sample count")?;
        self.sample_cards(task, player, pool, count, None)
    }

    fn sampled_card_player(
        &self,
        task: &Task,
        expression: &PlayerExpr,
    ) -> Result<Option<PlayerId>, String> {
        match self.denoted_players(task, expression)? {
            Resolved::Present(players) => match players.as_slice() {
                [player] => Ok(Some(*player)),
                [] => Ok(None),
                _ => Err("random selection requires one player".into()),
            },
            Resolved::Absent(_) => Ok(None),
        }
    }

    fn sampled_cards_invocation_paid(&self) -> Result<bool, String> {
        let entry = self.entry(self.kernel_root()?.stack_id)?;
        Ok(entry.paid.as_ref() == Some(&entry.total_cost))
    }

    fn sampled_card_spec(&self, task: &Task) -> Result<(&PlayerExpr, &SearchSpec), String> {
        let Node::Do(verb) = self.node_at(task)?.0 else {
            return Err("missing random card-selection step".into());
        };
        if let Some((_, Evaluated::Search { player, search })) = verb.evaluated()
            && search.random
        {
            return Ok((player, search));
        }
        Err("missing random card-selection operands".into())
    }

    pub(in crate::engine::kir::control) fn step_sampled_cards(
        &mut self,
        mut task: Task,
    ) -> Result<(), String> {
        let Stage::Step(StepProgress::SampleCards {
            player,
            pool,
            sampling,
        }) = std::mem::take(&mut task.stage)
        else {
            return Err("missing sampled card progress".into());
        };
        if !self.is_live(player) {
            return self.complete_evaluated(
                &task,
                None,
                [InstructionOutcome::PlayerActionSkipped { player }],
            );
        }
        let count = self
            .sampled_card_spec(&task)?
            .1
            .maximum
            .as_fixed()
            .ok_or("nonfixed sample count")?
            .clone();
        self.sample_cards(task, player, pool, &count, Some(sampling))
    }

    fn sample_cards(
        &mut self,
        mut task: Task,
        player: PlayerId,
        pool: Vec<ObjectId>,
        count: &Quantity,
        mut sampling: Option<SeatSampleProgress>,
    ) -> Result<(), String> {
        if let Some(found) = self.advance_seat_sample(player, pool.clone(), count, &mut sampling)? {
            let frame = self.begin_evaluated_procedure(task)?;
            return self.complete_search(frame, player, found);
        }
        task.stage = Stage::Step(StepProgress::SampleCards {
            player,
            pool,
            sampling: sampling.ok_or("sample paused without progress")?,
        });
        self.install_kernel(task);
        Ok(())
    }

    pub(in crate::engine::kir::control) fn validate_sampled_cards(
        &self,
        task: &Task,
    ) -> Result<(), String> {
        let Stage::Step(StepProgress::SampleCards {
            player,
            pool,
            sampling,
        }) = &task.stage
        else {
            return Err("snapshot search sample missing progress".into());
        };
        let (expression, search) = self.sampled_card_spec(task)?;
        let frame = self.kernel_root()?;
        if !self.sampled_cards_invocation_paid()?
            || self.sampled_card_player(task, expression)? != Some(*player)
            || self.search_bounds(*player, search)?.candidates != *pool
            || (!frame.legal_targets.is_empty() && !frame.legal_targets.iter().any(|legal| *legal))
        {
            return Err("snapshot search sample invariant".into());
        }
        let count = search.maximum.as_fixed().ok_or("nonfixed sample count")?;
        self.validate_seat_sample(*player, pool, count, sampling)
    }

    pub(in crate::engine) fn revalidate_sampled_search_departure(
        &mut self,
        leaving: PlayerId,
    ) -> Result<(), String> {
        if let Frame::Kernel { task } = &self.state.rules.frame
            && matches!(task.stage, Stage::Step(StepProgress::SampleCards { player, .. }) if player == leaving)
        {
            // CR 800.4a: the seat's cards and open stream left the game.
            self.step_sampled_cards((**task).clone())?;
        }
        Ok(())
    }
}
