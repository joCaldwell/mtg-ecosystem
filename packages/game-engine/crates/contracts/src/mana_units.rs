//! CR 106.1, 106.3, 106.4, 106.6: mana is one kind of thing. What it is, what
//! made it, what it may pay for and how long it lasts travel with each unit,
//! and one list of units says what a pool holds, what was made, spent, given
//! back and remembered.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use crate::{CardKind, Characteristics, Color, ManaPart, ManaUnitRule, Quantity, mana_spend::Fund};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::Arc;

/// CR 106.3: what a mana's source was as the mana was made, where a card asks.
#[mtg_de::via_value(crate)]
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum SourceMark {
    Snow,
    Artifact,
    Creature,
    Land,
    Basic,
    Treasure,
    Cave,
    Desert,
}

impl SourceMark {
    pub const ALL: [Self; 8] = [
        Self::Snow,
        Self::Artifact,
        Self::Creature,
        Self::Land,
        Self::Basic,
        Self::Treasure,
        Self::Cave,
        Self::Desert,
    ];

    fn holds(self, source: &Characteristics) -> bool {
        let subtype = |name: &str| source.subtypes.iter().any(|kind| kind == name);
        match self {
            Self::Snow => source.snow,
            Self::Artifact => source.has_type(CardKind::Artifact),
            Self::Creature => source.has_type(CardKind::Creature),
            Self::Land => source.has_type(CardKind::Land),
            Self::Basic => source.basic,
            Self::Treasure => subtype("Treasure"),
            Self::Cave => subtype("Cave"),
            Self::Desert => subtype("Desert"),
        }
    }
}

/// A set of [`SourceMark`]s, written as a list in their order.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(into = "Vec<SourceMark>", try_from = "Vec<SourceMark>")]
pub struct SourceMarks(u8);

impl SourceMarks {
    pub const NONE: Self = Self(0);

    /// The marks of a source with these characteristics.
    pub fn of(source: &Characteristics) -> Self {
        (SourceMark::ALL.into_iter())
            .filter(|mark| mark.holds(source))
            .collect()
    }

    pub fn contains(self, mark: SourceMark) -> bool {
        self.0 & (1 << mark as u8) != 0
    }

    pub fn is_empty(&self) -> bool {
        self.0 == 0
    }

    /// The marks in both sets.
    pub fn among(self, asked: Self) -> Self {
        Self(self.0 & asked.0)
    }

    pub fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    pub fn iter(self) -> impl Iterator<Item = SourceMark> {
        SourceMark::ALL
            .into_iter()
            .filter(move |mark| self.contains(*mark))
    }

    fn count(self) -> u32 {
        self.0.count_ones()
    }
}

impl FromIterator<SourceMark> for SourceMarks {
    fn from_iter<T: IntoIterator<Item = SourceMark>>(marks: T) -> Self {
        Self(marks.into_iter().fold(0, |set, mark| set | 1 << mark as u8))
    }
}

impl From<SourceMarks> for Vec<SourceMark> {
    fn from(set: SourceMarks) -> Self {
        set.iter().collect()
    }
}

impl TryFrom<Vec<SourceMark>> for SourceMarks {
    type Error = &'static str;
    fn try_from(marks: Vec<SourceMark>) -> Result<Self, Self::Error> {
        if marks.windows(2).any(|pair| pair[0] >= pair[1]) {
            return Err("source marks must be distinct and in order");
        }
        Ok(marks.into_iter().collect())
    }
}

/// CR 106.1b, 106.3: a question about a unit of mana: is it of one of these
/// types, and did a source of this kind make it.
#[mtg_de::via_value(crate)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ManaTest {
    /// Empty for any type.
    #[serde(default, skip_serializing_if = "ManaTypes::is_empty")]
    pub colors: ManaTypes,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<SourceMark>,
}

impl ManaPart {
    /// CR 107.4h: one {S}.
    pub fn snow() -> Self {
        Self {
            amount: 1.into(),
            by: ManaTest::from(SourceMark::Snow),
            reducible: false,
        }
    }
}

impl ManaTest {
    pub const ANY: Self = Self {
        colors: ManaTypes(0),
        from: None,
    };

    pub fn color(color: Color) -> Self {
        Self {
            colors: ManaTypes::from_iter([color]),
            ..Self::ANY
        }
    }

    /// CR 105.1: mana of any of the five colors.
    pub fn colored() -> Self {
        Self {
            colors: ManaTypes::from_iter(COLORS),
            ..Self::ANY
        }
    }

    pub fn from(mark: SourceMark) -> Self {
        Self {
            from: Some(mark),
            ..Self::ANY
        }
    }

    pub fn is_any(&self) -> bool {
        *self == Self::ANY
    }

    pub fn admits(&self, kind: &ManaKind) -> bool {
        self.admits_from(kind.color, kind.from)
    }

    pub fn admits_from(&self, color: Color, from: SourceMarks) -> bool {
        (self.colors.is_empty() || self.colors.contains(color))
            && self.from.is_none_or(|mark| from.contains(mark))
    }
}

impl schemars::JsonSchema for ManaTest {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "ManaTest".into()
    }

    fn json_schema(generator: &mut schemars::SchemaGenerator) -> schemars::Schema {
        #[derive(Serialize, JsonSchema)]
        #[serde(deny_unknown_fields)]
        struct ManaTest {
            #[serde(default, skip_serializing_if = "Vec::is_empty")]
            colors: Vec<Color>,
            #[serde(default, skip_serializing_if = "Option::is_none")]
            from: Option<SourceMark>,
        }
        ManaTest::json_schema(generator)
    }
}

const COLORS: [Color; 5] = [Color::W, Color::U, Color::B, Color::R, Color::G];

/// A set of types of mana (CR 106.1b), written as a list in their order.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(into = "Vec<Color>", try_from = "Vec<Color>")]
pub struct ManaTypes(u8);

impl ManaTypes {
    pub fn is_empty(&self) -> bool {
        self.0 == 0
    }

    pub fn contains(self, color: Color) -> bool {
        self.0 & (1 << color as u8) != 0
    }

    pub fn iter(self) -> impl Iterator<Item = Color> {
        (COLORS.into_iter().chain([Color::C])).filter(move |color| self.contains(*color))
    }
}

impl FromIterator<Color> for ManaTypes {
    fn from_iter<T: IntoIterator<Item = Color>>(colors: T) -> Self {
        Self((colors.into_iter()).fold(0, |set, color| set | 1 << color as u8))
    }
}

impl From<ManaTypes> for Vec<Color> {
    fn from(set: ManaTypes) -> Self {
        set.iter().collect()
    }
}

impl TryFrom<Vec<Color>> for ManaTypes {
    type Error = &'static str;
    fn try_from(colors: Vec<Color>) -> Result<Self, Self::Error> {
        if colors.windows(2).any(|pair| pair[0] >= pair[1]) {
            return Err("types of mana must be distinct and in order");
        }
        Ok(colors.into_iter().collect())
    }
}

/// CR 500.5, 500.5a, 514.2: when unspent mana is lost, soonest first.
#[mtg_de::via_value(crate)]
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum ManaUntil {
    /// As the step or phase it was made in ends.
    #[default]
    Step,
    /// As the combat phase ends.
    Combat,
    /// As the cleanup step ends.
    Turn,
}

impl ManaUntil {
    pub fn is_step(&self) -> bool {
        *self == Self::Step
    }
}

/// Everything two units of mana can differ in. Mana with a rule comes last,
/// by rule and then color.
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ManaKind {
    /// CR 106.6: what the mana may be spent on, and what spending it does.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        serialize_with = "write_rule",
        deserialize_with = "read_rule"
    )]
    pub rule: Option<Arc<ManaUnitRule>>,
    pub color: Color,
    #[serde(default, skip_serializing_if = "SourceMarks::is_empty")]
    pub from: SourceMarks,
    #[serde(default, skip_serializing_if = "ManaUntil::is_step")]
    pub until: ManaUntil,
}

fn write_rule<S: serde::Serializer>(
    rule: &Option<Arc<ManaUnitRule>>,
    to: S,
) -> Result<S::Ok, S::Error> {
    rule.as_deref().serialize(to)
}

fn read_rule<'de, D: serde::Deserializer<'de>>(
    from: D,
) -> Result<Option<Arc<ManaUnitRule>>, D::Error> {
    Ok(Option::<ManaUnitRule>::deserialize(from)?.map(Arc::new))
}

impl ManaKind {
    /// Mana without a rule from an unmarked source, lost as the step ends.
    pub fn plain(color: Color) -> Self {
        Self {
            rule: None,
            color,
            from: SourceMarks::NONE,
            until: ManaUntil::Step,
        }
    }

    /// The order in which mana nobody can tell apart is spent: what is lost
    /// soonest, then what fewest cards could ask for.
    fn spend_rank(&self) -> (ManaUntil, u32, SourceMarks) {
        (self.until, self.from.count(), self.from)
    }
}

#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ManaUnit {
    pub kind: ManaKind,
    pub amount: Quantity,
}

/// Mana by kind: sorted, each kind once, each amount positive.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ManaUnits(#[serde(deserialize_with = "read_units")] Vec<ManaUnit>);

fn read_units<'de, D: serde::Deserializer<'de>>(from: D) -> Result<Vec<ManaUnit>, D::Error> {
    let units = Vec::<ManaUnit>::deserialize(from)?;
    let sorted = units.windows(2).all(|pair| pair[0].kind < pair[1].kind);
    if !sorted || units.iter().any(|unit| !unit.amount.is_positive()) {
        return Err(serde::de::Error::custom("mana units out of order"));
    }
    Ok(units)
}

impl ManaUnits {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn iter(&self) -> std::slice::Iter<'_, ManaUnit> {
        self.0.iter()
    }

    fn find(&self, kind: &ManaKind) -> Result<usize, usize> {
        self.0.binary_search_by(|unit| unit.kind.cmp(kind))
    }

    pub fn amount(&self, kind: &ManaKind) -> Quantity {
        self.find(kind)
            .map_or_else(|_| Quantity::zero(), |at| self.0[at].amount.clone())
    }

    /// Adds `amount` of `kind`; nothing unless it is positive.
    pub fn add(&mut self, kind: ManaKind, amount: &Quantity) {
        if !amount.is_positive() {
            return;
        }
        match self.find(&kind) {
            Ok(at) => self.0[at].amount.add(amount),
            Err(at) => self.0.insert(
                at,
                ManaUnit {
                    kind,
                    amount: amount.clone(),
                },
            ),
        }
    }

    pub fn add_all(&mut self, more: &Self) {
        for unit in &more.0 {
            self.add(unit.kind.clone(), &unit.amount);
        }
    }

    /// Takes up to `amount` of `kind`; what was taken.
    pub fn take(&mut self, kind: &ManaKind, amount: &Quantity) -> Quantity {
        let Ok(at) = self.find(kind) else {
            return Quantity::zero();
        };
        let taken = self.0[at].amount.clone().min(amount.clone());
        self.0[at].amount.subtract(&taken);
        if self.0[at].amount.is_zero() {
            self.0.remove(at);
        }
        taken
    }

    /// These units without `spent`; none when some of it isn't here.
    pub fn without(&self, spent: &Self) -> Option<Self> {
        let mut left = self.clone();
        (spent.0.iter())
            .all(|unit| left.take(&unit.kind, &unit.amount) == unit.amount)
            .then_some(left)
    }

    pub fn total(&self) -> Quantity {
        self.sum(|_| true)
    }

    /// How many units are of a kind that passes `test`.
    pub fn sum(&self, test: impl Fn(&ManaKind) -> bool) -> Quantity {
        let mut sum = Quantity::zero();
        for unit in self.0.iter().filter(|unit| test(&unit.kind)) {
            sum.add(&unit.amount);
        }
        sum
    }

    pub fn funds(&self) -> impl Iterator<Item = Fund> {
        self.0.iter().map(|unit| Fund {
            color: unit.kind.color,
            from: unit.kind.from,
            amount: unit.amount.clone(),
        })
    }

    pub fn by_color(&self) -> BTreeMap<Color, Quantity> {
        let mut sums = BTreeMap::<Color, Quantity>::new();
        for unit in &self.0 {
            sums.entry(unit.kind.color).or_default().add(&unit.amount);
        }
        sums
    }

    /// The units of the kinds that pass `test`.
    pub fn only(&self, test: impl Fn(&ManaKind) -> bool) -> Self {
        Self(
            (self.0.iter())
                .filter(|unit| test(&unit.kind))
                .cloned()
                .collect(),
        )
    }

    /// CR 601.2h: what stays known of mana once it paid for something: its
    /// color and its source.
    pub fn remembered(&self) -> Self {
        (self.0.iter())
            .map(|unit| {
                let kind = ManaKind {
                    from: unit.kind.from,
                    ..ManaKind::plain(unit.kind.color)
                };
                (kind, unit.amount.clone())
            })
            .collect()
    }

    /// Takes `amount` of the units that pass `group`, the ones lost soonest
    /// first; none when there are fewer.
    pub fn pick(&self, group: impl Fn(&ManaKind) -> bool, amount: &Quantity) -> Option<Self> {
        let mut units: Vec<_> = self.0.iter().filter(|unit| group(&unit.kind)).collect();
        units.sort_by_key(|unit| unit.kind.spend_rank());
        let mut need = amount.clone();
        let mut picked = Self::new();
        for unit in units {
            let taken = unit.amount.clone().min(need.clone());
            need.subtract(&taken);
            picked.add(unit.kind.clone(), &taken);
        }
        need.is_zero().then_some(picked)
    }
}

impl FromIterator<(ManaKind, Quantity)> for ManaUnits {
    fn from_iter<T: IntoIterator<Item = (ManaKind, Quantity)>>(units: T) -> Self {
        let mut out = Self::new();
        for (kind, amount) in units {
            out.add(kind, &amount);
        }
        out
    }
}

impl<'a> IntoIterator for &'a ManaUnits {
    type Item = &'a ManaUnit;
    type IntoIter = std::slice::Iter<'a, ManaUnit>;
    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

/// Mana of each color without a rule from an unmarked source, for tests and
/// starting boards.
impl From<BTreeMap<Color, Quantity>> for ManaUnits {
    fn from(colors: BTreeMap<Color, Quantity>) -> Self {
        (colors.into_iter())
            .map(|(color, amount)| (ManaKind::plain(color), amount))
            .collect()
    }
}
