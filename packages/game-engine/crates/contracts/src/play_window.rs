//! CR 506.8, 601.3, 602.5: when a spell may be cast or an ability activated.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use crate::{TurnWindow, kir};
use schemars::JsonSchema;
use serde::Serialize;

/// CR 500.1: a step or main phase a window begins or ends with, in turn order.
#[mtg_de::via_value(crate)]
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum WindowStep {
    Upkeep,
    Draw,
    PrecombatMain,
    BeginningOfCombat,
    DeclareAttackers,
    DeclareBlockers,
    /// Both combat damage steps, when there are two (CR 510.4).
    CombatDamage,
    EndOfCombat,
    PostcombatMain,
    End,
}

impl WindowStep {
    /// CR 506.1: part of a combat phase.
    pub fn in_combat(self) -> bool {
        (Self::BeginningOfCombat..=Self::EndOfCombat).contains(&self)
    }
}

/// Whose turn it must be for the player acting, and the steps the turn must
/// be in, from the first to the last. "Before [a point]" ends a step earlier.
///
/// A span inside combat holds in each combat phase (CR 506.8c). One that ends
/// at or in combat but begins before it holds up to that point of the turn's
/// first combat phase, and one that begins after combat holds from the end of
/// the first (CR 506.8d).
#[mtg_de::via_value(crate)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PlayWindow {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn: Option<TurnWindow>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<WindowStep>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<WindowStep>,
}

impl PlayWindow {
    /// The steps from `from` to `to` of any turn.
    pub fn steps(from: WindowStep, to: WindowStep) -> Self {
        Self {
            turn: None,
            from: Some(from),
            to: Some(to),
        }
    }

    pub fn on_turn(turn: TurnWindow) -> Self {
        Self {
            turn: Some(turn),
            ..Self::default()
        }
    }

    /// CR 506.8c: the whole window lies inside a combat phase.
    pub fn only_in_combat(&self) -> bool {
        self.from.is_some_and(WindowStep::in_combat) && self.to.is_some_and(WindowStep::in_combat)
    }

    /// CR 506.8d: it closes at a point of the turn's first combat phase.
    pub fn before_combat_point(&self) -> bool {
        !self.only_in_combat()
            && (self.to).is_some_and(|to| to.in_combat() || to == WindowStep::PrecombatMain)
    }

    /// Whether the window restricts anything and its reader reads it: a
    /// window that opens inside combat closes there too.
    pub fn admitted(&self) -> bool {
        *self != Self::default()
            && !matches!((self.from, self.to), (Some(from), Some(to)) if from > to)
            && (self.only_in_combat() || !self.from.is_some_and(WindowStep::in_combat))
    }
}

/// CR 601.3: "Cast this spell only [window] [and only if condition]", which
/// holds for every way to cast it. Read as the spell begins to be cast, before
/// its cast is part of the turn's history, and at
/// [`kir::Asker::ANNOUNCED`].
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CastRestriction {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window: Option<PlayWindow>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub condition: Option<kir::Cond>,
}

impl CastRestriction {
    pub fn admitted(&self) -> bool {
        (self.window.is_some() || self.condition.is_some())
            && self.window.as_ref().is_none_or(PlayWindow::admitted)
            && (self.condition.as_ref())
                .is_none_or(|cond| kir::Asker::ANNOUNCED.check(cond).is_ok())
    }
}
