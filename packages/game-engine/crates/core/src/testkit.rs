//! Integration-test harness surface, enabled only by the non-default `testkit`
//! feature. Test-only crates (`crates/core/tests`, `crates/witness`) enable it;
//! production crates never do (`scripts/engine-structure-check.py`). It exposes
//! the engine namespace that in-source tests previously saw through
//! `use super::*`, so scenario and witness binaries build outside `--lib`.
pub use crate::engine::costs::total_cost;
pub use crate::engine::events::{FactKey, independent_footprints};
pub use crate::engine::history_query::HistoryContext;
pub use crate::engine::layers::types::{apply_type_change, change_takes_effect};
pub use crate::engine::match_admission::BANNED_LISTS;
pub use crate::engine::publish::handles::{HYPOTHESIS, HandleId};
pub use crate::engine::search::projection::CopyOrigins;
pub use crate::engine::spell_copy::{
    AnnouncedTarget, freeze_spell_announcement, freeze_target_tuple, valid_target_tuple,
};
pub use crate::engine::state_digest::write_state;
pub use crate::engine::triggers::collect::BlockingChanges;
pub use crate::engine::triggers::{AttackDestination, DeclaredAttacker};
pub use crate::engine::*;

mod board;
pub use board::*;
mod driver;
mod play;
use crate::engine::{
    keywords::KeywordSource, object_facts::DerivedObject, payments::AnnouncementPayment,
    stored_history::StoredPermittedView,
};
pub use crate::{build_id, formats, query};
pub use driver::{
    Driver, JournalCase, assert_recoverable, assert_recoverable_pending, assert_restorable,
    restore_snapshot,
};
pub use mtg_contracts::kir::{Amount, Context, EventPlayerRole, PlayerExpr, Ref, SetExpr, Verb};
pub use mtg_contracts::*;
pub use play::*;

thread_local! {
    static SACRIFICE_REPLACEMENT_SUBJECT: std::cell::Cell<Option<ObjectId>> =
        const { std::cell::Cell::new(None) };
}

/// Inject a quantity replacement request before this activation sacrifice.
/// The CR 616 engine handles the request, including suspend and replay.
pub fn with_sacrifice_replacement<T>(subject: ObjectId, witness: impl FnOnce() -> T) -> T {
    struct RestoreSubject(Option<ObjectId>);
    impl Drop for RestoreSubject {
        fn drop(&mut self) {
            SACRIFICE_REPLACEMENT_SUBJECT.set(self.0);
        }
    }
    let _restore = RestoreSubject(SACRIFICE_REPLACEMENT_SUBJECT.replace(Some(subject)));
    witness()
}

pub(crate) fn sacrifice_replacement_subject(object: ObjectId) -> bool {
    SACRIFICE_REPLACEMENT_SUBJECT.get() == Some(object)
}

/// Facts committed for one seat in the current turn, including facts for
/// seats that have left the game.
pub fn turn_history(
    game: &Game,
    player: usize,
) -> impl Iterator<Item = &history_query::HistoryFact> {
    game.state
        .rules
        .history
        .records
        .iter()
        .filter(move |row| {
            row.turn == game.state.rules.turn.number && usize::from(row.player.0) == player
        })
        .map(|row| &row.fact)
}

/// A definition validated once alongside its exact canonical JSON bytes.
#[derive(Clone)]
pub struct ValidatedDefinition {
    definition: Definition,
    canonical: std::sync::Arc<[u8]>,
}

impl ValidatedDefinition {
    /// Validate `definition` and precompute its canonical JSON bytes once.
    #[track_caller]
    pub fn new(definition: Definition) -> Self {
        definition.validate().expect("valid witness definition");
        let bytes = canonical(&definition)
            .expect("canonical witness definition")
            .into_bytes();
        Self {
            definition,
            canonical: std::sync::Arc::from(bytes),
        }
    }

    pub fn definition(&self) -> &Definition {
        &self.definition
    }

    pub fn into_definition(self) -> Definition {
        self.definition
    }
}

/// A validated, digested catalog shared immutably across test scenarios.
/// Construction validates and hashes once; callers can only read or clone the
/// inner `Catalog`, so one test can never mutate a shared catalog.
#[derive(Clone)]
pub struct PreparedCatalog {
    catalog: std::sync::Arc<Catalog>,
    digest: String,
}

impl PreparedCatalog {
    pub fn new(catalog: Catalog) -> Self {
        catalog.validate().expect("valid witness catalog");
        let digest = digest(&catalog).unwrap();
        Self {
            catalog: std::sync::Arc::new(catalog),
            digest,
        }
    }

    fn from_validated_with_digest(catalog: Catalog, digest: String) -> Self {
        assert!(
            catalog.schema_version == CURRENT_IR_VERSION
                && catalog.rules_edition == RULES_EDITION
                && catalog.rules_sha256 == RULES_SHA256,
            "unsupported IR version or rules snapshot"
        );
        assert!(
            catalog
                .definitions
                .windows(2)
                .all(|w| w[0].oracle_id < w[1].oracle_id),
            "catalog is not canonically ordered"
        );
        Self {
            catalog: std::sync::Arc::new(catalog),
            digest,
        }
    }

    /// Merge already-validated definitions (with their precomputed canonical JSON
    /// bytes) into `FixtureCatalog::Witness` without re-validating or
    /// re-serializing the 58 base definitions.
    pub fn merge_witness_validated(defs: impl IntoIterator<Item = ValidatedDefinition>) -> Self {
        use std::sync::{Arc, OnceLock};
        struct WitnessBase {
            entries: Vec<(Definition, Arc<[u8]>)>,
            suffix: Box<[u8]>,
        }
        static BASE: OnceLock<WitnessBase> = OnceLock::new();
        let base = BASE.get_or_init(|| {
            let cat = FixtureCatalog::Witness.get();
            let entries: Vec<_> = cat
                .definitions
                .iter()
                .map(|d| {
                    (
                        d.clone(),
                        Arc::<[u8]>::from(canonical(d).unwrap().into_bytes()),
                    )
                })
                .collect();
            let suffix = format!(
                "],\"rules_edition\":{},\"rules_sha256\":{},\"schema_version\":{}}}",
                canonical(&cat.rules_edition).unwrap(),
                canonical(&cat.rules_sha256).unwrap(),
                cat.schema_version,
            )
            .into_bytes()
            .into_boxed_slice();
            let mut sink = Sha256Sink::new();
            sink.update(b"{\"definitions\":[");
            for (i, (_, bytes)) in entries.iter().enumerate() {
                if i != 0 {
                    sink.update(b",");
                }
                sink.update(bytes);
            }
            sink.update(&suffix);
            assert_eq!(sink.finalize_hex(), digest(cat).unwrap());
            WitnessBase { entries, suffix }
        });
        let mut entries = base.entries.clone();
        for validated in defs {
            entries.retain(|(existing, _)| existing.oracle_id != validated.definition.oracle_id);
            entries.push((validated.definition, validated.canonical));
        }
        entries.sort_by(|(a, _), (b, _)| a.oracle_id.cmp(&b.oracle_id));
        let mut sink = Sha256Sink::new();
        sink.update(b"{\"definitions\":[");
        for (i, (_, bytes)) in entries.iter().enumerate() {
            if i != 0 {
                sink.update(b",");
            }
            sink.update(bytes);
        }
        sink.update(&base.suffix);
        let template = FixtureCatalog::Witness.get();
        let catalog = Catalog {
            schema_version: template.schema_version,
            rules_edition: template.rules_edition.clone(),
            rules_sha256: template.rules_sha256.clone(),
            definitions: entries.into_iter().map(|(d, _)| d).collect(),
        };
        Self::from_validated_with_digest(catalog, sink.finalize_hex())
    }

    pub fn catalog(&self) -> &Catalog {
        &self.catalog
    }
}

impl From<Catalog> for PreparedCatalog {
    fn from(catalog: Catalog) -> Self {
        Self::new(catalog)
    }
}

/// Construct a private rules witness from validated definitions and an explicit board.
pub fn witness_scenario(catalog: impl Into<PreparedCatalog>, config: ScenarioConfig) -> Prepared {
    let PreparedCatalog {
        catalog,
        digest: catalog_digest,
    } = catalog.into();
    for card in &config.cards {
        assert!(
            catalog.definition_by_oracle_id(&card.oracle_id).is_some(),
            "missing witness definition {}",
            card.oracle_id
        );
    }
    Prepared {
        listings: Default::default(),
        catalog_digest,
        profile_digest: digest(&config).unwrap(),
        catalog,
        config,
        match_source: None,
        stack_limit: None,
    }
}

/// Exercise the same stack-capacity boundary with a small replayable board.
pub fn limit_stack(mut prepared: Prepared, limit: usize) -> Prepared {
    assert!(limit > 0 && limit <= capacities::STACK_LIMIT);
    prepared.stack_limit = Some(limit);
    prepared.profile_digest = digest(&(&prepared.profile_digest, limit)).unwrap();
    prepared
}

/// A copy of `prepared` whose `oracle_id` definition `edit` changes, with
/// its catalog digest recomputed and no admission: reader tests of a saved
/// row that no admitted definition can produce yet (a restored game must
/// carry the copy's `catalog_digest`). Test-only; production never admits
/// a catalog this way.
pub fn unadmitted_definition(
    prepared: &Prepared,
    oracle_id: &str,
    edit: impl FnOnce(&mut Definition),
) -> Prepared {
    let mut prepared = prepared.clone();
    let catalog = std::sync::Arc::make_mut(&mut prepared.catalog);
    edit(
        catalog
            .definitions
            .iter_mut()
            .find(|d| d.oracle_id == oracle_id)
            .unwrap_or_else(|| panic!("missing definition {oracle_id}")),
    );
    prepared.catalog_digest = digest(&*prepared.catalog).unwrap();
    prepared
}

use serde::Serialize;
use std::collections::BTreeMap;

pub fn restored_object(before: &ObjectBefore) -> Object {
    before.restored_object()
}

pub fn with_fixture_entry_allowed<R>(f: impl FnOnce() -> R) -> R {
    crate::engine::battlefield_entry::with_fixture_entry_allowed(f)
}

pub fn projection_timestamps(
    projection: &SampledWorldProjection,
) -> crate::projection::ProjectionTimestamps {
    projection.projection_timestamps()
}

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

/// Crate-private `Game` methods that white-box test binaries call.
pub trait GameTestkit {
    fn action_hand(&self, player: PlayerId) -> Vec<ObjectId>;
    fn actions_request(&self) -> Result<Option<Decision<Rules>>, String>;
    fn advance_internal<const REPORT: bool, const COALESCE: bool>(
        &mut self,
        budget: Budget,
        processed: &mut Vec<InputProcessingFact>,
    ) -> Advance;
    fn allocated_capacity_count(&self) -> usize;
    fn announce_ability(
        &mut self,
        player: PlayerId,
        decision_id: u64,
        object: ObjectId,
        ability: ActivatedAbilityIdentity<ObjectId, crate::EffectKey>,
    ) -> Result<(), String>;
    fn announce_priority_spell(&mut self, player: PlayerId, card: CardId) -> Result<(), String>;

    fn announced_target_legality(&self, entry: &StackInstance) -> Vec<bool>;
    fn apply_departure(&mut self, player: PlayerId) -> Result<(), String>;
    fn apply_occurrence(&mut self, proposed: &ProposedEvent) -> Result<EventFacts, String>;
    fn apply_occurrence_with_prior(
        &mut self,
        proposed: &ProposedEvent,
        before: Option<&PreEventFacts>,
    ) -> Result<EventFacts, String>;
    fn attachment_sbas(&self, occurrences: &mut Vec<ProposedEvent>) -> Result<(), String>;
    fn attachment_legal(&self, source: ObjectId, target: ObjectId) -> Result<bool, String>;
    fn begin_trigger_placement(
        &mut self,
        resume: Frame,
        cleanup: bool,
        changed: bool,
    ) -> Result<bool, String>;
    fn blank_view(&self, viewer: PlayerId) -> Result<PermittedView, String>;
    fn can_block(&self, blocker: ObjectId, attacker: ObjectId) -> bool;
    fn can_pay(&self, player: PlayerId, cost: &ManaCost) -> Result<bool, String>;
    fn capture_trigger_source_handles(
        &mut self,
        object: ObjectId,
    ) -> Result<Vec<publish::StoredObjectHandle>, String>;

    fn casting_cost(&self, card: CardId, caster: PlayerId, from: Zone) -> Result<ManaCost, String>;
    fn check_history_capacity(&mut self) -> Result<(), String>;
    fn check_resolution_condition(
        &mut self,
        stack: &StackInstance,
    ) -> Result<Option<ConditionEvidence>, String>;
    fn check_stack_capacity(&mut self, additional: usize) -> Result<(), String>;
    fn collect_cast_triggers(&mut self, entry: &StackInstance) -> Result<(), String>;
    /// The single writer's actuals for `occurrences` against `before`, and
    /// the history reducer's ledger change from them.
    fn canonical_actuals(
        &self,
        before: &Game,
        cause: &BatchCause,
        occurrences: &[OccurrenceResult],
    ) -> Result<(Vec<Actual>, LedgerDelta), String>;
    fn collect_triggers(
        &mut self,
        cause: &BatchCause,
        before: &Game,
        occurrences: &[OccurrenceResult],
    ) -> Result<(), String>;
    fn color_layer(
        &self,
        object: ObjectId,
    ) -> Result<std::borrow::Cow<'_, Characteristics>, String>;
    fn combat_step(&mut self) -> Result<(), String>;
    fn commit(&mut self, proposed: ProposedEvent, cause: BatchCause) -> Result<EventFacts, String>;
    fn commit_batch(
        &mut self,
        cause: BatchCause,
        group: EventGroup,
    ) -> Result<CommittedBatch, String>;
    fn commit_chosen_aura_entries(
        &mut self,
        entries: &[(ObjectId, Option<ObjectId>)],
    ) -> Result<CommittedBatch, String>;
    fn commit_combat_damage(
        &mut self,
        damage: Vec<DamageOccurrence>,
    ) -> Result<CommittedBatch, String>;
    fn complete_test_mana(&mut self);
    fn control_before(&self) -> Result<Option<Box<ControlBefore>>, String>;
    /// Forge an indefinite resolved control change of `object` to
    /// `player`, timestamped now, with no program behind it: the state no
    /// longer validates, so later steps run unchecked.
    fn force_control_grant(&mut self, object: ObjectId, player: PlayerId) -> EffectId;
    fn controlled_creatures(&self, player: PlayerId) -> Vec<ObjectId>;
    fn copiable_definition(
        &self,
        object: impl std::borrow::Borrow<ObjectId>,
    ) -> Result<&Definition, String>;
    fn cost_lock_charge(&self) -> usize;
    fn creature_or_planeswalker(&self, id: ObjectId) -> bool;
    fn creatures(&self, player: PlayerId, attacking: bool) -> Vec<ObjectId>;
    fn current(&self, id: ObjectId) -> Result<&Object, String>;
    fn current_keywords(&self, object: ObjectId) -> Vec<KeywordAbility>;
    /// CR 101.2: the actions `player` cannot take now.
    fn player_restrictions(&self, player: PlayerId) -> Vec<mtg_contracts::kir::PlayerAction>;
    /// Each mana ability statics grant `object`, by its grant (CR 113.10a).
    fn granted_mana_abilities(
        &self,
        object: ObjectId,
    ) -> Vec<(
        crate::GrantedAbilityId<ObjectId, crate::EffectKey>,
        ManaAbility,
    )>;
    /// Each activated ability statics grant `object`, by its grant.
    fn granted_activated_abilities(
        &self,
        object: ObjectId,
    ) -> Vec<crate::GrantedAbilityId<ObjectId, crate::EffectKey>>;

    fn damage_limit(&self) -> usize;
    fn pending_damage(&self) -> Result<&DamageGroup, String>;
    fn commit_prepared_damage(&mut self) -> Result<CommittedBatch, String>;
    fn definition(&self, card: CardId) -> Result<&Definition, String>;
    fn derived_characteristics(&self, object: ObjectId) -> Result<Characteristics, String>;
    fn derived_controllers(&self) -> Result<BTreeMap<ObjectId, PlayerId>, String>;
    fn effect_decision_context(
        &self,
        viewer: PlayerId,
        effect: &EffectKey,
    ) -> Option<DecisionContext>;
    fn effect_handle(&self, viewer: PlayerId, key: &EffectKey) -> Result<EffectHandle, String>;
    fn effect_limit(&self) -> usize;
    fn eligible_players(&self, domain: TargetDomain, controller: PlayerId) -> Vec<PlayerId>;
    fn eligible_stack_targets_for(
        &self,
        spec: &TargetSpec,
        controller: PlayerId,
        exclude: Option<StackId>,
    ) -> Vec<StackId>;
    fn enter_turn_step(&mut self) -> Result<(), String>;
    fn entity_legal(&self, target: TargetEntity) -> bool;

    fn event_group_limit(&self) -> usize;
    fn execute_kernel_instruction(
        &mut self,
        frame: Resolving,
        instruction: Instruction,
    ) -> Result<(), String>;
    fn finish_committed_player_losses(&mut self, batch: &CommittedBatch) -> Result<bool, String>;
    fn trigger_payload_charge(&self) -> usize;
    fn graveyard_target_legal(
        &self,
        object: &Object,
        player: PlayerId,
        domain: TargetDomain,
    ) -> bool;
    fn stored_handle_for(
        &self,
        viewer: PlayerId,
        id: ObjectId,
    ) -> Result<publish::StoredObjectHandle, String>;
    fn handle_for(&self, viewer: PlayerId, id: ObjectId) -> Result<ObjectHandle, String>;
    fn has_keyword<'a>(
        &self,
        object: impl Into<KeywordSource<'a>>,
        keyword: KeywordAbility,
    ) -> bool;
    fn has_land_play_allowance(&self, player: PlayerId) -> bool;
    fn has_restriction(&self, object: ObjectId, restriction: CreatureRestriction) -> bool;
    fn has_target_domain(
        &self,
        program: &SpellProgram,
        player: PlayerId,
        source: &Characteristics,
    ) -> bool;
    fn history_charge(&self) -> usize;
    fn initial_query_task(&self, query: &Query) -> Result<Task, QueryRejection>;
    fn is_battlefield_creature(&self, id: ObjectId) -> bool;
    fn is_live(&self, player: PlayerId) -> bool;
    fn is_spell_copy(&self, entry: &StackInstance) -> bool;
    fn known_library_positions(
        &self,
        viewer: PlayerId,
    ) -> Result<Vec<KnownLibraryPosition>, String>;
    fn lethal_requirement(&self, source: ObjectId, blocker: ObjectId) -> Result<Quantity, String>;
    fn library_prefix(&self, player: PlayerId, amount: &Quantity) -> Result<Vec<ObjectId>, String>;
    fn live_effect_keys(&self) -> Vec<EffectKey>;
    fn main_phase_action(&self, player: PlayerId) -> bool;
    fn mana_ability_used(&self, source: ObjectId) -> bool;
    fn mana_continuation_charge(&self) -> usize;
    fn matches_permanent_filter(
        &self,
        object: ObjectId,
        controller: PlayerId,
        f: &PermanentFilter,
    ) -> bool;

    fn mixed_mana_choices(
        &self,
        player: PlayerId,
        source: ObjectId,
    ) -> Result<Vec<ManaAbilityIdentity<ObjectId, crate::EffectKey>>, String>;
    fn move_object(&mut self, object: ObjectId, destination: Zone) -> Result<MoveOutcome, String>;
    fn move_object_for(
        &mut self,
        object: ObjectId,
        destination: Zone,
        cause: BatchCause,
    ) -> Result<MoveOutcome, String>;
    fn next_turn_state(&self) -> Result<(TurnState, PlayerId), String>;
    fn object_before(&self, object: ObjectId) -> Result<ObjectBefore, String>;
    fn object_facts<'a>(&'a self, object: &'a Object) -> DerivedObject<'a>;
    fn object_target_legal(&self, entry: &StackInstance, slot: usize, object: ObjectId) -> bool;
    fn observation_work_units(&self, viewer: PlayerId) -> Result<u64, String>;
    fn offer_commander_sba(&mut self, resume: Frame) -> Result<bool, String>;
    fn pay_announcement_costs(&mut self, cast: &Casting) -> Result<AnnouncementPayment, String>;
    fn payment_pool(
        &self,
        player: PlayerId,
        cost: &ManaCost,
    ) -> Result<BTreeMap<Color, Quantity>, payments::PaymentError>;
    fn permanent_target_legal(
        &self,
        object: ObjectId,
        controller: PlayerId,
        spec: &TargetSpec,
    ) -> bool;
    fn permitted_decision_context(
        &self,
        viewer: PlayerId,
        request: Option<&Decision<Viewer>>,
    ) -> Result<Option<DecisionContext>, QueryRejection>;
    fn phase_in_for_next_untap(
        &mut self,
        previous_owner: PlayerId,
    ) -> Result<Vec<ObjectId>, String>;
    fn phase_out_permanents(&mut self, objects: &[ObjectId]) -> Result<CommittedBatch, String>;
    fn player_entity(
        &self,
        viewer: PlayerId,
        target: TargetEntity,
    ) -> Result<PlayerTargetEntity, String>;
    fn player_graveyard_card(&self, object: &Object, player: PlayerId) -> bool;
    fn preflight_trigger_emission(&mut self, additional: usize) -> Result<(), String>;
    fn prepare_combat_damage(&mut self, damage: Vec<DamageOccurrence>) -> Result<(), String>;
    fn program(&self) -> Result<&SpellProgram, String>;
    fn program_for<'a>(&'a self, stack: &'a StackInstance) -> Result<&'a SpellProgram, String>;
    fn prospective_characteristics(
        &self,
        object: ObjectId,
        controller: PlayerId,
    ) -> Result<Characteristics, String>;
    fn protected_from(&self, target: ObjectId, source: &Characteristics) -> bool;
    fn query_work_units(&self, query: &Query) -> Result<u64, String>;
    fn read_snapshot(prepared: Prepared, json: &str) -> Result<(Game, String), String>;
    fn read_snapshot_from_reader<R: std::io::Read + std::io::Seek>(
        prepared: Prepared,
        source: &mut R,
    ) -> Result<(Game, String), String>;
    fn reconcile_controllers(&mut self) -> Result<(), String>;
    fn refresh_effect_handles(&mut self) -> Result<Vec<EffectKey>, String>;
    fn refresh_visibility(&mut self) -> Result<(), String>;
    fn replay_to(
        prepared: Prepared,
        journal: &ReplayJournal,
        boundary: Option<u64>,
        mode: TraceMode,
    ) -> Result<Game, String>;
    fn resolve_damage_effect_pair(
        &self,
        viewer: PlayerId,
        effect: &EffectHandle,
        damage: &DamageHandle,
    ) -> Result<(EffectKey, DamageId), String>;

    fn resolve_handle(&self, viewer: PlayerId, handle: &ObjectHandle) -> Result<ObjectId, String>;

    fn resolve_trigger_handle(
        &self,
        viewer: PlayerId,
        handle: &TriggerHandle,
    ) -> Result<TriggerId, String>;

    fn retain_source_facts(&mut self, fact: &ObjectBefore, departs: bool);
    fn retain_source_lki(&mut self, object: ObjectId, departs: bool) -> Result<(), String>;
    fn sacrifice_candidates(&self, player: PlayerId, filter: &kir::Pred) -> Vec<ObjectId>;

    fn selected_payment_pool(
        &self,
        player: PlayerId,
        cost: &ManaCost,
        spending: &BTreeMap<Color, Quantity>,
    ) -> Result<BTreeMap<Color, Quantity>, String>;

    fn source_facts(&self, entry: &StackInstance) -> Result<ObjectBefore, String>;
    fn stabilization_wave_with_legends(
        &mut self,
        resume: Frame,
        cleanup: bool,
        changed: bool,
        kept: Option<Vec<ObjectId>>,
    ) -> Result<(), String>;
    fn stabilize(&mut self) -> Result<(), String>;
    fn stack_handle_for(&self, viewer: PlayerId, id: StackId) -> Result<StackHandle, String>;
    fn stack_limit(&self) -> usize;
    fn stack_mana_value(&self, entry: &StackInstance) -> Result<Quantity, String>;
    fn start_work(&self, query: Query) -> Result<Work, QueryRejection>;
    fn step(&mut self) -> Result<(), String>;
    fn targetable_by(&self, object: ObjectId, controller: PlayerId) -> bool;

    fn targeting_characteristics<'a>(
        &'a self,
        entry: &'a StackInstance,
    ) -> Result<std::borrow::Cow<'a, Characteristics>, String>;
    fn token_capacity(&self) -> u32;
    fn top(&self) -> Result<&StackInstance, String>;
    fn transition_turn_step(&mut self) -> Result<(), String>;
    fn trigger_order_ids(&self) -> Vec<TriggerId>;
    fn update_library_position_memory(&mut self, event: &ProposedEvent, actual: &EventFacts);
    fn validate_actions_state(&self) -> Result<(), String>;
    fn validate_activation(
        &self,
        player: PlayerId,
        object: ObjectId,
        ability: ActivatedAbilityIdentity<ObjectId, crate::EffectKey>,
    ) -> Result<(), String>;
    fn validate_attachment_state(&self) -> Result<(), String>;
    fn validate_cast_permission(&self, player: PlayerId) -> Result<(), String>;
    fn validate_characteristic_identity(
        &self,
        source: ObjectId,
        c: &Characteristics,
    ) -> Result<(), String>;
    fn validate_condition_cache(&self, frame: &Resolving) -> Result<(), String>;
    fn validate_control_state(&self) -> Result<(), String>;
    fn validate_cost_lock(&self, entry: &StackInstance) -> Result<(), String>;
    fn validate_damage_group(&self, tx: &DamageGroup) -> Result<(), String>;
    fn validate_effect_state(&self) -> Result<(), String>;
    fn validate_land_play(&self, player: PlayerId, card: CardId) -> Result<(), String>;
    fn validate_mana_activation(&self, player: PlayerId, object: ObjectId) -> Result<(), String>;
    fn validate_nested_mana_frame(&self, frame: &Frame) -> Result<(), String>;
    fn validate_permanent_mana_activation(
        &self,
        player: PlayerId,
        source: ObjectId,
    ) -> Result<(), String>;
    fn validate_player_token(&self, viewer: PlayerId, token: &DecisionToken) -> Result<(), String>;
    fn validate_resolution_payment(
        &self,
        frame: &Resolving,
        payment: &ResolutionPayment,
    ) -> Result<(), String>;
    fn validate_resolving(&self, frame: &Resolving) -> Result<(), String>;
    fn validate_state(&self) -> Result<(), String>;
    fn validate_tokens_state(&self) -> Result<(), String>;
    fn validate_trigger_entry(&self, entry: &StackInstance) -> Result<Option<TriggerId>, String>;
    fn validate_trigger_state(&self) -> Result<(), String>;

    fn visible_effect(&self, viewer: PlayerId, key: &EffectKey) -> Result<VisibleEffect, String>;
    fn visible_effects(&self, viewer: PlayerId) -> Result<Vec<VisibleEffect>, String>;
    fn visible_object(
        &self,
        viewer: PlayerId,
        object: &Object,
    ) -> Result<Option<VisibleObject>, String>;
    fn visible_pending_trigger(
        &self,
        viewer: PlayerId,
        id: TriggerId,
    ) -> Result<VisiblePendingTrigger, String>;
    fn visible_player(&self, player: PlayerId) -> Result<VisiblePlayer, String>;
    fn pick_route(&self) -> Option<decision_context::PickRoute<'_>>;
    fn visible_stack(&self, viewer: PlayerId, index: usize) -> Result<VisibleStackEntry, String>;
    fn instruction_cause(&self, frame: &Resolving, source_block: u32)
    -> Result<BatchCause, String>;
    fn entry(&self, id: StackId) -> Result<&StackInstance, String>;
    fn unstack(&mut self, index: usize) -> Result<StackId, String>;
    fn release_detached(&mut self);
}
impl GameTestkit for Game {
    fn pick_route(&self) -> Option<decision_context::PickRoute<'_>> {
        RulesTxn::pick_route(self, &self.next_test_decision().reason)
    }
    fn action_hand(&self, player: PlayerId) -> Vec<ObjectId> {
        RulesTxn::action_hand(self, player)
    }
    fn actions_request(&self) -> Result<Option<Decision<Rules>>, String> {
        RulesTxn::actions_request(self)
    }
    fn advance_internal<const REPORT: bool, const COALESCE: bool>(
        &mut self,
        budget: Budget,
        processed: &mut Vec<InputProcessingFact>,
    ) -> Advance {
        Game::advance_internal::<REPORT, COALESCE>(self, budget, processed)
    }
    fn allocated_capacity_count(&self) -> usize {
        RulesTxn::allocated_capacity_count(self)
    }
    fn announce_ability(
        &mut self,
        player: PlayerId,
        decision_id: u64,
        object: ObjectId,
        ability: ActivatedAbilityIdentity<ObjectId, crate::EffectKey>,
    ) -> Result<(), String> {
        RulesTxn::announce_ability(self, player, decision_id, object, ability)
    }
    fn announce_priority_spell(&mut self, player: PlayerId, card: CardId) -> Result<(), String> {
        RulesTxn::announce_priority_spell(self, player, card, CardFace::Front)
    }

    fn announced_target_legality(&self, entry: &StackInstance) -> Vec<bool> {
        RulesTxn::announced_target_legality(self, entry).unwrap()
    }
    fn apply_departure(&mut self, player: PlayerId) -> Result<(), String> {
        RulesTxn::apply_departure(self, player)
    }
    fn apply_occurrence(&mut self, proposed: &ProposedEvent) -> Result<EventFacts, String> {
        RulesTxn::apply_occurrence(self, proposed)
    }
    fn apply_occurrence_with_prior(
        &mut self,
        proposed: &ProposedEvent,
        before: Option<&PreEventFacts>,
    ) -> Result<EventFacts, String> {
        RulesTxn::apply_occurrence_with_prior(self, proposed, before)
    }
    fn attachment_sbas(&self, occurrences: &mut Vec<ProposedEvent>) -> Result<(), String> {
        RulesTxn::attachment_sbas(self, occurrences)
    }
    fn attachment_legal(&self, source: ObjectId, target: ObjectId) -> Result<bool, String> {
        RulesTxn::attachment_legal(self, source, target)
    }
    fn begin_trigger_placement(
        &mut self,
        resume: Frame,
        cleanup: bool,
        changed: bool,
    ) -> Result<bool, String> {
        RulesTxn::begin_trigger_placement(self, resume, cleanup, changed)
    }
    fn blank_view(&self, viewer: PlayerId) -> Result<PermittedView, String> {
        RulesTxn::blank_view(self, viewer)
    }
    fn can_block(&self, blocker: ObjectId, attacker: ObjectId) -> bool {
        let live = self.combat_rules(None, combat::Asked::Declaration).unwrap();
        let ruled = |object| combat::Ruled::read(self, &live, object).unwrap();
        RulesTxn::can_block(self, &ruled(blocker), &ruled(attacker)).unwrap()
    }
    fn can_pay(&self, player: PlayerId, cost: &ManaCost) -> Result<bool, String> {
        RulesTxn::can_pay(self, player, cost)
    }
    fn capture_trigger_source_handles(
        &mut self,
        object: ObjectId,
    ) -> Result<Vec<publish::StoredObjectHandle>, String> {
        RulesTxn::capture_trigger_source_handles(self, object)
    }

    fn casting_cost(&self, card: CardId, caster: PlayerId, from: Zone) -> Result<ManaCost, String> {
        RulesTxn::casting_cost(
            self,
            self.object_id(card).ok_or("missing spell object")?,
            caster,
            from,
            None,
            &mtg_contracts::kir::PlayCost::Printed,
            None,
        )
    }
    fn check_history_capacity(&mut self) -> Result<(), String> {
        Ok(RulesTxn::check_history_capacity(self)?)
    }
    fn check_resolution_condition(
        &mut self,
        stack: &StackInstance,
    ) -> Result<Option<ConditionEvidence>, String> {
        RulesTxn::check_resolution_condition(self, stack)
    }
    fn check_stack_capacity(&mut self, additional: usize) -> Result<(), String> {
        RulesTxn::check_stack_capacity(self, additional)
    }
    fn collect_cast_triggers(&mut self, entry: &StackInstance) -> Result<(), String> {
        RulesTxn::collect_cast_triggers(self, entry)
    }
    fn canonical_actuals(
        &self,
        before: &Game,
        cause: &BatchCause,
        occurrences: &[OccurrenceResult],
    ) -> Result<(Vec<Actual>, LedgerDelta), String> {
        let mut actuals = vec![];
        for occurrence in occurrences {
            actuals.extend(self.occurrence_actuals(before, cause, None, occurrence)?);
        }
        // The commit read a resolving spell from its detached entry, which
        // the finished step released; the pre-step fork still holds it.
        let mut view = self.fork();
        if let BatchCause::SpellCompletion { stack_id, .. } = cause
            && let Some(entry) = before.state.rules.stack.iter().find(|e| e.id == *stack_id)
        {
            view.state.rules.detached.insert(*stack_id, entry.clone());
        }
        let delta = view.reduce_history(&actuals)?;
        Ok((actuals, delta))
    }
    fn collect_triggers(
        &mut self,
        cause: &BatchCause,
        before: &Game,
        occurrences: &[OccurrenceResult],
    ) -> Result<(), String> {
        let actuals = occurrences
            .iter()
            .map(|o| self.occurrence_actuals(before, cause, None, o))
            .collect::<Result<Vec<_>, _>>()?;
        RulesTxn::collect_triggers(self, before, occurrences, &actuals, &[])
    }
    fn color_layer(
        &self,
        object: ObjectId,
    ) -> Result<std::borrow::Cow<'_, Characteristics>, String> {
        RulesTxn::color_layer(self, object)
    }
    fn combat_step(&mut self) -> Result<(), String> {
        let frame = RulesTxn::working_frame(self);
        RulesTxn::combat_step(self, frame)
    }
    fn commit(&mut self, proposed: ProposedEvent, cause: BatchCause) -> Result<EventFacts, String> {
        RulesTxn::commit(self, proposed, cause)
    }
    fn commit_batch(
        &mut self,
        cause: BatchCause,
        group: EventGroup,
    ) -> Result<CommittedBatch, String> {
        RulesTxn::commit_batch(self, cause, group)
    }
    fn commit_chosen_aura_entries(
        &mut self,
        entries: &[(ObjectId, Option<ObjectId>)],
    ) -> Result<CommittedBatch, String> {
        RulesTxn::commit_entry_group(
            self,
            BatchCause::Fixture,
            Some(PlayerId(0)),
            &entries
                .iter()
                .map(|(aura, host)| (*aura, host.map(AttachmentHost::Object)))
                .collect::<Vec<_>>(),
            (false, None),
            &[],
            None,
            &[],
            &[],
            vec![],
        )
    }
    /// Private assignment fixture. Commit through the same transaction as
    /// combat, then return to the caller's frame for the remaining assertions.
    fn commit_combat_damage(
        &mut self,
        damage: Vec<DamageOccurrence>,
    ) -> Result<CommittedBatch, String> {
        let mut staged = self.fork();
        if let Err(error) = staged.prepare_combat_damage(damage) {
            self.state.rules.typed_fault = staged.state.rules.typed_fault.clone();
            return Err(error);
        }
        let result = match staged.commit_prepared_damage() {
            Ok(result) => result,
            Err(error) => {
                self.state.rules.typed_fault = staged.state.rules.typed_fault.clone();
                return Err(error);
            }
        };
        let resume = self.state.rules.frame.clone();
        self.state = staged.state.clone();
        self.state.rules.frame = resume;
        self.trace = staged.trace.clone();
        self.stream_buffer.append(&mut staged.stream_buffer);
        self.state_token = staged.state_token;
        Ok(result)
    }
    fn complete_test_mana(&mut self) {
        Game::complete_test_mana(self)
    }
    fn control_before(&self) -> Result<Option<Box<ControlBefore>>, String> {
        RulesTxn::control_before(self)
    }
    fn force_control_grant(&mut self, object: ObjectId, player: PlayerId) -> EffectId {
        let id = EffectId(self.state.rules.next_effect_id);
        self.state.rules.next_effect_id += 1;
        let timestamp = self.state.rules.timestamps.test_allocate();
        let turn = self.state.rules.turn.number;
        let source_handles = RulesTxn::capture_trigger_source_handles(self, object).unwrap();
        let source_key = self.values_key(object).unwrap();
        self.state.rules.effects.push(ResolvedEffect {
            target_handles: source_handles.clone(),
            id,
            timestamp,
            origin: EffectOrigin {
                activated_ability: None,
                granted: None,
                source_key,
                face: None,
                stack_id: StackId(0),
                source: object,
                controller: player,
                source_handles,
                cursor: 0,
                path: Vec::new(),
                source_block: 0,
                source_facts: None,
            },
            duration: EffectDuration {
                until: mtg_contracts::kir::Until::Indefinite,
                turn,
            },
            kind: ResolvedEffectKind::Continuous {
                targets: vec![object],
                changes: vec![ResolvedChange::Controller { player }],
                announced_x: None,
            },
        });
        id
    }
    fn controlled_creatures(&self, player: PlayerId) -> Vec<ObjectId> {
        RulesTxn::controlled_creatures(self, player).unwrap()
    }
    fn copiable_definition(
        &self,
        object: impl std::borrow::Borrow<ObjectId>,
    ) -> Result<&Definition, String> {
        RulesTxn::copiable_definition(self, object)
    }
    fn cost_lock_charge(&self) -> usize {
        RulesTxn::cost_lock_charge(self)
    }
    fn creature_or_planeswalker(&self, id: ObjectId) -> bool {
        RulesTxn::creature_or_planeswalker(self, id).unwrap()
    }
    fn creatures(&self, player: PlayerId, attacking: bool) -> Vec<ObjectId> {
        RulesTxn::creatures(self, player, attacking).unwrap()
    }
    fn current(&self, id: ObjectId) -> Result<&Object, String> {
        Ok(RulesTxn::current(self, id)?)
    }
    fn current_keywords(&self, object: ObjectId) -> Vec<KeywordAbility> {
        RulesTxn::current_keywords(self, object).unwrap()
    }
    fn player_restrictions(&self, player: PlayerId) -> Vec<mtg_contracts::kir::PlayerAction> {
        RulesTxn::player_restrictions_with_sources(self, player, None).unwrap()
    }
    fn granted_mana_abilities(
        &self,
        object: ObjectId,
    ) -> Vec<(
        crate::GrantedAbilityId<ObjectId, crate::EffectKey>,
        ManaAbility,
    )> {
        RulesTxn::granted_mana_abilities(self, object)
            .unwrap()
            .into_iter()
            .map(|(key, a)| (key, a.clone()))
            .collect()
    }
    fn granted_activated_abilities(
        &self,
        object: ObjectId,
    ) -> Vec<crate::GrantedAbilityId<ObjectId, crate::EffectKey>> {
        RulesTxn::granted_activated_abilities(self, object)
            .unwrap()
            .into_iter()
            .map(|(key, _)| key)
            .collect()
    }

    fn damage_limit(&self) -> usize {
        RulesTxn::damage_limit(self)
    }
    fn pending_damage(&self) -> Result<&DamageGroup, String> {
        RulesTxn::pending_damage(self)
    }
    fn commit_prepared_damage(&mut self) -> Result<CommittedBatch, String> {
        let Frame::SettleBatch { batch } = self.state.rules.frame.clone() else {
            return Err("missing damage batch".into());
        };
        batch.commit_damage_fixture(self)
    }
    fn definition(&self, card: CardId) -> Result<&Definition, String> {
        RulesTxn::physical_definition(self, card)
    }
    fn derived_characteristics(&self, object: ObjectId) -> Result<Characteristics, String> {
        RulesTxn::derived_characteristics(self, object)
    }
    fn derived_controllers(&self) -> Result<BTreeMap<ObjectId, PlayerId>, String> {
        RulesTxn::derived_controllers(self)
    }
    fn effect_decision_context(
        &self,
        viewer: PlayerId,
        effect: &EffectKey,
    ) -> Option<DecisionContext> {
        RulesTxn::effect_decision_context(self, viewer, effect)
    }
    fn effect_handle(&self, viewer: PlayerId, key: &EffectKey) -> Result<EffectHandle, String> {
        RulesTxn::effect_handle(self, viewer, key)
    }
    fn effect_limit(&self) -> usize {
        RulesTxn::effect_limit(self)
    }
    fn eligible_players(&self, domain: TargetDomain, controller: PlayerId) -> Vec<PlayerId> {
        RulesTxn::eligible_players(self, &domain, controller).unwrap()
    }
    fn eligible_stack_targets_for(
        &self,
        spec: &TargetSpec,
        controller: PlayerId,
        exclude: Option<StackId>,
    ) -> Vec<StackId> {
        RulesTxn::eligible_stack_targets_for(self, spec, controller, exclude)
    }
    fn enter_turn_step(&mut self) -> Result<(), String> {
        RulesTxn::enter_turn_step(self)
    }
    fn entity_legal(&self, target: TargetEntity) -> bool {
        RulesTxn::entity_legal(self, target).unwrap()
    }

    fn event_group_limit(&self) -> usize {
        RulesTxn::event_group_limit(self)
    }
    fn execute_kernel_instruction(
        &mut self,
        frame: Resolving,
        instruction: Instruction,
    ) -> Result<(), String> {
        let Instruction::Kernel { node, source_block } = instruction;
        RulesTxn::execute_kernel(self, frame, node, source_block)
    }
    fn finish_committed_player_losses(&mut self, batch: &CommittedBatch) -> Result<bool, String> {
        RulesTxn::finish_committed_player_losses(self, batch)
    }
    fn trigger_payload_charge(&self) -> usize {
        RulesTxn::trigger_payload_charge(self)
    }
    fn graveyard_target_legal(
        &self,
        object: &Object,
        player: PlayerId,
        domain: TargetDomain,
    ) -> bool {
        RulesTxn::graveyard_target_legal(self, object, player, &domain)
    }
    fn stored_handle_for(
        &self,
        viewer: PlayerId,
        id: ObjectId,
    ) -> Result<publish::StoredObjectHandle, String> {
        self.object_handle_id(viewer, id).cloned()
    }
    fn handle_for(&self, viewer: PlayerId, id: ObjectId) -> Result<ObjectHandle, String> {
        RulesTxn::handle_for(self, viewer, id)
    }
    fn has_keyword<'a>(
        &self,
        object: impl Into<KeywordSource<'a>>,
        keyword: KeywordAbility,
    ) -> bool {
        RulesTxn::has_keyword(self, object, keyword).unwrap()
    }
    fn has_land_play_allowance(&self, player: PlayerId) -> bool {
        RulesTxn::has_land_play_allowance(self, player).unwrap()
    }
    fn has_restriction(&self, object: ObjectId, restriction: CreatureRestriction) -> bool {
        let restrictions = self.creature_restrictions(object, None).unwrap();
        restrictions.contains(&restriction)
    }
    fn has_target_domain(
        &self,
        program: &SpellProgram,
        player: PlayerId,
        source: &Characteristics,
    ) -> bool {
        RulesTxn::has_target_domain(self, program, player, source, None, None).unwrap()
    }
    fn history_charge(&self) -> usize {
        RulesTxn::history_charge(self).expect("valid fixture continuation")
    }
    fn initial_query_task(&self, query: &Query) -> Result<Task, QueryRejection> {
        RulesTxn::initial_query_task(self, query)
    }
    fn is_battlefield_creature(&self, id: ObjectId) -> bool {
        RulesTxn::is_battlefield_creature(self, id).unwrap()
    }
    fn is_live(&self, player: PlayerId) -> bool {
        RulesTxn::is_live(self, player)
    }
    fn is_spell_copy(&self, entry: &StackInstance) -> bool {
        RulesTxn::is_spell_copy(self, entry)
    }
    fn known_library_positions(
        &self,
        viewer: PlayerId,
    ) -> Result<Vec<KnownLibraryPosition>, String> {
        RulesTxn::known_library_positions(self, viewer)
    }
    fn lethal_requirement(&self, source: ObjectId, blocker: ObjectId) -> Result<Quantity, String> {
        RulesTxn::lethal_requirement(self, source, blocker)
    }
    fn library_prefix(&self, player: PlayerId, amount: &Quantity) -> Result<Vec<ObjectId>, String> {
        RulesTxn::library_prefix(self, player, amount)
    }
    fn live_effect_keys(&self) -> Vec<EffectKey> {
        RulesTxn::live_effect_keys(self)
    }
    fn main_phase_action(&self, player: PlayerId) -> bool {
        RulesTxn::main_phase_action(self, player)
    }
    fn mana_ability_used(&self, source: ObjectId) -> bool {
        RulesTxn::mana_ability_used(self, source)
    }
    fn mana_continuation_charge(&self) -> usize {
        RulesTxn::mana_continuation_charge(self).expect("valid fixture continuation")
    }
    fn matches_permanent_filter(
        &self,
        object: ObjectId,
        controller: PlayerId,
        f: &PermanentFilter,
    ) -> bool {
        self.current(object).is_ok_and(|current| {
            crate::query::matches_permanent_filter(&self.object_facts(current), controller, f)
                .is_yes()
        })
    }

    fn mixed_mana_choices(
        &self,
        player: PlayerId,
        source: ObjectId,
    ) -> Result<Vec<ManaAbilityIdentity<ObjectId, crate::EffectKey>>, String> {
        RulesTxn::mixed_mana_choices(self, player, source)
    }
    fn move_object(&mut self, object: ObjectId, destination: Zone) -> Result<MoveOutcome, String> {
        RulesTxn::move_object(self, object, destination)
    }
    fn move_object_for(
        &mut self,
        object: ObjectId,
        destination: Zone,
        cause: BatchCause,
    ) -> Result<MoveOutcome, String> {
        RulesTxn::move_object_for(self, object, destination, cause)
    }
    fn next_turn_state(&self) -> Result<(TurnState, PlayerId), String> {
        RulesTxn::next_turn_state(self)
    }
    fn object_before(&self, object: ObjectId) -> Result<ObjectBefore, String> {
        RulesTxn::object_before(self, object)
    }
    fn object_facts<'a>(&'a self, object: &'a Object) -> DerivedObject<'a> {
        RulesTxn::object_facts(self, object)
    }
    fn object_target_legal(&self, entry: &StackInstance, slot: usize, object: ObjectId) -> bool {
        RulesTxn::object_target_legal(self, entry, slot, object).unwrap()
    }
    fn observation_work_units(&self, viewer: PlayerId) -> Result<u64, String> {
        RulesTxn::observation_work_units(self, viewer)
    }
    fn offer_commander_sba(&mut self, resume: Frame) -> Result<bool, String> {
        RulesTxn::offer_commander_sba(self, resume)
    }
    fn pay_announcement_costs(&mut self, cast: &Casting) -> Result<AnnouncementPayment, String> {
        RulesTxn::pay_announcement_costs(self, cast, &Default::default())
    }
    fn payment_pool(
        &self,
        player: PlayerId,
        cost: &ManaCost,
    ) -> Result<BTreeMap<Color, Quantity>, payments::PaymentError> {
        RulesTxn::payment_pool(self, player, cost)
    }
    fn permanent_target_legal(
        &self,
        object: ObjectId,
        controller: PlayerId,
        spec: &TargetSpec,
    ) -> bool {
        RulesTxn::permanent_target_legal(
            self,
            object,
            controller,
            None,
            spec,
            crate::engine::removal::TargetBinding::default(),
        )
        .unwrap()
    }
    fn permitted_decision_context(
        &self,
        viewer: PlayerId,
        request: Option<&Decision<Viewer>>,
    ) -> Result<Option<DecisionContext>, QueryRejection> {
        RulesTxn::permitted_decision_context(self, viewer, request)
    }
    fn phase_in_for_next_untap(
        &mut self,
        previous_owner: PlayerId,
    ) -> Result<Vec<ObjectId>, String> {
        RulesTxn::phase_in_for_next_untap(self, previous_owner)
    }
    fn phase_out_permanents(&mut self, objects: &[ObjectId]) -> Result<CommittedBatch, String> {
        RulesTxn::phase_out_permanents(self, objects)
    }
    fn player_entity(
        &self,
        viewer: PlayerId,
        target: TargetEntity,
    ) -> Result<PlayerTargetEntity, String> {
        RulesTxn::player_entity(self, viewer, target)
    }
    fn player_graveyard_card(&self, object: &Object, player: PlayerId) -> bool {
        RulesTxn::player_graveyard_card(self, object, player)
    }
    fn preflight_trigger_emission(&mut self, additional: usize) -> Result<(), String> {
        RulesTxn::preflight_trigger_emission(self, additional)
    }
    fn prepare_combat_damage(&mut self, damage: Vec<DamageOccurrence>) -> Result<(), String> {
        RulesTxn::prepare_combat_damage(self, damage)
    }
    fn program(&self) -> Result<&SpellProgram, String> {
        Ok(RulesTxn::program(self)?)
    }
    fn program_for<'a>(&'a self, stack: &'a StackInstance) -> Result<&'a SpellProgram, String> {
        Ok(RulesTxn::program_for(self, stack)?)
    }
    fn prospective_characteristics(
        &self,
        object: ObjectId,
        controller: PlayerId,
    ) -> Result<Characteristics, String> {
        RulesTxn::prospective_characteristics(self, object, controller)
    }
    fn protected_from(&self, target: ObjectId, source: &Characteristics) -> bool {
        RulesTxn::protected_from(self, target, source).unwrap()
    }
    fn query_work_units(&self, query: &Query) -> Result<u64, String> {
        RulesTxn::query_work_units(self, query)
    }
    fn read_snapshot(prepared: Prepared, json: &str) -> Result<(Game, String), String> {
        Game::read_snapshot(prepared, json)
    }
    fn read_snapshot_from_reader<R: std::io::Read + std::io::Seek>(
        prepared: Prepared,
        source: &mut R,
    ) -> Result<(Game, String), String> {
        Game::read_snapshot_from_reader(prepared, source)
    }
    fn reconcile_controllers(&mut self) -> Result<(), String> {
        RulesTxn::reconcile_controllers(self)
    }
    fn refresh_effect_handles(&mut self) -> Result<Vec<EffectKey>, String> {
        RulesTxn::refresh_effect_handles(self)
    }
    fn refresh_visibility(&mut self) -> Result<(), String> {
        RulesTxn::refresh_visibility(self)
    }
    fn replay_to(
        prepared: Prepared,
        journal: &ReplayJournal,
        boundary: Option<u64>,
        mode: TraceMode,
    ) -> Result<Game, String> {
        Game::replay_to(prepared, journal, boundary, mode)
    }
    fn resolve_damage_effect_pair(
        &self,
        viewer: PlayerId,
        effect: &EffectHandle,
        damage: &DamageHandle,
    ) -> Result<(EffectKey, DamageId), String> {
        RulesTxn::resolve_damage_effect_pair(self, viewer, effect, damage)
    }

    fn resolve_handle(&self, viewer: PlayerId, handle: &ObjectHandle) -> Result<ObjectId, String> {
        RulesTxn::resolve_handle(self, viewer, handle)
    }

    fn resolve_trigger_handle(
        &self,
        viewer: PlayerId,
        handle: &TriggerHandle,
    ) -> Result<TriggerId, String> {
        RulesTxn::resolve_trigger_handle(self, viewer, handle)
    }

    fn retain_source_facts(&mut self, fact: &ObjectBefore, departs: bool) {
        RulesTxn::retain_source_facts(self, fact, departs)
    }
    fn retain_source_lki(&mut self, object: ObjectId, departs: bool) -> Result<(), String> {
        RulesTxn::retain_source_lki(self, object, departs)
    }
    fn sacrifice_candidates(&self, player: PlayerId, filter: &kir::Pred) -> Vec<ObjectId> {
        RulesTxn::sacrifice_candidates(self, player, filter)
    }

    fn selected_payment_pool(
        &self,
        player: PlayerId,
        cost: &ManaCost,
        spending: &BTreeMap<Color, Quantity>,
    ) -> Result<BTreeMap<Color, Quantity>, String> {
        RulesTxn::selected_payment_pool(self, player, cost, spending)
    }

    fn source_facts(&self, entry: &StackInstance) -> Result<ObjectBefore, String> {
        RulesTxn::source_facts(self, entry)
    }
    fn stabilization_wave_with_legends(
        &mut self,
        resume: Frame,
        cleanup: bool,
        changed: bool,
        kept: Option<Vec<ObjectId>>,
    ) -> Result<(), String> {
        RulesTxn::stabilization_wave_with_legends(self, resume, cleanup, changed, kept)
    }
    fn stabilize(&mut self) -> Result<(), String> {
        Ok(RulesTxn::stabilize(self)?)
    }
    fn stack_handle_for(&self, viewer: PlayerId, id: StackId) -> Result<StackHandle, String> {
        RulesTxn::stack_handle_for(self, viewer, id)
    }
    fn stack_limit(&self) -> usize {
        RulesTxn::stack_limit(self)
    }
    fn stack_mana_value(&self, entry: &StackInstance) -> Result<Quantity, String> {
        RulesTxn::stack_mana_value(self, entry)
    }
    fn start_work(&self, query: Query) -> Result<Work, QueryRejection> {
        RulesTxn::start_work(self, query)
    }
    fn step(&mut self) -> Result<(), String> {
        Ok(RulesTxn::step(self)?)
    }
    fn targetable_by(&self, object: ObjectId, controller: PlayerId) -> bool {
        RulesTxn::targetable_by(self, object, controller).unwrap()
    }

    fn targeting_characteristics<'a>(
        &'a self,
        entry: &'a StackInstance,
    ) -> Result<std::borrow::Cow<'a, Characteristics>, String> {
        RulesTxn::targeting_characteristics(self, entry)
    }
    fn token_capacity(&self) -> u32 {
        RulesTxn::token_capacity(self)
    }
    fn top(&self) -> Result<&StackInstance, String> {
        Ok(RulesTxn::top(self)?)
    }
    fn transition_turn_step(&mut self) -> Result<(), String> {
        RulesTxn::transition_turn_step(self)
    }
    fn trigger_order_ids(&self) -> Vec<TriggerId> {
        RulesTxn::trigger_order_ids(self)
    }
    fn update_library_position_memory(&mut self, event: &ProposedEvent, actual: &EventFacts) {
        RulesTxn::update_library_position_memory(self, event, actual)
    }
    fn validate_actions_state(&self) -> Result<(), String> {
        RulesTxn::validate_actions_state(self)
    }
    fn validate_activation(
        &self,
        player: PlayerId,
        object: ObjectId,
        ability: ActivatedAbilityIdentity<ObjectId, crate::EffectKey>,
    ) -> Result<(), String> {
        RulesTxn::validate_activation(self, player, object, ability)
    }
    fn validate_attachment_state(&self) -> Result<(), String> {
        RulesTxn::validate_attachment_state(self)
    }
    fn validate_cast_permission(&self, player: PlayerId) -> Result<(), String> {
        RulesTxn::validate_cast_permission(self, player)
    }
    fn validate_characteristic_identity(
        &self,
        source: ObjectId,
        c: &Characteristics,
    ) -> Result<(), String> {
        RulesTxn::validate_characteristic_identity(
            self,
            crate::engine::copiable_identity::CopiableView::Fact {
                source,
                transforms: 0,
                face_down: None,
                copy: None,
                lock: None,
            },
            self.current(source)?.zone,
            c,
        )
    }
    fn validate_condition_cache(&self, frame: &Resolving) -> Result<(), String> {
        RulesTxn::validate_condition_cache(self, frame)
    }
    fn validate_control_state(&self) -> Result<(), String> {
        RulesTxn::validate_control_state(self)
    }
    fn validate_cost_lock(&self, entry: &StackInstance) -> Result<(), String> {
        RulesTxn::validate_cost_lock(self, entry)
    }
    fn validate_damage_group(&self, tx: &DamageGroup) -> Result<(), String> {
        RulesTxn::validate_damage_group(self, tx)
    }
    fn validate_effect_state(&self) -> Result<(), String> {
        RulesTxn::validate_effect_state(self)
    }
    fn validate_land_play(&self, player: PlayerId, card: CardId) -> Result<(), String> {
        RulesTxn::validate_land_face(self, player, card, CardFace::Front)
    }
    fn validate_mana_activation(&self, player: PlayerId, object: ObjectId) -> Result<(), String> {
        RulesTxn::validate_mana_activation(self, player, object)
    }
    fn validate_nested_mana_frame(&self, frame: &Frame) -> Result<(), String> {
        RulesTxn::validate_nested_mana_frame(self, frame)
    }
    fn validate_permanent_mana_activation(
        &self,
        player: PlayerId,
        source: ObjectId,
    ) -> Result<(), String> {
        RulesTxn::validate_permanent_mana_activation(self, player, source)
    }
    fn validate_player_token(&self, viewer: PlayerId, token: &DecisionToken) -> Result<(), String> {
        RulesTxn::validate_player_token(self, viewer, token)
    }
    fn validate_resolution_payment(
        &self,
        frame: &Resolving,
        payment: &ResolutionPayment,
    ) -> Result<(), String> {
        RulesTxn::validate_resolution_payment(self, frame, payment)
    }
    fn validate_resolving(&self, frame: &Resolving) -> Result<(), String> {
        RulesTxn::validate_resolving(self, frame)
    }
    fn validate_state(&self) -> Result<(), String> {
        Ok(RulesTxn::validate_state(self)?)
    }
    fn validate_tokens_state(&self) -> Result<(), String> {
        RulesTxn::validate_tokens_state(self)
    }
    fn validate_trigger_entry(&self, entry: &StackInstance) -> Result<Option<TriggerId>, String> {
        RulesTxn::validate_trigger_entry(self, entry)
    }
    fn validate_trigger_state(&self) -> Result<(), String> {
        RulesTxn::validate_trigger_state(self)
    }

    fn visible_effect(&self, viewer: PlayerId, key: &EffectKey) -> Result<VisibleEffect, String> {
        RulesTxn::visible_effect(self, viewer, key)
    }
    fn visible_effects(&self, viewer: PlayerId) -> Result<Vec<VisibleEffect>, String> {
        RulesTxn::visible_effects(self, viewer)
    }
    fn visible_object(
        &self,
        viewer: PlayerId,
        object: &Object,
    ) -> Result<Option<VisibleObject>, String> {
        RulesTxn::visible_object(self, viewer, object)
    }
    fn visible_pending_trigger(
        &self,
        viewer: PlayerId,
        id: TriggerId,
    ) -> Result<VisiblePendingTrigger, String> {
        RulesTxn::visible_pending_trigger(self, viewer, id)
    }
    fn visible_player(&self, player: PlayerId) -> Result<VisiblePlayer, String> {
        RulesTxn::visible_player(self, player)
    }
    fn visible_stack(&self, viewer: PlayerId, index: usize) -> Result<VisibleStackEntry, String> {
        RulesTxn::visible_stack(self, viewer, index)
    }
    fn instruction_cause(
        &self,
        frame: &Resolving,
        source_block: u32,
    ) -> Result<BatchCause, String> {
        Ok(RulesTxn::instruction_cause(self, frame, source_block)?)
    }
    fn entry(&self, id: StackId) -> Result<&StackInstance, String> {
        Ok(RulesTxn::entry(self, id)?)
    }
    fn unstack(&mut self, index: usize) -> Result<StackId, String> {
        Ok(RulesTxn::unstack(self, index)?)
    }
    fn release_detached(&mut self) {
        RulesTxn::release_detached(self)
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

impl ScenarioConfig {
    pub fn effects() -> Self {
        let cards = (0..46)
            .map(|id| {
                let owner = PlayerId(match id {
                    0..=15 => 0,
                    16..=30 => 1,
                    31..=41 => 2,
                    _ => 3,
                });
                CardSetup {
                    id: CardId(id),
                    owner,
                    controller: owner,
                    oracle_id: oracle_id(
                        FixtureCatalog::Match.get(),
                        match id {
                            0 => "Isamaru, Hound of Konda",
                            1 => "Yoked Ox",
                            2 | 18 => "Grizzly Bears",
                            3 => "Grizzly Bears",
                            4 | 19 | 39 | 42 => "Blood Artist",
                            5 | 24 => "Giant Growth",
                            6 => "Giant Growth",
                            7 => "Disfigure",
                            8 | 23 => "Lightning Bolt",
                            9 | 10 | 14 | 27 | 30 | 37 => "Forest",
                            11 | 15 => "Plains",
                            12 => "Swamp",
                            13 | 28 | 33..=36 | 40 | 41 | 43..=45 => "Mountain",
                            16 | 17 | 38 => "Grizzly Bears",
                            20 => "Unsummon",
                            21 => "Unsummon",
                            22 => "Unsummon",
                            31 | 32 => "Giant Growth",
                            _ => "Island",
                        },
                    )
                    .into(),
                    zone: match id {
                        5..=8 | 20..=24 | 31 | 32 => Zone::Hand { owner },
                        14 | 15 | 29 | 30 | 40 | 41 | 44 | 45 => Zone::Library { owner },
                        _ => Zone::Battlefield,
                    },
                }
            })
            .collect();
        Self {
            initial: ScenarioInitial {
                turn_step: TurnStep::PrecombatMain,
                libraries: ScenarioInitial::library_orders([
                    &[14, 15],
                    &[29, 30],
                    &[40, 41],
                    &[44, 45],
                ]),
                ..ScenarioInitial::default()
            },
            mode: Mode::Scenario,
            players: 4,
            profile: "four-seat-effects-v1".into(),
            commanders: vec![CardId(0)],
            cards,
        }
    }

    pub fn triggers() -> Self {
        let cards = (0..38)
            .map(|id| {
                let owner = PlayerId(match id {
                    0..=15 => 0,
                    16..=27 => 1,
                    28..=33 => 2,
                    _ => 3,
                });
                CardSetup {
                    id: CardId(id),
                    owner,
                    controller: owner,
                    oracle_id: oracle_id(
                        FixtureCatalog::Match.get(),
                        match id {
                            0 => "Isamaru, Hound of Konda",
                            1 | 2 | 16 | 28 | 34 => "Blood Artist",
                            3 | 17 | 29 => "Essence Warden",
                            4 => "Elvish Visionary",
                            5 => "Grizzly Bears",
                            6 => "Grizzly Bears",
                            18 | 30 => "Grizzly Bears",
                            7 => "Swamp",
                            8 | 9 | 14 | 31 | 32 | 33 | 35 | 36 | 37 => "Forest",
                            10 => "Plains",
                            13 | 23 => "Mountain",
                            19 => "Lightning Bolt",
                            20 => "Unsummon",
                            21 => "Unsummon",
                            22 => "Unsummon",
                            _ => "Island",
                        },
                    )
                    .into(),
                    zone: match id {
                        4 | 19..=22 => Zone::Hand { owner },
                        14 | 15 | 26 | 27 | 32 | 33 | 36 | 37 => Zone::Library { owner },
                        _ => Zone::Battlefield,
                    },
                }
            })
            .collect();
        Self {
            initial: ScenarioInitial {
                turn_step: TurnStep::PrecombatMain,
                libraries: ScenarioInitial::library_orders([
                    &[14, 15],
                    &[26, 27],
                    &[32, 33],
                    &[36, 37],
                ]),
                ..ScenarioInitial::default()
            },
            mode: Mode::Scenario,
            players: 4,
            profile: "four-seat-triggers-v1".into(),
            commanders: vec![CardId(0)],
            cards,
        }
    }

    pub fn damage_life() -> Self {
        let cards = (0..35)
            .map(|id| {
                let owner = PlayerId(match id {
                    0..=13 | 34 => 0,
                    14..=25 => 1,
                    26..=30 => 2,
                    _ => 3,
                });
                CardSetup {
                    id: CardId(id),
                    owner,
                    controller: owner,
                    oracle_id: oracle_id(
                        FixtureCatalog::Match.get(),
                        match id {
                            0 | 26 => "Grizzly Bears",
                            1 | 2 => "Swamp",
                            3 | 7 | 17 | 27 => "Mountain",
                            4 | 8 => "Plains",
                            9 => "Soul Feast",
                            10 => "Healing Hands",
                            11 | 20 | 28 => "Lightning Bolt",
                            14 => "Isamaru, Hound of Konda",
                            15 => "Grizzly Bears",
                            16 => "Grizzly Bears",
                            21 => "Unsummon",
                            22 => "Unsummon",
                            23 => "Unsummon",
                            34 => "Sacred Nectar",
                            _ => "Island",
                        },
                    )
                    .into(),
                    zone: match id {
                        9..=11 | 20..=23 | 28 | 34 => Zone::Hand { owner },
                        12 | 13 | 24 | 25 | 29 | 30 | 32 | 33 => Zone::Library { owner },
                        _ => Zone::Battlefield,
                    },
                }
            })
            .collect();
        Self {
            initial: ScenarioInitial {
                turn_step: TurnStep::PrecombatMain,
                libraries: ScenarioInitial::library_orders([
                    &[12, 13],
                    &[24, 25],
                    &[29, 30],
                    &[32, 33],
                ]),
                ..ScenarioInitial::default()
            },
            mode: Mode::Scenario,
            players: 4,
            profile: "four-seat-damage-life-v1".into(),
            commanders: vec![CardId(14)],
            cards,
        }
    }

    pub fn damage_life_low() -> Self {
        let mut c = Self::damage_life();
        c.initial.life = std::array::from_fn(|_| Quantity::from(4));
        c.profile = "four-seat-damage-life-low-v1".into();
        c
    }
}
