use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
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
    /// CR 500.1: the printed phase after this one; the ending phase is
    /// followed by the next turn's beginning phase.
    pub fn printed_successor(self) -> Self {
        let index = Self::PRINTED.iter().position(|phase| *phase == self);
        Self::PRINTED[index.map_or(0, |index| (index + 1) % Self::PRINTED.len())]
    }
}

/// CR 500.8: a phase of the current turn; `added` when an effect created it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct TurnPhase {
    pub phase: Phase,
    pub added: bool,
}

/// CR 500.1, 500.8: the phases of the current turn that have begun, the
/// current one last, and the added phases still to come, the next first.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct PhaseSchedule {
    pub begun: Vec<TurnPhase>,
    pub to_come: Vec<Phase>,
}

impl PhaseSchedule {
    /// The printed phases of a turn through the one that holds `step`.
    pub fn printed_through(step: TurnStep) -> Self {
        let last = step.phase();
        let count = Phase::PRINTED
            .iter()
            .position(|phase| *phase == last)
            .unwrap_or(0)
            + 1;
        Self {
            begun: Phase::PRINTED[..count]
                .iter()
                .map(|phase| TurnPhase {
                    phase: *phase,
                    added: false,
                })
                .collect(),
            to_come: vec![],
        }
    }
    /// The index of the current phase in `begun`.
    pub fn current(&self) -> usize {
        self.begun.len().saturating_sub(1)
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
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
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

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct TurnState {
    pub number: u64,
    pub step: TurnStep,
    pub lands_played: u32,
    pub schedule: PhaseSchedule,
}

impl TurnState {
    /// A turn at `step` that has had only its printed phases.
    pub fn new(number: u64, step: TurnStep) -> Self {
        Self {
            number,
            step,
            lands_played: 0,
            schedule: PhaseSchedule::printed_through(step),
        }
    }
    /// Step beginnings in strict game order: turn, phase of the turn, step.
    pub fn position(&self) -> (u64, usize, TurnStep) {
        (self.number, self.schedule.current(), self.step)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum VisibleSetupPhase {
    Declare,
    Bottom,
    /// CR 103.6: players take opening-hand actions. Names no player, so no
    /// seat learns who is asked or who holds such a card.
    OpeningActions,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct VisibleSetupPlayer {
    pub player: PlayerId,
    pub kept: bool,
    /// Accepted declaration rule-steps, including the current round before redraw.
    pub mulligans_taken: u8,
}

#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct VisibleSetup {
    pub round: u8,
    pub phase: VisibleSetupPhase,
    pub players: Vec<VisibleSetupPlayer>,
}
