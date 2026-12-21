//! Evaluate the checked operands once, then apply the verb's distribution.
use super::*;
mod draw;
mod invariants;
mod operands;
use mtg_contracts::kir::{
    self, Absent, AbsentReason, Atom, DamageHit, DamageTo, Distribution, Evaluated, EvaluatedVerb,
    OperandSlot, PlayAction, QuantityDomain, Resolved, ResultZone, Stat, StepDecision, StepRole,
    Until,
};
pub(in crate::engine::kir) use operands::denoted_players_in_frame;
mod hidden;
use hidden::{departed_facts, hidden_zone};
mod movement;
mod partition;
use partition::CapturedPartition;
mod perform;
mod play;
use play::PlayProgress;
mod random_choice;
mod search;
pub(super) use search::SearchProgress;

type StepKey = (Vec<u32>, Vec<u32>);

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ResultObject {
    prior: ObjectId,
    successor: Option<ObjectId>,
    controller_before: PlayerId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    destination: Option<Zone>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    public_card: Option<Box<ObjectBefore>>,
    /// CR 608.2h: the object as it last existed in the public zone it left.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    last_known: Option<Box<ObjectBefore>>,
    /// CR 731.3: each object a merged permanent became; empty otherwise.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    components: Vec<ComponentMove>,
}

impl ResultObject {
    /// CR 731.3c: every new object this member became, with its zone.
    fn arrivals(&self) -> impl Iterator<Item = ComponentMove> + '_ {
        let own = self
            .successor
            .zip(self.destination)
            .filter(|_| self.components.is_empty())
            .map(|(successor, destination)| ComponentMove {
                previous: self.prior,
                successor,
                destination,
            });
        own.into_iter().chain(self.components.iter().cloned())
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct StepResult {
    events: Vec<OccurrenceId>,
    objects: Vec<ResultObject>,
    players: Vec<PlayerId>,
    amount: Option<Quantity>,
}

/// CR 608.2c: control results use the same path and iteration address as actions.
pub(super) fn record_number(
    txn: &mut RulesTxn,
    task: &Task,
    amount: Quantity,
) -> Result<(), String> {
    operands::record_evaluated_result(
        txn,
        task,
        StepResult {
            amount: Some(amount),
            ..StepResult::default()
        },
    )
}

/// CR 608.2c, 608.2d: the players who chose to act, read by "for each
/// [player] who does".
pub(super) fn record_players(
    txn: &mut RulesTxn,
    task: &Task,
    players: Vec<PlayerId>,
) -> Result<(), String> {
    operands::record_evaluated_result(
        txn,
        task,
        StepResult {
            players,
            ..StepResult::default()
        },
    )
}

// JSON cannot encode the compound addresses as map keys.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(try_from = "Vec<(StepKey, StepResult)>")]
pub(super) struct StepResults(BTreeMap<StepKey, StepResult>);

impl Serialize for StepResults {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_seq(&self.0)
    }
}

impl TryFrom<Vec<(StepKey, StepResult)>> for StepResults {
    type Error = &'static str;
    fn try_from(rows: Vec<(StepKey, StepResult)>) -> Result<Self, Self::Error> {
        let mut map = BTreeMap::new();
        for (key, result) in rows {
            if map.insert(key, result).is_some() {
                return Err("duplicate step result address");
            }
        }
        Ok(Self(map))
    }
}

/// CR 118.12: each decision step's does / doesn't / can't, read by a later
/// sibling's `Cond::Decision`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(try_from = "Vec<(StepKey, StepDecision)>")]
pub(super) struct StepDecisions(BTreeMap<StepKey, StepDecision>);

impl StepDecisions {
    pub(super) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl Serialize for StepDecisions {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_seq(&self.0)
    }
}

impl TryFrom<Vec<(StepKey, StepDecision)>> for StepDecisions {
    type Error = &'static str;
    fn try_from(rows: Vec<(StepKey, StepDecision)>) -> Result<Self, Self::Error> {
        let mut map = BTreeMap::new();
        for (key, decision) in rows {
            if map.insert(key, decision).is_some() {
                return Err("duplicate step decision address");
            }
        }
        Ok(Self(map))
    }
}

/// CR 120.4, 800.4a: one merged damage recipient and the hits (indices in
/// hit order) whose sum it is dealt. Saved so a recipient that has left,
/// whose entry a redirect may have moved to a live one (CR 615), is still
/// checked against its own hits.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct DamageRow {
    pub(super) recipient: TargetEntity,
    pub(super) hits: Vec<u32>,
}

#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "progress", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum StepProgress {
    Search {
        search: SearchProgress,
    },
    /// CR 608.2g: casting cards of the step one at a time while resolving.
    Plays {
        play: PlayProgress,
    },
    PartitionCaptured {
        captured: CapturedPartition,
    },
    Sequence {
        players: Vec<PlayerDrawAttempts>,
        at: usize,
        total: Quantity,
        /// CR 107.1c: each player's own count of an "up to N" draw, in
        /// `players` order, each from 1 to `total`; empty when each player
        /// draws `total`.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        chosen: Vec<Quantity>,
        settled_counts: Vec<Option<DrawProgress>>,
        result: StepResult,
        last: Option<InstructionOutcome>,
    },
    /// CR 120.3, 120.4: the step's one damage event is resolving in its
    /// damage transaction. Each hit's amount (in hit order) and the merged
    /// recipients (first-seen order) were read once at first read; row n
    /// is batch entry n. When a hit's amount reads the player member
    /// (CR 608.2c, 608.2h), `members` are the live members it was read for,
    /// in APNAP order, and `amounts` holds one row per hit and member,
    /// hit-major; [`DamageRow::hits`] index those rows. When every object
    /// member deals its own damage (CR 120.3, 608.2h), `sources` are those
    /// members in the domain's order, rows are laid out the same way, and
    /// a recipient row belongs to the source of its hits. At most one of
    /// `members` and `sources` is non-empty; both empty is one row per hit.
    Damage {
        amounts: Vec<Quantity>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        members: Vec<PlayerId>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        sources: Vec<ObjectId>,
        recipients: Vec<DamageRow>,
    },
    Transfer {
        transfer: Box<CounterTransfer>,
    },
    /// CR 122.6, 608.2c: the step's one counter placement is being
    /// committed. Each part's amount and recipients (in part order) were
    /// read once at first read. Existing counters (CR 701.34a) are one part
    /// and can also go to players.
    Counters {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        action: Option<Box<ActionBinding>>,
        amounts: Vec<Quantity>,
        recipients: Vec<Vec<ObjectId>>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        players: Vec<PlayerId>,
    },
    /// CR 101.4: collect choices in APNAP order before a simultaneous move.
    /// `shown` is the public picks' fate, set by the installer; `None` keeps
    /// discard choices and their earlier picks private (CR 101.4a).
    Collect {
        remaining: Vec<PlayerId>,
        chosen: Vec<(PlayerId, ObjectId)>,
        count: Quantity,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        shown: Option<mtg_contracts::PickFate>,
    },
    /// One seeded word at a time, with the sampled membership held privately
    /// until each denoted player has a complete selection (CR 701.9b).
    Sample {
        remaining: Vec<PlayerId>,
        chosen: Vec<(PlayerId, ObjectId)>,
        count: Quantity,
        sampling: Option<crate::engine::seat_sample::SeatSampleProgress>,
    },
    /// CR 608.2d, 706.1: a random choice's bounded draws on the chooser's
    /// seeded seat stream, one word per step, over a pool read once.
    RandomChoice {
        player: PlayerId,
        pool: random_choice::RandomPool,
        sampling: crate::engine::seat_sample::SeatSampleProgress,
    },
    /// Members read before settling a move (CR 608.2c, 616.1), with
    /// battlefield entry answers where the destination needs them (CR 614.12).
    Moves {
        objects: Vec<ObjectId>,
        /// CR 110.2a: the player under whose control the cards enter.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        controller: Option<PlayerId>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        hosts: Vec<(ObjectId, AttachmentHost)>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        paid: Vec<(ObjectId, bool)>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        revealed: Vec<(ObjectId, Option<ObjectId>)>,
        /// CR 401.4: each owner's order for their cards placed on top or
        /// bottom of their library, in APNAP order.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        orders: Vec<(PlayerId, Vec<ObjectId>)>,
    },
}
