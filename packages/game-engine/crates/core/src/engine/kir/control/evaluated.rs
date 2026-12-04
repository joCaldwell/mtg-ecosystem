//! Evaluate the checked operands once, then apply the verb's distribution.
use super::*;
mod draw;
mod invariants;
mod operands;
use mtg_contracts::kir::{
    self, Absent, AbsentReason, Atom, DamageTo, Distribution, Evaluated, EvaluatedVerb,
    OperandSlot, PlayAction, QuantityDomain, Resolved, ResultZone, Stat, StepDecision, StepRole,
    Until,
};
pub(in crate::engine::kir) use operands::denoted_players_in_frame;
mod hidden;
use hidden::departed_facts;
mod movement;
mod partition;
use partition::CapturedPartition;
mod perform;
mod play;
use play::PlayProgress;
mod sampled_cards;
mod search;
pub(super) use search::SearchProgress;
mod selection;
pub(in crate::engine) use selection::CapturedSelection;

#[derive(Clone, Debug, PartialEq, Eq)]
struct StepInstance {
    stack: StackId,
    instruction: u32,
    path: Vec<u32>,
    iterations: Vec<u32>,
}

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
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct StepResult {
    events: Vec<OccurrenceId>,
    objects: Vec<ResultObject>,
    players: Vec<PlayerId>,
    amount: Option<Quantity>,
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

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "progress", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum StepProgress {
    SelectCaptured {
        captured: CapturedSelection,
    },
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
        settled_counts: Vec<Option<Quantity>>,
        result: StepResult,
        last: Option<InstructionOutcome>,
    },
    /// CR 120.3: the step's one damage event is resolving in its damage
    /// transaction. The recipients and amount were read once at first read.
    Damage {
        recipients: Vec<TargetEntity>,
        amount: Quantity,
    },
    /// CR 122.6: the step's one counter placement is being committed.
    /// Existing counters (CR 701.34a) can also go to players.
    Counters {
        recipients: Vec<ObjectId>,
        amount: Quantity,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        players: Vec<PlayerId>,
    },
    /// CR 101.4: collect choices in APNAP order before a simultaneous move.
    /// Discard choices and their earlier picks stay private (CR 101.4a).
    Collect {
        remaining: Vec<PlayerId>,
        chosen: Vec<(PlayerId, ObjectId)>,
        count: Quantity,
        private: bool,
    },
    /// One seeded word at a time, with the sampled membership held privately
    /// until each denoted player has a complete selection (CR 701.9b).
    Sample {
        remaining: Vec<PlayerId>,
        chosen: Vec<(PlayerId, ObjectId)>,
        count: Quantity,
        sampling: Option<crate::engine::seat_sample::SeatSampleProgress>,
    },
    /// CR 608.2d: use the same seeded seat stream with a once-read pool.
    SampleCards {
        player: PlayerId,
        pool: Vec<ObjectId>,
        sampling: crate::engine::seat_sample::SeatSampleProgress,
    },
    /// The chosen objects move in one simultaneous event.
    /// CR 400.3, 608.2h: the members a zone change read once, waiting for
    /// each commander owner's choice in APNAP order (CR 903.9b) or for the
    /// entering cards' entry questions (CR 303.4f, 614.12).
    Moves {
        objects: Vec<ObjectId>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        remaining: Vec<(PlayerId, ObjectId)>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        choices: Vec<(ObjectId, bool)>,
        /// CR 110.2a: the player under whose control the cards enter.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        controller: Option<PlayerId>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        hosts: Vec<(ObjectId, AttachmentHost)>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        paid: Vec<(ObjectId, bool)>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        revealed: Vec<(ObjectId, Option<ObjectId>)>,
    },
}
