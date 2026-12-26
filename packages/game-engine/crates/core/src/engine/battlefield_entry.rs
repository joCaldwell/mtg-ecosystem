//! CR 119.4, 614.1c and 614.12.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
//! - `choices`: entry payment and reveal choices, suspended entry stepping, and entry validation.
//! - `replacements`: prospective entry previews, entering as a copy, and entry replacement/counter application.

use super::*;
use mtg_contracts::kir::CounterKind;

mod choices;
mod replacements;

pub(super) use choices::entry_offer;
#[cfg(feature = "testkit")]
pub(crate) use choices::with_fixture_entry_allowed;
pub(in crate::engine) use replacements::own_entry_copy;
pub(super) use replacements::{
    entry_counter_asks, entry_definition, entry_preview, place_entry_counters,
};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PendingEntry {
    object: ObjectId,
    controller: PlayerId,
    cause: BatchCause,
    pub(super) resume: FrameLink,
    /// The move already enters tapped; paying the life is still allowed.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    force_tapped: bool,
}

impl PendingEntry {
    /// The player whose land play this entry is (CR 305.1).
    pub(super) fn land_player(&self) -> Option<PlayerId> {
        match self.cause {
            BatchCause::LandPlay { player, .. } => Some(player),
            _ => None,
        }
    }

    /// CR 614.12: the entrant's card, read as the face it enters with.
    fn entrant(&self) -> ObjectId {
        ObjectId {
            face: named_face(self.object, &self.cause),
            ..self.object
        }
    }
}

/// CR 712.9: the face a suspended entry's cause names.
fn named_face(object: ObjectId, cause: &BatchCause) -> CardFace {
    match cause {
        BatchCause::LandPlay { face, .. } => *face,
        _ => object.face,
    }
}

/// CR 614.12: the choice an entering permanent's own replacement offers
/// its incoming controller; declining it, or being unable to make it,
/// makes the permanent enter tapped.
#[derive(Clone, Debug)]
pub(in crate::engine) enum EntryChoice {
    /// CR 119.4: pay this much life.
    Life(Quantity),
    /// CR 701.20a: reveal one card matching this filter from your hand.
    Reveal(mtg_contracts::kir::Pred),
}

#[derive(Default)]
pub(super) struct EntryModifiers<'a> {
    pub(super) tapped: bool,
    /// CR 122.6: counters the effect gives the entrant.
    pub(super) counters: &'a [(CounterKind, Quantity)],
    /// CR 614.12: what the entrant must be as it enters to get them.
    pub(super) counted: Option<&'a mtg_contracts::kir::Pred>,
    /// CR 702.82a: counters for what was given to the entrant.
    pub(super) given: Option<(CounterKind, Quantity)>,
    pub(super) accepted: Option<bool>,
    pub(super) attached_to: Option<AttachmentHost>,
    pub(super) resolving_spell: Option<StackId>,
    /// CR 508.4: the entrant enters attacking.
    pub(super) attacking: Option<EntryAttack>,
    pub(super) face: faces::EnteringFace,
    /// CR 406.3: a card exiled face down, and who may look at it.
    pub(super) exiled_face_down: Option<FaceDownExile>,
    /// CR 702.103b: it enters as a bestowed Aura.
    pub(super) bestowed: bool,
}

/// CR 707.9e: the last copy rule's added counters and whether it enters
/// tapped.
pub(super) type CopyAdditions = (Vec<mtg_contracts::kir::EntryCounter>, bool);

pub(super) enum EntryCopy {
    Entered(Option<CopyAdditions>),
    /// CR 303.4g: it copied an Aura with nothing to enchant.
    Hostless,
    Forbidden,
}

#[derive(Clone)]
pub struct ProspectiveEntryState {
    pub(super) entrant: ObjectId,
    pub(super) previous: Option<Object>,
}

pub(super) struct ProspectiveEntry {
    pub(super) characteristics: Characteristics,
    pub(super) printed_abilities_lost: bool,
}

impl RulesTxn {
    #[inline]
    pub(super) fn new_zone_object(
        &self,
        id: ObjectId,
        controller: PlayerId,
        zone: Zone,
        face_down: Option<FaceDown>,
        timestamp: Option<u64>,
        modifiers: &EntryModifiers,
    ) -> Object {
        new_zone_object(self, id, controller, zone, face_down, timestamp, modifiers)
    }
}

fn new_zone_object(
    txn: &RulesTxn,
    id: ObjectId,
    controller: PlayerId,
    zone: Zone,
    face_down: Option<FaceDown>,
    timestamp: Option<u64>,
    modifiers: &EntryModifiers,
) -> Object {
    Object {
        choices: vec![],
        completion_costs: None,
        id,
        controller,
        default_controller: controller,
        zone,
        face_down,
        copy: None,
        copy_ends: None,
        merged: Vec::new(),
        bestowed: modifiers.bestowed,
        // CR 301.5c, 702.151b: put onto the battlefield attached.
        reconfigured: modifiers.attached_to.is_some()
            && (txn.physical_definition(id.card)).is_ok_and(attachments::prints_reconfigure),
        tapped: modifiers.tapped,
        attached_to: modifiers.attached_to,
        attachment_timestamp: timestamp.filter(|_| modifiers.attached_to.is_some()),
        battlefield_entry_turn: timestamp.map(|_| txn.state.rules.turn.number),
        battlefield_entry_timestamp: timestamp,
        control_upkeeps: timestamp.map(|_| {
            txn.state.rules.players[controller.0 as usize]
                .steps
                .upkeeps()
        }),
        keyword_timestamp: timestamp,
        keyword_rank: txn.apnap_rank(controller),
        exiled_face_down: None,
        phased_out: None,
        plus_one_counters: Quantity::zero(),
        loyalty_counters: Quantity::zero(),
        loyalty_used_turn: None,
        counters: vec![],
        marks: Default::default(),
        suspected_at: None,
        transforms: 0,
        exile_permission: None,
        marked_damage: Quantity::zero(),
        attack_ready: false,
        dealt_damage: false,
        deathtouch_damage: false,
        entered_with: BTreeSet::new(),
    }
}
