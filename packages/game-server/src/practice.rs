//! The practice opponent: the simulator's player behind the seat boundary. It
//! reads the seat's permitted `Observation` and the match's printed cards;
//! a price or option missing there is one it goes without.
use crate::policy::{Automation, PolicyInput, Scripted, SeatMode, SeatPolicy, Seats};
use mtg_contracts::Catalog;
use mtg_core::{Answer, Candidate, Flag, Observation, Reason, TurnStep, Zone};
use mtg_sim::policy::{Policy, PolicyMemory, is_land};
use std::sync::Arc;

/// CR 103.5: a mulligan draws this many cards, then some go to the bottom.
const OPENING_HAND: u8 = 7;
/// The smallest hand a mulligan may leave the bot.
const SMALLEST_HAND: u8 = 5;

/// `Policy::Develop`, with [`Scripted`] for what it can't answer. It takes a
/// mulligan only for a hand with no land.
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
/// CR 103.5: whether the bot takes a mulligan: its hand has no land, and the
/// next one, `bottom` cards short, isn't too small.
fn mulligans(observation: &Observation, bottom: u8) -> bool {
    let owner = observation.view.viewer;
    let mut hand = (observation.view.objects.iter()).filter(|o| o.zone == Zone::Hand { owner });
    bottom + SMALLEST_HAND <= OPENING_HAND && !hand.any(is_land)
}
/// CR 103.5: swaps another card into `order`, the cards going to the bottom,
/// when it holds every land in the hand.
fn keep_a_land(observation: &Observation, order: &mut [u32]) {
    let Some(d) = &observation.decision else {
        return;
    };
    let land = |i: u32| match d.candidates.get(i as usize) {
        Some(Candidate::Object { object }) => {
            (observation.view.objects.iter()).any(|o| o.handle == *object && is_land(o))
        }
        _ => false,
    };
    let kept: Vec<u32> = (0..d.candidates.len() as u32)
        .filter(|i| !order.contains(i))
        .collect();
    if !kept.iter().any(|&i| land(i))
        && let Some(&spare) = kept.first()
        && let Some(put_back) = order.iter_mut().find(|i| land(**i))
    {
        *put_back = spare;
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
        if let Reason::OpeningHand {
            bottom_if_mulligan, ..
        } = d.reason
            && mulligans(observation, bottom_if_mulligan)
        {
            return d.pick_one(&Candidate::Flag {
                flag: Flag::Mulligan,
            });
        }
        let checked = |mut answer: Answer| {
            if let (Reason::BottomOpening, Answer::Order { order }) = (&d.reason, &mut answer) {
                keep_a_land(observation, order);
            }
            d.check(&answer).map(|()| answer)
        };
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
