//! Who may read and command a match's seats now. The worker's record alone says
//! who plays a seat; the bearers follow from it, so nothing else is saved.
use crate::{
    auth::{CredentialHashes, granted},
    broker::{Broker, BrokerError},
    ipc::{WorkerCommand, WorkerErrorCode, WorkerReply},
    policy::SeatMode,
    protocol::SeatBootstrap,
    worker::{Handed, SeatChange, SeatOutcome},
};
use mtg_core::PlayerId;
use serde::{Deserialize, Serialize};
use std::{
    path::PathBuf,
    sync::{Mutex, PoisonError},
};
use tokio::sync::watch;

/// What the site asks (game/shared/together.ts `SeatChange`).
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SeatRequest {
    seat: u8,
    to: SeatMode,
    changes: u32,
    /// The seat's wait as `status.json` told it.
    waiting_since: Option<u64>,
}
#[derive(Serialize)]
pub struct SeatAnswer {
    state: SeatOutcome,
    player: SeatMode,
    changes: u32,
}
/// A seat's open wait: since when, and for which decision.
pub type SeatWait = (u8, u64, String);

/// The bearers valid now, and who plays each seat that ever changed.
#[derive(Clone)]
pub struct Access {
    pub credentials: CredentialHashes,
    pub handed: Vec<Handed>,
}
impl Access {
    /// The seat of a bearer and which of the seat's bearers it is.
    pub fn seat(&self, bearer: &str) -> Option<(u8, u32)> {
        let seat = self.credentials.authenticate_seat(bearer)?;
        let handed = self.handed.iter().find(|h| h.seat == seat);
        Some((seat, handed.map_or(0, |h| h.grant)))
    }
}
/// What a hosted match needs to hand its seats over.
pub struct SeatKeys {
    /// The match's own secret, which no seat ever holds.
    pub(crate) operator: String,
    /// Each person's bootstrap file, its bearer the one they began with.
    pub(crate) people: Vec<SeatBootstrap>,
    pub(crate) directory: PathBuf,
}
pub struct SeatDesk {
    access: watch::Sender<Access>,
    keys: Option<SeatKeys>,
    waits: Mutex<Vec<SeatWait>>,
    turn: tokio::sync::Mutex<()>,
}
impl SeatDesk {
    /// Seats that stay with whoever has them.
    pub fn fixed(credentials: CredentialHashes) -> Self {
        let handed = vec![];
        Self {
            access: watch::Sender::new(Access {
                credentials,
                handed,
            }),
            keys: None,
            waits: Mutex::default(),
            turn: tokio::sync::Mutex::default(),
        }
    }
    /// Writes every person's file as the worker's record has their seat.
    pub fn open(
        credentials: CredentialHashes,
        keys: SeatKeys,
        handed: Vec<Handed>,
    ) -> Result<Self, String> {
        let mut desk = Self::fixed(credentials);
        for person in &keys.people {
            crate::lifecycle::save(&keys.file(person), person)?;
        }
        desk.keys = Some(keys);
        desk.install(handed)?;
        Ok(desk)
    }
    pub fn access(&self) -> watch::Receiver<Access> {
        self.access.subscribe()
    }
    pub fn current(&self) -> watch::Ref<'_, Access> {
        self.access.borrow()
    }
    pub fn set_waits(&self, waits: Vec<SeatWait>) {
        *self.waits.lock().unwrap_or_else(PoisonError::into_inner) = waits;
    }
    /// A person who came back gets a new bearer, and the one before it ends.
    fn install(&self, handed: Vec<Handed>) -> Result<(), String> {
        let mut next = self.current().clone();
        for now in &handed {
            let grant = (next.handed.iter().find(|h| h.seat == now.seat)).map_or(0, |h| h.grant);
            if now.grant == grant {
                continue;
            }
            let keys = self.keys.as_ref().ok_or("seat keys unavailable")?;
            let mut file = (keys.people.iter().find(|p| p.viewer == PlayerId(now.seat)))
                .ok_or("not a person's seat")?
                .clone();
            file.capability = granted(&file.match_id, &keys.operator, now.seat, now.grant)?;
            next.credentials.admit(now.seat, &file.capability)?;
            crate::lifecycle::save(&keys.file(&file), &file)?;
        }
        next.handed = handed;
        self.access.send_replace(next);
        Ok(())
    }
    /// One change at a time, seen through to its end whoever still listens.
    pub async fn change(
        &self,
        broker: &Broker,
        request: SeatRequest,
    ) -> Result<SeatAnswer, WorkerErrorCode> {
        let _turn = self.turn.lock().await;
        let seat = request.seat;
        if self.keys.is_none() {
            return Err(WorkerErrorCode::InvalidRequest);
        }
        // A wait that is no longer open names no decision, so nothing matches it.
        let decision = request.waiting_since.map(|seen| {
            let waits = self.waits.lock().unwrap_or_else(PoisonError::into_inner);
            (waits
                .iter()
                .find(|(s, since, _)| *s == seat && *since == seen))
            .map_or_else(String::new, |(.., token)| token.clone())
        });
        let change = SeatChange {
            seat,
            to: request.to,
            changes: request.changes,
            decision,
        };
        match broker.call(WorkerCommand::Seat { change }).await {
            Ok(WorkerReply::Seat {
                outcome, handed, ..
            }) => {
                let (player, changes) = (handed.iter().find(|h| h.seat == seat))
                    .map_or((SeatMode::Person, 0), |h| (h.player, h.changes));
                self.install(handed)
                    .map_err(|_| WorkerErrorCode::Unavailable)?;
                Ok(SeatAnswer {
                    state: outcome,
                    player,
                    changes,
                })
            }
            Ok(WorkerReply::Error { code }) => Err(code),
            Err(BrokerError::Busy) => Err(WorkerErrorCode::Conflict),
            _ => Err(WorkerErrorCode::Unavailable),
        }
    }
}
impl SeatKeys {
    fn file(&self, person: &SeatBootstrap) -> PathBuf {
        self.directory
            .join(format!("seat-{}.json", person.viewer.0))
    }
}
