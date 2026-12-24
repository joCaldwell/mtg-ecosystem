//! The search of every card name a player may choose (CR 201.4). It reads the
//! pinned card table and nothing of the match, so a reply can't tell a seat
//! what is in a deck.
use super::PROTOCOL_VERSION;
use mtg_contracts::card_names::{CardNameFilter, CardNameMatches, CardNames};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

const MOST_NAMES: usize = 60;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CardNamesRequest {
    #[schemars(range(min = 2, max = 2))]
    pub protocol_version: u32,
    /// Any part of a name, as typed.
    #[schemars(length(max = 256))]
    pub text: String,
    #[serde(default)]
    pub filter: CardNameFilter,
}

#[derive(Debug, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CardNamesResponse {
    #[schemars(range(min = 2, max = 2))]
    pub protocol_version: u32,
    pub found: CardNameMatches,
}

impl CardNamesRequest {
    pub fn find(&self, names: &CardNames) -> CardNamesResponse {
        CardNamesResponse {
            protocol_version: PROTOCOL_VERSION,
            found: names.search(&self.text, &self.filter, MOST_NAMES),
        }
    }
}
