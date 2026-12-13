//! CR 406.3–4 and 400.7: a card exiled face down.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;

/// CR 406.3, 406.3a: a card exiled face down, stored on that exact exile
/// object. Only the players in `lookers` may look at it; it has no
/// characteristics, and leaving exile turns it face up (CR 400.7).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FaceDownExile {
    lookers: [bool; 4],
}

impl FaceDownExile {
    /// Exiled face down, `player` alone may look at it (CR 702.143a).
    pub(super) fn seen_by(player: PlayerId) -> Self {
        let mut lookers = Self::default();
        lookers.allow(player);
        lookers
    }

    /// Exiled face down after every player saw it.
    pub(super) fn everyone() -> Self {
        Self { lookers: [true; 4] }
    }

    /// CR 406.3: once allowed, `player` may keep looking at it.
    pub(super) fn allow(&mut self, player: PlayerId) {
        self.lookers[player.0 as usize] = true;
    }

    pub(super) fn may_look(&self, viewer: PlayerId) -> bool {
        self.lookers[viewer.0 as usize]
    }
}
