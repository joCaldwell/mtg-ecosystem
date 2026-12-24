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
pub(super) use exec::library::{EntryAnswer, EntryQuestion, EntryReveals};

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
pub(super) fn resolution_count_bound(amount: &Amount) -> Option<Quantity> {
    match amount {
        Amount::Count { .. } => Some(Quantity::from(
            (4 * capacities::OWNED_LIMIT + capacities::LAST_ROOM as usize) as i64,
        )),
        Amount::Times { factor, of } => resolution_count_bound(of).map(|mut bound| {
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

    #[inline]
    pub(in crate::engine) fn extreme_stat(
        &self,
        objects: Vec<ObjectId>,
        stat: mtg_contracts::kir::Stat,
        extremum: mtg_contracts::kir::Extremum,
    ) -> Result<Quantity, String> {
        extreme_stat(self, objects, stat, extremum)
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
    /// that reads one (`Amount::announcement_readable`).
    #[inline]
    pub(crate) fn announcement_amount(
        &self,
        entry: &StackInstance,
        amount: &Amount,
    ) -> Result<Quantity, String> {
        announcement_amount(self, entry, amount)
    }

    #[inline]
    pub(in crate::engine) fn kernel_amount(
        &self,
        frame: &Resolving,
        amount: &Amount,
    ) -> Result<Quantity, String> {
        kernel_amount(self, frame, amount)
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
    kernel_amount(txn, &frame, amount)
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
/// CR 608.2h: the greatest or least current `stat` among `objects`; zero
/// when there are none.
fn extreme_stat(
    txn: &RulesTxn,
    objects: Vec<ObjectId>,
    stat: mtg_contracts::kir::Stat,
    extremum: mtg_contracts::kir::Extremum,
) -> Result<Quantity, String> {
    let mut extreme: Option<Quantity> = None;
    for object in objects {
        let c = txn.characteristics(object)?;
        let value = match stat {
            mtg_contracts::kir::Stat::Power => c.power.unwrap_or_default(),
            mtg_contracts::kir::Stat::Toughness => c.toughness.unwrap_or_default(),
            mtg_contracts::kir::Stat::ManaValue => c.printed_mana_value(),
        };
        extreme = Some(match (extreme, extremum) {
            (Some(previous), mtg_contracts::kir::Extremum::Greatest) => previous.max(value),
            (Some(previous), mtg_contracts::kir::Extremum::Least) => previous.min(value),
            (None, _) => value,
        });
    }
    Ok(extreme.unwrap_or_default())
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
        let Ref::Target { slot, member } = object else {
            return Err("a named cast is an announced spell's".into());
        };
        cast = entry.targets.stack(TargetUse { slot, member });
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

fn kernel_amount(txn: &RulesTxn, frame: &Resolving, amount: &Amount) -> Result<Quantity, String> {
    match amount {
        Amount::Fixed { value } => Ok(value.clone()),
        Amount::CostPayments { options } => {
            let entry = txn.entry(frame.stack_id)?;
            // CR 702.56a: the spell's own cast; any other source reads its own.
            if let StackKind::Triggered {
                witness: TriggerEventWitness::SpellCast { cast },
                ..
            } = &entry.kind
                && entry.source == Some(cast.spell.object)
            {
                if *options == [CastOptionKey::Given] {
                    let origin = entry.kind.granted_origin().ok_or("no gift to count")?;
                    return spell_gifts::times_paid(txn, cast.stack_id, &origin);
                }
                return history_query::cast_payments(txn, cast.stack_id, options);
            }
            // CR 601.2b-c: a spell on the stack keeps its own announcement.
            if entry.kind.is_spell() {
                let paid = entry.declaration.chosen();
                return Ok(history_query::times_paid(paid, options));
            }
            let source = txn.source_facts(entry)?;
            history_query::payments(txn, &source.restored_object(), options, None)
        }
        Amount::Mutations {} => {
            let source = txn.source_facts(txn.entry(frame.stack_id)?)?;
            Ok((source.merged.len().saturating_sub(1) as i64).into())
        }
        Amount::Var {
            of: Ref::AnnouncedX,
        } => txn
            .announced_x(txn.entry(frame.stack_id)?)?
            .ok_or("missing announced X".into()),
        // CR 602.2b, 608.2h: the number the invocation's cost paid.
        Amount::Var {
            of:
                Ref::Past {
                    of: Past::Cost,
                    role: mtg_contracts::kir::StepRole::Amount,
                    ..
                },
        } => txn.paid_cost_amount(txn.entry(frame.stack_id)?),
        // CR 603.3d: "up to that many target", as the trigger's targets are
        // announced.
        Amount::Var {
            of: Ref::EventAmount,
        } => (txn.entry(frame.stack_id)?.kind.event_binding()?)
            .role_amount(mtg_contracts::kir::EventAmountRole::Occurrence)
            .cloned()
            .ok_or("missing event amount".into()),
        // CR 601.2d: what was divided; each target's own share is read where
        // it is dealt or placed.
        Amount::Var {
            of: Ref::DividedShare { slot },
        } => {
            let entry = txn.entry(frame.stack_id)?;
            let mut total = Quantity::zero();
            for share in (entry.targets.group(*slot).iter()).filter_map(|pick| pick.share.as_ref())
            {
                total.add(share);
            }
            Ok(total)
        }
        // CR 404.2, 608.2h: the cards in graveyards, through the same layers
        // as a characteristic-defining count, read once as the instruction is
        // applied.
        Amount::Distinct {
            set,
            characteristic,
        } if amount.counts_graveyard_types() => {
            let binder = Binder::resolving(txn, frame, None)?;
            let cards = match binder.found(txn, set)? {
                Resolved::Present(cards) => cards,
                Resolved::Absent(_) => vec![],
            };
            let cards = (cards.into_iter())
                .map(|card| match card {
                    described::Found::Now(card) => txn.color_layer(card.id),
                    described::Found::Last(card) => {
                        Ok(std::borrow::Cow::Owned(card.into_owned().characteristics))
                    }
                })
                .collect::<Result<Vec<_>, _>>()?;
            effects::distinct_values(*characteristic, cards.iter().map(|c| c.as_ref()))
        }
        // CR 608.2h: the number of matching objects now.
        Amount::Count {
            set: set @ SetExpr::Matching { .. },
        } => match Binder::resolving(txn, frame, None)?.size(txn, set)? {
            Resolved::Present(count) => Ok(count),
            Resolved::Absent(_) => Ok(Quantity::zero()),
        },
        // CR 608.2h: the greatest or least current power or toughness (CR
        // 613.4) or mana value (CR 202.3) among the matching permanents. Zero
        // when none match; signed, the consumer clamps (CR 107.1b).
        extreme
            if let Some((
                extremum,
                set @ SetExpr::Matching {
                    zone: ZoneExpr::Battlefield,
                    ..
                },
                stat,
            )) = extreme.extremum_stat() =>
        {
            txn.extreme_stat(txn.kernel_set(frame, set)?, stat, extremum)
        }
        // CR 208.3, 608.2h: the summed current power or toughness of the
        // matching permanents; one with no power adds nothing.
        Amount::Total {
            set:
                set @ SetExpr::Matching {
                    zone: ZoneExpr::Battlefield,
                    ..
                },
            stat,
        } => txn.total_stat(txn.kernel_set(frame, set)?, *stat),
        // CR 607.2a, 607.3: the same total over the cards still exiled that
        // the source's linked ability put there.
        Amount::Total {
            set: SetExpr::LinkedExile { .. },
            stat,
        } => txn.total_stat(
            txn.linked_cards(txn.entry(frame.stack_id)?.source_id()?),
            *stat,
        ),
        // CR 122.1, 608.2h: the source's counters now, or as it last
        // existed on the battlefield.
        Amount::CountersOn {
            object: Ref::Source,
            counter,
        } => Ok(txn
            .source_facts(txn.entry(frame.stack_id)?)?
            .counter_balance(counter.as_ref())),
        Amount::Times { factor, of } => {
            let mut value = txn.kernel_amount(frame, of)?;
            value.multiply(factor);
            Ok(value)
        }
        // CR 700.5: the controller's devotion as the verb reads it.
        Amount::Devotion { player, colors } if player.is_you() => {
            let player = txn.entry(frame.stack_id)?.controller;
            if let Some(last) = &txn.state.rules.players[player.0 as usize].last_known {
                let mask = Characteristics::devotion_color_mask(colors.iter().copied());
                Ok(Quantity::from(
                    last.devotion
                        .iter()
                        .filter(|(pips, _)| pips & mask != 0)
                        .map(|(_, count)| i64::from(*count))
                        .sum::<i64>(),
                ))
            } else {
                txn.devotion(player, colors)
            }
        }
        Amount::History { query } => frame_history(txn, frame, query, None),
        Amount::Sum { terms } => {
            let mut sum = Quantity::zero();
            for term in terms {
                sum.add(&txn.kernel_amount(frame, term)?);
            }
            Ok(sum)
        }
        Amount::Difference {
            minuend,
            subtrahend,
        } => {
            let mut result = txn.kernel_amount(frame, minuend)?;
            result.subtract(&txn.kernel_amount(frame, subtrahend)?);
            Ok(result)
        }
        // CR 509.1g, 506.4, 702.23a-b: the creatures still blocking the
        // exact source now, read once; a blocker removed from combat or
        // phased out no longer blocks it (CR 702.26b).
        Amount::BlockersOf {
            object: Ref::Source,
            beyond,
        } => {
            let source = txn.entry(frame.stack_id)?.source_id()?;
            let blocking = txn
                .state
                .rules
                .combat
                .iter()
                .find(|a| a.attacker == source)
                .map_or(0, |a| {
                    a.blockers
                        .iter()
                        .filter(|b| {
                            txn.state.rules.blocking_creatures.contains(b)
                                && txn
                                    .current(**b)
                                    .is_ok_and(|o| o.id == **b && o.present_on_battlefield())
                        })
                        .count()
                });
            let count = blocking.saturating_sub(*beyond as usize);
            Ok(Quantity::from(
                i64::try_from(count).map_err(|_| "blocker count limit")?,
            ))
        }
        Amount::CountPlayers { players } if players.is_opponents_of_you() => Ok(Quantity::from(
            txn.kernel_players(frame, players)?.len() as i64,
        )),
        Amount::StatOf {
            object: Ref::Target { slot, member },
            stat: mtg_contracts::kir::Stat::ManaValue,
        } => Ok(txn
            .kernel_target_facts(frame, TargetUse::of(slot, member))?
            .mana_value()
            .clone()),
        // CR 107.1b, 208.3: a signed read (the consumer clamps); a noncreature
        // has no power or toughness and reads 0.
        Amount::StatOf {
            object: Ref::Target { slot, member },
            stat: stat @ (mtg_contracts::kir::Stat::Power | mtg_contracts::kir::Stat::Toughness),
        } => {
            let facts = txn.kernel_target_facts(frame, TargetUse::of(slot, member))?;
            let value = match stat {
                mtg_contracts::kir::Stat::Power => facts.power(),
                _ => facts.toughness(),
            };
            Ok(value.cloned().unwrap_or_default())
        }
        Amount::StatOf {
            object: Ref::Source,
            stat,
        } => {
            let facts = txn.source_facts(txn.entry(frame.stack_id)?)?;
            let value = match stat {
                mtg_contracts::kir::Stat::ManaValue => {
                    txn.mana_value_of(facts.object, &facts.characteristics)
                }
                mtg_contracts::kir::Stat::Power => facts.characteristics.power.unwrap_or_default(),
                mtg_contracts::kir::Stat::Toughness => {
                    facts.characteristics.toughness.unwrap_or_default()
                }
            };
            Ok(value)
        }
        Amount::StatOf {
            object:
                object @ (Ref::EventObject { .. }
                | Ref::Past {
                    of: Past::Cost,
                    role: mtg_contracts::kir::StepRole::Objects,
                    ..
                }),
            stat,
        } => txn.measured_stat(frame, object, *stat),
        // CR 903.4f: read only as an activation's locked life cost.
        Amount::CommanderIdentityColors { .. } => {
            Err("commander identity colors outside an activation's life cost".into())
        }
        _ => Err("kernel amount has no audited evaluation".into()),
    }
}
