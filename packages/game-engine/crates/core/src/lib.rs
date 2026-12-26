//! Deterministic scenario kernel. See frozen first-scenario brief for admission.

/// A public struct whose fields keep their declared (private) visibility in
/// production and become `pub` only under the `testkit` feature, so external
/// white-box test binaries can build and inspect states that only the engine
/// constructs. Production code never sees the difference.
macro_rules! testkit_fields {
    ($(#[$meta:meta])* pub struct $name:ident $(<$($param:ident),+>)? {
        $($(#[$field_meta:meta])* $vis:vis $field:ident: $ty:ty),* $(,)?
    }) => {
        #[cfg(not(feature = "testkit"))]
        $(#[$meta])* pub struct $name $(<$($param),+>)? {
            $($(#[$field_meta])* $vis $field: $ty),*
        }
        #[cfg(feature = "testkit")]
        $(#[$meta])* pub struct $name $(<$($param),+>)? {
            $($(#[$field_meta])* pub $field: $ty),*
        }
    };
}

mod build_identity;
pub use build_identity::{BuildIdentity, build_id, build_identity, install_build_identity};
mod fixture_catalogs;
pub use fixture_catalogs::{
    CatalogProvider, fixture_catalog, fixture_catalog_json, install_catalog_provider,
};
mod engine;
pub mod formats;
pub mod mana_advice;
mod profile_data;
pub mod query;
#[cfg(feature = "testkit")]
pub mod testkit;
// The public API is this explicit list. Engine internals are `pub` only where
// external test binaries need them; they stay unreachable unless `testkit`
// re-exports them (see testkit.rs).
pub use engine::capacities::OWNED_LIMIT;
pub use engine::decision_context::refusal_reason;
pub use engine::history_query::{HistoryFact, HistoryId, HistoryRecord};
/// How often a description was asked a fact its reader lacks (CR 613).
pub use engine::object_facts::unsupplied_facts;
#[allow(unused_imports)]
pub(crate) use engine::*;
pub use engine::{
    AcceptedInput, AcceptedInputCounts, Action, ActivatedAbilityIdentity, Actual, ActualDamage,
    ActualRef, Advance, AdvanceReport, Answer, AttachmentBefore, BackTo, Ballot, BatchCause,
    Bucket, Budget, Candidate, CandidateLabel, CaptureOutcome, CaptureWork, CapturedSearchContext,
    CardGapCode, CardGapIssue, CardGaps, CardId, CardSetup, CastOccurrence, CastOccurrenceId,
    CoinFace, ColorIdentityPolicy, CommanderDamageBefore, CommanderDamageResult, CommanderHistory,
    CommanderLedger, CommanderPairing, CommanderPolicy, CommittedBatch, CommittedObservation,
    CompletionLayout, ComponentMove, ConditionEvidence, CoreInputIdentity, CostOf,
    CreatureLossReason, DYNAMIC_PROFILE, DamageApplication, DamageEffectCandidate,
    DamageEffectKind, DamageGroup, DamageHandle, DamageId, DamageKind, DamageOccurrence,
    DamageRecipient, DamageReplacementQualification, DamageResult, DamageTransactionId, Decision,
    DecisionContext, DecisionInstruction, DecisionProgress, DecisionSource, DecisionSourceKind,
    DecisionToken, DeckEntry, DeckGapCode, DeckInspection, DeckRole, Decklist, DrawStatus,
    DynamicAdmissionError, DynamicAdmissionIdentity, DynamicDeckEntry, DynamicMatchConfig,
    DynamicPod, DynamicPodTemplate, EffectHandle, EffectId, EffectKey, EffectOrigin,
    EffectiveTriggerAbility, Event, EventFacts, EventGroup, EventId, EvidenceRecord, ExternalInput,
    FaceUpRoute, Facet, FacetKind, Feature, Flag, FlippedCoin, Game, Gate, GrantEffect,
    GrantedAbilityId, GroupId, HOSTED_DYNAMIC_PROFILE, History, HypotheticalCard,
    InputProcessingCause, InputProcessingFact, InterveningStage, JointRule, KnownHandMemory,
    KnownLibraryPosition, LedgerDelta, LibraryBefore, LifeChange, LifelinkGain, Lineage,
    MATCH_PROFILES, ManaAbilityIdentity, ManaActivationReceipt, ManaHint, ManaPool,
    MatchAdmissionError, MatchConfig, MatchProfile, MatchRandom, MatchState, Mode, MoveKind,
    MoveOutcome, ObjectBefore, ObjectHandle, ObjectId, Observation, Observed, OccurrenceId,
    OccurrenceResult, OpenDecklist, OpenStream, OpeningPlayer, OpeningSetup, Origin,
    OwnKnowledgeAction, PaidAction, PayAnswer, PayStep, PermittedHistory, PermittedView, Phase,
    PhaseReturn, PhasingSchedule, PlayerBefore, PlayerCount, PlayerId, PlayerLossReason,
    PlayerSession, PlayerStatus, PlayerTargetEntity, PreEventFacts, Prepared, PreparedDamage,
    ProfileError, ProposedEvent, PublicSearchProfile, PublicViewCache, QueryRejection, QueryResult,
    QueryValue, RandomOutcome, RandomOutcomeSource, Reason, RememberedCard, ReplacementKey,
    ReplacementOption, ReplayJournal, ResolvedEffect, ResolvedEffectKind, RolledDie, Root,
    RootHandleMap, RuleFault, Rules, SEARCH_INFORMATION, SEARCH_RECONSTRUCTION, SEARCH_SAMPLER,
    SampleBuildOutcome, SampleBuildWork, SampleRestoreOutcome, SampleRestoreWork, SampledGame,
    SampledWorldProjection, ScenarioConfig, ScenarioInitial, SearchCapture, SearchCaptureData,
    SearchContext, SearchRejection, SeatHypothesis, SeatList, Seating, Seats, SetupAction,
    SetupOutcome, SetupPhase, Shape, Slot, SlotRole, Snapshot, SnapshotVerifier, SnapshotWriteInfo,
    Space, StackBefore, StackHandle, StackId, StaticAt, StaticKey, StaticOrigin, StaticSource,
    StepRef, TableKeywordAction, TargetEntity, TraceEvidence, TraceMode, TraceRecord,
    TraceVerification, TriggerEventRead, TriggerHandle, TriggerId, TriggerOccurrenceId,
    TriggerPlacementFailure, TriggerSourceRef, TurnAdvance, TurnBefore, TurnState, TurnStep,
    ValidatedPod, ValidatedResponse, Viewer, VisibleAbility, VisibleAttacker, VisibleBatchCause,
    VisibleBound, VisibleChoosing, VisibleCommander, VisibleCommanderReturnChoice,
    VisibleCostChange, VisibleDamageEffectCandidate, VisibleDuration, VisibleEffect,
    VisibleEffectSource, VisibleEmblem, VisibleGrantedAbility, VisibleObject, VisiblePaidCosts,
    VisiblePaidCounters, VisiblePaidObject, VisiblePendingTrigger, VisiblePile, VisiblePlayer,
    VisibleScheduleChange, VisibleSetup, VisibleSetupPhase, VisibleSetupPlayer, VisibleStackEntry,
    VisibleStackOutcome, VisibleStackTarget, VisibleTableEvent, VisibleTarget, VisibleToken,
    VisibleTriggerAbility, VisibleTriggered, Vote, Work, WorldProposal, Zone, ZoneAction,
    ZoneRedirect, admit_dynamic_pod, distinct_payment_choices, granted_triggered,
    inspect_dynamic_deck, json_integers_js_safe, match_profile, outside_with_sideboard,
    playable_oracle_ids, policy_digest, validate_pod,
};
pub use engine::{
    AttachmentChange, DamageSettlement, LandPlayChange, LibraryChange, LibraryEnd, LibraryOrdering,
    LibraryPlacement, ManaActivationEvidence, ManaChange, ManaCredit, ManaProductionFacts,
    StackChange, TokenCreation, TurnChange,
};
pub use engine::{
    BOARD_PROFILE, BoardAdmissionError, BoardAsk, BoardCard, BoardCommander, BoardCopyOf,
    BoardDrop, BoardExile, BoardExport, BoardFaceDown, BoardHandle, BoardHost, BoardLink,
    BoardLinkKind, BoardPermanent, BoardPermanentKind, BoardPlayer, BoardRefusal, BoardRefusalCode,
    BoardStart, BoardSubject, BoardToken, DropKind, NotNow, UnexplainedFact, board_catalog,
    board_ready, export_board, inspect_board,
};
pub use engine::{
    ChooseValueKind, CostZone, EffectMark, EffectMarkIcon, EffectMarkTone, GrantedAbilityKind,
    GroupSpend, LibraryPartitionEnd, TapPayKind, ViewCardFace, ViewFaceLayout,
    VisibleActivationBan, VisibleAnswer, VisibleCharacteristics, VisibleChoice,
    VisibleCopyExceptions, VisibleCreatureRestriction, VisibleCreatureRestrictionKind,
    VisibleEffectKind, VisibleExileDesignation, VisibleKeyword, VisibleMana, VisibleManaRule,
    VisiblePickFate, VisiblePlayerRule, VisibleUnmet, card_type_name_label,
    event_object_role_display, event_player_role_display,
};
pub use engine::{ChosenOption, Declaration, OptionRef, Proposal};
pub use engine::{CombatForecast, CombatForecastResult, CommanderDamageForecast, ForecastLoss};
pub use engine::{CounterChange, CounterCost, CounterHolder};
pub use mtg_view::{BorrowedPosition, GivenPlace, Under};
pub use mtg_view::{
    CostChoiceAction, GainedAbilityLocation, first_legal_pick, greedy, pick_feasible, pick_permits,
};
pub use mtg_view::{
    CostPart, FundedSource, MadeMana, ManaFrom, ManaRun, ManaUse, ManaUses, PaidMana,
    PaymentAnchor, PaymentProgress, PickedMana, PlannedMana, ReservePick, StagedPayment, Staging,
    TapPick, UsableMana, WaitingSource,
};
pub use mtg_view::{Declare, DeclareRow, declare};
