//! Control nodes: sequencing, guards, choices and repetition.
use super::*;
use crate::{ManaCost, SpellProgram};

// ---------------------------------------------------------------------------
// Control
// ---------------------------------------------------------------------------

/// Conditions evaluated against the current invocation and its results.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "cond", rename_all = "snake_case", deny_unknown_fields)]
pub enum Cond {
    TurnHistory {
        fact: super::TurnFact,
        cmp: Cmp,
        value: Quantity,
    },
    Compare {
        left: Amount,
        cmp: Cmp,
        right: Amount,
    },
    /// CR 102.1: whether the active player is among these players.
    ActivePlayer {
        player: PlayerExpr,
    },
    Exists {
        set: SetExpr,
    },
    /// CR 601.2b, 702.33d: an optional additional cost was paid.
    CostPaid {
        identity: String,
    },
    /// CR 608.2h: the referenced object satisfies `filter`, using its last
    /// known information once it has left its zone.
    Satisfies {
        object: Ref,
        filter: Pred,
    },
    /// CR 603.4, 400.7: the referenced permanent entered the battlefield
    /// from a spell `caster` cast.
    CastBy {
        object: Ref,
        caster: PlayerExpr,
    },
    /// CR 102.2-102.3: some member of a player domain satisfies the
    /// condition, with `var` referring to that individual player.
    AnyPlayer {
        var: u32,
        players: PlayerExpr,
        condition: Box<Cond>,
    },
    /// CR 602.5: a measurement only an activation condition reads, compared
    /// with a fixed number ([`super::ActivationCondition`]).
    Measured {
        measure: super::Measure,
        cmp: Cmp,
        value: Quantity,
    },
    Not {
        condition: Box<Cond>,
    },
    All {
        conditions: Vec<Cond>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "over", rename_all = "snake_case", deny_unknown_fields)]
pub enum Domain {
    Players { players: PlayerExpr },
    Objects { set: SetExpr },
}

/// CR 118: what a player may pay during resolution.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "cost", rename_all = "snake_case", deny_unknown_fields)]
pub enum Payment {
    Generic { amount: Amount },
    Life { amount: Amount },
    Mana { mana: ManaCost },
    HybridMana { colors: [Color; 2] },
    Sacrifice { count: u32, filter: Pred },
    Discard { count: u32, filter: Pred },
}

/// A public domain for a resolution choice.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "domain", rename_all = "snake_case", deny_unknown_fields)]
pub enum ChoiceSubjects {
    Objects { set: SetExpr },
    CounterHolders,
    PreviousTokenCreation,
}

/// The instruction performed on the selected subjects.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum SubjectChoiceAction {
    ReturnToOwnerHand,
    CopyToken,
    AddExistingCounters {
        amount: u32,
    },
    AttachSource,
    /// Put +1/+1 counters on a chosen creature, then add a creature type
    /// it doesn't already have. The type change has no stated duration.
    GrowAndAddType {
        amount: u32,
        subtype: CreatureType,
    },
}

/// CR 701.20a, 608.2c: reveal "until" cards matching `filter` are found;
/// the found cards are also bound as `BoundVar { id: found }`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RevealUntil {
    pub filter: Pred,
    pub found: u32,
}

/// Control over verbs. A node is performed in written order (CR 608.2c).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Node {
    Do(Verb),
    /// Copy the source spell once per earlier cast in the same turn.
    CopySourceForEarlierCasts,
    Seq(Vec<Node>),
    If {
        condition: Cond,
        then: Box<Node>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        otherwise: Option<Box<Node>>,
    },
    /// CR 608.2d: `chooser` decides during resolution whether to perform it.
    Optional {
        chooser: PlayerExpr,
        node: Box<Node>,
    },
    /// Performs `body` once per member, binding `BoundVar { id: var }`.
    ForEach {
        var: u32,
        over: Domain,
        body: Box<Node>,
    },
    /// `chooser` picks between `minimum` and `maximum` members of `from`,
    /// bound as `BoundVar { id: var }` while `body` is performed.
    Choose {
        var: u32,
        chooser: PlayerExpr,
        from: SetExpr,
        minimum: Amount,
        maximum: Amount,
        body: Box<Node>,
    },
    /// CR 608.2d, 205.3m: choose a creature type while resolving.
    ChooseCreatureType {
        var: u32,
        chooser: PlayerExpr,
        body: Box<Node>,
    },
    /// CR 701.20a, 701.20b: publicly reveal a library prefix in place and
    /// bind the cards named by the following instructions. With `until`,
    /// the prefix runs through the `count`th card matching its filter, or
    /// is the whole library when fewer match.
    RevealTop {
        var: u32,
        player: PlayerExpr,
        count: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        until: Option<RevealUntil>,
        body: Box<Node>,
    },
    /// CR 608.2d: the controller chooses from the current public domain.
    ChooseSubjects {
        from: ChoiceSubjects,
        action: SubjectChoiceAction,
    },
    /// CR 118.12a: perform `node` unless `payer` pays.
    UnlessPays {
        payer: PlayerExpr,
        payment: Payment,
        node: Box<Node>,
    },
    /// CR 118.12, 608.2c: perform `node` if `payer` starts to pay the cost.
    IfPays {
        payer: PlayerExpr,
        payment: Payment,
        /// A player who can pay must start payment.
        #[serde(default, skip_serializing_if = "is_false")]
        required: bool,
        node: Box<Node>,
    },
    /// CR 603.7: perform `node` when the delayed event next occurs.
    Delayed {
        event: DelayedEvent,
        /// Index of a preceding instruction whose actual move supplies the
        /// captured incarnation (CR 400.7, 603.7c).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        capture_from: Option<u32>,
        program: Box<SpellProgram>,
    },
    /// CR 603.12: paying this optional fixed cost creates a separate trigger.
    Reflexive {
        payment: ManaCost,
        program: Box<SpellProgram>,
    },
    /// CR 400.7j, 603.12: optionally exile the exact graveyard successor
    /// named by the source's death event, then trigger if it reached exile.
    ReflexiveExileAfterDeath {
        program: Box<SpellProgram>,
    },
}

impl Node {
    /// The verb of a single-action node.
    pub fn verb(&self) -> Option<&Verb> {
        match self {
            Self::Do(verb) => Some(verb),
            _ => None,
        }
    }

    /// CR 608.2b: the one announced object a target-group leaf acts on.
    /// The leaf's whole action applies to that object, so it is skipped
    /// when the object was not chosen or is an illegal target.
    pub fn group_leaf_slot(&self) -> Option<u32> {
        let one = |set: &SetExpr| match set {
            SetExpr::One {
                object: Ref::Target { slot },
            } => Some(*slot),
            _ => None,
        };
        let slot = match self.verb()? {
            Verb::Destroy { what, .. }
            | Verb::Move { what, .. }
            | Verb::Tap { what }
            | Verb::Untap { what }
            | Verb::PutCounters { on: what, .. }
            | Verb::ModifyUntil { what, .. } => one(what)?,
            Verb::Damage {
                source: Ref::Source,
                to: DamageTo::Ref {
                    who: Ref::Target { slot },
                },
                ..
            } => *slot,
            Verb::RestrictCombat {
                affects:
                    CombatProhibitionScope::Target {
                        target: Ref::Target { slot },
                    },
                ..
            } => *slot,
            _ => return None,
        };
        (crate::kir::target_slots(self) == std::collections::BTreeSet::from([slot])).then_some(slot)
    }

    pub(crate) fn uses_continuation(&self) -> bool {
        match self {
            Self::Seq(_) => true,
            Self::Optional { .. }
            | Self::If { .. }
            | Self::ForEach { .. }
            | Self::Choose { .. }
            | Self::ChooseCreatureType { .. }
            | Self::RevealTop { .. }
            | Self::UnlessPays { .. }
            | Self::IfPays { .. } => true,
            Self::Reflexive { .. } | Self::ReflexiveExileAfterDeath { .. } => true,
            Self::Do(_)
            | Self::Delayed { .. }
            | Self::ChooseSubjects { .. }
            | Self::CopySourceForEarlierCasts => false,
        }
    }
}

/// CR 601.2b-c: the sole occurrence's cardinality at announcement.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum VariableTargetCount {
    Any,
    ExactlyX,
    UpToX,
}
