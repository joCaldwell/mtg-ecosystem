//! A suspended node names its location in the admitted instruction. Sequences
//! and iterations save their remaining work on the same stack as rule frames.
//! No snapshot supplies an executable node.
//!
//! A value choice binds a CR 205.3m creature type or CR 205.2a card type for
//! its child to read (CR 608.2d). The controller names a substitute for a departed
//! decision maker (CR 800.4g). When each player or each opponent may draw, collect choices
//! in APNAP order and show earlier answers to the next chooser. Then draw in
//! APNAP order, keeping card identities private. A later instruction can read
//! the players who actually drew (CR 101.4, 121.2c, 608.2e).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
mod answers;
mod attach;
mod choosing;
mod divide;
mod execution;
mod finding;
mod in_turn;
mod inspect;
mod mana;
mod queries;
mod transfer;
use mtg_contracts::kir::{
    ChoiceBy, ChoiceDomain, Cond, Domain, MarkChange, MarkHolder, Past, PickedValue, Resolved,
    StepDecision, ValueDomain,
};
mod evaluated;
pub(in crate::engine) use answers::{Asked, ChoiceAnswer, Picked};
pub(in crate::engine) use evaluated::{denoted_players_in_frame, measured_object};
pub(in crate::engine) use execution::Paid;
pub(in crate::engine) use queries::places_own_choice;
mod procedure;
use super::capacities::REPEAT_LIMIT;
use evaluated::StepProgress;
pub(in crate::engine) use evaluated::{
    KeptSteps, NamedStep, Taken, kept_members, nothing_kept, result_zone,
};

/// One announced pick of an APNAP choice: the player it is for and the object.
type Pick = (PlayerId, ObjectId);

fn draw_accepted(count: &Quantity) -> bool {
    *count > Quantity::zero()
}

/// The host collects beats while advancing, after the answer was submitted.
/// `number` is the one the player chose, if they were asked for one.
pub(in crate::engine) fn optional_answered(
    txn: &mut RulesTxn,
    task: &Task,
    node: &Node,
    player: PlayerId,
    accepted: bool,
    number: Option<&Quantity>,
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
        let answer = decision_context::answer_words(task, node, txn, accepted, number);
        if let Some(events) = &mut txn.table_events {
            events.push(publish::table_events::Beat::OptionalAnswered(
                player,
                accepted,
                source,
                (answer, number.cloned()),
                private.then_some(player),
            ));
        }
    }
    Ok(())
}

/// Whom the answer a choice waits for is about, and the vote it is cast in.
#[derive(Clone, Copy)]
pub(in crate::engine) struct Asking {
    pub for_: PlayerId,
    pub vote: Option<u64>,
}

/// CR 101.4b: picks or answers already announced in an open APNAP choice.
pub(in crate::engine) struct PublicChoice {
    pub chooser: PlayerId,
    pub member: PlayerId,
    pub picks: Vec<Pick>,
    /// None when the instruction acts on what was picked.
    pub fate: Option<mtg_contracts::PickFate>,
    pub answers: Vec<(PlayerId, bool)>,
    /// The values named so far; none of a secret choice.
    pub named: Vec<RevealedChoice>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Binding {
    /// CR 608.2f: an iteration's player.
    Players(Vec<PlayerId>),
    /// CR 608.2h: an iteration's object, or a counted pool.
    Objects(Vec<ObjectId>),
    /// CR 608.2d: a choice's answers, in the order asked. `vote` names a
    /// vote's own entry in the public record, whose ballots these equal.
    Answers {
        answers: Vec<ChoiceAnswer>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        vote: Option<u64>,
    },
    /// CR 701.20a, 701.20e: cards an inspection shows in place, and to whom.
    Inspected {
        cards: Vec<ObjectId>,
        shown_to: Shown,
        /// CR 701.23a: a search shows them, in no order anyone may know.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        searched: bool,
    },
    /// CR 705.1-705.2: a coin flip's result, read as a number.
    Coin(CoinFlip),
    /// CR 706.2: the sampled face and the result after modifiers.
    Die { natural: u32, value: u32 },
    /// CR 107.3f: the X a payer chose as they started a resolution
    /// payment, never negative.
    Number(Quantity),
    /// CR 608.2d: a resolution division's chosen members, in offer order,
    /// each with its share of at least one.
    Shares(Vec<(Candidate<Rules>, Quantity)>),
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
    /// CR 701.23a: each looked at by its owner only, as players search their
    /// own libraries at once.
    Own,
    /// CR 701.40a, 701.40e: bound without being shown to anyone.
    Nobody,
}

impl Shown {
    /// Whether `viewer` sees a card `owner` owns.
    pub(in crate::engine) fn to(self, viewer: PlayerId, owner: PlayerId) -> bool {
        match self {
            Self::All => true,
            Self::Only(player) => player == viewer,
            Self::Own => owner == viewer,
            Self::Nobody => false,
        }
    }
}

/// CR 608.2d: the kind of counter an enclosing choice named.
pub(in crate::engine) fn chosen_kind(
    task: &Task,
    of: &Ref,
) -> Result<mtg_contracts::kir::CounterKind, String> {
    match bound_answer(task, of)? {
        PickedValue::CounterKind { counter } => Ok(counter),
        _ => Err("unbound counter kind".into()),
    }
}

/// The value an enclosing choice gave for `of`; an error for one it should
/// have given and didn't.
pub(in crate::engine) fn bound_answer(task: &Task, of: &Ref) -> Result<PickedValue, String> {
    task.answer(of)
        .cloned()
        .ok_or_else(|| "missing chosen value".into())
}

/// CR 705.2, 706.2: the number a coin flip or die roll an enclosing node
/// bound to `id`.
pub(in crate::engine) fn bound_number(task: &Task, id: u32) -> Result<Quantity, String> {
    match task.bindings.get(&id) {
        Some(Binding::Coin(flip)) => Ok(flip.reading()),
        Some(Binding::Die { value, .. }) => Ok(Quantity::from(i64::from(*value))),
        _ => Err("amount variable has no number binding".into()),
    }
}

/// CR 608.2d: the share the division bound to `id` gave `member`.
pub(in crate::engine) fn bound_share(
    task: &Task,
    id: u32,
    member: &Candidate<Rules>,
) -> Result<Quantity, String> {
    shared(task, id, member)?.ok_or_else(|| "recipient has no divided share".into())
}

/// The same, where a member can have been left out.
pub(in crate::engine) fn shared(
    task: &Task,
    id: u32,
    member: &Candidate<Rules>,
) -> Result<Option<Quantity>, String> {
    let Some(Binding::Shares(shares)) = task.bindings.get(&id) else {
        return Err("amount variable has no division binding".into());
    };
    let share = shares.iter().find(|(shared, _)| shared == member);
    Ok(share.map(|(_, share)| share.clone()))
}

/// CR 608.2h: the one member a player filter bound to `id`.
pub(in crate::engine) fn bound_player(task: &Task, id: u32) -> Result<PlayerId, String> {
    match task.players(id).as_deref() {
        Some([player]) => Ok(*player),
        _ => Err("history player variable has no member binding".into()),
    }
}

/// CR 701.38a: the votes cast for word `word` in the finished vote bound
/// to `id`.
pub(in crate::engine) fn bound_votes(task: &Task, id: u32, word: u32) -> Result<Quantity, String> {
    let count = task
        .votes(id, word)
        .ok_or("amount variable has no vote binding")?;
    Ok(Quantity::from(
        i64::try_from(count).map_err(|_| "vote tally limit")?,
    ))
}

/// CR 608.2c: the objects `reference` names in what the steps around `task`
/// chose or did: a choice's picks, or the objects an earlier step recorded
/// with the ones they became. An unperformed step names none; `None` for any
/// other reference.
pub(in crate::engine) fn chosen_or_kept(
    txn: &RulesTxn,
    task: &Task,
    reference: &Ref,
) -> Result<Option<Vec<ObjectId>>, String> {
    if let Ref::BoundVar { id } = reference {
        let objects = task.objects(*id).ok_or("missing object binding")?;
        return Ok(Some(objects.into_owned()));
    }
    (reference.kept_id())
        .map(|id| txn.kept_incarnations(task, id))
        .transpose()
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
    Route {
        chooser: PlayerId,
    },
    Optional {
        chooser: PlayerId,
    },
    /// CR 101.4, 107.1c, 121.2c: "may draw up to N": every count is chosen
    /// before any player draws, in APNAP order.
    OptionalDraws {
        remaining: Vec<PlayerId>,
        choices: Vec<(PlayerId, Quantity)>,
    },
    /// CR 608.2d, 101.4: everyone the choice asks, in order, those still to
    /// answer, and the answers so far (CR 101.4b). `vote` names a vote's own
    /// entry in the public record (CR 701.38a).
    Choosing {
        asked: Vec<Asked>,
        remaining: Vec<Asked>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        answers: Vec<ChoiceAnswer>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        vote: Option<u64>,
        /// CR 800.4g: the next one to answer has left, and the controller is
        /// naming who does instead.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        naming: bool,
    },
    /// CR 608.2d: divide `total` among any number of the `candidates`,
    /// each chosen one receiving at least one. With `up_to` the chooser
    /// first names the total, from 0 to `total`.
    Divide {
        chooser: PlayerId,
        candidates: Vec<Candidate<Rules>>,
        total: Quantity,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        up_to: bool,
    },
    /// CR 106.4, 608.2d: what the recipient is asked about the mana.
    Mana {
        recipient: PlayerId,
        question: crate::query::mana_made::ManaQuestion,
    },
    #[serde(rename = "choose")]
    Pick {
        chooser: PlayerId,
        remaining: Vec<ObjectId>,
        minimum: usize,
        maximum: usize,
        /// CR 608.2h, 701.23a: computed counts before applying the
        /// limits of the search zone and the public cards in it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        search: Option<finding::SearchCounts>,
        /// Cards found so far that must fit together, asked one at a time.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        picked: Vec<ObjectId>,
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
                    over: Domain::Players { players, .. },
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
            Ref::Target { slot, member } => {
                let Resolved::Present(target) = txn.evaluated_object(self, object)? else {
                    return Ok(None);
                };
                if txn
                    .current(target)
                    .is_ok_and(|current| current.id == target && current.present_on_battlefield())
                {
                    txn.object_before(target)?
                } else {
                    txn.kernel_target_facts(frame, TargetUse::of(slot, member))?
                        .object()
                        .ok_or("missing last-known action participant")?
                        .clone()
                }
            }
            // CR 701.44c, 701.50b: one of several acting in turn.
            Ref::BoundVar { id } => match self.objects(*id).as_deref() {
                Some(&[member]) => in_turn::member_facts(txn, member)?,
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
        use mtg_contracts::kir::EventAct;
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
            (Ref::Controller { .. }, EventAct::Tempts | EventAct::ManifestsDread) => {
                Some(txn.entry(txn.kernel_root()?.stack_id)?.controller)
            }
            (who, EventAct::WinsClash) => {
                match txn
                    .control_players(self, &mtg_contracts::kir::PlayerExpr::Is { who: *who })?[..]
                {
                    [player] => Some(player),
                    _ => None,
                }
            }
            (target @ Ref::Target { .. }, EventAct::ManifestsDread) => {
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
                    history_query::HistoryFact::CountersChanged {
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
                ..
            }) => Some((*chooser, remaining, *minimum, *maximum)),
            _ => None,
        }
    }

    /// CR 118.12: the next instruction if it depends on this exact answer.
    pub(in crate::engine) fn on_answer<'a>(
        &self,
        txn: &'a RulesTxn,
        yes: bool,
    ) -> Option<&'a Node> {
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
            condition,
            then,
            otherwise,
        } = next.unnamed()
        else {
            return None;
        };
        let accepted = Cond::Past {
            of: Past::Step { id },
            is: StepDecision::Accepted,
        };
        let take = match condition {
            Cond::Not { condition } if **condition == accepted => !yes,
            condition if *condition == accepted => yes,
            _ => return None,
        };
        if take {
            Some(then)
        } else {
            otherwise.as_deref()
        }
    }

    /// CR 608.2c: the nearest enclosing pass, only when its total is known.
    pub(in crate::engine) fn repeat_progress(&self, txn: &RulesTxn) -> Option<DecisionProgress> {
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
    /// CR 701.23a: whether a search whose body is being performed shows
    /// `object`.
    pub(in crate::engine) fn searches_for(&self, object: ObjectId) -> bool {
        self.bindings.values().any(|binding| {
            matches!(binding, Binding::Inspected { cards, searched: true, .. }
                if cards.contains(&object))
        })
    }
    /// CR 701.20e: whether `object` is one of several cards that not everyone
    /// was shown.
    pub(in crate::engine) fn looks_among(&self, object: ObjectId) -> bool {
        self.private_subset(object, &[object])
    }
    /// CR 701.20e: a choice within a private look, unlike reordering the entire pool.
    pub(in crate::engine) fn private_subset(&self, object: ObjectId, placed: &[ObjectId]) -> bool {
        self.bindings.values().any(|binding| {
            matches!(binding, Binding::Inspected { cards, shown_to, .. }
                if *shown_to != Shown::All && cards.contains(&object)
                    && cards.iter().any(|card| !placed.contains(card)))
        })
    }
    /// The filter by which `set` finds cards among those a search shows.
    pub(in crate::engine) fn searched<'s>(&self, set: &'s SetExpr) -> Option<&'s kir::Pred> {
        let shown = set.shown_cards()?;
        matches!(
            self.bindings.get(&shown.var),
            Some(Binding::Inspected { searched: true, .. })
        )
        .then_some(shown.filter)
    }
    /// CR 701.23a: whether `node` finds cards in a search.
    pub(in crate::engine) fn finds(&self, node: &Node) -> bool {
        matches!(node, Node::Choose { domain: ChoiceDomain::Objects { set, .. }, .. }
            if self.searched(set).is_some())
    }
    /// CR 701.20e: whether `node` picks among cards only its player sees.
    pub(in crate::engine) fn picks_unseen(&self, node: &Node) -> bool {
        matches!(node, Node::Choose { domain: ChoiceDomain::Objects { set, .. }, .. }
            if set.shown_cards().is_some_and(|shown| matches!(
                self.bindings.get(&shown.var),
                Some(Binding::Inspected { shown_to: Shown::Only(_), searched: false, .. }))))
    }
    /// CR 402.3, 701.20e, 701.23a: whether others may not learn from the
    /// question what `node` has to pick from.
    pub(in crate::engine) fn picks_hidden(&self, node: &Node) -> bool {
        self.finds(node)
            || self.picks_unseen(node)
            || node.card_pick().is_some_and(|pick| pick.hidden())
    }
    /// The cards found so far, of a pick that asks for them one at a time.
    pub(in crate::engine) fn found_so_far(&self) -> Option<(&[ObjectId], usize)> {
        match &self.stage {
            Stage::Ask(AskKind::Pick {
                picked, maximum, ..
            }) => Some((picked, *maximum)),
            _ => None,
        }
    }
    pub(in crate::engine) fn has_public_object_choice(&self) -> bool {
        self.object_pick().is_some()
    }
    pub(in crate::engine) fn has_choice(&self) -> bool {
        matches!(self.stage, Stage::Ask(AskKind::Choosing { .. }))
    }
    pub(in crate::engine) fn has_library_choice(&self) -> bool {
        self.private_library_prefix().is_some()
    }
    pub(in crate::engine) fn publicly_reveals(&self, object: ObjectId) -> bool {
        self.bindings.values().any(|binding| {
            matches!(binding, Binding::Inspected { cards, shown_to: Shown::All, .. }
                if cards.contains(&object))
        })
    }
    /// CR 701.20a, 701.20e: whether an inspection whose body is being
    /// performed shows `viewer` the `object` its `owner` owns.
    pub(in crate::engine) fn inspection_shows(
        &self,
        viewer: PlayerId,
        object: ObjectId,
        owner: PlayerId,
    ) -> bool {
        self.bindings.values().any(|binding| {
            matches!(binding, Binding::Inspected { cards, shown_to, .. }
                if shown_to.to(viewer, owner)
                    && cards.contains(&object)
                    && (*shown_to != Shown::Own || self.looks_now(viewer, object)))
        })
    }
    /// CR 101.4: of players who search one after another, the one asked sees
    /// their cards, and later each only what they found.
    fn looks_now(&self, viewer: PlayerId, object: ObjectId) -> bool {
        match &self.stage {
            Stage::Ask(AskKind::Choosing { remaining, .. }) => {
                remaining.first().is_some_and(|asked| asked.by == viewer)
            }
            _ => self.bindings.values().any(|binding| {
                matches!(binding, Binding::Answers { answers, .. }
                    if answers.iter().any(|answer| answer.picked.objects().contains(&object)))
            }),
        }
    }
    /// CR 406.3, 701.20a, 701.20e: the players an inspection whose body is
    /// being performed shows `object` to.
    pub(in crate::engine) fn inspection_lookers(
        &self,
        seating: Seating,
        object: ObjectId,
        owner: PlayerId,
    ) -> FaceDownExile {
        let mut lookers = FaceDownExile::nobody(seating);
        for binding in self.bindings.values() {
            match binding {
                Binding::Inspected {
                    cards, shown_to, ..
                } if cards.contains(&object) => match shown_to {
                    Shown::All => lookers = FaceDownExile::everyone(seating),
                    Shown::Only(player) => lookers.allow(*player),
                    Shown::Own => lookers.allow(owner),
                    Shown::Nobody => {}
                },
                _ => {}
            }
        }
        lookers
    }
    /// CR 701.20e: the one player who looks at `object` in an inspection whose
    /// body is being performed.
    pub(in crate::engine) fn sole_looker(
        &self,
        object: ObjectId,
        owner: PlayerId,
    ) -> Option<PlayerId> {
        let mut looker = None;
        for binding in self.bindings.values() {
            if let Binding::Inspected {
                cards, shown_to, ..
            } = binding
                && cards.contains(&object)
            {
                let player = match *shown_to {
                    Shown::Only(player) => player,
                    Shown::Own => owner,
                    Shown::All | Shown::Nobody => return None,
                };
                if looker.is_some_and(|other| other != player) {
                    return None;
                }
                looker = Some(player);
            }
        }
        looker
    }
    /// CR 701.20a, 701.20e: whether some cards are revealed, or looked at
    /// by `viewer` alone, while the inspection's body is performed.
    pub(in crate::engine) fn inspected_by(&self, viewer: PlayerId) -> bool {
        self.bindings.values().any(|binding| {
            matches!(binding, Binding::Inspected { shown_to, .. }
                if matches!(shown_to, Shown::All | Shown::Own) || *shown_to == Shown::Only(viewer))
        })
    }
    pub(in crate::engine) fn public_choice(&self, node: &Node) -> Option<PublicChoice> {
        let mut named = vec![];
        let (asked, picks, fate, answers) = match &self.stage {
            Stage::Step(StepProgress::Collect {
                remaining,
                chosen,
                shown: Some(fate),
                ..
            }) => {
                let member = *remaining.first()?;
                (Asked::own(member), chosen.clone(), Some(*fate), vec![])
            }
            // A choice for each player; a vote is public in its own record.
            Stage::Ask(AskKind::Choosing {
                remaining, answers, ..
            }) if matches!(
                node,
                Node::Choose {
                    chooser: ChoiceBy::Each { vote: false, .. },
                    ..
                }
            ) =>
            {
                let secret = matches!(node, Node::Choose { chooser, .. } if chooser.is_secret());
                if !secret && !node.projects_players() {
                    named = kept::answers_shown(answers);
                }
                let things = |answer: &ChoiceAnswer| {
                    let member = answer.for_;
                    (answer
                        .picked
                        .objects()
                        .iter()
                        .map(|&object| (member, object)))
                    .collect::<Vec<_>>()
                };
                let said = if node.projects_players() {
                    (answers.iter())
                        .map(|answer| (answer.for_, answer.picked != Picked::Nothing))
                        .collect()
                } else {
                    vec![]
                };
                (
                    *remaining.first()?,
                    answers.iter().flat_map(things).collect(),
                    node.keeps_chosen().then_some(mtg_contracts::PickFate::Kept),
                    said,
                )
            }
            Stage::Ask(AskKind::OptionalDraws { remaining, choices }) => (
                Asked::own(*remaining.first()?),
                vec![],
                None,
                choices
                    .iter()
                    .map(|(p, n)| (*p, draw_accepted(n)))
                    .collect(),
            ),
            _ => return None,
        };
        // CR 101.4a: a card picked from a hand or a library stays hidden until
        // every player has picked; the turn order says who has.
        let picks = if node.picks_from_hand() || self.picks_hidden(node) {
            vec![]
        } else {
            picks
        };
        Some(PublicChoice {
            chooser: asked.by,
            member: asked.for_,
            picks,
            fate,
            answers,
            named,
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
            Stage::Ask(AskKind::Choosing { .. }),
            Node::Choose {
                domain: ChoiceDomain::Instructions { options, .. },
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
            let objects = self.objects(id)?;
            let [current] = objects[..] else {
                return None;
            };
            return options
                .iter()
                .all(|option| recipient(option) == Some(object))
                .then_some(current);
        }
        None
    }

    /// CR 608.2d: the answer a choice waits for, unless the controller is
    /// still naming who gives it.
    pub(in crate::engine) fn asking(&self) -> Option<Asking> {
        match &self.stage {
            Stage::Ask(AskKind::Choosing {
                remaining,
                vote,
                naming: false,
                ..
            }) => remaining.first().map(|asked| Asking {
                for_: asked.for_,
                vote: *vote,
            }),
            _ => None,
        }
    }

    fn chooser(&self) -> Option<PlayerId> {
        match self.stage {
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
            Stage::Ask(AskKind::Route {chooser}) | Stage::Ask(AskKind::Optional { chooser })
            | Stage::Ask(AskKind::Pick { chooser, .. })
            | Stage::Ask(AskKind::PickInspected { chooser, .. })
            | Stage::Ask(AskKind::Divide { chooser, .. })
            | Stage::Ask(AskKind::Mana {
                recipient: chooser, ..
            }) => Some(chooser),
            Stage::Ask(AskKind::OptionalDraws { ref remaining, .. }) => remaining.first().copied(),
            Stage::Ask(AskKind::Choosing { ref remaining, .. }) => {
                remaining.first().map(|asked| asked.by)
            }
        }
    }
}

impl RulesTxn {
    /// CR 608.2d: a player chooses among the options it is possible to
    /// perform; each option is a checked verb, judged by
    /// the same feasibility as an optional instruction, as `by` knows.
    #[inline]
    fn possible_options(
        &self,
        task: &Task,
        domain: &ChoiceDomain,
        by: Option<PlayerId>,
    ) -> Result<Vec<u8>, String> {
        possible_options(self, task, domain, by)
    }

    #[inline]
    fn piles(&self, task: &Task, domain: &ChoiceDomain) -> Result<[Vec<ObjectId>; 2], String> {
        piles(self, task, domain)
    }

    /// CR 700.3d: the objects of this pile, even of an empty one.
    #[inline]
    pub(in crate::engine) fn instruction_option_objects(&self, index: u8) -> Option<Vec<ObjectId>> {
        instruction_option_objects(self, index)
    }

    /// Whether the pile being chosen is put into a hand first.
    pub(in crate::engine) fn pile_goes_to_hand(&self) -> bool {
        let Frame::Kernel { task } = &self.state.rules.frame else {
            return false;
        };
        let Ok((Node::Choose { body, .. }, _)) = self.node_at(task) else {
            return false;
        };
        let first = match body.unnamed() {
            Node::Seq(steps) => steps.first(),
            step => Some(step),
        };
        matches!(
            first.and_then(Node::verb),
            Some(Verb::Move {
                to: mtg_contracts::kir::Destination::OwnerHand,
                ..
            })
        )
    }

    /// The pending instruction choice's option in plain words, or `None`
    /// when no short words are true of it.
    #[inline]
    pub(in crate::engine) fn instruction_option_label(&self, index: u8) -> Option<String> {
        instruction_option_label(self, index)
    }
}

fn possible_options(
    txn: &RulesTxn,
    task: &Task,
    domain: &ChoiceDomain,
    by: Option<PlayerId>,
) -> Result<Vec<u8>, String> {
    let ChoiceDomain::Instructions {
        options,
        may_be_impossible,
    } = domain
    else {
        return Err("the choice is not between instructions".into());
    };
    let mut possible = Vec::new();
    for (index, option) in options.iter().enumerate() {
        let child = task.child(index as u32 + 1);
        let possible_now = match by {
            _ if *may_be_impossible => true,
            Some(by) => txn.performable_by(&child, option, by)?,
            None => txn.performable(&child, option)?,
        };
        if possible_now {
            possible.push(u8::try_from(index).map_err(|_| "too many options")?);
        }
    }
    Ok(possible)
}
/// CR 700.3a: the two piles of a choice between them.
fn piles(txn: &RulesTxn, task: &Task, domain: &ChoiceDomain) -> Result<[Vec<ObjectId>; 2], String> {
    let ChoiceDomain::Pile { set, first } = domain else {
        return Err("the choice is not between piles".into());
    };
    let picked = match task.bindings.get(first) {
        Some(Binding::Inspected { cards, .. }) => std::borrow::Cow::Borrowed(&cards[..]),
        _ => task.objects(*first).ok_or("missing first pile")?,
    };
    let (first, second) =
        (txn.control_objects(task, set)?.into_iter()).partition(|object| picked.contains(object));
    Ok([first, second])
}

fn instruction_option_objects(txn: &RulesTxn, index: u8) -> Option<Vec<ObjectId>> {
    let Frame::Kernel { task } = &txn.state.rules.frame else {
        return None;
    };
    let (Node::Choose { domain, .. }, _) = txn.node_at(task).ok()? else {
        return None;
    };
    let piles = piles(txn, task, domain).ok()?;
    piles.into_iter().nth(usize::from(index))
}

fn instruction_option_label(txn: &RulesTxn, index: u8) -> Option<String> {
    let Frame::Kernel { task } = &txn.state.rules.frame else {
        return None;
    };
    if let Stage::Ask(AskKind::Route { chooser }) = task.stage {
        let d = *dungeons::destinations(txn, chooser, None).get(usize::from(index))?;
        return Some(
            if d.room == 0 {
                d.name.title()
            } else {
                d.current()?.name
            }
            .into(),
        );
    }
    let (Node::Choose { domain, .. }, _) = txn.node_at(task).ok()? else {
        return None;
    };
    let options = match domain {
        ChoiceDomain::Instructions { options, .. } => options,
        // CR 701.38b: a vote's option is its printed word.
        ChoiceDomain::Words { words } => return words.get(usize::from(index)).cloned(),
        _ => return None,
    };
    let option = options.get(usize::from(index))?.verb();
    if let Some(verb @ Verb::Continuous(_)) = option
        && let Some(ResolvedEffectKind::Continuous { changes, .. }) =
            txn.capture_effect(task, verb).ok()?
    {
        let viewer = txn.entry(txn.kernel_root().ok()?.stack_id).ok()?.controller;
        if let Some(text) = crate::engine::effects::display::option_text(viewer, &changes) {
            return Some(text);
        }
    }
    // CR 709.5j: a door is told by the name of its half.
    if let Some(Verb::Mark {
        on: MarkHolder::Objects(on),
        change: change @ (MarkChange::Unlock(half) | MarkChange::Lock(half)),
        ..
    }) = option
        && let Some(room) = txn.control_objects(task, on).ok()?.first()
    {
        let verb = match change {
            MarkChange::Lock(_) => "Lock",
            _ => "Unlock",
        };
        let door = &rooms::door(txn, *room, *half).ok()?.name;
        return Some(format!("{verb} {door}"));
    }
    if let Some(Verb::Move {
        to: mtg_contracts::kir::Destination::Library { at, .. },
        ..
    }) = option
    {
        use mtg_contracts::kir::LibraryPlace;
        match at {
            LibraryPlace::Top => return Some("Top".into()),
            LibraryPlace::Bottom => return Some("Bottom".into()),
            LibraryPlace::Nth { depth } => {
                return Some(crate::engine::effects::display::from_top(*depth));
            }
            LibraryPlace::Shuffled { .. } => {}
        }
    }
    let targets = &txn
        .program_for(txn.entry(txn.kernel_root().ok()?.stack_id).ok()?)
        .ok()?
        .targets;
    crate::engine::decision_context::option_words(options, targets, usize::from(index))
}

/// CR 701.54a: the players whose tempting action, begun by the resolving
/// stack object, is not done.
pub(in crate::engine) fn unfinished_temptations(
    txn: &RulesTxn,
) -> Result<BTreeSet<PlayerId>, String> {
    use mtg_contracts::kir::EventAct;
    let rules = &txn.state.rules;
    let mut players = BTreeSet::new();
    for frame in rules.all_frames() {
        if let Frame::Kernel { task } = frame
            && let Stage::FinishPlayerAction { player, .. } = task.stage
            && let (Node::Perform { action, .. }, _) = txn.node_at(task)?
            && *action == EventAct::Tempts
        {
            players.insert(player);
        }
    }
    Ok(players)
}
