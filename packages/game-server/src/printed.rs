//! The printed facts of the cards a seat's own answer names. An answer that
//! shows a card carries that card, so a player's browser holds card data for
//! exactly what its seat has seen; nothing else tells a seat about a deck.
use crate::protocol::{PrintedCard, PrintedFace};
use mtg_contracts::{Catalog, strict_read};
use serde::Deserialize;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

/// This match's cards by Oracle ID, each written out once.
pub struct PrintedCards(BTreeMap<String, String>);

/// Scryfall card objects keep one shared `image_uris` on the card when the
/// faces share one image (split, flip, adventure), else one per face.
/// https://scryfall.com/docs/api/cards
#[derive(Deserialize)]
struct Source {
    #[serde(default)]
    card_faces: Vec<Face>,
    #[serde(flatten)]
    card: Face,
}
#[derive(Deserialize)]
struct Face {
    name: String,
    oracle_text: Option<String>,
    mana_cost: Option<String>,
    type_line: Option<String>,
    image_uris: Option<Images>,
}
#[derive(Deserialize)]
struct Images {
    normal: Option<String>,
}

impl PrintedCards {
    pub fn new(catalog: &Catalog) -> Result<Self, String> {
        let cards = catalog.definitions.iter().map(|definition| {
            let Source { card_faces, card } = strict_read(&definition.provenance.source_json)?;
            let image = |face: &Face| face.image_uris.as_ref().and_then(|i| i.normal.clone());
            let shared = image(&card);
            let faces = if card_faces.is_empty() {
                vec![card]
            } else {
                card_faces
            };
            let card = PrintedCard {
                oracle_id: definition.oracle_id.clone(),
                faces: faces
                    .into_iter()
                    .map(|face| PrintedFace {
                        image_url: image(&face).or_else(|| shared.clone()),
                        name: face.name,
                        oracle_text: face.oracle_text,
                        mana_cost: face.mana_cost,
                        type_line: face.type_line,
                    })
                    .collect(),
            };
            let json = serde_json::to_string(&card).map_err(|e| e.to_string())?;
            Ok((card.oracle_id, json))
        });
        Ok(Self(cards.collect::<Result<_, String>>()?))
    }
    /// `answer`, a seat's JSON object, with `cards` for every card it names.
    pub fn attach(&self, mut answer: String) -> Result<String, String> {
        let value: Value = serde_json::from_str(&answer).map_err(|e| e.to_string())?;
        let mut named = BTreeSet::new();
        names(&value, &mut named);
        let cards: Vec<&str> = (named.iter())
            .filter_map(|id| self.0.get(*id).map(String::as_str))
            .collect();
        if !cards.is_empty() && answer.pop() == Some('}') {
            answer.push_str(r#","cards":["#);
            answer.push_str(&cards.join(","));
            answer.push_str("]}");
        }
        Ok(answer)
    }
}
/// The Oracle IDs `value` discloses: only from the fields that name a card.
/// `yields` repeat what the player sent, so an ID there discloses nothing.
fn names<'a>(value: &'a Value, named: &mut BTreeSet<&'a str>) {
    match value {
        Value::Array(rows) => rows.iter().for_each(|row| names(row, named)),
        Value::Object(fields) => {
            for (key, value) in fields {
                match value {
                    Value::String(id)
                        if key.ends_with("oracle_id") || key == "oracle" || key == "creator" =>
                    {
                        named.insert(id);
                    }
                    // A reveal, a pile and cards put on a library list bare IDs.
                    // Handles listed so elsewhere match no card.
                    Value::Array(rows) if key == "cards" => {
                        named.extend(rows.iter().filter_map(Value::as_str));
                        names(value, named);
                    }
                    // Each row is a player and a card's ID.
                    Value::Array(rows)
                        if key == "known_searched_hand" || key == "revealed_library_cards" =>
                    {
                        named.extend(rows.iter().filter_map(|row| row.get(1)?.as_str()));
                    }
                    _ if key == "yields" => {}
                    _ => names(value, named),
                }
            }
        }
        _ => {}
    }
}
