//! Verbs and their operands: one game action each.
use super::*;

// ---------------------------------------------------------------------------
// Verb operands
// ---------------------------------------------------------------------------

/// Who or what damage is dealt to (CR 120.1-120.3).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "to", rename_all = "snake_case", deny_unknown_fields)]
pub enum DamageTo {
    /// One object, player or any-target occurrence.
    Ref {
        who: Ref,
    },
    Players {
        players: PlayerExpr,
    },
    Objects {
        set: SetExpr,
    },
    /// CR 120.2: every listed recipient is dealt the damage simultaneously.
    All {
        parts: Vec<DamageTo>,
    },
}

/// CR 611.2c: a rules restriction can name one exact object or apply to a
/// live class of creatures. It does not grant or remove an ability.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "scope", rename_all = "snake_case", deny_unknown_fields)]
pub enum CombatProhibitionScope<T> {
    Target { target: T },
    Creatures {},
    CreaturesWithoutFlying {},
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum FaceChange {
    /// CR 701.27, 712.18: expose the other printed face on the same object.
    OtherPrintedFace,
    /// CR 708.8: reveal the front face of a face-down permanent.
    RevealFront,
}

/// CR 305.1, 601.2, 611.2: what a permission to play an exiled card allows.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum PlayAction {
    /// Play a land or cast a spell (CR 305.1, 601.2).
    Play,
    /// Cast a spell only (CR 601.2).
    Cast,
}

/// CR 400.7, 611.2: zone from which a resolved play permission applies.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PlayZone {
    #[default]
    Exile,
    OwnGraveyard,
}

/// CR 601.2i: an allowance is used when the authorized action completes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TurnUseLimit {
    pub maximum: u32,
    pub only_your_turn: bool,
}

impl PlayZone {
    pub fn is_exile(&self) -> bool {
        *self == Self::Exile
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum LibraryPartitionDestination {
    Bottom,
    Graveyard,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "to", rename_all = "snake_case", deny_unknown_fields)]
pub enum Destination {
    #[serde(deserialize_with = "no_operands")]
    Exile,
    /// CR 610.3, 400.7: exile a battlefield object until the invocation's
    /// source incarnation leaves. Then return the exiled incarnation.
    #[serde(deserialize_with = "no_operands")]
    ExileUntilSourceLeaves,
    ExileLinkedToSource,
    /// CR 400.3: an object goes to its owner's hand, library or graveyard.
    #[serde(deserialize_with = "no_operands")]
    OwnerHand,
    #[serde(deserialize_with = "no_operands")]
    OwnerLibraryTop,
    #[serde(deserialize_with = "no_operands")]
    OwnerLibraryBottom,
    /// CR 401.4: several objects go to the bottom of their owners' libraries
    /// in a random order.
    #[serde(deserialize_with = "no_operands")]
    OwnerLibraryBottomRandom,
    /// CR 701.24c: put one object into its owner's library and shuffle it,
    /// even when the object changes destination or is no longer present.
    #[serde(deserialize_with = "no_operands")]
    OwnerLibraryShuffled,
    /// Search only: choose one found card to enter tapped under the
    /// searcher's control, then put the remainder into the owner's hand.
    #[serde(deserialize_with = "no_operands")]
    OneTappedRestOwnerHand,
    #[serde(deserialize_with = "no_operands")]
    OwnerGraveyard,
    Battlefield {
        controller: PlayerExpr,
        #[serde(default, skip_serializing_if = "is_false")]
        tapped: bool,
    },
    /// CR 400.7, 611.2c, 614.1a: effects on the entrant's incarnation.
    BattlefieldWithEffects {
        haste: bool,
        exile_on_leave: bool,
    },
}

#[derive(
    Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(tag = "counter", rename_all = "snake_case", deny_unknown_fields)]
pub enum CounterKind {
    /// CR 122.1a.
    #[serde(deserialize_with = "no_operands")]
    PlusOnePlusOne,
    /// CR 122.1e: intrinsic entry, loyalty payment, damage and proliferate.
    #[serde(deserialize_with = "no_operands")]
    Loyalty,
    #[serde(deserialize_with = "no_operands")]
    MinusOneMinusOne,
    /// CR 122.1b: the permanent has this keyword.
    Keyword {
        keyword: crate::KeywordAbility,
    },
    /// CR 122.1d: untapping removes one instead.
    #[serde(deserialize_with = "no_operands")]
    Stun,
    /// CR 714.2b and 714.4.
    #[serde(deserialize_with = "no_operands")]
    Lore,
    Named {
        name: String,
    },
}

/// Counter names the pinned rules give meaning on objects or players: CR
/// 107.17 ticket, 122.1b keywords, 122.1c shield, 122.1d stun, 122.1e
/// loyalty, 122.1f poison, 122.1g defense, 122.1h finality, 122.1i rad,
/// 122.1j hone, 702.24 age, 702.32 fade, 702.62/702.63 time, 711 level,
/// 714 lore, 107.14 energy, and experience. A [`CounterKind::Named`] is a
/// counter with none of these meanings (CR 122.1).
/// https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
const RULES_COUNTER_NAMES: &[&str] = &[
    "age",
    "decayed",
    "deathtouch",
    "defense",
    "double strike",
    "energy",
    "exalted",
    "experience",
    "fade",
    "finality",
    "first strike",
    "flying",
    "haste",
    "hexproof",
    "hone",
    "indestructible",
    "level",
    "lifelink",
    "lore",
    "loyalty",
    "menace",
    "poison",
    "rad",
    "reach",
    "shadow",
    "shield",
    "stun",
    "ticket",
    "time",
    "trample",
    "vigilance",
];

/// CR 122.1: a lowercase counter name with no rules meaning.
pub fn plain_counter_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b == b' ' || b == b'-')
        && !name.starts_with(' ')
        && !name.ends_with(' ')
        && !RULES_COUNTER_NAMES.contains(&name)
}

impl CounterKind {
    /// CR 122.1: a kind whose complete rules the engine executes. The
    /// kernel check and every validated state admit exactly these.
    pub fn admitted(&self) -> bool {
        match self {
            Self::PlusOnePlusOne | Self::MinusOneMinusOne | Self::Stun | Self::Lore => true,
            Self::Keyword { keyword } => crate::supported_keyword_counter(*keyword),
            // Loyalty placement is derived by the rules. Printed counter
            // instructions still require their own reviewed lowering.
            Self::Loyalty => false,
            Self::Named { name } => plain_counter_name(name),
        }
    }
    /// CR 122.1a-b: power/toughness and keyword counters act only on
    /// creatures here; other kinds may sit on any permanent.
    pub fn needs_creature(&self) -> bool {
        matches!(
            self,
            Self::PlusOnePlusOne | Self::MinusOneMinusOne | Self::Keyword { .. }
        )
    }
}

/// Player counters for poison and energy (CR 107.14, 122.1f, 704.5c).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PlayerCounterKind {
    Poison,
    Energy,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "token", rename_all = "snake_case", deny_unknown_fields)]
pub enum TokenSpec {
    /// CR 111.3-111.4: a creature token with exactly these characteristics.
    Creature { spec: CreatureToken },
    /// CR 111.10: a predefined token.
    Predefined { kind: PredefinedToken },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "mana", rename_all = "snake_case", deny_unknown_fields)]
pub enum ManaSpec {
    /// `amount` mana of one color (CR 106.1).
    Color { color: Color, amount: Amount },
}

/// A bounded selection from a privately inspected library prefix (CR 608.2d,
/// 701.20e). The complement goes to the bottom of that library (CR 401.4).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LookSelection {
    pub filter: Pred,
    pub maximum: u32,
    pub optional: bool,
    pub reveal: bool,
    pub random_bottom: bool,
}

impl Default for LookSelection {
    fn default() -> Self {
        Self {
            filter: Pred::default(),
            maximum: 1,
            optional: false,
            reveal: false,
            random_bottom: false,
        }
    }
}

impl LookSelection {
    fn is_default(&self) -> bool {
        self == &Self::default()
    }
}

/// CR 613.1: the layer a continuous change applies in.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Layer {
    /// 613.1a copy effects.
    Copy,
    /// 613.1b control-changing effects.
    Control,
    /// 613.1c text-changing effects.
    Text,
    /// 613.1d type-changing effects.
    Type,
    /// 613.1e color-changing effects.
    Color,
    /// 613.1f ability-adding and ability-removing effects.
    Ability,
    /// 613.4b power/toughness-setting effects.
    PowerToughnessSet,
    /// 613.4c power/toughness modifications.
    PowerToughnessModify,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "change", rename_all = "snake_case", deny_unknown_fields)]
pub enum Change {
    /// Layer 7c: a signed modification.
    PowerToughness { power: Amount, toughness: Amount },
    /// Layer 7c: a signed modification bound to the invocation's announced X.
    PowerToughnessX {
        power: PumpDelta,
        toughness: PumpDelta,
    },
    /// Layer 7b.
    SetPowerToughness { power: Amount, toughness: Amount },
    /// Layer 6.
    AddKeywords { keywords: Vec<KeywordAbility> },
    /// Layer 6 (CR 113.10b): every instance of each listed keyword the
    /// recipient has when the change applies.
    RemoveKeywords { keywords: Vec<KeywordAbility> },
    /// Layer 6 (CR 113.10, 613.1f): every ability the recipient has when the
    /// change applies, including intrinsic land mana abilities (CR 305.6).
    /// With `except_own_grants`, the abilities the same effect grants
    /// survive ("loses all other abilities").
    RemoveAllAbilities { except_own_grants: bool },
    /// Layer 6 (CR 613.1f): the recipient can't have the listed keywords,
    /// whenever they would be granted.
    ForbidKeywords { keywords: Vec<KeywordAbility> },
    /// Layer 6 (CR 113.10, 113.10a, 613.1f): quoted mana abilities the
    /// recipients have. Each belongs to the object that has it: that object
    /// pays its costs and "you" is whoever activates it (CR 109.5).
    AddManaAbilities { abilities: Vec<crate::ManaAbility> },
    /// Layer 5.
    SetColors { colors: Vec<Color> },
    /// Layer 4.
    AddTypes { kinds: Vec<CardKind> },
    /// Layer 4 (CR 205.1b): retain existing creature subtypes.
    AddCreatureSubtypes { subtypes: Vec<String> },
    /// Layer 4 (CR 205.1a): the new card types replace the existing ones,
    /// and subtypes no remaining card type correlates with are removed.
    /// Supertypes are kept (CR 205.4b).
    SetCardTypes { kinds: Vec<CardKind> },
    /// Layer 4 (CR 205.1a): remove card types with their correlated subtypes.
    RemoveCardTypes { kinds: Vec<CardKind> },
    /// Layer 4 (CR 205.1a): replace every creature subtype.
    SetCreatureSubtypes { subtypes: Vec<String> },
    /// Layer 4 (CR 305.7): replace every land subtype with basic land types.
    /// The land loses the abilities its rules text generates and gains the
    /// intrinsic mana ability of each new type (CR 305.6); granted abilities
    /// and other card types and supertypes stay.
    SetLandSubtypes { subtypes: Vec<String> },
    /// Layer 4 (CR 205.3m): the recipient is every creature type.
    AllCreatureTypes,
    /// Layer 2.
    Controller { player: PlayerExpr },
}

impl Change {
    /// The one layer this change belongs to (CR 613.1, 613.4).
    pub fn layer(&self) -> Layer {
        match self {
            Self::PowerToughness { .. } | Self::PowerToughnessX { .. } => {
                Layer::PowerToughnessModify
            }
            Self::SetPowerToughness { .. } => Layer::PowerToughnessSet,
            Self::AddKeywords { .. }
            | Self::RemoveKeywords { .. }
            | Self::RemoveAllAbilities { .. }
            | Self::ForbidKeywords { .. }
            | Self::AddManaAbilities { .. } => Layer::Ability,
            Self::SetColors { .. } => Layer::Color,
            Self::AddTypes { .. }
            | Self::AddCreatureSubtypes { .. }
            | Self::AllCreatureTypes
            | Self::SetCardTypes { .. }
            | Self::RemoveCardTypes { .. }
            | Self::SetCreatureSubtypes { .. }
            | Self::SetLandSubtypes { .. } => Layer::Type,
            Self::Controller { .. } => Layer::Control,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "delta", rename_all = "snake_case", deny_unknown_fields)]
pub enum PumpDelta {
    Fixed {
        value: Quantity,
    },
    X {
        negative: bool,
    },
    /// CR 608.2h, 611.2c: a resolution count read once as the effect
    /// begins; the change keeps that value for its duration.
    Counted {
        amount: Amount,
        negative: bool,
    },
}

impl PumpDelta {
    /// The signed change once the change's one X is known: the announced X,
    /// or the value its counted deltas read.
    pub fn with_x(&self, x: &Quantity) -> Quantity {
        match self {
            Self::Fixed { value } => value.clone(),
            Self::X { negative: false }
            | Self::Counted {
                negative: false, ..
            } => x.clone(),
            Self::X { negative: true } | Self::Counted { negative: true, .. } => {
                let mut result = Quantity::zero();
                result.subtract(x);
                result
            }
        }
    }
    /// The resolution count this delta reads, if any.
    pub fn counted(&self) -> Option<&Amount> {
        match self {
            Self::Counted { amount, .. } => Some(amount),
            _ => None,
        }
    }
}

impl Change {
    /// CR 608.2h: the one resolution count a P/T change reads. Both
    /// counted deltas of one change read the same number.
    pub fn counted_x(&self) -> Option<&Amount> {
        match self {
            Self::PowerToughnessX { power, toughness } => power.counted().or(toughness.counted()),
            _ => None,
        }
    }
}

/// Fixed values installed by one resolving effect (CR 611.2c, 613.6).
/// An omitted characteristic retains its value from the other effects.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct CharacteristicSet {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub animation: Option<Animation>,
    /// A second, unconditional layer-4 operation on the captured recipient.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub type_change: Option<Change>,
    /// CR 611.2d: read once for both base stats, then store the resulting values.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base_from: Option<Amount>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub colors: Option<Vec<Color>>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub keywords: Vec<KeywordAbility>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base_power: Option<Quantity>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base_toughness: Option<Quantity>,
}

/// CR 205.1b: this permanent becomes a creature while retaining its
/// card types and supertypes. Only its creature subtypes can be replaced.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Animation {
    pub add_artifact: bool,
    pub replace_creature_subtypes: bool,
    pub creature_subtypes: Vec<String>,
}

/// How long a continuous effect lasts (CR 611.2a-b).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Until {
    /// CR 514.2: until the cleanup step of the turn it was created in.
    EndOfTurn,
    EndOfCombat,
    /// Until the controller's next turn begins.
    ControllerNextTurn,
    /// CR 514.2, 611.2a: through the cleanup step of the controller's next
    /// turn ("until the end of your next turn").
    EndOfControllerNextTurn,
    /// For as long as the source remains on the battlefield.
    SourceLeaves,
    /// No stated duration (CR 611.2a).
    Indefinite,
}

/// CR 701.23: what a search looks for and where the found cards go. An
/// empty filter is a search "simply for a quantity of cards": the searcher
/// must find `maximum`, or as many as the library holds (CR 701.23d). With a
/// stated quality they may find any number up to `maximum` (CR 701.23b). The
/// found cards move together to `to`; `reveal` shows them first (CR 701.23e).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SearchSpec {
    pub filter: Pred,
    pub maximum: Amount,
    pub to: Destination,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<SearchGroup>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub reveal: bool,
    /// The searcher's zone the cards come from. Only a library choice is a
    /// search; a hand or graveyard choice is the instruction's own choice
    /// at resolution (CR 608.2c-d), which never fails to find.
    #[serde(default, skip_serializing_if = "SelectionZone::is_library")]
    pub from: SelectionZone,
    /// Hand and graveyard only: "may" or "up to", so the chooser may choose
    /// fewer than `maximum`, including none (CR 608.2d). Otherwise they
    /// choose as many matching cards as they can up to `maximum`.
    #[serde(default, skip_serializing_if = "is_false")]
    pub optional: bool,
    /// Graveyard only: the cards are selected at random among the matching
    /// cards rather than chosen (CR 608.2d), so no player decides.
    #[serde(default, skip_serializing_if = "is_false")]
    pub random: bool,
}

/// Additional criteria for the cards found in one hidden library search
/// (CR 608.2c, 701.23a–b, 701.23h).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum SearchGroup {
    /// Each card has a name, and no two found cards share one (CR 201.2b).
    DifferentNames,
    /// Each found card fills a different slot with its own printed quality.
    /// A single card cannot fill two slots. Unfilled slots are permitted.
    Separate { slots: Vec<Pred> },
    /// Any two found cards share a land type (CR 205.3i), as in "up to two
    /// basic land cards that share a land type". One card forms no pair.
    SharedLandType,
}

/// The zone of its chooser that a [`SearchSpec`] selects from (CR 400.1).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SelectionZone {
    /// A hidden zone even from its owner (CR 401.2, 701.23).
    #[default]
    Library,
    /// Hidden from every other player (CR 402.3).
    Hand,
    /// Public (CR 404.2).
    Graveyard,
}

impl SelectionZone {
    pub fn is_library(&self) -> bool {
        *self == Self::Library
    }
}

/// CR 603.7: when a delayed triggered ability triggers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "at", rename_all = "snake_case", deny_unknown_fields)]
pub enum DelayedEvent {
    #[serde(deserialize_with = "no_operands")]
    NextEndStep,
    #[serde(deserialize_with = "no_operands")]
    NextTurnUpkeep,
    NextUpkeep {
        of: PlayerExpr,
    },
    /// An ordinary event pattern, watched until `until` (CR 603.7c).
    Event {
        event: Box<TriggerCondition>,
        until: Until,
    },
}

/// CR 400.3: a permanent going to a hand goes to its owner's hand.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum CapturedPermanentDestination {
    Exile,
    OwnersHand,
}

/// One game action. A verb acts on every member of its operands as one
/// A replacement effect installed by a resolving instruction.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "event", rename_all = "snake_case", deny_unknown_fields)]
pub enum ReplacementRule {
    /// CR 615.1, 615.7: prevent damage matching the given scope.
    Damage { prevention: ResolvedPrevention },
    /// CR 701.19: replace the next destruction with tapping, damage clearing
    /// and removal from combat.
    Destruction { what: SetExpr },
    /// CR 614.1a: redirect a move before its proposed destination is reached.
    Move {
        affects: Scope,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        from: Option<ZoneExpr>,
        to: ZoneExpr,
        instead: Destination,
    },
}

/// simultaneous event unless its rule says otherwise (CR 608.2c, 101.4).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "verb", rename_all = "snake_case", deny_unknown_fields)]
pub enum Verb {
    /// CR 707.10: put copies of the named spell on the stack without casting.
    CopySpell {
        what: Ref,
        copier: PlayerExpr,
        count: Amount,
        may_retarget: bool,
    },
    ReturnFromLinkedExile,
    SetDesignation {
        designation: PlayerDesignation,
        holder: PlayerExpr,
    },
    /// CR 121.1-121.2.
    Draw {
        player: PlayerExpr,
        amount: Amount,
    },
    /// CR 119.3.
    GainLife {
        player: PlayerExpr,
        amount: Amount,
    },
    /// CR 119.3.
    LoseLife {
        player: PlayerExpr,
        amount: Amount,
    },
    /// CR 120: `source` deals `amount` damage to each recipient.
    Fight {
        first: Ref,
        second: Ref,
    },
    Damage {
        source: Ref,
        to: DamageTo,
        amount: Amount,
    },
    /// CR 701.8.
    Destroy {
        what: SetExpr,
        /// CR 701.19c.
        #[serde(default, skip_serializing_if = "is_false")]
        regeneration_forbidden: bool,
    },
    /// CR 400.3, 400.7: a zone change.
    Move {
        what: SetExpr,
        to: Destination,
    },
    /// CR 701.26a.
    Tap {
        what: SetExpr,
    },
    /// CR 701.26b.
    Untap {
        what: SetExpr,
    },
    /// CR 122.
    GiveCounters {
        player: PlayerExpr,
        counter: PlayerCounterKind,
        amount: Amount,
    },
    PutCounters {
        on: SetExpr,
        counter: CounterKind,
        amount: Amount,
    },
    /// CR 122.1, 609.3: remove up to the specified count from a legal target.
    RemoveCounters {
        from: Ref,
        counter: CounterKind,
        amount: Quantity,
    },
    /// CR 111.
    CreateTokens {
        controller: PlayerExpr,
        count: Amount,
        token: TokenSpec,
        /// CR 111.1, 614.1c: the tokens enter tapped.
        #[serde(default, skip_serializing_if = "is_false")]
        tapped: bool,
    },
    /// CR 701.17.
    Mill {
        player: PlayerExpr,
        amount: Amount,
    },
    /// CR 401.2, 406.3: exile the top cards of the player's library face up.
    /// The moved cards are the step's public result (CR 400.7). With
    /// `until`, cards are exiled one at a time until `amount` exiled cards
    /// match it or the library is empty; each card is tested as it is in
    /// exile (CR 701.57a, 702.85a).
    ExileLibraryTop {
        player: PlayerExpr,
        amount: Amount,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        until: Option<Pred>,
    },
    /// CR 611.2a-b: from resolution, the controller may play or cast the
    /// exact exiled cards of `what` until `until`. A card that leaves exile
    /// is a new object the permission does not name (CR 400.7).
    GrantPlay {
        what: SetExpr,
        action: PlayAction,
        until: Until,
    },
    /// CR 608.2g, 601.2a-i, 305.2a-b: the controller may cast (or play) one
    /// card of `what`, or with `any_number` each in turn, while this
    /// instruction resolves. A cast spell becomes the topmost object and no
    /// player receives priority; without its mana cost, X is 0 and no other
    /// alternative cost applies (CR 107.3b, 118.9a).
    Play {
        what: SetExpr,
        action: PlayAction,
        #[serde(default, skip_serializing_if = "is_false")]
        without_mana_cost: bool,
        #[serde(default, skip_serializing_if = "is_false")]
        any_number: bool,
        /// CR 614.1a: "if that spell would be put into a graveyard, exile it
        /// instead" for each spell cast this way.
        #[serde(default, skip_serializing_if = "is_false")]
        graveyard_exile: bool,
    },
    /// CR 701.9.
    Discard {
        player: PlayerExpr,
        /// Omitting the count discards the entire hand without a choice.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        amount: Option<Amount>,
        #[serde(default, skip_serializing_if = "is_false")]
        random: bool,
    },
    /// CR 701.21: each denoted player chooses and sacrifices. Omitting the
    /// count sacrifices every qualifying permanent each denoted player
    /// controls, without a choice, in one event (CR 701.21a: "sacrifices
    /// all ... they control").
    Sacrifice {
        player: PlayerExpr,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        count: Option<Amount>,
        filter: Pred,
        /// CR 608.2h: only the highest-power members of each chooser's
        /// controlled set are eligible, including every tied member.
        #[serde(default, skip_serializing_if = "is_false")]
        greatest_power: bool,
    },
    /// CR 106.4.
    AddMana {
        player: PlayerExpr,
        mana: ManaSpec,
    },
    /// CR 701.23.
    Search {
        player: PlayerExpr,
        search: SearchSpec,
    },
    /// CR 701.6.
    Counter {
        what: Ref,
    },
    /// CR 613.1b.
    GainControl {
        what: SetExpr,
        controller: PlayerExpr,
        until: Until,
    },
    /// CR 611.2c, 613.1d-f, 613.4b and 613.7b.
    SetCharacteristics {
        what: SetExpr,
        values: CharacteristicSet,
        until: Until,
    },
    /// CR 305.2, 514.2, 613.11: increase the controller's land-play allowance this turn.
    AdditionalLandPlays {
        player: PlayerExpr,
        amount: Amount,
    },
    /// CR 701.3.
    Attach {
        what: Ref,
        to: Ref,
    },
    /// CR 611.2c: one continuous effect over the set captured as the verb is
    /// performed. `layer` states where `change` applies (CR 613).
    ModifyUntil {
        what: SetExpr,
        layer: Layer,
        change: Change,
        until: Until,
    },
    /// CR 508.1c, 509.1b: a combat declaration restriction.
    RestrictCombat {
        affects: CombatProhibitionScope<Ref>,
        restriction: CombatRequirement,
        until: Until,
    },
    /// CR 614.1, 615.1, 611.2a: a resolving replacement effect.
    InstallReplacement {
        rule: ReplacementRule,
        until: Until,
    },
    /// CR 603.7c: move the captured battlefield incarnation if it is still present.
    MoveCapturedPermanent {
        to: CapturedPermanentDestination,
    },
    /// CR 701.27.
    ChangeFace {
        what: Ref,
        change: FaceChange,
    },
    /// CR 701.22.
    ReorderLibraryTop {
        player: PlayerExpr,
        amount: Amount,
    },
    /// CR 401.2, 608.2d, 701.20e: privately inspect a library prefix,
    /// choose cards for hand, and put the remainder on the bottom.
    LookChooseHand {
        player: PlayerExpr,
        amount: Amount,
        #[serde(default, skip_serializing_if = "LookSelection::is_default")]
        selection: LookSelection,
    },
    /// CR 701.22a, 701.25a: privately partition a library prefix. Order
    /// the unchosen cards on top and send the chosen cards to `destination`.
    PartitionLibraryTop {
        player: PlayerExpr,
        amount: Amount,
        destination: LibraryPartitionDestination,
    },
    /// CR 701.24.
    Shuffle {
        player: PlayerExpr,
    },
}

/// CR 725.1: a designation belongs to a player, independently of any card.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PlayerDesignation {
    Monarch,
}
