//! Every card name a player may choose (CR 201.4), from the pinned archive.
//! It says nothing about a match: searches and refusals read only this table.
use crate::kir::CardTypeName;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// One printed face. Each half, back, flip and adventure name is its own row
/// with that face's characteristics (CR 201.4b-f).
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CardNameRow {
    pub name: String,
    pub types: Vec<CardTypeName>,
    pub basic_land: bool,
    pub oracle_id: String,
    pub image_url: Option<String>,
}

impl CardNameRow {
    /// The rows of one archive card; none for a token or a thing without a card type.
    pub fn from_source(source: &Value) -> Vec<Self> {
        let faces = match source["card_faces"].as_array() {
            Some(faces) => faces.as_slice(),
            None => std::slice::from_ref(source),
        };
        faces
            .iter()
            .filter_map(|face| Self::from_face(source, face))
            .collect()
    }

    fn from_face(source: &Value, face: &Value) -> Option<Self> {
        let line = face["type_line"].as_str()?;
        let words = || line.split(" — ").next().unwrap_or(line).split(' ');
        let types: Vec<_> = words().filter_map(card_type).collect();
        if types.is_empty() || words().any(|word| word == "Token") {
            return None;
        }
        // A split, flip or adventurer card has one picture for both names.
        let image = [face, source]
            .into_iter()
            .find_map(|side| side["image_uris"]["normal"].as_str());
        Some(Self {
            name: face["name"].as_str()?.into(),
            basic_land: types.contains(&CardTypeName::Land) && words().any(|word| word == "Basic"),
            types,
            oracle_id: source["oracle_id"].as_str()?.into(),
            image_url: image.map(Into::into),
        })
    }
}

fn card_type(word: &str) -> Option<CardTypeName> {
    Some(match word {
        "Artifact" => CardTypeName::Artifact,
        "Battle" => CardTypeName::Battle,
        "Creature" => CardTypeName::Creature,
        "Enchantment" => CardTypeName::Enchantment,
        "Instant" => CardTypeName::Instant,
        "Kindred" => CardTypeName::Kindred,
        "Land" => CardTypeName::Land,
        "Planeswalker" => CardTypeName::Planeswalker,
        "Sorcery" => CardTypeName::Sorcery,
        _ => return None,
    })
}

/// CR 201.4a: the characteristics the chosen name's card must have.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CardNameFilter {
    /// "a creature card name".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub card_type: Option<CardTypeName>,
    /// "a noncreature, nonland card name".
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub without: Vec<CardTypeName>,
    /// "other than a basic land card name".
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub not_basic_land: bool,
}

impl CardNameFilter {
    /// Why a card with these characteristics doesn't fit, such as "is a land".
    fn misfit(&self, types: &[CardTypeName], basic_land: bool) -> Option<String> {
        if let Some(kind) = self.without.iter().find(|kind| types.contains(kind)) {
            return Some(format!("is {}", with_article(*kind)));
        }
        if self.not_basic_land && basic_land {
            return Some("is a basic land".into());
        }
        let kind = self.card_type?;
        (!types.contains(&kind)).then(|| format!("isn’t {}", with_article(kind)))
    }

    /// CR 201.4a: whether a card with these characteristics fits.
    pub fn fits(&self, types: &[CardTypeName], basic_land: bool) -> bool {
        self.misfit(types, basic_land).is_none()
    }
}

fn with_article(kind: CardTypeName) -> &'static str {
    match kind {
        CardTypeName::Artifact => "an artifact",
        CardTypeName::Battle => "a battle",
        CardTypeName::Creature => "a creature",
        CardTypeName::Enchantment => "an enchantment",
        CardTypeName::Instant => "an instant",
        CardTypeName::Kindred => "a kindred card",
        CardTypeName::Land => "a land",
        CardTypeName::Planeswalker => "a planeswalker",
        CardTypeName::Sorcery => "a sorcery",
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CardNameMatch {
    pub name: String,
    pub image_url: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CardNameMatches {
    /// The names that fit, also those past the end of `names`.
    pub total: u32,
    /// Names that begin with the text, then names that hold it.
    pub names: Vec<CardNameMatch>,
    /// When none fits: the first name that has the text and why it doesn't
    /// fit, such as "Command Tower is a land".
    #[serde(skip_serializing_if = "Option::is_none")]
    pub misfit: Option<String>,
}

/// The table, with the text each name is found by.
pub struct CardNames(Vec<(String, CardNameRow)>);

impl CardNames {
    pub fn new(rows: Vec<CardNameRow>) -> Self {
        let mut rows: Vec<_> = rows
            .into_iter()
            .map(|row| (folded(&row.name), row))
            .collect();
        rows.sort_unstable();
        Self(rows)
    }

    /// CR 201.4, 201.4a: whether `name` is the whole name of a card that fits.
    pub fn may_name(&self, name: &str, filter: &CardNameFilter) -> bool {
        let key = folded(name);
        let from = self.0.partition_point(|(other, _)| *other < key);
        (self.0[from..].iter())
            .take_while(|(other, _)| *other == key)
            .any(|(_, row)| row.name == name && filter.fits(&row.types, row.basic_land))
    }

    /// A name that fits, for a player who gives none.
    pub fn first(&self, filter: &CardNameFilter) -> Option<&str> {
        (self.0.iter())
            .find(|(_, row)| filter.fits(&row.types, row.basic_land))
            .map(|(_, row)| row.name.as_str())
    }

    /// The names that hold `text`, whatever its case, accents and punctuation.
    pub fn search(&self, text: &str, filter: &CardNameFilter, most: usize) -> CardNameMatches {
        let text = folded(text);
        if text.is_empty() {
            return CardNameMatches::default();
        }
        let (mut first, mut rest): (Vec<&CardNameRow>, Vec<&CardNameRow>) = Default::default();
        let mut misfits: [Option<String>; 2] = [None, None];
        for (key, row) in &self.0 {
            let Some(at) = key.find(&text) else { continue };
            if let Some(why) = filter.misfit(&row.types, row.basic_land) {
                misfits[usize::from(at > 0)].get_or_insert_with(|| format!("{} {why}", row.name));
                continue;
            }
            let found = if at == 0 { &mut first } else { &mut rest };
            // A second card with this name.
            if found.last().is_none_or(|last| last.name != row.name) {
                found.push(row);
            }
        }
        let total = first.len() + rest.len();
        let [begins, holds] = misfits;
        CardNameMatches {
            total: total as u32,
            names: first
                .into_iter()
                .chain(rest)
                .take(most)
                .map(|row| CardNameMatch {
                    name: row.name.clone(),
                    image_url: row.image_url.clone(),
                })
                .collect(),
            misfit: begins.or(holds).filter(|_| total == 0),
        }
    }
}

/// Lower case, without the accents of printed names; punctuation inside a
/// word goes and any other parts words.
fn folded(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    for c in name.chars().flat_map(char::to_lowercase) {
        match c {
            'à' | 'á' | 'â' | 'ä' => out.push('a'),
            'è' | 'é' | 'ê' | 'ë' => out.push('e'),
            'ì' | 'í' | 'î' | 'ï' => out.push('i'),
            'ò' | 'ó' | 'ô' | 'ö' | 'õ' | 'ō' => out.push('o'),
            'ù' | 'ú' | 'û' | 'ü' => out.push('u'),
            'ñ' => out.push('n'),
            'æ' => out.push_str("ae"),
            'œ' => out.push_str("oe"),
            '\'' | '’' | ',' | '.' => {}
            c if c.is_alphanumeric() => out.push(c),
            _ if out.ends_with(' ') || out.is_empty() => {}
            _ => out.push(' '),
        }
    }
    out.truncate(out.trim_end().len());
    out
}
