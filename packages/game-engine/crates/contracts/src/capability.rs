use crate::KeywordAbility;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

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
    EntryGiftV1,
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
    /// CR 120.6, 506.4: a resolving instruction removes damage or removes
    /// permanents from combat.
    ClearStatusV1,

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
    /// CR 702.145, 732: day and night.
    DayNightV1,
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
        KeywordAbility::Daybound | KeywordAbility::Nightbound => Capability::DayNightV1,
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
