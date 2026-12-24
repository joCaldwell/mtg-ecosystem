use crate::{BasicLandType, ColorHybridSymbol, Quantity, kir};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

pub(crate) fn is_false(value: &bool) -> bool {
    !*value
}

pub(crate) fn is_zero_u8(value: &u8) -> bool {
    *value == 0
}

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

impl Color {
    /// CR 105.1: its name in rules text.
    pub const fn word(self) -> &'static str {
        match self {
            Self::W => "white",
            Self::U => "blue",
            Self::B => "black",
            Self::R => "red",
            Self::G => "green",
            Self::C => "colorless",
        }
    }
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

    pub(crate) fn is_attachment(&self) -> bool {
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

pub fn basic_land_color(subtype: &str) -> Option<Color> {
    BasicLandType::from_subtype(subtype).map(BasicLandType::color)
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

/// Fixed-turn effects expire in the atomic cleanup action (CR 514.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Duration {
    UntilEndOfTurn,
}

/// CR 614.1a, 614.5: a quantity change a replacement makes to the
/// number of cards drawn, counters put, or damage, life or mana.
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
    /// CR 107.1a: "half that many, rounded up/down"
    Half { round_up: bool },
}

impl QuantityModification {
    pub fn validate(&self) -> Result<(), String> {
        let valid = match self {
            Self::Add { amount } | Self::Subtract { amount } => *amount > Quantity::zero(),
            Self::Multiply { factor } => *factor >= Quantity::from(2),
            Self::Half { .. } => true,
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
            Self::Half { round_up } => return result.divided(2, *round_up),
        }
        result
    }

    /// Two changes commute exactly when they are of the same kind, and
    /// halves when they round alike.
    pub fn commutes_with(&self, other: &Self) -> bool {
        matches!(
            (self, other),
            (Self::Add { .. }, Self::Add { .. })
                | (Self::Subtract { .. }, Self::Subtract { .. })
                | (Self::Multiply { .. }, Self::Multiply { .. })
        ) || (matches!(self, Self::Half { .. }) && self == other)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum CreatureRestriction {
    CantAttack,
    CantBlock,
    CantBeBlocked,
    CantAttackOrBlock,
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
    pub const ALL: [Self; 8] = [
        Self::PrecombatMain,
        Self::Upkeep,
        Self::Draw,
        Self::End,
        Self::BeginningOfCombat,
        Self::EndOfCombat,
        Self::PostcombatMain,
        Self::SecondMain,
    ];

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
