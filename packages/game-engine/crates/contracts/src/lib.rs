//! Executable Card IR contracts. No rules execution or parser dependency.
// Doctests belong to mtg-core alone; rustdoc's collection pass skips this crate.
#![cfg(not(doctest))]

mod abilities;
mod activated_artifact_draw;
mod archives;
mod basic_landwalk;
mod build_input;
mod builders;
pub mod bulk_catalog;
mod canonical;
mod capability;
mod card_layout;
pub mod card_names;
mod cast_option;
pub mod cast_subtype;
mod catalog;
mod characteristics;
mod color_hybrid_cost;
mod controller_library;
mod definition;
pub mod dungeons;
pub mod equipped_trigger;
pub mod fixed_color_protection;
pub mod format;
mod instruction;
mod keywords;
pub mod kir;
mod mana_production;
pub mod mana_spend;
mod mana_units;
pub mod marks;
mod play_window;
pub mod predefined_tokens;
mod quantity;
mod remembered;
mod requirements;
mod spell;
mod spent_mana;
mod strict_io;
pub mod strict_value;
mod targets;
mod typed_land_search;

pub use abilities::{
    ActivatedAbility, ActivationRestriction, Limit, ManaAbility, TriggerCondition,
    TriggeredAbility, TurnWindow,
};
pub use activated_artifact_draw::activated_artifact_draw_ability;
pub use archives::*;
pub use build_input::engine_build_input;
pub use canonical::{
    JsonSink, SerError, SinkFrame, canonical_into, canonical_write, compact_json_into,
    compact_json_vec, compact_json_write, serialize_erased,
};
pub use capability::Capability;
pub use card_layout::{
    CardFace, ClauseAt, ExileDesignation, FaceDownCast, FaceDownKind, FaceLayout, Finish,
    HandExileAction, HandExileTiming, HandExiled, Inset, OpeningHandAction, PrototypeBox,
    RoomStates, SourceClause, SourceLabels, SourceProvenance,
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
pub use kir::{
    Act, Cost, CostCardZone, CostN, CostTerm, LockedCost, LockedTerm, ManaPrice, On, Price, Terms,
    Things,
};

pub use definition::{DeckLimit, Definition};
pub(crate) use instruction::is_grant_step;
pub use instruction::{Instruction, StaticAbility, StepAbility, grant_step_abilities, step_grants};
pub(crate) use keywords::keywords_fit;
pub use keywords::{Keyword, KeywordAbility, KeywordFacts, KeywordHolder, KeywordList};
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
pub use remembered::{RememberedFact, names_spent_mana_of_casts, spent_mana_read};
pub(crate) use spell::modal_programs;
pub use spell::{
    ConditionalModeCount, ModalCountCondition, ModalSpell, ModeChooser, ModeCost, SpellProgram,
    SpellResolution, SpellTiming, Unchosen,
};
pub use spent_mana::{SpentGoal, SpentMeasure, SpentRead, SpentReader, spent_reads};
pub use strict_io::{
    BUFFER as STRICT_IO_BUFFER, JsonByteProof, strict_read_seekable,
    strict_read_seekable_for_build, strict_read_seekable_verified,
};
pub use targets::{Compared, TargetNumber, TargetRoute, TargetSpec, TargetZones, Together};
pub use typed_land_search::BasicLandType;

pub(crate) use kir::{Context, PlayerExpr, Verb};
pub(crate) use schemars::JsonSchema;
pub(crate) use serde::{Deserialize, Serialize, de};
pub(crate) use std::collections::BTreeSet;
