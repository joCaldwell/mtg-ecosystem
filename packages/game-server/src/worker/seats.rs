//! Who plays a seat that began as a person's, and the one operation that
//! changes it. It is saved in order with the players' answers and answers
//! nothing itself: the open decision stays as it is.
use super::*;
use crate::policy::SeatMode;

/// Refuses a change of a seat that began as a bot's.
pub const NOT_A_PERSONS: &str = "seat never was a person's";
/// A person's seat whose player ever changed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Handed {
    pub seat: u8,
    pub player: SeatMode,
    /// How often its player changed.
    pub changes: u32,
    /// How often its person came back; each time their bearer is another one.
    pub grant: u32,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SeatChange {
    pub seat: u8,
    pub to: SeatMode,
    /// The seat's `Handed::changes` as whoever asks saw it.
    pub changes: u32,
    /// The decision they saw open for it, which must still be; `None` for none.
    pub decision: Option<String>,
}
/// What became of a change; only `Changed` had an effect.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SeatOutcome {
    Changed,
    /// The seat's player or decision is no longer the one seen.
    Stale,
    /// The seat has left the game, so only a bot may still take it.
    Out,
    Over,
    /// A rules error stopped the game for good.
    Stopped,
}
impl HostState {
    /// Who plays `seat`, which began as a person's.
    pub fn handed(&self, seat: u8) -> Handed {
        (self.handed.iter().find(|h| h.seat == seat).cloned()).unwrap_or(Handed {
            seat,
            player: SeatMode::Person,
            changes: 0,
            grant: 0,
        })
    }
}
/// `seat`'s player becomes `to`, in live play and in replay alike. Its clock
/// starts anew, and a match that stood still for that clock alone goes on.
pub(super) fn hand_over(
    host: &mut HostState,
    seat: u8,
    to: SeatMode,
    go_on: u8,
) -> Result<(), String> {
    let mut handed = host.handed(seat);
    if handed.player == to
        || host.rule_fault.is_some()
        || matches!(host.phase, WorkerPhase::Finished { .. })
    {
        return Err("invalid seat change".into());
    }
    handed.player = to;
    handed.changes += 1;
    handed.grant += u32::from(to == SeatMode::Person);
    host.handed.retain(|h| h.seat != seat);
    host.handed.push(handed);
    host.handed.sort_by_key(|h| h.seat);
    host.go_on = go_on;
    *(host.remaining_ns)
        .get_mut(usize::from(seat))
        .ok_or("invalid seat change")? = DECISION_CLOCK_NS;
    let expired = WorkerPhase::Paused {
        reason: PauseReason::ClockExpired,
    };
    let mut clocks = host.ready.iter().zip(host.remaining_ns);
    if host.phase == expired && !clocks.any(|(ready, left)| *ready && left == 0) {
        host.phase = WorkerPhase::Waiting;
    }
    Ok(())
}
impl Worker {
    /// Whether a bearer of `grant` may command `seat`: nobody else's hand may,
    /// not even with a command sent before the seat was handed over.
    pub fn commands(&self, seat: u8, grant: u32) -> bool {
        let handed = self.host.handed(seat);
        handed.player == SeatMode::Person && handed.grant == grant
    }
    /// The seats out of the game or about to be, by a concession still to be
    /// processed; none before it has dealt its first hands.
    fn left(&self) -> Result<Vec<u8>, String> {
        let mut left: Vec<u8> = (self.host.outstanding.iter())
            .filter(|sent| matches!(sent.identity, CoreInputIdentity::Concession { .. }))
            .map(|sent| sent.seat)
            .collect();
        let budget = Budget::new(QUANTUM * QUERY_LIMIT);
        let gone = |p: &&mtg_core::VisiblePlayer| p.status == mtg_core::PlayerStatus::Left;
        // The rules answer nobody until that concession is processed.
        if !left.is_empty() {
            if let Some(shown) = self.recent.view(0) {
                let shown = shown.to_observation();
                left.extend(shown.view.players.iter().filter(gone).map(|p| p.player.0));
            }
            return Ok(left);
        }
        if let QueryResult::Rejected(mtg_core::QueryRejection::UnavailableDuringSetup) =
            self.game.observe(PlayerId(0), budget)
        {
            return Ok(vec![]);
        }
        let players = observe_rules(&self.game, 0)?.view.players;
        Ok(players.iter().filter(gone).map(|p| p.player.0).collect())
    }
    /// Whether nobody plays their own seat while one that was handed over is
    /// still in the game. The site ends such a game: bots play it to no result.
    pub(super) fn deserted(&self) -> bool {
        let handed = &self.host.handed;
        if handed.iter().all(|h| h.player == SeatMode::Person) {
            return false;
        }
        let Ok(left) = self.left() else {
            return false;
        };
        let mut still = (self.game.seating().all().map(|s| s.0))
            .filter(|&s| !self.automated_seats[usize::from(s)] && !left.contains(&s))
            .map(|s| self.host.handed(s).player)
            .peekable();
        still.peek().is_some() && still.all(|player| player != SeatMode::Person)
    }
    /// The person who is asked whether to go on at a limit, once `change` is
    /// made: the first still playing.
    pub(super) fn asked(&self, change: Option<(u8, SeatMode)>) -> Result<u8, String> {
        let left = self.left()?;
        let people: Vec<u8> = (self.game.seating().all().map(|s| s.0))
            .filter(|&s| !self.automated_seats[usize::from(s)])
            .filter(|&s| {
                let changed = change.filter(|(seat, _)| *seat == s);
                changed.map_or_else(|| self.host.handed(s).player, |(_, to)| to) == SeatMode::Person
            })
            .collect();
        let first = people
            .iter()
            .find(|&s| !left.contains(s))
            .or(people.first());
        Ok(first.copied().unwrap_or(0))
    }
    /// Hands a person's seat to another player, or back to them.
    pub fn change_seat(
        &mut self,
        change: &SeatChange,
        now: Instant,
    ) -> Result<SeatOutcome, String> {
        let SeatChange { seat, to, .. } = *change;
        let index = usize::from(seat);
        if self.halted {
            return Err("worker is halted".into());
        }
        if self.automated_seats.get(index) != Some(&false) {
            return Err(NOT_A_PERSONS.into());
        }
        let busy = Instant::now();
        let elapsed = self.elapsed(now)?;
        let mut host = self.host.clone();
        debit(&mut host, elapsed);
        if matches!(host.phase, WorkerPhase::Finished { .. }) {
            return Ok(SeatOutcome::Over);
        }
        if host.rule_fault.is_some() {
            return Ok(SeatOutcome::Stopped);
        }
        let handed = host.handed(seat);
        let answered = (change.decision.as_ref())
            .is_some_and(|seen| !host.ready[index] || host.decisions[index].as_ref() != Some(seen));
        // Time that ran out is a bot's to play on, and passing would hide it.
        let late = to == SeatMode::Passive && host.ready[index] && host.remaining_ns[index] == 0;
        if handed.changes != change.changes || handed.player == to || answered || late {
            return Ok(SeatOutcome::Stale);
        }
        if self.left()?.contains(&seat) && to != SeatMode::Bot {
            return Ok(SeatOutcome::Out);
        }
        let go_on = self.asked(Some((seat, to)))?;
        hand_over(&mut host, seat, to, go_on)?;
        let pubs = publications(
            &self.game,
            &self.recent,
            &self.host,
            &mut host,
            false,
            None,
            None,
            self.game.seating().seats(|_| false),
        )?;
        self.commit(
            CandidateState {
                game: self.game.fork(),
                host,
                execution_updates: vec![],
            },
            Action::Seat { seat, to, go_on },
            elapsed,
            pubs,
            None,
            now,
        )?;
        self.autopilot[index] = Default::default();
        self.streak = None;
        self.play_seat(seat, to);
        if let Some(anchor) = self.last_sample {
            self.last_sample = anchor.checked_add(busy.elapsed());
        }
        Ok(SeatOutcome::Changed)
    }
    /// This process's own policy for `seat` follows its player.
    pub(super) fn play_seat(&mut self, seat: u8, player: SeatMode) {
        let seating = self.game.seating();
        let bot = Box::new(crate::practice::Practice::new(self.catalog.clone()));
        (self.automation)
            .get_or_insert_with(|| {
                crate::policy::Seats::scripted(crate::policy::Automation::persons(seating))
            })
            .play(seat, player, bot);
    }
}
