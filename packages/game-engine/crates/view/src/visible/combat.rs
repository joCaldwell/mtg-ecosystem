use super::*;

/// CR 510: what the combat damage still to come does to what is attacked if
/// nothing else happens first. Triggered abilities and spells still to
/// resolve, declaration costs and other ways to divide damage are left out.
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CombatForecast {
    /// The player attacked, or the defending player of `permanent`.
    pub player: PlayerId,
    /// CR 506.2: the attacked planeswalker or battle. Absent: the player.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub permanent: Option<ObjectHandle>,
    /// This player's blocks are declared, or the draft has one. False: the
    /// numbers hold if nothing blocks.
    pub blocks: bool,
    /// Absent while the damage is being dealt, or when it depends on a choice.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<CombatForecastResult>,
}

#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CombatForecastResult {
    /// To a player, without damage dealt as poison counters.
    pub damage: Quantity,
    /// The total afterwards. Of a permanent, the loyalty or defense left: zero
    /// once it is off the battlefield. The poison, commander and loss fields
    /// below stay empty for one.
    pub life: Quantity,
    pub poison_added: Quantity,
    /// The total afterwards.
    pub poison: Quantity,
    /// The commanders that add damage here, the highest total first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub commanders: Vec<CommanderDamageForecast>,
    /// The first reason this player loses (CR 704.5).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loses: Option<ForecastLoss>,
}

#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CommanderDamageForecast {
    /// As in `PermittedView.commanders`.
    pub designation: String,
    /// CR 903.10a: the total afterwards.
    pub damage: Quantity,
}

#[mtg_de::via_value]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ForecastLoss {
    Life,
    Poison,
    CommanderDamage,
}
