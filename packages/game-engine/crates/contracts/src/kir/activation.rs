//! CR 602.1b, 602.5 (2026-11-06): "Activate only if [condition]" is an
//! activation instruction. A player can't begin to activate an ability whose
//! condition is false; the condition is read from the current game state as
//! the activation begins and never again for that activation. Mana abilities
//! follow the same instruction (CR 605.3a).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;

/// A measurement read only as an activation begins (CR 602.5); its
/// filters contain only the atoms [`super::check_cond`] admits for it.
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "measure", rename_all = "snake_case", deny_unknown_fields)]
pub enum Measure {
    /// CR 201.2: the most phased-in permanents the activator controls
    /// satisfying `filter` that share one name.
    SharedName { filter: Pred },
    /// CR 103.4: how much the activator's life total exceeds their starting
    /// life total; zero when it does not.
    LifeAboveStarting {},
    /// CR 305.2: the lands the activator has played this turn; only the
    /// active player can play one (CR 305.3).
    LandsPlayed {},
    /// CR 400.7: one when the source entered the battlefield this turn.
    SourceEnteredThisTurn {},
}

impl Cond {
    /// CR 305.2: "if you played a land this turn".
    pub fn lands_played() -> Self {
        Self::Measured {
            measure: Measure::LandsPlayed {},
            cmp: Cmp::AtLeast,
            value: Quantity::from(1),
        }
    }
}
