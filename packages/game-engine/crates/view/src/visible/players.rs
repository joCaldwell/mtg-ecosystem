use super::*;
use mtg_contracts::kir::PlayerCounters;

#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VisibleCommanderReturnChoice {
    pub designation: String,
    pub owner: PlayerId,
    pub to_command: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "VisiblePlayer")]
#[serde(bound(deserialize = "O: Deserialize<'de>"))]
pub struct VisiblePlayer<O = ObjectHandle> {
    /// CR 701.54d: completed temptations, including those without a choice.
    #[serde(default, skip_serializing_if = "is_zero_quantity")]
    pub temptations: Quantity,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dungeon: Option<mtg_contracts::dungeons::Dungeon>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub completed: std::collections::BTreeMap<mtg_contracts::dungeons::DungeonName, u32>,
    /// CR 702.131c, 726.1: what this player has become.
    #[serde(default, skip_serializing_if = "Marks::is_empty")]
    pub marks: Marks,
    /// Public viewer handles, grouped by physical owner (CR406.1–3).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub exile: Vec<O>,
    /// CR 404.1–2: current public handles in this owner's pile, bottom to top.
    pub graveyard: Vec<O>,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub library_shuffles: u64,
    /// CR 122.1: a kind this player has none of has no entry.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub counters: PlayerCounters,
    pub player: PlayerId,
    pub status: PlayerStatus,
    /// CR 104.3: why this player lost. Absent while they are in the game, and
    /// for a seat no one played.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lost: Option<PlayerLossReason>,
    /// CR 104.3e: the card whose effect made this player lose, where one names it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lost_to_oracle_id: Option<String>,
    pub life: Quantity,
    /// CR 106.4a-b: players announce the mana left in their pools, so pools
    /// are public, with what the mana may be spent on (CR 106.6). Without a
    /// rule first, each in canonical order.
    pub mana: Vec<VisibleMana>,
    pub hand_count: u32,
    pub library_count: u32,
    /// CR 119.8: a static rule forbids this player from losing/paying life.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub cant_lose_life: bool,
    /// CR 702.11c, 702.18a: this player's current keyword abilities, sorted
    /// without duplicates. Absent means the player has none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub keywords: Vec<String>,
}

impl<O> VisiblePlayer<O> {
    /// The whole pool by color.
    pub fn mana_total(&self) -> BTreeMap<Color, Quantity> {
        crate::shape::by_color(&self.mana)
    }
    /// CR 107.3f: what a bot pays of its own when asked how much of "any
    /// amount", which is up to `most`: no life, and all of its energy. `None`
    /// asks for mana.
    pub fn wished_amount(&self, most: Option<&Quantity>) -> Option<Quantity> {
        let most = most?;
        if *most == self.life {
            return Some(Quantity::zero());
        }
        (self
            .counters
            .get(&mtg_contracts::kir::PlayerCounterKind::Energy)
            == Some(most))
        .then(|| most.clone())
    }
    pub fn convert_ref<T: for<'a> From<&'a O>>(&self) -> VisiblePlayer<T> {
        VisiblePlayer {
            marks: self.marks.clone(),
            exile: self.exile.iter().map(T::from).collect(),
            graveyard: self.graveyard.iter().map(T::from).collect(),
            library_shuffles: self.library_shuffles,
            temptations: self.temptations.clone(),
            dungeon: self.dungeon,
            completed: self.completed.clone(),
            counters: self.counters.clone(),
            player: self.player,
            status: self.status,
            lost: self.lost,
            lost_to_oracle_id: self.lost_to_oracle_id.clone(),
            life: self.life.clone(),
            mana: self.mana.clone(),
            hand_count: self.hand_count,
            library_count: self.library_count,
            cant_lose_life: self.cant_lose_life,
            keywords: self.keywords.clone(),
        }
    }
    pub fn convert<T: for<'a> From<&'a O>>(self) -> VisiblePlayer<T> {
        VisiblePlayer {
            marks: self.marks,
            exile: self.exile.iter().map(T::from).collect(),
            graveyard: self.graveyard.iter().map(T::from).collect(),
            library_shuffles: self.library_shuffles,
            temptations: self.temptations,
            dungeon: self.dungeon,
            completed: self.completed,
            counters: self.counters,
            player: self.player,
            status: self.status,
            lost: self.lost,
            lost_to_oracle_id: self.lost_to_oracle_id,
            life: self.life,
            mana: self.mana,
            hand_count: self.hand_count,
            library_count: self.library_count,
            cant_lose_life: self.cant_lose_life,
            keywords: self.keywords,
        }
    }
}

#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VisibleCommander {
    pub designation: String,
    pub oracle_id: String,
    /// CR 903.8. Tax alone for the owner's next cast from the command zone,
    /// excluding other increases and reductions to the total cost.
    pub next_tax: Quantity,
    pub history: CommanderHistory,
}

/// CR 708.9: a face-down card revealed as its owner left the game, named by
/// the viewer's handle for that spell or permanent just before it left.
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RevealedFaceDown {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub handle: Option<ObjectHandle>,
    pub owner: PlayerId,
    pub oracle_id: String,
}

/// A remembered public tuck. Position is one-based; memory gives no object
/// handle or authority to inspect or target a card in a hidden library.
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct KnownLibraryPosition {
    pub library_owner: PlayerId,
    pub position: u32,
    pub oracle_id: String,
}

#[mtg_de::via_value]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "zone", rename_all = "snake_case", deny_unknown_fields)]
pub enum Zone {
    Battlefield,
    Hand { owner: PlayerId },
    Graveyard { owner: PlayerId },
    Library { owner: PlayerId },
    Command { owner: PlayerId },
    Exile,
    Stack,
}

#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CommanderHistory {
    pub owner: PlayerId,
    pub color_identity: Vec<Color>,
    #[serde(deserialize_with = "player_quantity_map")]
    pub command_casts: BTreeMap<PlayerId, Quantity>,
    #[serde(deserialize_with = "player_quantity_map")]
    pub combat_damage: BTreeMap<PlayerId, Quantity>,
}

// JSON object keys are strings. Internally tagged publication/IPC enums
// deserialize buffered Content, which cannot decode a string as the numeric
// scalar inside PlayerId. Adapt these map KEYS only; PlayerId values remain
// numeric. Serialization and JsonSchema still use the original field types.
fn player_quantity_map<'de, D>(deserializer: D) -> Result<BTreeMap<PlayerId, Quantity>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    struct PlayerQuantities;
    impl<'de> serde::de::Visitor<'de> for PlayerQuantities {
        type Value = BTreeMap<PlayerId, Quantity>;
        fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            formatter.write_str("a map with canonical decimal u8 player keys")
        }
        fn visit_map<M>(self, mut map: M) -> Result<Self::Value, M::Error>
        where
            M: serde::de::MapAccess<'de>,
        {
            let mut result = BTreeMap::new();
            while let Some((key, quantity)) = map.next_entry::<String, Quantity>()? {
                let player = key
                    .parse::<u8>()
                    .map_err(|_| serde::de::Error::custom("invalid player history map key"))?;
                if key != player.to_string() {
                    return Err(serde::de::Error::custom(
                        "noncanonical player history map key",
                    ));
                }
                if result.insert(PlayerId(player), quantity).is_some() {
                    return Err(serde::de::Error::custom("duplicate player history map key"));
                }
            }
            Ok(result)
        }
    }
    deserializer.deserialize_map(PlayerQuantities)
}

#[mtg_de::via_value]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PlayerStatus {
    Live,
    Left,
}

/// CR 104.3: why a player lost the game.
#[mtg_de::via_value]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PlayerLossReason {
    Poison,
    CommanderDamage,
    Life,
    FailedDraw,
    /// CR 104.3e: an effect states that the player loses the game.
    Effect,
    /// CR 104.3a: the player conceded. No loss event carries it.
    Conceded,
}
