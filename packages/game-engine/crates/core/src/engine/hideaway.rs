//! CR 400.7, 406.3–4, 607.2a, 608.2h and 702.75a–b.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;

/// Stored on the exact exile object. Moving or removing that object discards
/// the link, independently of what happens to its source or either controller.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HideawayLink {
    card: ObjectId,
    source: ObjectId,
    source_block: u32,
    source_handles: [publish::StoredObjectHandle; 4],
}

impl HideawayLink {
    pub(super) fn source_handle(&self, viewer: PlayerId) -> &publish::StoredObjectHandle {
        &self.source_handles[viewer.0 as usize]
    }
}

/// CR 406.3, 406.3a: a card exiled face down, stored on that exact exile
/// object. Only the players in `lookers` may look at it; it has no
/// characteristics, and leaving exile turns it face up (CR 400.7).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FaceDownExile {
    lookers: [bool; 4],
}

impl FaceDownExile {
    /// Exiled face down, `player` alone may look at it (CR 702.143a).
    pub(super) fn seen_by(player: PlayerId) -> Self {
        let mut lookers = [false; 4];
        lookers[player.0 as usize] = true;
        Self { lookers }
    }

    pub(super) fn may_look(&self, viewer: PlayerId) -> bool {
        self.lookers[viewer.0 as usize]
    }
}

impl RulesTxn {
    #[inline]
    pub(super) fn grant_hideaway_looks(&mut self, controllers: &BTreeMap<ObjectId, PlayerId>) {
        grant_hideaway_looks(self, controllers)
    }

    #[inline]
    pub(super) fn validate_hideaway_links(&self) -> Result<(), String> {
        validate_hideaway_links(self)
    }
}

fn grant_hideaway_looks(txn: &mut RulesTxn, controllers: &BTreeMap<ObjectId, PlayerId>) {
    let live = std::array::from_fn::<_, 4, _>(|seat| txn.is_live(PlayerId(seat as u8)));
    for o in txn.rules_mut().objects.values_mut() {
        if let Some(link) = &o.hideaway
            && let Some(face_down) = &mut o.exiled_face_down
            && let Some(p) = controllers.get(&link.source)
            && live[p.0 as usize]
        {
            face_down.lookers[p.0 as usize] = true;
        }
    }
}
fn validate_hideaway_links(txn: &RulesTxn) -> Result<(), String> {
    for o in txn.state.rules.objects.values() {
        let Some(link) = &o.hideaway else { continue };
        let Some(face_down) = &o.exiled_face_down else {
            return Err("hideaway link without a face-down exile".into());
        };
        let owner = txn
            .state
            .rules
            .cards
            .get(&o.id.card)
            .ok_or("missing hideaway card owner")?
            .owner;
        let producer = false;
        let mut controller_permitted = true;
        if let Some(current) = txn.state.rules.objects.get(&link.source.card) {
            if link.source.incarnation > current.id.incarnation
                || (current.id == link.source && current.zone != Zone::Battlefield)
            {
                return Err("invalid hideaway source incarnation".into());
            }
            if current.id == link.source
                && current.present_on_battlefield()
                && txn.is_live(current.controller)
            {
                controller_permitted = face_down.may_look(current.controller);
            }
        }
        if o.id != link.card
            || o.zone != Zone::Exile
            || o.controller != owner
            || !face_down.may_look(owner)
            || !producer
            || !controller_permitted
        {
            return Err("invalid face-down exile link".into());
        }
    }
    Ok(())
}
