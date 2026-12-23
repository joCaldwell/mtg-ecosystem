//! World construction, single-trial execution, root action-plan stepping, and horizon evaluation.
use super::{
    CORE_CALL_LIMIT, Control, HORIZON, PlayerEvaluation, QUANTUM, TrialCounts, TrialOutcome,
    TrialResult, TrialTimings, WorldResult,
};
use crate::search_candidates::{ActionPlan, Candidate, TargetPlan};
use crate::search_policy;
use mtg_contracts::{Catalog, Quantity};
use mtg_core::{
    Advance, Answer, Budget, Observation, PayAnswer, PlayerId, PlayerStatus, QueryResult,
    QueryValue, Reason, RootHandleMap, SampleBuildOutcome, SampledGame, SearchCapture, Shape,
    WorldProposal,
};
use std::{collections::VecDeque, time::Instant};

// One private executor vocabulary shares the exact rollout body. The real-Game
// implementation exists only in diagnostic tests; production still instantiates
// this code only for the opaque permitted-world SampledGame wrapper.
trait TrialExecutor: Sized {
    fn fork(&self) -> Self;
    fn rule_boundary(&self) -> u64;
    fn advance(&mut self, budget: Budget) -> Advance;
    fn observe(&self, viewer: PlayerId, budget: Budget) -> QueryResult;
    fn check_player_response(
        &self,
        viewer: PlayerId,
        token: mtg_core::DecisionToken,
        response: Answer,
        budget: Budget,
    ) -> QueryResult;
    fn resume_work(&self, work: mtg_core::Work, budget: Budget) -> QueryResult;
    fn submit_validated(&mut self, receipt: mtg_core::ValidatedResponse) -> Result<(), String>;
    fn state_digest(&self) -> Result<String, String>;
}
macro_rules! trial_executor {
    ($kind:ty, $submit:ident) => {
        impl TrialExecutor for $kind {
            fn fork(&self) -> Self {
                <$kind>::fork(self)
            }
            fn rule_boundary(&self) -> u64 {
                <$kind>::rule_boundary(self)
            }
            fn advance(&mut self, budget: Budget) -> Advance {
                <$kind>::advance(self, budget)
            }
            fn observe(&self, viewer: PlayerId, budget: Budget) -> QueryResult {
                <$kind>::observe(self, viewer, budget)
            }
            fn check_player_response(
                &self,
                viewer: PlayerId,
                token: mtg_core::DecisionToken,
                response: Answer,
                budget: Budget,
            ) -> QueryResult {
                <$kind>::check_player_response(self, viewer, token, response, budget)
            }
            fn resume_work(&self, work: mtg_core::Work, budget: Budget) -> QueryResult {
                <$kind>::resume_work(self, work, budget)
            }
            fn submit_validated(
                &mut self,
                receipt: mtg_core::ValidatedResponse,
            ) -> Result<(), String> {
                <$kind>::$submit(self, receipt)
            }
            fn state_digest(&self) -> Result<String, String> {
                <$kind>::state_digest(self)
            }
        }
    };
}
trial_executor!(SampledGame, submit_validated);
#[cfg(test)]
trial_executor!(mtg_core::Game, submit);

fn complete_query<G: TrialExecutor>(
    game: &G,
    control: &Control,
    counts: &mut TrialCounts,
    timings: &mut TrialTimings,
    call: impl FnOnce() -> QueryResult,
) -> Result<QueryValue, String> {
    let started = Instant::now();
    let result = (|| {
        control.check()?;
        counts.query()?;
        let mut result = call();
        loop {
            match result {
                QueryResult::Complete(value) => return Ok(value),
                QueryResult::Rejected(reason) => return Err(format!("query_rejected:{reason:?}")),
                QueryResult::Incomplete {
                    work,
                    required_minimum,
                } => {
                    control.check()?;
                    counts.query()?;
                    if required_minimum > QUANTUM {
                        return Err("resource:unsupported_query_quantum".into());
                    }
                    result = game.resume_work(work, Budget::new(QUANTUM));
                }
            }
        }
    })();
    timings.query_micros += started.elapsed().as_micros();
    result
}

fn observation<G: TrialExecutor>(
    game: &G,
    viewer: PlayerId,
    control: &Control,
    counts: &mut TrialCounts,
    timings: &mut TrialTimings,
) -> Result<Observation, String> {
    match complete_query(game, control, counts, timings, || {
        game.observe(viewer, Budget::new(QUANTUM))
    })? {
        QueryValue::Observation(value) => Ok(value),
        _ => Err("unexpected observation query result".into()),
    }
}
fn respond<G: TrialExecutor>(
    game: &mut G,
    observation: &Observation,
    response: Answer,
    control: &Control,
    counts: &mut TrialCounts,
    timings: &mut TrialTimings,
) -> Result<(), String> {
    let token = observation
        .decision
        .as_ref()
        .ok_or("missing sampled decision")?
        .id
        .clone();
    let value = complete_query(game, control, counts, timings, || {
        game.check_player_response(
            observation.view.viewer,
            token,
            response,
            Budget::new(QUANTUM),
        )
    })?;
    let QueryValue::Validated(receipt) = value else {
        return Err("unexpected validation query result".into());
    };
    control.check()?;
    let apply_started = Instant::now();
    let submitted = game.submit_validated(receipt);
    timings.apply_micros += apply_started.elapsed().as_micros();
    submitted?;
    counts.accepted_inputs = counts
        .accepted_inputs
        .checked_add(1)
        .ok_or("resource:counter_overflow")?;
    Ok(())
}
fn evaluations(
    observation: &Observation,
    terminal: Option<Option<PlayerId>>,
) -> Vec<PlayerEvaluation> {
    observation
        .view
        .players
        .iter()
        .map(|player| {
            let utility = match terminal {
                Some(Some(winner)) => Quantity::from(if winner == player.player {
                    1_000_000
                } else {
                    -1_000_000
                }),
                Some(None) => Quantity::zero(),
                None if player.status != PlayerStatus::Live => Quantity::from(-1_000_000),
                None => {
                    let mut value = player.life.clone();
                    value.add(&Quantity::from(i64::from(player.hand_count)));
                    for object in observation
                        .view
                        .objects
                        .iter()
                        .filter(|o| o.controller == player.player && crate::policy::in_play(o))
                    {
                        if let Some(power) = object
                            .characteristics
                            .as_ref()
                            .and_then(|c| c.power.as_ref())
                            .filter(|p| **p > Quantity::zero())
                        {
                            value.add(power);
                        }
                    }
                    value
                }
            };
            PlayerEvaluation {
                player: player.player,
                public_status: player.status,
                utility,
            }
        })
        .collect()
}
struct PlanRecipe {
    targets: TargetPlan,
    mana: Vec<mtg_core::ObjectHandle>,
    spending: std::collections::BTreeMap<mtg_contracts::Color, Quantity>,
    invocation: bool,
}
struct PlanSteps {
    initial: Answer,
    initial_sent: bool,
    targets: TargetPlan,
    mana_sources: VecDeque<mtg_core::ObjectHandle>,
    spending: std::collections::BTreeMap<mtg_contracts::Color, Quantity>,
    invocation: bool,
    complete: bool,
}
impl PlanSteps {
    fn recipe(candidate: &Candidate) -> PlanRecipe {
        let (targets, mana, spending, invocation) = match &candidate.plan {
            ActionPlan::Cast {
                targets,
                mana_sources,
                spending,
                ..
            } => (
                targets.clone(),
                mana_sources.clone(),
                spending.clone(),
                true,
            ),
            ActionPlan::Activate {
                targets,
                mana_sources,
                spending,
                ..
            } => (
                targets.clone(),
                mana_sources.clone(),
                spending.clone(),
                true,
            ),
            _ => (TargetPlan::None, vec![], Default::default(), false),
        };
        PlanRecipe {
            targets,
            mana,
            spending,
            invocation,
        }
    }
    fn new(candidate: &Candidate, map: &RootHandleMap) -> Result<Self, String> {
        let PlanRecipe {
            targets,
            mana,
            spending,
            invocation,
        } = Self::recipe(candidate);
        Ok(Self {
            initial: map.answer(&map.captured_decision()?.pick_one(
                &mtg_core::Candidate::Action {
                    action: search_policy::initial_action(&candidate.plan),
                },
            )?)?,
            initial_sent: false,
            targets: targets.mapped(map)?,
            mana_sources: mana
                .iter()
                .map(|h| map.object(h))
                .collect::<Result<_, _>>()?,
            spending,
            invocation,
            complete: false,
        })
    }
    fn next(&mut self, observation: &Observation) -> Result<Option<Answer>, String> {
        if self.complete {
            return Ok(None);
        }
        let request = observation
            .decision
            .as_ref()
            .ok_or("root staged action lost its decision")?;
        if !self.initial_sent {
            if !matches!(request.reason, Reason::Priority) {
                return Err("root action did not start at ordinary priority".into());
            }
            self.initial_sent = true;
            return Ok(Some(self.initial.clone()));
        }
        if !self.invocation {
            self.complete = true;
            return Ok(None);
        }
        let entry = observation
            .view
            .stack
            .first()
            .ok_or("root invocation disappeared before paid completion")?;
        if entry.cast_complete {
            self.complete = true;
            return Ok(None);
        }
        Ok(Some(match request.reason {
            Reason::Targets { .. } => search_policy::target_answer(&self.targets, request)?,
            Reason::Mana { .. } => match self.mana_sources.pop_front() {
                Some(object) => crate::policy::payment_source(request, object)?,
                None => Answer::Pay {
                    pay: PayAnswer::Finish {
                        undo_on_failure: true,
                    },
                },
            },
            Reason::SpendMana { .. } => {
                let Shape::Pay { pool, .. } = &request.shape else {
                    return Err("root payment offers no pool".into());
                };
                Answer::Pay {
                    pay: (pool.spend_colors(&self.spending))
                        .ok_or("planned mana is not in the pool")?,
                }
            }
            _ => return Err("unexpected root announcement continuation".into()),
        }))
    }
}
pub(super) fn run_trial(
    base: &SampledGame,
    map: &RootHandleMap,
    candidate: &Candidate,
    viewer: PlayerId,
    catalog: &Catalog,
    control: &Control,
) -> (TrialCounts, TrialOutcome, TrialTimings) {
    run_trial_body(
        base,
        || PlanSteps::new(candidate, map),
        viewer,
        catalog,
        control,
    )
}
fn run_trial_body<G: TrialExecutor>(
    base: &G,
    initialize_plan: impl FnOnce() -> Result<PlanSteps, String>,
    viewer: PlayerId,
    catalog: &Catalog,
    control: &Control,
) -> (TrialCounts, TrialOutcome, TrialTimings) {
    let inclusive_started = Instant::now();
    let mut timings = TrialTimings::default();
    let mut counts = TrialCounts::default();
    let fork_started = Instant::now();
    let mut game = base.fork();
    timings.fork_micros = fork_started.elapsed().as_micros();
    let beginning = game.rule_boundary();
    let mut root_complete = false;
    let result = (|| -> Result<TrialOutcome, String> {
        let mut plan = initialize_plan()?;
        loop {
            control.check()?;
            counts.advance()?;
            let advance_started = Instant::now();
            let next = game.advance(Budget::new(QUANTUM));
            timings.advance_micros += advance_started.elapsed().as_micros();
            counts.rule_steps = game
                .rule_boundary()
                .checked_sub(beginning)
                .ok_or("sample boundary moved backwards")?;
            match next {
                Advance::Suspended { .. } => continue,
                Advance::Fault(reason) => return Ok(TrialOutcome::EngineFault { reason }),
                Advance::Finished { winner } => {
                    let view = observation(&game, viewer, control, &mut counts, &mut timings)?;
                    let eval_started = Instant::now();
                    let values = evaluations(&view, Some(Some(winner)));
                    timings.evaluation_micros += eval_started.elapsed().as_micros();
                    let digest_started = Instant::now();
                    let digest = game.state_digest();
                    timings.full_state_digest_micros += digest_started.elapsed().as_micros();
                    return Ok(TrialOutcome::Terminal {
                        winner: Some(winner),
                        evaluations: values,
                        state_sha256: digest?,
                    });
                }
                Advance::Draw => {
                    let view = observation(&game, viewer, control, &mut counts, &mut timings)?;
                    let eval_started = Instant::now();
                    let values = evaluations(&view, Some(None));
                    timings.evaluation_micros += eval_started.elapsed().as_micros();
                    let digest_started = Instant::now();
                    let digest = game.state_digest();
                    timings.full_state_digest_micros += digest_started.elapsed().as_micros();
                    return Ok(TrialOutcome::Terminal {
                        winner: None,
                        evaluations: values,
                        state_sha256: digest?,
                    });
                }
                Advance::AwaitingDecision(request) => {
                    if counts.accepted_inputs >= HORIZON {
                        let view = observation(&game, viewer, control, &mut counts, &mut timings)?;
                        let eval_started = Instant::now();
                        let values = evaluations(&view, None);
                        timings.evaluation_micros += eval_started.elapsed().as_micros();
                        let digest_started = Instant::now();
                        let digest = game.state_digest();
                        timings.full_state_digest_micros += digest_started.elapsed().as_micros();
                        return Ok(TrialOutcome::Horizon {
                            evaluations: values,
                            state_sha256: digest?,
                        });
                    }
                    // Trusted host uses only chooser identity from the raw
                    // request; the policy receives the scoped observation.
                    let view =
                        observation(&game, request.player, control, &mut counts, &mut timings)?;
                    let policy_started = Instant::now();
                    let chosen = (|| -> Result<Answer, String> {
                        if let Some(response) = plan.next(&view)? {
                            Ok(response)
                        } else {
                            root_complete = true;
                            search_policy::choose(catalog, &view, &mut || control.check())
                        }
                    })();
                    timings.policy_micros += policy_started.elapsed().as_micros();
                    let response = chosen?;
                    respond(
                        &mut game,
                        &view,
                        response,
                        control,
                        &mut counts,
                        &mut timings,
                    )?;
                }
            }
        }
    })();
    let outcome = match result {
        Ok(outcome) => outcome,
        Err(reason) if reason.starts_with("resource:") => {
            TrialOutcome::ResourceTruncated { reason }
        }
        Err(reason) if !root_complete => TrialOutcome::InfeasibleCandidate { reason },
        Err(reason) => TrialOutcome::PolicyFailure { reason },
    };
    let disposal_started = Instant::now();
    drop(game);
    timings.disposal_micros = disposal_started.elapsed().as_micros();
    timings.inclusive_trial_micros = inclusive_started.elapsed().as_micros();
    (counts, outcome, timings)
}
pub(super) fn build_world(
    catalog: &Catalog,
    capture: &SearchCapture,
    proposal: WorldProposal,
    control: &Control,
    calls: &mut u64,
) -> Result<(SampledGame, RootHandleMap), String> {
    control.check()?;
    *calls += 1;
    let mut result = SampledGame::build(catalog.clone(), capture, proposal, Budget::new(QUANTUM));
    loop {
        match result {
            SampleBuildOutcome::Complete { game, root_map } => return Ok((game, root_map)),
            SampleBuildOutcome::Rejected(reason) => {
                return Err(format!("world_rejected:{reason:?}"));
            }
            SampleBuildOutcome::Incomplete {
                work,
                required_minimum,
            } => {
                control.check()?;
                if *calls >= CORE_CALL_LIMIT || required_minimum > QUANTUM {
                    return Err("resource:world_build_limit".into());
                }
                *calls += 1;
                result = work.resume(Budget::new(QUANTUM));
            }
        }
    }
}
pub(super) fn world_job(
    catalog: &Catalog,
    capture: &SearchCapture,
    proposal: WorldProposal,
    candidates: &[Candidate],
    control: &Control,
    extra: bool,
) -> WorldResult {
    let world_index = proposal.world_index;
    let assignment_digest = proposal
        .assignment_digest()
        .unwrap_or_else(|_| "invalid-assignment".into());
    let mut trials = vec![];
    let mut build_calls = 0;
    let mut base_disposal_micros = 0;
    let build_started = Instant::now();
    let built = if extra && !control.extras_open() {
        Err("not_started:soft_extra_admission_stop".into())
    } else {
        build_world(catalog, capture, proposal, control, &mut build_calls)
    };
    let build_micros = build_started.elapsed().as_micros();
    match built {
        Ok((base, map)) => {
            for (candidate_index, candidate) in candidates.iter().enumerate() {
                let (counts, result, timings) = if extra && !control.extras_open() {
                    (
                        TrialCounts::default(),
                        TrialOutcome::NotStarted {
                            reason: "soft_extra_admission_stop".into(),
                        },
                        TrialTimings::default(),
                    )
                } else if let Err(reason) = control.check() {
                    (
                        TrialCounts::default(),
                        TrialOutcome::NotStarted { reason },
                        TrialTimings::default(),
                    )
                } else {
                    run_trial(
                        &base,
                        &map,
                        candidate,
                        capture.data().context.observation.view.viewer,
                        catalog,
                        control,
                    )
                };
                trials.push(TrialResult {
                    world_index,
                    assignment_digest: assignment_digest.clone(),
                    candidate_index,
                    candidate_id: candidate.candidate_id.clone(),
                    counts,
                    timings,
                    result,
                });
            }
            let dispose_started = Instant::now();
            drop(base);
            base_disposal_micros = dispose_started.elapsed().as_micros();
        }
        Err(reason) => {
            for (candidate_index, candidate) in candidates.iter().enumerate() {
                let result =
                    if reason.starts_with("not_started:") || reason.starts_with("resource:") {
                        TrialOutcome::NotStarted {
                            reason: reason.clone(),
                        }
                    } else {
                        TrialOutcome::InvalidWorld {
                            reason: reason.clone(),
                        }
                    };
                trials.push(TrialResult {
                    world_index,
                    assignment_digest: assignment_digest.clone(),
                    candidate_index,
                    candidate_id: candidate.candidate_id.clone(),
                    counts: TrialCounts::default(),
                    timings: TrialTimings::default(),
                    result,
                });
            }
        }
    }
    WorldResult {
        world_index,
        assignment_digest,
        build_calls,
        build_micros,
        base_disposal_micros,
        trials,
    }
}
