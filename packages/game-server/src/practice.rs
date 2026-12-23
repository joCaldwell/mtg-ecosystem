//! The practice opponent: the simulator's player behind the seat boundary. It
//! reads the seat's permitted `Observation` and the match's printed cards;
//! a price or option missing there is one it goes without.
use crate::policy::{Automation, PolicyInput, Scripted, SeatMode, SeatPolicy, Seats};
use mtg_contracts::Catalog;
use mtg_core::Answer;
use mtg_sim::policy::{Policy, PolicyMemory};
use std::sync::Arc;

/// `Policy::Develop`, with [`Scripted`] for what it can't answer.
pub struct Practice {
    catalog: Arc<Catalog>,
    memory: PolicyMemory,
    backup: Scripted,
    /// The turn of the last Cancel, which `backup` plays out: it remembers
    /// what it tried, where `memory` would announce the same thing again.
    handed_over: Option<u64>,
}
impl Practice {
    pub fn new(catalog: Arc<Catalog>) -> Self {
        Self {
            catalog,
            memory: PolicyMemory::default(),
            backup: Scripted::default(),
            handed_over: None,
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
        let turn = observation.view.turn.number;
        let checked = |answer: Answer| d.check(&answer).map(|()| answer);
        if self.handed_over != Some(turn)
            && let Ok(answer) = self
                .memory
                .choose(&self.catalog, Policy::Develop, observation)
                .and_then(checked)
        {
            return Ok(answer);
        }
        match self.backup.decide(input).and_then(checked) {
            Err(_) if d.cancel => {
                self.handed_over = Some(turn);
                Ok(Answer::Cancel)
            }
            answer => answer,
        }
    }
}
