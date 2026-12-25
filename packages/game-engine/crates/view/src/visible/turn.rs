use super::*;
use mtg_contracts::kir::{SkipDuring, SkipTimes, TurnPart};

#[mtg_de::via_value]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    Beginning,
    PrecombatMain,
    Combat,
    PostcombatMain,
    Ending,
}

impl Phase {
    const PRINTED: [Self; 5] = [
        Self::Beginning,
        Self::PrecombatMain,
        Self::Combat,
        Self::PostcombatMain,
        Self::Ending,
    ];
    /// CR 501-505, 511-512: the step or main phase that begins this phase.
    pub fn first_step(self) -> TurnStep {
        match self {
            Self::Beginning => TurnStep::Untap,
            Self::PrecombatMain => TurnStep::PrecombatMain,
            Self::Combat => TurnStep::BeginningCombat,
            Self::PostcombatMain => TurnStep::PostcombatMain,
            Self::Ending => TurnStep::End,
        }
    }
}

/// CR 500.8: a phase of the current turn; `added` when an effect created it.
#[mtg_de::via_value]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TurnPhase {
    pub phase: Phase,
    pub added: bool,
}

/// CR 500.1, 500.8: the phases of the current turn that have begun, the
/// current one last, and all those still to come, the next first. An added
/// phase goes to the front of `to_come`; an empty one ends the turn.
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PhaseSchedule {
    pub begun: Vec<TurnPhase>,
    pub to_come: Vec<TurnPhase>,
}

impl PhaseSchedule {
    /// The printed phases of a turn that is at `step`.
    pub fn printed_at(step: TurnStep) -> Self {
        let mut begun = Phase::PRINTED
            .map(|phase| TurnPhase {
                phase,
                added: false,
            })
            .to_vec();
        let current = begun.iter().position(|entry| entry.phase == step.phase());
        let to_come = begun.split_off(current.map_or(0, |index| index + 1));
        Self { begun, to_come }
    }
    /// CR 505.1b: how many main phases of this turn have begun.
    pub fn main_phases(&self) -> usize {
        self.begun
            .iter()
            .filter(|entry| matches!(entry.phase, Phase::PrecombatMain | Phase::PostcombatMain))
            .count()
    }
    /// How many combat phases of this turn have begun.
    pub fn combats(&self) -> usize {
        self.begun
            .iter()
            .filter(|entry| entry.phase == Phase::Combat)
            .count()
    }
}

// Steps in their chronological order within one phase.
#[mtg_de::via_value]
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum TurnStep {
    Untap,
    Upkeep,
    Draw,
    PrecombatMain,
    BeginningCombat,
    DeclareAttackers,
    DeclareBlockers,
    FirstStrikeDamage,
    CombatDamage,
    EndCombat,
    PostcombatMain,
    End,
    Cleanup,
}

impl TurnStep {
    pub fn phase(self) -> Phase {
        match self {
            Self::Untap | Self::Upkeep | Self::Draw => Phase::Beginning,
            Self::PrecombatMain => Phase::PrecombatMain,
            Self::BeginningCombat
            | Self::DeclareAttackers
            | Self::DeclareBlockers
            | Self::FirstStrikeDamage
            | Self::CombatDamage
            | Self::EndCombat => Phase::Combat,
            Self::PostcombatMain => Phase::PostcombatMain,
            Self::End | Self::Cleanup => Phase::Ending,
        }
    }
    pub fn next_step(self) -> Self {
        match self {
            Self::Untap => Self::Upkeep,
            Self::Upkeep => Self::Draw,
            Self::Draw => Self::PrecombatMain,
            Self::PrecombatMain => Self::BeginningCombat,
            Self::BeginningCombat => Self::DeclareAttackers,
            Self::DeclareAttackers => Self::DeclareBlockers,
            Self::DeclareBlockers => Self::CombatDamage,
            Self::FirstStrikeDamage => Self::CombatDamage,
            Self::CombatDamage => Self::EndCombat,
            Self::EndCombat => Self::PostcombatMain,
            Self::PostcombatMain => Self::End,
            Self::End => Self::Cleanup,
            Self::Cleanup => Self::Untap,
        }
    }
}

/// The current turn, and what follows it, as every player sees them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VisibleTurn {
    pub number: u64,
    /// The pass around the table this turn is in, from 1. A pass starts at the
    /// match's first player and keeps the original seating, players who left
    /// included. An extra turn is in the round of the turn it follows.
    pub round: u64,
    pub step: TurnStep,
    pub lands_played: u32,
    pub schedule: PhaseSchedule,
    /// CR 500.7: an effect added this turn.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub extra: bool,
    /// CR 732.1: whether it is day or night. Absent while it is neither; once
    /// it is one of them, the game always has exactly one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub day_night: Option<mtg_contracts::kir::DayNight>,
    /// The turns that come next, as things stand now: the extra turns waiting,
    /// then one pass around the table. Empty when the turns after this one
    /// just go around the table from its owner.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub coming: Vec<ComingTurn>,
    /// The one-time skips not used up yet. One for this turn only is not
    /// among them: `without` has what it skips.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub skips: Vec<Skip>,
    /// What this turn goes without as things stand now: skipped or to be
    /// skipped, and no other one of it began or would begin. In turn order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub without: Vec<TurnPart>,
}

/// The parts of the game an effect tells a player to go past (CR 614.10).
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Skip {
    pub player: PlayerId,
    pub what: TurnPart,
    pub times: SkipTimes,
    pub during: SkipDuring,
}

/// A turn that hasn't begun.
#[mtg_de::via_value]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ComingTurn {
    pub player: PlayerId,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub extra: bool,
}

#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum VisibleSetupPhase {
    Declare,
    Bottom,
    /// CR 103.6: players take opening-hand actions. Names no player, so no
    /// seat learns who is asked or who holds such a card.
    OpeningActions,
}

#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VisibleSetupPlayer {
    pub player: PlayerId,
    pub kept: bool,
    /// Accepted declaration rule-steps, including the current round before redraw.
    pub mulligans_taken: u8,
}

#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VisibleSetup {
    pub round: u8,
    pub phase: VisibleSetupPhase,
    pub players: Vec<VisibleSetupPlayer>,
}
