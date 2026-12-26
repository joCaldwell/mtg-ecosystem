//! Broker step batching, automated seat policies, and player autopilot.

use std::time::Instant;

use super::ops::apply_input;
use super::{
    AUTOMATED_STEPS, ClockControl, CoreOperation, PauseReason, PilotedAnswer, Worker, WorkerPhase,
    observe,
};
use crate::protocol::{
    CommandBody, CommandEnvelope, Counter, ExecutionStatus, RejectionReason, SubmissionResult,
};
use mtg_contracts::sha256;
use mtg_core::{Answer, PlayerId};

impl Worker {
    /// The seats this worker plays itself from the start. Host configuration;
    /// the players saved since then come after it.
    pub fn set_automation(&mut self, seats: crate::policy::Seats) {
        self.automated_seats = seats.automation.automated();
        self.automation = Some(seats);
        for handed in self.host.handed.clone() {
            self.play_seat(handed.seat, handed.player);
        }
    }

    /// How many seats began as a person's. A game among people stays one,
    /// whoever plays their seats by now.
    pub(super) fn people(&self) -> usize {
        self.automated_seats.iter().filter(|bot| !**bot).count()
    }

    /// One broker step (an advance or a clock control), then every automated
    /// decision it exposes. Commits inside the step sync once, before the reply.
    pub fn step(
        &mut self,
        now: Instant,
        operation: impl FnOnce(&mut Self, Instant) -> Result<ExecutionStatus, String>,
    ) -> Result<ExecutionStatus, String> {
        if self.halted {
            return Err("worker is halted".into());
        }
        self.store.begin_batch()?;
        let result = operation(self, now).and_then(|_| self.automate());
        // The step's last record binds the digest of the state it left, and
        // every `SNAPSHOT_RECORDS` that state's snapshot too once every seat's
        // published view matches the committed view.
        let take_snapshot =
            self.head.state_sha256.is_none() && self.snapshot_due() && self.views_match_committed();
        let digest = match self.head.state_sha256 {
            None if take_snapshot => self
                .game
                .snapshot_with_digest()
                .map(|(snapshot, digest)| (Some(digest), Some(snapshot))),
            None => self.game.state_digest().map(|digest| (Some(digest), None)),
            Some(_) => Ok((None, None)),
        };
        let synced = digest.and_then(|(digest, snapshot)| self.store.end_batch(digest, snapshot));
        match synced {
            Ok(Some(head)) => {
                if take_snapshot {
                    self.snapshot_sequence = head.sequence;
                    self.keep_board();
                }
                self.head = head;
            }
            Ok(None) => {}
            Err(reason) => {
                self.halted = true;
                result?;
                return Err(format!(
                    "durable step commit failed; worker halted: {reason}"
                ));
            }
        }
        let bounded = result?;
        // An automated seat still ready (step bound or pacing) reports Running
        // so the broker steps again instead of waiting for a clock tick.
        let pending = matches!(self.host.phase, WorkerPhase::Waiting)
            && (bounded
                || self.automation.as_ref().is_some_and(|seats| {
                    self.game
                        .seating()
                        .all()
                        .any(|s| seats.automated(s.0) && self.host.ready[s])
                }) && !self.deserted());
        Ok(if pending {
            ExecutionStatus::Running
        } else {
            self.host.phase.execution_status()
        })
    }

    /// Answers pending automated-seat decisions, advancing between them, until
    /// another seat must act, the game stops or the step bound is reached.
    /// Each answer is the seat's own submission: same decoder, revision check
    /// and core validation as a human command.
    /// True when the step bound ended it with work possibly left.
    #[doc(hidden)]
    pub fn automate(&mut self) -> Result<bool, String> {
        let mut seats = self.automation.take().unwrap_or_else(|| {
            let persons = crate::policy::Automation::persons(self.game.seating());
            crate::policy::Seats::scripted(persons)
        });
        let result = self.automate_with(&mut seats);
        self.automation = Some(seats);
        result
    }

    fn automate_with(&mut self, seats: &mut crate::policy::Seats) -> Result<bool, String> {
        let pace = seats.automation.pace;
        let (mut answered, mut advances) = (0, 0);
        let started = Instant::now();
        // The last thing done was an autopilot answer, not yet advanced past.
        let mut piloted = false;
        // The last thing done was an automated answer, not yet advanced past.
        let mut automated_answered = false;
        loop {
            if self.halted {
                return Ok(false);
            }
            // A step does one thing at least before its bounds end it.
            let spent = answered + advances > 0
                && (answered >= AUTOMATED_STEPS
                    || advances >= 4 * AUTOMATED_STEPS
                    || started.elapsed() >= self.step_budget);
            match self.host.phase {
                WorkerPhase::Running => {
                    let due = self.snapshot_due();
                    if spent && !piloted && !(automated_answered && due) {
                        return Ok(true);
                    }
                    self.advance(Instant::now())?;
                    advances += 1;
                    piloted = false;
                    automated_answered = false;
                    continue;
                }
                WorkerPhase::Waiting => {}
                WorkerPhase::Paused { .. } | WorkerPhase::Finished { .. } => break,
            }
            // A seat's own autopilot answers first, past the soft bound, and
            // is never paced: the decisions it answers never reach a step
            // boundary, so the client never sees one open and answers it too.
            if let Some((seat, token, answer, pass)) = self.piloted(seats)? {
                answered += 1;
                piloted = self.piloted_answer(seat, token.clone(), answer)?;
                let pilot = &mut self.autopilot[usize::from(seat)];
                if piloted {
                    if let Some(pass) = pass {
                        pilot.record(pass);
                    }
                } else {
                    pilot.pay = None;
                    pilot.skip = Some(token);
                }
                continue;
            }
            if spent {
                return Ok(true);
            }
            let Some(seat) = (self.game.seating().all())
                .find(|&s| seats.automated(s.0) && self.host.ready[s])
                .map(|s| s.0)
            else {
                break;
            };
            if self.deserted() {
                break;
            }
            if !pace.is_zero() && answered > 0 {
                // Paced: one decision per step, so each one is published.
                break;
            }
            let accepted = self.automated_answer(seats, seat, pace);
            self.last_automated = Some(Instant::now());
            answered += 1;
            match accepted {
                Ok(true) => {
                    automated_answered = true;
                }
                // A storage failure halts the worker; recovery owns it.
                Err(error) if self.halted => return Err(error),
                // Anything else would repeat after recovery: pause instead.
                Ok(false) | Err(_) => {
                    self.streak = None;
                    self.clock(
                        ClockControl::ResourcePause {
                            reason: PauseReason::AutomationFailed,
                        },
                        Instant::now(),
                    )?;
                    break;
                }
            }
        }
        Ok(false)
    }

    /// The first non-automated ready seat whose autopilot answers its decision.
    fn piloted(&mut self, seats: &crate::policy::Seats) -> Result<Option<PilotedAnswer>, String> {
        for PlayerId(seat) in self.game.seating().all() {
            let index = usize::from(seat);
            let pilot = &self.autopilot[index];
            if seats.automated(seat)
                || !self.host.ready[index]
                || (pilot.stops.is_none() && pilot.pay.is_none())
            {
                continue;
            }
            let Ok(observation) = self.observe_seat(seat) else {
                continue;
            };
            self.autopilot[index].expire(&observation.view);
            let Some(token) = observation.decision.as_ref().map(|d| d.id.clone()) else {
                continue;
            };
            if let Some((answer, pass)) = self.autopilot[index].answer(&observation) {
                return Ok(Some((seat, token, answer, pass)));
            }
        }
        Ok(None)
    }

    /// An autopilot answer, submitted as the seat's own command.
    fn piloted_answer(
        &mut self,
        seat: u8,
        token: mtg_core::DecisionToken,
        answer: Answer,
    ) -> Result<bool, String> {
        let command_id = super::autopilot_command_id(&self.identity.match_id, seat, &token)?;
        let request = CommandEnvelope {
            protocol_version: crate::protocol::PROTOCOL_VERSION,
            command_id,
            expected_revision: Counter::new(self.host.viewer_cursors[usize::from(seat)]),
            command: CommandBody::Decision { token, answer },
        };
        Ok(matches!(
            self.submit_local(seat, request, Instant::now())?,
            SubmissionResult::Accepted { .. }
        ))
    }

    /// The id of the seat's open decision, if any.
    pub fn open_decision(&self, seat: u8) -> Option<mtg_core::DecisionToken> {
        if let Some((seq, ready)) = &self.cached_ready
            && *seq == self.head.sequence
            && let Some(committed) = ready.get(usize::from(seat)).and_then(Option::as_ref)
        {
            return committed
                .decision
                .as_ref()
                .filter(|d| d.player.0 == seat)
                .map(|d| d.id.clone());
        }
        observe(&self.game, seat)
            .ok()?
            .decision
            .filter(|d| d.player.0 == seat)
            .map(|d| d.id)
    }

    /// Replaces the seat's stops when sent, notes the decision it asked the
    /// host to answer, and starts auto-pay when asked for the open payment
    /// decision at the seat's current revision and core advises one. The
    /// decision open now is never answered by new stops unless asked: the
    /// player may be answering it. True when auto-pay started.
    pub fn set_autopilot(
        &mut self,
        seat: u8,
        request: crate::protocol::AutopilotRequest,
    ) -> Result<bool, String> {
        if !self.game.seating().has(PlayerId(seat)) || self.halted {
            return Err("invalid autopilot seat".into());
        }
        // Setup has no observation yet: the stops wait for the first decision.
        let observation = self.observe_seat(seat).ok();
        let open = observation
            .as_ref()
            .and_then(|obs| obs.decision.as_ref())
            .filter(|d| d.player.0 == seat)
            .map(|d| d.id.clone());
        // A yield and the answer that takes it are one request. A late
        // answer must not install its yield over the next decision.
        if request.answer.is_some() && request.answer != open {
            return Ok(false);
        }
        let revision = self.store.viewer_cursor(seat)?;
        let company = self.people() > 1;
        let pilot = &mut self.autopilot[usize::from(seat)];
        pilot.asked = request.answer;
        if request.stops.is_some() || request.pay.is_some() {
            if let Some(stops) = request.stops {
                pilot.install(stops, company);
            }
            pilot.skip = open.clone();
            pilot.pay = None;
        }
        let Some(pay) = request.pay else {
            return Ok(false);
        };
        let Some(observation) = observation else {
            return Ok(false);
        };
        if !matches!(self.host.phase, WorkerPhase::Waiting)
            || pay.expected_revision.get() != revision
            || open.as_ref() != Some(&pay.token)
        {
            return Ok(false);
        }
        let reserved = pay.reserve.as_ref().map_or(0, Vec::len);
        if pay.plan.is_none() && (!pay.taps.is_empty() || pay.reserve.is_some())
            || reserved > crate::protocol::MAX_STAGED
        {
            return Ok(false);
        }
        let client = pay.plan.map(|plan| crate::autopilot::SeatPlan {
            plan,
            taps: pay.taps,
            reserve: pay.reserve,
        });
        let Some(paying) = crate::autopilot::plan(&self.catalog, &observation, client) else {
            return Ok(false);
        };
        if !paying.taps.is_empty() {
            let Some(
                shape @ mtg_core::Shape::Pay {
                    step: mtg_core::PayStep::Produce { tapped, .. },
                    ..
                },
            ) = observation.decision.as_ref().map(|d| &d.shape)
            else {
                return Ok(false);
            };
            let pay = mtg_core::PayAnswer::Tap {
                picks: paying.taps.clone(),
            };
            if !paying.taps.starts_with(tapped)
                || paying.taps.iter().any(|pick| pick.pay.is_none())
                || shape.check(&mtg_core::Answer::Pay { pay }).is_err()
            {
                return Ok(false);
            }
        }
        pilot.skip = None;
        pilot.pay = Some(paying);
        Ok(true)
    }

    /// The seat's autopilot status after a request; its ask is spent.
    pub fn autopilot_status(&mut self, seat: u8) -> Option<crate::protocol::PilotStatus> {
        let observation = self.observe_seat(seat).ok();
        let pilot = self.autopilot.get_mut(usize::from(seat))?;
        pilot.asked = None;
        pilot.status(observation.as_ref())
    }

    /// One automated answer, submitted as the seat's own command. Pacing and
    /// policy time are host time, charged to no seat's clock.
    fn automated_answer(
        &mut self,
        seats: &mut crate::policy::Seats,
        seat: u8,
        pace: std::time::Duration,
    ) -> Result<bool, String> {
        let busy = Instant::now();
        if !pace.is_zero()
            && let Some(last) = self.last_automated
        {
            std::thread::sleep((last + pace).saturating_duration_since(Instant::now()));
        }
        let committed = self.observe_committed_seat(seat)?;
        let token = committed
            .decision
            .as_ref()
            .ok_or("automated seat lost its decision")?
            .id
            .clone();
        // A seat that keeps answering within one step makes no progress.
        let at = (seat, committed.turn_number(), committed.turn_step());
        let run = match self.streak {
            Some((last, run)) if last == at => run + 1,
            _ => 1,
        };
        self.streak = Some((at, run));
        if run > self.streak_limit {
            return Ok(false);
        }
        // Command ID and policy seed derive from the public decision
        // token, never from the match's private seed.
        let key = sha256(
            format!(
                "mtg-server automated seat\0{}\0{seat}\0{}",
                self.identity.match_id,
                serde_json::to_string(&token).map_err(|e| e.to_string())?
            )
            .as_bytes(),
        );
        let seed = u64::from_str_radix(&key[32..48], 16).map_err(|e| e.to_string())?;
        let answer = seats.decide_committed(seat, &committed, seed);
        if let Some(anchor) = self.last_sample {
            self.last_sample = Some(
                anchor
                    .checked_add(busy.elapsed())
                    .ok_or("clock anchor overflow")?,
            );
        }
        let refused = match answer {
            Ok(answer) => match self.automated_submit(seat, &token, &key, 0, answer.clone())? {
                SubmissionResult::Accepted { .. } => return Ok(true),
                SubmissionResult::Rejected {
                    reason: RejectionReason::InvalidResponse,
                    ..
                } => Some(answer),
                _ => return Ok(false),
            },
            Err(_) => None,
        };
        // Core refused the policy's answer (or it gave none): the first
        // structurally valid alternative core accepts on a fork, before the
        // match pauses. A dry run journals nothing and, like the policy's
        // time, is charged to no seat's clock.
        let searching = Instant::now();
        let decision = (committed.decision.as_ref()).ok_or("automated seat lost its decision")?;
        let retry = crate::policy::alternatives(decision)
            .into_iter()
            .filter(|answer| refused.as_ref() != Some(answer))
            .find(|answer| {
                apply_input(
                    &mut self.game.fork(),
                    &CoreOperation::Decision {
                        seat: PlayerId(seat),
                        token: token.clone(),
                        answer: answer.clone(),
                    },
                )
                .is_ok()
            });
        if let Some(anchor) = self.last_sample {
            self.last_sample = Some(
                anchor
                    .checked_add(searching.elapsed())
                    .ok_or("clock anchor overflow")?,
            );
        }
        let Some(answer) = retry else {
            return Ok(false);
        };
        Ok(matches!(
            self.automated_submit(seat, &token, &key, 1, answer)?,
            SubmissionResult::Accepted { .. }
        ))
    }

    /// One automated submission. Attempt 0 keeps the token-derived command
    /// ID; a retry derives its own, as an ID never carries two bodies.
    fn automated_submit(
        &mut self,
        seat: u8,
        token: &mtg_core::DecisionToken,
        key: &str,
        attempt: u8,
        answer: Answer,
    ) -> Result<SubmissionResult, String> {
        let command_id = if attempt == 0 {
            key[..32].into()
        } else {
            sha256(format!("{key}\0retry {attempt}").as_bytes())[..32].into()
        };
        let request = CommandEnvelope {
            protocol_version: crate::protocol::PROTOCOL_VERSION,
            command_id,
            expected_revision: Counter::new(self.host.viewer_cursors[usize::from(seat)]),
            command: CommandBody::Decision {
                token: token.clone(),
                answer,
            },
        };
        self.submit_local(seat, request, Instant::now())
    }
}
