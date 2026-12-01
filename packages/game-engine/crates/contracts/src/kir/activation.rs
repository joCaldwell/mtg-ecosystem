//! CR 602.1b, 602.5 (2026-09-25): "Activate only if [condition]" is an
//! activation instruction. A player can't begin to activate an ability whose
//! condition is false; the condition is read from the current game state as
//! the activation begins and never again for that activation. Mana abilities
//! follow the same instruction (CR 605.3a).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;

/// A measurement read only as an activation begins (CR 602.5); its
/// filters contain only the atoms [`super::check_cond`] admits for it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "measure", rename_all = "snake_case", deny_unknown_fields)]
pub enum Measure {
    /// CR 102.2-102.3, 109.5: the most phased-in permanents satisfying
    /// `filter` that any one opponent of the activator controls.
    OpponentControls { filter: Pred },
    /// CR 201.2: the most phased-in permanents the activator controls
    /// satisfying `filter` that share one name.
    SharedName { filter: Pred },
    /// CR 103.4: how much the activator's life total exceeds their starting
    /// life total; zero when it does not.
    LifeAboveStarting {},
    /// CR 208.1, 107.1b: the total power of the phased-in permanents the
    /// activator controls satisfying `filter`; zero when negative.
    TotalPower { filter: Pred },
    /// CR 400.7: one when the source entered the battlefield this turn.
    SourceEnteredThisTurn {},
}
