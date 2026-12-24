//! Executable Card IR contracts. No rules execution or parser dependency.
// Doctests belong to mtg-core alone; rustdoc's collection pass skips this crate.
#![cfg(not(doctest))]

mod abilities;
mod activated_artifact_draw;
mod activation_cost;
mod archives;
mod basic_landwalk;
mod build_input;
mod builders;
pub mod bulk_catalog;
mod canonical;
mod capability;
mod card_layout;
mod cast_option;
pub mod cast_subtype;
mod catalog;
mod characteristics;
mod color_hybrid_cost;
mod controller_library;
mod cycling;
mod definition;
pub mod equipped_trigger;
pub mod fixed_color_protection;
mod instruction;
mod keywords;
pub mod kir;
mod mana_production;
pub mod mana_spend;
mod mana_units;
mod play_window;
mod power_filtered_removal;
pub mod predefined_tokens;
mod quantity;
mod remembered;
mod requirements;
mod spell;
mod strict_io;
pub mod strict_value;
mod targets;
mod typed_land_search;

pub use abilities::{
    ActivatedAbility, ActivationCostChange, ActivationKeyword, ActivationRestriction,
    CounterCostAmount, Limit, ManaAbility, RemoveCounterCost, TriggerCondition, TriggeredAbility,
    TurnWindow,
};
pub use activated_artifact_draw::activated_artifact_draw_ability;
pub use activation_cost::{
    ActivationCost, ChosenCostAction, ChosenObjectCost, CostCardZone, CostQuantity, CostTerm,
    CounterPlacementSubject, LifeAmount, ObjectCost, SpellCostTerm, computed_life_cost,
};
pub use archives::*;
pub use build_input::engine_build_input;
pub use canonical::{canonical_into, canonical_write};
pub use capability::{Capability, supported_temporary_keywords};
pub(crate) use capability::{intrinsic_keyword_capability, supported_keyword_counter};
pub use card_layout::{
    CardFace, ClauseAt, ExileDesignation, FaceDownCast, FaceDownKind, FaceLayout, HandExileAction,
    HandExileTiming, HandExiled, OpeningHandAction, RoomStates, SourceClause, SourceLabels,
    SourceProvenance,
};
pub use cast_option::{
    CastDeparture, CastForm, CastKeyword, CastOption, CastOptionKey, CastRole, CastTiming,
    CastZone, PaidOptions, PaidReduction, PermanentCompletion,
};
pub use catalog::{
    CURRENT_IR_VERSION, Catalog, RULES_EDITION, RULES_SHA256, SCENARIO_PROFILE, Sha256Sink,
    canonical, catalog_schema, check_unique_json, digest, sha256, strict_read,
    strict_read_for_build,
};
pub(crate) use catalog::{UniqueJson, UniqueJsonVisitor};
pub use characteristics::{
    BeginningStep, CardKind, Characteristics, Chooser, Color, CreatureRestriction, Duration,
    EvaluationStage, FunctioningZone, ManaCost, ManaPart, PickFate, QuantityModification,
    SpendOnly, TapStatus, basic_land_color, unsupported_rules_subtype, x_part,
};
pub(crate) use characteristics::{is_false, is_zero_u8};
pub use color_hybrid_cost::{
    ColorHybridSymbol, HybridOutcome, HybridPayment, color_hybrid_cost, hybrid_outcomes,
    mana_announcements,
};
pub use controller_library::matches_fixed_amount;
pub use cycling::hand_discard_activation;
pub use definition::Definition;
pub(crate) use instruction::is_grant_step;
pub use instruction::{Instruction, StaticAbility, StepAbility, grant_step_abilities, step_grants};
pub use keywords::KeywordAbility;
pub use kir::StaticEffect;
pub use mana_production::{
    MAX_MANA_BUNDLES, ManaColors, ManaInstead, ManaOutput, ManaProduction, ManaSplit,
};
pub use mana_spend::{ManaOrigin, ManaPurchase, ManaSpendEffect, ManaUnitRule};
pub use mana_units::{
    ManaKind, ManaTest, ManaTypes, ManaUnit, ManaUnits, ManaUntil, SourceMark, SourceMarks,
};
pub use play_window::{CastRestriction, PlayWindow, WindowStep};
pub use predefined_tokens::{PredefinedToken, PrintedAbilities, TokenRecipe};
pub use quantity::Quantity;
pub use remembered::{RememberedFact, spent_mana_read};
pub(crate) use spell::modal_programs;
pub use spell::{
    ConditionalModeCount, ModalCountCondition, ModalSpell, ModeCost, SpellProgram, SpellResolution,
    SpellTiming,
};
pub use strict_io::{
    BUFFER as STRICT_IO_BUFFER, JsonByteProof, strict_read_seekable,
    strict_read_seekable_for_build, strict_read_seekable_verified,
};
pub use targets::{
    CreaturePowerFilter, PermanentFilter, StackTargetClass, TargetAnnouncement, TargetDomain,
    TargetSpec,
};
pub use typed_land_search::BasicLandType;

pub(crate) use kir::{Context, PlayerExpr, Verb};
pub(crate) use schemars::JsonSchema;
pub(crate) use serde::{Deserialize, Serialize, de};
pub(crate) use std::collections::BTreeSet;
