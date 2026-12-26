use crate::{BasicLandType, ColorHybridSymbol, ManaTest, ManaTypes, Quantity, SourceMarks, kir};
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

/// Mana of a cost that only some mana pays, and that no color says: {S}
/// (CR 107.4h), or what "Spend only [mana]" covers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ManaPart {
    pub amount: Quantity,
    pub by: ManaTest,
    /// CR 118.7: it is generic mana, which a cost reduction takes off.
    #[serde(default, skip_serializing_if = "is_false")]
    pub reducible: bool,
}

impl ManaPart {
    fn symbols(&self) -> String {
        let one = match Vec::from(self.by.colors)[..] {
            _ if self.reducible => None,
            [] if self.by == ManaPart::snow().by => Some("{S}".to_owned()),
            [color] => Some(format!("{{{color:?}}}")),
            _ => None,
        };
        match (one, self.amount.to_usize()) {
            (Some(one), Some(amount)) => one.repeat(amount),
            _ => format!("{{{}}}", self.amount),
        }
    }
}

/// The mana of a cost. What reads it whole asks [`Self::total`] or
/// [`Self::is_zero`], which count its parts too.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ManaCost {
    pub generic: Quantity,
    pub colored: Vec<Color>,
    /// Each `by` and `reducible` once, each amount positive.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub parts: Vec<ManaPart>,
}

impl ManaCost {
    /// CR 105.2, 202.2: the colors of the mana symbols in a mana cost, in WUBRG
    /// order; a hybrid symbol has each of its colors.
    pub fn colors(&self, hybrid: &[crate::ColorHybridSymbol]) -> Vec<Color> {
        let mut colors: std::collections::BTreeSet<Color> = self.colored.iter().copied().collect();
        for symbol in hybrid {
            for payment in &symbol.colors {
                if let crate::HybridPayment::Mana(color) = payment {
                    colors.insert(*color);
                }
            }
        }
        colors.remove(&Color::C);
        [Color::W, Color::U, Color::B, Color::R, Color::G]
            .into_iter()
            .filter(|c| colors.contains(c))
            .collect()
    }

    /// The most colored symbols a multiplied cost change may repeat to; a
    /// larger product is an engine resource limit, not a cost.
    pub const MAX_REPEATED_COLORED: usize = 4096;

    pub fn new(generic: impl Into<Quantity>, colored: Vec<Color>) -> Self {
        Self {
            generic: generic.into(),
            colored,
            parts: vec![],
        }
    }

    /// How much mana it takes, whatever pays it.
    pub fn total(&self) -> Quantity {
        let mut total = self.generic.clone();
        total.add(&Quantity::from(self.colored.len() as i64));
        for part in &self.parts {
            total.add(&part.amount);
        }
        total
    }

    /// The mana that its colored symbols don't tell.
    pub fn uncolored(&self) -> Quantity {
        let mut rest = self.total();
        rest.subtract(&Quantity::from(self.colored.len() as i64));
        rest
    }

    /// Its symbols as printed, generic mana first; empty for no mana.
    pub fn symbols(&self) -> String {
        let mut symbols = String::new();
        if !self.generic.is_zero() {
            symbols.push_str(&format!("{{{}}}", self.generic));
        }
        for part in &self.parts {
            symbols.push_str(&part.symbols());
        }
        for color in &self.colored {
            symbols.push_str(&format!("{{{color:?}}}"));
        }
        symbols
    }

    /// It takes no mana.
    pub fn is_zero(&self) -> bool {
        self.generic.is_zero() && self.colored.is_empty() && self.parts.is_empty()
    }

    /// Its amounts are ones a printed cost can have.
    pub fn is_valid(&self) -> bool {
        !self.generic.is_negative() && self.parts.iter().all(|part| part.amount.is_positive())
    }

    /// The marks of a mana's source that it asks for.
    pub fn asks(&self) -> SourceMarks {
        self.parts.iter().filter_map(|part| part.by.from).collect()
    }

    pub fn add_part(&mut self, part: ManaPart) {
        if part.amount.is_zero() {
            return;
        }
        let same = |own: &&mut ManaPart| (own.by, own.reducible) == (part.by, part.reducible);
        match self.parts.iter_mut().find(same) {
            Some(own) => own.amount.add(&part.amount),
            None => self.parts.push(part),
        }
    }

    pub fn add(&mut self, other: &Self) {
        self.generic.add(&other.generic);
        self.colored.extend_from_slice(&other.colored);
        for part in &other.parts {
            self.add_part(part.clone());
        }
    }

    /// CR 118.7a: takes `amount` off its generic mana, first off what "Spend
    /// only" covers, as that leaves the most mana able to pay the rest.
    pub fn reduce(&mut self, amount: &Quantity) {
        let mut over = amount.clone();
        for part in self.parts.iter_mut().filter(|part| part.reducible) {
            let taken = part.amount.clone().min(over.clone());
            part.amount.subtract(&taken);
            over.subtract(&taken);
        }
        self.parts.retain(|part| !part.amount.is_zero());
        self.generic.subtract(&over);
        self.generic = std::mem::take(&mut self.generic).max(Quantity::zero());
    }

    /// CR 118.7a: the most that [`Self::reduce`] can take off.
    pub fn reducible(&self) -> Quantity {
        let mut most = self.generic.clone();
        for part in self.parts.iter().filter(|part| part.reducible) {
            most.add(&part.amount);
        }
        most
    }

    /// "Spend only [mana] to cast this spell": only that mana pays it.
    pub fn only(self, mana: ManaTest) -> Self {
        let mut cost = Self::default();
        cost.add_part(ManaPart {
            amount: self.generic,
            by: mana,
            reducible: true,
        });
        for color in self.colored {
            cost.add_part(ManaPart {
                amount: 1.into(),
                by: ManaTest {
                    colors: ManaTypes::from_iter([color]),
                    ..mana
                },
                reducible: false,
            });
        }
        for part in self.parts {
            cost.add_part(part);
        }
        cost
    }

    /// CR 601.2f, 602.2b: a cost change "for each" of a count repeats every
    /// symbol it names that many times, colored symbols included.
    pub fn times(&self, count: &Quantity) -> Result<Self, &'static str> {
        if count.is_negative() {
            return Err("negative cost multiplier");
        }
        let mut generic = self.generic.clone();
        generic.multiply(count);
        let mut cost = Self::new(generic, vec![]);
        for part in &self.parts {
            let mut part = part.clone();
            part.amount.multiply(count);
            cost.add_part(part);
        }
        if self.colored.is_empty() {
            return Ok(cost);
        }
        let repeats = count
            .to_usize()
            .filter(|n| {
                n.checked_mul(self.colored.len())
                    .is_some_and(|total| total <= Self::MAX_REPEATED_COLORED)
            })
            .ok_or("multiplied cost resource limit")?;
        cost.colored = self.colored.repeat(repeats);
        Ok(cost)
    }

    /// Whether this is `unit` repeated some nonnegative number of times
    /// ([`Self::times`]); a unit with no mana divides only itself.
    pub fn is_multiple_of(&self, unit: &Self) -> bool {
        if self.generic.is_negative() {
            return false;
        }
        if !self.parts.is_empty() || !unit.parts.is_empty() {
            return self == unit;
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

/// "Spend only [mana] on X" or "to cast this spell".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SpendOnly {
    /// Only the mana paid for {X}.
    #[serde(default, skip_serializing_if = "is_false")]
    pub on_x: bool,
    pub mana: ManaTest,
}

impl SpendOnly {
    /// CR 107.3a: adds an announced X to `cost`.
    pub fn add_x(only: Option<&Self>, cost: &mut ManaCost, x: Quantity) {
        match only.filter(|only| only.on_x) {
            Some(only) => cost.add_part(ManaPart {
                amount: x,
                by: only.mana,
                reducible: true,
            }),
            None => cost.generic.add(&x),
        }
    }

    /// Takes an announced X back off the total it was added to; what of it
    /// reductions had taken off already.
    pub fn take_x(only: Option<&Self>, cost: &mut ManaCost, mut x: Quantity) -> Quantity {
        let paid = match only {
            Some(only) => (cost.parts.iter_mut())
                .find(|part| part.reducible && part.by == only.mana)
                .map(|part| &mut part.amount),
            None => Some(&mut cost.generic),
        };
        if let Some(paid) = paid {
            let taken = paid.clone().min(x.clone());
            paid.subtract(&taken);
            x.subtract(&taken);
        }
        cost.parts.retain(|part| !part.amount.is_zero());
        x
    }

    /// CR 601.2f: the locked total, as only some mana pays it.
    pub fn total(only: Option<&Self>, cost: ManaCost) -> ManaCost {
        match only.filter(|only| !only.on_x) {
            Some(only) => cost.only(only.mana),
            None => cost,
        }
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

    /// CR 110.4: a card type a permanent can have.
    pub fn is_permanent_type(self) -> bool {
        !matches!(self, Self::Instant | Self::Sorcery | Self::Kindred)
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

    /// CR 205.2a: "for each nonland card type".
    pub fn nonland() -> impl Iterator<Item = Self> {
        (Self::CARD_TYPES.into_iter()).filter(|kind| *kind != Self::Land)
    }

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
    /// CR 118.6: absent even though the symbol total is zero.
    #[serde(default, skip_serializing_if = "is_false")]
    pub no_mana_cost: bool,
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
    /// CR 118.6a: a printed {0} can be paid, an absent mana cost cannot.
    pub fn payable_cost(&self) -> Option<&ManaCost> {
        (!self.no_mana_cost).then_some(&self.mana_cost)
    }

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
        let mut value = self.mana_cost.total();
        for symbol in &self.hybrid_mana {
            value.add(&symbol.mana_value());
        }
        value
    }

    /// CR 303.4: an Aura, whatever other types and subtypes it has.
    pub fn is_aura(&self) -> bool {
        self.has_subtype("Aura")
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

    /// CR 208.3: whether something with these characteristics has `stat`.
    pub fn has_stat(&self, stat: crate::kir::Stat) -> bool {
        match stat {
            crate::kir::Stat::Power => self.power.is_some(),
            crate::kir::Stat::Toughness => self.toughness.is_some(),
            crate::kir::Stat::ManaValue => true,
        }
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
    /// CR 614.1a: a fixed amount of damage instead.
    Set { amount: Quantity },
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
            Self::Set { amount } => !amount.is_negative(),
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
            Self::Set { amount } => return amount.clone(),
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
        ) || self == other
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
/// combat, end of combat, end and cleanup steps, and of the precombat and
/// postcombat main phases; `Main` is either. Added main phases are postcombat main phases (CR 505.1a);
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
    Main,
    Cleanup,
}

impl BeginningStep {
    pub const ALL: [Self; 10] = [
        Self::PrecombatMain,
        Self::Upkeep,
        Self::Draw,
        Self::End,
        Self::BeginningOfCombat,
        Self::EndOfCombat,
        Self::PostcombatMain,
        Self::SecondMain,
        Self::Main,
        Self::Cleanup,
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
            | Self::SecondMain
            | Self::Main
            | Self::Cleanup => false,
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
