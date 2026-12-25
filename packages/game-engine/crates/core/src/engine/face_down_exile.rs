//! CR 406.3–4 and 400.7: a card exiled face down.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;

/// CR 406.3, 406.3a: a card exiled face down, stored on that exact exile
/// object. Only the players in `lookers` may look at it; it has no
/// characteristics, and leaving exile turns it face up (CR 400.7).
#[mtg_de::via_value]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FaceDownExile {
    lookers: Seats<bool>,
}

impl FaceDownExile {
    /// Exiled face down, `player` alone may look at it (CR 702.143a).
    pub(super) fn seen_by(seating: Seating, player: PlayerId) -> Self {
        let mut lookers = Self::nobody(seating);
        lookers.allow(player);
        lookers
    }

    /// Exiled face down unseen.
    pub(super) fn nobody(seating: Seating) -> Self {
        Self {
            lookers: seating.seats(|_| false),
        }
    }

    /// Exiled face down after every player saw it.
    pub(super) fn everyone(seating: Seating) -> Self {
        Self {
            lookers: seating.seats(|_| true),
        }
    }

    /// CR 406.3: once allowed, `player` may keep looking at it.
    pub(super) fn allow(&mut self, player: PlayerId) {
        self.lookers[player] = true;
    }

    pub(super) fn may_look(&self, viewer: PlayerId) -> bool {
        self.lookers[viewer]
    }
}
