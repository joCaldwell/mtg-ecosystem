//! Runtime ownership is distinct from the stable, flat snapshot contract.
//! Rules, player knowledge and immutable audit entries remain equally bound by
//! recovery hashes. Per-viewer permitted-view history is tracked via
//! `(history_len, last_view)` in `Knowledge`, and reconstructed by verified
//! replay (comparing the seat's whole `Knowledge`) for Search and on-demand
//! view-history digests.
use super::*;

mod access;
pub use access::CardIndex;
pub(in crate::engine) use access::{CARD_INDEX_LIMIT, ability_program, spell_program};
mod error;
mod model;
mod objects;
mod shared;
mod txn;
pub(super) mod validate;
pub use error::RuleError;
pub use model::*;
pub use objects::ObjectTable;
pub use shared::Shared;
pub use txn::{Game, PreEvent};

// Declare each field once. The flat decoder keeps deny_unknown_fields without
// serde's flatten/unknown-field ambiguity, while the encoder borrows groups.
macro_rules! state_layout {
    (rules { $( $(#[$ra:meta])* $r:ident: $rt:ty, )* }
     cold_rules { $( $(#[$ca:meta])* $c:ident: $ct:ty, )* }
     knowledge { $( $(#[$ka:meta])* $k:ident: $kt:ty, )* }
     audit { $( $(#[$aa:meta])* $a:ident: $at:ty, )* }) => {
        /// Infrequently written rules tables kept behind one `Shared` allocation
        /// so hot per-step CoW clones of `RulesTables` bump a single `Arc`.
        #[derive(Clone, Debug, PartialEq, Eq, Serialize)]
        pub struct ColdRules { $( $(#[$ca])* pub $c: $ct, )* }
        /// The rules tables. Every routine reads them through `RulesState`;
        /// only `RulesTxn::rules_mut` hands out exclusive access.
        #[derive(Clone, Debug, PartialEq, Eq, Serialize)]
        pub struct RulesTables {
            $( $(#[$ra])* pub $r: $rt, )*
            #[serde(flatten)]
            pub cold: Shared<ColdRules>,
        }
        impl std::ops::Deref for RulesTables {
            type Target = ColdRules;
            #[inline]
            fn deref(&self) -> &ColdRules {
                &self.cold
            }
        }
        impl std::ops::DerefMut for RulesTables {
            #[inline]
            fn deref_mut(&mut self) -> &mut ColdRules {
                &mut self.cold
            }
        }
        #[derive(Clone, Debug, PartialEq, Eq, Serialize)]
        pub struct KnowledgeState { $( $(#[$ka])* pub $k: $kt, )* }
        #[derive(Clone, Debug, PartialEq, Eq, Serialize)]
        pub struct AuditState { $( $(#[$aa])* pub $a: $at, )* }
        #[derive(Clone, Debug, PartialEq, Eq, Serialize)]
        pub struct State {
            #[serde(flatten)] pub rules: RulesState,
            #[serde(flatten)] pub knowledge: KnowledgeState,
            #[serde(flatten)] pub audit: AuditState,
        }
        impl<'de> Deserialize<'de> for State {
            fn deserialize<D: serde::Deserializer<'de>>(decoder: D) -> Result<Self, D::Error> {
                #[derive(Deserialize)]
                #[serde(deny_unknown_fields)]
                struct Flat {
                    $( $(#[$ra])* $r: $rt, )*
                    $( $(#[$ca])* $c: $ct, )*
                    $( $(#[$ka])* $k: $kt, )*
                    $( $(#[$aa])* $a: $at, )*
                }
                #[inline(never)]
                fn from_value(
                    value: mtg_contracts::strict_value::JsonValue,
                ) -> Result<State, mtg_contracts::strict_value::JsonError> {
                    let Flat { $( $r, )* $( $c, )* $( $k, )* $( $a, )* } =
                        Flat::deserialize(mtg_contracts::strict_value::VerifiedValue(value))?;
                    Ok(State {
                        rules: RulesState::new(RulesTables {
                            $( $r, )*
                            cold: Shared::new(ColdRules { $( $c, )* }),
                        }),
                        knowledge: KnowledgeState { $( $k, )* },
                        audit: AuditState { $( $a, )* },
                    })
                }
                let value = <mtg_contracts::strict_value::StrictValue as Deserialize>::deserialize(
                    decoder,
                )?
                .0;
                from_value(value).map_err(serde::de::Error::custom)
            }
        }
    };
}
/// The rules state of a game. Its tables are private to this module: the rest
/// of the engine reads them through `Deref` and writes them only through
/// `RulesTxn::rules_mut`, so every write to the rules is explicit and stays
/// inside the staged copy a transaction commits.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(transparent)]
pub struct RulesState {
    tables: Shared<RulesTables>,
    /// Derived accelerator, never state: the layer-4 result of these exact
    /// tables. Every write path below clears it.
    #[serde(skip)]
    layers: LayerCache,
    /// Cached canonical JSON for `tables.cards` keyed by the exact `Arc` allocation
    /// (verified via `Arc::ptr_eq`, so it survives ordinary mutations while never
    /// serving stale bytes if `cards` is replaced).
    #[serde(skip)]
    cards_canonical: CardsCanonicalCache,
    /// Derived merged definitions, keyed by the values that make them, so
    /// no write to the tables makes one stale.
    #[serde(skip)]
    merged: crate::engine::copiable_identity::MergedPool,
}
#[derive(Clone, Default)]
struct CardsCanonicalCache(Arc<std::sync::OnceLock<CardsCanonical>>);
impl PartialEq for CardsCanonicalCache {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}
impl Eq for CardsCanonicalCache {}
impl std::fmt::Debug for CardsCanonicalCache {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("CardsCanonicalCache")
    }
}
#[derive(Clone)]
struct CardsCanonical {
    cards: Arc<BTreeMap<CardId, Card>>,
    bytes: Box<[u8]>,
}
impl RulesState {
    pub fn new(tables: RulesTables) -> Self {
        Self {
            tables: Shared::new(tables),
            layers: LayerCache::default(),
            cards_canonical: CardsCanonicalCache::default(),
            merged: Default::default(),
        }
    }
    pub(in crate::engine) fn merged_pool(&self) -> &crate::engine::copiable_identity::MergedPool {
        &self.merged
    }
    pub(in crate::engine) fn write_cards_canonical(
        &self,
        writer: &mut dyn std::io::Write,
    ) -> Result<(), String> {
        if let Some(cached) = self.cards_canonical.0.get()
            && Arc::ptr_eq(&cached.cards, &self.tables.cards)
        {
            return writer.write_all(&cached.bytes).map_err(|e| e.to_string());
        }
        let encoded = canonical(self.tables.cards.as_ref())?
            .into_bytes()
            .into_boxed_slice();
        let _ = self.cards_canonical.0.set(CardsCanonical {
            cards: self.tables.cards.clone(),
            bytes: encoded.clone(),
        });
        writer.write_all(&encoded).map_err(|e| e.to_string())
    }
    pub(in crate::engine) fn clear_streamed_for_skeleton(&mut self) {
        self.tables.cards = Arc::new(BTreeMap::new());
        self.tables.objects.clear();
    }
    fn tables_mut(&mut self) -> &mut RulesTables {
        self.layers.clear();
        &mut self.tables
    }
    fn tables_mut_preserving_layers(&mut self) -> &mut RulesTables {
        &mut self.tables
    }
    #[inline]
    pub(in crate::engine) fn static_source_cache(&self) -> &std::sync::OnceLock<Arc<[CardId]>> {
        &self.layers.get().static_sources
    }
    #[inline]
    pub(in crate::engine) fn battlefield_cards(&self) -> &[CardId] {
        self.tables.objects.battlefield_cards()
    }
    #[inline]
    pub(in crate::engine) fn static_summary_cache(&self) -> &std::sync::OnceLock<StaticSummary> {
        &self.layers.get().static_summary
    }
    #[inline]
    pub(in crate::engine) fn given_cache(&self) -> &crate::engine::ability_layers::GivenStatics {
        &self.layers.get().given
    }
    #[inline]
    pub(in crate::engine) fn state_trigger_source_cache(
        &self,
    ) -> &std::sync::OnceLock<Arc<[ObjectId]>> {
        &self.layers.get().state_trigger_sources
    }
    #[inline]
    pub(in crate::engine) fn intrinsic_trigger_cards_cache(
        &self,
    ) -> &std::sync::OnceLock<Arc<[CardId]>> {
        &self.layers.get().intrinsic_trigger_cards
    }
    #[inline]
    pub(in crate::engine) fn watched_acts_cache(&self) -> &std::sync::OnceLock<u128> {
        &self.layers.get().watched_acts
    }
    #[inline]
    pub(in crate::engine) fn tap_damage_cache(&self) -> &std::sync::OnceLock<Arc<[ObjectId]>> {
        &self.layers.get().tap_damage_sources
    }
    #[inline]
    pub(in crate::engine) fn min_token_id(&self) -> u32 {
        *self.layers.get().min_token_id.get_or_init(|| {
            self.tables
                .tokens
                .first_key_value()
                .map_or(u32::MAX, |(k, _)| k.0)
        })
    }
    #[inline]
    pub(in crate::engine) fn layer_cache(
        &self,
    ) -> &std::sync::OnceLock<Arc<crate::engine::layers::types::GlobalTypes>> {
        &self.layers.get().types
    }
    /// CR 613.2a, 613.7b: each incarnation's latest resolved copy effect,
    /// derived once from these tables; of one timestamp, the later created.
    #[inline]
    pub(in crate::engine) fn copy_effects(&self) -> &CopyEffects {
        self.layers
            .get()
            .copies
            .get_or_init(|| {
                let mut latest = std::collections::BTreeMap::new();
                for effect in &self.tables.effects {
                    if let crate::engine::ResolvedEffectKind::Copy { targets, values } =
                        &effect.kind
                    {
                        for target in targets {
                            latest
                                .entry(*target)
                                .and_modify(|(at, kept)| {
                                    if effect.timestamp >= *at {
                                        (*at, *kept) = (effect.timestamp, (effect.id, values));
                                    }
                                })
                                .or_insert((effect.timestamp, (effect.id, values)));
                        }
                    }
                }
                Arc::new(
                    latest
                        .into_iter()
                        .map(|(target, (at, (id, values)))| {
                            let entered = (self.tables.objects.get(&target.card))
                                .filter(|object| object.id == target)
                                .and_then(|object| object.copy.as_ref());
                            let values =
                                crate::engine::CopiedValues::under_effect(entered, values, at);
                            (target, (id, values))
                        })
                        .collect(),
                )
            })
            .as_ref()
    }
}
/// Bitmask summary of active static abilities in this exact `RulesState`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(in crate::engine) struct StaticSummary {
    pub land_type_setters: bool,
    pub ability_removers: bool,
    pub layer_type: bool,
    /// CR 702.103b: a permanent is bestowed, a layer-4 effect of its own.
    pub bestowed: bool,
    /// CR 702.151b: an attached Equipment isn't a creature, likewise.
    pub reconfigured: bool,
    pub layer_color: bool,
    pub layer_ability: bool,
    pub gives_activated: bool,
    pub gives_triggers: bool,
    /// The acts those triggers watch for.
    pub given_acts: u128,
    /// CR 113.10a: something gives a static ability, so what one says counts
    /// here too.
    pub gives_statics: bool,
    /// CR 613.8b: whom a layer-6 static affects depends on abilities.
    pub waiting: bool,
    pub layer_pt_set: bool,
    pub layer_pt_mod: bool,
    pub layer_control: bool,
    pub zoned_continuous: bool,
    pub combat_rules: bool,
    /// CR 701.15b: a static marks permanents.
    pub marks: bool,
    /// CR 101.2: a static says things, or players, can't do something.
    pub things_cant: bool,
    pub players_cant: bool,
    pub legend_rule_off: bool,
    pub hand_sizes: bool,
    pub player_keywords: bool,
    pub spell_ability: bool,
    pub additional_land_plays: bool,
    pub skips: bool,
    pub unspent_mana: bool,
    /// Something lets a player spend mana as though it were another kind.
    pub spend_as: bool,
    pub activation_costs: bool,
    pub opened: OpenedZones,
    /// The kinds of event a static replacement watches, one bit each.
    pub replaced_events: u128,
    pub reads_pt: bool,
    pub combat_dependent_core_statics: bool,
    pub board_dependent_core_statics: bool,
    pub unresolved: bool,
}
/// CR 601.3: where a permanent lets somebody play cards from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(in crate::engine) struct OpenedZones {
    pub graveyards: bool,
    pub others_graveyards: bool,
    pub libraries: bool,
    pub exile: bool,
}
/// Equal for every pair, so the cache never distinguishes two states.
/// Behind one `OnceLock<Arc<LayerCacheData>>` so cloning/dropping a `RulesState`
/// performs at most one `Arc` op (zero when empty) instead of 7 `OnceLock` ops.
#[derive(Default)]
pub struct LayerCache(std::sync::OnceLock<Arc<LayerCacheData>>);
#[derive(Default)]
struct LayerCacheData {
    static_sources: std::sync::OnceLock<Arc<[CardId]>>,
    static_summary: std::sync::OnceLock<StaticSummary>,
    given: crate::engine::ability_layers::GivenStatics,
    /// CR 603.8: the battlefield objects whose values print a state trigger.
    state_trigger_sources: std::sync::OnceLock<Arc<[ObjectId]>>,
    /// Battlefield/graveyard/exile cards with intrinsic/gained triggered abilities.
    intrinsic_trigger_cards: std::sync::OnceLock<Arc<[CardId]>>,
    /// The acts those abilities watch for ([`deeds::Watched`]).
    watched_acts: std::sync::OnceLock<u128>,
    /// The battlefield objects with a trigger `tap_damage` may list.
    tap_damage_sources: std::sync::OnceLock<Arc<[ObjectId]>>,
    min_token_id: std::sync::OnceLock<u32>,
    types: std::sync::OnceLock<Arc<crate::engine::layers::types::GlobalTypes>>,
    copies: std::sync::OnceLock<Arc<CopyEffects>>,
}
pub(super) type CopyEffects =
    std::collections::BTreeMap<ObjectId, (crate::engine::EffectId, crate::engine::CopiedValues)>;
impl LayerCache {
    #[inline]
    fn get(&self) -> &LayerCacheData {
        self.0.get_or_init(Arc::default)
    }
    #[inline]
    fn clear(&mut self) {
        self.0.take();
    }
}
impl Clone for LayerCache {
    #[inline]
    fn clone(&self) -> Self {
        let cell = std::sync::OnceLock::new();
        if let Some(data) = self.0.get() {
            let _ = cell.set(Arc::clone(data));
        }
        Self(cell)
    }
}
impl PartialEq for LayerCache {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}
impl Eq for LayerCache {}
impl std::fmt::Debug for LayerCache {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("LayerCache")
    }
}
impl std::ops::Deref for RulesState {
    type Target = RulesTables;
    fn deref(&self) -> &RulesTables {
        &self.tables
    }
}
// White-box tests build and forge states directly; production code cannot.
#[cfg(any(test, feature = "testkit"))]
impl std::ops::DerefMut for RulesState {
    fn deref_mut(&mut self) -> &mut RulesTables {
        self.tables_mut()
    }
}
impl RulesTxn {
    /// Exclusive access to the rules tables: the single write path.
    #[inline]
    pub fn rules_mut(&mut self) -> &mut RulesTables {
        rules_mut(self)
    }

    /// Exclusive access for pure control-flow metadata (`rule_steps`,
    /// `revision`, `retained_auxiliary_charge`, `next_event_sequence`,
    /// `pending`, `pending_concessions`, `priority`, `passes`) that no layer,
    /// static source, copy effect, or token-id cache depends on.
    #[inline]
    pub(in crate::engine) fn rules_mut_preserving_layers(&mut self) -> &mut RulesTables {
        rules_mut_preserving_layers(self)
    }
}

#[inline]
fn clear_priority_cache(cache: &mut std::sync::OnceLock<Arc<Decision<Rules>>>) {
    cache.take();
}

fn rules_mut(txn: &mut RulesTxn) -> &mut RulesTables {
    clear_priority_cache(&mut txn.priority_cache);
    txn.state.rules.tables_mut()
}

fn rules_mut_preserving_layers(txn: &mut RulesTxn) -> &mut RulesTables {
    clear_priority_cache(&mut txn.priority_cache);
    txn.state.rules.tables_mut_preserving_layers()
}

// Private ownership only: staged forks share tables that change only when a
// token is created. Serialized shape and typed equality remain the map's own.
mod shared_map {
    use super::*;
    pub(super) fn serialize<K: Serialize, V: Serialize, S: serde::Serializer>(
        value: &Arc<BTreeMap<K, V>>,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        value.as_ref().serialize(serializer)
    }
    pub(super) fn deserialize<'de, K, V, D>(
        deserializer: D,
    ) -> Result<Arc<BTreeMap<K, V>>, D::Error>
    where
        K: Deserialize<'de> + Ord,
        V: Deserialize<'de>,
        D: serde::Deserializer<'de>,
    {
        BTreeMap::deserialize(deserializer).map(Arc::new)
    }
    pub(super) fn is_empty<K, V>(value: &Arc<BTreeMap<K, V>>) -> bool {
        value.is_empty()
    }
}
/// JSON keys cannot encode `ObjectId`: such a map is saved as a list of pairs.
/// Only strictly ascending keys load, so each state has one saved form.
mod object_map {
    use super::*;
    pub(super) fn serialize<V: Serialize, S: serde::Serializer>(
        value: &BTreeMap<ObjectId, V>,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        serializer.collect_seq(value)
    }
    pub(super) fn deserialize<'de, V: Deserialize<'de>, D: serde::Deserializer<'de>>(
        deserializer: D,
    ) -> Result<BTreeMap<ObjectId, V>, D::Error> {
        let rows = Vec::<(ObjectId, V)>::deserialize(deserializer)?;
        if !rows.is_sorted_by(|a, b| a.0 < b.0) {
            return Err(serde::de::Error::custom("object keys out of order"));
        }
        Ok(rows.into_iter().collect())
    }
}
state_layout! {
    rules {
        // Deterministic conservative charge for inputs and potential detailed
        // evidence, even in Off/Compact modes. Replay proves the counter.
        #[serde(default, skip_serializing_if = "stored_history::is_zero_charge")]
        retained_auxiliary_charge: usize,
        revision: u64,
        rule_steps: u64,
        /// How many live tokens this game may have, one of `capacities::ROOMS`.
        /// Only a player raises it (`Game::raise_room`).
        room: u32,
        players: Shared<Vec<Player>>,
        objects: ObjectTable,
        active: Option<PlayerId>,
        turn_owner: PlayerId,
        turn: Shared<TurnState>,
        history: Shared<history_query::HistoryLedger>,
        #[serde(default, skip_serializing_if = "TimestampAllocator::is_initial")]
        timestamps: TimestampAllocator,
        priority: PlayerId,
        passes: SeatList,
        next_stack_id: u32,
        stack: Shared<Vec<StackInstance>>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        frames: Vec<Frame>,
        frame: Frame,
        pending: Option<PendingInput>,
        next_batch_id: u64,
        next_event_sequence: u64,
    }
    cold_rules {
        turn_order: TurnOrder,
        #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
        activation_uses: Shared<BTreeSet<stack_costs::ActivationUse>>,
        #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
        trigger_uses: Shared<BTreeSet<triggers::TriggerUse>>,
        #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
        action_uses: Shared<BTreeSet<triggers::ActionUse>>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        ability_uses: Shared<Vec<ability_uses::AbilityUses>>,
        #[serde(default, skip_serializing_if = "shared_map::is_empty", with = "shared_map")]
        tokens: Arc<BTreeMap<CardId, tokens::TokenIdentity>>,
        /// CR 114: the emblems in the command zone, in creation order.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        emblems: Vec<emblems::Emblem>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        typed_fault: Option<RuleFault>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        match_state: Option<MatchState>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        effects: Shared<Vec<ResolvedEffect>>,
        /// CR 611.2b: "as long as" effects the resolving spell or ability
        /// created whose bound has not yet held. They apply nothing; each
        /// starts the first time its bound holds after an event batch, and
        /// the rest are dropped as the resolution ends.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        pending_effects: Vec<ResolvedEffect>,
        #[serde(default, skip_serializing_if = "triggers::is_zero")]
        next_effect_id: u64,
        #[serde(default, skip_serializing_if = "triggers::is_zero")]
        next_damage_transaction_id: u64,
        /// CR 705: the public record of resolved coin flips, oldest first:
        /// this turn's and the previous turn's. No rule reads it.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        random_outcomes: Vec<random_outcomes::RandomOutcomeRecord>,
        #[serde(default, skip_serializing_if = "triggers::is_zero")]
        next_random_outcome: u64,
        /// CR 701.38a: the public record of votes, oldest first: this
        /// turn's and the previous turn's. A resolving vote reads its own
        /// entry's ballots.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        votes: Vec<votes::VoteRecord>,
        #[serde(default, skip_serializing_if = "triggers::is_zero")]
        next_vote: u64,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        pending_triggers: Vec<PendingTrigger>,
        /// CR 608.2h: the last-known facts of each departed permanent that
        /// pooled trigger mana (CR 106.6, 603.7e) or a convoked spell
        /// (CR 702.51c) names (`last_known`). A row nothing names any more
        /// stays until mana empties (CR 106.4). Sorted by object, one each.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        departed_facts: Vec<ObjectBefore>,
        resolution_triggers: Shared<resolution_triggers::ResolutionTriggerRows>,
        #[serde(default, skip_serializing_if = "triggers::is_zero")]
        next_trigger_id: u64,
        libraries: Shared<BTreeMap<PlayerId, Vec<CardId>>>,
        /// CR 404.1: exact current incarnations, bottom to top for each owner.
        graveyards: Shared<Seats<Vec<ObjectId>>>,
        combat: Vec<Attacker>,
        combat_declared: bool,
        /// CR 508.8: a creature was put onto the battlefield attacking this
        /// combat, so the declare blockers and combat damage steps happen.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        combat_entrants: bool,
        /// CR 508.6, 702.121a: the players attacked directly by declared
        /// attackers this combat, in seat order.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        combat_defenders: Vec<PlayerId>,
        /// CR 609.4, 510.4: both answers last only for this damage step.
        /// Sorted by attacker, one entry each. JSON keys cannot encode ObjectId.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        assign_as_unblocked: Vec<(ObjectId, bool)>,
        #[serde(default, skip_serializing_if = "BTreeMap::is_empty", with = "object_map")]
        damage_choices: BTreeMap<ObjectId, Vec<(ObjectId, Quantity)>>,
        #[serde(default, skip_serializing_if = "BTreeMap::is_empty", with = "object_map")]
        defender_damage_choices: BTreeMap<ObjectId, (DamageRecipient, Quantity)>,
        /// CR510.4/702.7b: incarnation-bound first-step eligibility, retained even
        /// after combat departure. Empty in every historical profile.
        #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
        first_strike_participants: BTreeSet<ObjectId>,
        /// CR509.1g/506.4/511.3: blocking status is independent of the remaining
        /// attacker links and lasts until this creature leaves combat.
        #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
        blocking_creatures: BTreeSet<ObjectId>,
        cleanup_repeat: bool,
        simultaneous_losses: bool,
        losing_players: Vec<PlayerId>,
        #[serde(with = "shared_map")]
        cards: Arc<BTreeMap<CardId, Card>>,
        /// CR 732.1: day or night; none until something makes it either.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        day_night: Option<mtg_contracts::kir::DayNight>,
        /// CR 502.2: whose turn the previous one was, for the untap step.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        previous_turn_owner: Option<PlayerId>,
        cast_uses: Seats<Vec<cast_uses::CastUse>>,
        commanders: Shared<CommanderLedger>,
        #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
        commander_returns: BTreeSet<ObjectId>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        linked_exile: Vec<linked_returns::LinkRow>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        linked_returns: Vec<Vec<linked_returns::LinkRow>>,
        pending_concessions: Vec<PlayerId>,
        /// Invocations a frame is still resolving after their entry left the
        /// stack (CR 608.2m). Keyed by identity; empty between resolutions.
        #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
        detached: BTreeMap<StackId, StackInstance>,
        /// CR 614.6, 615.5: bodies whose event happened in this rule step,
        /// the first to run first. They start as the step ends.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        replacement_bodies: Vec<StackId>,
        /// The running bodies with the work each interrupted, the first
        /// started first.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        interrupted: Vec<replacement::body::BodyLevel>,
    }
    knowledge {
        visibility: Seats<Shared<publish::visibility::Knowledge>>,
    }
    audit {
        external_inputs: Shared<History<ExternalInput>>,
        journal: Shared<History<AcceptedInput>>,
    }
}
