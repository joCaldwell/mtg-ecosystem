//! Triggered abilities: what each event triggers, the invocations that wait
//! or are on the stack, and what they keep of it. The event itself is a
//! [`Deed`]; the invocation's binding owns the captured objects, their
//! frozen facts and their seat handles.
//!
//! Modules:
//! - `binding`: `EventBinding` and captured object bindings.
//! - `collect`: the events of committed batches and stack announcements.
//! - `invariants`: restore validation and placement target binding for triggers.
//! - `matching`: `Frozen` facts, `CreatureTypeSet`, and predicate evaluation.
//! - `observe`: observer passes and trigger enqueuing.
//! - `order_reads`: trigger ordering reads captured across pending and stack entries.
//! - `placement`: APNAP trigger ordering and stack placement frames.
//! - `state_triggers`: CR 603.8 state-triggered ability checks.
//! - `targeting`: spell/ability target-trigger drafts and collection.
use super::*;
mod binding;
pub mod collect;
mod invariants;
mod matching;
mod order_reads;
pub(in crate::engine) use order_reads::TriggerReads;
pub(super) mod observe;
mod placement;
mod state_triggers;
pub(super) mod targeting;
pub(super) use targeting::TargetTriggerDraft;

use crate::query::{PlayerView, player_in};
pub use binding::EventBinding;
use deeds::{Deed, DeedKey, Proof};
use history_query::HistoryFact;
pub(in crate::engine) use invariants::Referents;
pub use matching::CreatureTypeSet;
pub(in crate::engine) use matching::{
    Frozen, SharedValues, all_hold, cast_as_holds, cast_facts, cast_facts_hold, cast_zone_holds,
    holds, most, most_alike, names, spell_facts_hold, spent_on, step_begins, type_comparison_sets,
};
use mtg_contracts::kir::{
    self, EventAct, EventAmountRole, EventObjectRole, EventPattern, Ref, Turned,
};
pub(in crate::engine) use observe::intrinsic_trigger_cards;

/// CR 113.6k, 702.29c: whether a card in `zone` can trigger `ability`. "When
/// you discard (or cycle) this card" triggers from whatever public zone a
/// replacement sent the card to (CR 603.2f); any other from its own zone.
fn functions_in(ability: &TriggeredAbility, zone: &Zone) -> bool {
    match zone {
        Zone::Battlefield | Zone::Exile | Zone::Graveyard { .. } if puts_source_card(ability) => {
            true
        }
        Zone::Battlefield => ability.functioning_zone == FunctioningZone::Battlefield,
        Zone::Stack => ability.functioning_zone == FunctioningZone::Stack,
        Zone::Exile => ability.functioning_zone == FunctioningZone::Exile,
        Zone::Hand { .. } => ability.functioning_zone == FunctioningZone::Hand,
        Zone::Graveyard { .. } => ability.functioning_zone == FunctioningZone::Graveyard,
        Zone::Library { .. } | Zone::Command { .. } => false,
    }
}

fn puts_source_card(ability: &TriggeredAbility) -> bool {
    ability
        .condition
        .event()
        .is_some_and(EventPattern::puts_source_card)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct TriggerId(pub u64);
pub fn is_zero(value: &u64) -> bool {
    *value == 0
}
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PendingTrigger {
    #[serde(
        default,
        skip_serializing_if = "crate::engine::linked_returns::LinkOrigin::printed"
    )]
    pub(super) link_origin: linked_returns::LinkOrigin,
    /// CR 113.7a, 712.15: the values whose ability triggered; `None` for a
    /// sourceless trigger.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_key: Option<copiable_identity::ValuesKey>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub match_condition: Option<ConditionEvidence>,
    pub id: TriggerId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<ObjectId>,
    pub controller: PlayerId,
    pub ability: EffectiveTriggerAbility,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_facts: Option<ObjectBefore>,
    pub(super) source_handles: Vec<publish::StoredObjectHandle>,
    event: TriggerOccurrenceId,
    pub deed: Deed,
    pub(super) binding: EventBinding,
    #[serde(default, skip_serializing_if = "order_reads::OrderReads::is_empty")]
    order_reads: order_reads::OrderReads,
    /// CR 113.7a, 608.2h: a granted trigger's grantor as the ability
    /// triggered, last known once it leaves.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) grantor: Option<Box<actions::GrantorFacts>>,
    /// CR 303.4m, 603.10a: the player host, or the host's controller where the
    /// event names that player, as observed by this event.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) enchanted_player: Option<PlayerId>,
    /// CR 603.2d: which additional time this ability triggered on its
    /// occurrence (0 for the first).
    #[serde(default, skip_serializing_if = "crate::engine::state::is_zero_count")]
    pub(super) repeat: u32,
}
impl PendingTrigger {
    /// The pending ability's intervening-condition bindings (CR 603.4).
    pub(super) fn instance(&self) -> TriggerInstance<'_> {
        TriggerInstance {
            ability: self.ability,
            source: self.source,
            key: self.source_key,
            controller: self.controller,
            source_facts: self.source_facts.as_ref(),
            deed: &self.deed,
            binding: &self.binding,
        }
    }
    /// CR 113.7: whether a granted trigger was granted by the object that
    /// has it, as recorded when it triggered.
    pub(super) fn own_grant(&self) -> bool {
        self.grantor
            .as_deref()
            .is_some_and(|grantor| grantor.granted_by(self.source, &self.source_handles))
    }
    fn source_id(&self) -> Result<ObjectId, String> {
        self.source
            .ok_or_else(|| "this trigger has no object source".into())
    }

    /// CR 113.7a: the values whose ability triggered.
    pub(in crate::engine) fn source_key(&self) -> Result<copiable_identity::ValuesKey, String> {
        self.source_key
            .ok_or_else(|| "this trigger has no object source".into())
    }

    /// CR 734.1: whether this trigger came from one of these members'
    /// occurrences; a reversed cost reverses every member of each.
    pub(super) fn caused_by_any(&self, events: &[EventId]) -> bool {
        events.iter().any(|event| self.caused_by(&event.occurrence))
    }
    pub(super) fn caused_by_activation(&self, activation: StackId) -> bool {
        matches!(&self.event, TriggerOccurrenceId::Activation(id) if id.activation == activation)
    }
    pub(super) fn caused_by(&self, occurrence: &OccurrenceId) -> bool {
        matches!(&self.event, TriggerOccurrenceId::Batch(id) if id == occurrence)
    }
}

impl TriggerInstance<'_> {
    fn validate_binding(
        &self,
        txn: &RulesTxn,
        enchanted_player: Option<PlayerId>,
    ) -> Result<(), String> {
        if enchanted_player.is_some_and(|p| {
            !txn.seating().has(p)
                || !matches!(self.ability, EffectiveTriggerAbility::Intrinsic { .. })
        }) {
            return Err("invalid enchanted player evidence".into());
        }
        // Which attackers or shared counters matched is its own text's.
        let counted = !self.deed.attackers().is_empty() || self.deed.shared_placement().is_some();
        let definition = counted
            .then(|| txn.effective_trigger(self.key, self.ability))
            .transpose()?;
        self.binding.validate(
            txn,
            self.deed,
            definition.as_ref().and_then(|row| row.condition.event()),
            PlayerView {
                you: self.controller,
                enchanted_player,
                chosen: (self.source_facts)
                    .map(|facts| facts.kept().players())
                    .unwrap_or_default(),
            },
        )
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TriggerPlacement {
    pub(super) resume: FrameLink,
    cleanup: bool,
    changed: bool,
    remaining: Vec<PlayerId>,
    before: u64,
    order: Vec<TriggerId>,
}
impl TriggerPlacement {
    /// The triggers equal to `entry`'s that are still to be put on the stack.
    pub(in crate::engine) fn equal_waiting(&self, txn: &RulesTxn, entry: &StackInstance) -> usize {
        (txn.state.rules.pending_triggers.iter())
            .filter(|t| t.id.0 < self.before && t.controller == entry.controller)
            .filter(|t| t.source_key == entry.source_key)
            .filter(|t| matches!(&entry.kind, StackKind::Triggered { ability, .. } if *ability == t.ability))
            .count()
    }
}
/// Batch occurrences and completed casts have independent identity domains.
/// The untagged batch alternative preserves the existing {batch,path} bytes;
/// cast IDs name the real SpellCast event, not an invented event-group slot.
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(untagged)]
pub enum TriggerOccurrenceId {
    Batch(OccurrenceId),
    Cast(CastOccurrenceId),
    Target(TargetOccurrenceId),
    /// CR 603.2c, 707.10: one spell copy put onto the stack.
    Copy(CopyOccurrenceId),
    /// CR 603.7a: one unit of a cast's mana; each carries its own delayed
    /// trigger, so the spent units are counted apart.
    ManaSpent(ManaSpentOccurrenceId),
    /// CR 602.2, 603.2c: one completed activation of a non-mana ability.
    Activation(ActivationOccurrenceId),
    /// CR 705.2: the identity allocated to the settled random instruction.
    Random(RandomOccurrenceId),
    /// CR 603.8: a state trigger names its source incarnation, so one
    /// instance per ability and incarnation is pending or on the stack.
    State(StateOccurrenceId),
}
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StateOccurrenceId {
    pub state_source: ObjectId,
}
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RandomOccurrenceId {
    pub outcome: u64,
}
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ActivationOccurrenceId {
    pub activation: StackId,
}
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ManaSpentOccurrenceId {
    pub cast: StackId,
    pub unit: u32,
}
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CastOccurrenceId {
    pub cast: StackId,
}
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CopyOccurrenceId {
    pub copy: StackId,
}
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TargetOccurrenceId {
    pub targeting: StackId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) update: Option<spell_copy::TargetUpdateId>,
}

/// Which triggers a restored game holds already, by what triggered them.
#[derive(Default)]
struct TriggerOccurrences {
    committed: BTreeSet<CommittedTrigger>,
}

/// A committed trigger instance: source, ability, what it triggered on and
/// its additional-trigger repeat (CR 603.2d).
type CommittedTrigger = (
    Option<ObjectId>,
    Option<copiable_identity::ValuesKey>,
    EffectiveTriggerAbility,
    TriggeredOn,
    u32,
);

/// CR 603.2c: what one trigger instance is distinct by.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum TriggeredOn {
    /// One committed member, however it is called: anywhere, once.
    Member(DeedKey),
    /// What an occurrence did with no member of its own: to what, to whom,
    /// where it was attacked and which of several effects it was.
    Part {
        event: TriggerOccurrenceId,
        act: Option<EventAct>,
        subject: Option<ObjectId>,
        whom: Option<PlayerId>,
        defender: Option<deeds::AttackDefenderKey>,
        key: Option<DeedKey>,
        ordinal: Option<u32>,
    },
    /// CR 400.7: a particular incarnation enters once and dies once, even if
    /// a saved trigger gives it a second occurrence ID.
    Moved { object: ObjectId, dies: bool },
}

/// Semantic per-turn player ledger, independent of observers and tracing:
/// successful casts, draws, life gains, attacks and departures this turn, whether
/// or not any observer was on the battlefield (CR 603.2). Original physical
/// seats never compact on departure (CR 601.2i/800.4).
/// CR 400.7: "This ability triggers only once each turn" was used this turn
/// by this incarnation's ability: a printed one on this face, or a granted
/// one, which its grant names whatever face its holder shows (CR 113.10a).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TriggerUse {
    pub source: ObjectId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<copiable_identity::ValuesKey>,
    pub ability: EffectiveTriggerAbility,
}
impl TriggerUse {
    /// The use of `ability` by `source`, or `None` for an ability that
    /// cannot carry a limit.
    pub(in crate::engine) fn of(
        source: Option<ObjectId>,
        key: Option<copiable_identity::ValuesKey>,
        ability: EffectiveTriggerAbility,
    ) -> Option<Self> {
        let key = match ability {
            EffectiveTriggerAbility::Intrinsic { .. } => Some(key?),
            EffectiveTriggerAbility::Granted { .. } => None,
            _ => return None,
        };
        let source = source?;
        Some(Self {
            source,
            key,
            ability,
        })
    }
}
/// CR 603.2h: `player` took the action "Do this only once each turn"
/// indicates this turn, through this incarnation's intrinsic ability on this
/// face (CR 400.7). The source's controller is part of it, so a new
/// controller has a fresh allowance.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ActionUse {
    pub source: ObjectId,
    pub key: copiable_identity::ValuesKey,
    pub ability: u32,
    pub player: PlayerId,
}
testkit_fields! {
    /// Frozen CR 601.2i event facts. The caster is not the active player.
    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    #[serde(deny_unknown_fields)]
    pub struct CastOccurrence {
        pub stack_id: StackId,
        pub cast_from: Zone,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        pub(crate) priority_paid_exile: bool,
        /// CR 707.10c: the exact target and its handles survive removal
        /// of the original spell, and even removal of the target.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub(super) announcement: Option<spell_copy::SpellAnnouncement>,
        /// CR 115.9c, 601.2c: the different things chosen as its targets.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        pub targets: Vec<Candidate<Rules>>,
        /// The facts of the permanents among them as the spell became cast,
        /// recorded only for an observer whose pattern reads them.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        pub(crate) target_facts: Vec<ObjectBefore>,
        /// CR 903.3: the caster's commanders' creature types as the spell
        /// became cast, recorded only for an observer whose pattern compares
        /// the spell with them.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        pub(crate) comparison_types: Vec<CreatureTypeSet>,
    }
}

/// CR 602.2: a completed activation. A mana ability never was on the stack
/// (CR 605.3b); its id only tells it apart.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ActivationOccurrence {
    pub stack_id: StackId,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub mana: bool,
    /// CR 606.1, 702: what it is told by, as it was activated.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub loyalty: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keyword: Option<mtg_contracts::KeywordAbility>,
}

impl RulesTxn {
    /// CR 603.7e, 608.2h: a mana producer as it is, or as it last existed
    /// while its trigger mana is still in a pool.
    #[inline]
    pub(crate) fn mana_producer_facts(&self, source: ObjectId) -> Result<ObjectBefore, String> {
        mana_producer_facts(self, source)
    }
}

fn mana_producer_facts(txn: &RulesTxn, source: ObjectId) -> Result<ObjectBefore, String> {
    last_known::departed(txn, source)
        .cloned()
        .map_or_else(|| txn.object_before(source), Ok)
}

/// Whether some pool holds a unit whose delayed trigger names `object`.
pub(crate) fn pools_mana_from(rules: &state::RulesTables, object: ObjectId) -> bool {
    rules.players.iter().any(|p| {
        (p.mana.iter())
            .filter_map(|unit| unit.kind.rule.as_ref()?.spend_trigger())
            .any(|(_, o)| {
                (o.card, o.incarnation, o.face) == (object.card.0, object.incarnation, object.face)
            })
    })
}

/// A resolving modifier can name a public object from the event (CR 603.10).
fn event_object_handle_roles(ability: &TriggeredAbility) -> BTreeSet<EventObjectRole> {
    ability
        .programs()
        .flat_map(|program| {
            program
                .instructions
                .iter()
                .filter_map(|instruction| match instruction.verb() {
                    Some(kir::Verb::Continuous(kir::Lasting {
                        hold:
                            kir::Fixed {
                                what:
                                    kir::SetExpr::One {
                                        object: Ref::EventObject { role },
                                    },
                                ..
                            },
                        ..
                    })) => Some(*role),
                    _ => None,
                })
        })
        .collect()
}

impl StackKind {
    /// CR 202.3e: the triggering spell's mana value on the stack, its
    /// announced X included, as recorded when it became cast or, for a
    /// copy, its copied X (CR 707.10). That record is also its last known
    /// value once the spell has left the stack.
    pub(super) fn cast_mana_value(&self) -> Result<Quantity, String> {
        let Self::Triggered { deed, .. } = self else {
            return Err("cast mana value outside a trigger".into());
        };
        let spell = deed
            .spell()
            .ok_or("cast mana value outside a spell-cast trigger")?;
        Ok(spell.characteristics.stack_mana_value(deed.x.as_ref()))
    }

    pub(super) fn event_binding(&self) -> Result<&EventBinding, String> {
        match self {
            Self::Triggered { binding, .. } | Self::Body { binding, .. } => Ok(binding),
            _ => Err("event binding outside an event's invocation".into()),
        }
    }
}

#[mtg_de::via_value]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(tag = "origin", rename_all = "snake_case", deny_unknown_fields)]
pub enum EffectiveTriggerAbility {
    /// CR 708.2, 113.7a: copiable values independent of a printed face.
    FaceDown {
        #[serde(rename = "values")]
        origin: FaceDown,
        index: u32,
    },
    /// CR 707.9a: a quoted trigger belongs to the copy.
    Gained {
        gained: AbilityKey,
    },
    Intrinsic {
        index: u32,
    },
    /// CR 603.7a: the trigger the creator's instruction at `cursor` made.
    Followup {
        creator: StackId,
        cursor: u32,
    },
    Rule {
        ability: RuleTriggeredAbility,
    },
    /// CR 113.10a, 613.1f, 611.2a: a triggered ability a static or a
    /// resolved effect grants to the source (a spell rule's cast trigger
    /// among them), read from the granting face as it was when the ability
    /// triggered (CR 113.7a, 712.15).
    Granted {
        grant: ability_layers::GrantKey,
        key: copiable_identity::ValuesKey,
    },
    /// CR 114.4, 113.8: the `index`th triggered ability of the emblem its
    /// timestamp names, controlled by the emblem's owner (CR 109.4c).
    Emblem {
        emblem: emblems::Emblem,
        index: u32,
    },
}
impl EffectiveTriggerAbility {
    /// The grant a granted trigger names (CR 113.10a).
    pub(in crate::engine) fn granted(self) -> Option<ability_layers::GrantKey> {
        match self {
            Self::Granted { grant, .. } => Some(grant),
            Self::Gained { .. }
            | Self::FaceDown { .. }
            | Self::Intrinsic { .. }
            | Self::Followup { .. }
            | Self::Rule { .. }
            | Self::Emblem { .. } => None,
        }
    }

    /// CR 113.7a: a granted trigger's kept grantor values key.
    pub(in crate::engine) fn grantor_key(self) -> Option<copiable_identity::ValuesKey> {
        match self {
            Self::Granted { key, .. } => Some(key),
            _ => None,
        }
    }
}

pub fn entry_history_charge(entry: &StackInstance) -> usize {
    let charge = entry
        .declaration
        .bound
        .as_ref()
        .map_or(0, stored_history::payload_charge);
    match &entry.kind {
        StackKind::Triggered { binding, deed, .. } => charge
            .saturating_add(stored_history::payload_charge(binding))
            .saturating_add(deed.frozen_charge()),
        _ => charge,
    }
}
