//! A suspended node names its location in the admitted instruction. Sequences
//! and iterations save their remaining work on the same stack as rule frames.
//! No snapshot supplies an executable node.
//!
//! A value choice binds a CR 205.3m creature type or CR 205.2a card type for
//! its child to read (CR 608.2d). A singleton optional effect is skipped when its chooser leaves
//! (CR 800.4a). When each player or each opponent may draw, collect choices
//! in APNAP order and show earlier answers to the next chooser. Then draw in
//! APNAP order, keeping card identities private. A later instruction can read
//! the players who actually drew (CR 101.4, 121.2c, 608.2e).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
mod attach;
mod divide;
mod each;
mod execution;
mod in_turn;
mod inspect;
mod mana;
mod queries;
mod transfer;
use mtg_contracts::kir::{
    ChoiceBy, ChoiceDomain, ChosenValue, Cond, CreatureType, Domain, ManaRequirement, PaidX,
    PaidXValue, Past, ResolutionCost, Resolved, StepDecision, ValueDomain, ValueKind,
};
mod evaluated;
pub(super) use evaluated::denoted_players_in_frame;
pub(in crate::engine) use queries::places_own_choice;
mod procedure;
use super::capacities::REPEAT_LIMIT;
use evaluated::StepProgress;
pub(in crate::engine) use evaluated::{KeptSteps, NamedStep, Taken, nothing_kept, result_zone};

/// One announced pick of an APNAP choice: the player it is for and the object.
type Pick = (PlayerId, ObjectId);

fn draw_accepted(count: &Quantity) -> bool {
    *count > Quantity::zero()
}

/// The host collects beats while advancing, after the answer was submitted.
fn optional_answered(
    txn: &mut RulesTxn,
    task: &Task,
    node: &Node,
    player: PlayerId,
    accepted: bool,
) -> Result<(), String> {
    if txn.table_events.is_some() {
        let source = txn.kernel_root()?.stack_id;
        // CR 402.3, 701.20e: even the existence of an answer can reveal
        // whether the private card matched.
        let mut private = matches!(node, Node::Optional { node, .. }
            if execution::offered_without_private_read(node));
        let mut ancestor = queries::node_at_path(txn, &[])?.0;
        for &index in task.path() {
            if let Node::Inspect { visibility, .. } = ancestor
                && !matches!(visibility, mtg_contracts::kir::InspectVisibility::Public)
            {
                private = true;
                break;
            }
            ancestor = ancestor
                .child(index)
                .ok_or("invalid kernel continuation address")?;
        }
        let answer = decision_context::answer_words(task, node, txn, accepted);
        if let Some(events) = &mut txn.table_events {
            events.push(publish::table_events::Beat::OptionalAnswered(
                player,
                accepted,
                source,
                answer,
                private.then_some(player),
            ));
        }
    }
    Ok(())
}

/// CR 101.4b: picks or answers already announced in an open APNAP choice.
pub(in crate::engine) struct PublicChoice<'a> {
    pub chooser: PlayerId,
    pub member: PlayerId,
    pub picks: &'a [Pick],
    /// None when the instruction acts on what was picked.
    pub fate: Option<mtg_contracts::PickFate>,
    pub answers: Vec<(PlayerId, bool)>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Binding {
    /// CR 608.2d: the players a binder names; an iteration binds one, a
    /// player choice binds every player it chose.
    Players(Vec<PlayerId>),
    Objects(Vec<ObjectId>),
    /// CR 701.20a, 701.20e: cards an inspection shows in place, and to whom.
    Inspected {
        cards: Vec<ObjectId>,
        shown_to: Shown,
    },
    /// CR 608.2d: a named value, not an object.
    Value(ChosenValue),
    /// CR 705.1-705.2: a coin flip's result, read as a number.
    Coin(CoinFlip),
    /// CR 706.2: the sampled face and the result after modifiers.
    Die {
        natural: u32,
        value: u32,
    },
    /// CR 701.38a: a finished vote's ballots, in voting order; `choice`
    /// indexes the vote's words. `record` names the vote's own entry in the
    /// public record, whose ballots these equal.
    Ballots {
        record: u64,
        ballots: Vec<(PlayerId, u32)>,
    },
    /// CR 107.3f: the X a payer chose as they started a resolution
    /// payment, never negative.
    Number(Quantity),
    /// CR 608.2d: a resolution division's chosen members, in offer order,
    /// each with its share of at least one.
    Shares(Vec<(ObjectId, Quantity)>),
}

/// CR 705.2: how a flipped coin came up and, for a called flip, the call
/// and whether the flipper won. The seeded sampler settles all three; the
/// call is sampled rather than asked, since a fair coin makes winning
/// independent of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::engine) struct CoinFlip {
    pub heads: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub call: Option<mtg_view::CoinFace>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub won: Option<bool>,
}

impl CoinFlip {
    /// The number the flip reads as: 1 for a won flip, or for heads when
    /// nobody called it; otherwise 0.
    fn reading(self) -> Quantity {
        Quantity::from(i64::from(self.won.unwrap_or(self.heads)))
    }

    /// CR 705.2: a called flip is won exactly when it lands on the call;
    /// an uncalled one has no winner (no CR 705.3 consumer yet).
    pub(in crate::engine) fn is_consistent(self) -> bool {
        let landed = if self.heads {
            mtg_view::CoinFace::Heads
        } else {
            mtg_view::CoinFace::Tails
        };
        self.won == self.call.map(|call| call == landed)
    }

    pub(in crate::engine) fn public(self) -> mtg_view::FlippedCoin {
        mtg_view::FlippedCoin {
            heads: self.heads,
            call: self.call,
            won: self.won,
        }
    }
}

/// CR 701.20a, 701.20e: who sees an inspection's cards while its body is
/// performed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(in crate::engine) enum Shown {
    /// Revealed to every player.
    All,
    /// Looked at by this player only.
    Only(PlayerId),
    /// CR 701.40a, 701.40e: bound without being shown to anyone.
    Nobody,
}

/// CR 608.2c-d: `filter` with each value an enclosing choice bound read as
/// the one type atom that value names ([`ChosenValue::atom`]), the same
/// reading a source-linked choice gets.
fn bound_values(task: &Task, filter: &Pred) -> Result<Pred, String> {
    fn bind(pred: &mut Pred, task: &Task) -> Result<(), String> {
        for atom in &mut pred.0 {
            match atom {
                Atom::ChosenValue { var, negated } => {
                    let Some(Binding::Value(value)) = task.bindings.get(var) else {
                        return Err("missing chosen value".into());
                    };
                    *atom = value.atom(*negated).ok_or("chosen colors read as a type")?;
                }
                Atom::AnyOf { alternatives } => {
                    for alternative in alternatives {
                        bind(alternative, task)?;
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }
    let mut pred = filter.clone();
    bind(&mut pred, task)?;
    Ok(pred)
}

/// CR 705.2, 706.2, 107.3f: the number a coin flip, die roll or payment's
/// chosen X an enclosing node bound to `id`.
pub(super) fn bound_number(task: &Task, id: u32) -> Result<Quantity, String> {
    match task.bindings.get(&id) {
        Some(Binding::Coin(flip)) => Ok(flip.reading()),
        Some(Binding::Die { value, .. }) => Ok(Quantity::from(i64::from(*value))),
        Some(Binding::Number(value)) => Ok(value.clone()),
        _ => Err("amount variable has no number binding".into()),
    }
}

/// CR 608.2d: the share the division bound to `id` gave `object`.
pub(super) fn bound_share(task: &Task, id: u32, object: ObjectId) -> Result<Quantity, String> {
    let Some(Binding::Shares(shares)) = task.bindings.get(&id) else {
        return Err("amount variable has no division binding".into());
    };
    shares
        .iter()
        .find(|(member, _)| *member == object)
        .map(|(_, share)| share.clone())
        .ok_or_else(|| "recipient has no divided share".into())
}

/// CR 608.2h: the one member a player filter bound to `id`.
pub(super) fn bound_player(task: &Task, id: u32) -> Result<PlayerId, String> {
    match task.bindings.get(&id) {
        Some(Binding::Players(players)) if players.len() == 1 => Ok(players[0]),
        _ => Err("history player variable has no member binding".into()),
    }
}

/// CR 701.38a: the votes cast for word `word` in the finished vote bound
/// to `id`.
pub(super) fn bound_votes(task: &Task, id: u32, word: u32) -> Result<Quantity, String> {
    let Some(Binding::Ballots { ballots, .. }) = task.bindings.get(&id) else {
        return Err("amount variable has no vote binding".into());
    };
    let count = ballots.iter().filter(|(_, choice)| *choice == word).count();
    Ok(Quantity::from(
        i64::try_from(count).map_err(|_| "vote tally limit")?,
    ))
}

/// CR 608.2c: "the rest" of a set is the set without the objects an
/// enclosing object choice picked, and a spell's "all other" set is the
/// set without the objects an earlier step recorded ("Create X tokens. ...
/// destroy all other creatures"). Removes each top-level `IsNot{BoundVar}`
/// and `IsNot{Past}` from `filter` and returns the objects they
/// exclude; an unperformed step excludes nothing.
fn pool_exclusions(
    txn: &RulesTxn,
    task: &Task,
    filter: &mut Pred,
) -> Result<Vec<ObjectId>, String> {
    let mut excluded = Vec::new();
    let mut pools = Vec::new();
    filter.0.retain(|atom| match atom {
        Atom::IsNot {
            object:
                pool @ (Ref::BoundVar { .. }
                | Ref::Past {
                    of: Past::Kept { .. },
                    ..
                }),
        } => {
            pools.push(*pool);
            false
        }
        _ => true,
    });
    for pool in pools {
        match pool {
            Ref::BoundVar { id } => {
                let Some(Binding::Objects(objects)) = task.bindings.get(&id) else {
                    return Err("missing excluded pool binding".into());
                };
                excluded.extend(objects.iter().copied());
            }
            pool => {
                let id = pool.kept_id().ok_or("invalid excluded pool")?;
                excluded.extend(txn.kept_incarnations(task, id)?);
            }
        }
    }
    Ok(excluded)
}

#[mtg_de::via_value]
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "stage", rename_all = "snake_case", deny_unknown_fields)]
enum Stage {
    #[default]
    Run,
    AwaitProcedure,
    /// CR 701.54, 701.62: the player measured as the action began.
    FinishPlayerAction {
        player: PlayerId,
        chosen: Option<ObjectId>,
    },
    FinishAction {
        binding: Box<ActionBinding>,
    },
    Complete {
        outcomes: Vec<InstructionOutcome>,
        first_batch: u64,
    },
    Step(StepProgress),
    /// CR 608.2c: a repeat between passes. Pass `iteration` of its body
    /// was just performed; `more` repeats are left when it is capped.
    Repeat {
        iteration: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        more: Option<u32>,
    },
    /// CR 701.44d, 701.50c: permanents acting one at a time. `done` have
    /// acted or begun to, and the rest wait.
    Order {
        remaining: Vec<ObjectId>,
        done: u32,
    },
    #[serde(untagged)]
    Ask(AskKind),
}

#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "stage", rename_all = "snake_case", deny_unknown_fields)]
enum AskKind {
    Optional {
        chooser: PlayerId,
    },
    /// CR 101.4, 121.2c: finish every optional draw choice, as the count
    /// each player chose, before performing any player's draws in APNAP
    /// order. A single "up to N" chooser asks here too (CR 107.1c).
    OptionalDraws {
        remaining: Vec<PlayerId>,
        choices: Vec<(PlayerId, Quantity)>,
    },
    /// CR 608.2d: name one value of the node's domain.
    Value {
        chooser: PlayerId,
    },
    /// CR 701.38a, 101.4b: the voters still to vote, in turn order from the
    /// starting player; ballots already cast are in vote `record`.
    Vote {
        remaining: Vec<PlayerId>,
        record: u64,
    },
    ObjectPayment {
        payer: PlayerId,
    },
    /// CR 101.4: the members still to choose, in APNAP order, and every object
    /// kept so far by the members before them, once (CR 101.4b).
    /// A `decider` answers for every member. For a yes or no of each member
    /// (CR 608.2d), `answers` holds earlier answers in APNAP order instead of picks.
    #[serde(rename = "choose_for_each")]
    Each {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        decider: Option<PlayerId>,
        remaining: Vec<PlayerId>,
        picks: Vec<(PlayerId, ObjectId)>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        answers: Vec<(PlayerId, bool)>,
    },
    #[serde(rename = "scalar_payment")]
    ScalarPayment {
        payer: PlayerId,
        amount: Quantity,
    },
    /// CR 608.2d: divide `total` among any number of the `candidates`,
    /// each chosen one receiving at least one. With `up_to` the chooser
    /// first names the total, from 0 to `total`.
    Divide {
        chooser: PlayerId,
        candidates: Vec<ObjectId>,
        total: Quantity,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        up_to: bool,
    },
    /// CR 106.4, 608.2d: the recipient names one of `colors` for the whole
    /// `amount`, or with `split` one for each mana.
    Mana {
        recipient: PlayerId,
        colors: Vec<Color>,
        amount: Quantity,
        split: bool,
    },
    /// CR 608.2d: any number of the live `candidates`, chosen together.
    #[serde(rename = "choose_players")]
    PickPlayers {
        chooser: PlayerId,
        candidates: Vec<PlayerId>,
        minimum: usize,
        maximum: usize,
    },
    #[serde(rename = "choose")]
    Pick {
        chooser: PlayerId,
        remaining: Vec<ObjectId>,
        minimum: usize,
        maximum: usize,
    },
    /// CR 700.3, 701.20e: one subset of a public reveal for a pile or of
    /// a private look. Ask once even when no privately seen card qualifies.
    #[serde(rename = "choose_inspected")]
    PickInspected {
        chooser: PlayerId,
        eligible: Vec<ObjectId>,
        minimum: usize,
        maximum: usize,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Task {
    pub(in crate::engine) resume: FrameLink,
    path: Vec<u32>,
    iterations: Vec<u32>,
    #[serde(deserialize_with = "read_bindings")]
    bindings: BTreeMap<u32, Binding>,
    stage: Stage,
}

// A tagged Frame buffers its payload before passing it to Task. Its map
// keys arrive as strings, so decode canonical numeric keys explicitly.
fn read_bindings<'de, D>(decoder: D) -> Result<BTreeMap<u32, Binding>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    BTreeMap::<String, Binding>::deserialize(decoder)?
        .into_iter()
        .map(|(key, value)| {
            let index = key.parse::<u32>().map_err(serde::de::Error::custom)?;
            if key != index.to_string() {
                return Err(serde::de::Error::custom(
                    "noncanonical kernel binding index",
                ));
            }
            Ok((index, value))
        })
        .collect()
}

impl Task {
    /// The one object whose controller or owner answers, directly or
    /// through a player loop. A bound player alone identifies no object.
    pub(crate) fn decision_object(&self, txn: &RulesTxn, player: &PlayerExpr) -> Option<ObjectId> {
        let player = if let PlayerExpr::Is {
            who: Ref::BoundVar { id },
        } = player
        {
            let mut ancestor = queries::node_at_path(txn, &[]).ok()?.0;
            let mut domain = None;
            for &index in self.path() {
                if let Node::ForEach {
                    var,
                    over: Domain::Players { players },
                    ..
                } = ancestor
                    && var == id
                {
                    domain = Some(players);
                }
                ancestor = ancestor.child(index)?;
            }
            domain?
        } else {
            player
        };
        let (PlayerExpr::ControllerOf { object } | PlayerExpr::OwnerOf { object }) = player else {
            return None;
        };
        self.named_object(txn, object)
    }

    /// CR 400.7, 608.2b: the exact object `object` names as its step is
    /// performed. Its identity still requires viewer permission.
    pub(in crate::engine) fn named_object(&self, txn: &RulesTxn, object: &Ref) -> Option<ObjectId> {
        match txn.evaluated_object(self, object).ok()? {
            Resolved::Present(id) => Some(id),
            Resolved::Absent(_) => None,
        }
    }

    /// CR 701.20a, 701.20e: the one card the inspection bound to `var`
    /// shows. Its identity still requires viewer permission.
    pub(in crate::engine) fn sole_inspected(&self, var: u32) -> Option<ObjectId> {
        match self.bindings.get(&var)? {
            Binding::Inspected { cards, .. } if cards.len() == 1 => cards.first().copied(),
            _ => None,
        }
    }

    /// CR 118.3, 118.12: whether the task waits for its payer's payment.
    pub(in crate::engine) fn asks_payment(&self) -> bool {
        matches!(
            self.stage,
            Stage::Ask(AskKind::ScalarPayment { .. } | AskKind::ObjectPayment { .. })
        )
    }

    pub(in crate::engine) fn scalar_payment(&self) -> Option<&Quantity> {
        match &self.stage {
            Stage::Ask(AskKind::ScalarPayment { amount, .. }) => Some(amount),
            _ => None,
        }
    }

    /// CR 701.44c, 701.50b: the permanent performing this action, as last
    /// known once it has left. `None` when its target slot holds no legal
    /// object (CR 608.2b): nothing is performed.
    fn participant(&self, txn: &RulesTxn) -> Result<Option<ActionBinding>, String> {
        let (
            Node::Perform {
                participant: object,
                action,
                ..
            },
            _,
        ) = txn.node_at(self)?
        else {
            return Err("missing keyword action node".into());
        };
        let frame = txn.kernel_root()?;
        let entry = txn.entry(frame.stack_id)?;
        let participant = match object {
            Ref::Source => txn.source_facts(entry)?,
            Ref::EventObject { role } => entry
                .kind
                .event_binding()?
                .measured_object(txn, *role)?
                .ok_or("missing action participant")?,
            Ref::Target { slot } => {
                let Resolved::Present(target) = txn.evaluated_object(self, object)? else {
                    return Ok(None);
                };
                if txn
                    .current(target)
                    .is_ok_and(|current| current.id == target && current.present_on_battlefield())
                {
                    txn.object_before(target)?
                } else {
                    txn.kernel_target_facts(frame, *slot)?
                        .object()
                        .ok_or("missing last-known action participant")?
                        .clone()
                }
            }
            // CR 701.44c, 701.50b: one of several acting in turn.
            Ref::BoundVar { id } => match self.bindings.get(id) {
                Some(Binding::Objects(bound)) if let [member] = bound[..] => {
                    in_turn::member_facts(txn, member)?
                }
                _ => return Err("missing action participant".into()),
            },
            _ => return Err("unsupported action participant".into()),
        };
        if participant.zone != Zone::Battlefield {
            return Err("keyword action requires battlefield facts".into());
        }
        Ok(Some(ActionBinding {
            origin: txn.step_instance(self)?,
            action: *action,
            role: *object,
            participant,
        }))
    }

    /// CR 701.54a, 701.62a: the player a player action measures as it
    /// begins: the stack controller, or the controller of the one announced
    /// target (current or last known) a manifest dread names. `None` when
    /// that target has no such fact or the node is an object action.
    pub(in crate::engine) fn acting_player(
        &self,
        txn: &RulesTxn,
    ) -> Result<Option<PlayerId>, String> {
        use mtg_contracts::kir::KeywordAction;
        let (
            Node::Perform {
                participant,
                action,
                ..
            },
            _,
        ) = txn.node_at(self)?
        else {
            return Err("missing keyword action node".into());
        };
        Ok(match (participant, action) {
            (Ref::Controller { .. }, KeywordAction::Tempt | KeywordAction::ManifestDread) => {
                Some(txn.entry(txn.kernel_root()?.stack_id)?.controller)
            }
            (target @ Ref::Target { .. }, KeywordAction::ManifestDread) => {
                match txn.control_players(
                    self,
                    &mtg_contracts::kir::PlayerExpr::ControllerOf { object: *target },
                )?[..]
                {
                    [player] => Some(player),
                    _ => None,
                }
            }
            _ => None,
        })
    }

    /// The player saved on the suspended completion of the player action
    /// at this task's path; a descendant may have iterated further.
    pub(in crate::engine) fn saved_player_action(&self, txn: &RulesTxn) -> Option<PlayerId> {
        txn.state.rules.frames.iter().find_map(|frame| match frame {
            Frame::Kernel { task }
                if task.path == self.path && self.iterations.starts_with(&task.iterations) =>
            {
                match task.stage {
                    Stage::FinishPlayerAction { player, .. } => Some(player),
                    _ => None,
                }
            }
            _ => None,
        })
    }

    pub(in crate::engine) fn pending_action(&self) -> Option<&ActionBinding> {
        match &self.stage {
            Stage::FinishAction { binding } => Some(binding),
            _ => None,
        }
    }

    pub(in crate::engine) fn completion(&self, txn: &RulesTxn) -> Result<CompletedAction, String> {
        if let Stage::FinishPlayerAction { player, chosen } = self.stage {
            let (Node::Perform { action, .. }, _) = txn.node_at(self)? else {
                return Err("missing player action".into());
            };
            // CR 701.62a: only a temptation names a chosen object.
            if self.acting_player(txn)? != Some(player)
                || chosen.is_some() && !action.chooses_object()
            {
                return Err("missing player action".into());
            }
            return Ok(CompletedAction::Player {
                origin: txn.step_instance(self)?,
                player,
                action: *action,
                chosen,
            });
        }
        let binding = self
            .pending_action()
            .ok_or("missing pending keyword action")?;
        let placements = txn
            .state
            .rules
            .history
            .records
            .iter()
            .filter_map(|record| match (&record.id, &record.fact) {
                (
                    history_query::HistoryId::Actual(id),
                    history_query::HistoryFact::CountersPlaced {
                        action: Some(parent),
                        ..
                    },
                ) if parent.as_ref() == binding => Some(id.clone()),
                _ => None,
            })
            .collect();
        Ok(CompletedAction::Object {
            binding: binding.clone(),
            placements,
        })
    }

    /// The suspended parent proves the exact action and actor of this child.
    pub(in crate::engine) fn action_parent<'a>(
        &self,
        txn: &'a RulesTxn,
    ) -> Result<Option<&'a ActionBinding>, String> {
        let mut parent = self.clone();
        parent.path.clear();
        for &index in &self.path {
            if let (Node::Perform { actor, .. }, _) = txn.node_at(&parent)? {
                let origin = txn.step_instance(&parent)?;
                let binding = txn
                    .state
                    .rules
                    .frames
                    .iter()
                    .find_map(|frame| match frame {
                        Frame::Kernel { task } => {
                            task.pending_action().filter(|b| b.origin == origin)
                        }
                        _ => None,
                    })
                    .ok_or("missing suspended keyword action")?;
                if bound_player(self, *actor)? != binding.participant.controller {
                    return Err("keyword action actor mismatch".into());
                }
                return Ok(Some(binding));
            }
            parent.path.push(index);
        }
        Ok(None)
    }

    pub(in crate::engine) fn placement_action(&self) -> Option<&ActionBinding> {
        if let Stage::Step(StepProgress::Counters { action, .. }) = &self.stage {
            action.as_deref()
        } else {
            None
        }
    }

    /// The node address this task performs in its root instruction
    /// (`Node::at`); a durable result records it as its origin.
    pub(in crate::engine) fn path(&self) -> &[u32] {
        &self.path
    }

    /// CR 107.3f: this task with `var` bound to the X its payer chose.
    pub(in crate::engine) fn with_number(&self, var: u32, value: Quantity) -> Result<Self, String> {
        let mut task = self.clone();
        if value.is_negative() || task.bindings.insert(var, Binding::Number(value)).is_some() {
            return Err("invalid kernel number binding".into());
        }
        Ok(task)
    }

    pub(in crate::engine) fn with_player(
        &self,
        var: u32,
        player: PlayerId,
    ) -> Result<Self, String> {
        let mut task = self.clone();
        if task
            .bindings
            .insert(var, Binding::Players(vec![player]))
            .is_some()
        {
            return Err("kernel player binding already in scope".into());
        }
        Ok(task)
    }

    fn object_pick(&self) -> Option<(PlayerId, &[ObjectId], usize, usize)> {
        match &self.stage {
            Stage::Ask(AskKind::Pick {
                chooser,
                remaining,
                minimum,
                maximum,
            }) => Some((*chooser, remaining, *minimum, *maximum)),
            _ => None,
        }
    }

    /// CR 118.12: the next instruction, only if it follows this step not being accepted.
    pub(in crate::engine) fn on_decline<'a>(&self, txn: &'a RulesTxn) -> Option<&'a Node> {
        let frame = txn.kernel_root().ok()?;
        let program = txn.program_for(txn.entry(frame.stack_id).ok()?).ok()?;
        let Instruction::Kernel { node, .. } = program.instructions.get(frame.cursor as usize)?;
        let id = node.kept_at(self.path())?;
        let next = match self.path().split_last() {
            None => {
                let Instruction::Kernel { node, .. } =
                    program.instructions.get(frame.cursor as usize + 1)?;
                node
            }
            Some((&index, parent)) => {
                let Node::Seq(steps) = node.at(parent)? else {
                    return None;
                };
                steps.get(index as usize + 1)?
            }
        };
        let Node::If {
            condition: Cond::Not { condition },
            then,
            otherwise: None,
        } = next.unnamed()
        else {
            return None;
        };
        let accepted = Cond::Past {
            of: Past::Kept { id },
            is: StepDecision::Accepted,
        };
        (**condition == accepted).then_some(then.as_ref())
    }

    /// CR 608.2c: the nearest enclosing pass, only when its total is known.
    pub(in crate::engine) fn repeat_progress(&self, txn: &RulesTxn) -> Option<DecisionProgress> {
        if self.asks_payment() {
            return None;
        }
        // A fixed repetition is a run of complete, identical instructions.
        // Walk outwards so an inner run wins over a surrounding Repeat and
        // an inner Repeat (even one with unknown total) hides an outer run.
        let mut path = self.path();
        while let Some((&index, parent)) = path.split_last() {
            path = parent;
            match queries::node_at_path(txn, parent).ok()?.0 {
                Node::Seq(children) => {
                    let (before, rest) = children.split_at_checked(index as usize)?;
                    let (current, after) = rest.split_first()?;
                    let same = |step: &&Node| step.unnamed() == current.unnamed();
                    let chosen = before.iter().rev().take_while(same).count();
                    let remaining = after.iter().take_while(same).count();
                    if chosen + remaining > 0 {
                        return Some(DecisionProgress {
                            chosen: chosen.try_into().ok()?,
                            total: (chosen + 1 + remaining).try_into().ok()?,
                        });
                    }
                }
                Node::Repeat { .. } => break,
                _ => {}
            }
        }
        if self.iterations.is_empty() {
            return None;
        }
        let mut resume = self.resume;
        for _ in 0..txn.state.rules.frames.len() {
            let Frame::Kernel { task } = txn.saved_frame(resume).ok()? else {
                return None;
            };
            if let Stage::Repeat { iteration, more } = task.stage {
                let Node::Repeat {
                    again: Cond::All { conditions },
                    ..
                } = txn.node_at(task).ok()?.0
                else {
                    return None;
                };
                let total = iteration.checked_add(1)?.checked_add(more?)?;
                return (conditions.is_empty() && total > 1).then_some(DecisionProgress {
                    chosen: iteration,
                    total,
                });
            }
            resume = task.resume;
        }
        None
    }
    pub(in crate::engine) fn private_library_prefix(&self) -> Option<(PlayerId, &[ObjectId])> {
        match &self.stage {
            Stage::Step(StepProgress::PartitionCaptured { captured }) => {
                Some((captured.chooser, &captured.pool))
            }
            _ => None,
        }
    }
    fn search_progress(&self) -> Option<&evaluated::SearchProgress> {
        match &self.stage {
            Stage::Step(StepProgress::Search { search: progress }) => Some(progress),
            _ => None,
        }
    }
    pub(in crate::engine) fn has_public_object_choice(&self) -> bool {
        self.object_pick().is_some()
    }
    pub(in crate::engine) fn has_each_choice(&self) -> bool {
        matches!(self.stage, Stage::Ask(AskKind::Each { .. }))
    }
    pub(in crate::engine) fn has_library_choice(&self) -> bool {
        self.private_library_prefix().is_some() || self.search_progress().is_some()
    }
    pub(in crate::engine) fn publicly_reveals(&self, object: ObjectId) -> bool {
        self.inspection_shows(object, Shown::All)
    }
    /// CR 701.20a, 701.20e: whether an inspection whose body is being
    /// performed shows `object` as `shown`.
    pub(in crate::engine) fn inspection_shows(&self, object: ObjectId, shown: Shown) -> bool {
        self.bindings.values().any(|binding| {
            matches!(binding, Binding::Inspected { cards, shown_to }
                if *shown_to == shown && cards.contains(&object))
        })
    }
    /// CR 406.3, 701.20a, 701.20e: the players an inspection whose body is
    /// being performed shows `object` to.
    pub(in crate::engine) fn inspection_lookers(&self, object: ObjectId) -> FaceDownExile {
        let mut lookers = FaceDownExile::default();
        for binding in self.bindings.values() {
            match binding {
                Binding::Inspected { cards, shown_to } if cards.contains(&object) => match shown_to
                {
                    Shown::All => lookers = FaceDownExile::everyone(),
                    Shown::Only(player) => lookers.allow(*player),
                    Shown::Nobody => {}
                },
                _ => {}
            }
        }
        lookers
    }
    /// CR 701.20a, 701.20e: whether some cards are revealed, or looked at
    /// by `viewer` alone, while the inspection's body is performed.
    pub(in crate::engine) fn inspected_by(&self, viewer: PlayerId) -> bool {
        self.bindings.values().any(|binding| {
            matches!(binding, Binding::Inspected { shown_to, .. }
                if *shown_to == Shown::All || *shown_to == Shown::Only(viewer))
        })
    }
    pub(in crate::engine) fn public_choice(&self, node: &Node) -> Option<PublicChoice<'_>> {
        let (decider, remaining, picks, fate, answers) = match &self.stage {
            Stage::Step(StepProgress::Collect {
                remaining,
                chosen,
                shown: Some(fate),
                ..
            }) => (None, remaining, chosen.as_slice(), Some(*fate), vec![]),
            Stage::Ask(AskKind::Each {
                decider,
                remaining,
                picks,
                answers,
                ..
            }) => (
                *decider,
                remaining,
                picks.as_slice(),
                node.keeps_chosen().then_some(mtg_contracts::PickFate::Kept),
                answers.clone(),
            ),
            Stage::Ask(AskKind::OptionalDraws { remaining, choices }) => (
                None,
                remaining,
                &[][..],
                None,
                choices
                    .iter()
                    .map(|(p, n)| (*p, draw_accepted(n)))
                    .collect(),
            ),
            _ => return None,
        };
        let member = *remaining.first()?;
        Some(PublicChoice {
            chooser: decider.unwrap_or(member),
            member,
            picks,
            fate,
            answers,
        })
    }

    pub(in crate::engine) fn random_stream(&self) -> Option<u64> {
        match &self.stage {
            Stage::Step(
                StepProgress::Sample {
                    sampling: Some(progress),
                    ..
                }
                | StepProgress::RandomChoice {
                    sampling: progress, ..
                },
            ) => Some(progress.stream),
            _ => None,
        }
    }

    fn child(&self, index: u32) -> Self {
        let mut path = self.path.clone();
        path.push(index);
        Self {
            path,
            iterations: self.iterations.clone(),
            bindings: self.bindings.clone(),
            resume: self.resume,
            stage: Stage::Run,
        }
    }

    pub(in crate::engine) fn candidate(&self, node: &Node) -> Option<ObjectId> {
        // When every option acts on the same bound object, identify
        // that recipient even after restoring the pending decision.
        if let (
            Stage::Ask(AskKind::Value { .. }),
            Node::Choose {
                domain: ChoiceDomain::Instructions { options },
                ..
            },
        ) = (&self.stage, node)
        {
            let recipient = |option: &Node| match option.verb()? {
                Verb::RemoveCounters {
                    from: SetExpr::One { object },
                    ..
                } => Some(*object),
                verb => match verb.sole_counter_part()?.on {
                    SetExpr::One { object } => Some(object),
                    _ => None,
                },
            };
            let object @ Ref::BoundVar { id } = recipient(options.first()?)? else {
                return None;
            };
            let Binding::Objects(objects) = self.bindings.get(&id)? else {
                return None;
            };
            let [current] = objects.as_slice() else {
                return None;
            };
            return options
                .iter()
                .all(|option| recipient(option) == Some(object))
                .then_some(*current);
        }
        None
    }

    fn chooser(&self) -> Option<PlayerId> {
        match self.stage {
            Stage::Step(StepProgress::Search {
                search: ref progress,
            }) => Some(progress.chooser),
            Stage::Step(StepProgress::PartitionCaptured { ref captured }) => Some(captured.chooser),
            Stage::Step(StepProgress::Collect { ref remaining, .. }) => remaining.first().copied(),
            Stage::Step(StepProgress::Plays { ref play }) => Some(play.chooser),
            Stage::Step(StepProgress::Moves { controller, .. }) => controller,
            Stage::Run
            | Stage::FinishAction { .. }
            | Stage::FinishPlayerAction { .. }
            | Stage::AwaitProcedure
            | Stage::Complete { .. }
            | Stage::Step(_)
            | Stage::Repeat { .. }
            // Worked out each time, from the members left (`in_turn`).
            | Stage::Order { .. } => None,
            Stage::Ask(AskKind::Optional { chooser })
            | Stage::Ask(AskKind::Value { chooser })
            | Stage::Ask(AskKind::Pick { chooser, .. })
            | Stage::Ask(AskKind::PickInspected { chooser, .. })
            | Stage::Ask(AskKind::PickPlayers { chooser, .. })
            | Stage::Ask(AskKind::Divide { chooser, .. })
            | Stage::Ask(AskKind::Mana {
                recipient: chooser, ..
            }) => Some(chooser),
            Stage::Ask(AskKind::OptionalDraws { ref remaining, .. })
            | Stage::Ask(AskKind::Vote { ref remaining, .. }) => remaining.first().copied(),
            Stage::Ask(AskKind::Each {
                decider,
                ref remaining,
                ..
            }) => decider.or(remaining.first().copied()),
            Stage::Ask(AskKind::ScalarPayment { payer, .. })
            | Stage::Ask(AskKind::ObjectPayment { payer }) => Some(payer),
        }
    }
}

impl RulesTxn {
    /// CR 608.2d: a player chooses among the options it is possible to
    /// perform; each option is a checked verb, judged by
    /// the same feasibility as an optional instruction.
    #[inline]
    fn possible_options(&self, task: &Task, options: &[Node]) -> Result<Vec<u8>, String> {
        possible_options(self, task, options)
    }

    /// CR 700.3d: the cards this option puts in hand, even for an empty pile.
    #[inline]
    pub(in crate::engine) fn instruction_option_objects(&self, index: u8) -> Option<Vec<ObjectId>> {
        instruction_option_objects(self, index)
    }

    /// The pending instruction choice's option, named by its verb; options
    /// sharing a verb also name the operands that tell them apart ("Move:
    /// owner library top").
    #[inline]
    pub(in crate::engine) fn instruction_option_label(&self, index: u8) -> Option<String> {
        instruction_option_label(self, index)
    }
}

fn possible_options(txn: &RulesTxn, task: &Task, options: &[Node]) -> Result<Vec<u8>, String> {
    let mut possible = Vec::new();
    for (index, option) in options.iter().enumerate() {
        if txn.performable(task, option)? {
            possible.push(u8::try_from(index).map_err(|_| "too many options")?);
        }
    }
    Ok(possible)
}
fn instruction_option_objects(txn: &RulesTxn, index: u8) -> Option<Vec<ObjectId>> {
    let Frame::Kernel { task } = &txn.state.rules.frame else {
        return None;
    };
    let (node, _) = txn.node_at(task).ok()?;
    node.pile_pair()?;
    let Node::Choose {
        domain: ChoiceDomain::Instructions { options },
        ..
    } = node
    else {
        return None;
    };
    let Node::Seq(steps) = options.get(usize::from(index))? else {
        return None;
    };
    let Verb::Move { what, .. } = steps.first()?.verb()? else {
        return None;
    };
    txn.control_objects(task, what).ok()
}

fn instruction_option_label(txn: &RulesTxn, index: u8) -> Option<String> {
    let Frame::Kernel { task } = &txn.state.rules.frame else {
        return None;
    };
    let (Node::Choose { domain, .. }, _) = txn.node_at(task).ok()? else {
        return None;
    };
    let options = match domain {
        ChoiceDomain::Instructions { options } => options,
        // CR 701.38b: a vote's option is its printed word.
        ChoiceDomain::Words { words } => return words.get(usize::from(index)).cloned(),
        _ => return None,
    };
    let option = options.get(usize::from(index))?.verb();
    if let Some(verb @ Verb::Continuous(_)) = option {
        return match txn.nested_continuous_kind(task, verb).ok()?? {
            ResolvedEffectKind::Continuous { changes, .. } => {
                let viewer = txn.entry(txn.kernel_root().ok()?.stack_id).ok()?.controller;
                crate::engine::effects::display::option_text(viewer, &changes)
            }
            _ => None,
        };
    }
    if let Some(Verb::Move { to, .. }) = option {
        match to {
            mtg_contracts::kir::Destination::OwnerLibraryTop => return Some("Top".into()),
            mtg_contracts::kir::Destination::OwnerLibraryBottom => return Some("Bottom".into()),
            mtg_contracts::kir::Destination::OwnerLibraryNth { depth } => {
                return Some(crate::engine::effects::display::from_top(*depth));
            }
            _ => {}
        }
    }
    let values = options
        .iter()
        .map(|option| serde_json::to_value(option.verb()?).ok())
        .collect::<Option<Vec<_>>>()?;
    let value = values.get(usize::from(index))?;
    let verb = value.get("verb")?;
    let mut name = verb.as_str()?.replace('_', " ");
    if let Some(first) = name.get_mut(0..1) {
        first.make_ascii_uppercase();
    }
    let shared = values
        .iter()
        .filter(|other| other.get("verb") == Some(verb))
        .count()
        > 1;
    if shared {
        let operands: Vec<String> = value
            .as_object()?
            .iter()
            .filter(|(field, operand)| {
                *field != "verb"
                    && values
                        .iter()
                        .any(|other| other.get(*field) != Some(*operand))
            })
            .map(|(_, operand)| operand_words(operand))
            .collect();
        if !operands.is_empty() {
            name = format!("{name}: {}", operands.join(", "));
        }
    }
    Some(name)
}

/// The scalar leaves of a verb operand, as words.
fn operand_words(value: &serde_json::Value) -> String {
    match value {
        serde_json::Value::String(text) => text.replace('_', " "),
        serde_json::Value::Array(items) => items
            .iter()
            .map(operand_words)
            .collect::<Vec<_>>()
            .join(" "),
        serde_json::Value::Object(fields) => fields
            .values()
            .map(operand_words)
            .collect::<Vec<_>>()
            .join(" "),
        other => other.to_string(),
    }
}

/// CR 701.54a: the players whose tempting action, begun by the resolving
/// stack object, is not done.
pub(in crate::engine) fn unfinished_temptations(
    txn: &RulesTxn,
) -> Result<BTreeSet<PlayerId>, String> {
    use mtg_contracts::kir::KeywordAction;
    let rules = &txn.state.rules;
    let mut players = BTreeSet::new();
    for frame in rules.all_frames() {
        if let Frame::Kernel { task } = frame
            && let Stage::FinishPlayerAction { player, .. } = task.stage
            && let (Node::Perform { action, .. }, _) = txn.node_at(task)?
            && *action == KeywordAction::Tempt
        {
            players.insert(player);
        }
    }
    Ok(players)
}
