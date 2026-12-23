//! White-box forwarding traits for non-`Game` engine types.

use crate::engine::{
    Budget, CardId, CommanderLedger, Game, History, MatchRandom, PermittedHistory, PermittedView,
    PlayerId, SnapshotVerifier, Work, Zone, stored_history::StoredPermittedView,
};
use mtg_contracts::Quantity;
use serde::Serialize;

/// Crate-private generic `History` methods that white-box test binaries call.
pub trait HistoryTestkit<T> {
    fn canonical_entry_bytes(&self, index: usize) -> Result<&[u8], String>
    where
        T: Serialize;
    fn canonical_entry_bytes_with(
        &self,
        index: usize,
        initialize: impl FnOnce(&T) -> Result<Box<[u8]>, String>,
    ) -> Result<&[u8], String>;
    fn eq_reflexive(&self, other: &History<T>) -> bool
    where
        T: Eq;
}
impl<T> HistoryTestkit<T> for History<T> {
    fn canonical_entry_bytes(&self, index: usize) -> Result<&[u8], String>
    where
        T: Serialize,
    {
        History::canonical_entry_bytes(self, index)
    }
    fn canonical_entry_bytes_with(
        &self,
        index: usize,
        initialize: impl FnOnce(&T) -> Result<Box<[u8]>, String>,
    ) -> Result<&[u8], String> {
        History::canonical_entry_bytes_with(self, index, initialize)
    }
    fn eq_reflexive(&self, other: &History<T>) -> bool
    where
        T: Eq,
    {
        History::eq_reflexive(self, other)
    }
}

// ---- generated forwarding traits ----
/// Crate-private `Budget` methods that white-box test binaries call.
pub trait BudgetTestkit {
    fn consume(&mut self) -> bool;
}
impl BudgetTestkit for Budget {
    fn consume(&mut self) -> bool {
        Budget::consume(self)
    }
}

/// Crate-private `CommanderLedger` methods that white-box test binaries call.
pub trait CommanderLedgerTestkit {
    fn record_cast(&mut self, card: CardId, caster: PlayerId, from: Zone) -> Result<(), String>;
    fn record_damage(
        &mut self,
        card: CardId,
        recipient: PlayerId,
        combat: bool,
        actual: &Quantity,
    ) -> Result<(), String>;
}
impl CommanderLedgerTestkit for CommanderLedger {
    fn record_cast(&mut self, card: CardId, caster: PlayerId, from: Zone) -> Result<(), String> {
        CommanderLedger::record_cast(self, card, caster, from)
    }
    fn record_damage(
        &mut self,
        card: CardId,
        recipient: PlayerId,
        combat: bool,
        actual: &Quantity,
    ) -> Result<(), String> {
        CommanderLedger::record_damage(self, card, recipient, combat, actual)
    }
}

/// Crate-private `MatchRandom` methods that white-box test binaries call.
pub trait MatchRandomTestkit {
    fn word(&mut self, stream: u64) -> Result<u32, String>;
}
impl MatchRandomTestkit for MatchRandom {
    fn word(&mut self, stream: u64) -> Result<u32, String> {
        MatchRandom::word(self, stream)
    }
}

/// Crate-private `PermittedHistory` methods that white-box test binaries call.
pub trait PermittedHistoryTestkit {
    fn push_public(&mut self, view: PermittedView);
    fn push_stored(&mut self, view: StoredPermittedView);
    fn stored(&self, index: usize) -> Option<&StoredPermittedView>;
}
impl PermittedHistoryTestkit for PermittedHistory {
    fn push_public(&mut self, view: PermittedView) {
        PermittedHistory::push_public(self, view)
    }
    fn push_stored(&mut self, view: StoredPermittedView) {
        PermittedHistory::push_stored(self, view)
    }
    fn stored(&self, index: usize) -> Option<&StoredPermittedView> {
        PermittedHistory::stored(self, index)
    }
}

/// Crate-private `SnapshotVerifier` methods that white-box test binaries call.
pub trait SnapshotVerifierTestkit {
    fn verify_game(&mut self, game: Game, digest: String) -> Result<Game, String>;
}
impl SnapshotVerifierTestkit for SnapshotVerifier {
    fn verify_game(&mut self, game: Game, digest: String) -> Result<Game, String> {
        SnapshotVerifier::verify_game(self, game, digest)
    }
}

/// Crate-private `Work` methods that white-box test binaries call.
pub trait WorkTestkit {
    fn belongs_to_viewer(&self, viewer: PlayerId) -> bool;
}
impl WorkTestkit for Work {
    fn belongs_to_viewer(&self, viewer: PlayerId) -> bool {
        Work::belongs_to_viewer(self, viewer)
    }
}
