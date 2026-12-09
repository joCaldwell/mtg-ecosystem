//! Automated seats. Every automated seat decides through one `SeatPolicy`:
//! the seat's permitted wire `Observation` (its `decision` carries the legal
//! candidates and answer shape), a per-decision seed and a deadline in, an
//! `Answer` out. The worker submits that answer through the same validated
//! command path as a human seat.
use mtg_core::{Action, Answer, Candidate, Flag, Observation, Reason, Shape};
use std::{
    sync::mpsc,
    time::{Duration, Instant},
};

/// One automated decision's inputs. Nothing beyond the seat's permitted view.
pub struct PolicyInput<'a> {
    pub seat: u8,
    pub observation: &'a Observation,
    /// Deterministic per (match, seat, decision); never derived from the
    /// match's private seed.
    pub seed: u64,
    /// An answer after this instant is discarded for the scripted fallback.
    pub deadline: Instant,
}

/// The seam a scripted bot, an in-process model or a local inference service
/// implements. `decide` may block until `input.deadline`; wrap a policy that
/// can overrun it in [`Threaded`].
pub trait SeatPolicy: Send {
    fn decide(&mut self, input: &PolicyInput<'_>) -> Result<Answer, String>;
}

/// The Foundations scripted seat: passes priority, keeps its opening hand,
/// returns its commander to the command zone and answers every other decision
/// with each slot's first `min` allowed candidates. Port of the SDK's
/// `foundationsPolicy` (sdk/src/examples/foundations-consumer.ts).
pub struct Scripted;
impl SeatPolicy for Scripted {
    fn decide(&mut self, input: &PolicyInput<'_>) -> Result<Answer, String> {
        let observation = input.observation;
        let decision = observation.decision.as_ref().ok_or("no pending decision")?;
        if observation.view.viewer.0 != input.seat || decision.player.0 != input.seat {
            return Err("foreign observation".into());
        }
        let wanted = match decision.reason {
            Reason::Priority => Candidate::Action {
                action: Action::Pass,
            },
            Reason::CommanderReturn { .. } => Candidate::Flag {
                flag: Flag::CommandZone,
            },
            Reason::OpeningHand { .. } => Candidate::Flag { flag: Flag::Keep },
            _ => return minimum_pick(&decision.shape),
        };
        let Shape::Pick { slots, .. } = &decision.shape else {
            return Err("unexpected decision shape".into());
        };
        let index = decision.index(&wanted).ok_or("candidate not offered")?;
        if !slots
            .first()
            .is_some_and(|slot| slot.allowed.contains(&index))
        {
            return Err("candidate not allowed".into());
        }
        Ok(Answer::Pick {
            picks: vec![vec![index]],
        })
    }
}
/// Each pick slot takes its first `min` allowed candidates (an optional
/// choice is declined). No search for another legal pick.
fn minimum_pick(shape: &Shape) -> Result<Answer, String> {
    let Shape::Pick { slots, .. } = shape else {
        return Err("unexpected decision shape".into());
    };
    let picks = slots
        .iter()
        .map(|slot| {
            slot.allowed
                .get(..slot.min as usize)
                .map(<[u32]>::to_vec)
                .ok_or("slot minimum exceeds allowed candidates")
        })
        .collect::<Result<Vec<_>, _>>()?;
    let answer = Answer::Pick { picks };
    shape.check(&answer)?;
    Ok(answer)
}

/// Runs a policy that may block (a model, or a call to a local inference
/// service) on its own thread. `decide` waits until the deadline at most; a
/// late answer is dropped, so the seat falls back.
pub struct Threaded {
    requests: mpsc::Sender<(u64, u8, Box<Observation>, u64, Instant)>,
    answers: mpsc::Receiver<(u64, Result<Answer, String>)>,
    next: u64,
}
impl Threaded {
    pub fn spawn(mut policy: impl SeatPolicy + 'static) -> Self {
        let (requests, inbox) = mpsc::channel::<(u64, u8, Box<Observation>, u64, Instant)>();
        let (outbox, answers) = mpsc::channel();
        std::thread::spawn(move || {
            while let Ok(mut request) = inbox.recv() {
                // Only the newest request can still be waited on.
                while let Ok(newer) = inbox.try_recv() {
                    request = newer;
                }
                let (id, seat, observation, seed, deadline) = request;
                if Instant::now() >= deadline {
                    continue;
                }
                let input = PolicyInput {
                    seat,
                    observation: &observation,
                    seed,
                    deadline,
                };
                if outbox.send((id, policy.decide(&input))).is_err() {
                    break;
                }
            }
        });
        Self {
            requests,
            answers,
            next: 0,
        }
    }
}
impl SeatPolicy for Threaded {
    fn decide(&mut self, input: &PolicyInput<'_>) -> Result<Answer, String> {
        self.next += 1;
        self.requests
            .send((
                self.next,
                input.seat,
                Box::new(input.observation.clone()),
                input.seed,
                input.deadline,
            ))
            .map_err(|_| "policy thread stopped")?;
        loop {
            let left = input.deadline.saturating_duration_since(Instant::now());
            match self.answers.recv_timeout(left) {
                Ok((id, answer)) if id == self.next => return answer,
                Ok(_) => {}
                Err(_) => return Err("policy budget exceeded".into()),
            }
        }
    }
}

/// Which seats the worker plays, and how. Host configuration, not match state.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Automation {
    pub seats: [bool; 4],
    /// Minimum wall time between automated decisions, for readability.
    pub pace: Duration,
}
impl Automation {
    /// `--worker` argument form: `none` or seat digits, then `@` pace in ms.
    pub fn arg(&self) -> String {
        let seats: String = (0..4u8)
            .filter(|&s| self.seats[usize::from(s)])
            .map(|s| char::from(b'0' + s))
            .collect();
        format!(
            "{}@{}",
            if seats.is_empty() { "none" } else { &seats },
            self.pace.as_millis()
        )
    }
    pub fn parse(text: &str) -> Result<Self, String> {
        let (seats, pace) = text.split_once('@').ok_or("invalid automation")?;
        let mut automation = Self {
            pace: Duration::from_millis(pace.parse().map_err(|_| "invalid automation pace")?),
            ..Self::default()
        };
        if seats != "none" {
            for digit in seats.bytes() {
                let seat = digit.wrapping_sub(b'0');
                if seat >= 4 || std::mem::replace(&mut automation.seats[usize::from(seat)], true) {
                    return Err("invalid automated seat".into());
                }
            }
        }
        if automation.arg() != text || automation.pace > Duration::from_secs(10) {
            return Err("invalid automation".into());
        }
        Ok(automation)
    }
}

/// Every automated seat's policy, its per-decision budget and the scripted
/// fallback used when the policy errs, overruns or offers an off-shape answer.
pub struct Seats {
    pub automation: Automation,
    policies: [Option<(Box<dyn SeatPolicy>, Duration)>; 4],
}
impl Seats {
    pub const BUDGET: Duration = Duration::from_millis(200);
    pub fn scripted(automation: Automation) -> Self {
        Self {
            automation,
            policies: std::array::from_fn(|seat| {
                automation.seats[seat]
                    .then(|| (Box::new(Scripted) as Box<dyn SeatPolicy>, Self::BUDGET))
            }),
        }
    }
    /// Replace an automated seat's policy (a model, a local service).
    pub fn with_policy(mut self, seat: u8, policy: Box<dyn SeatPolicy>, budget: Duration) -> Self {
        if let Some(slot) = self.policies.get_mut(usize::from(seat))
            && slot.is_some()
        {
            *slot = Some((policy, budget));
        }
        self
    }
    pub fn automated(&self, seat: u8) -> bool {
        self.policies
            .get(usize::from(seat))
            .is_some_and(Option::is_some)
    }
    pub fn decide(
        &mut self,
        seat: u8,
        observation: &Observation,
        seed: u64,
    ) -> Result<Answer, String> {
        let (policy, budget) = self
            .policies
            .get_mut(usize::from(seat))
            .and_then(Option::as_mut)
            .ok_or("seat is not automated")?;
        let input = PolicyInput {
            seat,
            observation,
            seed,
            deadline: Instant::now() + *budget,
        };
        let shape = &observation
            .decision
            .as_ref()
            .ok_or("no pending decision")?
            .shape;
        match policy.decide(&input) {
            Ok(answer) if Instant::now() <= input.deadline && shape.check(&answer).is_ok() => {
                Ok(answer)
            }
            _ => Scripted.decide(&input),
        }
    }
}
