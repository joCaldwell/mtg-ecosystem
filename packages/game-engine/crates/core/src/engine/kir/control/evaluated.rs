//! Evaluate the checked operands once, then apply the verb's distribution.
use super::*;
mod draw;
mod invariants;
mod kept;
pub(in crate::engine) use kept::{KeptSteps, NamedStep, nothing_kept};
mod operands;
use mtg_contracts::kir::{
    self, Absent, AbsentReason, Evaluated, EvaluatedVerb, OperandSlot, Past, PlayAction, Resolved,
    Side, StepDecision, StepRole,
};
pub(in crate::engine) use operands::{
    denoted_players_in_frame, kept_members, measured_object, result_zone,
};
mod hidden;
use hidden::{PlayerCounts, departed_facts, hidden_zone};
mod movement;
mod partition;
use partition::CapturedPartition;
mod perform;
pub(super) use perform::{fight, fighters};
mod play;
use play::PlayProgress;
mod random_choice;
mod shuffle;
mod taken;
pub(in crate::engine) use taken::Taken;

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
    /// CR 120.10, 614.9: excess that stayed with the proposed recipient.
    #[serde(default, skip_serializing_if = "Quantity::is_zero")]
    named_excess: Quantity,
}

/// CR 608.2c: control results use the same path and iteration address as actions.
pub(super) fn record_number(
    txn: &mut RulesTxn,
    task: &Task,
    amount: Quantity,
) -> Result<(), String> {
    txn.record_result(
        task,
        StepResult {
            amount: Some(amount),
            ..StepResult::default()
        },
    )
}

/// CR 118.12: what `paid` did: its events, what it gave up as last known
/// (CR 608.2h), who paid, and the price's number.
pub(super) fn record_payment(txn: &mut RulesTxn, task: &Task, paid: Paid) -> Result<(), String> {
    let batch = paid.batch.as_ref();
    let mut result = StepResult {
        amount: Some(Quantity::zero()),
        ..StepResult::default()
    };
    for receipt in batch.into_iter().flat_map(|batch| &batch.occurrences) {
        result.events.push(receipt.id.clone());
        for movement in &receipt.actual.movements {
            let owner = txn.state.rules.cards.get(&movement.previous.card);
            let payer = match paid.payers[..] {
                [payer] => payer,
                _ => owner.ok_or("a paid object without its card")?.owner,
            };
            let last_known = departed_facts(movement, batch);
            let payer = last_known.as_ref().map_or(payer, |facts| facts.controller);
            result.record_move(payer, movement, None, last_known);
        }
    }
    result.players = if paid.each { paid.payers } else { vec![] };
    result.amount = paid.number;
    txn.record_result(task, result)
}

/// CR 608.2c: adds what one payer paid to the number of `task`'s loop.
pub(super) fn add_number(txn: &mut RulesTxn, task: &Task, amount: &Quantity) -> Result<(), String> {
    txn.add_result(
        task,
        &StepResult {
            amount: Some(amount.clone()),
            ..StepResult::default()
        },
    )
}

/// CR 608.2c: the permanents one instruction acted on, still the objects
/// they were.
pub(super) fn record_acted_on(
    txn: &mut RulesTxn,
    task: &Task,
    mut objects: Vec<ObjectId>,
) -> Result<(), String> {
    objects.retain(|&object| txn.is_battlefield_object(object));
    objects.sort_unstable();
    let result = operands::battlefield_result(txn, &objects)?;
    txn.record_result(task, result)
}

/// CR 608.2c, 609.3: how many counters `objects` lost, and in which events.
pub(super) fn record_removed(
    txn: &mut RulesTxn,
    task: &Task,
    objects: &[ObjectId],
    events: Vec<OccurrenceId>,
    removed: Quantity,
) -> Result<(), String> {
    let mut result = operands::battlefield_result(txn, objects)?;
    result.events = events;
    result.amount = Some(removed);
    txn.record_result(task, result)
}

/// CR 603.12: that `task` was done, and in which events.
pub(super) fn record_done(
    txn: &mut RulesTxn,
    task: &Task,
    events: Vec<OccurrenceId>,
) -> Result<(), String> {
    let result = StepResult {
        amount: Some(Quantity::from(events.len() as i64)),
        events,
        ..StepResult::default()
    };
    txn.record_result(task, result)
}

/// CR 608.2c, 608.2d: the players who chose to act, read by "for each
/// [player] who does".
pub(super) fn record_players(
    txn: &mut RulesTxn,
    task: &Task,
    players: Vec<PlayerId>,
) -> Result<(), String> {
    txn.record_result(
        task,
        StepResult {
            players,
            ..StepResult::default()
        },
    )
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
    /// CR 701.14a: the two creatures as the fight began, while its one damage
    /// event settles.
    Fight {
        fighters: Box<[ObjectBefore; 2]>,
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
        /// CR 608.2h: how many each player was asked for, read once.
        counts: PlayerCounts,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        shown: Option<mtg_contracts::PickFate>,
    },
    /// One seeded word at a time, with the sampled membership held privately
    /// until each denoted player has a complete selection (CR 701.9b).
    Sample {
        remaining: Vec<PlayerId>,
        chosen: Vec<(PlayerId, ObjectId)>,
        counts: PlayerCounts,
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
