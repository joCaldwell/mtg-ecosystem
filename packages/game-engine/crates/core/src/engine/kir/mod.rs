//! Kernel IR interpreter.
//!
//! One instruction of a resolving program is one kernel node. The interpreter
//! evaluates the node's references, players and amounts against the frozen
//! invocation, then performs the verb through the same event primitives every
//! other executor uses. It owns no rules of its own: it decides *which*
//! players, objects and numbers a verb acts on, never what the action does.
//!
//! Admission checks each operation and operand with
//! `mtg_contracts::kir::check`. An unsupported operation at runtime is an
//! invariant fault.
//!
//! CR 608.2b-c: legality of each target is the frame's resolution-start
//! snapshot; an instruction whose only recipient is an illegal target does
//! nothing. CR 608.2h: everything else is read as the verb is performed.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use history_query::HistoryContext;
use mtg_contracts::kir::{
    Amount, Atom, Destination, Node, Past, PlayerExpr, Pred, Ref, Resolved, SetExpr, Verb, ZoneExpr,
};

pub(in crate::engine) mod control;
mod exec;
pub use control::Task;
pub(in crate::engine) use control::{Asked, ChoiceAnswer, Picked};
pub(super) use control::{
    KeptSteps, NamedStep, Paid, Shown, Taken, nothing_kept, optional_answered, places_own_choice,
    result_zone, unfinished_temptations,
};
pub(super) use exec::exchange_control::exchanged_control;
pub(super) use exec::exchange_life::exchanged;
pub(crate) use exec::library::EntryTerms;
pub(super) use exec::library::{AttackingToken, EntryAnswer, EntryQuestion, EntryReveals};

/// CR 400.7, 702.62a: exile counters belong to the proposed move. A
/// replacement that changes its destination leaves no counters behind.
/// CR 122.6, 406.3: exile `objects` with the counters the effect gives
/// each, those named in `face_down` face down.
fn commit_exile_moves(
    txn: &mut RulesTxn,
    cause: BatchCause,
    group: EventGroup,
    objects: &[ObjectId],
    counters: &[mtg_contracts::kir::EntryCounter],
    face_down: &BTreeMap<ObjectId, FaceDownExile>,
) -> Result<CommittedBatch, String> {
    if counters.is_empty() && face_down.is_empty() {
        return txn.commit_batch(cause, group);
    }
    let counters = counters
        .iter()
        .map(|entry| {
            let count = entry
                .amount
                .as_fixed()
                .ok_or("unmeasured exile counter amount")?;
            Ok((entry.counter.clone(), count.clone()))
        })
        .collect::<Result<Vec<_>, String>>()?;
    let entries = objects
        .iter()
        .map(|id| {
            (
                *id,
                events::EntryOverride {
                    counters: &counters,
                    exiled_face_down: face_down.get(id).copied(),
                    ..Default::default()
                },
            )
        })
        .collect::<Vec<_>>();
    txn.commit_entry_batch(cause, group, &entries)
}

/// CR 608.2h: an upper bound on a resolution count recorded when its step
/// was performed. Later instructions of the same program may change the
/// number, so a saved value is bounded, never re-derived. A count is bounded
/// by every object that could exist; a greatest stat or devotion only by
/// being nonnegative.
pub(super) fn resolution_count_bound(seating: Seating, amount: &Amount) -> Option<Quantity> {
    match amount {
        Amount::Count { .. } => Some(Quantity::from(
            (seating.len() * capacities::OWNED_LIMIT + capacities::LAST_ROOM as usize) as i64,
        )),
        Amount::Times { factor, of } => resolution_count_bound(seating, of).map(|mut bound| {
            bound.multiply(factor);
            bound
        }),
        _ => None,
    }
}

impl RulesTxn {
    #[inline]
    pub(crate) fn execute_kernel(
        &mut self,
        frame: Resolving,
        node: Node,
        source_block: u32,
    ) -> Result<(), String> {
        execute_kernel(self, frame, node, source_block)
    }

    /// CR 115.3, 608.2b: distinct occurrences may name the same permanent.
    /// The instruction applies its single status change or destruction once.
    #[inline]
    pub(in crate::engine) fn legal_kernel_object_targets(
        &self,
        frame: &Resolving,
        slots: &[u32],
    ) -> Result<Vec<ObjectId>, String> {
        legal_kernel_object_targets(self, frame, slots)
    }

    #[inline]
    pub(super) fn kernel_players(
        &self,
        frame: &Resolving,
        player: &PlayerExpr,
    ) -> Result<Vec<PlayerId>, String> {
        kernel_players(self, frame, player)
    }

    #[inline]
    fn kernel_target_facts<'a>(
        &self,
        frame: &'a Resolving,
        at: TargetUse,
    ) -> Result<&'a removal::TargetFacts, String> {
        kernel_target_facts(self, frame, at)
    }

    /// CR 208.1, 208.3, 202.3: the total power, toughness or mana value of
    /// `objects`; a member with none (a noncreature's power) adds 0.
    #[inline]
    pub(in crate::engine) fn total_stat(
        &self,
        objects: impl IntoIterator<Item = ObjectId>,
        stat: mtg_contracts::kir::Stat,
    ) -> Result<Quantity, String> {
        total_stat(self, objects, stat)
    }

    /// The X an entry's instructions read. CR 107.3m: an ability triggered
    /// by its source's entry reads the X of the spell whose resolution made
    /// that entry (cast or copied, CR 707.10); any other entry, including a
    /// created token's, supplies 0 (CR 107.3g). A spell or activated ability
    /// reads its own announced X; any other trigger has none.
    /// https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
    #[inline]
    pub(crate) fn announced_x(&self, entry: &StackInstance) -> Result<Option<Quantity>, String> {
        announced_x(self, entry)
    }

    /// CR 601.2c, 603.3d: a computed target count, read as the entry's
    /// targets are announced. Its frame binds only the entry (source,
    /// controller, trigger witness, cost receipts); no target, result,
    /// outcome or procedure exists yet, and the checker admits no count
    /// that reads one (`Amount::known_at_announcement`).
    #[inline]
    pub(crate) fn announcement_amount(
        &self,
        entry: &StackInstance,
        amount: &Amount,
    ) -> Result<Quantity, String> {
        announcement_amount(self, entry, amount)
    }
}

fn announcement_amount(
    txn: &RulesTxn,
    entry: &StackInstance,
    amount: &Amount,
) -> Result<Quantity, String> {
    let frame = Resolving {
        procedure: None,
        entrant_draw: None,
        fight: None,
        condition_check: None,
        stack_id: entry.id,
        cursor: 0,
        legal_targets: vec![],
        target_facts: vec![],
        outcomes: vec![],
        kept: KeptSteps::default(),
    };
    Binder::resolving(txn, &frame, None)?.amount(txn, amount)
}

fn execute_kernel(
    txn: &mut RulesTxn,
    frame: Resolving,
    node: Node,
    source_block: u32,
) -> Result<(), String> {
    if matches!(node, Node::Do(Verb::CopyStackObject { .. })) {
        return txn.begin_spell_copies(frame);
    }
    if matches!(node, Node::Do(Verb::RetargetStackObject { .. })) {
        return txn.begin_retarget(frame);
    }
    if let Node::Delayed { take, .. } = &node {
        txn.create_delayed_trigger(&frame, take)?;
        return txn.finish_instruction(frame, InstructionOutcome::Effect { actual: None });
    }
    // CR 608.2n: a spell's own departure is not an evaluated movement; a
    // permanent's "exile this" is evaluated below.
    if let Some(to) = node.verb().and_then(Verb::spell_departure)
        && txn.entry(frame.stack_id)?.kind.is_spell()
    {
        return txn.move_resolving_spell(frame, source_block, to);
    }
    if matches!(
        node,
        Node::Do(
            Verb::Attach { .. }
                | Verb::AddMana { .. }
                | Verb::GiveCounters { .. }
                | Verb::RemovePlayerCounters { .. }
                | Verb::RemoveCounters { .. }
                | Verb::TransferCounters { .. }
                | Verb::SetClassLevel { .. }
                | Verb::DesignateObjects { .. }
        )
    ) || node.verb().is_some_and(Verb::is_evaluated)
    {
        return txn.begin_kernel_control(frame);
    }
    if !matches!(node, Node::Do(_)) {
        return txn.begin_kernel_control(frame);
    }
    // CR 608.2c: only the control route reads what an earlier step did, but a
    // fight finds its own fighters.
    if frame.cursor > 0
        && !matches!(node, Node::Do(Verb::Fight { .. }))
        && mtg_contracts::kir::reads_past(&node)
    {
        return txn.begin_kernel_control(frame);
    }
    if let Node::Do(Verb::InstallReplacement { replacement, until }) = &node {
        return txn.install_replacement(frame, replacement, until, source_block);
    }
    if let Node::Do(Verb::InstallRule { rule, until }) = &node {
        return txn.kernel_install_rule(frame, rule, until, source_block);
    }
    if let Node::Do(Verb::SetCombatRules {
        affects,
        rules,
        until,
    }) = &node
    {
        return txn.kernel_set_combat_rules(frame, affects, rules, until, source_block);
    }
    if let Node::Do(verb @ Verb::Continuous(_)) = &node {
        return txn.kernel_continuous(frame, verb, source_block);
    }
    let Node::Do(verb) = node else {
        return Err("kernel control node has no audited executor".into());
    };
    match verb {
        Verb::ReturnFromLinkedExile => {
            txn.release_linked_exile(txn.entry(frame.stack_id)?.source_id()?);
            txn.finish_instruction(frame, InstructionOutcome::Effect { actual: None })
        }
        Verb::SetDesignation {
            designation,
            holder,
        } => {
            txn.designate_player(&frame, designation, &holder)?;
            txn.finish_instruction(frame, InstructionOutcome::Effect { actual: None })
        }
        Verb::CreateEmblem { ref player, .. } => {
            txn.create_emblems(&frame, player, &verb)?;
            txn.finish_instruction(frame, InstructionOutcome::Effect { actual: None })
        }
        Verb::GameResult { player, result } => {
            txn.kernel_game_result(frame, &player, result, source_block)
        }
        Verb::ExchangeLife {
            player,
            object,
            stat,
        } => txn.kernel_exchange_life(frame, &player, &object, stat, source_block),
        Verb::AddPhases { phases } => {
            txn.add_phases(&phases);
            txn.finish_instruction(frame, InstructionOutcome::Effect { actual: None })
        }
        Verb::AddTurns { player, count } => {
            let players = txn.kernel_players(&frame, &player)?;
            txn.add_turns(&players, count)?;
            txn.finish_instruction(frame, InstructionOutcome::Effect { actual: None })
        }
        Verb::LoseMana { player } => {
            let players = txn.kernel_players(&frame, &player)?;
            let cause = txn.instruction_cause(&frame, source_block)?;
            emptying::lose_all(txn, &players, cause)?;
            txn.finish_instruction(frame, InstructionOutcome::Effect { actual: None })
        }
        Verb::Skip {
            player,
            what,
            times,
            during,
        } => {
            let players = txn.kernel_players(&frame, &player)?;
            txn.add_skips(&players, (what, times, during))?;
            txn.finish_instruction(frame, InstructionOutcome::Effect { actual: None })
        }
        Verb::SetDayNight { to } => {
            let cause = txn.instruction_cause(&frame, source_block)?;
            day_night::set(txn, to, cause)?;
            txn.finish_instruction(frame, InstructionOutcome::Effect { actual: None })
        }
        Verb::EndTurn {} => {
            txn.end_turn(&frame, source_block)?;
            txn.finish_instruction(frame, InstructionOutcome::Effect { actual: None })
        }
        Verb::Fight { first, second } => txn.execute_fight(frame, &first, &second, source_block),
        _ => Err("kernel verb has no audited executor".into()),
    }
}
fn legal_kernel_object_targets(
    txn: &RulesTxn,
    frame: &Resolving,
    slots: &[u32],
) -> Result<Vec<ObjectId>, String> {
    let entry = txn.entry(frame.stack_id)?;
    let mut seen = std::collections::BTreeSet::new();
    Ok((frame.legal_picks(entry, slots))
        .filter_map(|pick| pick.target.object())
        .filter(|object| seen.insert(*object))
        .collect())
}
fn kernel_players(
    txn: &RulesTxn,
    frame: &Resolving,
    player: &PlayerExpr,
) -> Result<Vec<PlayerId>, String> {
    match control::denoted_players_in_frame(txn, frame, None, player)? {
        mtg_contracts::kir::Resolved::Present(players) => Ok(players),
        mtg_contracts::kir::Resolved::Absent(_) => Ok(Vec::new()),
    }
}
fn kernel_target_facts<'a>(
    _txn: &RulesTxn,
    frame: &'a Resolving,
    at: TargetUse,
) -> Result<&'a removal::TargetFacts, String> {
    frame
        .facts(at)
        .ok_or_else(|| "missing current or last-known target facts".into())
}
fn total_stat(
    txn: &RulesTxn,
    objects: impl IntoIterator<Item = ObjectId>,
    stat: mtg_contracts::kir::Stat,
) -> Result<Quantity, String> {
    let mut total = Quantity::zero();
    for object in objects {
        let c = txn.characteristics(object)?;
        match stat {
            mtg_contracts::kir::Stat::Power => c.power,
            mtg_contracts::kir::Stat::Toughness => c.toughness,
            mtg_contracts::kir::Stat::ManaValue => Some(c.printed_mana_value()),
        }
        .inspect(|value| total.add(value));
    }
    Ok(total)
}

fn announced_x(txn: &RulesTxn, entry: &StackInstance) -> Result<Option<Quantity>, String> {
    match &entry.kind {
        // CR 107.3e, 608.2h: a printed cast trigger reads the cast spell's
        // announced X, frozen as the spell last existed on the stack. The
        // checker admits only triggers whose cast announced an X; a granted
        // trigger has its own X (CR 107.3j).
        StackKind::Triggered {
            ability: EffectiveTriggerAbility::Intrinsic { .. },
            event: TriggerOccurrenceId::Cast(id),
            witness: TriggerEventWitness::SpellCast { cast },
            ..
        } if id.cast == cast.stack_id => Ok(cast.x.clone()),
        // CR 107.3f, 603.12: "When you do" reads the X its payment chose.
        StackKind::Triggered {
            witness: TriggerEventWitness::ResolutionPaid { x, .. },
            ..
        } => Ok(x.clone()),
        // CR 107.3a: the X of the cost that turned its source face up or
        // cycled it.
        StackKind::Triggered {
            ability: EffectiveTriggerAbility::Intrinsic { .. },
            witness:
                TriggerEventWitness::BecameStatus { x: Some(x), .. }
                | TriggerEventWitness::Discarded { x: Some(x), .. },
            ..
        } => Ok(Some(x.clone())),
        StackKind::Triggered { witness, .. } => match entry.source {
            Some(source) => entry_x(txn, source, witness),
            None => Ok(None),
        },
        _ => Ok(entry.declaration.x.clone()),
    }
}

/// CR 107.3m: the X a trigger of `source`'s own entry reads: its spell's,
/// cast or copied (CR 707.10), and zero for any other entry. `None` when
/// the event is not that entry.
pub(super) fn entry_x(
    txn: &RulesTxn,
    source: ObjectId,
    witness: &TriggerEventWitness,
) -> Result<Option<Quantity>, String> {
    match witness {
        TriggerEventWitness::ZoneChange { member, change, .. } if change.successor == source => {
            txn.state.rules.history.entry_x(member, change).map(Some)
        }
        TriggerEventWitness::TokenEntered { object } if *object == source => {
            Ok(Some(Quantity::zero()))
        }
        _ => Ok(None),
    }
}

/// CR 400.7d, 702.51c: the creatures that convoked the spell whose permanent
/// entered as `source`; none for any other entry.
fn entry_convoked(
    txn: &RulesTxn,
    source: ObjectId,
    witness: &TriggerEventWitness,
) -> Result<Vec<ObjectId>, String> {
    match witness {
        TriggerEventWitness::ZoneChange { member, change, .. } if change.successor == source => {
            let spell = txn.state.rules.history.entry_completion(member, change)?;
            Ok(spell.map_or_else(Vec::new, |spell| spell.convoked_by.clone()))
        }
        TriggerEventWitness::TokenEntered { object } if *object == source => Ok(vec![]),
        _ => Err("a convoked permanent's own entry is missing".into()),
    }
}

/// CR 608.2h: a history amount the resolving invocation reads, for the
/// member a player filter binds when it names one.
pub(super) fn frame_history(
    txn: &RulesTxn,
    frame: &Resolving,
    query: &mtg_contracts::kir::HistoryQuery,
    bound_player: Option<PlayerId>,
) -> Result<Quantity, String> {
    let entry = txn.entry(frame.stack_id)?;
    let event_spell = match &entry.kind {
        StackKind::Triggered {
            witness: TriggerEventWitness::SpellCast { cast },
            ..
        } => Some(cast.spell.object),
        _ => None,
    };
    let (event, event_player, mut cast) = match &entry.kind {
        StackKind::Spell => (None, None, Some(entry.id)),
        StackKind::Triggered { witness, .. } => (
            witness.history_id(),
            witness.event_player(),
            entry
                .source
                .filter(|_| query.window == mtg_contracts::kir::HistoryWindow::CommittedCast)
                .and_then(|source| super::condition::witnessed_cast(txn, source, witness)),
        ),
        StackKind::Activated { .. } | StackKind::Body { .. } => (None, None, None),
    };
    // CR 608.2h, 707.10: the spell this one names; a copy was never cast.
    if let Some(object) = query.named_cast() {
        cast = match (object, &entry.kind) {
            (Ref::Target { slot, member }, _) => entry.targets.stack(TargetUse { slot, member }),
            (_, StackKind::Triggered { witness, .. }) => {
                super::condition::entrant_cast(txn, witness)
            }
            _ => return Err("a named cast is an announced spell's".into()),
        };
    }
    txn.read_history(
        query,
        HistoryContext {
            source: entry.source,
            event: event.as_ref(),
            event_spell,
            event_player,
            cast,
            bound_player,
            ..HistoryContext::for_controller(entry.controller)
        },
    )
}
