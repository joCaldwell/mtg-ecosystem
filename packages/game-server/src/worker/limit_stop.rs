//! A resource limit stops play at the last good boundary. A limit that grows
//! with the game's room offers Go on, which raises the room and runs the
//! refused advance again; any other limit is the game's last stop.
use super::{HostState, PauseReason, RuleFaultDiagnostic, WorkerPhase, observe_rules};
use crate::protocol::{
    CommandBody, CommandEnvelope, GoOnOffer, LimitKind, LimitStop, PilotNamed, RejectionReason,
};
use mtg_core::{Game, PermittedView, PlayerId, RuleFault, Seats};
use serde::{Deserialize, Serialize};

pub(super) const PHASE: WorkerPhase = WorkerPhase::Paused {
    reason: PauseReason::LimitStop,
};
/// The seat whose Go on counts: the game's owner.
const OWNER: PlayerId = PlayerId(0);

/// The limit play stopped at, kept until an advance gets past it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LimitStopState {
    /// For the operator, never for a seat. It has no fault when a view was
    /// too large to send.
    pub diagnostic: RuleFaultDiagnostic,
    /// The room Go on asks for.
    pub to: Option<u32>,
    /// What was resolving, as each seat's own view names it.
    pub causes: Seats<Option<PilotNamed>>,
}
impl LimitStopState {
    fn limit(&self) -> (LimitKind, Option<u32>) {
        let number = |n: &usize| u32::try_from(*n).ok();
        match &self.diagnostic.fault {
            None => (LimitKind::View, None),
            Some(RuleFault::TokenCapacityExceeded { capacity, .. }) => {
                (LimitKind::Tokens, Some(*capacity))
            }
            Some(RuleFault::EventGroupCapacityExceeded { capacity, .. }) => {
                (LimitKind::ThingsAtOnce, number(capacity))
            }
            Some(RuleFault::DamageCapacityExceeded { capacity, .. }) => {
                (LimitKind::Damage, number(capacity))
            }
            Some(RuleFault::TokenHistoryCapacityExceeded { capacity, .. }) => {
                (LimitKind::TokensMade, number(capacity))
            }
            Some(RuleFault::EffectCapacityExceeded { capacity, .. }) => {
                (LimitKind::Effects, number(capacity))
            }
            Some(RuleFault::StackCapacityExceeded { .. }) => (LimitKind::Stack, None),
            Some(RuleFault::HistoryCapacityExceeded { .. }) => (LimitKind::History, None),
            Some(RuleFault::RepeatCapacityExceeded { .. }) => (LimitKind::Repeats, None),
            Some(
                RuleFault::TriggerIdCapacityExceeded { .. }
                | RuleFault::StackIdCapacityExceeded { .. }
                | RuleFault::EventGroupDepthCapacityExceeded { .. }
                | RuleFault::ManaKindCapacityExceeded { .. },
            ) => (LimitKind::Other, None),
        }
    }
    fn seen_by(&self, seat: usize) -> LimitStop {
        let (limit, number) = self.limit();
        LimitStop {
            limit,
            number,
            cause: self.causes[seat].clone(),
            // Each room holds twice the last, and so does every limit in it.
            go_on: (self.to.zip(number)).map(|(to, number)| GoOnOffer {
                to,
                next: number * 2,
                player: OWNER,
            }),
        }
    }
}
impl HostState {
    /// The limit `seat` is told of: while play stands still at it, and while
    /// it goes on past it.
    pub(super) fn stop(&self, seat: usize) -> Option<LimitStop> {
        let told = self.phase == PHASE || self.phase == WorkerPhase::Running;
        self.limit_stop
            .as_ref()
            .filter(|_| told)
            .map(|stop| stop.seen_by(seat))
    }
}

/// The stack entry at `at` as `view` names it. An entry the view shows no name
/// for has none.
pub fn cause(view: &PermittedView, at: usize) -> Option<PilotNamed> {
    let named = crate::autopilot::named(view.stack.get(at)?, view);
    (!named.face_down && named != PilotNamed::default()).then_some(named)
}
/// What was resolving on `candidate`, by each seat's own view of it.
fn causes(candidate: &Game) -> Seats<Option<PilotNamed>> {
    candidate.seating().seats(|seat| {
        let at = candidate.fault_entry()?;
        cause(&observe_rules(candidate, seat.0).ok()?.view, at)
    })
}
/// Stops `host` at the typed limit `candidate` faulted at.
pub(super) fn pause(host: &mut HostState, candidate: &Game, diagnostic: RuleFaultDiagnostic) {
    let mut stop = LimitStopState {
        diagnostic,
        to: None,
        causes: host.ready.map_ref(|_| None),
    };
    let (limit, _) = stop.limit();
    if !matches!(limit, LimitKind::History | LimitKind::Other) {
        stop.causes = causes(candidate);
    }
    if matches!(
        limit,
        LimitKind::Tokens | LimitKind::ThingsAtOnce | LimitKind::Damage
    ) {
        stop.to = candidate.next_room();
    }
    host.phase = PHASE;
    host.limit_stop = Some(stop);
}
/// Stops `host` before an advance whose view is too large to send.
pub(super) fn pause_at_view(host: &mut HostState, game: &Game) {
    host.phase = PHASE;
    host.limit_stop = Some(LimitStopState {
        diagnostic: RuleFaultDiagnostic {
            reason: "view too large to send".into(),
            fault: None,
            boundary: game.rule_boundary(),
        },
        to: None,
        causes: host.ready.map_ref(|_| None),
    });
}

/// Why `host` refuses `request` before the rules see it: the one check of live
/// play and of both replay branches.
pub(super) fn refusal(
    host: &HostState,
    seat: u8,
    request: &CommandEnvelope,
    revision: u64,
) -> Option<RejectionReason> {
    let offered = host.phase == PHASE && PlayerId(seat) == OWNER;
    let offer = (host.limit_stop.as_ref()).and_then(|stop| stop.to.filter(|_| offered));
    match (&host.phase, &request.command) {
        (WorkerPhase::Finished { .. }, _) => Some(RejectionReason::AlreadyFinished),
        (_, CommandBody::GoOn { to }) if offer != Some(*to) => {
            Some(RejectionReason::InvalidResponse)
        }
        (WorkerPhase::Paused { .. }, CommandBody::Decision { .. } | CommandBody::Concede) => {
            Some(RejectionReason::ResourcePaused)
        }
        _ if request.expected_revision.get() != revision => Some(RejectionReason::StaleRevision),
        _ => None,
    }
}
