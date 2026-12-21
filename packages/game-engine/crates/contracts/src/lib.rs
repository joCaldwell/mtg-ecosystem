//! Executable Card IR contracts. No rules execution or parser dependency.
// Doctests belong to mtg-core alone; rustdoc's collection pass skips this crate.
#![cfg(not(doctest))]
mod activation_cost;
pub use activation_cost::{
    ActivationCost, ChosenCostAction, ChosenObjectCost, CostCardZone, CostQuantity, CostTerm,
    CounterPlacementSubject, LifeAmount, ObjectCost, SpellCostTerm, computed_life_cost,
};

mod basic_landwalk;
mod builders;
mod canonical;
pub use canonical::{canonical_into, canonical_write};

mod color_hybrid_cost;
pub use color_hybrid_cost::{
    ColorHybridSymbol, HybridOutcome, HybridPayment, color_hybrid_cost, hybrid_outcomes,
    mana_announcements,
};
mod cycling;

pub use cycling::hand_discard_activation;

pub mod mana_spend;

pub use mana_spend::{ManaOrigin, ManaSpendEffect, ManaSpendPermit, ManaUnitRule, RestrictedMana};

pub mod cast_subtype;

pub mod fixed_color_protection;

mod typed_land_search;
pub use typed_land_search::BasicLandType;
mod build_input;
pub use build_input::engine_build_input;
use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
mod activated_artifact_draw;

pub use activated_artifact_draw::activated_artifact_draw_ability;

mod controller_library;

pub mod equipped_trigger;
pub mod predefined_tokens;
pub use predefined_tokens::{PredefinedToken, PrintedAbilities, TokenRecipe};

pub use controller_library::matches_fixed_amount;

use kir::{Context, PlayerExpr, Verb};

use serde::{Deserialize, Serialize, de};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt,
};

mod archives;
pub use archives::*;

mod power_filtered_removal;

pub mod bulk_catalog;
pub mod kir;
mod strict_io;
pub mod strict_value;
pub use strict_io::{
    BUFFER as STRICT_IO_BUFFER, JsonByteProof, strict_read_seekable,
    strict_read_seekable_for_build, strict_read_seekable_verified,
};

/// The sole active Card IR schema accepted and emitted by the engine.
pub const CURRENT_IR_VERSION: u32 = 1;

fn current_ir_version_schema(_: &mut SchemaGenerator) -> Schema {
    json_schema!({"type":"integer", "const":CURRENT_IR_VERSION})
}

pub const RULES_EDITION: &str = "2026-11-06";
pub const RULES_SHA256: &str = "524f5195a1e5f54bb13c735edf399ac717a4458e2713f398d1a3e6877186b829";
pub const SCENARIO_PROFILE: &str = "land-return-departure-scenario-v2";

mod quantity;
pub use quantity::Quantity;

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
pub enum Color {
    W,
    U,
    B,
    R,
    G,
    C,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ManaCost {
    pub generic: Quantity,
    pub colored: Vec<Color>,
}
impl ManaCost {
    /// The most colored symbols a multiplied cost change may repeat to; a
    /// larger product is an engine resource limit, not a cost.
    pub const MAX_REPEATED_COLORED: usize = 4096;

    /// CR 601.2f, 602.2b: a cost change "for each" of a count repeats every
    /// symbol it names that many times, colored symbols included.
    pub fn times(&self, count: &Quantity) -> Result<Self, &'static str> {
        if count.is_negative() {
            return Err("negative cost multiplier");
        }
        let mut generic = self.generic.clone();
        generic.multiply(count);
        if self.colored.is_empty() {
            return Ok(Self {
                generic,
                colored: vec![],
            });
        }
        let repeats = count
            .to_usize()
            .filter(|n| {
                n.checked_mul(self.colored.len())
                    .is_some_and(|total| total <= Self::MAX_REPEATED_COLORED)
            })
            .ok_or("multiplied cost resource limit")?;
        Ok(Self {
            generic,
            colored: self.colored.repeat(repeats),
        })
    }

    /// Whether this is `unit` repeated some nonnegative number of times
    /// ([`Self::times`]); a unit with no mana divides only itself.
    pub fn is_multiple_of(&self, unit: &Self) -> bool {
        if self.generic.is_negative() {
            return false;
        }
        if unit.colored.is_empty() {
            return self.colored.is_empty()
                && if unit.generic > Quantity::zero() {
                    self.generic.is_multiple_of(&unit.generic)
                } else {
                    self.generic == unit.generic
                };
        }
        if !self.colored.len().is_multiple_of(unit.colored.len()) {
            return false;
        }
        let n = (self.colored.len() / unit.colored.len()) as i64;
        unit.times(&Quantity::from(n)).is_ok_and(|m| m == *self)
    }
}

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum CardKind {
    Land,
    Creature,
    Instant,
    Sorcery,
    Enchantment,
    Artifact,
    Planeswalker,
    Kindred,
}
impl CardKind {
    /// CR 308.1: a kindred card uses its other type for casting and resolution.
    pub fn accepts_kindred(self) -> bool {
        matches!(
            self,
            Self::Artifact | Self::Enchantment | Self::Instant | Self::Sorcery
        )
    }

    /// CR 303.4, 205.3h,m: the Aura and optional Curse subtypes,
    /// independent of a kindred enchantment's creature types.
    pub fn supports_aura(self, additional: &[Self], subtypes: &[String]) -> bool {
        let kindred = additional.contains(&Self::Kindred);
        let mut types = subtypes
            .iter()
            .map(String::as_str)
            .filter(|s| !kindred || !kir::is_creature_subtype(s));
        self == Self::Enchantment
            && types.next() == Some("Aura")
            && matches!(types.next(), None | Some("Curse"))
            && types.next().is_none()
    }

    /// CR 205.2a: all admitted card types in declaration order. Battle
    /// remains outside the admitted set.
    pub const CARD_TYPES: [CardKind; 8] = [
        Self::Land,
        Self::Creature,
        Self::Instant,
        Self::Sorcery,
        Self::Enchantment,
        Self::Artifact,
        Self::Planeswalker,
        Self::Kindred,
    ];

    /// This card type's position in [`CardKind::CARD_TYPES`]. Exhaustive,
    /// with no wildcard, so a newly represented card type must be counted.
    pub const fn card_type_index(self) -> usize {
        match self {
            Self::Land => 0,
            Self::Creature => 1,
            Self::Instant => 2,
            Self::Sorcery => 3,
            Self::Enchantment => 4,
            Self::Artifact => 5,
            Self::Planeswalker => 6,
            Self::Kindred => 7,
        }
    }
}
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Characteristics {
    /// Canonical execution type: creature first, then land, artifact, enchantment.
    pub kind: CardKind,
    /// Other simultaneous card types; empty preserves existing catalog bytes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub additional_types: Vec<CardKind>,
    pub subtypes: Vec<String>,
    /// CR 205.3m, 702.73a: this object is every creature type. Printed
    /// changeling and "is every creature type" characteristic-defining
    /// abilities set it in every zone (CR 604.3); layer 4 effects set or
    /// clear it (CR 613.1d). Omitted when false.
    #[serde(default, skip_serializing_if = "is_false")]
    pub all_creature_types: bool,
    pub basic: bool,
    pub legendary: bool,
    /// CR 205.4g; omitted for nonsnow characteristics.
    #[serde(default, skip_serializing_if = "is_false")]
    pub snow: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hybrid_mana: Vec<ColorHybridSymbol>,
    pub mana_cost: ManaCost,
    /// CR 107.3, 202.3e: the number of `{X}` symbols in the mana cost. Each
    /// is the announced X on the stack and 0 everywhere else. Omitted when 0.
    #[serde(default, skip_serializing_if = "is_zero_u8")]
    pub mana_cost_x: u8,
    pub colors: Vec<Color>,
    pub color_identity: Vec<Color>,
    pub power: Option<Quantity>,
    pub toughness: Option<Quantity>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loyalty: Option<Quantity>,
    /// CR 202.3b, 712.6d: the back face of a nonmodal double-faced card has
    /// no mana cost, but its mana value is calculated from its front face's
    /// mana cost. Present only on such a back face.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub front_face_mana_value: Option<Quantity>,
}
fn is_false(value: &bool) -> bool {
    !*value
}
fn is_zero_u8(value: &u8) -> bool {
    *value == 0
}
/// CR 107.3, 202.3e: the part of a cost or mana value its `{X}` symbols
/// give: `count` × the announced X, or 0 when X was not announced. The one
/// place a repeated X is multiplied.
pub fn x_part(count: u8, x: Option<&Quantity>) -> Quantity {
    let Some(x) = x else {
        return Quantity::zero();
    };
    let mut part = Quantity::from(i64::from(count));
    part.multiply(x);
    part
}
impl Characteristics {
    /// CR 202.3e: the mana value of this spell on the stack, where each X
    /// in its mana cost is the announced `x`.
    pub fn stack_mana_value(&self, x: Option<&Quantity>) -> Quantity {
        let mut value = self.printed_mana_value();
        value.add(&x_part(self.mana_cost_x, x));
        value
    }
    pub fn printed_mana_value(&self) -> Quantity {
        if let Some(value) = &self.front_face_mana_value {
            return value.clone();
        }
        let mut value = self.mana_cost.generic.clone();
        value.add(&Quantity::from(self.mana_cost.colored.len() as i64));
        for symbol in &self.hybrid_mana {
            value.add(&symbol.mana_value());
        }
        value
    }

    /// CR 303.4, 205.3c,h,m: creature types on a kindred Aura are
    /// independent of its enchantment subtypes.
    pub fn has_supported_aura_subtypes(&self) -> bool {
        self.kind
            .supports_aura(&self.additional_types, &self.subtypes)
    }

    fn is_attachment(&self) -> bool {
        self.subtypes
            .iter()
            .any(|s| matches!(s.as_str(), "Aura" | "Equipment"))
    }

    /// CR 700.5a: a hybrid symbol contributes at most once.
    pub fn devotion_symbols(&self, colors: &[Color]) -> usize {
        let mask = Self::devotion_color_mask(colors.iter().copied());
        self.devotion_symbol_masks()
            .filter(|pips| pips & mask != 0)
            .count()
    }

    pub fn devotion_color_mask(colors: impl IntoIterator<Item = Color>) -> u8 {
        colors
            .into_iter()
            .fold(0, |mask, color| mask | (1 << color as u8))
    }

    /// Each pip has one mask even if it can be paid with multiple colors.
    pub fn devotion_symbol_masks(&self) -> impl Iterator<Item = u8> + '_ {
        self.mana_cost
            .colored
            .iter()
            .map(|color| 1 << *color as u8)
            .chain(self.hybrid_mana.iter().map(|symbol| {
                Self::devotion_color_mask(
                    symbol.colors.iter().filter_map(|payment| payment.color()),
                )
            }))
    }

    pub fn has_type(&self, kind: CardKind) -> bool {
        self.kind == kind || self.additional_types.contains(&kind)
    }

    /// CR 715.1a: a Saga can have other types and subtypes, including creature types.
    pub fn is_saga(&self) -> bool {
        self.has_type(CardKind::Enchantment) && self.has_subtype("Saga")
    }

    /// CR 205.3d,m, 308.2: creatures and kindreds share creature types.
    pub fn can_have_creature_types(&self) -> bool {
        self.has_type(CardKind::Creature) || self.has_type(CardKind::Kindred)
    }

    pub fn has_subtype(&self, subtype: &str) -> bool {
        self.subtypes.iter().any(|s| s == subtype)
            || (self.all_creature_types
                && self.can_have_creature_types()
                && kir::is_creature_subtype(subtype))
    }
}

/// Rule-bearing subtype boundaries from CR 205.3g–k, 301.5–7, 303.4/7,
/// 709.5, 715–721. Other subtype labels do not themselves supply abilities.
/// https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
const UNSUPPORTED_RULES_SUBTYPES: &[&str] = &[
    "Saga",
    "Class",
    "Case",
    "Spacecraft",
    "Attraction",
    "Room",
    "Contraption",
    "Fortification",
    "Role",
    "Adventure",
    "Omen",
];
pub fn unsupported_rules_subtype(subtype: &str) -> bool {
    UNSUPPORTED_RULES_SUBTYPES.contains(&subtype)
}

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Capability {
    PredefinedArtifactTokensV1,

    PlayerGraveyardShuffleV1,

    ProtectionFromEverythingV1,

    BasicLandwalkV1,
    EvasionKeywordsV1,
    FixedColorProtectionV1,
    QualityProtectionV1,

    CastHistoryV1,
    CastManaValueSweepV1,

    CastTriggerV1,

    CastColorPredicateV1,
    CastSubtypePredicateV1,

    SourceTapTriggerV1,

    AttackTriggerV1,
    DamageTriggerV1,
    SourceDamageTriggerV2,

    EventPlayerDiscardV1,
    EventPlayerSacrificeV1,
    /// CR 701.21a: a resolving sacrifice of the source permanent itself.
    SacrificeSourceV1,
    FilteredDamageTriggerV1,
    DamageControllerDiscardV1,

    EventPlayerRecipientV1,

    UntapControllerLandsV1,
    StepBeginningTriggerV1,
    EntersTappedV1,
    EntryLifePaymentV1,
    EntryRevealV1,
    ConditionalEntryTappedV1,
    EntryCountersV1,
    EntryChoiceV1,

    TypedNonbasicIntrinsicManaV1,
    FlashV1,
    /// CR 702.37, 708: cast face down as a 2/2 for {3} and turn face up for
    /// the morph or megamorph cost as a special action.
    FaceDownCastV1,
    /// CR 103.6: an action taken from the opening hand before the first turn.
    OpeningHandActionV1,
    /// CR 116.2f-h, 702.143a, 702.62a: a special action exiling this card
    /// from its owner's hand, foretold or with counters.
    HandExileV1,
    /// CR 702.62: suspend's marker; its abilities need their own.
    SuspendV1,
    /// CR 702.62a, 701.56a: time counters.
    TimeCountersV1,
    /// CR 702.87a, 711.2: level counters.
    LevelCountersV1,
    /// CR 707.5, 614.1c: a permanent may enter as a copy of one on the
    /// battlefield.
    EnterAsCopyV1,
    CastArtifactV1,
    PermanentManaV1,

    CompositeActivationCostV1,
    OrderCostsV1,
    CastEnchantmentV1,
    PlaneswalkerV1,

    TemporaryPowerToughnessV1,
    TemporaryCombatProhibitionV1,
    ResolvedControlV1,
    ResolvedCharacteristicsV1,

    /// CR 615.1, 615.10: static and resolved damage prevention.
    DamagePreventionV1,
    /// CR 615.7: resolved "prevent the next N damage" shields.
    DamageBudgetPreventionV1,
    /// CR 614.1a, 614.9: static replacement of a damage amount or recipient.
    StaticDamageReplacementV1,
    /// CR 614.1a, 614.16, 616.1: static token-creation and counter-placement
    /// quantity replacements.
    QuantityReplacementV1,
    /// CR 615.12: damage that can't be prevented.
    UnpreventableDamageV1,
    /// CR 602.5: a static rule that activated abilities of the affected
    /// permanents can't be activated.
    ActivationProhibitionV1,
    /// CR 101.2: a static rule that the affected players can't take an
    /// action (gain or lose life, lose or win the game).
    PlayerRestrictionV1,
    /// CR 702.11c, 702.18a: a static rule that the affected players have
    /// hexproof or shroud.
    PlayerKeywordsV1,
    /// CR 114: a player gets an emblem whose abilities function in the
    /// command zone.
    EmblemsV1,
    /// CR 604.3, 613.4a: a characteristic-defining ability that defines the
    /// source's power and/or toughness in every zone.
    CharacteristicPowerToughnessV1,

    NormalLayoutV1,
    ModalDoubleFacedV1,
    /// CR 712.2, 701.27: a nonmodal double-faced card that transforms.
    TransformingDoubleFacedV1,
    /// CR 716: an adventurer card and its Adventure spell.
    AdventurerV1,
    /// CR 723: preparation cards and their exile copies.
    PreparationV1,
    /// CR 709.3–4: one split half on the stack, combined elsewhere.
    SplitV1,
    /// CR 701.27a,g: an ability of a permanent transforms that permanent.
    TransformSourceV1,
    /// CR 702.26: a resolving instruction phases permanents out.
    PhaseOutV1,

    BasicLandManaV1,
    LandPlayV1,
    BaseCreatureV1,
    CommanderIdentityV1,
    CastInstantV1,
    CastCreatureV1,
    CreatureTargetV1,
    TappedPermanentTargetV1,
    PowerFilteredRemovalV1,
    UntapPermanentV1,
    OptionalObjectTargetV1,
    TapPermanentV1,
    ActivatedTapPermanentV1,
    ActivatedCreatureTapV1,
    TapSourceDestroyV1,
    TapSourceUntapCreatureV1,

    ActivatedPermanentOwnerHandV1,
    ActivatedArtifactDrawV1,
    OwnerHandMoveV1,
    PermanentOwnerHandMoveV1,
    CastSorceryV1,
    OwnerLibraryTopMoveV1,
    ActivatedAbilityV1,
    SacrificeSourceCostV1,
    ControllerDrawV1,

    FixedMillProgramV1,

    ControllerCountedDrawV1,

    ControllerDiscardV1,
    OpponentTargetV1,
    TargetPlayerSacrificeCreatureV1,
    StackSpellTargetV1,
    StackAbilityTargetV1,
    CounterStackObjectV1,
    RetargetStackObjectV1,
    RegenerationShieldV1,
    ResolvedMoveReplacementV1,
    /// CR 705: a resolving coin flip settled by the match's seeded sampler.
    CoinFlipV1,
    /// CR 706: a resolving die roll settled by the match's seeded sampler.
    DiceRollV1,
    /// CR 608.2d: objects of a public zone selected at random as the
    /// instruction resolves, by the match's seeded sampler.
    RandomChoiceV1,
    /// CR 701.38a-b: a resolving vote over two named words, cast in turn
    /// order and read by its tally.
    VoteV1,

    ControlledCreatureSpellCopyV1,
    TapSourceCostV1,
    PayLifeCostV1,
    ManaActivationCostV1,

    DiscardSourceCostV1,
    ExileSourceCostV1,
    ChosenObjectCostV1,
    VehicleV1,
    AnyDamageTargetV1,

    PlayerOrPlaneswalkerTargetV1,
    AnyPlayerTargetV1,
    NoncombatDamageV1,
    LifeGainV1,
    LifeLossV1,
    KernelControlV1,
    ResolutionObjectChoiceV1,
    TargetCharacteristicsV1,
    OptionalTargetGroupV1,
    /// CR 115.3, 601.2c: one occurrence announces exactly N distinct objects.
    CountedTargetGroupV1,
    TriggeredAbilityV1,
    SelfEntersBattlefieldV1,
    OtherCreatureEntersBattlefieldV1,

    EntryGraveyardExileV1,

    ControlledLandEntryV1,

    CreatureDiesV1,
    SelfDiesV1,
    InterveningIfV1,
    /// CR 603.2: an admitted event pattern outside the reviewed event rows.
    EventTriggerV1,
    /// CR 603.8: a state trigger.
    StateTriggerV1,
    /// CR 603.2: a turn ordinal or "triggers only once each turn", read from
    /// the public per-turn ledger.
    TriggerTurnHistoryV1,
    /// CR 603.2: a printed "while" gate on the trigger event, read once as
    /// the event occurs and never again at resolution.
    TriggerEventConditionV1,
    ResolutionTriggerV1,

    ModalChoiceV1,

    DefenderV1,
    FlyingV1,
    ReachV1,
    VigilanceV1,
    HasteV1,
    LifelinkV1,
    DeathtouchV1,
    IndestructibleV1,

    ActivatedSourceKeywordGrantV1,
    TrampleV1,
    FirstStrikeV1,
    DoubleStrikeV1,
    MenaceV1,
    FightV1,
    PopulateV1,
    /// CR 702.25a: the flanking marker and its block-pair trigger.
    FlankingV1,
    /// CR 702.147a: decayed's block restriction and attack trigger.
    DecayedV1,
    PlayerCountersV1,
    ProliferateV1,
    CreatureTokensV1,
    MultiTypeCreatureTokensV1,
    PlusOneCountersV1,
    /// CR 122.1a, 122.3, 704.5q: -1/-1 counters and their annihilation.
    MinusOneCountersV1,
    /// CR 122.1b, 613.1f, 613.7c: keyword counters in layer 6.
    KeywordCountersV1,
    /// CR 122.1d: stun counters replace untapping.
    StunCountersV1,
    /// CR 122.1c: shield counters replace a destroy and prevent damage.
    ShieldCountersV1,
    /// CR 701.19b, 702.89a: a static ability replaces a destruction.
    StaticDestructionReplacementV1,
    /// CR 122.1h: finality counters exile instead of a graveyard.
    FinalityCountersV1,
    SagaV1,
    /// CR 122.1: counters without rules meaning, read by their cards.
    NamedCountersV1,

    DestroyCreatureV1,
    GraveyardRecursionV1,

    OwnGraveyardCardReturnV1,
    GraveyardCardTargetV1,
    SearchLibraryTopV1,
    SearchSplitBasicLandsV1,
    OwnerLibraryBottomMoveV1,
    OwnerLibraryShuffleMoveV1,
    /// CR 608.2c-d: choose cards of your hand or graveyard while resolving.
    ResolutionCardChoiceV1,

    CreatureAnthemV1,
    ContinuousStaticsV1,
    RuleStaticsV1,
    /// CR 113.10, 613.1f: a battlefield static grants quoted mana abilities.
    GrantedManaAbilitiesV1,
    /// CR 113.10a, 602.1, 201.5a: a battlefield static grants quoted
    /// activated abilities that use the stack.
    GrantedActivatedAbilitiesV1,

    TargetPlayerDrawV1,
    AttachmentsV1,
    PermanentRemovalV1,
    SacrificeV1,
    FixedArtifactSacrificeCostV1,
    BoardWipesV1,
    SelfSpellProtectionV1,
    StackActionRestrictionV1,
    /// CR 406.3, 611.2a-b: exile library cards and permit playing them.
    ExilePlayPermissionV1,
    /// CR 608.2g, 305.2a: cast or play cards while an instruction resolves.
    ResolutionCastV1,
    GraveyardPlayPermissionV1,
    LibraryTopPermissionV1,
    PlayerAttachmentsV1,
    LinkedZoneReturnV1,
    PlayerDesignationV1,
    /// CR 701.57a, 702.85a: exile library cards one at a time until an
    /// exiled card matches.
    LibraryExileUntilV1,
    AnnouncedXDrawV1,
    AnnouncedXEffectsV1,

    TargetPlayerDiscardV1,
    RandomPlayerDiscardV1,

    // Admitted by `composition`, not by a whole-card family. A plain comment:
    // a documented variant would change the published enum schema shape.
    ComposedAbilityV1,
    // CR 707.2, 707.8a, 708.2: a token copy of a battlefield permanent not
    // proved a token, or of an ability's source as it last existed (CR
    // 608.2h; `kir::copy_capabilities`).
    PermanentCopyTokensV1,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum FunctioningZone {
    Hand,
    Graveyard,
    Battlefield,
    Stack,
    /// CR 702.62a: the abilities of a card in exile, such as suspend's
    /// triggered abilities.
    Exile,
    /// CR 114.4: an emblem's abilities, admitted only inside
    /// `Verb::CreateEmblem`.
    Command,
    /// Reserved for the source card's own graveyard-move replacement and
    /// characteristic-defining abilities (CR 604.3).
    Any,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Chooser {
    Controller,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum EvaluationStage {
    Announcement,
}
/// CR 101.4c, 400.2: what the effect that follows does to an announced pick
/// among public objects, named by the stage that collects it. `Kept` is
/// excluded from that effect, which is not always sacrifice. A new public
/// stage (exile, return, tap, counters) adds its own variant.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PickFate {
    Kept,
    Sacrificed,
}
/// CR 112.1, 113.1c, 115.1: the sorts of objects that may be targets on the
/// stack. An activated mana ability never becomes a stack object (CR 605.3b).
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum StackTargetClass {
    Spell,
    ActivatedAbility,
    TriggeredAbility,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum TargetDomain {
    PlayerGraveyardCards {
        owner_slot: u32,
        maximum: u8,
    },
    BattlefieldPermanent,
    ControlledBattlefieldPermanent,
    OwnGraveyardCreatureCard,
    OwnGraveyardCard,
    /// CR 404.1: a card in any graveyard, or only an opponent's.
    GraveyardCard {
        opponents_only: bool,
    },
    OpponentPlayer,
    Stack {
        classes: Vec<StackTargetClass>,
        /// A restriction on the spell alternative (CR 115.1, 202.3).
        /// Ability alternatives have no spell characteristics.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        predicate: Option<kir::Pred>,
        /// CR 115.7a: exact number of targets announced by the spell.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        target_count: Option<u32>,
    },
    /// CR 109.2–b, 115.2b: one spell on the stack or one permanent
    /// on the battlefield. A TargetSpec filter describes the permanent arm.
    StackOrBattlefield,
    /// CR 115.4: creatures, players, planeswalkers and battles. The closed
    /// scenario admits creature, player and planeswalker inhabitants.
    AnyDamageTarget,
    PlayerOrPlaneswalker,
    AnyPlayer,
}

impl TargetDomain {
    pub fn is_player(&self) -> bool {
        matches!(self, Self::AnyPlayer | Self::OpponentPlayer)
    }

    pub fn is_battlefield_permanent(&self) -> bool {
        matches!(
            self,
            Self::BattlefieldPermanent | Self::ControlledBattlefieldPermanent
        )
    }

    pub fn stack_spells() -> Self {
        Self::Stack {
            classes: vec![StackTargetClass::Spell],
            predicate: None,
            target_count: None,
        }
    }

    pub fn stack_abilities() -> Self {
        Self::Stack {
            classes: vec![
                StackTargetClass::ActivatedAbility,
                StackTargetClass::TriggeredAbility,
            ],
            predicate: None,
            target_count: None,
        }
    }

    pub fn stack_allows(&self, class: StackTargetClass) -> bool {
        matches!(self, Self::Stack { classes, .. } if classes.contains(&class))
    }

    /// CR 608.2h: a target whose current or last-known controller the
    /// resolving frame records: a battlefield permanent, or a spell or
    /// ability on the stack. A stack-or-battlefield target records none.
    pub fn records_controller(&self) -> bool {
        self.is_battlefield_permanent() || matches!(self, Self::Stack { .. })
    }
}
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TargetSpec {
    pub slot: u32,
    pub selection_id: String,
    pub chooser: Chooser,
    pub stage: EvaluationStage,
    pub domain: TargetDomain,
    #[serde(default, skip_serializing_if = "TargetAnnouncement::is_empty")]
    pub announcement: TargetAnnouncement,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filter: Option<PermanentFilter>,
}
/// Additional constraints on the choice ordered by CR 601.2c (CR 115.3).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TargetAnnouncement {
    /// "Up to one" allows the slot to be left empty (CR 601.2c).
    #[serde(default, skip_serializing_if = "is_false")]
    pub optional: bool,
    /// Earlier slots that "other" requires to name distinct objects (CR 115.3).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub distinct_from: Vec<u32>,
}

impl TargetSpec {
    /// CR 109.2a, 608.2b: the slot must name a creature card in a graveyard.
    pub fn graveyard_creature(&self) -> bool {
        self.domain == TargetDomain::OwnGraveyardCreatureCard
            || (matches!(
                self.domain,
                TargetDomain::GraveyardCard { .. } | TargetDomain::OwnGraveyardCard
            ) && self
                .filter
                .as_ref()
                .is_some_and(PermanentFilter::requires_creature))
    }

    /// CR 702.5a, 303.4a/c/e: an Aura's enchant restriction. A player, or
    /// permanent criteria the game decides exactly from a permanent's
    /// current characteristics and controller each time it checks them,
    /// with the Aura's controller as "you": card types, supertypes, colors
    /// and subtypes, their negations and one-term alternatives. Status,
    /// stats and history are not restrictions an attachment keeps.
    pub fn is_enchant_restriction(&self) -> bool {
        fn kind(kind: &CardKind) -> bool {
            !matches!(kind, CardKind::Instant | CardKind::Sorcery)
        }
        fn term(atom: &kir::Atom) -> bool {
            match atom {
                kir::Atom::Type { kind: k } => kind(k),
                kir::Atom::Legendary
                | kir::Atom::NotLegendary
                | kir::Atom::Basic
                | kir::Atom::NotBasic
                | kir::Atom::Color { .. }
                | kir::Atom::Subtype { .. }
                | kir::Atom::NotSubtype { .. } => true,
                _ => false,
            }
        }
        let permanent = |f: &PermanentFilter, controlled: bool| {
            f.types.iter().all(kind)
                && f.non_types.iter().all(kind)
                && !(controlled && f.opponent)
                && !f.tapped
                && f.power.is_none()
                && f.predicate.iter().flat_map(|p| &p.0).all(|atom| match atom {
                    kir::Atom::AnyOf { alternatives } => {
                        alternatives.len() > 1
                            && alternatives
                                .iter()
                                .all(|alternative| matches!(alternative.0.as_slice(), [one] if term(one)))
                    }
                    atom => term(atom),
                })
        };
        match (&self.domain, &self.filter) {
            (TargetDomain::AnyPlayer, None) => true,
            (TargetDomain::BattlefieldPermanent, Some(filter)) => permanent(filter, false),
            (TargetDomain::ControlledBattlefieldPermanent, Some(filter)) => permanent(filter, true),
            _ => false,
        }
    }
}

impl TargetAnnouncement {
    fn is_empty(&self) -> bool {
        self == &Self::default()
    }
}
/// Finite CR 115 filters; an empty type set means any permanent. Types are
/// alternatives; exclusions, controller and tapped restrictions are intersections.
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PermanentFilter {
    pub types: Vec<CardKind>,
    pub non_types: Vec<CardKind>,
    pub non_colors: Vec<Color>,
    pub opponent: bool,
    /// Require the current battlefield incarnation to be tapped (CR 110.5,
    /// 601.2c, 608.2b). False imposes no tap-status restriction.
    #[serde(default, skip_serializing_if = "is_false")]
    pub tapped: bool,
    /// Derived creature power at target selection and resolution (CR 601.2c, 608.2b).
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "power_filtered_removal::deserialize_power"
    )]
    #[schemars(with = "CreaturePowerFilter")]
    pub power: Option<CreaturePowerFilter>,
    /// Additional fixed characteristic tests at announcement and resolution.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub predicate: Option<kir::Pred>,
}

impl PermanentFilter {
    /// The explicit type alternatives must require a creature (CR 601.2c).
    /// A subtype alone may also name a kindred permanent (CR 308.2).
    pub fn requires_creature(&self) -> bool {
        self.types == [CardKind::Creature]
    }

    fn is_unqualified_creature(&self) -> bool {
        self.requires_creature()
            && self.non_types.is_empty()
            && self.non_colors.is_empty()
            && !self.opponent
            && !self.tapped
            && self.power.is_none()
            && self.predicate.is_none()
    }
}
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "comparison", rename_all = "snake_case", deny_unknown_fields)]
pub enum CreaturePowerFilter {
    AtLeast { value: Quantity },
    AtMost { value: Quantity },
}
// Tagged operations are deliberate; unknown variants and fields reject.
// https://serde.rs/enum-representations.html
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Instruction {
    /// One Kernel IR node. `kir::check` is its whole admission decision and
    /// the core kernel interpreter its only executor.
    Kernel { node: kir::Node, source_block: u32 },
}
impl Instruction {
    /// CR 702.84a: the source form of a move with entry effects.
    pub fn is_entry_effect_move(&self) -> bool {
        matches!(
            self.verb(),
            Some(kir::Verb::Move {
                what: kir::SetExpr::One {
                    object: kir::Ref::Source
                },
                to: kir::Destination::BattlefieldWithEffects { .. },
            })
        )
    }

    /// CR 400.7j, 603.7c: the delayed body follows one battlefield
    /// move and any continuous effects on the way, joined or separate.
    pub fn captures_battlefield_move(range: &[Self], block: u32) -> bool {
        use kir::{Node, Verb};
        let Some((Self::Kernel { node, source_block }, later)) = range.split_first() else {
            return false;
        };
        let nodes = match node {
            Node::Seq(nodes) => nodes.as_slice(),
            _ => std::slice::from_ref(node),
        };
        let Some((Node::Do(verb @ Verb::Move { .. }), rest)) = nodes.split_first() else {
            return false;
        };
        *source_block == block
            && kir::battlefield_producer(verb, &[])
            && rest
                .iter()
                .all(|node| matches!(node, Node::Do(Verb::Continuous { .. })))
            && later.iter().all(|i| {
                i.source_block() == block && matches!(i.verb(), Some(Verb::Continuous { .. }))
            })
    }

    /// CR 111.1, 707.2: the recipes at the token's recorded node.
    /// Copies also carry the chosen original, so they may be nested
    /// under an object choice such as populate (CR 701.36a).
    pub fn token_parts_at(&self, path: &[u32]) -> Option<&[kir::TokenPart]> {
        let Self::Kernel { node, .. } = self;
        let kir::Node::Do(kir::Verb::CreateTokens { parts, .. }) = node.at(path)? else {
            return None;
        };
        (kir::TokenPart::sole_copy(parts).is_some()
            || node.performed_once_at(path).is_some()
            || node.repeated_recipe_at(path).is_some())
        .then_some(parts)
    }

    /// CR 111.1, 603.7c: the unique creation by the controller in this
    /// action, including a single batch distributed over a player set.
    pub fn controller_creation(&self) -> Option<(&[u32], &[kir::TokenPart])> {
        use kir::Node;
        let Self::Kernel { node, .. } = self;
        let path: &[u32] = match node {
            Node::Do(_) => &[],
            _ if node.distributes_selection() => &[0, 0],
            Node::ForEach {
                over: kir::Domain::Players { .. },
                body,
                ..
            } if matches!(**body, Node::Seq(_)) => &[0, 0],
            _ if node.distributes_tokens() => &[0],
            _ => return None,
        };
        match node.performed_once_at(path)? {
            Node::Do(kir::Verb::CreateTokens {
                controller, parts, ..
            }) if controller.is_you() => Some((path, parts)),
            _ => None,
        }
    }

    /// One kernel verb as an instruction.
    pub fn act(verb: kir::Verb, source_block: u32) -> Self {
        Self::Kernel {
            node: kir::Node::Do(verb),
            source_block,
        }
    }
    /// CR 111.1: "you" in `context` create `count` tokens of `token`.
    pub fn create_tokens(
        context: kir::Context,
        count: u32,
        token: kir::TokenSpec,
        source_block: u32,
    ) -> Self {
        Self::act(
            kir::Verb::CreateTokens {
                controller: kir::PlayerExpr::you(context),
                parts: vec![kir::TokenPart {
                    count: kir::Amount::fixed(i64::from(count)),
                    token,
                }],
                tapped: false,
                attacking: None,
            },
            source_block,
        )
    }
    /// CR 611.2c, 613.4c, 514.2: `what` gets +`power`/+`toughness` until end
    /// of turn.
    pub fn pump(
        what: kir::SetExpr,
        power: Quantity,
        toughness: Quantity,
        source_block: u32,
    ) -> Self {
        Self::act(
            kir::Verb::Continuous {
                what,
                changes: vec![kir::Change::PowerToughness {
                    power: kir::Amount::Fixed { value: power },
                    toughness: kir::Amount::Fixed { value: toughness },
                }],
                until: kir::Until::EndOfTurn,
            },
            source_block,
        )
    }
    /// The set, power and toughness of a kernel end-of-turn pump.
    pub fn pumped(&self) -> Option<(&kir::SetExpr, &Quantity, &Quantity, u32)> {
        match self {
            kernel!(Continuous {
                what,
                changes,
                until: kir::Until::EndOfTurn,
            } @ block) => match changes.as_slice() {
                [
                    kir::Change::PowerToughness {
                        power: fixed!(power),
                        toughness: fixed!(toughness),
                    },
                ] => Some((what, power, toughness, *block)),
                _ => None,
            },
            _ => None,
        }
    }
    /// CR 701.8: destroy the target of `slot` (CR 701.19c when
    /// `regeneration_forbidden`).
    pub fn destroy_target(slot: u32, regeneration_forbidden: bool, source_block: u32) -> Self {
        Self::act(
            kir::Verb::Destroy {
                what: kir::SetExpr::target(slot),
                regeneration_forbidden,
            },
            source_block,
        )
    }
    /// The slot, optionality, regeneration prohibition and block of a destroy
    /// of one announced target.
    pub fn target_destroy(&self) -> Option<(u32, bool, bool, u32)> {
        let Self::Kernel { node, source_block } = self;
        let (body, optional) = match node {
            kir::Node::Optional {
                chooser,
                up_to: false,
                node,
            } if chooser.is_you() => (node.as_ref(), true),
            _ => (node, false),
        };
        let kir::Verb::Destroy {
            what:
                kir::SetExpr::One {
                    object: kir::Ref::Target { slot },
                },
            regeneration_forbidden,
        } = body.verb()?
        else {
            return None;
        };
        Some((*slot, optional, *regeneration_forbidden, *source_block))
    }
    /// CR 400.3: move the target of `slot` to `to`.
    pub fn move_target(slot: u32, to: kir::Destination, source_block: u32) -> Self {
        Self::act(
            kir::Verb::Move {
                what: kir::SetExpr::target(slot),
                to,
            },
            source_block,
        )
    }
    /// CR 400.7j, 603.7c: this instruction exiles battlefield objects
    /// whose actual successors a later delayed return reads: an announced
    /// target (also "up to one"), several announced targets, or every
    /// battlefield match. Its outcome identifies the successors.
    pub fn battlefield_exile_set(&self, targets: &[TargetSpec]) -> bool {
        let Some(kir::Verb::Move {
            what,
            to: kir::Destination::Exile { .. },
        }) = self.verb()
        else {
            return false;
        };
        let battlefield = |slot: &u32| {
            targets.get(*slot as usize).is_some_and(|target| {
                matches!(
                    target.domain,
                    TargetDomain::BattlefieldPermanent
                        | TargetDomain::ControlledBattlefieldPermanent
                )
            })
        };
        match what {
            kir::SetExpr::One {
                object: kir::Ref::Target { slot },
            } => battlefield(slot),
            kir::SetExpr::Targets { slots } => !slots.is_empty() && slots.iter().all(battlefield),
            kir::SetExpr::Matching {
                zone: kir::ZoneExpr::Battlefield,
                ..
            } => true,
            _ => false,
        }
    }
    /// CR 701.26a: tap the target of `slot`.
    pub fn tap_target(slot: u32, source_block: u32) -> Self {
        Self::act(
            kir::Verb::Tap {
                what: kir::SetExpr::target(slot),
            },
            source_block,
        )
    }
    /// CR 701.26b: untap the target of `slot`.
    pub fn untap_target(slot: u32, source_block: u32) -> Self {
        Self::act(
            kir::Verb::Untap {
                what: kir::SetExpr::target(slot),
            },
            source_block,
        )
    }
    /// CR 701.26b: untap every land "you" in `context` control.
    pub fn untap_lands_you_control(context: kir::Context, source_block: u32) -> Self {
        Self::act(
            kir::Verb::Untap {
                what: kir::SetExpr::lands_you_control(context),
            },
            source_block,
        )
    }
    /// The verb of a single-verb kernel instruction.
    pub fn verb(&self) -> Option<&kir::Verb> {
        match self {
            Self::Kernel { node, .. } => node.verb(),
        }
    }
    pub fn source_block(&self) -> u32 {
        let Self::Kernel { source_block, .. } = self;
        *source_block
    }
}

/// Fixed-turn effects expire in the atomic cleanup action (CR 514.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Duration {
    UntilEndOfTurn,
}
/// CR 614.1a, 614.5: a quantity change a replacement makes to the
/// number of cards drawn, tokens created, counters put or life gained.
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "operation", rename_all = "snake_case", deny_unknown_fields)]
pub enum QuantityModification {
    /// "that many plus N"
    Add { amount: Quantity },
    /// CR 107.1b, 614.6: "that many minus N", with a floor of zero.
    Subtract { amount: Quantity },
    /// "twice/three times that many"
    Multiply { factor: Quantity },
    /// CR 614.1a, 614.10, 119.10: the event is replaced by nothing.
    Skip,
}
impl QuantityModification {
    pub fn validate(&self) -> Result<(), String> {
        let valid = match self {
            Self::Add { amount } | Self::Subtract { amount } => *amount > Quantity::zero(),
            Self::Multiply { factor } => *factor >= Quantity::from(2),
            Self::Skip => true,
        };
        if !valid {
            return Err("quantity modification parameter out of range".into());
        }
        Ok(())
    }
    pub fn apply(&self, value: &Quantity) -> Quantity {
        let mut result = value.clone();
        match self {
            Self::Add { amount } => result.add(amount),
            Self::Subtract { amount } => {
                result.subtract(amount);
                return result.max(Quantity::zero());
            }
            Self::Multiply { factor } => result.multiply(factor),
            Self::Skip => return Quantity::zero(),
        }
        result
    }
    /// Two changes commute exactly when they are of the same kind.
    pub fn commutes_with(&self, other: &Self) -> bool {
        matches!(
            (self, other),
            (Self::Add { .. }, Self::Add { .. })
                | (Self::Subtract { .. }, Self::Subtract { .. })
                | (Self::Multiply { .. }, Self::Multiply { .. })
                | (Self::Skip, Self::Skip)
        )
    }
}

pub use kir::StaticEffect;

#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StaticAbility {
    pub functioning_zone: FunctioningZone,
    pub effect: StaticEffect,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum CreatureRestriction {
    CantAttack,
    CantBlock,
    CantBeBlocked,
    CantAttackOrBlock,
}
/// Supported announcement timing; permissions are checked by the runtime.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SpellTiming {
    Instant,
    MainPhase,
}
/// Permanent resolution is distinct from an empty instruction program.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum SpellResolution {
    Instructions,
    Permanent,
}
/// CR 702.27a: the optional mana cost that changes successful spell completion.
pub const BUYBACK_COST: &str = "buyback";
/// CR 702.33a/c: the one linked kicker declaration of an admitted spell.
pub const KICKER_COST: &str = "kicker";
/// CR 702.157b: only one printed squad declaration is admitted per face.
pub const SQUAD_COST: &str = "squad";
/// CR 702.74a: the alternative cost whose payment makes the entering
/// permanent's controller sacrifice it.
pub const EVOKE_COST: &str = "evoke";
/// CR 702.109a: the alternative cost whose payment gives the permanent
/// haste and returns it to its owner's hand at the next end step.
pub const DASH_COST: &str = "dash";
/// CR 702.96a: the alternative cost that changes "target" to "each".
pub const OVERLOAD_COST: &str = "overload";
/// CR 702.137a: the alternative cost offered after an opponent lost life.
pub const SPECTACLE_COST: &str = "spectacle";
/// CR 702.146a: the cost to cast a transforming card's back face from its owner's graveyard.
pub const DISTURB_COST: &str = "disturb";
/// CR 118.9: a spell's own alternative cost printed as rules text ("you may
/// cast this spell without paying its mana cost", "you may [cost] rather
/// than pay this spell's mana cost") rather than as a keyword.
pub const PRINTED_ALTERNATIVE_COST: &str = "printed";
/// CR 702.138b: a cast from a graveyard with an escape ability.
pub const ESCAPE_COST: &str = "escape";

/// CR 702.138a: "Escape—[mana], Exile [N] other cards from your graveyard":
/// an alternative cost of a cast from its owner's graveyard.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EscapeCost {
    pub mana: ManaCost,
    #[schemars(range(min = 1))]
    pub exile_other: u32,
}
/// CR 702.33a/e: one source-bound optional cost declaration. The
/// identity names the exact archived keyword; conditions cannot link by position.
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OptionalCostDeclaration {
    pub identity: String,
    pub source_block: u32,
    pub terms: Vec<CostTerm>,
    /// CR 601.2b, 702.33c: the caster may announce this cost more than once.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub repeatable: bool,
    /// An effect of resolving a permanent spell whose alternative cost was paid.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub permanent_completion: Option<PermanentCompletion>,
    /// CR 601.2b: an alternative cost is offered only if this holds as the
    /// caster announces it, read once at [`kir::CondSite::SpellAnnouncement`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub condition: Option<kir::Cond>,
}

impl OptionalCostDeclaration {
    pub fn mana_only(&self) -> Option<&ManaCost> {
        match self.terms.as_slice() {
            [CostTerm::Mana { cost }] => Some(cost),
            _ => None,
        }
    }

    /// CR 118.9: the mana this declaration pays, beside any other terms.
    pub fn mana_term(&self) -> Option<&ManaCost> {
        self.terms.iter().find_map(|term| match term {
            CostTerm::Mana { cost } => Some(cost),
            _ => None,
        })
    }
}

/// CR 603.7c, 608.3: effects on the battlefield incarnation produced by the spell.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PermanentCompletion {
    pub grant_haste: bool,
    pub delayed: kir::Node,
}

#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SpellProgram {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub optional_additional_costs: Vec<OptionalCostDeclaration>,
    /// CR 601.2f–h: required printed additional costs on every cast.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub additional_costs: Vec<SpellCostTerm>,
    pub timing: SpellTiming,
    pub resolution: SpellResolution,
    pub functioning_zone: FunctioningZone,
    /// CR 115.3, 601.2b–c: cardinality of the sole announced occurrence.
    /// Its one target specification applies to every distinct chosen member.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub variable_target_count: Option<kir::VariableTargetCount>,
    /// CR 601.2d: the amount the sole target occurrence divides.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub division: Option<kir::Division>,
    pub targets: Vec<TargetSpec>,
    pub instructions: Vec<Instruction>,
}

impl SpellProgram {
    /// CR 601.2b, 601.2h: the printed additional cost's chosen objects.
    pub fn printed_cost_object(&self) -> Option<&ChosenObjectCost> {
        self.additional_costs
            .iter()
            .find_map(CostTerm::chosen_object)
    }

    pub fn printed_sacrifice(&self) -> Option<&ChosenObjectCost> {
        self.printed_cost_object()
            .filter(|cost| cost.action == ChosenCostAction::Sacrifice)
    }
}

/// CR 601.2b, 602.2b, 603.3c and 700.2a–d: one announcement or placement
/// chooses distinct modes. Each admitted selection is an ordinary program in
/// printed order with only its own target occurrences. Distinct selections
/// use a bitmask. Repeating selections use one-based ordinals of sorted
/// mode lists. Spells, activated and triggered abilities share the declaration.
/// https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ModalSpell {
    pub source_block: u32,
    pub min: u32,
    pub max: u32,
    pub labels: Vec<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub repeat: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode_cost: Option<ModeCost>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conditional_count: Option<ConditionalModeCount>,
    pub selections: BTreeMap<u8, SpellProgram>,
}

/// CR 601.2b, 700.2a: the inclusive range to use if the condition holds
/// while the spell's modes are announced.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ConditionalModeCount {
    pub condition: ModalCountCondition,
    pub min: u32,
    pub max: u32,
}

#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(untagged, deny_unknown_fields)]
pub enum ModalCountCondition {
    Board(kir::Cond),
    SelectedOptionalCost { optional_cost: String },
}

/// Cost added to the spell's total for its mode announcement (CR 601.2b,
/// 601.2f, 702.42, 702.120).
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "for", rename_all = "snake_case", deny_unknown_fields)]
pub enum ModeCost {
    All { terms: Vec<CostTerm> },
    EachBeyondFirst { terms: Vec<CostTerm> },
}

impl ModeCost {
    pub fn validate_terms(terms: &[CostTerm]) -> Result<(), String> {
        let refuse = |kind| Err(format!("cell:modal:mode_cost_term:{kind}"));
        match terms {
            [] => refuse("empty"),
            [CostTerm::Mana { cost }] => {
                if cost.generic.is_negative() || cost.colored.contains(&Color::C) {
                    return refuse("mana");
                }
                Ok(())
            }
            [
                CostTerm::Object {
                    cost: ObjectCost::Chosen(cost),
                },
            ] => {
                match cost.action {
                    ChosenCostAction::Tap | ChosenCostAction::Sacrifice => {}
                    ChosenCostAction::Discard => return refuse("discard"),
                    ChosenCostAction::Exile { .. } => return refuse("exile"),
                    ChosenCostAction::ReturnToHand => return refuse("return_to_hand"),
                    ChosenCostAction::Reveal => return refuse("reveal"),
                }
                if cost.minimum_power.is_some() {
                    return refuse("minimum_power");
                }
                if cost.another {
                    return refuse("another");
                }
                if !matches!(cost.fixed_count(), Some(1..)) {
                    return refuse("count");
                }
                if !cost.valid() {
                    return refuse("filter");
                }
                Ok(())
            }
            [CostTerm::TapSource] => refuse("tap_source"),
            [CostTerm::Object { .. }] => refuse("object_source"),
            [CostTerm::PayLife { .. }] => refuse("pay_life"),
            [CostTerm::RemovePlayerCounters { .. }] => refuse("remove_player_counters"),
            [CostTerm::RemoveSourceCounters { .. }] => refuse("remove_source_counters"),
            [CostTerm::RemoveChosenCounters { .. }] => refuse("remove_chosen_counters"),
            [CostTerm::Loyalty { .. }] => refuse("loyalty"),
            _ => refuse("multiple"),
        }
    }
}

impl ModalSpell {
    pub const MAX_MODES: usize = 5;

    pub fn masks(len: usize, min: u32, max: u32) -> impl Iterator<Item = u8> {
        let limit = if len <= Self::MAX_MODES {
            1u8 << len
        } else {
            0
        };
        (0..limit).filter(move |mask| (min..=max).contains(&mask.count_ones()))
    }

    pub fn choices(len: usize, min: u32, max: u32, repeat: bool) -> BTreeMap<u8, Vec<usize>> {
        if !repeat {
            return Self::masks(len, min, max)
                .map(|mask| {
                    (
                        mask,
                        (0..len).filter(|index| mask & (1 << index) != 0).collect(),
                    )
                })
                .collect();
        }
        // The reviewed repeat declaration chooses exactly three modes.
        // Five printed modes yield at most 35 different ordered lists.
        if len > Self::MAX_MODES || (min, max) != (3, 3) {
            return BTreeMap::new();
        }
        let mut choices = BTreeMap::new();
        for first in 0..len {
            for second in first..len {
                for third in second..len {
                    choices.insert(choices.len() as u8 + 1, vec![first, second, third]);
                }
            }
        }
        choices
    }

    pub fn announced_choices(&self) -> BTreeMap<u8, Vec<usize>> {
        let count = self.labels.len();
        let mut choices = Self::choices(count, self.min, self.max, self.repeat);
        if let Some(range) = &self.conditional_count {
            choices.extend(Self::choices(count, range.min, range.max, false));
        }
        if matches!(self.mode_cost, Some(ModeCost::All { .. })) && count <= Self::MAX_MODES {
            choices.insert((1 << count) - 1, (0..count).collect());
        }
        choices
    }

    /// The caller has already checked that the key names a selection.
    pub fn allows_selection(&self, key: u8, condition_holds: bool) -> bool {
        let Some(range) = &self.conditional_count else {
            return true;
        };
        let (min, max) = if condition_holds {
            (range.min, range.max)
        } else {
            (self.min, self.max)
        };
        (min..=max).contains(&key.count_ones())
    }

    /// CR 601.2f–h, 700.2g, 707.10: the selected modes fix the terms on the
    /// original cast. A copy inherits the announcement and pays nothing.
    pub fn selected_cost_terms(&self, mask: u8, is_copy: bool) -> Result<Vec<CostTerm>, String> {
        if is_copy {
            return Ok(vec![]);
        }
        let count = mask.count_ones();
        let (terms, copies) = match self.mode_cost.as_ref() {
            Some(ModeCost::All { terms }) if count as usize == self.labels.len() => (terms, 1),
            Some(ModeCost::EachBeyondFirst { terms }) if count > 1 => (terms, count - 1),
            _ => return Ok(vec![]),
        };
        let mut folded = terms.clone();
        for term in &mut folded {
            match term {
                CostTerm::Mana { cost } if copies > 1 => {
                    cost.generic.multiply(&Quantity::from(i64::from(copies)));
                    cost.colored = cost.colored.repeat(copies as usize);
                }
                CostTerm::Object {
                    cost: ObjectCost::Chosen(cost),
                } => {
                    let count = cost
                        .fixed_count()
                        .and_then(|count| count.checked_mul(copies))
                        .ok_or("cell:modal:mode_cost_term:count")?;
                    cost.count = CostQuantity::fixed(count);
                }
                _ => {}
            }
        }
        Ok(folded)
    }
}
/// CR 118.3, 122.1, 602.2b: remove this many counters of one kind from the source.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RemoveCounterCost {
    pub kind: kir::CounterKind,
    pub amount: CounterCostAmount,
}

/// CR 107.1c, 601.2b, 602.2b: a variable removal count is announced as
/// part of the activation. The fixed case retains its quantity encoding.
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(untagged, deny_unknown_fields)]
pub enum CounterCostAmount {
    Fixed(Quantity),
    Chosen { minimum: Quantity },
}
impl CounterCostAmount {
    pub fn minimum(&self) -> &Quantity {
        match self {
            Self::Fixed(amount) | Self::Chosen { minimum: amount } => amount,
        }
    }

    pub fn fixed(&self) -> Option<&Quantity> {
        match self {
            Self::Fixed(amount) => Some(amount),
            Self::Chosen { .. } => None,
        }
    }
}
impl RemoveCounterCost {
    pub(crate) fn valid(&self) -> bool {
        self.kind.admitted()
            && match &self.amount {
                CounterCostAmount::Fixed(amount) => *amount > Quantity::zero(),
                CounterCostAmount::Chosen { minimum } => *minimum >= Quantity::zero(),
            }
    }
}
/// The most fixed bundles a production lists or a fixed combination offers.
pub const MAX_MANA_BUNDLES: usize = 128;
/// CR 106.1, 106.4: the mana added by one resolving instruction.
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "mana", rename_all = "snake_case", deny_unknown_fields)]
pub enum ManaProduction {
    /// CR 106.1a, 605.3b, 608.2h: one simultaneous bundle of the colors present.
    EachColorAmong {
        set: kir::SetExpr,
    },
    Fixed {
        symbols: Vec<Color>,
    },
    /// CR 605.3b, 608.2h: add this bundle for each unit of the count
    /// read at the production step.
    Repeated {
        symbols: Vec<Color>,
        count: Box<kir::Amount>,
    },
    Bundles {
        options: Vec<Vec<Color>>,
    },
    /// CR 106.1a, 605.3b, 608.2h: `count` mana in any combination of
    /// `colors`, with the count read and the split chosen as the ability
    /// resolves ("Add X mana in any combination of {B} and/or {R}").
    Combination {
        colors: Vec<Color>,
        count: Box<kir::Amount>,
    },
    AnyColor,
    /// CR 607.2d: the linked public color chosen as the source entered.
    SourceChosenColor,
    CommanderColor,
    /// `amount` mana of one color its controller chooses from `colors` as
    /// the ability resolves (CR 106.1a, 605.3b): "Add {W} or {U}" and "Add
    /// three mana of any one color". With `source_chosen`, the linked
    /// color chosen as the source entered is also an option (CR 607.2d:
    /// "Add {G} or one mana of the chosen color"); like
    /// [`Self::SourceChosenColor`], such a choice is bound by
    /// [`Self::bind_color`] before anything adds or plans its mana. A
    /// count other than a fixed one is read at the production step (CR
    /// 608.2h): "Remove X ki counters: Add X mana of any one color".
    Choose {
        colors: Vec<Color>,
        amount: Box<kir::Amount>,
        #[serde(default, skip_serializing_if = "is_false")]
        source_chosen: bool,
    },
    /// CR 700.5, 605.3b: choose a color and add its current devotion in mana.
    ChooseDevotion {},
    /// CR 106.7: one mana of a type that a land controlled by `controller`
    /// could produce, chosen as the ability resolves. `colors_only` reads
    /// "any color" and excludes colorless; otherwise "any type".
    LandsCouldProduce {
        controller: ManaLandController,
        colors_only: bool,
    },
    /// CR 106.1b, 106.12a, 605.4a: one mana chosen from the types
    /// actually added by the production that triggered this ability.
    EventProducedType {},
    /// CR 614.15, 605.3b: a self-replacement changes the production before
    /// any mana is added. For CR 106.7 the same selection ignores costs.
    Instead {
        condition: ManaReplacementCondition,
        original: Box<ManaProduction>,
        replacement: Box<ManaProduction>,
    },
}
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "test", rename_all = "snake_case", deny_unknown_fields)]
pub enum ManaReplacementCondition {
    /// A count of controlled permanents using the audited board predicate.
    Controlled { condition: kir::Cond },
    /// Whether this ability's controller has played a land this turn.
    LandPlayedThisTurn,
}

impl ManaProduction {
    /// CR 106.1a: each split of `count` mana among `colors`, as sorted
    /// multisets in color order; none when there are more than `limit`.
    pub fn combinations(
        colors: &[Color],
        count: &Quantity,
        limit: usize,
    ) -> Option<Vec<Vec<Color>>> {
        fn collect(
            colors: &[Color],
            left: usize,
            split: &mut Vec<Color>,
            out: &mut Vec<Vec<Color>>,
            limit: usize,
        ) -> bool {
            if left == 0 {
                out.push(split.clone());
                return out.len() <= limit;
            }
            for (i, &color) in colors.iter().enumerate() {
                split.push(color);
                let more = collect(&colors[i..], left - 1, split, out, limit);
                split.pop();
                if !more {
                    return false;
                }
            }
            true
        }
        let mut out = vec![];
        let n = count.to_usize().filter(|n| *n <= limit)?;
        collect(colors, n, &mut Vec::with_capacity(n), &mut out, limit).then_some(out)
    }

    /// How the counters paid by this activation become mana: each unit the
    /// one repeated symbol or any color of a combination, or every unit one
    /// color chosen from a list (CR 106.1a, 107.3a, 602.2b).
    pub fn counter_removal_colors(&self) -> Option<CounterMana<'_>> {
        let (colors, count) = match self {
            Self::Repeated { symbols, count } if symbols.len() == 1 => {
                (CounterMana::EachOf(symbols), count)
            }
            Self::Combination { colors, count } => (CounterMana::EachOf(colors), count),
            Self::Choose {
                colors,
                amount,
                source_chosen: false,
            } => (CounterMana::OneOf(colors), amount),
            _ => return None,
        };
        matches!(
            count.as_ref(),
            kir::Amount::Var {
                of: kir::Ref::CostResult {
                    role: kir::StepRole::Amount
                }
            }
        )
        .then_some(colors)
    }

    /// Whether the production reads the source's entry color (CR 607.2d)
    /// and so needs [`Self::bind_color`] before use.
    pub fn reads_source_chosen(&self) -> bool {
        matches!(
            self,
            Self::SourceChosenColor
                | Self::Choose {
                    source_chosen: true,
                    ..
                }
        )
    }

    pub fn bind_color(&self, chosen: Option<Color>) -> Self {
        match self {
            Self::SourceChosenColor => Self::Fixed {
                symbols: chosen.into_iter().collect(),
            },
            Self::Choose {
                colors,
                amount,
                source_chosen: true,
            } => {
                let mut colors = colors.clone();
                if let Some(color) = chosen.filter(|color| !colors.contains(color)) {
                    colors.push(color);
                }
                match colors.as_slice() {
                    [color] => Self::Fixed {
                        symbols: vec![*color],
                    },
                    _ => Self::Choose {
                        colors,
                        amount: amount.clone(),
                        source_chosen: false,
                    },
                }
            }
            production => production.clone(),
        }
    }
}
/// The colors a mana activation's paid counters become
/// ([`ManaProduction::counter_removal_colors`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CounterMana<'a> {
    /// Each unit independently any of these colors.
    EachOf(&'a [Color]),
    /// Every unit the same color, chosen from these.
    OneOf(&'a [Color]),
}
impl<'a> CounterMana<'a> {
    pub fn colors(self) -> &'a [Color] {
        match self {
            Self::EachOf(colors) | Self::OneOf(colors) => colors,
        }
    }
}
/// Whose lands a "could produce" ability inspects, relative to the mana
/// ability's controller (CR 109.5, 102.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ManaLandController {
    You,
    Opponents,
}
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ManaAbility {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub restriction: Option<ManaActivationRestriction>,
    /// CR 602.5, 605.3a: "Activate only if"; one
    /// [`kir::Cond`] read as the activation begins, admitted by
    /// [`kir::check_cond`] at the activation site.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub condition: Option<kir::Cond>,
    pub costs: ActivationCost,
    /// CR 107.4e, 602.2b, 605.3a: two-color hybrid symbols of the mana
    /// cost, in printed order, each announced as one of its colors before
    /// the nested payment.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hybrid_mana: Vec<ColorHybridSymbol>,
    pub production: ManaProduction,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spend_restriction: Option<ManaUnitRule>,
    /// CR 605.1a, 605.3b: the ability's other printed instructions, Kernel
    /// nodes performed in order after the mana is added, while the ability
    /// resolves immediately and without the stack. A mana ability has no
    /// targets; [`kir::mana_rider`] admits each node.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub riders: Vec<kir::Node>,
    pub source_block: u32,
}
impl ManaAbility {
    pub fn taps_source(&self) -> bool {
        self.costs.taps_source()
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ManaActivationRestriction {
    OnceEachTurn,
}
/// CR 602.5b-d (2026-11-06): restrictions on an individual printed stack
/// activation. Sorcery timing uses the program's existing timing field.
/// https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ActivationRestriction {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window: Option<ActivationWindow>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub once_each_turn: bool,
    /// CR 602.5b: "Activate no more than [N] times each turn", N of at
    /// least two; once is `once_each_turn`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub times_each_turn: Option<u32>,
    /// CR 602.1b, 602.5: "Activate only if"; one
    /// [`kir::Cond`] read as the activation begins, admitted by
    /// [`kir::check_cond`] at the activation site.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub condition: Option<kir::Cond>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ActivationWindow {
    YourTurn,
    YourUpkeep,
    YourTurnBeforeAttackers,
    /// CR 506.1: any turn's combat phase, beginning of combat through end
    /// of combat.
    Combat,
    /// CR 511: any turn's end of combat step.
    EndOfCombat,
    /// CR 102.1: a turn whose active player is another player.
    NotYourTurn,
}
impl ActivationWindow {
    /// CR 506.1, 602.1b: the activation window lies inside a combat phase.
    pub fn only_in_combat(self) -> bool {
        match self {
            Self::Combat | Self::EndOfCombat => true,
            Self::YourTurn
            | Self::YourUpkeep
            | Self::YourTurnBeforeAttackers
            | Self::NotYourTurn => false,
        }
    }
}
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ActivatedAbility {
    pub functioning_zone: FunctioningZone,
    /// CR 107.3a, 107.3i, 602.2b: the number of `{X}` symbols the mana cost
    /// begins with. X is announced as the ability is activated, and each
    /// symbol adds it to the generic mana.
    #[serde(default, skip_serializing_if = "is_zero_u8")]
    pub x_mana: u8,
    /// CR 107.4e-f, 602.2b: two-color hybrid and single-color Phyrexian
    /// symbols of the mana cost, in printed order, each announced as one of
    /// its alternatives before targets.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hybrid_mana: Vec<ColorHybridSymbol>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub restriction: Option<ActivationRestriction>,
    pub cost: ActivationCost<kir::Amount>,
    pub program: SpellProgram,
    /// CR 602.2b, 700.2: a modal ability chooses its modes as it is
    /// activated; `program` then carries timing only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub modal: Option<ModalSpell>,
    /// CR 601.2f, 602.2b: "This ability costs [mana] more/less to activate",
    /// in printed order, locked into the total as the activation begins.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cost_changes: Vec<ActivationCostChange>,
    /// The keyword ability this is, for effects that name it ("equip
    /// abilities", "cycling abilities"); none for any other ability.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keyword: Option<ActivationKeyword>,
    /// CR 207.2c: the printed keyword or ability word ("Cycling", "Channel")
    /// a player sees for an ability that functions from hand or graveyard;
    /// none otherwise. No rules code reads `name`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

/// CR 702.6a, 702.29a, 702.29f: a keyword family an effect can name among
/// activated abilities. Typecycling abilities are cycling abilities.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ActivationKeyword {
    Crew,
    /// Named alongside Crew by a contribution, never an admitted activation.
    Saddle,
    Equip,
    Cycling,
}
/// CR 601.2f, 602.2b (2026-11-06): one printed change to an ability's own
/// activation cost. `multiplier` ("for each ...") and `condition` ("if ...")
/// are read from the source as a static ability reads them, once, as the
/// total cost is determined; increases apply before reductions, and generic
/// mana is never reduced below zero (CR 118.7d).
/// https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ActivationCostChange {
    pub change: kir::SpellCostChange,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub multiplier: Option<kir::Amount>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub condition: Option<kir::Cond>,
    /// CR 601.2c, 602.2b: the change applies only when some object target
    /// the activation chose is in this scope.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub targets: Option<kir::Scope>,
}
impl ActivationRestriction {
    /// CR 602.5b: how many times each turn one object may activate the
    /// ability, when limited.
    pub fn each_turn_limit(&self) -> Option<u32> {
        if self.once_each_turn {
            Some(1)
        } else {
            self.times_each_turn
        }
    }
}
impl ActivatedAbility {
    /// CR 107.3a, 602.2b: the activation announces an X, for `{X}` mana or
    /// a chosen-object count.
    pub fn announces_x(&self) -> bool {
        self.x_mana > 0 || self.cost.announces_x()
    }

    /// CR 506.1, 602.1b: the ability can be activated only during a combat
    /// phase.
    pub fn only_in_combat(&self) -> bool {
        self.restriction
            .as_ref()
            .and_then(|r| r.window)
            .is_some_and(ActivationWindow::only_in_combat)
    }
    /// CR 107.3a, 107.4e-f, 601.2f, 602.2b: the total mana cost of an
    /// activation: its fixed mana, each announced hybrid color (a 2-life
    /// Phyrexian payment adds none) and its announced X.
    pub fn announced_cost(&self, hybrid: &[HybridPayment], x: Option<&Quantity>) -> ManaCost {
        let mut total = self.cost.fixed_mana();
        for payment in hybrid {
            payment.add_to(&mut total);
        }
        total.generic.add(&x_part(self.x_mana, x));
        total
    }
    /// Executable versions of this ability's program: its selections when
    /// modal, otherwise the program itself.
    pub fn programs(&self) -> impl Iterator<Item = &SpellProgram> {
        modal_programs(&self.program, self.modal.as_ref())
    }
}
/// CR 603.2, 603.8: an ordinary triggered ability's event, and the intervening
/// "if" it checks when the event occurs and again as it resolves (CR 603.4).
/// [`kir::check_event`] admits the pattern and [`kir::check_cond`] at the
/// trigger site the condition.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum TriggerCondition {
    Event {
        pattern: kir::EventPattern,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        intervening_if: Option<kir::Cond>,
        /// CR 603.2: a condition of the triggering occurrence itself, read
        /// once as the event occurs: a turn ordinal, or a printed "while"
        /// ([`kir::check_trigger_gate`]). Never beside `intervening_if`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        match_if: Option<kir::Cond>,
        /// "This ability triggers only once each turn": each incarnation of
        /// the source triggers this ability at most once per turn (CR 400.7).
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        once_each_turn: bool,
        /// CR 603.2h: "[Instruction]. Do this only once each turn." The
        /// ability triggers only if its source's controller has not yet
        /// taken the indicated action, the program's one optional action,
        /// this turn; taking it spends the allowance.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        action_once_each_turn: bool,
        /// "[Event] during your turn": the event occurs while the ability's
        /// controller is the active player (CR 102.1, 500.1).
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        your_turn: bool,
    },
    /// CR 603.8: a state trigger. It triggers whenever the game state
    /// matches `condition`, read at [`kir::CondSite::Rule`] for the source,
    /// and not again while an instance of it from the same source
    /// incarnation is pending or on the stack.
    State { condition: kir::Cond },
}
impl TriggerCondition {
    /// An event with no intervening condition.
    pub fn on(pattern: kir::EventPattern) -> Self {
        Self::on_if(pattern, None)
    }
    /// CR 603.4: an event with an optional intervening "if".
    pub fn on_if(pattern: kir::EventPattern, intervening_if: Option<kir::Cond>) -> Self {
        Self::Event {
            pattern,
            intervening_if,
            match_if: None,
            once_each_turn: false,
            action_once_each_turn: false,
            your_turn: false,
        }
    }
    pub fn your_turn(&self) -> bool {
        matches!(
            self,
            Self::Event {
                your_turn: true,
                ..
            }
        )
    }
    pub fn once_each_turn(&self) -> bool {
        matches!(
            self,
            Self::Event {
                once_each_turn: true,
                ..
            }
        )
    }
    pub fn action_once_each_turn(&self) -> bool {
        matches!(
            self,
            Self::Event {
                action_once_each_turn: true,
                ..
            }
        )
    }
    /// CR 603.2: the triggering event; `None` for a state trigger (CR 603.8).
    pub fn event(&self) -> Option<&kir::EventPattern> {
        match self {
            Self::Event { pattern, .. } => Some(pattern),
            Self::State { .. } => None,
        }
    }
    /// CR 603.8: the state a state trigger watches.
    pub fn state(&self) -> Option<&kir::Cond> {
        match self {
            Self::Event { .. } => None,
            Self::State { condition } => Some(condition),
        }
    }
    /// The event's alternatives; none for a state trigger (CR 603.8).
    pub fn event_alternatives(&self) -> impl Iterator<Item = &kir::EventPattern> {
        self.event()
            .into_iter()
            .flat_map(kir::EventPattern::alternatives)
    }
    /// CR 506.1: the ability triggers only during a combat phase.
    pub fn only_in_combat(&self) -> bool {
        self.event().is_some_and(kir::EventPattern::only_in_combat)
    }
    pub fn intervening_if(&self) -> Option<&kir::Cond> {
        match self {
            Self::Event { intervening_if, .. } => intervening_if.as_ref(),
            Self::State { .. } => None,
        }
    }
    pub fn match_if(&self) -> Option<&kir::Cond> {
        match self {
            Self::Event { match_if, .. } => match_if.as_ref(),
            Self::State { .. } => None,
        }
    }
    /// The one condition read as the event occurs: the occurrence's own
    /// condition (CR 603.2) or the first read of an intervening "if"
    /// (CR 603.4). The executes tier admits at most one of them.
    pub fn match_condition(&self) -> Option<&kir::Cond> {
        self.match_if().or(self.intervening_if())
    }
    /// Stable reporting vocabulary, independent of the serde representation.
    pub fn reporting_key(&self) -> &'static str {
        self.event()
            .map_or("state", kir::EventPattern::reporting_key)
    }
}
/// Exact step predicates; delayed and conditional boundaries are excluded.
/// CR 503-507, 511-513: the beginning of the upkeep, draw, beginning of
/// combat, end of combat and end steps, and of the precombat and postcombat
/// main phases. Added main phases are postcombat main phases (CR 505.1a);
/// `SecondMain` is only the turn's second main phase (CR 505.1b).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum BeginningStep {
    PrecombatMain,
    Upkeep,
    Draw,
    End,
    BeginningOfCombat,
    EndOfCombat,
    PostcombatMain,
    SecondMain,
}
impl BeginningStep {
    /// CR 506.1: the step is part of a combat phase.
    pub fn in_combat(self) -> bool {
        match self {
            Self::BeginningOfCombat | Self::EndOfCombat => true,
            Self::PrecombatMain
            | Self::Upkeep
            | Self::Draw
            | Self::End
            | Self::PostcombatMain
            | Self::SecondMain => false,
        }
    }
}
/// CR 110.5: only battlefield permanents have tapped/untapped status.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum TapStatus {
    Tapped,
    Untapped,
}
impl TapStatus {
    pub fn matches(self, tapped: bool) -> bool {
        tapped == matches!(self, Self::Tapped)
    }
}
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TriggeredAbility {
    /// CR 715.2d, 715.4: the printed chapter of this ability.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chapter: Option<u32>,
    pub functioning_zone: FunctioningZone,
    pub condition: TriggerCondition,
    /// This mandatory stack program is placed by the rules, never cast or
    /// activated. Its existing Instant shape carries no timing permission.
    pub program: SpellProgram,
    /// CR 603.3c, 700.2: a modal trigger's modes are chosen as it is put on
    /// the stack; `program` then carries timing only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub modal: Option<ModalSpell>,
}
impl TriggeredAbility {
    /// CR 605.1b: an untargeted trigger of a mana ability that could add mana
    /// is itself a mana ability. The admitted immediate program is one output.
    pub fn immediate_mana_output(&self) -> Option<(&PlayerExpr, &ManaProduction)> {
        if !self
            .condition
            .event()
            .is_some_and(kir::EventPattern::taps_for_mana)
            || self.condition.intervening_if().is_some()
            || self.modal.is_some()
            || !self.program.targets.is_empty()
        {
            return None;
        }
        match self.program.instructions.as_slice() {
            [
                Instruction::Kernel {
                    node:
                        kir::Node::Do(kir::Verb::AddMana {
                            player,
                            production,
                            spend_restriction: None,
                            kept_until_end_of_turn: false,
                        }),
                    ..
                },
            ] if kir::immediate_trigger_mana_output(player, production) => {
                Some((player, production))
            }
            _ => None,
        }
    }

    /// Executable versions of this ability's program: its selections when
    /// modal, otherwise the program itself.
    pub fn programs(&self) -> impl Iterator<Item = &SpellProgram> {
        modal_programs(&self.program, self.modal.as_ref())
    }
}
/// CR 113.10a, 611.2a: an ability a resolving instruction grants: a quoted
/// one of a continuous change, or the cast trigger a spell rule gives.
#[derive(Clone, Copy, Debug)]
pub enum StepAbility<'a> {
    Granted(&'a kir::GrantedAbility),
    SpellTrigger(&'a TriggeredAbility),
    /// CR 114.4: a triggered ability of an emblem `Verb::CreateEmblem` makes.
    EmblemTrigger(&'a TriggeredAbility),
}
/// The abilities the instruction `verb` grants, in change order: none
/// unless it is a grant step (`Definition::grant_steps`).
pub fn grant_step_abilities(verb: &kir::Verb) -> impl Iterator<Item = StepAbility<'_>> {
    let triggers = match verb {
        kir::Verb::InstallRule {
            rule:
                kir::InstallableRule::SpellRule(kir::SpellRule {
                    gives: kir::SpellRuleGift::Trigger { ability },
                    ..
                }),
            ..
        } => vec![StepAbility::SpellTrigger(ability)],
        kir::Verb::CreateEmblem { triggered, .. } => {
            triggered.iter().map(StepAbility::EmblemTrigger).collect()
        }
        _ => vec![],
    };
    step_grants(verb).map(StepAbility::Granted).chain(triggers)
}
/// Whether `verb` is a grant step (`Definition::grant_steps`): it grants
/// an ability or makes an emblem, whose abilities a step index names.
fn is_grant_step(verb: &kir::Verb) -> bool {
    grant_step_abilities(verb).next().is_some() || matches!(verb, kir::Verb::CreateEmblem { .. })
}
/// CR 113.10a: the quoted abilities one resolving grant step gives, in
/// change order.
pub fn step_grants(verb: &kir::Verb) -> impl Iterator<Item = &kir::GrantedAbility> {
    let changes = match verb {
        kir::Verb::Continuous { changes, .. } => changes.as_slice(),
        _ => &[],
    };
    changes.iter().filter_map(|change| match change {
        kir::Change::GrantAbility { ability } => Some(ability),
        _ => None,
    })
}
fn modal_programs<'a>(
    base: &'a SpellProgram,
    modal: Option<&'a ModalSpell>,
) -> impl Iterator<Item = &'a SpellProgram> {
    std::iter::once(base)
        .filter(move |_| modal.is_none())
        .chain(modal.into_iter().flat_map(|m| m.selections.values()))
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SourceProvenance {
    pub printing_id: String,
    pub source_index: u32,
    pub source_sha256: String,
    pub ast_sha256: String,
    pub archive_manifest_sha256: String,
    pub parser_sha256: String,
    /// Exact compact archive subvalues, not executable text.
    pub source_json: String,
    pub abilities_json: String,
}
/// Exact printed source blocks and compiler index bindings, never executable text.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SourceLabels {
    pub text: String,
    pub blocks: Vec<String>,
    pub activated: Vec<u32>,
    pub triggered: Vec<u32>,
    pub mana: Vec<u32>,
    #[serde(default)]
    pub statics: Vec<u32>,
    /// CR 603.7, 603.12, 113.10: a block's own printed clause for a
    /// follow-up trigger or a quoted grant, sorted by `at`; a block with
    /// none shows its line.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub clauses: Vec<SourceClause>,
}
/// The printed text of one ability within its block.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SourceClause {
    pub at: ClauseAt,
    pub text: String,
}
/// Where a clause belongs on its face: a block's delayed or reflexive
/// trigger, or one grant change of a static ability or of a grant step
/// (`Definition::grant_steps`).
#[mtg_de::via_value(crate)]
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum ClauseAt {
    Followup { block: u32 },
    Static { static_ability: u32, change: u32 },
    Step { step: u32, change: u32 },
}
impl SourceLabels {
    /// The clause recorded at `at`.
    pub fn clause(&self, at: ClauseAt) -> Option<&str> {
        self.clauses
            .binary_search_by_key(&at, |clause| clause.at)
            .ok()
            .map(|i| self.clauses[i].text.as_str())
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum KeywordAbility {
    // CR 702.131b: static ascend on a permanent.
    Ascend,
    Flash,
    Hexproof,
    Shroud,
    Defender,
    Flying,
    Reach,
    Vigilance,
    Haste,
    Lifelink,
    Deathtouch,
    // CR 702.80, 702.90: these keywords determine the results of damage.
    // https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
    Wither,
    Infect,
    Indestructible,
    Trample,
    #[serde(rename = "first strike")]
    FirstStrike,
    #[serde(rename = "double strike")]
    DoubleStrike,
    Menace,
    Plainswalk,
    Islandwalk,
    Swampwalk,
    Mountainwalk,
    Forestwalk,
    ProtectionFromWhite,
    ProtectionFromBlue,
    ProtectionFromBlack,
    ProtectionFromRed,
    ProtectionFromGreen,
    // CR 702.16j: intrinsic battlefield protection from every source.
    // https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
    ProtectionFromEverything,
    // CR 702.13, 702.28, 702.31, 702.36, 702.118: evasion abilities that
    // restrict which creatures can block (and, for shadow, be blocked by).
    Intimidate,
    Shadow,
    Horsemanship,
    Fear,
    Skulk,
    // CR 702.25a: flanking is a triggered ability; this marker is what "a
    // creature without flanking" reads. Each printed instance is its own
    // trigger, and nothing grants or removes the marker alone.
    Flanking,
    // CR 702.147a: filters and block legality read this marker. Its
    // attack trigger is compiled alongside it.
    Decayed,
    // CR 702.62a-b: suspend's hand action and two exile triggers are
    // compiled abilities; this marker is what "suspended" and "has suspend"
    // read. A grant of suspend carries the triggers with it.
    Suspend,
}
impl<'de> Deserialize<'de> for KeywordAbility {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        // The executable schema publishes string keywords. Do not accept serde's
        // alternative externally-tagged unit-map spelling as an IR vocabulary.
        match String::deserialize(d)?.as_str() {
            "ascend" => Ok(Self::Ascend),
            "flash" => Ok(Self::Flash),
            "defender" => Ok(Self::Defender),
            "flying" => Ok(Self::Flying),
            "reach" => Ok(Self::Reach),
            "vigilance" => Ok(Self::Vigilance),
            "haste" => Ok(Self::Haste),
            "lifelink" => Ok(Self::Lifelink),
            "deathtouch" => Ok(Self::Deathtouch),
            "wither" => Ok(Self::Wither),
            "infect" => Ok(Self::Infect),
            "indestructible" => Ok(Self::Indestructible),
            "trample" => Ok(Self::Trample),
            "first strike" => Ok(Self::FirstStrike),
            "double strike" => Ok(Self::DoubleStrike),
            "menace" => Ok(Self::Menace),
            "plainswalk" => Ok(Self::Plainswalk),
            "islandwalk" => Ok(Self::Islandwalk),
            "swampwalk" => Ok(Self::Swampwalk),
            "mountainwalk" => Ok(Self::Mountainwalk),
            "forestwalk" => Ok(Self::Forestwalk),
            "protection_from_white" => Ok(Self::ProtectionFromWhite),
            "protection_from_blue" => Ok(Self::ProtectionFromBlue),
            "protection_from_black" => Ok(Self::ProtectionFromBlack),
            "protection_from_red" => Ok(Self::ProtectionFromRed),
            "protection_from_green" => Ok(Self::ProtectionFromGreen),
            "protection_from_everything" => Ok(Self::ProtectionFromEverything),
            "hexproof" => Ok(Self::Hexproof),
            "shroud" => Ok(Self::Shroud),
            "intimidate" => Ok(Self::Intimidate),
            "shadow" => Ok(Self::Shadow),
            "horsemanship" => Ok(Self::Horsemanship),
            "fear" => Ok(Self::Fear),
            "skulk" => Ok(Self::Skulk),
            "flanking" => Ok(Self::Flanking),
            "decayed" => Ok(Self::Decayed),
            "suspend" => Ok(Self::Suspend),

            other => Err(de::Error::unknown_variant(
                other,
                &[
                    "flash",
                    "defender",
                    "flying",
                    "reach",
                    "vigilance",
                    "haste",
                    "lifelink",
                    "deathtouch",
                    "wither",
                    "infect",
                    "indestructible",
                    "trample",
                    "first strike",
                    "double strike",
                    "menace",
                    "plainswalk",
                    "islandwalk",
                    "swampwalk",
                    "mountainwalk",
                    "forestwalk",
                    "protection_from_white",
                    "protection_from_blue",
                    "protection_from_black",
                    "protection_from_red",
                    "protection_from_green",
                    "protection_from_everything",
                    "hexproof",
                    "shroud",
                    "intimidate",
                    "shadow",
                    "horsemanship",
                    "fear",
                    "skulk",
                    "flanking",
                    "decayed",
                    "suspend",
                ],
            )),
        }
    }
}
/// CR 712.6a,c-e and 716.4: a two-part card has its front (or normal)
/// characteristics until its back face (or Adventure) is chosen for the
/// stack or battlefield, or the permanent transforms.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum CardFace {
    #[default]
    Front,
    Back,
    /// CR 702.102a-b: a split card with fuse cast from its owner's hand as
    /// both halves: one fused split spell with their combined characteristics.
    Fused,
}
impl CardFace {
    pub fn is_front(&self) -> bool {
        *self == Self::Front
    }
    /// CR 701.27a: the other face of a two-faced object.
    pub fn other(self) -> Self {
        match self {
            Self::Front => Self::Back,
            Self::Back => Self::Front,
            // CR 712.7: only a transforming permanent turns over; a fused
            // split spell has no other face.
            Self::Fused => Self::Fused,
        }
    }
}

/// How the two printed parts of one physical card relate (CR 712, 716).
/// <https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt>
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum FaceLayout {
    /// One printed face.
    #[default]
    Single,
    /// CR 712.3, 712.8b, 712.9: either face may be cast or played.
    ModalDoubleFaced,
    /// CR 712.2, 712.8, 712.11: cast and enters front face up; the
    /// permanent turns over only when it transforms (CR 701.27).
    Transforming,
    /// CR 716.3: cast normally or as its Adventure (the back part).
    Adventurer,
    /// CR 723.3: the inset is never a castable face.
    Preparation,
    /// CR 709.3–4: two spell halves on one card.
    Split,
}
impl FaceLayout {
    pub fn is_single(&self) -> bool {
        *self == Self::Single
    }
}

/// The printed keyword that lets a card be cast face down (CR 702.37a-b).
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum FaceDownKind {
    /// CR 702.37a: "Morph [cost]".
    Morph,
    /// CR 702.37b: "Megamorph [cost]"; a +1/+1 counter as it is turned face
    /// up for that cost.
    Megamorph,
}

/// CR 702.143c, 716.3d: the designation of a card exiled with a permission
/// to play it, which effects and players refer to. It names the permission's
/// origin; what the permission allows comes from the card's definition.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum ExileDesignation {
    /// CR 716.3d: on an adventure; its owner may cast the creature or play
    /// the card, never as the Adventure.
    Adventure,
    /// CR 702.143c-d: foretold; its owner may cast it for its foretell cost
    /// on a later turn.
    Foretold,
}

/// CR 116.2f-h: a special action exiling this card from its owner's hand
/// for `cost`, taken any time they have priority and `timing` allows.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct HandExileAction {
    pub cost: ManaCost,
    pub timing: HandExileTiming,
    pub exiled: HandExiled,
}

/// When the owner may take a [`HandExileAction`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum HandExileTiming {
    /// CR 702.143a: during their own turn.
    OwnersTurn,
    /// CR 702.62a, c: only if they could begin to cast this card by
    /// putting it onto the stack from their hand.
    CouldBeginToCast,
}

/// How the card is exiled by a [`HandExileAction`].
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "exiled", rename_all = "snake_case", deny_unknown_fields)]
pub enum HandExiled {
    /// CR 702.143a, c-d, 406.3: face down and foretold; on a later turn its
    /// owner may cast it from exile for `cast_cost` rather than its mana
    /// cost (CR 118.9).
    Foretold { cast_cost: ManaCost },
    /// CR 702.62a: face up, with `amount` counters of `counter` on it.
    WithCounters {
        counter: kir::CounterKind,
        amount: u32,
    },
}

impl HandExileAction {
    /// The designation the exiled card carries, if any.
    pub fn designation(&self) -> Option<ExileDesignation> {
        matches!(self.exiled, HandExiled::Foretold { .. }).then_some(ExileDesignation::Foretold)
    }

    /// The cost to cast the card from exile under its designation.
    pub fn cast_cost(&self) -> Option<&ManaCost> {
        match &self.exiled {
            HandExiled::Foretold { cast_cost } => Some(cast_cost),
            HandExiled::WithCounters { .. } => None,
        }
    }
}

/// CR 702.37a-b, e: "[Morph] [cost]": the card may be cast as a 2/2
/// face-down creature for {3} (CR 708.2a), and its controller may turn the
/// face-down permanent face up any time they have priority by paying `cost`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FaceDownCast {
    pub kind: FaceDownKind,
    pub cost: ManaCost,
}
impl FaceDownCast {
    /// CR 702.37a: the alternative cost of a face-down cast.
    pub fn cast_cost() -> ManaCost {
        ManaCost {
            generic: Quantity::from(3),
            colored: vec![],
        }
    }
}

/// CR 103.6: an action a card lets its owner take with it from their
/// opening hand after the mulligans, before the first turn.
/// https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum OpeningHandAction {
    /// CR 103.6a: the owner puts the card onto the battlefield.
    BeginOnBattlefield,
    /// CR 103.6b, 701.20a: the owner reveals the card from their hand, and
    /// `program` creates the printed delayed trigger, which they control.
    Reveal { program: SpellProgram },
}

#[mtg_de::via_value(crate)]
/// CR 709.5: the two synthesized lock states of a Room on the battlefield.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RoomStates {
    /// Neither half unlocked: the shared type line only; no name, mana cost,
    /// colour or rules text (CR 201.2a, 202.3a).
    pub locked: Definition,
    /// Both halves unlocked: the combined characteristics, the left half's
    /// abilities before the right half's (CR 709.4).
    pub unlocked: Definition,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Definition {
    /// How `back_face` relates to this front face.
    #[serde(default, skip_serializing_if = "FaceLayout::is_single")]
    pub layout: FaceLayout,
    /// The other printed part of a two-part card: a double-faced card's back
    /// face, an adventurer's Adventure, or a split card's right half. Only the root
    /// definition owns it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub back_face: Option<Box<Definition>>,
    /// CR 702.102b-d: a split card with fuse cast as both halves: the
    /// combined characteristics and the left half's instructions then the
    /// right half's, lowered as one program. Only a split root owns it, and
    /// [`Definition::faces`] never offers it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fused: Option<Box<Definition>>,
    /// CR 709.5, 709.5c: a Room's battlefield values with neither or both
    /// halves unlocked; one unlocked half is this root or `back_face`. Only
    /// a split root with a shared type line owns it, and
    /// [`Definition::faces`] never offers it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub room: Option<Box<RoomStates>>,
    /// Offline compiler-owned labels; absent on historical IR and synthetic definitions.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_labels: Option<SourceLabels>,
    /// CR 702.34a: "Flashback [cost]": this instant or sorcery may be cast
    /// from its owner's graveyard for this mana instead of its mana cost,
    /// and is exiled whenever it would leave the stack.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flashback: Option<ManaCost>,
    /// CR 601.2h, 702.34a, 702.133a: nonmana costs of the printed graveyard route.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub graveyard_costs: Vec<CostTerm>,
    /// CR 702.37a-b: the morph or megamorph ability of this card.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub face_down: Option<FaceDownCast>,
    /// CR 702.81a: this instant or sorcery may also be cast from its owner's
    /// graveyard by discarding a land card as an additional cost.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub retrace: bool,
    /// CR 702.127a: this split half may be cast from its owner's graveyard
    /// and only from a graveyard. A graveyard cast is exiled on stack departure.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub aftermath: bool,
    /// CR 702.138a: the escape cost of a cast from its owner's graveyard.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub escape: Option<EscapeCost>,
    /// CR 702.88a: rebound's stack-functioning static ability. When this
    /// spell, cast from its controller's hand, would go to the graveyard as
    /// it resolves, it is exiled instead and creates this delayed trigger,
    /// which captures the exiled card ([`kir::Node::rebound`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rebound: Option<kir::Node>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub delve: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub convoke: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub improvise: bool,
    /// CR 118.9, 601.2b: a printed alternative cost (evoke, CR 702.74a) the
    /// caster may announce instead of the mana cost when casting from hand
    /// or the command zone, or under a normal exile-cast permission when the
    /// alternative changes the program. Its identity names the keyword.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alternative_cost: Option<OptionalCostDeclaration>,
    /// Instructions and targets for the same spell when its alternative
    /// casting cost changes the rules text (CR 612, 702.96a).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alternative_spell: Option<SpellProgram>,
    /// CR 103.6: the action this card lets its owner take with it from
    /// their opening hand once the mulligans are done.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub opening_hand_action: Option<OpeningHandAction>,
    /// CR 116.2h: the special action exiling this card from its owner's hand.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hand_exile: Option<HandExileAction>,
    pub oracle_id: String,
    pub name: String,
    pub characteristics: Characteristics,
    pub intrinsic_zone: Option<FunctioningZone>,
    pub spell: Option<SpellProgram>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub modal_spell: Option<ModalSpell>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub activated: Vec<ActivatedAbility>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mana_abilities: Vec<ManaAbility>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub triggered: Vec<TriggeredAbility>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub static_abilities: Vec<StaticAbility>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub keywords: Vec<KeywordAbility>,
    /// CR 702.16a,g: one predicate per non-color protection ability.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub protection_qualities: Vec<kir::Pred>,
    pub capabilities: BTreeSet<Capability>,
    pub provenance: SourceProvenance,
}
impl Definition {
    /// CR 702.33d, 702.137a, 702.138b: a paid-cost identity this card's own casts can record.
    pub fn declares_paid_cost(&self, id: &str) -> bool {
        self.spell
            .iter()
            .flat_map(|s| &s.optional_additional_costs)
            .chain(&self.alternative_cost)
            .any(|c| c.identity == id)
            || (id == ESCAPE_COST && self.escape.is_some())
    }
    /// CR 107.3, 601.2b: casting this card announces X: its mana cost has
    /// at least one `{X}`.
    pub fn announces_x(&self) -> bool {
        self.characteristics.mana_cost_x > 0
    }

    /// CR 107.3a, 601.2b: casting this card announces an X for any of its
    /// costs: its mana cost or a required additional cost.
    pub fn cost_announces_x(&self) -> bool {
        self.announces_x()
            || self.spell.as_ref().is_some_and(|spell| {
                spell
                    .additional_costs
                    .iter()
                    .any(SpellCostTerm::announces_x)
            })
    }

    /// CR 107.3a, 107.3e, 601.2b: a cast trigger reads the X announced for
    /// the spell it names: this spell's own, or any spell whose mana cost
    /// contains `{X}`. Only printed triggers are checked against this
    /// definition (CR 107.3j).
    pub(crate) fn trigger_reads_x(&self, ability: &TriggeredAbility) -> bool {
        let Some(pattern) = ability.condition.event() else {
            return false;
        };
        self.entry_trigger_reads_x(ability)
            || (self.cost_announces_x()
                && ability.functioning_zone == FunctioningZone::Stack
                && pattern.casts_source())
            || pattern.casts_x_spell()
    }

    /// CR 107.3m: an ability that triggers when this permanent enters reads
    /// the X of the spell that became it as it resolved.
    /// https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
    pub fn entry_trigger_reads_x(&self, ability: &TriggeredAbility) -> bool {
        self.cost_announces_x()
            && ability.functioning_zone == FunctioningZone::Battlefield
            && ability.condition.event() == Some(&kir::EventPattern::self_enters())
    }

    pub fn can_cast_from_graveyard(&self) -> bool {
        self.flashback.is_some()
            || self.retrace
            || self.aftermath
            || self.escape.is_some()
            || self.has_graveyard_discard()
    }

    /// CR 118.9, 601.2f-h: the cost a play permission of this face states
    /// (a face has at most one graveyard permission).
    pub fn play_permission_cost(&self) -> Option<&kir::PermissionCost> {
        self.static_abilities
            .iter()
            .find_map(|ability| match &ability.effect {
                kir::StaticEffect::Rule {
                    rule: kir::StaticRule::PlayPermission { cost, .. },
                    ..
                } => cost.as_ref(),
                _ => None,
            })
    }

    /// CR 702.133a: this route uses printed mana and one unrestricted discard.
    pub fn has_graveyard_discard(&self) -> bool {
        self.flashback.is_none()
            && matches!(self.graveyard_costs.as_slice(), [term]
                if term.chosen_object().is_some_and(|cost| cost.action == ChosenCostAction::Discard))
    }

    pub fn face(&self, face: CardFace) -> Option<&Self> {
        match face {
            CardFace::Front => Some(self),
            CardFace::Back => self.back_face.as_deref(),
            CardFace::Fused => self.fused.as_deref(),
        }
    }

    /// The parts a player may choose to cast or play from a zone other than
    /// the battlefield (CR 702.146a, 709.3a, 712.8b, 712.9, 716.3).
    /// The permission check establishes the origin for the chosen face.
    pub fn faces(&self) -> impl Iterator<Item = CardFace> {
        let back = matches!(
            self.layout,
            FaceLayout::ModalDoubleFaced | FaceLayout::Adventurer | FaceLayout::Split
        ) && self.back_face.is_some()
            || self.transformed_cast_cost().is_some();
        std::iter::once(CardFace::Front).chain(back.then_some(CardFace::Back))
    }

    /// Printed characteristics of the card outside the stack (CR 709.4,
    /// 712.6a, 716.4). Spell proposals always look up the chosen face.
    pub fn card_characteristics(&self) -> std::borrow::Cow<'_, Characteristics> {
        let Some(right) = self
            .back_face
            .as_deref()
            .filter(|_| self.layout == FaceLayout::Split)
        else {
            return std::borrow::Cow::Borrowed(&self.characteristics);
        };
        let right = &right.characteristics;
        let mut both = self.characteristics.clone();
        both.mana_cost.generic.add(&right.mana_cost.generic);
        both.mana_cost.colored.extend(&right.mana_cost.colored);
        both.hybrid_mana.extend_from_slice(&right.hybrid_mana);
        both.mana_cost_x += right.mana_cost_x;
        both.colors.extend(&right.colors);
        both.colors.sort();
        both.colors.dedup();
        for kind in std::iter::once(&right.kind).chain(&right.additional_types) {
            if !both.has_type(*kind) {
                both.additional_types.push(*kind);
            }
        }
        for subtype in &right.subtypes {
            if !both.subtypes.contains(subtype) {
                both.subtypes.push(subtype.clone());
            }
        }
        both.legendary |= right.legendary;
        both.snow |= right.snow;
        std::borrow::Cow::Owned(both)
    }

    /// CR 712.7: only a nonmodal double-faced card's permanent transforms.
    pub fn transforms(&self) -> bool {
        self.layout == FaceLayout::Transforming && self.back_face.is_some()
    }

    /// CR 506.4, 701.27: the in-place transform executor supports faces
    /// that agree on creature status. A cast can change the face and type
    /// together because it creates a new incarnation.
    pub fn supports_permanent_face_change(&self) -> bool {
        self.transforms()
            && self.back_face.as_ref().is_some_and(|back| {
                self.characteristics.has_type(CardKind::Creature)
                    == back.characteristics.has_type(CardKind::Creature)
            })
    }

    pub fn transformed_cast_cost(&self) -> Option<&ManaCost> {
        self.alternative_cost
            .as_ref()
            .filter(|cost| cost.identity == DISTURB_COST && self.transforms())
            .and_then(OptionalCostDeclaration::mana_only)
    }

    /// Executable versions of the spell program. For a modal spell the base
    /// program carries timing and resolution; effects belong to selections.
    pub fn spell_programs(&self) -> impl Iterator<Item = &SpellProgram> {
        self.spell
            .iter()
            .filter(|_| self.modal_spell.is_none())
            .chain(
                self.modal_spell
                    .iter()
                    .flat_map(|modal| modal.selections.values()),
            )
            .chain(&self.alternative_spell)
    }

    /// CR 113.10a, 611.2a: every resolving instruction of this face that
    /// grants an ability (`grant_step_abilities`), in one fixed order: the
    /// face's own programs, then its statics' quoted grants and spell
    /// grants, then the abilities these instructions grant, each with its
    /// instruction's source block. A resolved grant names its instruction
    /// by position here (`ResolvedChange::GrantAbility`, a spell rule's
    /// trigger).
    pub fn grant_steps(&self) -> Vec<(u32, &kir::Verb)> {
        self.walk_programs().1
    }

    /// Every program of this face, those its grant steps give included,
    /// in `grant_steps`' order; the programs of delayed and reflexive
    /// triggers are within them.
    pub fn face_programs(&self) -> Vec<&SpellProgram> {
        self.walk_programs().0
    }

    fn walk_programs(&self) -> (Vec<&SpellProgram>, Vec<(u32, &kir::Verb)>) {
        let mut programs: Vec<&SpellProgram> = self
            .spell_programs()
            .chain(self.activated.iter().flat_map(ActivatedAbility::programs))
            .chain(self.triggered.iter().flat_map(TriggeredAbility::programs))
            .chain(self.static_granted().flat_map(|ability| match ability {
                kir::GrantedAbility::Activated(a) => a.programs().collect(),
                kir::GrantedAbility::Triggered(a) => a.programs().collect(),
                kir::GrantedAbility::Mana(_) => vec![],
            }))
            .chain(self.spell_granted().flat_map(TriggeredAbility::programs))
            .collect();
        programs.reverse();
        let (mut walked, mut steps) = (vec![], vec![]);
        while let Some(program) = programs.pop() {
            walked.push(program);
            let mut found = vec![];
            for Instruction::Kernel { node, source_block } in &program.instructions {
                node.each_node(&mut |node| {
                    if let kir::Node::Do(verb) = node
                        && is_grant_step(verb)
                    {
                        found.push((*source_block, verb));
                    }
                });
            }
            for (block, verb) in found {
                steps.push((block, verb));
                for ability in grant_step_abilities(verb) {
                    match ability {
                        StepAbility::Granted(kir::GrantedAbility::Activated(a)) => {
                            programs.extend(a.programs())
                        }
                        StepAbility::Granted(kir::GrantedAbility::Triggered(a))
                        | StepAbility::SpellTrigger(a)
                        | StepAbility::EmblemTrigger(a) => programs.extend(a.programs()),
                        StepAbility::Granted(kir::GrantedAbility::Mana(_)) => {}
                    }
                }
            }
        }
        (walked, steps)
    }

    /// CR 114.4: the static abilities this face's emblem steps give, in
    /// grant-step order.
    pub fn emblem_statics(&self) -> impl Iterator<Item = &StaticAbility> {
        self.grant_steps()
            .into_iter()
            .flat_map(|(_, verb)| match verb {
                kir::Verb::CreateEmblem { statics, .. } => statics.as_slice(),
                _ => &[],
            })
    }

    /// CR 113.10a: the quoted abilities this face's statics grant, in
    /// static and change order.
    fn static_granted(&self) -> impl Iterator<Item = &kir::GrantedAbility> {
        self.static_abilities
            .iter()
            .filter_map(|s| match &s.effect {
                kir::StaticEffect::Continuous { changes, .. } => Some(changes),
                _ => None,
            })
            .flatten()
            .filter_map(|change| match change {
                kir::Change::GrantAbility { ability } => Some(ability),
                _ => None,
            })
    }

    /// CR 113.10a: the activated abilities this face grants in quotes, by
    /// its statics and then its resolving instructions (`grant_steps`).
    pub fn granted_activated(&self) -> impl Iterator<Item = &ActivatedAbility> {
        self.static_granted()
            .chain(
                self.grant_steps()
                    .into_iter()
                    .flat_map(|(_, verb)| step_grants(verb)),
            )
            .filter_map(|ability| match ability {
                kir::GrantedAbility::Activated(a) => Some(a),
                _ => None,
            })
    }

    /// CR 113.10, 611.2a: the triggered abilities this face grants: in
    /// quotes or as a spell's cast keyword from its statics, in static and
    /// change order, then the spells' cast triggers its resolving
    /// instructions install (`InstallableRule::SpellRule`).
    pub fn granted_triggered(&self) -> impl Iterator<Item = &TriggeredAbility> {
        let mut granted: Vec<&TriggeredAbility> = self
            .static_granted()
            .filter_map(|ability| match ability {
                kir::GrantedAbility::Triggered(a) => Some(a),
                _ => None,
            })
            .chain(self.spell_granted())
            .collect();
        // CR 611.2a: the triggered abilities resolving instructions grant.
        granted.extend(
            self.grant_steps()
                .into_iter()
                .flat_map(|(_, verb)| grant_step_abilities(verb))
                .filter_map(|ability| match ability {
                    StepAbility::Granted(kir::GrantedAbility::Triggered(a))
                    | StepAbility::SpellTrigger(a)
                    | StepAbility::EmblemTrigger(a) => Some(a),
                    _ => None,
                }),
        );
        granted.into_iter()
    }

    /// CR 702.85a: the cast keywords this face's statics give spells, in
    /// static order (`StaticRule::SpellAbility`).
    fn spell_granted(&self) -> impl Iterator<Item = &TriggeredAbility> {
        self.static_abilities
            .iter()
            .filter_map(|s| match &s.effect {
                kir::StaticEffect::Rule {
                    rule:
                        kir::StaticRule::SpellAbility(kir::SpellAbilityGrant {
                            gives: kir::SpellRuleGift::Trigger { ability },
                            ..
                        }),
                    ..
                } => Some(ability),
                _ => None,
            })
    }

    pub fn requirements(&self) -> BTreeSet<Capability> {
        let mut set = BTreeSet::from([Capability::NormalLayoutV1, Capability::ComposedAbilityV1]);
        if self.characteristics.is_attachment() {
            set.insert(Capability::AttachmentsV1);
        }
        if self.characteristics.has_supported_aura_subtypes()
            && self.spell.as_ref().is_some_and(|spell| {
                spell
                    .targets
                    .first()
                    .is_some_and(|target| target.domain == TargetDomain::AnyPlayer)
            })
        {
            set.insert(Capability::PlayerAttachmentsV1);
        }
        match self.characteristics.kind {
            // CR 308.1: no independent cast capability. Admission rejects
            // Kindred as a primary type.
            CardKind::Kindred => {}
            CardKind::Land => {
                set.insert(Capability::LandPlayV1);
                if self.characteristics.basic {
                    set.insert(Capability::BasicLandManaV1);
                } else if !self.characteristics.subtypes.is_empty() {
                    set.insert(Capability::TypedNonbasicIntrinsicManaV1);
                }
            }
            CardKind::Creature => {
                set.extend([Capability::BaseCreatureV1, Capability::CastCreatureV1]);
                if self.characteristics.legendary {
                    set.insert(Capability::CommanderIdentityV1);
                }
            }
            CardKind::Artifact => {
                set.insert(Capability::CastArtifactV1);
            }
            CardKind::Planeswalker => {
                set.insert(Capability::PlaneswalkerV1);
            }
            CardKind::Enchantment => {
                set.insert(Capability::CastEnchantmentV1);
            }
            CardKind::Instant | CardKind::Sorcery => {
                set.insert(if self.characteristics.kind == CardKind::Instant {
                    Capability::CastInstantV1
                } else {
                    Capability::CastSorceryV1
                });
            }
        }
        for kind in &self.characteristics.additional_types {
            match kind {
                CardKind::Artifact if self.characteristics.kind != CardKind::Land => {
                    set.insert(Capability::CastArtifactV1);
                }
                CardKind::Enchantment => {
                    set.insert(Capability::CastEnchantmentV1);
                }
                _ => {}
            }
        }
        if self.modal_spell.is_some()
            || self.activated.iter().any(|a| a.modal.is_some())
            || self.triggered.iter().any(|a| a.modal.is_some())
        {
            set.insert(Capability::ModalChoiceV1);
        }
        if let Some(completion) = self
            .alternative_cost
            .as_ref()
            .and_then(|cost| cost.permanent_completion.as_ref())
        {
            set.extend(kir::node_capabilities(&completion.delayed));
            // The delayed node announces no targets of its own.
            kir::copy_capabilities(&[], &completion.delayed, &mut set);
        }
        if let Some(node) = &self.rebound {
            set.extend(kir::node_capabilities(node));
            kir::copy_capabilities(&[], node, &mut set);
        }
        for program in self.spell_programs() {
            add_program_requirements(&mut set, program);
        }
        // CR 601.2h: printed and permission-specific nonmana terms can
        // make the order of settlement a choice after mana is allocated.
        let phyrexian = self
            .characteristics
            .hybrid_mana
            .iter()
            .any(|symbol| symbol.colors.contains(&HybridPayment::PayTwoLife));
        let may_order = |printed: &[SpellCostTerm], mode: &[CostTerm]| {
            let count = printed
                .iter()
                .filter(|term| !matches!(term, SpellCostTerm::Mana { .. }))
                .count()
                + mode
                    .iter()
                    .filter(|term| !matches!(term, CostTerm::Mana { .. }))
                    .count();
            count
                + self.graveyard_costs.len().max(
                    self.play_permission_cost()
                        .map_or(0, |cost| cost.terms.len()),
                )
                > 1
                || phyrexian && (count != 0 || self.retrace || self.has_graveyard_discard())
        };
        let modal_terms = self.modal_spell.iter().flat_map(|modal| {
            modal.selections.iter().filter_map(|(&mask, program)| {
                let terms = modal.selected_cost_terms(mask, false).ok()?;
                Some((program, terms))
            })
        });
        if self
            .spell_programs()
            .any(|p| may_order(&p.additional_costs, &[]))
            || modal_terms
                .clone()
                .any(|(p, terms)| may_order(&p.additional_costs, &terms))
        {
            set.insert(Capability::OrderCostsV1);
        }
        if modal_terms.flat_map(|(_, terms)| terms).any(|term| {
            term.chosen_object()
                .is_some_and(|cost| cost.action == ChosenCostAction::Tap)
        }) {
            set.insert(Capability::ChosenObjectCostV1);
        }
        if self.characteristics.subtypes == ["Vehicle"] {
            set.insert(Capability::VehicleV1);
        }
        if !self.mana_abilities.is_empty() {
            set.insert(Capability::PermanentManaV1);
        }
        if self.mana_abilities.iter().any(|a| a.costs.can_order()) {
            set.insert(Capability::OrderCostsV1);
        }
        if self
            .mana_abilities
            .iter()
            .any(|a| a.costs.chosen().is_some())
        {
            set.insert(Capability::ChosenObjectCostV1);
        }
        for ability in &self.activated {
            set.insert(Capability::ActivatedAbilityV1);
            if activated_artifact_draw_ability(ability) {
                set.insert(Capability::ActivatedArtifactDrawV1);
            }
            if ability.programs().any(has_untap) {
                set.insert(Capability::TapSourceUntapCreatureV1);
            }
            if ability.programs().any(has_tap) {
                set.insert(if self.characteristics.kind == CardKind::Creature {
                    Capability::ActivatedCreatureTapV1
                } else {
                    Capability::ActivatedTapPermanentV1
                });
            }
            if ability.programs().any(has_permanent_owner_hand) {
                set.insert(Capability::ActivatedPermanentOwnerHandV1);
            }
            if ability.cost.0.as_slice() == [CostTerm::TapSource]
                && ability.programs().any(has_destroy_permanent)
            {
                set.insert(Capability::TapSourceDestroyV1);
            }
            let terms = &ability.cost;
            if terms.can_order()
                || (terms
                    .0
                    .iter()
                    .any(|term| !matches!(term, CostTerm::Mana { .. }))
                    && ability
                        .hybrid_mana
                        .iter()
                        .any(|symbol| symbol.colors.contains(&HybridPayment::PayTwoLife)))
            {
                set.insert(Capability::OrderCostsV1);
            }
            // Keep the individual qualification claims as they were before
            // the carrier was unified. Each claim names an existing surface.
            let capability = if let Some(chosen) = terms.chosen() {
                if chosen.action == ChosenCostAction::Sacrifice {
                    if chosen.fixed_count() != Some(1) {
                        set.insert(Capability::FixedArtifactSacrificeCostV1);
                    }
                    Capability::SacrificeV1
                } else {
                    Capability::ChosenObjectCostV1
                }
            } else if terms.has_source_object_cost(ChosenCostAction::Discard) {
                Capability::DiscardSourceCostV1
            } else if terms.exiles_source() {
                if ability.functioning_zone == FunctioningZone::Battlefield {
                    if terms.taps_source() {
                        set.insert(Capability::TapSourceCostV1);
                    }
                    if terms.mana().is_some() {
                        set.insert(Capability::ManaActivationCostV1);
                    }
                }
                Capability::ExileSourceCostV1
            } else if terms.tap_life_sacrifice() {
                set.extend([
                    Capability::TapSourceCostV1,
                    Capability::SacrificeSourceCostV1,
                ]);
                Capability::PayLifeCostV1
            } else {
                match terms.0.as_slice() {
                    [CostTerm::Mana { .. }] => Capability::ManaActivationCostV1,
                    [CostTerm::TapSource] => Capability::TapSourceCostV1,
                    [CostTerm::Loyalty { .. }] => Capability::PlaneswalkerV1,
                    [
                        CostTerm::Object {
                            cost:
                                ObjectCost::Source {
                                    action: ChosenCostAction::Sacrifice,
                                },
                        },
                    ] if self.characteristics.kind == CardKind::Creature => {
                        Capability::SacrificeSourceCostV1
                    }
                    _ => Capability::CompositeActivationCostV1,
                }
            };
            set.insert(capability);
            for program in ability.programs() {
                add_program_requirements(&mut set, program);
            }
        }
        for ability in &self.triggered {
            set.insert(Capability::TriggeredAbilityV1);
            set.extend(trigger_capabilities(ability));
            for program in ability.programs() {
                add_program_requirements(&mut set, program);
            }
        }
        if !self.protection_qualities.is_empty() {
            set.insert(Capability::QualityProtectionV1);
        }
        for keyword in &self.keywords {
            set.extend(intrinsic_keyword_capability(*keyword));
        }
        for ability in self.static_abilities.iter().chain(self.emblem_statics()) {
            set.insert(ability.effect.capability(self.characteristics.kind));
            if matches!(&ability.effect, StaticEffect::Continuous { changes, .. }
                if changes.iter().any(|c| matches!(c, kir::Change::QualityProtection { .. })))
            {
                set.insert(Capability::QualityProtectionV1);
            }
        }
        for ability in self.granted_activated() {
            set.insert(Capability::ActivatedAbilityV1);
            for program in ability.programs() {
                add_program_requirements(&mut set, program);
            }
        }
        for ability in self.granted_triggered() {
            set.insert(Capability::TriggeredAbilityV1);
            set.extend(trigger_capabilities(ability));
            for program in ability.programs() {
                add_program_requirements(&mut set, program);
            }
        }
        if self.face_down.is_some() {
            set.insert(Capability::FaceDownCastV1);
        }
        if let Some(action) = &self.hand_exile {
            set.insert(Capability::HandExileV1);
            if let HandExiled::WithCounters { counter, .. } = &action.exiled {
                kir::counter_capabilities(counter, &mut set);
            }
        }
        if let Some(action) = &self.opening_hand_action {
            set.insert(Capability::OpeningHandActionV1);
            if let OpeningHandAction::Reveal { program } = action {
                add_program_requirements(&mut set, program);
            }
        }
        if let Some(back) = &self.back_face {
            set.insert(match self.layout {
                FaceLayout::Transforming => Capability::TransformingDoubleFacedV1,
                FaceLayout::Adventurer => Capability::AdventurerV1,
                FaceLayout::Preparation => Capability::PreparationV1,
                FaceLayout::Split => Capability::SplitV1,
                FaceLayout::Single | FaceLayout::ModalDoubleFaced => Capability::ModalDoubleFacedV1,
            });
            set.extend(back.requirements());
        }
        if let Some(fused) = &self.fused {
            set.extend(fused.requirements());
        }
        if let Some(room) = &self.room {
            set.extend(room.locked.requirements());
            set.extend(room.unlocked.requirements());
        }
        set
    }

    pub fn validate(&self) -> Result<(), String> {
        self.inspect_source(|_| ())
    }

    /// Validate a bulk catalog definition whose source text is in the
    /// bulk sidecar: every check except agreement with that text.
    pub fn validate_detached(&self) -> Result<(), String> {
        kir::validate_detached(self)
    }

    /// Validate a definition while compiling a verified archive, including
    /// offline promotion before the archive becomes available to IR readers.
    pub fn validate_for_archive(&self, archive: &AcceptedArchive) -> Result<(), String> {
        kir::inspect_executable_source(self, Some(archive), |_| ())
    }

    fn inspect_source<T>(
        &self,
        inspect: impl FnOnce(&serde_json::Value) -> T,
    ) -> Result<T, String> {
        kir::inspect_executable_source(self, None, inspect)
    }
}
/// The reviewed event rows a triggered ability uses. Each capability names
/// one row of patterns whose detection a review covered; any other admitted
/// pattern uses the `Executes` row [`Capability::EventTriggerV1`].
fn trigger_capabilities(ability: &TriggeredAbility) -> Vec<Capability> {
    use kir::{Atom, EventPattern as E, Pred};
    let you = || PlayerExpr::you(Context::Triggered);
    let creature = Atom::Type {
        kind: CardKind::Creature,
    };
    // CR 603.8: a state trigger reads its state, not an event row.
    let Some(pattern) = ability.condition.event() else {
        return vec![Capability::StateTriggerV1];
    };
    let mut caps = vec![];
    if ability.condition.intervening_if().is_some() {
        caps.push(Capability::InterveningIfV1);
    }
    let gate = ability
        .condition
        .match_if()
        .filter(|condition| kir::HistoryQuery::compared(condition).is_none());
    if ability.condition.once_each_turn()
        || ability.condition.your_turn()
        || (ability.condition.match_if().is_some() && gate.is_none())
    {
        caps.push(Capability::TriggerTurnHistoryV1);
    }
    if gate.is_some() {
        caps.push(Capability::TriggerEventConditionV1);
    }
    // CR 700.4: a creature you control (optionally another, nontoken or
    // non-Spirit) dying, any creature dying, or the host of this Aura or
    // Equipment dying (CR 301.5, 303.4), keyed on the host identity atom
    // whatever card types the host is printed with.
    let host_dies = |p: &Pred| match p.0.split_first() {
        Some((
            Atom::Is {
                object: kir::Ref::AttachedTo,
            },
            types,
        )) => types.iter().all(|atom| matches!(atom, Atom::Type { .. })),
        _ => false,
    };
    let creature_dies = |p: &Pred| {
        host_dies(p) || *p == Pred(vec![creature.clone()]) || {
            let mut rest = p.0.as_slice();
            let mut take = |atom: &Atom, required: bool| match rest.split_first() {
                Some((first, tail)) if first == atom => {
                    rest = tail;
                    true
                }
                _ => !required,
            };
            take(&creature, true)
                && take(
                    &Atom::NotSubtype {
                        subtype: "Spirit".into(),
                    },
                    false,
                )
                && take(&Atom::ControlledBy { player: you() }, true)
                && take(&Atom::NotToken, false)
                && take(
                    &Atom::IsNot {
                        object: kir::Ref::Source,
                    },
                    false,
                )
                && rest.is_empty()
        }
    };
    let creates_creatures = || {
        ability.programs().flat_map(|p| &p.instructions).any(
            |Instruction::Kernel { node, .. }| {
                node.any_verb(&mut |verb| {
                    matches!(
                        verb,
                        kir::Verb::CreateTokens { parts, .. } if parts.iter().any(|part| matches!(&part.token, kir::TokenSpec::Recipe(recipe) if recipe.is_creature()))
                    )
                })
            },
        )
    };
    // "This or another creature" leaves "another" in the creature alternative.
    let another_creature = Pred(vec![
        creature.clone(),
        Atom::IsNot {
            object: kir::Ref::Source,
        },
    ]);
    let self_or_creature_dies = |p: &Pred| match p.0.as_slice() {
        [Atom::AnyOf { alternatives }] => match alternatives.as_slice() {
            [this, other]
                if *this == Pred::source()
                    && (creature_dies(other) || *other == another_creature) =>
            {
                Some(other.clone())
            }
            _ => None,
        },
        _ => None,
    };
    let event = match pattern {
        E::CounterThreshold { .. } if ability.chapter.is_some() => Capability::SagaV1,
        E::Enters { .. } if *pattern == E::self_enters() => Capability::SelfEntersBattlefieldV1,
        E::Enters { .. } if *pattern == E::other_creature_enters() => {
            Capability::OtherCreatureEntersBattlefieldV1
        }
        E::Enters { .. } if *pattern == E::controlled_land_enters() => {
            Capability::ControlledLandEntryV1
        }
        E::Dies { .. } if *pattern == E::self_dies() => {
            if creates_creatures() {
                caps.push(Capability::SacrificeV1);
            }
            Capability::SelfDiesV1
        }
        E::Dies { .. } if *pattern == E::opponent_creature_dies() => Capability::BoardWipesV1,
        E::Dies { object } if creature_dies(object) => {
            if object.names_you() {
                caps.push(Capability::SacrificeV1);
            }
            Capability::CreatureDiesV1
        }
        // CR 603.2c, 603.10a: "this or another creature [you control] dies" is
        // one death event matched by either reviewed row, so it carries both.
        // Only exactly [this, <creature row>]; any other union is unreviewed.
        E::Dies { object } if self_or_creature_dies(object).is_some() => {
            let other = self_or_creature_dies(object).unwrap();
            if creates_creatures() || other.names_you() {
                caps.push(Capability::SacrificeV1);
            }
            caps.push(Capability::SelfDiesV1);
            Capability::CreatureDiesV1
        }
        E::BecomesTapped {
            object,
            activator: None,
            untapped: false,
            ..
        } if *object == Pred::source() => Capability::SourceTapTriggerV1,
        E::Attacks { .. }
        | E::AttackDeclaration { .. }
        | E::AttacksAlone { .. }
        | E::AttacksWithGreaterPower { .. } => Capability::AttackTriggerV1,
        E::Cast { spell, .. } => {
            if matches!(spell.0.as_slice(), [Atom::Color { .. }]) {
                caps.push(Capability::CastColorPredicateV1);
            } else if cast_subtype::restricted(spell) {
                caps.push(Capability::CastSubtypePredicateV1);
            }
            Capability::CastTriggerV1
        }
        E::StepBegins { .. } => Capability::StepBeginningTriggerV1,
        E::DealsDamage {
            source,
            combat,
            recipient,
            permanent_recipient: None,
        } => {
            if ability.programs().any(has_controller_discard) {
                caps.push(Capability::DamageControllerDiscardV1);
            }
            if !source.0.iter().any(|a| matches!(a, Atom::Is { .. })) {
                caps.push(Capability::FilteredDamageTriggerV1);
            }
            if *combat && *recipient == Some(PlayerExpr::EachPlayer) {
                Capability::DamageTriggerV1
            } else {
                Capability::SourceDamageTriggerV2
            }
        }
        _ => Capability::EventTriggerV1,
    };
    caps.push(event);
    caps
}
/// The reviewed layer-6 counter vocabulary (CR 122.1b, 613.1f).
pub(crate) fn supported_keyword_counter(keyword: KeywordAbility) -> bool {
    matches!(
        keyword,
        KeywordAbility::Flying
            | KeywordAbility::DoubleStrike
            | KeywordAbility::Vigilance
            | KeywordAbility::Reach
            | KeywordAbility::Deathtouch
            | KeywordAbility::Indestructible
            | KeywordAbility::Lifelink
            | KeywordAbility::Hexproof
            | KeywordAbility::Haste
            | KeywordAbility::Menace
            | KeywordAbility::Trample
            | KeywordAbility::FirstStrike
    )
}

pub fn supported_temporary_keywords(keywords: &[KeywordAbility]) -> bool {
    !keywords.is_empty()
        && keywords.iter().enumerate().all(|(index, keyword)| {
            (supported_keyword_counter(*keyword)
                || keyword.fixed_protection_color().is_some()
                || matches!(
                    keyword,
                    KeywordAbility::Shroud
                        | KeywordAbility::Fear
                        | KeywordAbility::Intimidate
                        | KeywordAbility::Wither
                        | KeywordAbility::Infect
                ))
                && !keywords[..index].contains(keyword)
        })
}
/// CR 701.8: a destroy of one announced permanent (the permanent-removal
/// surface), as distinct from a destroy of one announced creature.
fn target_destroy_capability(
    target: &TargetSpec,
    regeneration_forbidden: bool,
) -> Option<Capability> {
    (target.domain == TargetDomain::BattlefieldPermanent).then(|| {
        if !regeneration_forbidden
            && target
                .filter
                .as_ref()
                .is_some_and(PermanentFilter::is_unqualified_creature)
        {
            Capability::DestroyCreatureV1
        } else {
            Capability::PermanentRemovalV1
        }
    })
}
fn has_destroy_permanent(program: &SpellProgram) -> bool {
    program.instructions.iter().any(|instruction| {
        instruction
            .target_destroy()
            .is_some_and(|(slot, _, regeneration_forbidden, _)| {
                program.targets.get(slot as usize).is_some_and(|target| {
                    target_destroy_capability(target, regeneration_forbidden)
                        == Some(Capability::PermanentRemovalV1)
                })
            })
    })
}
fn permanent_owner_hand_target(target: &TargetSpec) -> bool {
    matches!(
        target.domain,
        TargetDomain::BattlefieldPermanent | TargetDomain::StackOrBattlefield
    ) && !target
        .filter
        .as_ref()
        .is_some_and(PermanentFilter::requires_creature)
}
fn has_permanent_owner_hand(program: &SpellProgram) -> bool {
    program
        .instructions
        .iter()
        .any(|instruction| match instruction {
            kernel!(Move {
                what: target_object!(target_slot),
                to: kir::Destination::OwnerHand
            }) => program
                .targets
                .get(*target_slot as usize)
                .is_some_and(permanent_owner_hand_target),
            _ => false,
        })
}
fn has_tap(program: &SpellProgram) -> bool {
    program.instructions.iter().any(|i| {
        matches!(
            i,
            kernel!(Tap {
                what: target_object!(_)
            })
        )
    })
}
fn has_untap(program: &SpellProgram) -> bool {
    program.instructions.iter().any(|i| {
        matches!(
            i,
            kernel!(Untap {
                what: target_object!(_)
            })
        )
    })
}
fn has_controller_discard(program: &SpellProgram) -> bool {
    program
        .instructions
        .iter()
        .any(|i| matches!(i.verb(), Some(Verb::Discard { player, amount: Some(amount), random: false, what: None }) if player.is_you() && amount.as_fixed().is_some()))
}
// Intrinsic keyword capability closure is shared by Rust and exported schema.
pub(crate) fn intrinsic_keyword_capability(keyword: KeywordAbility) -> Option<Capability> {
    Some(match keyword {
        KeywordAbility::ProtectionFromEverything => Capability::ProtectionFromEverythingV1,
        KeywordAbility::ProtectionFromWhite
        | KeywordAbility::ProtectionFromBlue
        | KeywordAbility::ProtectionFromBlack
        | KeywordAbility::ProtectionFromRed
        | KeywordAbility::ProtectionFromGreen => Capability::FixedColorProtectionV1,
        KeywordAbility::Ascend => Capability::PlayerDesignationV1,
        KeywordAbility::Flash => Capability::FlashV1,
        KeywordAbility::Defender => Capability::DefenderV1,
        KeywordAbility::Flying => Capability::FlyingV1,
        KeywordAbility::Reach => Capability::ReachV1,
        KeywordAbility::Vigilance => Capability::VigilanceV1,
        KeywordAbility::Haste => Capability::HasteV1,
        KeywordAbility::Lifelink => Capability::LifelinkV1,
        KeywordAbility::Deathtouch => Capability::DeathtouchV1,
        KeywordAbility::Wither | KeywordAbility::Infect => Capability::MinusOneCountersV1,
        KeywordAbility::Indestructible => Capability::IndestructibleV1,
        KeywordAbility::Trample => Capability::TrampleV1,
        KeywordAbility::FirstStrike => Capability::FirstStrikeV1,
        KeywordAbility::DoubleStrike => Capability::DoubleStrikeV1,
        KeywordAbility::Menace => Capability::MenaceV1,
        KeywordAbility::Plainswalk
        | KeywordAbility::Islandwalk
        | KeywordAbility::Swampwalk
        | KeywordAbility::Mountainwalk
        | KeywordAbility::Forestwalk => Capability::BasicLandwalkV1,
        KeywordAbility::Intimidate
        | KeywordAbility::Shadow
        | KeywordAbility::Horsemanship
        | KeywordAbility::Fear
        | KeywordAbility::Skulk => Capability::EvasionKeywordsV1,
        KeywordAbility::Flanking => Capability::FlankingV1,
        KeywordAbility::Decayed => Capability::DecayedV1,
        KeywordAbility::Suspend => Capability::SuspendV1,
        KeywordAbility::Hexproof | KeywordAbility::Shroud => Capability::AttachmentsV1,
    })
}
// One primitive mapping for targeted and set grants, including schema closure.

fn add_program_requirements(set: &mut BTreeSet<Capability>, program: &SpellProgram) {
    // A variable occurrence's optional slot is its minimum, read below.
    if program.has_optional_targets() && program.variable_target_count().is_none() {
        set.insert(Capability::OptionalObjectTargetV1);
    }
    if program.target_group().is_some() {
        set.insert(if program.has_optional_targets() {
            Capability::OptionalTargetGroupV1
        } else {
            Capability::CountedTargetGroupV1
        });
    }
    if let Some(count) = program.variable_target_count() {
        set.insert(
            if *count == kir::VariableTargetCount::X && program.minimum_target_count() > 0 {
                Capability::CountedTargetGroupV1
            } else {
                Capability::OptionalTargetGroupV1
            },
        );
    }
    for target in &program.targets {
        if target
            .filter
            .as_ref()
            .is_some_and(|filter| !filter.is_unqualified_creature())
        {
            set.insert(Capability::PermanentRemovalV1);
        }
        if target
            .filter
            .as_ref()
            .is_some_and(|filter| filter.power.is_some())
        {
            set.insert(Capability::PowerFilteredRemovalV1);
        }
        if target
            .filter
            .as_ref()
            .is_some_and(|filter| filter.predicate.is_some())
        {
            set.insert(Capability::TargetCharacteristicsV1);
        }
        if target.filter.as_ref().is_some_and(|filter| filter.tapped) {
            set.insert(Capability::TappedPermanentTargetV1);
        }
        if let TargetDomain::Stack {
            classes, predicate, ..
        } = &target.domain
        {
            for class in classes {
                set.insert(match class {
                    StackTargetClass::Spell => Capability::StackSpellTargetV1,
                    StackTargetClass::ActivatedAbility | StackTargetClass::TriggeredAbility => {
                        Capability::StackAbilityTargetV1
                    }
                });
            }
            if predicate.as_ref().is_some_and(|pred| {
                pred.0
                    .iter()
                    .any(|atom| matches!(atom, kir::Atom::ManaValue { .. }))
            }) {
                set.insert(Capability::TargetCharacteristicsV1);
            }
            continue;
        }
        if target.domain == TargetDomain::StackOrBattlefield {
            set.insert(Capability::StackSpellTargetV1);
        }
        set.insert(match target.domain {
            TargetDomain::BattlefieldPermanent
            | TargetDomain::ControlledBattlefieldPermanent
            | TargetDomain::StackOrBattlefield => {
                if target
                    .filter
                    .as_ref()
                    .is_some_and(PermanentFilter::requires_creature)
                {
                    Capability::CreatureTargetV1
                } else {
                    Capability::PermanentRemovalV1
                }
            }
            TargetDomain::OwnGraveyardCreatureCard => Capability::GraveyardRecursionV1,
            TargetDomain::GraveyardCard { .. } => Capability::GraveyardCardTargetV1,
            TargetDomain::OwnGraveyardCard => Capability::OwnGraveyardCardReturnV1,
            TargetDomain::PlayerGraveyardCards { .. } => Capability::PlayerGraveyardShuffleV1,
            TargetDomain::OpponentPlayer => Capability::OpponentTargetV1,
            TargetDomain::Stack { .. } => unreachable!("stack requirements handled above"),
            TargetDomain::AnyDamageTarget => Capability::AnyDamageTargetV1,
            TargetDomain::PlayerOrPlaneswalker => Capability::PlayerOrPlaneswalkerTargetV1,
            TargetDomain::AnyPlayer => Capability::AnyPlayerTargetV1,
        });
    }
    for instruction in &program.instructions {
        let Instruction::Kernel { node, .. } = instruction;
        set.extend(kir::node_capabilities(node));
        kir::copy_capabilities(&program.targets, node, set);
        add_kernel_leaf_requirements(set, &program.targets, node);
        if let Some((_, program)) = node.resolution_followup() {
            add_program_requirements(set, program);
        }
    }
}
fn add_kernel_leaf_requirements(
    set: &mut BTreeSet<Capability>,
    targets: &[TargetSpec],
    node: &kir::Node,
) {
    let target = |slot: u32| targets.get(slot as usize);
    kir::visit_verbs(node, &mut |verb| {
        let capability = match verb {
            Verb::Draw {
                player: player @ kir::PlayerExpr::Is { .. },
                amount: amount @ fixed!(_),
            } => {
                if !player.is_you() {
                    Capability::TargetPlayerDrawV1
                } else if amount.is_reviewed_fixed_draw() {
                    Capability::ControllerDrawV1
                } else {
                    Capability::ControllerCountedDrawV1
                }
            }
            Verb::Discard { player, .. } if player.is_you() => Capability::ControllerDiscardV1,
            Verb::Destroy {
                what: target_object!(slot),
                regeneration_forbidden,
            } => match target(*slot)
                .and_then(|target| target_destroy_capability(target, *regeneration_forbidden))
            {
                Some(capability) => capability,
                None => return,
            },
            Verb::Move {
                what: target_object!(slot),
                to: kir::Destination::OwnerHand,
            } if target(*slot).is_some_and(permanent_owner_hand_target) => {
                Capability::PermanentOwnerHandMoveV1
            }
            Verb::GainLife { player, amount } | Verb::LoseLife { player, amount }
                if player.is_target() && amount.is_announced_x() =>
            {
                Capability::AnnouncedXEffectsV1
            }
            _ => return,
        };
        set.insert(capability);
    });
}

pub fn basic_land_color(subtype: &str) -> Option<Color> {
    BasicLandType::from_subtype(subtype).map(BasicLandType::color)
}
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Catalog {
    #[schemars(schema_with = "current_ir_version_schema")]
    pub schema_version: u32,
    pub rules_edition: String,
    pub rules_sha256: String,
    pub definitions: Vec<Definition>,
}
impl Catalog {
    /// Look up a definition in a validated, canonically ordered catalog.
    ///
    /// `read` and `validate` establish unique, increasing Oracle identities.
    /// Callers that mutate the public definition table must validate it again
    /// before lookup. The sorted table is its own index: lookup allocates no
    /// cache and retains no references that can become stale after replacement.
    pub fn definition_by_oracle_id(&self, oracle_id: &str) -> Option<&Definition> {
        self.definitions
            .binary_search_by(|definition| definition.oracle_id.as_str().cmp(oracle_id))
            .ok()
            .map(|index| &self.definitions[index])
    }

    pub fn validate(&self) -> Result<(), String> {
        self.validate_definitions(Definition::validate)
    }

    /// Validate a bulk catalog without its sidecar (`Definition::validate_detached`).
    pub fn validate_detached(&self) -> Result<(), String> {
        self.validate_definitions(Definition::validate_detached)
    }

    /// Validate a catalog generated from a single verified archive.
    pub fn validate_for_archive(&self, archive: &AcceptedArchive) -> Result<(), String> {
        self.validate_definitions(|definition| definition.validate_for_archive(archive))
    }

    fn validate_definitions(
        &self,
        mut validate: impl FnMut(&Definition) -> Result<(), String>,
    ) -> Result<(), String> {
        if self.schema_version != CURRENT_IR_VERSION
            || self.rules_edition != RULES_EDITION
            || self.rules_sha256 != RULES_SHA256
        {
            return Err("unsupported IR version or rules snapshot".into());
        }
        for d in &self.definitions {
            validate(d)?;
        }
        if !self
            .definitions
            .windows(2)
            .all(|w| w[0].oracle_id < w[1].oracle_id)
        {
            return Err("catalog is not canonically ordered".into());
        }
        Ok(())
    }
    pub fn read(json: &str) -> Result<Self, String> {
        let c: Self = strict_read(json)?;
        c.validate()?;
        Ok(c)
    }
}
pub fn sha256(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
/// Incremental byte hashing without retaining the input or performing OS I/O.
/// This sink does not canonicalize JSON: callers must emit the same ordered
/// bytes as `canonical` when they need an equivalent semantic digest.
pub struct Sha256Sink(Sha256);
impl Sha256Sink {
    pub fn new() -> Self {
        Self(Sha256::new())
    }
    pub fn update(&mut self, bytes: &[u8]) {
        self.0.update(bytes);
    }
    pub fn finalize_hex(self) -> String {
        format!("{:x}", self.0.finalize())
    }
}
impl Default for Sha256Sink {
    fn default() -> Self {
        Self::new()
    }
}
impl std::io::Write for Sha256Sink {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.update(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
/// Card IR canonicalization: UTF-8 compact serde_json Value (sorted object keys),
/// ordered arrays, exact quantities as strings. Separate from JS archive hashes.
pub fn canonical<T: Serialize>(value: &T) -> Result<String, String> {
    canonical::canonical_string(value)
}
pub fn digest<T: Serialize>(value: &T) -> Result<String, String> {
    Ok(sha256(canonical(value)?.as_bytes()))
}
/// Structural schema of the executable wire types. Semantic validation uses the KIR checker.
pub fn catalog_schema() -> serde_json::Value {
    serde_json::to_value(schemars::schema_for!(Catalog)).expect("schema is JSON")
}

pub fn check_unique_json(json: &str) -> Result<(), String> {
    let _: UniqueJson = serde_json::from_str(json).map_err(|e| e.to_string())?;
    Ok(())
}

pub fn strict_read<T: de::DeserializeOwned>(json: &str) -> Result<T, String> {
    check_unique_json(json)?;
    serde_json::from_str(json).map_err(|e| e.to_string())
}
/// Check the exact build at the root during the duplicate-key scan, before
/// the current build's types attempt to decode a private payload.
pub fn strict_read_for_build<T: de::DeserializeOwned>(
    json: &str,
    build: &str,
) -> Result<T, String> {
    let mut decoder = serde_json::Deserializer::from_str(json);
    de::DeserializeSeed::deserialize(UniqueJsonVisitor(Some(build)), &mut decoder)
        .map_err(|error| error.to_string())?;
    decoder.end().map_err(|error| error.to_string())?;
    serde_json::from_str(json).map_err(|error| error.to_string())
}

/// Reject duplicates before tagged enums or maps could discard a repeated field.
struct UniqueJson;

impl<'de> Deserialize<'de> for UniqueJson {
    fn deserialize<D: de::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        d.deserialize_any(UniqueJsonVisitor(None))
    }
}

struct UniqueJsonVisitor<'a>(Option<&'a str>);

impl<'de> de::DeserializeSeed<'de> for UniqueJsonVisitor<'_> {
    type Value = UniqueJson;

    fn deserialize<D: de::Deserializer<'de>>(self, d: D) -> Result<Self::Value, D::Error> {
        d.deserialize_map(self)
    }
}

impl<'de> de::Visitor<'de> for UniqueJsonVisitor<'_> {
    type Value = UniqueJson;

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("JSON without duplicate object keys")
    }
    fn visit_map<M: de::MapAccess<'de>>(self, mut m: M) -> Result<UniqueJson, M::Error> {
        let mut keys = BTreeSet::new();
        let mut expected_build = self.0;
        while let Some(k) = m.next_key::<String>()? {
            let is_build = expected_build.is_some() && k == "build_id";
            if !keys.insert(k) {
                return Err(de::Error::custom("duplicate JSON key"));
            }
            if let Some(expected) = expected_build.filter(|_| is_build) {
                if m.next_value::<String>()? != expected {
                    return Err(de::Error::custom("snapshot build identity mismatch"));
                }
                expected_build = None;
            } else {
                m.next_value::<UniqueJson>()?;
            }
        }
        if expected_build.is_some() {
            return Err(de::Error::custom("missing snapshot build identity"));
        }
        Ok(UniqueJson)
    }
    fn visit_seq<A: de::SeqAccess<'de>>(self, mut a: A) -> Result<UniqueJson, A::Error> {
        while a.next_element::<UniqueJson>()?.is_some() {}
        Ok(UniqueJson)
    }
    fn visit_bool<E: de::Error>(self, _: bool) -> Result<UniqueJson, E> {
        Ok(UniqueJson)
    }
    fn visit_i64<E: de::Error>(self, _: i64) -> Result<UniqueJson, E> {
        Ok(UniqueJson)
    }
    fn visit_u64<E: de::Error>(self, _: u64) -> Result<UniqueJson, E> {
        Ok(UniqueJson)
    }
    fn visit_f64<E: de::Error>(self, _: f64) -> Result<UniqueJson, E> {
        Ok(UniqueJson)
    }
    fn visit_str<E: de::Error>(self, _: &str) -> Result<UniqueJson, E> {
        Ok(UniqueJson)
    }
    fn visit_unit<E: de::Error>(self) -> Result<UniqueJson, E> {
        Ok(UniqueJson)
    }
}
