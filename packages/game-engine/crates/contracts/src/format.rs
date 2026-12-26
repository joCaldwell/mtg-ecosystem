//! The formats a game can be played in: `formats.json`, which TypeScript imports too.
//! Code asks a format for its values, never which format it is.
//! CR 100.2a, 100.4a, 103.4, 903.5-903.7:
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::sync::LazyLock;

#[mtg_de::via_value(crate)]
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Format {
    pub id: String,
    pub name: String,
    /// The format's key in Scryfall's `legalities`.
    pub legality: String,
    pub deck: DeckSize,
    /// The most copies of one card, by English name, basic lands aside.
    pub copies: u32,
    /// The most cards in a sideboard.
    pub sideboard: u32,
    /// Absent: no commander, command zone cards, colour identity, tax or commander damage.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commanders: Option<CommanderRule>,
    pub life: u32,
    pub players: PlayerCount,
    /// The match lengths offered, in games.
    pub matches: Vec<u32>,
}

#[mtg_de::via_value(crate)]
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeckSize {
    pub min: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<u32>,
}
impl DeckSize {
    pub fn holds(&self, cards: u64) -> bool {
        cards >= u64::from(self.min) && self.max.is_none_or(|max| cards <= u64::from(max))
    }
}

#[mtg_de::via_value(crate)]
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CommanderRule {
    pub max: usize,
}

#[mtg_de::via_value(crate)]
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlayerCount {
    pub min: usize,
    pub max: usize,
}
impl PlayerCount {
    pub fn seats(&self, players: usize) -> bool {
        (self.min..=self.max).contains(&players)
    }
}

static FORMATS: LazyLock<Vec<Format>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../formats.json")).expect("tracked formats.json")
});

/// Every format, in menu order.
pub fn formats() -> &'static [Format] {
    &FORMATS
}

/// One row of [`formats`], stored and sent as its id.
#[derive(Clone, Copy)]
pub struct FormatId(&'static Format);
impl FormatId {
    /// CR 100.2a, 113.6n. A printed limit replaces the format default.
    /// Basic lands and cards allowing any number have no maximum.
    pub fn copy_limit(self, card: &crate::Definition) -> Option<u32> {
        if card.characteristics.basic {
            return None;
        }
        card.deck_limit
            .map_or(Some(self.copies), |limit| limit.maximum.map(|n| n.get()))
    }

    pub fn parse(id: &str) -> Option<Self> {
        formats().iter().find(|row| row.id == id).map(Self)
    }
    /// The format of every reviewed profile, and of the decks trained on.
    pub fn of_fixed_profiles() -> Self {
        Self::parse("commander").expect("tracked formats.json has Commander")
    }
}
impl std::ops::Deref for FormatId {
    type Target = Format;
    fn deref(&self) -> &Format {
        self.0
    }
}
impl PartialEq for FormatId {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}
impl Eq for FormatId {}
impl std::fmt::Debug for FormatId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.id)
    }
}
impl Serialize for FormatId {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.id)
    }
}
impl<'de> Deserialize<'de> for FormatId {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let id = String::deserialize(deserializer)?;
        Self::parse(&id).ok_or_else(|| serde::de::Error::custom("unknown format"))
    }
}
impl schemars::JsonSchema for FormatId {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "FormatId".into()
    }
    fn json_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
        let ids: Vec<_> = formats().iter().map(|row| &row.id).collect();
        schemars::json_schema!({ "type": "string", "enum": ids })
    }
}

/// A card's standing in one format, as Scryfall states it:
/// https://scryfall.com/docs/api/cards ("legalities").
#[mtg_de::via_value(crate)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Legality {
    Legal,
    NotLegal,
    Banned,
    /// CR 100.2a: at most one copy.
    Restricted,
}
impl Legality {
    /// Whether any copy may be played.
    pub fn allowed(self) -> bool {
        matches!(self, Self::Legal | Self::Restricted)
    }
}
