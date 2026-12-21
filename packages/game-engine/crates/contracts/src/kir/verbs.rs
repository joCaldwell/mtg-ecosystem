//! Verbs and their operands: one game action each.
use super::*;
use crate::{ManaProduction, ManaUnitRule};

// ---------------------------------------------------------------------------
// Verb operands
// ---------------------------------------------------------------------------

/// Who or what damage is dealt to (CR 120.1-120.3).
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "to", rename_all = "snake_case", deny_unknown_fields)]
pub enum DamageTo {
    /// CR 506.4c, 608.2h: the player or planeswalker this object is attacking.
    Attacked {
        attacker: Ref,
    },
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
}

/// CR 115.3, 120.2: one damage clause. Each listed recipient part is dealt
/// `amount` once; parts are of different kinds (one any-target `Ref`, one
/// player expression, one object set), so a recipient in two parts is still
/// dealt the clause's damage once.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DamageHit {
    pub to: Vec<DamageTo>,
    pub amount: Amount,
}

/// CR 122.6: one counter clause, `amount` counters of `counter` on each
/// object `on` names.
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CounterPart {
    pub on: SetExpr,
    pub counter: CounterKind,
    pub amount: Amount,
}

/// CR 122.6: `amount` counters of `counter` an entering object is given.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EntryCounter {
    pub counter: CounterKind,
    pub amount: Amount,
}

/// CR 611.2c: a rules restriction can name one exact object or apply to a
/// live class of creatures. It does not grant or remove an ability. A
/// class is every creature its filter takes at each declaration, "you"
/// being the player who controlled the spell or ability (CR 109.5).
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "scope", rename_all = "snake_case", deny_unknown_fields)]
pub enum CombatProhibitionScope<T> {
    Target { target: T },
    Matching { filter: Pred },
}

impl<T> CombatProhibitionScope<T> {
    /// CR 611.2a, 514.2, 800.4m: the durations a resolving combat
    /// restriction is admitted with. A named object's restriction lasts until
    /// cleanup or until its controller's next turn begins (detain, CR
    /// 701.35a); a class lasts until cleanup. The checker, the stored-effect
    /// invariant and restore read this one predicate.
    pub fn admits_until(&self, until: &Until) -> bool {
        match self {
            Self::Target { .. } => matches!(until, Until::EndOfTurn | Until::ControllerNextTurn),
            Self::Matching { .. } => *until == Until::EndOfTurn,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum FaceChange {
    /// CR 701.27, 712.15: expose the other printed face on the same object.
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

/// CR 118.9: the mana a permission's alternative cost pays instead of the
/// card's mana cost.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum PermissionMana {
    /// "equal to that card's mana cost": the cast face's own mana cost.
    OwnManaCost,
    /// A stated cost; {0} when the alternative names only other terms.
    Cost(crate::ManaCost),
}

/// CR 118.9, 601.2f-h: what a cast from its owner's graveyard under a play
/// permission pays. An `alternative` replaces the mana cost; without one,
/// `terms` are paid in addition to it. CR 702.34a: `exile_on_leave` exiles
/// the spell whenever it would leave the stack.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PermissionCost {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alternative: Option<PermissionMana>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub terms: Vec<crate::CostTerm>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub exile_on_leave: bool,
}

impl PermissionCost {
    /// CR 118.9, 601.2f-h: own or stated mana (no X, hybrid or {C}), or
    /// added terms only; then at most one positive life payment and one
    /// chosen sacrifice or discard, the terms a graveyard cast pays. Only
    /// an alternative exiles the spell (CR 702.34a).
    pub(crate) fn valid(&self) -> bool {
        let mana = match &self.alternative {
            None => !self.terms.is_empty() && !self.exile_on_leave,
            Some(PermissionMana::OwnManaCost) => true,
            Some(PermissionMana::Cost(mana)) => {
                !mana.generic.is_negative() && !mana.colored.contains(&crate::Color::C)
            }
        };
        let (mut life, mut chosen) = (0, 0);
        mana && self.terms.iter().all(|term| match term {
            crate::CostTerm::PayLife { amount } => {
                life += 1;
                *amount > crate::Quantity::zero()
            }
            crate::CostTerm::Object {
                cost: crate::ObjectCost::Chosen(cost),
            } => {
                chosen += 1;
                cost.valid()
                    && !cost.another
                    && cost.minimum_power.is_none()
                    && matches!(
                        cost.action,
                        crate::ChosenCostAction::Sacrifice | crate::ChosenCostAction::Discard
                    )
            }
            _ => false,
        }) && life <= 1
            && chosen <= 1
    }

    /// CR 702.34a: the granted flashback, "equal to that card's mana cost".
    pub fn own_mana_flashback(&self) -> bool {
        self.alternative == Some(PermissionMana::OwnManaCost)
            && self.exile_on_leave
            && self.terms.is_empty()
    }
}

/// CR 400.7, 611.2: zone from which a play permission applies.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PlayZone {
    #[default]
    Exile,
    OwnGraveyard,
    OwnLibraryTop,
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

#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "to", rename_all = "snake_case", deny_unknown_fields)]
pub enum Destination {
    Exile {
        /// CR 122.6, 702.62a: counters the card is exiled with ("exile it
        /// with three time counters on it").
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        counters: Vec<EntryCounter>,
    },
    /// CR 610.3, 400.7: exile a battlefield object until the invocation's
    /// source incarnation leaves. Then return the exiled incarnation.
    #[serde(deserialize_with = "no_operands")]
    ExileUntilSourceLeaves,
    /// CR 607.2a: exile linked to the invocation's source, read by its other
    /// linked abilities. CR 406.3: `face_down` exiles it face down; only
    /// the players allowed to look at it (an inspection's viewers and a
    /// [`super::StaticRule::LinkedExileLook`] grant) may look at it.
    ExileLinkedToSource {
        #[serde(default, skip_serializing_if = "is_false")]
        face_down: bool,
    },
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
        /// CR 122.6, 614.1c: counters the entrant is given as it enters,
        /// placed with its own entry counters.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        counters: Vec<EntryCounter>,
        /// CR 508.4: the entrant enters attacking.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        attacking: Option<AttackEntry>,
        /// CR 701.40a, 708.2a: the entrant is manifested, entering face down
        /// as a 2/2 creature its controller may turn face up for its mana
        /// cost if it is a creature card (CR 701.40b).
        #[serde(default, skip_serializing_if = "is_false")]
        face_down: bool,
    },
    /// CR 400.7, 611.2c, 614.1a: effects on the entrant's incarnation.
    BattlefieldWithEffects {
        /// CR 611.2e: fixed changes applied with entry to this incarnation.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        changes: Vec<Change>,
        haste: bool,
        exile_on_leave: bool,
    },
}

/// CR 508.4: what a creature put onto the battlefield attacking attacks.
/// CR 506.3, 508.4a-b: an entrant that can't attack it (not a creature,
/// not the attacking player's, outside combat, or a defender gone) enters
/// but never attacks.
#[mtg_de::via_value(crate)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "attack", rename_all = "snake_case", deny_unknown_fields)]
pub enum AttackEntry {
    /// Its controller chooses a defending player or a planeswalker one
    /// controls as it enters. A named player restricts both alternatives
    /// to that seat (CR 702.116a).
    Chosen {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        player: Option<Ref>,
    },
    /// The player `player` names ("attacking that player").
    Player { player: Ref },
    /// The player or planeswalker `object` was attacking when a cost moved
    /// it, read from the paid-cost facts (CR 702.49c); none if it was not
    /// attacking anything (CR 506.4c) or that defender is gone (CR 508.4a,
    /// 506.3c).
    SameAs { object: Ref },
}

impl Destination {
    /// Counters the moved object enters its new zone with (CR 122.6).
    pub fn entry_counters(&self) -> &[EntryCounter] {
        match self {
            Self::Battlefield { counters, .. } | Self::Exile { counters } => counters,
            _ => &[],
        }
    }
}

#[mtg_de::via_value(crate)]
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
    /// CR 715.2b and 715.4.
    #[serde(deserialize_with = "no_operands")]
    Lore,
    /// CR 702.87a, 711.2: level symbols read these counters.
    #[serde(deserialize_with = "no_operands")]
    Level,
    /// CR 702.62a, 701.56a: suspend and time travel read and change them.
    #[serde(deserialize_with = "no_operands")]
    Time,
    /// CR 122.1c: a destroy by an effect removes one instead, and damage
    /// to the permanent is prevented and removes one.
    #[serde(deserialize_with = "no_operands")]
    Shield,
    /// CR 122.1h: the permanent goes to exile instead of a graveyard.
    #[serde(deserialize_with = "no_operands")]
    Finality,
    Named {
        name: String,
    },
}

/// Counter names the pinned rules give meaning on objects or players: CR
/// 107.17 ticket, 122.1b keywords, 122.1c shield, 122.1d stun, 122.1e
/// loyalty, 122.1f poison, 122.1g defense, 122.1h finality, 122.1i rad,
/// 122.1j hone, 702.24 age, 702.32 fade, 702.62/702.63 time, 711 level,
/// 715 lore, 107.14 energy, and experience. A [`CounterKind::Named`] is a
/// counter with none of these meanings (CR 122.1).
/// https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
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

/// CR 122.5: the kind printed on a transfer or chosen at resolution.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum CounterSelection {
    Named(CounterKind),
    Chosen { var: u32 },
}

/// CR 701.15b, 701.37b: public facts of one incarnation, never abilities.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum ObjectDesignation {
    /// CR 723.3a: a marker on a permanent with a prepare spell.
    Prepared,
    Monstrous,
    Goaded,
    /// CR 701.54a: held only while control lasts.
    RingBearer,
    /// CR 709.5c: an unlocked door of a Room.
    Unlocked {
        half: SplitHalf,
    },
}

/// CR 709.5: one half of a split card (a Room's door).
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum SplitHalf {
    Left,
    Right,
}

impl CounterKind {
    /// CR 122.1: a kind whose complete rules the engine executes. The
    /// kernel check and every validated state admit exactly these.
    pub fn admitted(&self) -> bool {
        match self {
            Self::PlusOnePlusOne
            | Self::MinusOneMinusOne
            | Self::Stun
            | Self::Lore
            | Self::Level
            | Self::Time
            | Self::Shield
            | Self::Finality => true,
            Self::Keyword { keyword } => crate::supported_keyword_counter(*keyword),
            // CR 306.5b: intrinsic loyalty and additional loyalty on
            // entering planeswalkers (entry_counter_kind) are entry-only.
            Self::Loyalty => false,
            Self::Named { name } => plain_counter_name(name),
        }
    }
}

/// Player counters for poison and energy (CR 107.14, 122.1f, 704.5c).
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum PlayerCounterKind {
    Poison,
    Energy,
}

/// CR 111.1, 111.4: one quantity and its own token characteristics.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TokenPart {
    pub count: Amount,
    pub token: TokenSpec,
}

impl Verb {
    /// CR 111.1, 111.4: the controller creates tokens whose counts and
    /// characteristics are all printed, reading no binding.
    pub fn fixed_token_recipe(&self) -> bool {
        let fixed =
            |amount: &Option<Amount>| amount.as_ref().is_none_or(|a| a.as_fixed().is_some());
        matches!(self, Self::CreateTokens { controller, parts, .. }
        if controller.is_you()
            && parts.iter().all(|part| {
                part.count.as_fixed().is_some()
                    && matches!(&part.token, TokenSpec::Recipe(recipe)
                        if fixed(&recipe.power) && fixed(&recipe.toughness))
            }))
    }
}

impl TokenPart {
    /// CR 707.2, 707.9: only a sole copy has an original and copy exceptions.
    pub fn sole_copy(parts: &[Self]) -> Option<&TokenSpec> {
        match parts {
            [part] if matches!(part.token, TokenSpec::Copy { .. }) => Some(&part.token),
            _ => None,
        }
    }
}

#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "token", rename_all = "snake_case", deny_unknown_fields)]
pub enum TokenSpec {
    /// CR 111.3-111.4, 111.10: a token with exactly this recipe's
    /// characteristics; a predefined token's row, as its effect modified it.
    Recipe(TokenRecipe),
    /// CR 111.1, 707.2: a token that's a copy of the object `original`
    /// names on the battlefield, read once as the step is performed, or
    /// as it last existed once it has left (CR 400.7, 608.2h). Its
    /// copiable values are the original's, with `exceptions` (CR 707.9);
    /// counters, status and other effects are not copied.
    Copy {
        original: Ref,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        exceptions: Vec<CopyException>,
    },
}

impl TokenSpec {
    /// CR 111.1, 608.2h: whether `created`, a created token's saved spec,
    /// is one this spec made ([`TokenRecipe::made`]).
    pub fn made(&self, created: &Self) -> bool {
        match (self, created) {
            (Self::Recipe(recipe), Self::Recipe(created)) => recipe.made(created),
            _ => self == created,
        }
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

/// A quoted ability granted by a continuous or copy effect (CR 113.10, 613.1f, 707.9a).
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(
    tag = "kind",
    content = "ability",
    rename_all = "snake_case",
    deny_unknown_fields
)]
pub enum GrantedAbility {
    /// CR 113.10a, 605.1a: a mana ability.
    Mana(crate::ManaAbility),
    /// CR 113.10a, 602.1: an activated ability that uses the stack.
    Activated(crate::ActivatedAbility),
    /// CR 113.10a, 603.1: a triggered ability whose source is the
    /// object that has it, in the ability's functioning zone.
    Triggered(crate::TriggeredAbility),
}

#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "change", rename_all = "snake_case", deny_unknown_fields)]
pub enum Change {
    /// Layer 7c: a signed modification. A resolving effect reads each
    /// amount once, as it begins (CR 608.2h, 611.2d); a negative delta is
    /// `Times { factor: -1 }`.
    PowerToughness { power: Amount, toughness: Amount },
    /// Layer 7b (CR 613.4b): a setter can leave either characteristic alone.
    SetPowerToughness {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        power: Option<Amount>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        toughness: Option<Amount>,
    },
    /// Layer 7d (CR 613.4d): the recipient's power and toughness trade
    /// values, after every 7a-7c effect and counter.
    SwitchPowerToughness,
    /// Layer 6. Never a fixed-colour protection keyword: those are
    /// [`Change::ColorProtection`].
    AddKeywords { keywords: Vec<KeywordAbility> },
    /// Layer 6 (CR 702.16a, 702.16g): protection from each of `colors`, one
    /// separate quality per colour. A chosen colour is named as the effect
    /// is applied and saved with it (CR 608.2d, 105.4).
    ColorProtection { colors: ColorsValue },
    /// CR 702.16a,g: protection from fixed characteristic predicates.
    QualityProtection { qualities: Vec<Pred> },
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
    /// Layer 6 (CR 113.10, 113.10a, 613.1f): a quoted ability the
    /// recipients have. It belongs to the object that has it: that object
    /// pays its costs and "you" is whoever activates it (CR 109.5).
    GrantAbility { ability: GrantedAbility },
    /// Layer 5 (CR 105.3, 613.1e): `Set` makes the recipient's colors
    /// exactly `colors`; `Add` adds them to its other colors.
    Colors { op: ChangeOp, colors: ColorsValue },
    /// Layer 4.
    AddTypes { kinds: Vec<CardKind> },
    /// CR 205.4b, 613.1d: independent of card types and subtypes.
    AddSupertype { supertype: Supertype },
    /// Layer 4 (CR 205.1a-b, 205.3d): add subtypes of one family, keeping
    /// the existing ones, or replace every subtype of that family. Only a
    /// recipient of the family's card type has subtypes of it. Replacing
    /// every land subtype with basic land types (CR 305.7) also removes the
    /// abilities the land's rules text generates and grants each new type's
    /// intrinsic mana ability (CR 305.6); granted abilities, other card
    /// types and supertypes stay.
    Subtypes {
        op: ChangeOp,
        family: SubtypeFamily,
        subtypes: Vec<String>,
    },
    /// Layer 4 (CR 205.1a): the new card types replace the existing ones,
    /// and subtypes no remaining card type correlates with are removed.
    /// Supertypes are kept (CR 205.4b).
    SetCardTypes { kinds: Vec<CardKind> },
    /// Layer 4 (CR 205.1a): remove card types with their correlated subtypes.
    RemoveCardTypes { kinds: Vec<CardKind> },
    /// Layer 4 (CR 205.3m): the recipient is every creature type.
    AllCreatureTypes,
    /// Layer 2.
    Controller { player: PlayerExpr },
    /// Layer 1 (CR 613.2a, 707.2): the recipient's copiable values become
    /// those `of` has as the effect begins, and stay fixed while it lasts
    /// (CR 707.2b, 611.2c), with `exceptions` (CR 707.9). The change list
    /// holds nothing else.
    Copy {
        of: Ref,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        exceptions: Vec<CopyException>,
    },
}

/// CR 114.2: stable text for a named emblem, in checked ability order.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EmblemText {
    pub name: String,
    pub continuous: String,
    pub triggered: Vec<String>,
}

/// CR 707.9: what a copy effect changes in the values it copies; the
/// exception is part of the copiable values (CR 707.9a).
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "exception", rename_all = "snake_case", deny_unknown_fields)]
pub enum CopyException {
    /// CR 707.9a: "except it has this ability": the copy also has the
    /// printed activated ability that made it.
    ThisAbility {},
    /// CR 707.9a: a quoted ability added as the copy enters.
    Ability { ability: Box<GrantedAbility> },
    /// CR 707.9b, 707.9d: the copy also has the card types in `add` ("in
    /// addition to its other types", so a type-defining ability is still
    /// copied) and lacks the supertypes in `remove_supertypes`.
    Types {
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        add: Vec<CardKind>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        remove_supertypes: Vec<Supertype>,
    },
    /// CR 707.9a: the copy also has these keyword abilities.
    Keywords { keywords: Vec<KeywordAbility> },
    /// CR 707.9b, 205.3d: the copy also has these subtypes "in addition
    /// to its other types"; each joins only an object of its correlated
    /// card type, so a type-defining ability is still copied (CR 707.9d).
    Subtypes { add: Vec<String> },
    /// CR 707.9b, 707.9d: the copy's base power and toughness are these
    /// constants, and a characteristic-defining ability of the original
    /// that defines them is not copied.
    BasePowerToughness {
        power: Quantity,
        toughness: Quantity,
    },
    /// CR 707.9b, 105.1: the copy is exactly these colors; a color the
    /// original's characteristic-defining ability set is not copied
    /// (CR 707.9d).
    Colors { colors: Vec<Color> },
    /// CR 707.9b, 202.3a: the copy has no mana cost, so its mana value
    /// is 0.
    NoManaCost {},
}

impl CopyException {
    /// Whether this exception changes characteristics (CR 707.9b) that a
    /// copy of these values keeps, with each list nonempty and each
    /// keyword one the engine applies; `ThisAbility` is resolved by its
    /// executor.
    pub fn valid_change(&self) -> bool {
        match self {
            Self::ThisAbility {} | Self::Ability { .. } => false,
            Self::Types {
                add,
                remove_supertypes,
            } => {
                (!add.is_empty() || !remove_supertypes.is_empty())
                    && add
                        .iter()
                        .all(|kind| !matches!(kind, CardKind::Instant | CardKind::Sorcery))
            }
            Self::Keywords { keywords } => crate::supported_temporary_keywords(keywords),
            Self::Subtypes { add } => {
                !add.is_empty()
                    && add.iter().enumerate().all(|(i, subtype)| {
                        super::subtype_card_type(subtype).is_some() && !add[..i].contains(subtype)
                    })
            }
            Self::BasePowerToughness { power, toughness } => {
                !power.is_negative() && !toughness.is_negative()
            }
            Self::Colors { colors } => {
                !colors.is_empty()
                    && colors
                        .iter()
                        .enumerate()
                        .all(|(i, color)| *color != Color::C && !colors[..i].contains(color))
            }
            Self::NoManaCost {} => true,
        }
    }

    /// CR 707.9d: whether this exception sets the copy's power and
    /// toughness, so the original's defining ability for them is not
    /// copied.
    pub fn sets_power_toughness(&self) -> bool {
        matches!(self, Self::BasePowerToughness { .. })
    }
}

/// CR 205.4a: a supertype a copy exception removes.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Supertype {
    Legendary,
    Basic,
    Snow,
}

/// CR 105.3, 105.4: the colors a [`Change::Colors`] sets or adds.
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "value", rename_all = "snake_case", deny_unknown_fields)]
pub enum ColorsValue {
    /// CR 903.4f, 702.124c: colors outside the controller's combined commander identity.
    OutsideCommanderIdentity {},
    /// The printed colors.
    Listed { colors: Vec<Color> },
    /// CR 608.2d, 608.2h: the colors an enclosing decided
    /// [`Node::Choose`] over [`ValueDomain::Colors`] bound to `var`, chosen
    /// as the effect is applied and saved with it for as long as it lasts.
    Chosen { var: u32 },
    /// CR 607.2d, 614.12: the color the static's source chose as it entered
    /// (`StaticEffect::ChooseOnEntry`); with none chosen it sets nothing.
    SourceChosen {},
}

impl ColorsValue {
    /// The printed colors; `None` for a dynamic value.
    pub fn listed(&self) -> Option<&[Color]> {
        match self {
            Self::Listed { colors } => Some(colors),
            Self::Chosen { .. } | Self::SourceChosen {} | Self::OutsideCommanderIdentity {} => None,
        }
    }
}

impl Change {
    /// Whether every amount this change reads is fixed: a count or X is
    /// read as the effect begins (CR 608.2h, 611.2d).
    pub fn fixed_amounts(&self) -> bool {
        match self {
            Self::PowerToughness { power, toughness } => {
                power.as_fixed().is_some() && toughness.as_fixed().is_some()
            }
            Self::SetPowerToughness { power, toughness } => power
                .iter()
                .chain(toughness)
                .all(|amount| amount.as_fixed().is_some()),
            _ => true,
        }
    }

    /// CR 613.1f: unquoted grants precede any quoted abilities.
    pub fn grants_unquoted(&self) -> bool {
        self.grants_keywords() || matches!(self, Self::QualityProtection { .. })
    }

    /// Grants representable by KeywordAbility only.
    pub fn grants_keywords(&self) -> bool {
        matches!(
            self,
            Self::AddKeywords { .. } | Self::ColorProtection { .. }
        )
    }

    /// The keywords this grant can give: a chosen colour may be any of the
    /// five (CR 105.1).
    pub fn possible_keywords(&self) -> Vec<KeywordAbility> {
        use crate::fixed_color_protection::{KEYWORDS, keyword_for_color};
        match self {
            Self::AddKeywords { keywords } => keywords.clone(),
            Self::ColorProtection {
                colors: ColorsValue::Listed { colors },
            } => colors
                .iter()
                .filter_map(|c| keyword_for_color(*c))
                .copied()
                .collect(),
            Self::ColorProtection { .. } => KEYWORDS.to_vec(),
            _ => Vec::new(),
        }
    }

    /// The one layer this change belongs to (CR 613.1, 613.4). A switch is
    /// in layer 7d, which applies straight after 7c's changes.
    pub fn layer(&self) -> Layer {
        match self {
            Self::PowerToughness { .. } | Self::SwitchPowerToughness => Layer::PowerToughnessModify,
            Self::SetPowerToughness { .. } => Layer::PowerToughnessSet,
            Self::AddKeywords { .. }
            | Self::ColorProtection { .. }
            | Self::QualityProtection { .. }
            | Self::RemoveKeywords { .. }
            | Self::RemoveAllAbilities { .. }
            | Self::ForbidKeywords { .. }
            | Self::GrantAbility { .. } => Layer::Ability,
            Self::Colors { .. } => Layer::Color,
            Self::AddSupertype { .. }
            | Self::AddTypes { .. }
            | Self::Subtypes { .. }
            | Self::AllCreatureTypes
            | Self::SetCardTypes { .. }
            | Self::RemoveCardTypes { .. } => Layer::Type,
            Self::Controller { .. } => Layer::Control,
            Self::Copy { .. } => Layer::Copy,
        }
    }
}

impl Verb {
    /// CR 120.2: one damage clause naming one recipient part.
    pub fn damage(source: Ref, to: DamageTo, amount: Amount) -> Self {
        Self::Damage {
            source,
            hits: vec![DamageHit {
                to: vec![to],
                amount,
            }],
        }
    }

    /// One counter clause (CR 122.6).
    pub fn put_counters(on: SetExpr, counter: CounterKind, amount: Amount) -> Self {
        Self::PutCounters {
            parts: vec![CounterPart {
                on,
                counter,
                amount,
            }],
        }
    }

    /// The one clause of a single-part placement.
    pub fn sole_counter_part(&self) -> Option<&CounterPart> {
        match self {
            Self::PutCounters { parts } => match parts.as_slice() {
                [part] => Some(part),
                _ => None,
            },
            _ => None,
        }
    }

    /// CR 608.2c: the one set of permanents a step acts on without moving
    /// them, which a later step of the same resolution can call "those".
    pub fn acted_set_mut(&mut self) -> Option<&mut SetExpr> {
        match self {
            Self::PutCounters { parts } => match parts.as_mut_slice() {
                [part] => Some(&mut part.on),
                _ => None,
            },
            Self::Tap { what } | Self::Untap { what } => Some(what),
            _ => None,
        }
    }

    /// [`Self::acted_set_mut`], read.
    pub fn acted_set(&self) -> Option<&SetExpr> {
        match self {
            Self::PutCounters { parts } => match parts.as_slice() {
                [part] => Some(&part.on),
                _ => None,
            },
            Self::Tap { what } | Self::Untap { what } => Some(what),
            _ => None,
        }
    }

    /// A signed P/T change, a P/T switch or a keyword grant, alone, for a
    /// duration its [`ContinuousKind`] admits (CR 611.2a-c, 613.1f,
    /// 613.4c-d, 514.2).
    pub fn temporary_modification(&self) -> Option<(&SetExpr, &Change)> {
        match self {
            Self::Continuous { what, changes, .. } => match changes.as_slice() {
                [change]
                    if change.grants_unquoted()
                        || matches!(
                            change,
                            Change::PowerToughness { .. } | Change::SwitchPowerToughness
                        ) =>
                {
                    Some((what, change))
                }
                _ => None,
            },
            _ => None,
        }
    }

    /// CR 608.2b, 611.2c: a resolving continuous effect whose changes read
    /// no announced target, so it changes every object of its set alike.
    /// Returns that set.
    pub fn uniform_continuous(&self) -> Option<&SetExpr> {
        let Self::Continuous {
            what,
            changes,
            until,
        } = self
        else {
            return None;
        };
        // The changes alone, on a set that names no target.
        let changes_only = Node::Do(Self::Continuous {
            what: SetExpr::source(),
            changes: changes.clone(),
            until: until.clone(),
        });
        target_slots(&changes_only).is_empty().then_some(what)
    }

    /// CR 115.3, 608.2b: the verb acts once on every announced slot,
    /// `0..count`, as one set.
    pub fn batches_targets(&self, count: usize) -> bool {
        let whole = |what: &SetExpr| matches!(what, SetExpr::Targets { slots } if slots.iter().copied().eq(0..count as u32));
        // CR 608.2b, 611.2c: one continuous effect on every legal member
        // ("they each get +2/+2", "become the color of your choice").
        if let Some(what) = self.uniform_continuous() {
            return whole(what);
        }
        match self {
            Self::Tap { what }
            | Self::Untap { what }
            | Self::PhaseOut { what }
            | Self::Destroy {
                what,
                regeneration_forbidden: false,
            }
            | Self::Move {
                what,
                to:
                    Destination::Exile { .. }
                    | Destination::ExileLinkedToSource { .. }
                    | Destination::ExileUntilSourceLeaves
                    | Destination::OwnerHand
                    | Destination::OwnerLibraryShuffled
                    | Destination::Battlefield { .. },
            } => whole(what),
            Self::AddExistingCounters {
                on,
                players: None,
                amount,
            } => amount.reads_held_kind() && whole(on),
            // CR 502.3, 608.2b, 611.2c: one rule per legal member.
            Self::InstallRule {
                rule:
                    InstallableRule::UntapSkip {
                        affects: target, ..
                    },
                ..
            }
            | Self::RestrictCombat {
                affects: CombatProhibitionScope::Target { target },
                ..
            } => whole(target),
            // CR 120.3, 608.2b: one damage event dealing the amount to each
            // legal member of the whole group.
            Self::Damage {
                source: Ref::Source,
                hits,
            } if matches!(hits.as_slice(), [DamageHit { to, .. }]
                if matches!(to.as_slice(), [DamageTo::Objects { set }] if whole(set))) =>
            {
                let reads = Node::Do(Self::damage(
                    Ref::Source,
                    DamageTo::Ref { who: Ref::Source },
                    hits[0].amount.clone(),
                ));
                target_slots(&reads).is_empty()
            }
            // CR 120.3, 608.2f: one damage event, hit `k` dealing the shared
            // amount, or slot `k`'s announced share (CR 601.2d), to slot
            // `k`; an illegal member's hit has no recipient. One hit is the
            // one-target form its own slot rules decide.
            Self::Damage {
                source: Ref::Source,
                hits,
            } if count >= 2 => hits.first().is_some_and(|DamageHit { amount, .. }| {
                let reads = Node::Do(Self::damage(
                    Ref::Source,
                    DamageTo::Ref { who: Ref::Source },
                    amount.clone(),
                ));
                let share = |slot| Amount::Var {
                    of: Ref::DividedShare { slot },
                };
                let divided = *amount == share(0);
                hits.len() == count
                    && target_slots(&reads).is_empty()
                    && (0..count as u32).zip(hits).all(|(slot, hit)| {
                        (if divided {
                            hit.amount == share(slot)
                        } else {
                            hit.amount == *amount
                        }) && hit.to
                            == [DamageTo::Ref {
                                who: Ref::Target { slot },
                            }]
                    })
            }),
            // CR 601.2d, 608.2f: one placement event, part `k` putting
            // slot `k`'s announced share on slot `k`.
            Self::PutCounters { parts } if count >= 2 => {
                parts.len() == count
                    && (0..count as u32).zip(parts).all(|(slot, part)| {
                        part.on == SetExpr::target(slot)
                            && part.counter == parts[0].counter
                            && part.amount
                                == (Amount::Var {
                                    of: Ref::DividedShare { slot },
                                })
                    })
            }
            _ => false,
        }
    }
}

/// Whether a change adds to or replaces a recipient's subtypes of one family
/// or its colors (CR 105.3, 205.1b).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ChangeOp {
    Add,
    Set,
}

/// The card type a subtype correlates with (CR 205.3d, 205.3i).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SubtypeFamily {
    Creature,
    Land,
}

/// How long a continuous effect lasts (CR 611.2a-b).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Until {
    /// CR 514.2: until the cleanup step of the turn it was created in.
    EndOfTurn,
    EndOfCombat,
    /// Until the controller's next turn begins.
    ControllerNextTurn,
    /// CR 514.2, 611.2a: through the cleanup step of the controller's next
    /// turn ("until the end of your next turn").
    EndOfControllerNextTurn,
    /// CR 500.4: until `step` next begins in a turn of the controller ("until
    /// your next end step", "until the beginning of your next upkeep"). The
    /// turn is its owner's even after they leave the game (CR 800.4j); if
    /// the controller left before that turn began, it ends where that turn
    /// would have begun (CR 800.4m).
    ControllerNextStep {
        step: crate::BeginningStep,
    },
    /// CR 611.2b: for as long as `cond` holds, read by
    /// [`super::check_cond`] at [`super::CondSite::Duration`]. It ends the
    /// first time `cond` is false and never starts again; if `cond` is false
    /// as the effect is created, it starts only if `cond` becomes true
    /// before its spell or ability finishes resolving.
    AsLongAs {
        cond: Cond,
    },
    /// No stated duration or the rest of the game (CR 611.2a).
    Indefinite,
}

/// CR 613.1: how a resolving continuous effect groups its changes. Each kind
/// has one rule for what it may last ([`Self::admits_until`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContinuousKind {
    /// CR 613.1b: control alone.
    Control,
    /// CR 613.4c-d: one signed power/toughness change or switch alone.
    Pump,
    /// CR 613.1f: one keyword grant, quoted ability grants, or both.
    Grant,
    /// CR 613.1d-f, 613.4b: fixed characteristic values over layers 4-7b.
    Setter,
    /// CR 608.2c, 701.47a: each member of a bound pool (Amass's Army) gains
    /// creature subtypes for as long as it remains.
    PoolSubtypes,
}

impl ContinuousKind {
    /// A grant to a counted pool follows the grant's duration. Only a
    /// subtype change uses the bound pool's indefinite duration.
    pub fn of(what: &SetExpr, changes: &[Change]) -> Self {
        if Self::grants(changes) {
            return Self::Grant;
        }
        if let SetExpr::Pool {
            pool: Ref::BoundVar { .. },
        } = what
        {
            return Self::PoolSubtypes;
        }
        match changes {
            [Change::Controller { .. }] => Self::Control,
            [Change::PowerToughness { .. } | Change::SwitchPowerToughness] => Self::Pump,
            _ => Self::Setter,
        }
    }

    /// CR 113.10a, 613.1f: keywords first, if any, then quoted abilities.
    pub fn grants(changes: &[Change]) -> bool {
        let keywords = changes.iter().take_while(|c| c.grants_unquoted()).count();
        let quotes = &changes[keywords..];
        !changes.is_empty()
            && quotes
                .iter()
                .all(|c| matches!(c, Change::GrantAbility { .. }))
    }

    /// CR 611.2a-b, 514.2, 800.4m: the durations each kind is admitted with.
    /// An "as long as" bound is admitted here and then read by the checker
    /// at [`super::CondSite::Duration`]. [`Self::duration_refusal`] reads
    /// it.
    pub fn admits_until(self, until: &Until) -> bool {
        use Until as U;
        match self {
            Self::Control => matches!(
                until,
                U::EndOfTurn | U::EndOfControllerNextTurn | U::Indefinite | U::AsLongAs { .. }
            ),
            // CR 500.5a, 511.2: "until end of combat" (Murk Dwellers).
            Self::Pump => matches!(until, U::EndOfTurn | U::ControllerNextTurn | U::EndOfCombat),
            Self::Grant => matches!(
                until,
                U::EndOfTurn
                    | U::ControllerNextTurn
                    | U::EndOfControllerNextTurn
                    | U::AsLongAs { .. }
            ),
            // CR 611.2a, 400.7: with no stated duration a setter lasts
            // while its recipient remains the same object. CR 500.5a:
            // "until end of combat" (Jade Statue).
            Self::Setter => matches!(
                until,
                U::EndOfTurn
                    | U::ControllerNextTurn
                    | U::EndOfCombat
                    | U::AsLongAs { .. }
                    | U::Indefinite
            ),
            Self::PoolSubtypes => *until == U::Indefinite,
        }
    }

    /// CR 611.2a-b: the named reason a continuous effect's duration is
    /// refused, or `None` when it is admitted. The checker, the stored-effect
    /// invariant and restore read this one rule.
    pub fn duration_refusal(
        what: &SetExpr,
        changes: &[Change],
        until: &Until,
    ) -> Option<&'static str> {
        let kind = Self::of(what, changes);
        // CR 611.2a, 400.7: a grant with no stated duration stays
        // with the captured card until it leaves exile.
        if kind == Self::Grant
            && matches!(
                what,
                SetExpr::LiveResult {
                    zone: super::ResultZone::Exile,
                    ..
                }
            )
        {
            return (*until != Until::Indefinite).then_some("exile grant duration");
        }
        // CR 611.2a: an unbounded keyword grant follows the actual result objects.
        if kind == Self::Grant
            && *until == Until::Indefinite
            && matches!(
                what,
                SetExpr::LiveResult {
                    zone: super::ResultZone::Battlefield,
                    ..
                } | SetExpr::Pool {
                    pool: Ref::StepResult {
                        role: StepRole::Objects,
                        ..
                    }
                }
            )
            && matches!(changes, [change] if change.grants_unquoted())
        {
            return None;
        }
        // CR 613.4d, 514.2: a switch is printed only "until end of turn".
        if changes.contains(&Change::SwitchPowerToughness) && *until != Until::EndOfTurn {
            return Some("power and toughness switch duration");
        }
        if !kind.admits_until(until) {
            return Some(match kind {
                Self::Control => "gain control duration",
                Self::Pump => "pump duration",
                Self::Grant => "keyword grant duration",
                Self::Setter => "characteristic setter values or duration",
                Self::PoolSubtypes => "bound characteristic setter type or duration",
            });
        }
        // CR 205.3d, 611.2a, 613.1d,f: resolving creature subtypes alone,
        // ability loss and ability prohibition require a printed duration.
        if kind == Self::Setter && *until == Until::Indefinite {
            if !changes.is_empty()
                && changes
                    .iter()
                    .all(|c| matches!(c, Change::Subtypes { .. } | Change::AllCreatureTypes))
            {
                return Some("creature subtypes duration");
            }
            if changes.iter().any(|c| {
                matches!(
                    c,
                    Change::RemoveAllAbilities { .. }
                        | Change::RemoveKeywords { .. }
                        | Change::ForbidKeywords { .. }
                )
            }) {
                return Some("ability loss duration");
            }
        }
        None
    }
}

impl Verb {
    /// A continuous effect's duration admitted by its kind; `None` for any
    /// other verb.
    pub fn continuous_admits_until(&self) -> Option<bool> {
        match self {
            Self::Continuous {
                what,
                changes,
                until,
            } => Some(ContinuousKind::duration_refusal(what, changes, until).is_none()),
            _ => None,
        }
    }
}

/// CR 701.23: what a search looks for and where the found cards go. An
/// empty filter is a search "simply for a quantity of cards": the searcher
/// must find `maximum`, or as many as the library holds (CR 701.23d). With a
/// stated quality they may find any number up to `maximum` (CR 701.23b). The
/// found cards move together to `to`; `reveal` shows them first (CR 701.23e).
#[mtg_de::via_value(crate)]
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

/// CR 118.9, 601.2b, 601.2f: what a resolution cast pays in place of its
/// mana cost. Any alternative excludes every other alternative cost
/// (CR 118.9a); additional costs and increases still apply (CR 118.9d).
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "cost", rename_all = "snake_case", deny_unknown_fields)]
pub enum PlayCost {
    #[default]
    Printed,
    /// "Without paying its mana cost": X is 0 (CR 107.3b).
    Free,
    /// "By paying [mana] rather than its mana cost"; the alternative
    /// includes no X, so X is 0 (CR 107.3b).
    Alternative { mana: crate::ManaCost },
}

impl PlayCost {
    pub fn is_printed(&self) -> bool {
        *self == Self::Printed
    }

    pub fn is_free(&self) -> bool {
        *self == Self::Free
    }
}

/// CR 603.7b, 603.7c: a delayed watch of an ordinary event pattern.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DelayedEvent {
    pub pattern: EventPattern,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub next_turn_only: bool,
    /// CR 603.7b: register through the end of the current turn.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub this_turn: bool,
}

impl DelayedEvent {
    pub fn step(step: crate::BeginningStep, active: PlayerExpr, next_turn_only: bool) -> Self {
        Self {
            pattern: EventPattern::StepBegins { step, active },
            next_turn_only,
            this_turn: false,
        }
    }

    /// CR 400.7, 603.7c, 700.4: test the captured target's identity at death.
    pub fn target_dies_this_turn(slot: u32) -> Self {
        Self {
            pattern: EventPattern::Dies {
                object: Pred(vec![Atom::Is {
                    object: Ref::Target { slot },
                }]),
            },
            next_turn_only: false,
            this_turn: true,
        }
    }

    pub fn watched_target(&self) -> Option<u32> {
        match &self.pattern {
            EventPattern::Dies { object } if self.this_turn && !self.next_turn_only => {
                match object.0.as_slice() {
                    [
                        Atom::Is {
                            object: Ref::Target { slot },
                        },
                    ] => Some(*slot),
                    _ => None,
                }
            }
            _ => None,
        }
    }
}

/// A replacement effect installed by a resolving instruction.
#[mtg_de::via_value(crate)]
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
        /// CR 702.35a: the move is replaced only when this event causes it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cause: Option<MoveCause>,
    },
    /// CR 614.1a, 701.8a: "If [a permanent] would be destroyed, [this]
    /// instead". Only a printed static ability states it.
    Destroyed {
        affects: Scope,
        instead: DestroyedInstead,
    },
}

/// What a static ability does instead of a destruction.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum DestroyedInstead {
    /// CR 701.19b: "regenerate it".
    Regenerate,
    /// CR 702.89a: "instead remove all damage marked on it and destroy this
    /// Aura".
    DestroySource,
}

impl ReplacementRule {
    /// CR 701.19b, 702.89a: a permanent regenerates itself, and an Aura is
    /// destroyed in place of the permanent it enchants.
    pub(crate) fn static_destruction(&self, subtypes: &[String]) -> bool {
        match self {
            Self::Destroyed { affects, instead } => match instead {
                DestroyedInstead::Regenerate => *affects == Scope::Source,
                DestroyedInstead::DestroySource => {
                    affects.attachment().is_some_and(<[Atom]>::is_empty)
                        && subtypes.iter().any(|subtype| subtype == "Aura")
                }
            },
            _ => false,
        }
    }
}

/// The event that must cause a replaced move.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum MoveCause {
    /// CR 701.9a: the card is discarded.
    Discard,
}

/// CR 611.2c, 400.7: the class is read at each move. A damage result
/// limits membership to the incarnations hit by the indicated step.
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "scope", rename_all = "snake_case", deny_unknown_fields)]
pub enum MoveSubject<T, C = Vec<T>> {
    Target { target: T },
    Matching { filter: Pred },
    Captured { objects: C, filter: Pred },
}

impl ReplacementRule {
    /// CR 614.1a, 700.4: an initial identity operand names a single
    /// announced permanent or membership in an earlier step's object set.
    pub fn battlefield_exile_subject(&self) -> Option<MoveSubject<u32, u32>> {
        let Self::Move {
            affects:
                Scope::Matching {
                    filter,
                    member: None,
                    zone: ZoneExpr::Battlefield,
                },
            from: Some(ZoneExpr::Battlefield),
            to: ZoneExpr::Graveyards,
            instead: Destination::Exile { counters },
            cause: None,
        } = self
        else {
            return None;
        };
        if !counters.is_empty() {
            return None;
        }
        match filter.0.as_slice() {
            [
                Atom::Is {
                    object: Ref::Target { slot },
                },
            ] => Some(MoveSubject::Target { target: *slot }),
            [
                Atom::Is {
                    object:
                        Ref::StepResult {
                            step,
                            role: StepRole::Objects,
                        },
                },
                rest @ ..,
            ] => Some(MoveSubject::Captured {
                objects: *step,
                filter: Pred(rest.to_vec()),
            }),
            _ => Some(MoveSubject::Matching {
                filter: filter.clone(),
            }),
        }
    }

    pub fn battlefield_exile_target(&self) -> Option<u32> {
        match self.battlefield_exile_subject()? {
            MoveSubject::Target { target } => Some(target),
            _ => None,
        }
    }
}

/// CR 611.2a-c: a rule a resolving instruction installs for a duration.
/// Each arm carries the payload of the static rule it shares readers with
/// (`StaticRule::PlayerRestriction`, `DamageCantBePrevented`,
/// `ActivationProhibition`). The affected
/// players are read once, as the rule is installed (CR 608.2h); the compiler
/// admits only player sets no game event can grow, since a rules-changing
/// effect is not locked to its first players (CR 611.2c).
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "rule", rename_all = "snake_case", deny_unknown_fields)]
pub enum InstallableRule {
    /// CR 101.2: the players `player` names as the rule is installed can't
    /// take `action`.
    Player(PlayerRestriction),
    /// CR 611.2c, 702.11c, 702.16j, 702.18a.
    PlayerKeywords {
        player: PlayerExpr,
        keywords: Vec<KeywordAbility>,
    },
    /// CR 402.2, 514.1.
    MaximumHandSize {
        player: PlayerExpr,
        change: HandSizeChange,
    },
    /// CR 615.12: matching damage can't be prevented.
    DamageCantBePrevented { event: DamageEvent },
    /// CR 602.5, 701.35a: the named permanent's activated abilities can't be
    /// activated. The ban binds the incarnation the reference names as the
    /// rule is installed (CR 400.7), whoever controls it later.
    Activation(ActivationProhibition<Ref>),
    /// CR 113.10, 611.2a, 611.2f: a rule over the spells a player casts
    /// after it is installed ("as you cast spells from your hand this turn,
    /// they gain cascade"; "the next noncreature spell you cast this turn
    /// has cascade").
    SpellRule(SpellRule),
    /// CR 502.3, 400.7: each permanent `affects` names as the rule is
    /// installed doesn't untap during its controller's untap step. A `next`
    /// rule is spent by the first such step to begin (Vorinclex, Voice of
    /// Hunger); otherwise it lasts its "as long as" bound (Tidebinder Mage).
    UntapSkip { affects: SetExpr, next: bool },
}

impl InstallableRule {
    /// CR 611.2a, 514.2, 800.4m: the durations each installed rule is
    /// admitted with. Player rules last until cleanup, the controller's next
    /// turn or game end. A player restriction can also last through that
    /// next turn. Damage and spell rules last until cleanup. An
    /// activation ban lasts until its controller's next turn begins (detain,
    /// CR 701.35a); an untap skip has its `next` step or an "as long as"
    /// bound (CR 611.2b). The checker, the stored-effect invariant and restore read
    /// this one predicate.
    pub fn admits_until(&self, until: &Until) -> bool {
        match self {
            Self::Player(_) if *until == Until::EndOfControllerNextTurn => true,
            Self::Player(_) | Self::PlayerKeywords { .. } | Self::MaximumHandSize { .. } => {
                matches!(
                    until,
                    Until::EndOfTurn | Until::ControllerNextTurn | Until::Indefinite
                )
            }
            Self::DamageCantBePrevented { .. } | Self::SpellRule(_) => *until == Until::EndOfTurn,
            Self::Activation(_) => *until == Until::ControllerNextTurn,
            // A `next` rule ends at its step or as its permanent leaves.
            Self::UntapSkip { next: true, .. } => *until == Until::Indefinite,
            Self::UntapSkip { next: false, .. } => matches!(until, Until::AsLongAs { .. }),
        }
    }
}

/// One game action. A verb acts on every member of its operands as one
/// simultaneous event unless its rule says otherwise (CR 608.2c, 101.4).
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "verb", rename_all = "snake_case", deny_unknown_fields)]
pub enum Verb {
    /// CR 707.10: put copies of the named spell or ability on the stack
    /// without casting or activating them.
    CopyStackObject {
        what: Ref,
        copier: PlayerExpr,
        count: Amount,
        may_retarget: bool,
    },
    /// CR 115.7a/d: change the announced targets of a spell or ability on
    /// the stack.
    RetargetStackObject {
        what: Ref,
        mode: RetargetMode,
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
    /// CR 104.2b, 104.3e: an effect states that `player` wins or loses the
    /// game. A player who can't win or can't lose doesn't (CR 101.2).
    GameResult {
        player: PlayerExpr,
        result: PlayerResult,
    },
    /// CR 114.1-4: `player` gets an emblem with these abilities, which
    /// function in the command zone. Card and permanent filters cannot
    /// match it (CR 114.5).
    CreateEmblem {
        player: PlayerExpr,
        /// CR 114.2, 701.54c: a uniquely named grant and its public lines.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        printed: Option<Box<EmblemText>>,
        triggered: Vec<crate::TriggeredAbility>,
        statics: Vec<crate::StaticAbility>,
    },
    /// CR 500.8: `phases`, in order, directly after the current phase.
    /// With `during`, only while the current phase is of that kind ("after
    /// this main phase"); otherwise nothing is added.
    AddPhases {
        during: Option<AddedPhase>,
        phases: Vec<AddedPhase>,
    },
    Fight {
        first: Ref,
        second: Ref,
    },
    /// CR 120.2, 120.4: `source` deals each hit's damage at once; a
    /// recipient named by several hits is dealt their sum as one event.
    Damage {
        source: Ref,
        hits: Vec<DamageHit>,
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
    /// CR 702.26b, d, g, h: the permanents phase out as one simultaneous
    /// event, so an attachment whose host is in the set phases out
    /// indirectly with it.
    PhaseOut {
        what: SetExpr,
    },
    /// CR 122.
    GiveCounters {
        player: PlayerExpr,
        counter: PlayerCounterKind,
        amount: Amount,
    },
    /// CR 122.6, 608.2c: each part puts its counters on each object it
    /// names. The parts are one simultaneous placement; an object two parts
    /// name gets both, one event per object carrying every kind.
    PutCounters {
        parts: Vec<CounterPart>,
    },
    /// CR 701.34a: each permanent in `on` and each player `players`
    /// denotes gets `amount` more counters of each kind already there.
    /// CR 701.10e: omit players only for doubling. Here alone,
    /// CountersOn { Recipient, None } reads each kind's own balance
    /// on the recipient. Elsewhere an unnamed kind counts all kinds.
    AddExistingCounters {
        on: SetExpr,
        #[serde(skip_serializing_if = "Option::is_none")]
        players: Option<PlayerExpr>,
        amount: Amount,
    },
    /// CR 717.2a: the source permanent's level becomes N.
    SetClassLevel {
        level: u8,
    },
    /// CR 701.15, 701.37: set an object designation.
    DesignateObjects {
        on: SetExpr,
        designation: ObjectDesignation,
    },
    /// CR 122.5, 608.2f: remove from `from` and place on each of `to` in
    /// one action; `amount` is fixed or each recipient's divided share.
    TransferCounters {
        from: Ref,
        to: SetExpr,
        counter: CounterSelection,
        amount: Amount,
    },
    /// CR 122.1, 609.3: remove up to the specified count from a legal target.
    /// `counter: None` is every kind; `amount: None` is all of them. Over
    /// several objects it is one simultaneous event (CR 608.2f).
    RemoveCounters {
        from: SetExpr,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        counter: Option<CounterKind>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        amount: Option<Quantity>,
    },
    /// CR 111.1, 701.7a: one simultaneous creation, in printed order.
    CreateTokens {
        controller: PlayerExpr,
        parts: Vec<TokenPart>,
        /// CR 111.1, 614.1c: the tokens enter tapped.
        #[serde(default, skip_serializing_if = "is_false")]
        tapped: bool,
        /// CR 508.4: the tokens enter attacking.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        attacking: Option<AttackEntry>,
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
    /// CR 707.12: the controller creates `count` copies of each card in
    /// `what` in the zone that card is in. The step result is the copies,
    /// which a later `Play` of this instruction may cast; an uncast copy
    /// ceases to exist at the next check (CR 704.5e).
    CopyCard {
        what: SetExpr,
        count: Amount,
    },
    /// CR 608.2g, 601.2a-i, 305.2a-b: the controller may cast (or play) one
    /// card of `what`, or with `any_number` each in turn, while this
    /// instruction resolves. A cast spell becomes the topmost object and no
    /// player receives priority. `cost` is what it pays in place of its
    /// mana cost ([`PlayCost`]).
    Play {
        what: SetExpr,
        action: PlayAction,
        #[serde(default, skip_serializing_if = "PlayCost::is_printed")]
        cost: PlayCost,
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
        /// CR 701.9a-b, 609.3: the cards to discard, with no count and no
        /// choice: `player` discards those members still in their own hand,
        /// in one event (another player may have chosen them).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        what: Option<SetExpr>,
    },
    /// CR 701.21: each denoted player chooses and sacrifices. Omitting the
    /// count sacrifices every qualifying permanent each denoted player
    /// controls, without a choice, in one event (CR 701.21a: "sacrifices
    /// all ... they control").
    Sacrifice {
        player: PlayerExpr,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        count: Option<Amount>,
        what: SetExpr,
    },
    /// CR 106.4.
    AddMana {
        player: PlayerExpr,
        production: ManaProduction,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        spend_restriction: Option<ManaUnitRule>,
        /// CR 106.4, 500.5, 514.2: "Until end of turn, you don't lose this
        /// mana as steps and phases end." The mana empties only as a
        /// cleanup step ends.
        #[serde(default, skip_serializing_if = "is_false")]
        kept_until_end_of_turn: bool,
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
    /// CR 611.2a-c, 613.1, 613.7b: one resolving continuous effect. Its
    /// changes apply, each in its own layer, to the set captured as the verb
    /// is performed, for the stated duration.
    Continuous {
        what: SetExpr,
        changes: Vec<Change>,
        until: Until,
    },
    /// CR 508.1c, 509.1b: a combat declaration restriction. A named scope
    /// is one object (`One`) or every legal member of a variable occurrence
    /// (`Targets{[0]}`), one stored restriction per member (CR 608.2b).
    RestrictCombat {
        affects: CombatProhibitionScope<SetExpr>,
        restriction: CombatRequirement,
        until: Until,
    },
    /// CR 614.1, 615.1, 611.2a: a resolving replacement effect.
    InstallReplacement {
        rule: ReplacementRule,
        until: Until,
    },
    /// CR 611.2a-c: a resolving rule that lasts `until`.
    InstallRule {
        rule: InstallableRule,
        until: Until,
    },
    /// CR 701.27.
    ChangeFace {
        what: Ref,
        change: FaceChange,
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

/// The checker module that describes a verb: its operands, audit, nesting
/// limits, capabilities and step result (`kir::check`'s `VerbDesc`). A new
/// verb names its family here and is described in that family's module.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum VerbFamily {
    Player,
    Play,
    Stack,
    Damage,
    Destroy,
    MoveZone,
    Status,
    Counters,
    Tokens,
    Library,
    Mana,
    Modify,
}

impl Verb {
    pub(crate) fn family(&self) -> VerbFamily {
        use VerbFamily as F;
        match self {
            Self::Draw { .. }
            | Self::GainLife { .. }
            | Self::LoseLife { .. }
            | Self::GameResult { .. }
            | Self::CreateEmblem { .. }
            | Self::SetDesignation { .. }
            | Self::AddPhases { .. }
            | Self::Discard { .. } => F::Player,
            Self::GrantPlay { .. } | Self::Play { .. } | Self::AdditionalLandPlays { .. } => {
                F::Play
            }
            Self::CopyStackObject { .. }
            | Self::RetargetStackObject { .. }
            | Self::Counter { .. } => F::Stack,
            Self::Damage { .. } | Self::Fight { .. } => F::Damage,
            Self::Destroy { .. } | Self::Sacrifice { .. } => F::Destroy,
            Self::Move { .. } | Self::ReturnFromLinkedExile => F::MoveZone,
            Self::Tap { .. }
            | Self::Untap { .. }
            | Self::PhaseOut { .. }
            | Self::ChangeFace { .. } => F::Status,
            Self::GiveCounters { .. }
            | Self::PutCounters { .. }
            | Self::AddExistingCounters { .. }
            | Self::SetClassLevel { .. }
            | Self::DesignateObjects { .. }
            | Self::TransferCounters { .. }
            | Self::RemoveCounters { .. } => F::Counters,
            Self::CreateTokens { .. } | Self::CopyCard { .. } => F::Tokens,
            Self::Mill { .. }
            | Self::ExileLibraryTop { .. }
            | Self::Search { .. }
            | Self::Shuffle { .. }
            | Self::PartitionLibraryTop { .. } => F::Library,
            Self::AddMana { .. } => F::Mana,
            Self::Continuous { .. }
            | Self::RestrictCombat { .. }
            | Self::InstallReplacement { .. }
            | Self::InstallRule { .. }
            | Self::Attach { .. } => F::Modify,
        }
    }
}

/// CR 726.1: a designation belongs to a player, independently of any card.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum PlayerDesignation {
    CitysBlessing,
    Monarch,
}

/// What [`Verb::GameResult`] does to its player.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PlayerResult {
    /// CR 104.2b: the game ends at once with this winner (CR 104.1).
    Wins,
    /// CR 104.3e, 104.5: the player leaves the game (CR 800.4a).
    Loses,
}

/// A phase kind [`Verb::AddPhases`] adds or anchors to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum AddedPhase {
    /// CR 505.1a: an added main phase is a postcombat main phase.
    Main,
    Combat,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum RetargetMode {
    ChooseNew,
    ChangeAll,
}
