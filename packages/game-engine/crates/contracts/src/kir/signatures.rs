//! Checked slots for the verbs using the resolving evaluator.
//!
//! - `slots`: `OperandSlot` and `VerbSignature` constants per verb family, and `producer_signature`.
//! - `evaluated`: `Evaluated` operands enum, slot classification (`classes`), and `Verb::evaluated`.
//! - `actions`: distributed player/object action checks, `kept_step`, and reflexive `performed_producer`.
//! - `feasible`: `optional_feasible`, `attempt_feasible`, and recorded decision helpers.
use super::*;

mod actions;
mod evaluated;
mod feasible;
mod slots;

pub use actions::{
    PerformedRejection, asks_each_player, distributes_object_actions, distributes_player_actions,
    group_movement_player, kept_step, performed_movement, performed_producer,
};
pub use evaluated::Evaluated;
pub use feasible::{attempt_feasible, decided_step, optional_feasible, plays, records_decision};
pub use slots::producer_signature;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EvaluatedVerb {
    Draw,
    GainLife,
    LoseLife,
    /// CR 119.5: a gain or loss of the difference to the stated total.
    SetLife,
    Damage,
    PutCounters,
    /// CR 701.34a: another counter of each kind already there.
    AddExistingCounters,
    Sacrifice,
    Discard,
    Mill,
    /// CR 401.2, 406.3: the top cards of a library move to exile face up.
    ExileLibraryTop,
    /// CR 406.3: a look at cards exiled face down.
    LetLook,
    /// CR 611.2a-b: a permission to play exact exiled cards.
    Permit,
    /// CR 608.2g: cast or play exact cards during resolution.
    Play,
    CreateTokens,
    /// CR 707.12: copies of cards, made in each card's zone.
    CopyCard,
    /// CR 400.3, 400.7: a zone change.
    Move,
    AdditionalLandPlays,
    TapStatus,
    /// CR 702.26b, d, g, h.
    PhaseOut,
    /// CR 701.12a-b.
    ExchangeControl,
    ClearStatus,
    Counter,
    Destroy,
    ChangeFace,
    Shuffle,
    PartitionLibrary,
    /// CR 611.2c: a resolved continuous effect. Its step result is the set
    /// it captured; the evaluator does not perform it.
    Continuous,
    /// CR 701.15a: permanents given a designation. Its step result is the
    /// set designated; the evaluator does not perform it.
    Designate,
    /// CR 122.1, 609.3: counters taken off one object. Its step result is
    /// the number removed; the evaluator does not perform it.
    RemoveCounters,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OperandClass {
    Source,
    /// CR 201.5a: the object whose static grants the ability.
    Grantor,
    /// CR 301.5f, 303.4m: the object the source is attached to.
    Attached,
    Controller,
    Target,
    TargetRelation,
    EventPlayer,
    EventObject,
    EventStackObject,
    /// CR 603.2, 608.2h: the number the triggering event carried ("that much").
    EventAmount,
    ObjectRelation,
    Bound,
    PlayerDomain,
    Fixed,
    AnnouncedX,
    /// CR 601.2d: a target slot's announced share of a divided amount.
    DividedShare,
    Measure,
    StepResult,
    CostResult,
}

impl OperandClass {
    pub fn reference(reference: &Ref) -> Option<Self> {
        Some(match reference {
            Ref::Source => Self::Source,
            Ref::Grantor => Self::Grantor,
            Ref::AttachedTo => Self::Attached,
            Ref::Controller { .. } => Self::Controller,
            Ref::AttachedPlayer
            | Ref::ActivePlayer
            | Ref::Recipient
            | Ref::PickPlayer
            | Ref::Described => {
                return None;
            }
            Ref::Target { .. } => Self::Target,
            Ref::EventPlayer { .. } => Self::EventPlayer,
            // CR 400.7f: the source's successor is found through the
            // triggering event, like an event object.
            Ref::EventObject { .. } => Self::EventObject,
            Ref::EventStackObject => Self::EventStackObject,
            Ref::EventAmount => Self::EventAmount,
            Ref::BoundVar { .. } | Ref::Answer { .. } => Self::Bound,
            Ref::AnnouncedX => Self::AnnouncedX,
            Ref::DividedShare { .. } => Self::DividedShare,
            Ref::Past { of, .. } => match of {
                Past::Step { .. } => Self::StepResult,
                Past::Cost => Self::CostResult,
                Past::Event { .. } | Past::Next { .. } => Self::EventObject,
                Past::Shown { .. } => Self::Bound,
                Past::Linked { .. } => Self::StepResult,
                Past::Target { .. } => Self::Target,
            },
            Ref::ChosenOpponent => Self::CostResult,
        })
    }

    pub fn player(player: &PlayerExpr) -> Option<Self> {
        match player {
            player if player.is_group() => Some(Self::PlayerDomain),
            PlayerExpr::Is { who } => Self::reference(who),
            PlayerExpr::ControllerOf { object } | PlayerExpr::OwnerOf { object } => {
                Self::reference(object).map(|class| match class {
                    Self::Target => Self::TargetRelation,
                    _ => Self::ObjectRelation,
                })
            }
            PlayerExpr::Where { players, .. } => Self::player(players),
            PlayerExpr::Union { members } => match members.as_slice() {
                [player] => Self::player(player),
                _ if !player.is_group() => Some(Self::TargetRelation),
                _ => Some(Self::PlayerDomain),
            },
            PlayerExpr::EachPlayer | PlayerExpr::OpponentsOf { .. } => Some(Self::PlayerDomain),
        }
    }

    pub fn amount(amount: &Amount) -> Option<Self> {
        match amount {
            Amount::Fixed { .. } => Some(Self::Fixed),
            Amount::Var { of } => Self::reference(of),
            _ => Some(Self::Measure),
        }
    }

    /// A set of objects: one referenced object, or a set computed when the
    /// step is performed (CR 608.2h).
    pub fn set(set: &SetExpr) -> Option<Self> {
        match set {
            SetExpr::One { object } => Self::reference(object),
            SetExpr::Matching { .. } | SetExpr::DamageSources { .. } => Some(Self::Measure),
            SetExpr::Pool { pool } => Self::reference(pool),
            SetExpr::Targets { .. } => Some(Self::Target),
            SetExpr::Past { of, .. } => Self::reference(&Ref::Past {
                of: *of,
                role: StepRole::Objects,
                side: None,
            }),
            SetExpr::TappedFor { .. } => Some(Self::StepResult),
            SetExpr::Without { from, .. } => Self::set(from),
            // Each part is classified on its own (`sets`).
            SetExpr::Union { .. } => None,
        }
    }

    /// Every part of a set operand (CR 608.2c, 700.1).
    pub fn sets(set: &SetExpr) -> Vec<Option<Self>> {
        set.parts().iter().map(Self::set).collect()
    }

    /// One recipient part of a damage step (CR 120.2).
    pub fn recipient(to: &DamageTo) -> Option<Self> {
        match to {
            DamageTo::Ref { who } | DamageTo::Attacked { attacker: who } => Self::reference(who),
            DamageTo::Players { players } => Self::player(players),
            DamageTo::Objects { set } => Self::set(set),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuantityDomain {
    NonNegative,
    Positive,
    /// CR 107.1b: a life total can be set to a negative number.
    Signed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ObjectUse {
    ActOnLiveIncarnation,
    ReadCurrentOrLastKnown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Absent {
    SkipMember,
    SkipVerb,
    Reject,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AbsentReason {
    IllegalTarget,
    NotChosen,
    DepartedPlayer,
    /// The expression is defined and its condition selected no player.
    NoMatchingPlayer,
    NoEventMember,
    NotPerformed,
    /// CR 301.5f, 303.4m: the source is attached to no object.
    Unattached,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Resolved<T> {
    Present(T),
    Absent(AbsentReason),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Distribution {
    Single,
    EachSequential,
    EachSimultaneous,
    CollectThenSimultaneous,
}

pub struct OperandSlot {
    pub field: &'static str,
    pub accepts: &'static [OperandClass],
    pub quantity: Option<QuantityDomain>,
    pub absent: Absent,
}

impl OperandSlot {
    pub(super) fn check_class(&self, class: Option<OperandClass>) -> Result<(), KirError> {
        if class.is_some_and(|class| self.accepts.contains(&class)) {
            Ok(())
        } else {
            Err(KirError::Unaudited(format!(
                "unsupported {} operand",
                self.field
            )))
        }
    }
}

pub struct VerbSignature {
    pub verb: EvaluatedVerb,
    pub slots: &'static [OperandSlot],
    pub distribution: Distribution,
    pub object_result_read: ObjectUse,
    pub projections: &'static [StepRole],
}
