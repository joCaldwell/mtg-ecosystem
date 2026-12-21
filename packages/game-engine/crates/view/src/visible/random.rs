use super::*;

/// CR 705.2: a face of a coin.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum CoinFace {
    Heads,
    Tails,
}

/// One coin of a flip instruction (CR 705.1-705.3).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct FlippedCoin {
    /// The natural face that landed. An effect that states the result
    /// (CR 705.3) never redefines it.
    pub heads: bool,
    /// CR 705.2: the flipper's call, present when the flip is called.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub call: Option<CoinFace>,
    /// Present when the flip has a winner (CR 705.2, 705.3): whether the
    /// flipper won it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub won: Option<bool>,
}

/// One die of a roll instruction (CR 706.1-706.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct RolledDie {
    /// CR 706.1a: the die has `sides` equally likely faces, 1 to `sides`.
    pub sides: u32,
    /// CR 706.2: the natural result, the face that landed. A later modifier
    /// or ignored roll never redefines it.
    pub natural: u32,
}

/// The source of a random outcome as this viewer may know it, captured as
/// the outcome happened. A face-down source has no `oracle_id`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct RandomOutcomeSource {
    pub kind: DecisionSourceKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub oracle_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub object: Option<ObjectHandle>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ability: Option<u32>,
    /// Present exactly when `object` has no row in this view.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[cfg_attr(feature = "schema", schemars(schema_with = "true_only_schema"))]
    pub gone: bool,
}

/// One resolved random instruction, public to every seat. `id` is unique
/// in the game and never reused; `turn` is the turn it happened in.
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum RandomOutcome {
    /// CR 705: one flip instruction and the coins it flipped.
    Coin {
        id: u64,
        turn: u64,
        player: PlayerId,
        source: RandomOutcomeSource,
        coins: Vec<FlippedCoin>,
    },
    /// CR 706: one roll instruction and the dice it rolled, in roll order.
    Dice {
        id: u64,
        turn: u64,
        player: PlayerId,
        source: RandomOutcomeSource,
        dice: Vec<RolledDie>,
    },
}

/// CR 701.38a: one vote, public to every seat. `id` is unique in the game
/// and never reused; `turn` is the turn it happened in. `options` are the
/// words voted between, and `ballots` the votes cast so far in voting order;
/// a voter who left the game before their turn to vote has none (CR 800.4a).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct Vote {
    pub id: u64,
    pub turn: u64,
    pub source: RandomOutcomeSource,
    pub options: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ballots: Vec<Ballot>,
}

/// One vote cast: `choice` indexes the vote's `options`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct Ballot {
    pub voter: PlayerId,
    pub choice: u32,
}
