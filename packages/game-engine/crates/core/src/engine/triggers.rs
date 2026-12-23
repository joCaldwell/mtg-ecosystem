//! Event witnesses identify what happened. The trigger invocation's event
//! binding owns the captured objects, their frozen facts and their seat handles.
use super::*;
pub mod collect;
mod invariants;
mod order_reads;
pub(in crate::engine) use order_reads::TriggerReads;
mod placement;
mod state_triggers;
pub(super) mod witness;
use crate::query::{self, Attacked, ObjectFacts, PlayerView, Tri, player_in};
use history_query::{HistoryFact, HistoryId};
use mtg_contracts::kir::{self, Atom, EventAmountRole, EventObjectRole, EventPattern, Pred, Ref};
use std::borrow::Cow;

mod grouping;
pub(super) mod targeting;
pub(super) use targeting::TargetTriggerDraft;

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
    /// CR 113.7a, 712.15: the values whose ability triggered; `None` for a
    /// sourceless trigger.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_key: Option<copiable_identity::ValuesKey>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    death_controller: Option<PlayerId>,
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
    pub witness: TriggerEventWitness,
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
    fn instance(&self) -> TriggerInstance<'_> {
        TriggerInstance {
            ability: self.ability,
            source: self.source,
            key: self.source_key,
            controller: self.controller,
            source_facts: self.source_facts.as_ref(),
            witness: &self.witness,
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
            !txn.state.rules.original_seating.contains(&p)
                || !matches!(self.ability, EffectiveTriggerAbility::Intrinsic { .. })
        }) {
            return Err("invalid enchanted player evidence".into());
        }
        let definition = if matches!(
            self.witness,
            TriggerEventWitness::Grouped { .. } | TriggerEventWitness::AttackDeclared { .. }
        ) || self.witness.shared_counter_change().is_some()
        {
            Some(txn.effective_trigger(self.key, self.ability)?)
        } else {
            None
        };
        self.binding.validate(
            txn,
            self.witness,
            definition.as_ref().and_then(|row| row.condition.event()),
            PlayerView {
                you: self.controller,
                enchanted_player,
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

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum TriggerMovement {
    Entry,
    Death,
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum TriggerSubject {
    Object(ObjectId),
    Counter(ObjectId, kir::CounterKind, Option<u32>),
    BlockPair(BlockPair),
    Prevention(u32),
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct TriggerMember<'a> {
    source: Option<ObjectId>,
    key: Option<copiable_identity::ValuesKey>,
    ability: EffectiveTriggerAbility,
    event: &'a TriggerOccurrenceId,
    history_member: Option<u32>,
    subject: Option<TriggerSubject>,
    damage: Option<DamageId>,
    group_player: Option<PlayerId>,
    group_source: Option<ObjectId>,
    attack_defender: Option<AttackDefenderKey>,
    repeat: u32,
}

/// A committed trigger instance: occurrence, source, ability, member and
/// its additional-trigger repeat (CR 603.2d).
type CommittedTrigger<'a> = (
    Option<&'a TriggerOccurrenceId>,
    Option<ObjectId>,
    Option<copiable_identity::ValuesKey>,
    EffectiveTriggerAbility,
    WitnessMember,
    u32,
);

#[derive(Default)]
struct TriggerOccurrences<'a> {
    members: BTreeSet<TriggerMember<'a>>,
    committed: BTreeSet<CommittedTrigger<'a>>,
    movements: BTreeSet<(
        ObjectId,
        Option<copiable_identity::ValuesKey>,
        EffectiveTriggerAbility,
        ObjectId,
        TriggerMovement,
        u32,
    )>,
}

impl<'a> TriggerOccurrences<'a> {
    fn insert_committed(
        &mut self,
        event: &'a TriggerOccurrenceId,
        (source, key): (Option<ObjectId>, Option<copiable_identity::ValuesKey>),
        ability: EffectiveTriggerAbility,
        member: WitnessMember,
        repeat: u32,
    ) -> bool {
        // Actual members already name their exact occurrence, even when
        // their group starts at a different member of the same publication.
        let occurrence = matches!(member, WitnessMember::BlockPair(_)).then_some(event);
        self.committed
            .insert((occurrence, source, key, ability, member, repeat))
    }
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
        pub x: Option<Quantity>,
        pub stack_id: StackId,
        pub caster: PlayerId,
        pub cast_from: Zone,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        pub(crate) priority_paid_exile: bool,
        pub spell: ObjectBefore,
        /// CR 707.10c: the exact target and its handles survive removal
        /// of the original spell, and even removal of the target.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub(super) announcement: Option<spell_copy::SpellAnnouncement>,
        /// CR 601.2c: the permanents the spell targets as it becomes cast.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        pub targets: Vec<ObjectId>,
        /// Those permanents' facts as the spell became cast, recorded only
        /// for an observer whose pattern reads them.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        pub(crate) target_facts: Vec<ObjectBefore>,
        /// CR 903.3: the caster's commanders' creature types as the spell
        /// became cast, recorded only for an observer whose pattern compares
        /// the spell with them.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        pub(crate) comparison_types: Vec<CreatureTypeSet>,
    }
}

testkit_fields! {
    /// CR 602.2, 605.1a: a completed activation of a non-mana ability. The
    /// source is as announced, or last known once a cost moved it
    /// (CR 602.2b, 608.2h); `from` is the zone it was activated from.
    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    #[serde(deny_unknown_fields)]
    pub struct ActivationOccurrence {
        pub stack_id: StackId,
        pub player: PlayerId,
        pub source: ObjectBefore,
        pub from: Zone,
    }
}

testkit_fields! {
    /// CR 707.10: a spell copy as it was put onto the stack. A copy isn't
    /// cast; it copies the original's choices, including the value of X.
    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    #[serde(deny_unknown_fields)]
    pub struct CopyOccurrence {
        pub x: Option<Quantity>,
        pub stack_id: StackId,
        pub copier: PlayerId,
        pub spell: ObjectBefore,
    }
}

/// CR 205.3m, 308.2, 903.3: creature types shared with commanders.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CreatureTypeSet {
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub every: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub types: Vec<String>,
}

impl CreatureTypeSet {
    pub(crate) fn add(&mut self, c: &Characteristics) {
        if !c.can_have_creature_types() {
            return;
        }
        self.every |= c.all_creature_types;
        for subtype in c.subtypes.iter().filter(|s| kir::is_creature_subtype(s)) {
            if let Err(at) = self.types.binary_search(subtype) {
                self.types.insert(at, subtype.clone());
            }
        }
    }
    /// Whether the object shares at least one creature type with the set.
    pub(crate) fn shared_by(&self, c: &Characteristics) -> bool {
        let mut own = CreatureTypeSet::default();
        own.add(c);
        (own.every && (self.every || !self.types.is_empty()))
            || (self.every && !own.types.is_empty())
            || own
                .types
                .iter()
                .any(|t| self.types.binary_search(t).is_ok())
    }
    fn valid(&self) -> bool {
        self.types.windows(2).all(|pair| pair[0] < pair[1])
            && self.types.iter().all(|t| kir::is_creature_subtype(t))
    }
}

/// CR 201.2a, 205.3m, 105.2c: bind the comparison once, testing each
/// candidate once even when several values overlap.
pub(super) enum SharedValues<'a> {
    Names(Vec<&'a str>),
    CreatureTypes(CreatureTypeSet),
    Colors(Vec<Color>),
}

impl<'a> SharedValues<'a> {
    pub(super) fn measured(
        txn: &'a RulesTxn,
        facts: &ObjectBefore,
        characteristic: kir::SharedCharacteristic,
    ) -> Result<Self, String> {
        Ok(match characteristic {
            kir::SharedCharacteristic::Name => Self::Names(txn.fact_names(facts)?),
            kir::SharedCharacteristic::CreatureType => {
                let mut types = CreatureTypeSet::default();
                types.add(&facts.characteristics);
                Self::CreatureTypes(types)
            }
            kir::SharedCharacteristic::Color => Self::Colors(facts.characteristics.colors.clone()),
        })
    }

    pub(super) fn shared_by(&self, candidate: &impl ObjectFacts) -> bool {
        match self {
            Self::Names(names) => candidate
                .names()
                .is_some_and(|other| other.iter().any(|name| names.contains(name))),
            Self::CreatureTypes(types) => {
                candidate.structural().is_some_and(|c| types.shared_by(&c))
            }
            Self::Colors(colors) => candidate
                .current()
                .is_some_and(|c| c.colors.iter().any(|color| colors.contains(color))),
        }
    }
}

/// CR 106.6, 903.3: whether a mana-spent trigger's spell predicate holds of
/// the cast spell. Set comparisons read the witness; every other
/// atom reads the spell's frozen facts on the stack (CR 601.2i), its mana
/// value counting each X (CR 202.3e).
fn spent_on(txn: &RulesTxn, spell: &Pred, cast: &CastOccurrence, you: PlayerId) -> bool {
    // CR 707.12: a cast copy of a card is no card (`token`).
    let spent = || Frozen {
        live: true,
        ..txn.frozen_event_fact(&cast.spell)
    };
    let mana_value = cast.spell.characteristics.stack_mana_value(cast.x.as_ref());
    let identity = |_: &Ref| None;
    let mut comparisons = cast.comparison_types.iter();
    spell.0.iter().all(|atom| match atom {
        Atom::SharesValue {
            characteristic: kir::SharedCharacteristic::CreatureType,
            ..
        } => comparisons
            .next()
            .is_some_and(|types| types.shared_by(&cast.spell.characteristics)),
        atom => spell_facts_hold(
            &Pred(vec![atom.clone()]),
            spent(),
            Some(&mana_value),
            you.into(),
            &identity,
        ),
    })
}

/// CR 102.1, 102.3, 500.1: an event occurring now is in an event trigger's
/// turn window for `controller`, by the active player. With no active player
/// (CR 800.4j) no window holds: a player who has left is no one's opponent.
fn in_turn_window(
    txn: &RulesTxn,
    window: Option<mtg_contracts::TurnWindow>,
    controller: PlayerId,
) -> bool {
    let active = txn.state.rules.active;
    match window {
        None => true,
        Some(mtg_contracts::TurnWindow::Controller) => active == Some(controller),
        Some(mtg_contracts::TurnWindow::Opponent) => {
            active.is_some_and(|p| p != controller && txn.is_live(p))
        }
    }
}

/// CR 603.7e: the producer a unit's delayed trigger names.
pub(crate) fn mana_origin(object: ObjectId) -> mtg_contracts::ManaOrigin {
    mtg_contracts::ManaOrigin {
        card: object.card.0,
        incarnation: object.incarnation,
        face: object.face,
    }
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
    let origin = mana_origin(object);
    rules.players.iter().any(|p| {
        p.restricted_mana.iter().any(|unit| {
            unit.restriction
                .spend_trigger()
                .is_some_and(|(_, o)| o == origin)
        })
    })
}

fn type_comparison_sets(spell: &Pred) -> impl Iterator<Item = &kir::SetExpr> {
    spell.0.iter().filter_map(|atom| match atom {
        Atom::SharesValue {
            characteristic: kir::SharedCharacteristic::CreatureType,
            set,
        } => Some(set),
        _ => None,
    })
}
/// The occurrence's roles as the ability triggered.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EventBinding {
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    players: BTreeMap<kir::EventPlayerRole, PlayerId>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    objects: BTreeMap<EventObjectRole, EventObjectBinding>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    amounts: BTreeMap<EventAmountRole, Quantity>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct EventObjectBinding {
    facts: Box<ObjectBefore>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    last_known: Option<Box<ObjectBefore>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    handles: Vec<publish::StoredObjectHandle>,
    /// CR 731.3c: the other new objects, in the same zone, that a merged
    /// permanent became.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    others: Vec<ObjectId>,
}

struct EventObjectEvidence<'a> {
    id: ObjectId,
    zone: Zone,
    facts: Option<&'a ObjectBefore>,
}

impl<'a> From<&'a ObjectBefore> for EventObjectEvidence<'a> {
    fn from(facts: &'a ObjectBefore) -> Self {
        Self {
            id: facts.object,
            zone: facts.zone,
            facts: Some(facts),
        }
    }
}

impl EventObjectBinding {
    fn objects(&self) -> impl Iterator<Item = ObjectId> + '_ {
        [self.facts.object]
            .into_iter()
            .chain(self.others.iter().copied())
    }

    /// CR 731.3c: what acts on one card must act on each, so a reader of one
    /// refuses instead of taking the first.
    fn single(&self) -> Result<(), String> {
        if self.others.is_empty() {
            Ok(())
        } else {
            Err("one card read from a merged permanent's several".into())
        }
    }

    fn of(facts: ObjectBefore, others: Vec<ObjectId>) -> Self {
        Self {
            facts: Box::new(facts),
            last_known: None,
            handles: vec![],
            others,
        }
    }

    /// CR 608.2h: a battlefield or stack appearance (the cast spell) keeps
    /// its last-known facts once it leaves that zone.
    fn departs(&self, facts: &ObjectBefore) -> bool {
        self.facts.object == facts.object
            && matches!(self.facts.zone, Zone::Battlefield | Zone::Stack)
            && facts.zone == self.facts.zone
    }
}

impl EventBinding {
    /// The event a replacement or prevention effect changed (CR 614.6), as
    /// its body reads it.
    pub(super) fn replaced(
        player: Option<(kir::EventPlayerRole, PlayerId)>,
        objects: impl IntoIterator<Item = (EventObjectRole, ObjectBefore)>,
        amount: Option<Quantity>,
    ) -> Self {
        Self {
            players: player.into_iter().collect(),
            objects: (objects.into_iter())
                .map(|(role, facts)| (role, EventObjectBinding::of(facts, vec![])))
                .collect(),
            amounts: amount
                .into_iter()
                .map(|amount| (EventAmountRole::Occurrence, amount))
                .collect(),
        }
    }

    /// The object a replaced move made of the permanent that left.
    pub(super) fn bind_successor(&mut self, facts: ObjectBefore, others: Vec<ObjectId>) {
        if (self.objects).contains_key(&EventObjectRole::LeftBattlefield) {
            let row = EventObjectBinding::of(facts, others);
            self.objects
                .insert(EventObjectRole::ZoneChangeSuccessor, row);
        }
    }

    pub(super) fn reads_replaced(&self, facts: &ObjectBefore) -> bool {
        self.objects.values().any(|row| row.departs(facts))
    }

    pub(super) fn refresh_replaced(&mut self, facts: &ObjectBefore) {
        for row in self.objects.values_mut().filter(|row| row.departs(facts)) {
            row.last_known = Some(Box::new(facts.clone()));
        }
    }

    pub(super) fn all_facts(&self) -> impl Iterator<Item = &ObjectBefore> {
        (self.objects.values())
            .flat_map(|row| [Some(&row.facts), row.last_known.as_ref()])
            .flatten()
            .map(|facts| &**facts)
    }

    pub(super) fn from_witness(
        witness: &TriggerEventWitness,
        pattern: Option<&EventPattern>,
        observers: &RulesTxn,
        after: &RulesTxn,
        departed: &[ObjectBefore],
    ) -> Result<Self, String> {
        let mut binding = Self::default();
        let group_source = witness.grouped_damage_source(pattern)?;
        for role in EventObjectRole::ALL {
            let Some(evidence) = witness.binding_evidence(role, group_source) else {
                continue;
            };
            let facts = match evidence.facts {
                Some(facts) => facts.clone(),
                // CR 603.6a: an object's new appearance exists only after
                // the event, even in a pass that looks back for the card.
                None if matches!(
                    role,
                    EventObjectRole::ZoneChangeSuccessor | EventObjectRole::Entered
                ) =>
                {
                    after.object_before(evidence.id)?
                }
                // CR 608.2h: an object the event already moved (a paid
                // sacrifice) is read as it last existed.
                None => match departed.iter().find(|fact| fact.object == evidence.id) {
                    Some(facts) => facts.clone(),
                    None => observers.object_before(evidence.id)?,
                },
            };
            // CR 406.3a: a face-down exiled card is a hidden object, never a successor.
            if role == EventObjectRole::ZoneChangeSuccessor && facts.exiled_face_down.is_some() {
                continue;
            }
            binding.objects.insert(
                role,
                EventObjectBinding::of(facts, witness.other_successors(role)),
            );
        }
        binding.players = witness.player_bindings(binding.frozen_controller(witness));
        binding.amounts = witness.amount_bindings();
        Ok(binding)
    }

    /// CR 603.2: a relation printed in the trigger freezes its player.
    fn frozen_controller(&self, witness: &TriggerEventWitness) -> Option<PlayerId> {
        self.controller_object(witness)
            .map(|facts| facts.controller)
    }

    fn controller_object<'a>(
        &'a self,
        witness: &'a TriggerEventWitness,
    ) -> Option<&'a ObjectBefore> {
        use EventObjectRole as Role;
        let role = match witness {
            TriggerEventWitness::ZoneChange { .. } if witness.dies() => Role::Died,
            TriggerEventWitness::ZoneChange { .. } if witness.leaves() => Role::LeftBattlefield,
            TriggerEventWitness::ZoneChange { .. } | TriggerEventWitness::TokenEntered { .. } => {
                Role::Entered
            }
            TriggerEventWitness::PermanentLeftGame { .. } => Role::LeftBattlefield,
            TriggerEventWitness::ManaProduced { .. } => Role::ManaProducer,
            _ => return witness.bound_facts(),
        };
        self.objects.get(&role).map(|row| row.facts.as_ref())
    }

    pub(super) fn role_player(&self, role: kir::EventPlayerRole) -> Option<PlayerId> {
        self.players.get(&role).copied()
    }

    pub(super) fn role_amount(&self, role: EventAmountRole) -> Option<&Quantity> {
        self.amounts.get(&role)
    }

    fn valid_amounts(
        &self,
        witness: &TriggerEventWitness,
        pattern: Option<&EventPattern>,
        controller: PlayerView,
    ) -> bool {
        // CR 603.2c: the attackers that matched are some of those declared.
        // Accepted-input replay re-derives which.
        if let (TriggerEventWitness::AttackDeclared { attackers, .. }, Some(pattern)) =
            (witness, pattern)
        {
            return match self.role_amount(EventAmountRole::Occurrence) {
                Some(count) => {
                    (count.to_usize()).is_some_and(|count| (1..=attackers.len()).contains(&count))
                }
                None => !pattern.supplies_amount(EventAmountRole::Occurrence),
            };
        }
        let (Some(change), Some(pattern)) = (witness.shared_counter_change(), pattern) else {
            return self.amounts == witness.amount_bindings();
        };
        let Some(actual) = self.role_amount(EventAmountRole::Occurrence) else {
            return false;
        };
        let total = change.delta();
        // The history identifies the positive placers and the whole delta.
        // Each represented placer contributed at least one counter. Exact
        // shares are re-derived from the applications in accepted-input replay.
        pattern.alternatives().any(|event| match event {
            EventPattern::CountersPlaced {
                counter, placer, ..
            } if counter.as_ref().is_none_or(|kind| *kind == change.counter) => {
                let matched = change
                    .placed_by
                    .iter()
                    .copied()
                    .filter(|&player| {
                        placer
                            .as_ref()
                            .is_none_or(|who| player_in(who, Some(player), controller))
                    })
                    .count();
                let unmatched = change.placed_by.len() - matched;
                if unmatched == 0 {
                    return *actual == total;
                }
                let mut maximum = total.clone();
                maximum.subtract(&Quantity::from(unmatched as i64));
                matched > 0 && *actual >= Quantity::from(matched as i64) && *actual <= maximum
            }
            EventPattern::CounterThreshold { counter, .. } if *counter == change.counter => {
                *actual == total
            }
            _ => false,
        })
    }

    /// CR 608.2h: `object` as this role last knew it.
    pub(super) fn last_facts(
        &self,
        role: EventObjectRole,
        object: ObjectId,
    ) -> Option<&ObjectBefore> {
        let row = (self.objects.get(&role)).filter(|row| row.facts.object == object)?;
        Some(row.last_known.as_ref().unwrap_or(&row.facts))
    }

    pub(super) fn binds(&self, role: EventObjectRole) -> bool {
        self.objects.contains_key(&role)
    }

    /// CR 603.10a: the pre-event observer's battlefield appearance, kept
    /// by the pending or stacked trigger even after the successor moves.
    /// CR 701.54a: likewise the permanent an action chose, as chosen.
    pub(super) fn departure_facts(&self, role: EventObjectRole) -> Option<&ObjectBefore> {
        let facts = self.objects.get(&role)?.facts.as_ref();
        (frozen_role(role) && facts.zone == Zone::Battlefield && facts.phased_out.is_none())
            .then_some(facts)
    }

    /// CR 608.2h: information refers to the object in its expected zone,
    /// then to its last-known facts when that incarnation has left.
    pub(super) fn measured_object(
        &self,
        txn: &RulesTxn,
        role: EventObjectRole,
    ) -> Result<Option<ObjectBefore>, String> {
        if let Some(row) = self.objects.get(&role) {
            row.single()?;
        }
        Ok(self.measured_objects(txn, role).next())
    }

    /// CR 731.3c: every such object, a merged permanent's cards included. Of
    /// those only the first keeps facts once it has left.
    pub(super) fn measured_objects<'a>(
        &'a self,
        txn: &'a RulesTxn,
        role: EventObjectRole,
    ) -> impl Iterator<Item = ObjectBefore> + 'a {
        let row = self.objects.get(&role);
        row.into_iter().flat_map(move |row| {
            row.objects().filter_map(move |object| {
                txn.current_source_facts(object)
                    .ok()
                    .filter(|facts| facts.zone == row.facts.zone)
                    .or_else(|| self.last_facts(role, object).cloned())
            })
        })
    }

    /// CR 108.3, 731.3c: the owner of an event object, one for all of a
    /// merged permanent's cards.
    pub(super) fn owner(&self, role: EventObjectRole) -> Option<PlayerId> {
        self.objects.get(&role).map(|row| row.facts.owner)
    }

    /// CR 603.7c: a delayed permanent action keeps the occurrence's
    /// incarnation even when it has already left the battlefield. A
    /// death's successor card is captured only in the graveyard the
    /// trigger saw it go to (CR 400.7e).
    pub(super) fn captured_object_at_match(
        &self,
        role: EventObjectRole,
    ) -> Result<Option<ObjectId>, String> {
        if let Some(row) = self.objects.get(&role) {
            row.single()?;
        }
        Ok(self.captured_objects_at_match(role).first().copied())
    }

    /// CR 603.2: the one object the event named in `role`.
    pub(super) fn named_object(&self, role: EventObjectRole) -> Option<ObjectId> {
        Some(self.objects.get(&role)?.facts.object)
    }

    /// CR 731.3c: every such object, a merged permanent's cards included.
    pub(super) fn captured_objects_at_match(&self, role: EventObjectRole) -> Vec<ObjectId> {
        let Some(row) = self.objects.get(&role) else {
            return vec![];
        };
        let facts = &row.facts;
        if facts.zone == Zone::Battlefield
            || role == EventObjectRole::ZoneChangeSuccessor
                && matches!(facts.zone, Zone::Graveyard { .. })
        {
            row.objects().collect()
        } else {
            vec![]
        }
    }

    /// Who controlled the event's object then.
    pub(super) fn controller_at_match(&self, role: EventObjectRole) -> Option<PlayerId> {
        self.objects.get(&role).map(|row| row.facts.controller)
    }

    /// CR 400.7: acting on an event object requires the same incarnation
    /// in its expected zone, even when the card has since returned.
    pub(super) fn live_object(
        &self,
        txn: &RulesTxn,
        role: EventObjectRole,
    ) -> Result<Option<ObjectId>, String> {
        let live = self.live_objects(txn, role);
        if !live.is_empty() {
            self.objects[&role].single()?;
        }
        Ok(live.first().copied())
    }

    /// CR 731.3c: every such object, a merged permanent's cards included.
    pub(super) fn live_objects(&self, txn: &RulesTxn, role: EventObjectRole) -> Vec<ObjectId> {
        let row = self.objects.get(&role);
        row.into_iter()
            .flat_map(|row| row.objects().map(|object| (object, row.facts.zone)))
            .filter_map(|(object, zone)| {
                let current = txn.current(object).ok()?;
                (current.zone == zone && current.phased_out.is_none()).then_some(current.id)
            })
            .collect()
    }

    pub(super) fn handles(&self, object: ObjectId) -> Option<&[publish::StoredObjectHandle]> {
        self.objects
            .values()
            .find(|row| row.facts.object == object && !row.handles.is_empty())
            .map(|row| row.handles.as_slice())
    }

    /// CR 603.10: every seat's handle for each public object the trigger's
    /// modifiers name ([`event_object_handle_roles`]).
    fn capture_handles(
        &mut self,
        txn: &mut RulesTxn,
        roles: BTreeSet<EventObjectRole>,
    ) -> Result<(), String> {
        for role in roles {
            let row = (self.objects.get_mut(&role))
                .filter(|row| row.facts.zone == Zone::Battlefield)
                .ok_or("missing public event object binding")?;
            row.handles = txn.capture_trigger_source_handles(row.facts.object)?;
        }
        Ok(())
    }

    fn handle_roles(&self) -> BTreeSet<EventObjectRole> {
        self.objects
            .iter()
            .filter_map(|(role, row)| (!row.handles.is_empty()).then_some(*role))
            .collect()
    }

    pub(super) fn reads_departure(
        &self,
        witness: &TriggerEventWitness,
        facts: &ObjectBefore,
    ) -> bool {
        self.objects
            .iter()
            .any(|(role, row)| Self::tracks_departure(witness, *role, row, facts))
    }

    fn tracks_departure(
        witness: &TriggerEventWitness,
        role: EventObjectRole,
        row: &EventObjectBinding,
        facts: &ObjectBefore,
    ) -> bool {
        row.departs(facts)
            && (!witness.looks_back() || role == EventObjectRole::ZoneChangeSuccessor)
    }

    pub(super) fn refresh(&mut self, witness: &TriggerEventWitness, facts: &ObjectBefore) {
        for (role, row) in &mut self.objects {
            if Self::tracks_departure(witness, *role, row, facts) {
                row.last_known = Some(Box::new(facts.clone()));
            }
        }
    }

    fn validate(
        &self,
        game: &RulesTxn,
        witness: &TriggerEventWitness,
        pattern: Option<&EventPattern>,
        controller: PlayerView,
    ) -> Result<(), String> {
        if self.players != witness.player_bindings(self.frozen_controller(witness))
            || !self.valid_amounts(witness, pattern, controller)
            || self
                .players
                .values()
                .any(|player| !game.state.rules.original_seating.contains(player))
        {
            return Err("invalid triggered event binding".into());
        }
        let group_source = witness.grouped_damage_source(pattern)?;
        for role in EventObjectRole::ALL {
            let (row, evidence) = (
                self.objects.get(&role),
                witness.binding_evidence(role, group_source),
            );
            let (row, evidence) = match (row, evidence) {
                (None, None) => continue,
                (Some(row), Some(evidence)) => (row, evidence),
                _ => return Err("invalid triggered event object roles".into()),
            };
            let facts = &row.facts;
            game.validate_fact_identity(facts)?;
            if facts.object != evidence.id
                || facts.zone != evidence.zone
                || row.others != witness.other_successors(role)
                || evidence
                    .facts
                    .is_some_and(|expected| expected != facts.as_ref())
                || game
                    .state
                    .rules
                    .cards
                    .get(&facts.object.card)
                    .is_none_or(|card| card.owner != facts.owner)
                || !game
                    .state
                    .rules
                    .original_seating
                    .contains(&facts.controller)
                || !game
                    .state
                    .rules
                    .original_seating
                    .contains(&facts.default_controller)
            {
                return Err("invalid triggered event object facts".into());
            }
            if let Some(last) = &row.last_known {
                if !Self::tracks_departure(witness, role, row, last)
                    || last.owner != facts.owner
                    || last.default_controller != facts.default_controller
                {
                    return Err("invalid event object last-known facts".into());
                }
                game.validate_fact_identity(last)?;
            }
            if !row.handles.is_empty()
                && (row.handles.len() != 4
                    || facts.zone != Zone::Battlefield
                    || row
                        .handles
                        .iter()
                        .zip(&game.state.knowledge.visibility)
                        .any(|(handle, visibility)| {
                            visibility
                                .handles
                                .entries
                                .get(handle)
                                .is_some_and(|object| *object != facts.object)
                        }))
            {
                return Err("invalid event object handles".into());
            }
        }
        Ok(())
    }
}

/// The payment a resolving `IfPays` made, read from its committed occurrence
/// (CR 118.12): the mana paid, the life paid, or the object acted on.
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "paid", rename_all = "snake_case", deny_unknown_fields)]
pub enum PaidResolutionCost {
    Mana {
        cost: ManaCost,
    },
    Life {
        amount: Quantity,
    },
    Object {
        action: mtg_contracts::ChosenCostAction,
        object: ObjectId,
    },
}

impl PaidResolutionCost {
    /// The payment `payer` made by `occurrence`, if it is one.
    pub(in crate::engine) fn of(payer: PlayerId, occurrence: &OccurrenceResult) -> Option<Self> {
        use mtg_contracts::ChosenCostAction::{Discard, Sacrifice};
        Some(match (&occurrence.proposed, &occurrence.actual) {
            (
                ProposedEvent::PayManaSelected { player, .. },
                EventFacts {
                    player: Some(paid),
                    mana:
                        Some(ManaChange {
                            cost: Some(cost), ..
                        }),
                    ..
                },
            ) if *player == payer && *paid == payer => Self::Mana { cost: cost.clone() },
            (ProposedEvent::LoseLife { player, amount }, _) if *player == payer => Self::Life {
                amount: amount.clone(),
            },
            (ProposedEvent::Sacrifice { object, player }, _) if *player == payer => Self::Object {
                action: Sacrifice,
                object: *object,
            },
            (ProposedEvent::DiscardCard { object, player }, _) if *player == payer => {
                Self::Object {
                    action: Discard,
                    object: *object,
                }
            }
            _ => return None,
        })
    }

    /// Whether this pays `cost` in full (CR 118.3): the fixed mana or life
    /// a reflexive payment's checker admits, or an object by its action.
    /// An object's filter and controller are not re-read here: restore
    /// replays the accepted inputs, which refuses a witness naming any
    /// other object.
    pub(in crate::engine) fn pays(&self, cost: &kir::ResolutionCost) -> bool {
        use mtg_contracts::{CostTerm, ObjectCost};
        match (self, cost) {
            (Self::Mana { cost: paid }, CostTerm::Mana { cost }) => {
                cost.fixed_cost().as_ref() == Some(paid)
            }
            (Self::Life { amount: paid }, CostTerm::PayLife { amount }) => {
                amount.as_fixed() == Some(paid)
            }
            (
                Self::Object { action: paid, .. },
                CostTerm::Object {
                    cost: ObjectCost::Chosen(cost),
                },
            ) => *paid == cost.action,
            _ => false,
        }
    }
}

/// Actual trigger-event evidence, independent of whether the event has an object.
/// Source/controller facts are frozen separately at collection (CR 603.3a).
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case", deny_unknown_fields)]
pub enum TriggerEventWitness {
    /// CR 603.2c: the qualifying members of one committed group, in actual order.
    Grouped {
        player: Option<PlayerId>,
        members: Vec<GroupMember>,
    },
    /// CR 122.6–7: settled balances and the holder's appearance after the change.
    CounterChanged {
        member: EventId,
        change: Box<CounterChange>,
        holder: Box<ObjectBefore>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        ordinal: Option<u32>,
    },
    /// CR 603.6a, 603.10: an entry whose pattern read the entering
    /// permanent's characteristics, with the facts it was matched on.
    Entered {
        movement: Option<MoveOutcome>,
        entrant: Box<ObjectBefore>,
    },
    /// Immutable damage-time facts, independent of departure-refreshed source
    /// LKI. The transaction identifies the original frozen damage group.
    DamageDealt {
        kind: DamageKind,
        transaction: DamageTransactionId,
        damage: Box<ActualDamage>,
        /// CR 109.2/603.10: creature filters inspect the exact permanent at
        /// the damage event, separately from assigned damage-source LKI.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        match_source: Option<Box<ObjectBefore>>,
        /// CR 603.10: the damaged permanent before state-based actions.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        match_recipient: Option<Box<ObjectBefore>>,
    },
    /// CR 106.12a: one positive production from a permanent's own tap cost.
    ManaProduced {
        member: EventId,
        recipient: PlayerId,
        production: Box<ManaProductionFacts>,
    },
    CreatureAttacked {
        attacker: Box<ObjectBefore>,
        defender: AttackDestination,
        /// CR 506.5: the only creature declared as an attacker.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        alone: bool,
        /// CR 702.149a: another creature of greater power was declared too.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        outpowered: bool,
    },
    AttackDeclared {
        player: PlayerId,
        attackers: Vec<DeclaredAttacker>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        per_defender: bool,
    },
    AttackerUnblocked {
        attacker: Box<ObjectBefore>,
        defender: PlayerId,
        controller_at_match: PlayerId,
    },
    BecameTarget {
        target: Box<ObjectBefore>,
        target_controller_live: bool,
        actor: PlayerId,
        is_spell: bool,
        controller_at_match: PlayerId,
    },
    CardDrawn {
        player: PlayerId,
        controller_at_match: PlayerId,
        /// The draw's count this turn, recorded for a turn-ordinal observer.
        member: EventId,
    },
    /// CR 119.9: one source's positive life gain for one player.
    LifeGained {
        player: PlayerId,
        amount: Quantity,
        controller_at_match: PlayerId,
        member: EventId,
    },
    /// CR 701.9a: a completed discard from hand to graveyard.
    Discarded {
        player: PlayerId,
        movement: MoveOutcome,
        controller_at_match: PlayerId,
        /// CR 702.29a, 702.29f: discarded to pay its own cycling or
        /// typecycling cost.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        cycled: bool,
        /// CR 603.10: the discarded card where it was put, retained only
        /// when the pattern read its characteristics.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        card: Option<Box<ObjectBefore>>,
        /// The cycle's count this turn, recorded for a turn-ordinal observer.
        member: EventId,
    },
    /// CR 701.17a, 701.17c: one player's mill action and its moves. `card`
    /// is the first milled card the pattern matched where it was put,
    /// retained only when the pattern read its characteristics.
    Milled {
        player: PlayerId,
        movements: Vec<MoveOutcome>,
        controller_at_match: PlayerId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        card: Option<Box<ObjectBefore>>,
        member: EventId,
    },
    /// CR 603.11, 607.2a: `object`'s own static ability `ability` applied
    /// to it, matched only by that object's linked trigger.
    StaticApplied {
        object: ObjectId,
        ability: u32,
        controller_at_match: PlayerId,
        member: EventId,
    },
    /// CR 603.8: a state trigger has no event; its condition held for its
    /// source when the game checked.
    State,
    /// CR 705.2: only a called flip supplies this witness.
    CoinFlip {
        player: PlayerId,
        won: bool,
        controller_at_match: PlayerId,
    },
    /// CR 701.25c-d: one player's completed keyword action.
    KeywordAction {
        player: PlayerId,
        action: mtg_contracts::kir::KeywordAction,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        participant: Option<Box<ObjectBefore>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        chosen: Option<ObjectId>,
        controller_at_match: PlayerId,
        member: EventId,
    },
    /// CR 116.2a, 305.4: a land played to the battlefield; `movement` is
    /// its entry move in the same batch.
    LandPlayed {
        player: PlayerId,
        movement: MoveOutcome,
        controller_at_match: PlayerId,
        /// CR 603.6a: the permanent the land became, retained only when
        /// the pattern read its characteristics.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        land: Option<Box<ObjectBefore>>,
        member: EventId,
    },
    /// CR 509.3a: a declared blocker, as it was before the declaration.
    Blocked {
        blocker: Box<ObjectBefore>,
        controller_at_match: PlayerId,
    },
    /// CR 509.3c: an attacker that became blocked, as it was before.
    BecameBlocked {
        attacker: Box<ObjectBefore>,
        controller_at_match: PlayerId,
        /// CR 506.2, 702.130a: the player it was attacking.
        defender: PlayerId,
    },
    /// CR 509.3b, 509.3f: one declared blocking pair, both as they were
    /// before the declaration, observed from the blocker's side.
    BlockedCreature {
        blocker: Box<ObjectBefore>,
        attacker: Box<ObjectBefore>,
        controller_at_match: PlayerId,
    },
    /// CR 509.3d, 509.3f: the same pair observed from the attacker's side.
    BlockedByCreature {
        attacker: Box<ObjectBefore>,
        blocker: Box<ObjectBefore>,
        controller_at_match: PlayerId,
    },
    /// CR 120.3, 603.2c: a permanent dealt positive damage by one
    /// simultaneous damage event, as it was when the damage was dealt.
    PermanentDamaged {
        kind: DamageKind,
        recipient: Box<ObjectBefore>,
        controller_at_match: PlayerId,
        /// CR 120.3, 603.2c: the total damage this event dealt to it.
        amount: Quantity,
    },
    /// CR 615.13: what one prevention effect prevented of the damage one
    /// event would have dealt to `player`. `ordinal` tells apart several
    /// effects and players of one occurrence.
    DamagePrevented {
        player: PlayerId,
        amount: Quantity,
        ordinal: u32,
        controller_at_match: PlayerId,
    },
    /// CR 701.21a, 603.10a: a sacrificed permanent, with its battlefield
    /// facts immediately before the move.
    Sacrificed {
        player: PlayerId,
        object: Box<ObjectBefore>,
        controller_at_match: PlayerId,
    },
    SpellCast {
        cast: Box<CastOccurrence>,
    },
    /// CR 603.2c, 707.10: one spell copy put onto the stack by `copier`.
    SpellCopied {
        copy: Box<CopyOccurrence>,
    },
    /// CR 602.2, 603.2c: one activation of a non-mana ability by `player`.
    AbilityActivated {
        activation: Box<ActivationOccurrence>,
    },
    ZoneChange {
        member: EventId,
        change: MoveOutcome,
        /// CR 603.10a, 400.7e: the moved card as a [`kir::EventPattern::Moves`]
        /// read its characteristics, retained only when it did.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        card: Option<Box<ObjectBefore>>,
        /// CR 731.3: the one object of a merged permanent this names as it is
        /// put into its zone; none for the permanent, which left once.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        part: Option<ObjectId>,
    },
    TokenEntered {
        object: ObjectId,
    },
    /// CR 701.26a-b: a permanent's tap status changed in one direction; its
    /// facts are read as it is after the change.
    Tapped {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        payment: Option<Box<chosen_cost::contribution::TapWitness>>,
        object: Box<ObjectBefore>,
        untapped: bool,
    },
    /// CR 701.37, 702.37e, 708.8: a permanent changed status; its facts are
    /// read as it is after the change.
    BecameStatus {
        status: mtg_contracts::kir::ObjectStatus,
        object: Box<ObjectBefore>,
    },
    PermanentLeftGame {
        object: ObjectId,
        owner: PlayerId,
    },
    /// CR 118.12, 603.12: the resolution payment an `IfPays` decision made.
    ResolutionPaid {
        player: PlayerId,
        payment: PaidResolutionCost,
    },
    /// CR 603.12: the action a "When you do" reads was performed. A move
    /// (`Verb::Move`) carries its one movement; a keyword action is that
    /// action wherever a replacement sent it (CR 614.6), so it carries none.
    ResolutionPerformed {
        movement: Option<MoveOutcome>,
    },
    /// CR 732.1a: it became `to`, and was the other one before.
    DayNightChanged {
        to: kir::DayNight,
    },
    StepBegan {
        turn: TurnState,
        owner: PlayerId,
        active: Option<PlayerId>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GroupMember {
    pub id: EventId,
    pub witness: TriggerEventWitness,
}

/// The choice made at CR 508.1b for one committed attacker. CR 508.5
/// identifies the defending player even when the attack names a planeswalker.
#[mtg_de::via_value]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum AttackDestination {
    Player {
        player: PlayerId,
        /// CR 702.105a: a tie for most life qualifies.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        most_life: bool,
    },
    Planeswalker {
        object: ObjectId,
        controller: PlayerId,
    },
}

impl AttackDestination {
    /// CR 508.1b: whom a creature declared at this destination attacked.
    pub(super) fn attacked(self) -> query::Attacked {
        match self {
            Self::Player { player, .. } => query::Attacked::Player(player),
            Self::Planeswalker { controller, .. } => query::Attacked::Planeswalker(controller),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum AttackDefenderKey {
    Player(PlayerId),
    Planeswalker(ObjectId),
}

impl AttackDestination {
    fn key(self) -> AttackDefenderKey {
        match self {
            Self::Player { player, .. } => AttackDefenderKey::Player(player),
            Self::Planeswalker { object, .. } => AttackDefenderKey::Planeswalker(object),
        }
    }

    fn defending_player(self) -> PlayerId {
        match self {
            Self::Player { player, .. } => player,
            Self::Planeswalker { controller, .. } => controller,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeclaredAttacker {
    pub attacker: ObjectBefore,
    pub defender: AttackDestination,
}

/// Multiple witness views can describe one committed occurrence (CR 603.2c).
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
enum WitnessMember {
    Actual(EventId),
    CounterUnit { member: EventId, ordinal: u32 },
    Part { member: EventId, object: ObjectId },
    BlockPair(BlockPair),
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct BlockPair {
    blocker: ObjectId,
    attacker: ObjectId,
}

struct ActualTriggerContext<'a> {
    prior: &'a RulesTxn,
    occurrence: &'a OccurrenceResult,
    members: &'a [Actual],
    all: &'a [Vec<Actual>],
    public_order: &'a [ObjectId],
    member: Option<WitnessMember>,
    seen: &'a mut BTreeSet<(WitnessMember, Option<ObjectId>, EffectiveTriggerAbility)>,
}

impl TriggerEventWitness {
    fn shared_counter_change(&self) -> Option<&CounterChange> {
        match self {
            Self::CounterChanged {
                change,
                ordinal: None,
                ..
            } if change.placed_by.len() > 1 => Some(change),
            _ => None,
        }
    }

    fn attack_defender_key(&self) -> Option<AttackDefenderKey> {
        match self {
            Self::AttackDeclared {
                attackers,
                per_defender: true,
                ..
            } => attackers.first().map(|row| row.defender.key()),
            _ => None,
        }
    }

    pub(super) fn history_id(&self) -> Option<HistoryId> {
        match self {
            Self::SpellCast { cast } => Some(HistoryId::Cast(cast.stack_id)),
            Self::CardDrawn { member, .. }
            | Self::LifeGained { member, .. }
            | Self::Discarded { member, .. }
            | Self::KeywordAction { member, .. } => Some(HistoryId::Actual(member.clone())),
            _ => None,
        }
    }

    fn committed_member(
        &self,
        find_actual: impl FnOnce() -> Option<EventId>,
    ) -> Option<WitnessMember> {
        match self {
            Self::CounterChanged {
                member,
                ordinal: Some(ordinal),
                ..
            } => Some(WitnessMember::CounterUnit {
                member: member.clone(),
                ordinal: *ordinal,
            }),
            Self::CounterChanged { member, change, .. } => Some(WitnessMember::Actual(
                change.with_entry.as_ref().unwrap_or(member).clone(),
            )),
            Self::ZoneChange {
                member,
                part: Some(object),
                ..
            } => Some(WitnessMember::Part {
                member: member.clone(),
                object: *object,
            }),
            Self::ZoneChange { member, .. }
            | Self::ManaProduced { member, .. }
            | Self::Discarded { member, .. }
            | Self::Milled { member, .. }
            | Self::KeywordAction { member, .. }
            | Self::LandPlayed { member, .. } => Some(WitnessMember::Actual(member.clone())),
            Self::Entered { .. }
            | Self::TokenEntered { .. }
            | Self::Sacrificed { .. }
            | Self::DamageDealt { .. } => find_actual().map(WitnessMember::Actual),
            _ => self.block_pair().map(WitnessMember::BlockPair),
        }
    }

    fn actual_member(&self, members: &[Actual]) -> Option<EventId> {
        let member = match self {
            Self::Sacrificed { object, .. } => members.iter().find(|member| {
                matches!(
                    member.facet(FacetKind::ZoneAction),
                    Some(Facet::ZoneAction(ZoneAction::Sacrifice { .. }))
                ) && member
                    .departure()
                    .is_some_and(|(prior, _)| prior.object == object.object)
            }),
            Self::TokenEntered { object } => members
                .iter()
                .find(|member| member.entrant() == Some(*object)),
            Self::DamageDealt { damage, .. } => members
                .iter()
                .find(|member| matches!(member.facet(FacetKind::Damage), Some(Facet::Damage { hit, .. }) if hit.id == damage.id)),
            _ => None,
        }?;
        Some(member.id.clone())
    }

    /// CR 509.3b, 509.3d: both views of a declaration name the same pair.
    fn block_pair(&self) -> Option<BlockPair> {
        match self {
            Self::BlockedCreature {
                blocker, attacker, ..
            }
            | Self::BlockedByCreature {
                blocker, attacker, ..
            } => Some(BlockPair {
                blocker: blocker.object,
                attacker: attacker.object,
            }),
            _ => None,
        }
    }

    pub fn subject(&self) -> Option<ObjectId> {
        match self {
            Self::CounterChanged { holder, .. } => Some(holder.object),
            Self::ManaProduced { production, .. } => Some(production.source),
            Self::Entered { entrant, .. } => Some(entrant.object),
            Self::BecameTarget { target, .. } => Some(target.object),
            Self::ZoneChange {
                part: Some(object), ..
            } => Some(*object),
            Self::ZoneChange { change: m, .. } => Some(if m.destination == Zone::Battlefield {
                m.successor
            } else {
                m.previous
            }),
            Self::Tapped { object, .. } | Self::BecameStatus { object, .. } => Some(object.object),
            Self::TokenEntered { object }
            | Self::StaticApplied { object, .. }
            | Self::PermanentLeftGame { object, .. } => Some(*object),
            Self::CreatureAttacked { attacker, .. } | Self::AttackerUnblocked { attacker, .. } => {
                Some(attacker.object)
            }
            Self::DamageDealt { damage, .. } => Some(damage.source.object),
            Self::Sacrificed { object, .. } => Some(object.object),
            Self::Blocked { blocker: o, .. }
            | Self::BecameBlocked { attacker: o, .. }
            | Self::BlockedCreature { attacker: o, .. }
            | Self::BlockedByCreature { blocker: o, .. }
            | Self::PermanentDamaged { recipient: o, .. } => Some(o.object),
            Self::Discarded { movement, .. } => Some(movement.previous),
            Self::KeywordAction { participant, .. } => participant.as_ref().map(|p| p.object),
            Self::LandPlayed { movement, .. } => Some(movement.successor),
            Self::LifeGained { .. }
            | Self::DamagePrevented { .. }
            | Self::Milled { .. }
            | Self::CoinFlip { .. }
            | Self::Grouped { .. }
            | Self::AttackDeclared { .. }
            | Self::StepBegan { .. }
            | Self::DayNightChanged { .. }
            | Self::SpellCast { .. }
            | Self::SpellCopied { .. }
            | Self::AbilityActivated { .. }
            | Self::CardDrawn { .. }
            | Self::ResolutionPaid { .. }
            | Self::ResolutionPerformed { .. }
            | Self::State => None,
        }
    }
    fn binding_evidence<'a>(
        &'a self,
        role: EventObjectRole,
        group_source: Option<&'a ObjectBefore>,
    ) -> Option<EventObjectEvidence<'a>> {
        if role == EventObjectRole::DealtDamage
            && let Some(facts) = group_source
        {
            return Some(facts.into());
        }
        self.object_evidence(role)
    }

    /// CR 603.2c, 608.2h: the group's single dealer has one appearance.
    /// The same projection authenticates the binding when it is restored.
    fn grouped_damage_source(
        &self,
        pattern: Option<&EventPattern>,
    ) -> Result<Option<&ObjectBefore>, String> {
        let role = EventObjectRole::DealtDamage;
        let Self::Grouped { members, .. } = self else {
            return Ok(None);
        };
        if !pattern.is_some_and(|event| event.supplies_object(role)) {
            return Ok(None);
        }
        let mut sources = members
            .iter()
            .map(|member| member.witness.object_evidence(role).and_then(|e| e.facts));
        let source = sources
            .next()
            .flatten()
            .ok_or("missing grouped damage source")?;
        if !sources.all(|member| member == Some(source)) {
            return Err("inconsistent grouped damage source facts".into());
        }
        Ok(Some(source))
    }

    /// CR 731.3c: what else a merged permanent became in the zone that names
    /// its `ZoneChangeSuccessor`.
    fn other_successors(&self, role: EventObjectRole) -> Vec<ObjectId> {
        match self {
            Self::ZoneChange {
                change, part: None, ..
            } if role == EventObjectRole::ZoneChangeSuccessor => change.landed().skip(1).collect(),
            _ => vec![],
        }
    }

    fn object_evidence(&self, role: EventObjectRole) -> Option<EventObjectEvidence<'_>> {
        use EventObjectRole as Role;
        let appearance = |id, zone| EventObjectEvidence {
            id,
            zone,
            facts: None,
        };
        let facts: &ObjectBefore = match (self, role) {
            (Self::Entered { entrant, .. }, Role::Entered) => entrant,
            (Self::TokenEntered { object }, Role::Entered) => {
                return Some(appearance(*object, Zone::Battlefield));
            }
            (Self::ZoneChange { change, .. }, Role::Entered) if self.enters() => {
                return Some(appearance(change.successor, Zone::Battlefield));
            }
            (Self::ZoneChange { change, .. }, Role::Died) if self.dies() => {
                return Some(appearance(change.previous, Zone::Battlefield));
            }
            (Self::ZoneChange { change, .. }, Role::LeftBattlefield) if self.leaves() => {
                return Some(appearance(change.previous, Zone::Battlefield));
            }
            (Self::PermanentLeftGame { object, .. }, Role::LeftBattlefield) => {
                return Some(appearance(*object, Zone::Battlefield));
            }
            (Self::ZoneChange { change, .. }, Role::ZoneChangeSuccessor)
                if self.enters()
                    || self.dies()
                    // CR 400.7e, 603.6c: a leave's card in public exile;
                    // the binding never resolves to a face-down card.
                    || self.leaves() && change.destination == Zone::Exile =>
            {
                return change
                    .landed()
                    .next()
                    .map(|card| appearance(card, change.destination));
            }
            // CR 400.7e: a card put into a graveyard, or discarded into any
            // public zone, is the object it became there.
            (Self::ZoneChange { .. }, Role::ZoneChangeSuccessor) => {
                return self
                    .arrival()
                    .filter(|moved| matches!(moved.destination, Zone::Graveyard { .. }))
                    .map(|moved| appearance(moved.successor, moved.destination));
            }
            (Self::Discarded { movement, .. }, Role::ZoneChangeSuccessor) => {
                return matches!(movement.destination, Zone::Graveyard { .. } | Zone::Exile)
                    .then(|| appearance(movement.successor, movement.destination));
            }
            (
                Self::Entered {
                    entrant,
                    movement: Some(_),
                },
                Role::ZoneChangeSuccessor,
            ) => entrant,
            // CR 701.54a: the permanent the action chose, where it was chosen.
            (
                Self::KeywordAction {
                    chosen: Some(object),
                    ..
                },
                Role::Chosen,
            ) => return Some(appearance(*object, Zone::Battlefield)),
            (Self::SpellCast { cast }, Role::CastSpell) => &cast.spell,
            (Self::SpellCopied { copy }, Role::CastSpell) => &copy.spell,
            (
                Self::Tapped {
                    payment: Some(payment),
                    ..
                },
                Role::AbilitySource,
            ) => &payment.source,
            (Self::ManaProduced { production, .. }, Role::ManaProducer) => {
                production.producer_at_tap.as_deref()?
            }
            (Self::Sacrificed { object, .. }, Role::Sacrificed) => object,
            (
                Self::BecameStatus {
                    status: kir::ObjectStatus::FaceUp,
                    object,
                },
                Role::TurnedFaceUp,
            )
            | (
                Self::BecameStatus {
                    status: kir::ObjectStatus::Transformed,
                    object,
                },
                Role::Transformed,
            ) => object,
            (Self::BecameStatus { status, object }, Role::Subject)
                if !matches!(
                    status,
                    kir::ObjectStatus::FaceUp | kir::ObjectStatus::Transformed
                ) =>
            {
                object
            }
            (
                Self::Tapped { object, .. }
                | Self::BecameTarget { target: object, .. }
                | Self::Blocked {
                    blocker: object, ..
                }
                | Self::CounterChanged { holder: object, .. }
                | Self::KeywordAction {
                    participant: Some(object),
                    ..
                },
                Role::Subject,
            ) => object,
            // CR 603.12, 608.2h: the permanent a reflexive payment sacrificed.
            (
                Self::ResolutionPaid {
                    payment:
                        PaidResolutionCost::Object {
                            action: mtg_contracts::ChosenCostAction::Sacrifice,
                            object,
                        },
                    ..
                },
                Role::Sacrificed,
            ) => return Some(appearance(*object, Zone::Battlefield)),
            (
                Self::CreatureAttacked { attacker, .. }
                | Self::AttackerUnblocked { attacker, .. }
                | Self::BecameBlocked { attacker, .. },
                Role::Attacked,
            ) => attacker,
            (Self::BlockedCreature { attacker, .. }, Role::CombatCounterpart) => attacker,
            (Self::BlockedByCreature { blocker, .. }, Role::CombatCounterpart) => blocker,
            (
                Self::DamageDealt {
                    damage,
                    match_source,
                    ..
                },
                Role::DealtDamage,
            ) => match_source.as_deref().unwrap_or(&damage.source),
            (
                Self::DamageDealt {
                    match_recipient: Some(recipient),
                    ..
                },
                Role::Damaged,
            )
            | (Self::PermanentDamaged { recipient, .. }, Role::Damaged) => recipient,
            _ => return None,
        };
        Some(facts.into())
    }

    /// CR 400.7, 702.26b: act on the exact matched incarnations that
    /// still exist on the battlefield. The hit receipts stay distinct
    /// when several of them name one object.
    pub(in crate::engine) fn live_event_members(
        &self,
        txn: &RulesTxn,
        role: EventObjectRole,
    ) -> Result<Vec<ObjectId>, String> {
        // CR 508.1m, 611.2c: leaving combat alone does not take an
        // attacker out of the declaration the trigger observed.
        if role == EventObjectRole::Attacked
            && let Self::AttackDeclared {
                attackers,
                per_defender: false,
                ..
            } = self
        {
            return Ok(attackers
                .iter()
                .map(|row| row.attacker.object)
                .filter(|id| txn.is_battlefield_object(*id))
                .collect());
        }
        let Self::Grouped { members, .. } = self else {
            return Err("missing grouped event witness".into());
        };
        let mut seen = BTreeSet::new();
        let mut objects = Vec::new();
        for member in members {
            let evidence = member
                .witness
                .object_evidence(role)
                .filter(|evidence| evidence.zone == Zone::Battlefield)
                .ok_or("missing battlefield event member")?;
            if txn.is_battlefield_object(evidence.id) && seen.insert(evidence.id) {
                objects.push(evidence.id);
            }
        }
        Ok(objects)
    }

    fn bound_facts(&self) -> Option<&ObjectBefore> {
        match self {
            Self::KeywordAction { participant, .. } => participant.as_deref(),
            Self::CounterChanged { holder, .. } => Some(holder),
            Self::ManaProduced { .. } => self.object_evidence(EventObjectRole::ManaProducer)?.facts,
            Self::Entered { entrant, .. } => Some(entrant),
            Self::CreatureAttacked { attacker, .. }
            | Self::AttackerUnblocked { attacker, .. }
            | Self::BecameBlocked { attacker, .. }
            | Self::BlockedCreature { attacker, .. } => Some(attacker),
            Self::Blocked { blocker, .. } | Self::BlockedByCreature { blocker, .. } => {
                Some(blocker)
            }
            Self::BecameTarget { target, .. } => Some(target),
            Self::PermanentDamaged { recipient, .. } => Some(recipient),
            Self::Sacrificed { object, .. }
            | Self::Tapped { object, .. }
            | Self::BecameStatus { object, .. } => Some(object),
            Self::SpellCast { cast } => Some(&cast.spell),
            Self::SpellCopied { copy } => Some(&copy.spell),
            Self::DamageDealt {
                damage,
                match_source,
                ..
            } => Some(match_source.as_deref().unwrap_or(&damage.source)),
            _ => None,
        }
    }

    fn player_bindings(
        &self,
        frozen_controller: Option<PlayerId>,
    ) -> BTreeMap<kir::EventPlayerRole, PlayerId> {
        kir::EventPlayerRole::ALL
            .into_iter()
            .filter_map(|role| {
                self.player_for_role(role, frozen_controller)
                    .map(|player| (role, player))
            })
            .collect()
    }

    /// CR 603.2: bind distinct roles from the committed witness. In a
    /// creature attack the declaring player and defending player are
    /// independent facts (CR 508.1a–b, 508.5).
    fn player_for_role(
        &self,
        role: kir::EventPlayerRole,
        frozen_controller: Option<PlayerId>,
    ) -> Option<PlayerId> {
        use kir::EventPlayerRole as Role;
        match (self, role) {
            (_, Role::ControllerOfEventObject) => frozen_controller,
            (Self::StepBegan { active, .. }, Role::ActivePlayer) => *active,
            (Self::SpellCast { cast }, Role::Caster) => Some(cast.caster),
            (Self::SpellCopied { copy }, Role::Caster) => Some(copy.copier),
            (Self::AbilityActivated { activation }, Role::ActivatingPlayer) => {
                Some(activation.player)
            }
            (Self::LandPlayed { player, .. }, Role::Caster) => Some(*player),
            (Self::CardDrawn { player, .. }, Role::DrawingPlayer)
            | (Self::LifeGained { player, .. }, Role::GainingPlayer)
            | (Self::DamagePrevented { player, .. }, Role::DamagedPlayer) => Some(*player),
            (Self::BecameTarget { actor, .. }, Role::TargetingPlayer) => Some(*actor),
            (
                Self::Discarded { player, .. }
                | Self::Milled { player, .. }
                | Self::Sacrificed { player, .. }
                | Self::CoinFlip { player, .. }
                | Self::KeywordAction { player, .. },
                Role::ActingPlayer,
            ) => Some(*player),
            (Self::CreatureAttacked { attacker, .. }, Role::AttackingPlayer) => {
                Some(attacker.controller)
            }
            // CR 508.3e: a planeswalker attack never names its controller here.
            (Self::AttackDeclared { .. }, Role::DefendingPlayer) => {
                match self.attack_defender_key()? {
                    AttackDefenderKey::Player(player) => Some(player),
                    AttackDefenderKey::Planeswalker(_) => None,
                }
            }
            (Self::CreatureAttacked { defender, .. }, Role::DefendingPlayer) => {
                Some(defender.defending_player())
            }
            (
                Self::AttackerUnblocked { defender, .. } | Self::BecameBlocked { defender, .. },
                Role::DefendingPlayer,
            ) => Some(*defender),
            (
                Self::AttackDeclared { player, .. },
                Role::AttackingPlayer | Role::AttackingOpponent,
            ) => Some(*player),
            (Self::ManaProduced { production, .. }, Role::ActivatingPlayer) => production
                .activation
                .as_ref()
                .map(|evidence| evidence.activator),
            (Self::Grouped { player, .. }, Role::DamagedPlayer) => *player,
            (Self::DamageDealt { damage, .. }, Role::DamagedPlayer) => match damage.recipient {
                DamageRecipient::Player { player } => Some(player),
                DamageRecipient::Permanent { .. } => None,
            },
            _ => None,
        }
    }

    /// CR 603.2, 608.2h: the number the event carried ("that much").
    fn amount_bindings(&self) -> BTreeMap<EventAmountRole, Quantity> {
        self.occurrence_amount()
            .map(|amount| (EventAmountRole::Occurrence, amount))
            .into_iter()
            .collect()
    }

    fn occurrence_amount(&self) -> Option<Quantity> {
        match self {
            Self::DamageDealt { damage, .. } => Some(damage.amount.clone()),
            Self::CounterChanged {
                ordinal: Some(_), ..
            } => Some(1.into()),
            Self::CounterChanged { change, .. } if change.current > change.previous => {
                Some(change.delta())
            }
            Self::PermanentDamaged { amount, .. }
            | Self::DamagePrevented { amount, .. }
            | Self::LifeGained { amount, .. } => Some(amount.clone()),
            // CR 120.9: sum the positive damage the occurrence grouped.
            // CR 603.2c: any other group is counted.
            Self::Grouped { members, .. } => {
                let mut total = Quantity::zero();
                for member in members {
                    match &member.witness {
                        Self::DamageDealt { damage, .. } => total.add(&damage.amount),
                        _ => total.add(&1.into()),
                    }
                }
                Some(total)
            }
            _ => None,
        }
    }

    pub(super) fn event_player(&self) -> Option<PlayerId> {
        match self {
            Self::StepBegan { active, .. } => *active,
            Self::CardDrawn { player, .. }
            | Self::LifeGained { player, .. }
            | Self::DamagePrevented { player, .. }
            | Self::Discarded { player, .. }
            | Self::CoinFlip { player, .. }
            | Self::KeywordAction { player, .. }
            | Self::LandPlayed { player, .. }
            | Self::Sacrificed { player, .. } => Some(*player),
            // CR 508.5: the defending player for this attack occurrence.
            Self::CreatureAttacked { defender, .. } => Some(defender.defending_player()),
            Self::AttackerUnblocked { defender, .. } | Self::BecameBlocked { defender, .. } => {
                Some(*defender)
            }
            Self::AttackDeclared { player, .. } => Some(*player),
            Self::SpellCast { cast } => Some(cast.caster),
            Self::SpellCopied { copy } => Some(copy.copier),
            Self::AbilityActivated { activation } => Some(activation.player),
            _ => None,
        }
    }
    /// CR 731.3: a merged permanent's departure, once for each new object.
    pub(super) fn parts(&self) -> Vec<Self> {
        let Self::ZoneChange { change, .. } = self else {
            return vec![];
        };
        let parts = change.components.iter().map(|moved| {
            let mut witness = self.clone();
            if let Self::ZoneChange { part, .. } = &mut witness {
                *part = Some(moved.successor);
            }
            witness
        });
        parts.collect()
    }
    /// CR 603.10a: leaves-the-battlefield events look back in time.
    fn looks_back(&self) -> bool {
        self.leaves() || matches!(self, Self::Sacrificed { .. })
    }
    /// CR 603.6c: a zone change or a phased-in permanent leaving the game.
    fn leaves(&self) -> bool {
        matches!(self, Self::PermanentLeftGame { .. })
            || matches!(self, Self::ZoneChange { change: m, part: None, .. } if m.from == Zone::Battlefield && m.destination != Zone::Battlefield)
    }
    /// CR 603.6c: a leave whose card was put into `to` (none: any zone).
    /// A permanent leaving the game names no zone.
    fn leaves_to(&self, to: Option<kir::HistoryZone>, you: PlayerId) -> bool {
        self.leaves()
            && to.is_none_or(|to| {
                matches!(self, Self::ZoneChange { change: m, .. }
                    if history_query::zone_matches(to, Some(m.destination), you))
            })
    }
    /// CR 603.10a: a card moved out of a graveyard.
    pub(super) fn leaves_graveyard(&self) -> bool {
        matches!(self, Self::ZoneChange { change: m, .. } if matches!(m.from, Zone::Graveyard { .. }))
    }
    /// CR 603.6c, 603.10a: a move into or out of a graveyard.
    pub(super) fn involves_graveyard(&self) -> bool {
        self.leaves_graveyard()
            || self
                .arrival()
                .is_some_and(|arrival| matches!(arrival.destination, Zone::Graveyard { .. }))
    }
    /// CR 400.7, 731.3: the one object this move put into a zone; none for a
    /// merged permanent, each of whose objects has its own witness.
    pub(super) fn arrival(&self) -> Option<ComponentMove> {
        let Self::ZoneChange { change, part, .. } = self else {
            return None;
        };
        match part {
            Some(part) => change.arrivals().find(|moved| moved.successor == *part),
            None => change
                .arrivals()
                .next()
                .filter(|_| change.components.is_empty()),
        }
    }
    pub(super) fn dies(&self) -> bool {
        matches!(self, Self::ZoneChange { change: m, part: None, .. } if m.from == Zone::Battlefield && matches!(m.destination, Zone::Graveyard { .. }))
    }
    fn enters(&self) -> bool {
        matches!(self, Self::TokenEntered { .. } | Self::Entered { .. })
            || matches!(self, Self::ZoneChange { change: m, .. } if m.destination == Zone::Battlefield && m.from != Zone::Battlefield)
    }

    /// CR 603.6a, 400.7: read the move's origin even for a face-down entry
    /// from exile. A permanent cast from a graveyard enters from the stack.
    /// CR 111.1, 111.13: a created token enters without a zone move; a
    /// resolving permanent-spell copy moves from the stack, uncreated.
    fn entry_from_holds(
        &self,
        from: Option<kir::HistoryZone>,
        created: bool,
        you: PlayerId,
    ) -> bool {
        if created
            && !matches!(
                self,
                Self::TokenEntered { .. } | Self::Entered { movement: None, .. }
            )
        {
            return false;
        }
        let Some(zone) = from else { return true };
        let origin = match self {
            Self::ZoneChange { change, .. } => Some(change.from),
            Self::Entered { movement, .. } => movement.as_ref().map(|m| m.from),
            _ => None,
        };
        origin.is_some_and(|origin| cast_zone_holds(Some(zone), None, origin, you))
    }
}
/// CR 603.10: the facts an event froze for its object, read as the object
/// was at that moment: the entering permanent, the declared attacker, the
/// cast spell or the damage source's battlefield appearance.
pub(super) struct Frozen<'a> {
    pub(super) names: Option<Vec<&'a str>>,
    pub(super) facts: &'a ObjectBefore,
    pub(super) token: bool,
    pub(super) live: bool,
    pub(super) commander: Option<PlayerId>,
}

impl ObjectFacts for Frozen<'_> {
    fn zone(&self) -> Zone {
        self.facts.zone
    }
    // CR 122.1, 603.2, 608.2h: use the recorded appearance even if the object has changed.
    fn counters(&self, kind: Option<&kir::CounterKind>) -> Option<Quantity> {
        Some(self.facts.counter_balance(kind))
    }
    fn owner(&self) -> Option<PlayerId> {
        Some(self.facts.owner)
    }
    fn commander_owner(&self) -> Option<Option<PlayerId>> {
        Some(self.commander)
    }
    fn controller(&self) -> PlayerId {
        self.facts.controller
    }
    fn phased_out(&self) -> bool {
        false
    }
    fn level_matches(&self, cmp: mtg_contracts::kir::Cmp, level: u8) -> Tri {
        self.facts
            .effective_designations
            .level_matches(cmp, level)
            .into()
    }
    fn designated(&self, designation: mtg_contracts::kir::ObjectDesignation) -> Tri {
        self.facts.effective_designations.has(designation).into()
    }
    fn face_down(&self) -> Tri {
        self.facts.face_down.is_some().into()
    }
    fn tapped(&self) -> Tri {
        self.facts.tapped.into()
    }
    fn is_token(&self) -> Tri {
        self.token.into()
    }
    fn names(&self) -> Option<Vec<&str>> {
        self.names.clone()
    }
    fn copiable(&self) -> Option<Cow<'_, Characteristics>> {
        Some(Cow::Borrowed(&self.facts.characteristics))
    }
    fn structural(&self) -> Option<Cow<'_, Characteristics>> {
        Some(Cow::Borrowed(&self.facts.characteristics))
    }
    fn current(&self) -> Option<Cow<'_, Characteristics>> {
        Some(Cow::Borrowed(&self.facts.characteristics))
    }
    fn derived(&self) -> Option<Cow<'_, Characteristics>> {
        Some(Cow::Borrowed(&self.facts.characteristics))
    }
    fn has_keyword(&self, keyword: KeywordAbility) -> Tri {
        self.facts.keywords.contains(&keyword).into()
    }
    fn controller_is_live(&self) -> Tri {
        self.live.into()
    }
    // Last-known facts record no combat (CR 506.4), so a frozen object
    // never matches an attacking test.
    fn attacked(&self) -> Option<Option<Attacked>> {
        None
    }
    fn blocking(&self) -> Tri {
        Tri::Unknown
    }
}

/// CR 603.10a, 701.54a: the roles a condition reads as the appearance the
/// event froze; other event objects are measured at each check.
pub(super) fn frozen_role(role: EventObjectRole) -> bool {
    matches!(
        role,
        EventObjectRole::Died | EventObjectRole::LeftBattlefield | EventObjectRole::Chosen
    )
}

/// CR 603.2: whether an event's object `subject` satisfies an event
/// predicate for an ability controlled by `you`. `identity` resolves the
/// source and its host; `facts` are the object's facts at the event, absent
/// when only identity is compared.
pub(super) fn holds<F: ObjectFacts>(
    pred: &Pred,
    facts: Option<&F>,
    players: PlayerView,
    subject: ObjectId,
    identity: &impl Fn(&Ref) -> Option<ObjectId>,
) -> bool {
    predicate_holds(pred, Some(subject), identity, &|atom| {
        facts.is_some_and(|f| query::matches_atom(f, players, atom) == Tri::Yes)
    })
}

/// CR 106.12a: a settled production includes the type the event names,
/// whatever its amount.
fn produced_type_holds(
    required: Option<kir::ProducedType>,
    production: &ManaProductionFacts,
) -> bool {
    required.is_none_or(|required| {
        required.among(
            production
                .buckets
                .iter()
                .filter(|bucket| bucket.amount > Quantity::zero())
                .map(|bucket| bucket.color),
        )
    })
}

/// CR 106.12a, 607.3: one tap can match any linked name, once. The
/// producer's appearance is frozen, the linked cards are read at match.
fn mana_producer_holds(
    txn: &RulesTxn,
    source: Option<ObjectId>,
    pred: &Pred,
    producer: Frozen<'_>,
    players: PlayerView,
    identity: &impl Fn(&Ref) -> Option<ObjectId>,
) -> bool {
    let subject = producer.facts.object;
    if !pred.0.iter().any(Atom::shares_linked_name) {
        return holds(pred, Some(&producer), players, subject, identity);
    }
    let Some(source) = source else { return false };
    let Ok(names) = txn.fact_names(producer.facts) else {
        return false;
    };
    if names.is_empty() {
        return false;
    }
    let producer = Frozen {
        names: Some(names),
        ..producer
    };
    let names = txn
        .linked_cards(source)
        .into_iter()
        .filter_map(|id| txn.current(id).ok())
        .flat_map(|object| txn.object_names(object).unwrap_or_default())
        .collect();
    let comparison = SharedValues::Names(names);
    predicate_holds(pred, Some(subject), identity, &|atom| {
        if atom.shares_linked_name() {
            comparison.shared_by(&producer)
        } else {
            query::matches_atom(&producer, players, atom) == Tri::Yes
        }
    })
}

/// CR 601.2a, 305.4: the zone a spell was cast or a land played from
/// against a pattern's `from`/`not_from`, "your" zones read for the
/// ability's controller `you`.
pub(in crate::engine) fn cast_zone_holds(
    from: Option<mtg_contracts::kir::HistoryZone>,
    not_from: Option<mtg_contracts::kir::HistoryZone>,
    origin: Zone,
    you: PlayerId,
) -> bool {
    let at = |zone| history_query::zone_matches(zone, Some(origin), you);
    from.is_none_or(at) && not_from.is_none_or(|zone| !at(zone))
}

/// CR 702.122b. A qualified tap must match the paid ability and its
/// source using the same event predicate reader as the contributor.
fn tap_payment_holds<'a>(
    required: Option<&kir::TapPayment>,
    paid: Option<&'a chosen_cost::contribution::TapWitness>,
    matches: impl FnOnce(&Pred, &'a ObjectBefore) -> bool,
) -> bool {
    required.is_none_or(|pattern| {
        paid.is_some_and(|p| p.keyword == pattern.keyword && matches(&pattern.source, &p.source))
    })
}

/// CR 601.2i, 202.3e, 708.2: use the spell's frozen appearance and the
/// mana value of the committed cast, including announced X.
pub(super) fn cast_spell_holds(
    txn: &RulesTxn,
    pattern: &EventPattern,
    cast: &CastOccurrence,
    players: PlayerView,
    live: bool,
    identity: &impl Fn(&Ref) -> Option<ObjectId>,
) -> bool {
    let EventPattern::Cast {
        caster,
        spell,
        from,
        not_from,
        ..
    } = pattern
    else {
        return false;
    };
    player_in(caster, Some(cast.caster), players)
        && cast_zone_holds(*from, *not_from, cast.cast_from, players.you)
        && cast_facts_hold(
            txn,
            spell,
            cast.stack_id,
            &cast.spell,
            players,
            live,
            identity,
        )
}

/// [`cast_spell_holds`] for the spell `facts` cast as `stack_id`.
pub(in crate::engine) fn cast_facts_hold(
    txn: &RulesTxn,
    spell: &Pred,
    stack_id: StackId,
    facts: &ObjectBefore,
    players: PlayerView,
    live: bool,
    identity: &impl Fn(&Ref) -> Option<ObjectId>,
) -> bool {
    let mana_value = txn
        .state
        .rules
        .history
        .cast(stack_id)
        .map(|cast| &cast.mana_value);
    // CR 707.12: a cast copy of a card is no card (`token`).
    let copy = txn.state.rules.tokens.contains_key(&facts.object.card);
    let frozen = cast_facts(facts, copy, live);
    spell_facts_hold(spell, frozen, mana_value, players, identity)
}

/// CR 603.2c, 707.10: the copy matches on its stack characteristics as it
/// was put onto the stack, its mana value counting the copied X (CR 202.3e).
fn copy_spell_holds(
    spell: &Pred,
    copy: &CopyOccurrence,
    players: PlayerView,
    live: bool,
    identity: &impl Fn(&Ref) -> Option<ObjectId>,
) -> bool {
    let mana_value = copy.spell.characteristics.stack_mana_value(copy.x.as_ref());
    spell_facts_hold(
        spell,
        cast_facts(&copy.spell, true, live),
        Some(&mana_value),
        players,
        identity,
    )
}

/// A cast or copied spell's facts, whose events no commander atom filters.
fn cast_facts(facts: &ObjectBefore, copy: bool, live: bool) -> Frozen<'_> {
    Frozen {
        names: None,
        facts,
        token: copy,
        commander: None,
        live,
    }
}

struct SpellFrozen<'a> {
    frozen: &'a Frozen<'a>,
    mana_value: Option<&'a Quantity>,
}

impl<'a> query::TryObjectFacts for SpellFrozen<'a> {
    type Error = std::convert::Infallible;
    type Facts = Frozen<'a>;

    fn base(&self) -> &Self::Facts {
        self.frozen
    }
    fn try_mana_value(&self) -> Result<Option<Quantity>, Self::Error> {
        Ok(self.mana_value.cloned())
    }
}

fn spell_facts_hold(
    spell: &Pred,
    frozen: Frozen<'_>,
    mana_value: Option<&Quantity>,
    players: PlayerView,
    identity: &impl Fn(&Ref) -> Option<ObjectId>,
) -> bool {
    let object = frozen.facts.object;
    let spell_facts = SpellFrozen {
        frozen: &frozen,
        mana_value,
    };
    predicate_holds(spell, Some(object), identity, &|atom| {
        query::try_matches_atom(&spell_facts, players, atom).unwrap_or_else(|never| match never {})
            == Tri::Yes
    })
}

/// CR 122.6, 603.2c, 614.6: the settled placement has its own actor and
/// quantity. A threshold checks the old and new balances of the same member.
fn counter_pattern_holds(
    pattern: &EventPattern,
    change: &CounterChange,
    facts: &Frozen<'_>,
    players: PlayerView,
    identity: &impl Fn(&Ref) -> Option<ObjectId>,
) -> bool {
    // CR 109.2, 702.62a: a permanent filter never sees an exiled
    // card. A threshold on the source observes its own incarnation.
    if facts.facts.zone != Zone::Battlefield
        && !matches!(pattern,
        EventPattern::CounterThreshold { object, .. } if *object == Pred::source())
    {
        return false;
    }
    let (pred, counter) = match pattern {
        EventPattern::CounterThreshold {
            object,
            counter,
            threshold,
            increasing,
        } if change.crosses(*threshold, *increasing) => (object, Some(counter)),
        EventPattern::CountersPlaced {
            object,
            counter,
            placer,
            ..
        } if change.current > change.previous
            && change.placed_by.iter().copied().any(|player| {
                placer
                    .as_ref()
                    .is_none_or(|who| player_in(who, Some(player), players))
            }) =>
        {
            (object, counter.as_ref())
        }
        _ => return false,
    };
    counter.is_none_or(|kind| change.counter == *kind)
        && holds(pred, Some(facts), players, facts.facts.object, identity)
}

pub(super) fn predicate_holds(
    pred: &Pred,
    subject: Option<ObjectId>,
    identity: &impl Fn(&Ref) -> Option<ObjectId>,
    evaluates: &impl Fn(&Atom) -> bool,
) -> bool {
    pred.0.iter().all(|atom| match atom {
        Atom::Is { object } => subject.is_some_and(|id| identity(object) == Some(id)),
        // A sampled appearance without a handle cannot be a visible source incarnation.
        Atom::IsNot { object } => !subject.is_some_and(|id| identity(object) == Some(id)),
        Atom::AnyOf { alternatives } => alternatives
            .iter()
            .any(|p| predicate_holds(p, subject, identity, evaluates)),
        _ => evaluates(atom),
    })
}

/// The identity atoms alone: what a snapshot can recheck for an event that
/// retained no facts for its object.
fn identity_holds(
    pred: &Pred,
    subject: ObjectId,
    identity: &impl Fn(&Ref) -> Option<ObjectId>,
) -> bool {
    pred.0.iter().all(|atom| match atom {
        Atom::Is { object } => identity(object) == Some(subject),
        Atom::IsNot { object } => identity(object) != Some(subject),
        Atom::AnyOf { alternatives } => alternatives
            .iter()
            .any(|p| identity_holds(p, subject, identity)),
        _ => true,
    })
}

fn attack_defender_holds(
    test: Option<&kir::AttackDefenderTest>,
    defender: AttackDestination,
    players: PlayerView,
) -> bool {
    let Some(test) = test else {
        return true;
    };
    match defender {
        AttackDestination::Player { player, most_life } => match &test.player {
            Some(kir::AttackPlayerTest::Player { who }) => player_in(who, Some(player), players),
            Some(kir::AttackPlayerTest::MostLife) => most_life,
            None => false,
        },
        AttackDestination::Planeswalker { controller, .. } => test
            .planeswalker_controller
            .as_ref()
            .is_some_and(|who| player_in(who, Some(controller), players)),
    }
}

/// CR 508.3a, c–d, 603.2c: evaluate the whole declaration, independently of how many
/// separate attackers also cause ordinary attack triggers.
fn attack_declaration_holds<'a>(
    pattern: &EventPattern,
    witness: &'a TriggerEventWitness,
    players: PlayerView,
    facts: impl Fn(&'a ObjectBefore, &Pred) -> bool,
) -> bool {
    attack_count(pattern, witness, players, facts).is_some()
}

/// How many attackers of a declaration that `pattern` holds for it counts.
fn attack_count<'a>(
    pattern: &EventPattern,
    witness: &'a TriggerEventWitness,
    players: PlayerView,
    facts: impl Fn(&'a ObjectBefore, &Pred) -> bool,
) -> Option<usize> {
    let EventPattern::AttackDeclaration {
        player,
        attackers: pred,
        including,
        cmp,
        count,
        defender,
        per_defender,
    } = pattern
    else {
        return None;
    };
    let TriggerEventWitness::AttackDeclared {
        player: active,
        attackers,
        per_defender: grouped,
        ..
    } = witness
    else {
        return None;
    };
    if per_defender != grouped || !player_in(player, Some(*active), players) {
        return None;
    }
    if let Some(required) = including
        && !attackers.iter().any(|row| facts(&row.attacker, required))
    {
        return None;
    }
    let matches = attackers
        .iter()
        .filter(|row| {
            attack_defender_holds(defender.as_ref(), row.defender, players)
                && facts(&row.attacker, pred)
        })
        .count();
    let holds = match cmp {
        mtg_contracts::kir::Cmp::AtLeast => matches >= *count as usize,
        mtg_contracts::kir::Cmp::Exactly => matches == *count as usize,
        mtg_contracts::kir::Cmp::AtMost => false,
    };
    holds.then_some(matches)
}

pub(super) fn beginning_step(step: BeginningStep) -> TurnStep {
    match step {
        BeginningStep::Upkeep => TurnStep::Upkeep,
        BeginningStep::Draw => TurnStep::Draw,
        BeginningStep::PrecombatMain => TurnStep::PrecombatMain,
        BeginningStep::End => TurnStep::End,
        BeginningStep::BeginningOfCombat => TurnStep::BeginningCombat,
        BeginningStep::EndOfCombat => TurnStep::EndCombat,
        BeginningStep::PostcombatMain | BeginningStep::SecondMain => TurnStep::PostcombatMain,
    }
}

/// Whether `step` begins as the turn enters `turn`. CR 505.1b: the second
/// main phase is the turn's second main phase, which an added main phase
/// can be (CR 500.8).
pub(super) fn step_begins(step: BeginningStep, turn: &TurnState) -> bool {
    beginning_step(step) == turn.step
        && (step != BeginningStep::SecondMain || turn.schedule.main_phases() == 2)
}

pub(super) fn step_pattern_holds(
    pattern: &EventPattern,
    witness: &TriggerEventWitness,
    players: PlayerView,
) -> bool {
    matches!((pattern, witness), (
        EventPattern::StepBegins { step, active: player },
        TriggerEventWitness::StepBegan { turn, active, .. },
    ) if step_begins(*step, turn) && player_in(player, *active, players))
}

// CR 109.5/603.3a/603.10: an ordinary trigger observes its source's
// controller at the occurrence, independently of the controller of the damage
// invocation and of assignment-time source facts. A pattern that reads the
// source's characteristics reads its live, nontoken battlefield appearance;
// one that only compares identity reads the actual damage source.
// https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
#[cfg(feature = "testkit")]
pub fn damage_matches(
    condition: &TriggerCondition,
    source: ObjectId,
    controller: PlayerId,
    kind: DamageKind,
    damage: &ActualDamage,
    match_source: Option<&ObjectBefore>,
) -> bool {
    let identity = |r: &Ref| (*r == Ref::Source).then_some(source);
    condition.event_alternatives().any(|pattern| {
        let appearance = match_source.map(|facts| Frozen {
            names: None,
            facts,
            token: false,
            commander: None,
            live: true,
        });
        pattern.object().is_some_and(Pred::reads_characteristics) == appearance.is_some()
            && grouping::damage_holds(
                pattern,
                kind,
                damage,
                (appearance, None),
                controller.into(),
                &identity,
            )
    })
}

/// CR 603.10a: a trigger on an opponent's creature dying freezes that
/// creature's last controller with the invocation.
pub(crate) fn binds_death_controller(ability: &TriggeredAbility) -> bool {
    ability.condition.event() == Some(&EventPattern::opponent_creature_dies())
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

impl TriggerEventWitness {
    pub(super) fn comparison_player(&self, role: kir::EventPlayerRole) -> Option<PlayerId> {
        self.player_for_role(role, self.bound_facts().map(|facts| facts.controller))
    }
}

impl StackKind {
    /// CR 202.3e: the triggering spell's mana value on the stack, its
    /// announced X included, as recorded when it became cast or, for a
    /// copy, its copied X (CR 707.10). That record is also its last known
    /// value once the spell has left the stack.
    pub(super) fn cast_mana_value(&self) -> Result<Quantity, String> {
        let (spell, x) = match self {
            Self::Triggered {
                witness: TriggerEventWitness::SpellCast { cast },
                ..
            } => (&cast.spell, &cast.x),
            Self::Triggered {
                witness: TriggerEventWitness::SpellCopied { copy },
                ..
            } => (&copy.spell, &copy.x),
            _ => return Err("cast mana value outside a spell-cast trigger".into()),
        };
        Ok(spell.characteristics.stack_mana_value(x.as_ref()))
    }

    pub(super) fn event_binding(&self) -> Result<&EventBinding, String> {
        match self {
            Self::Triggered { binding, .. } | Self::Replacement { binding, .. } => Ok(binding),
            _ => Err("event binding outside an event's invocation".into()),
        }
    }
}

fn entry_witness(
    entrant: &ObjectBefore,
    witness: &TriggerEventWitness,
) -> Result<TriggerEventWitness, String> {
    let movement = match witness {
        TriggerEventWitness::ZoneChange { change, .. } => Some(change.clone()),
        TriggerEventWitness::TokenEntered { .. } => None,
        // A matched or grouped entry, read again by an additional-triggers
        // cause (CR 603.2d), is already its entrant's witness.
        TriggerEventWitness::Entered { .. } => return Ok(witness.clone()),
        _ => return Err("missing actual entry movement".into()),
    };
    Ok(TriggerEventWitness::Entered {
        movement,
        entrant: Box::new(entrant.clone()),
    })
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

impl TriggerEventWitness {
    fn frozen_bound_charge(&self) -> usize {
        match self {
            Self::SpellCast { cast } => cast
                .announcement
                .as_ref()
                .and_then(|a| a.declaration.bound.as_ref())
                .map_or(0, stored_history::payload_charge),
            _ => 0,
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
        StackKind::Triggered {
            binding, witness, ..
        } => charge
            .saturating_add(stored_history::payload_charge(binding))
            .saturating_add(witness.frozen_bound_charge()),
        _ => charge,
    }
}
