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
    /// CR 406.4: the batch of events that exiled it, and so its pile. A card
    /// with none is a pile of its own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pile: Option<u64>,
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
            pile: None,
        }
    }

    /// Exiled face down after every player saw it.
    pub(super) fn everyone(seating: Seating) -> Self {
        Self {
            lookers: seating.seats(|_| true),
            pile: None,
        }
    }

    /// CR 406.3: once allowed, `player` may keep looking at it.
    pub(super) fn allow(&mut self, player: PlayerId) {
        self.lookers[player] = true;
    }

    pub(super) fn may_look(&self, viewer: PlayerId) -> bool {
        self.lookers[viewer]
    }

    /// CR 406.4: it arrived in exile with the others of `batch`.
    pub(super) fn piled(self, batch: u64) -> Self {
        Self {
            pile: Some(batch),
            ..self
        }
    }

    pub(super) fn pile(&self) -> Option<u64> {
        self.pile
    }
}

impl RulesTxn {
    /// CR 406.4: `picked` as it is once every face-down card in exile that
    /// `player` may not look at only names its pile, from which chance takes
    /// one of the `offered` cards.
    pub(super) fn picked_from_piles(
        &mut self,
        player: PlayerId,
        offered: &[ObjectId],
        picked: Vec<ObjectId>,
    ) -> Result<Vec<ObjectId>, String> {
        let mut found: Vec<ObjectId> = vec![];
        for object in picked {
            let object = match self.unseen_pile(player, object) {
                None => object,
                Some(pile) => {
                    let mut unseen: Vec<_> = offered
                        .iter()
                        .copied()
                        .filter(|id| {
                            !found.contains(id) && self.unseen_pile(player, *id) == Some(pile)
                        })
                        .collect();
                    // The order in which they were offered may tell nothing.
                    unseen.sort();
                    match u32::try_from(unseen.len()).map_err(|_| "pile overflow")? {
                        1 => unseen[0],
                        size => unseen[self.random_rank(player, size)? as usize],
                    }
                }
            };
            found.push(object);
        }
        Ok(found)
    }

    /// The pile of a face-down card in exile that `player` may not look at.
    fn unseen_pile(&self, player: PlayerId, object: ObjectId) -> Option<Pile> {
        let hidden = self.current(object).ok()?.exiled_face_down?;
        (!hidden.may_look(player)).then(|| hidden.pile().map_or(Pile::Alone(object), Pile::Of))
    }
}

/// CR 406.4: a pile of face-down cards in exile.
#[derive(Clone, Copy, PartialEq)]
enum Pile {
    Of(u64),
    Alone(ObjectId),
}
