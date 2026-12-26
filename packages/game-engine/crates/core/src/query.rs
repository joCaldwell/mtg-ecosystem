//! Shared object predicates for the rules core and for policies that read a
//! permitted view. The core evaluates target kinds, board-wide sets,
//! chosen-cost predicates and stack-spell filters here, so a policy asking the same
//! question cannot diverge.
//!
//! Pinned CR 109.5, 110.5, 205.2b, 400.7, 506.4, 601.2c, 608.2b and 702.26b:
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
//!
//! A predicate reads facts only through [`ObjectFacts`]. The core implements
//! it privately over derived state; this module implements it over the public
//! [`VisibleObject`] and [`PermittedView`]. A fact the viewer was not shown
//! yields [`Tri::Unknown`], never a guess, and nothing here reaches rules
//! state. Target legality additionally needs hexproof, shroud, protection
//! and what the description's references mean, which stay with the core.
//!
//! Child modules:
//! - `face_down`: face-down object definition helper.
//! - `facts`: `ObjectFacts`/`TryObjectFacts` traits and characteristic/counter adapters.
//! - `granted`: granted-ability reference and lookup helpers.
//! - `mana_made`: what a production adds, and what its recipient is asked.
//! - `mana_steps`: what a mana ability's steps do, as its text says.
//! - `matching`: atom, predicate, zone-set, target-kind and stack evaluators.
//! - `production`: mana-production query helpers.
//! - `view_facts`: `ObjectFacts` readers over public `VisibleObject` and `PermittedView` (`InView`).

mod face_down;
mod facts;
mod granted;
pub(crate) mod mana_made;
pub(crate) mod mana_steps;
mod matching;
pub(crate) mod production;
mod view_facts;

pub(crate) use face_down::face_down_definition;
pub use facts::ObjectFacts;
pub(crate) use facts::{CharacteristicsFacts, TryObjectFacts, counter_balance};
pub use granted::{GrantedRef, granted_ability};
pub(crate) use granted::{ability_at, exception};
pub(crate) use matching::{
    commander_colors, match_pred, matches_pred_with, matches_view, matches_zone_pred_with,
    own_answer, try_matches_atom, try_matches_pred,
};
pub use matching::{
    is_controlled_permanent, matches_atom, matches_battlefield_pred, matches_cost_part,
    matches_pred, matches_stack_pred, matches_target_kind, matches_zone_pred,
};
pub use view_facts::{InView, in_view};

use crate::PlayerId;
use mtg_contracts::kir::{AttackDefenderTest, AttackPlayerTest, Links, PlayerExpr, Ref};
use mtg_view::{VisibleAnswer, VisibleObject};

/// Three-valued answer: `Unknown` when a needed fact is hidden from the reader.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tri {
    Yes,
    No,
    Unknown,
}

impl Tri {
    pub fn is_yes(self) -> bool {
        self == Self::Yes
    }
    /// Kleene conjunction: a definite `No` decides it.
    pub fn and(self, other: Self) -> Self {
        match (self, other) {
            (Self::No, _) | (_, Self::No) => Self::No,
            (Self::Yes, Self::Yes) => Self::Yes,
            _ => Self::Unknown,
        }
    }
    pub fn negate(self) -> Self {
        match self {
            Self::Yes => Self::No,
            Self::No => Self::Yes,
            Self::Unknown => Self::Unknown,
        }
    }
}

impl From<bool> for Tri {
    fn from(value: bool) -> Self {
        if value { Self::Yes } else { Self::No }
    }
}

/// CR 506.2, 508.1b, 508.4: whom an attacking creature attacks, from its
/// combat record (declared or put onto the battlefield attacking).
#[mtg_de::via_value]
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Attacked {
    Player(PlayerId),
    Planeswalker(PlayerId),
    /// CR 506.4c: its planeswalker left combat; it attacks no one.
    Nothing,
}

impl Attacked {
    /// CR 506.4c, 508.1b: attacking a planeswalker does not attack its
    /// controller. Only the branch for the actual destination can match.
    pub fn passes(self, test: &AttackDefenderTest, view: PlayerView) -> bool {
        match self {
            Self::Player(player) => matches!(&test.player, Some(AttackPlayerTest::Player { who })
                if player_in(who, Some(player), view)),
            Self::Planeswalker(controller) => test
                .planeswalker_controller
                .as_ref()
                .is_some_and(|who| player_in(who, Some(controller), view)),
            Self::Nothing => false,
        }
    }
}

/// CR 506.4: `Atom::Attacking` over a reader's combat record: `None` when the
/// reader does not know it, `Some(None)` when the object is not attacking.
pub fn attacking_matches(
    attacked: Option<Option<Attacked>>,
    defender: Option<&AttackDefenderTest>,
    view: PlayerView,
) -> Tri {
    attacked.map_or(Tri::Unknown, |attacked| {
        attacked
            .is_some_and(|attacked| defender.is_none_or(|test| attacked.passes(test, view)))
            .into()
    })
}

/// CR 109.5, 303.4m: player facts available to an object or event test.
#[derive(Clone, Copy)]
pub struct PlayerView {
    pub(crate) you: PlayerId,
    /// The player found through the source's host: the enchanted player, or
    /// the controller of the enchanted or equipped permanent. An event names
    /// at most one of the two.
    pub(crate) enchanted_player: Option<PlayerId>,
    pub(crate) chosen: ChosenPlayers,
}

/// CR 607.2d: by link, the player each choosing ability of the source chose
/// last.
pub(crate) type ChosenPlayers = [Option<PlayerId>; Links::MOST];

impl PlayerView {
    /// The players the abilities of a permanent shown as `holder` read.
    pub(crate) fn shown(holder: &VisibleObject) -> Self {
        let mut chosen = ChosenPlayers::default();
        for row in &holder.choices {
            if let VisibleAnswer::Player { player } = row.value
                && let Some(kept) = chosen.get_mut(row.link as usize)
            {
                *kept = Some(player);
            }
        }
        Self {
            you: holder.controller,
            enchanted_player: holder.attached_player,
            chosen,
        }
    }

    /// The chosen player `expr` names: `Some(None)` while nobody is chosen.
    pub(crate) fn chosen(self, expr: &PlayerExpr) -> Option<Option<PlayerId>> {
        let link = expr.answer_link()?;
        Some(self.chosen.get(link as usize).copied().flatten())
    }
}

impl From<PlayerId> for PlayerView {
    fn from(you: PlayerId) -> Self {
        Self {
            you,
            enchanted_player: None,
            chosen: ChosenPlayers::default(),
        }
    }
}

/// CR 109.5, 102.3, 800.4j: whether `player` is in a player expression
/// read without an invocation. Each player also matches a turn without an
/// active player; "you" and "an opponent" need that player.
/// [`AttackDefenderTest::filter_readable`] admits exactly these forms.
pub(crate) fn player_in(expr: &PlayerExpr, player: Option<PlayerId>, view: PlayerView) -> bool {
    let you = view.you;
    match expr {
        PlayerExpr::Is {
            who: Ref::AttachedPlayer,
        }
        | PlayerExpr::ControllerOf {
            object: Ref::AttachedTo,
        } => player.is_some() && player == view.enchanted_player,
        PlayerExpr::EachPlayer => true,
        expr if let Some(chosen) = view.chosen(expr) => player.is_some() && player == chosen,
        expr if expr.is_opponents_of_you() => player.is_some_and(|p| p != you),
        PlayerExpr::Is {
            who: Ref::Controller { .. },
        } => player == Some(you),
        _ => false,
    }
}
