//! The practice opponent: the simulator's player behind the seat boundary. It
//! reads the seat's permitted `Observation` and the match's printed cards;
//! a price or option missing there is one it goes without.
use crate::policy::{Automation, PolicyInput, Scripted, SeatMode, SeatPolicy, Seats};
use mtg_contracts::Catalog;
use mtg_core::{Answer, Reason, TurnStep};
use mtg_sim::policy::{Policy, PolicyMemory};
use std::sync::Arc;

/// `Policy::Develop`, with [`Scripted`] for what it can't answer.
pub struct Practice {
    catalog: Arc<Catalog>,
    memory: PolicyMemory,
    backup: Scripted,
    /// The turn of the last rewound action, which `backup` plays out: it
    /// remembers what it tried, where `memory` would do the same thing again.
    handed_over: Option<u64>,
    /// The turn, combat and step of the last attack or block declaration.
    declared: Option<(u64, usize, TurnStep)>,
}
impl Practice {
    pub fn new(catalog: Arc<Catalog>) -> Self {
        Self {
            catalog,
            memory: PolicyMemory::default(),
            backup: Scripted::default(),
            handed_over: None,
            declared: None,
        }
    }
    /// `automation`'s seats with a practice opponent in each `bot` seat.
    pub fn seats(automation: Automation, catalog: &Arc<Catalog>) -> Seats {
        let mut seats = Seats::scripted(automation);
        for (seat, mode) in (0..).zip(automation.seats) {
            if mode == SeatMode::Bot {
                let policy = Box::new(Self::new(catalog.clone()));
                seats = seats.with_policy(seat, policy, Seats::BUDGET);
            }
        }
        seats
    }
}
impl SeatPolicy for Practice {
    fn decide(&mut self, input: &PolicyInput<'_>) -> Result<Answer, String> {
        let observation = input.observation;
        let d = (observation.decision.as_ref()).ok_or("no pending decision")?;
        let at = &observation.view.turn;
        let turn = at.number;
        if matches!(d.reason, Reason::Attackers | Reason::Blockers) {
            // CR 508.1h-j, 509.1d-f, 734.1: a declaration comes back when its
            // cost wasn't paid, and `Develop` can't see that cost.
            let declaration = Some((turn, at.schedule.combats(), at.step));
            if self.declared == declaration {
                self.handed_over = Some(turn);
            }
            self.declared = declaration;
        }
        let checked = |answer: Answer| d.check(&answer).map(|()| answer);
        if self.handed_over != Some(turn)
            && let Ok(answer) = self
                .memory
                .choose(&self.catalog, Policy::Develop, observation)
                .and_then(checked)
        {
            return Ok(answer);
        }
        let answer = match self.backup.decide(input).and_then(checked) {
            Err(_) if d.cancel => Ok(Answer::Cancel),
            answer => answer,
        };
        if answer == Ok(Answer::Cancel) {
            self.handed_over = Some(turn);
        }
        answer
    }
}
