//! Evaluated step performability, dispatch, life changes, and tapping.

use std::collections::BTreeSet;

use mtg_contracts::KeywordAbility;
use mtg_contracts::kir::{
    self, Amount, CounterPart, DamageHit, Distribution, Evaluated, EvaluatedVerb, OperandSlot,
    Permit, QuantityDomain, Ref, Resolved, Verb, VerbSignature,
};

use super::super::super::{Stage, Task};
use super::super::{PlayerCounts, StepProgress, StepResult, perform};
use super::battlefield_result;
use crate::engine::kir::exec::{exchange_control, exchange_life};
use crate::engine::{
    EventFacts, EventGroup, InstructionOutcome, Object, ObjectId, PlayerDrawAttempts, PlayerId,
    ProposedEvent, Quantity, RulesTxn, Zone, attachments, combat, linked_returns, publish,
};

impl RulesTxn {
    #[inline]
    pub(in crate::engine::kir::control) fn evaluated_performable(
        &self,
        task: &Task,
        verb: &Verb,
    ) -> Result<bool, String> {
        evaluated_performable(self, task, verb)
    }

    #[inline]
    pub(in crate::engine::kir::control) fn evaluate_step(
        &mut self,
        task: Task,
        verb: &Verb,
        block: u32,
    ) -> Result<(), String> {
        evaluate_step(self, task, verb, block)
    }
}

/// CR 120.4: the step deals damage when every hit's amount is present
/// and some hit has a positive amount and a live recipient.
fn damage_performable(
    txn: &RulesTxn,
    task: &Task,
    source: &Ref,
    hits: &[DamageHit],
) -> Result<bool, String> {
    let mut positive = vec![];
    for hit in hits {
        let Resolved::Present(n) = txn.number(task, &hit.amount)? else {
            return Ok(false);
        };
        if n > Quantity::zero() {
            positive.push(hit);
        }
    }
    if txn.damage_source_facts(task, source)?.is_none() {
        return Ok(false);
    }
    for hit in positive {
        if !txn.evaluated_recipients(task, &hit.to)?.is_empty() {
            return Ok(true);
        }
    }
    Ok(false)
}

/// CR 122.6, 608.2c: the step places counters when every part's amount
/// is present and some part has a positive amount and a recipient.
fn counters_performable(
    txn: &RulesTxn,
    task: &Task,
    parts: &[CounterPart],
) -> Result<bool, String> {
    let mut positive = vec![];
    for part in parts {
        if part.amount.reads_per_recipient() {
            for id in txn.counter_recipients(task, &part.on)? {
                if perform::own_amount(txn, task, part, id)? > Quantity::zero() {
                    positive.push(part);
                    break;
                }
            }
            continue;
        }
        let Resolved::Present(n) = txn.number(task, &part.amount)? else {
            return Ok(false);
        };
        if n > Quantity::zero() {
            positive.push(part);
        }
    }
    for part in positive {
        if !txn.counter_recipients(task, &part.on)?.is_empty() {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Whether the step can be performed, answered before any choice. An absent
/// amount in any damage hit or counter part makes the whole step not
/// performable; that reading holds because the KIR checker refuses a part
/// amount that reads a target when another target can stay legal (CR 608.2b),
/// so no admitted step drops one part while performing others. This is not
/// the "if you do" reader (CR 118.12), which asks whether the player chose
/// the step or began paying it.
fn evaluated_performable(txn: &RulesTxn, task: &Task, verb: &Verb) -> Result<bool, String> {
    let (signature, operands) = verb.row().evaluated.ok_or("missing verb signature")?;
    if let Evaluated::Move { what, to } = operands {
        return txn.move_performable(task, what, to);
    }
    // CR 120.3: an object-distributed step deals damage when some member
    // would deal its own.
    if let Evaluated::Damage { source, hits } = operands {
        if let Some(members) = txn.object_action_members(task)? {
            for (_, member) in &members {
                if damage_performable(txn, member, source, hits)? {
                    return Ok(true);
                }
            }
            return Ok(false);
        }
        return damage_performable(txn, task, source, hits);
    }
    if let Evaluated::Counters { parts } = operands {
        return counters_performable(txn, task, parts);
    }
    // CR 608.2h: with a number for each player, some player can do it.
    if operands.amount().is_some_and(|n| n.as_fixed().is_none())
        && let Some(members) = txn.player_action_members(task)?
    {
        for (_, member) in &members {
            if evaluated_performable(txn, member, verb)? {
                return Ok(true);
            }
        }
        return Ok(false);
    }
    let amount = match operands.amount() {
        Some(amount) => match txn.number(task, amount)? {
            // CR 119.5: a life total can become zero or less.
            Resolved::Present(n)
                if n > Quantity::zero() || signature.verb == EvaluatedVerb::SetLife =>
            {
                Some(n)
            }
            _ => return Ok(false),
        },
        None => None,
    };
    Ok(match operands {
        Evaluated::PlayerAmount { player, .. } if signature.verb == EvaluatedVerb::Mill => {
            let Resolved::Present(players) = txn.evaluated_players(task, player)? else {
                return Ok(false);
            };
            !players.is_empty()
                && players.into_iter().all(|player| {
                    let library = txn
                        .state
                        .rules
                        .objects
                        .values()
                        .filter(|o| o.zone == Zone::Library { owner: player })
                        .count();
                    amount
                        .as_ref()
                        .is_some_and(|amount| Quantity::from(library as i64) >= *amount)
                })
        }
        Evaluated::Discard { player, .. } => {
            let Resolved::Present(players) = txn.evaluated_players(task, player)? else {
                return Ok(false);
            };
            !players.is_empty()
                && players.into_iter().all(|player| {
                    amount.as_ref().is_none_or(|amount| {
                        Quantity::from(txn.action_hand(player).len() as i64) >= *amount
                    })
                })
        }
        Evaluated::Tokens { .. } => perform::token_creations(txn, task, operands)?
            .is_some_and(|wave| !wave.events.is_empty()),
        // CR 121.2b, 121.3: nobody can choose a draw that a rule forbids any
        // part of to everyone who would draw.
        Evaluated::PlayerAmount { player, .. } if signature.verb == EvaluatedVerb::Draw => {
            let Resolved::Present(players) = txn.evaluated_players(task, player)? else {
                return Ok(false);
            };
            for player in players {
                if txn
                    .draws_left(player)?
                    .is_none_or(|left| amount.as_ref() <= Some(&left))
                {
                    return Ok(true);
                }
            }
            false
        }
        Evaluated::PlayerAmount { player, .. } => {
            matches!(txn.evaluated_players(task, player)?, Resolved::Present(players) if !players.is_empty())
        }
        Evaluated::Damage { .. } => unreachable!("damage returns early"),
        Evaluated::Counters { .. } => unreachable!("counters return early"),
        Evaluated::ExistingCounters {
            on: Some(on),
            number: kir::OfEachKind::HeldBy { object: held },
            ..
        } => {
            let objects = txn.counter_recipients(task, on)?;
            !perform::counters::given_counters(txn, task, held, &objects)?.is_empty()
        }
        Evaluated::ExistingCounters { on, players, .. } => {
            let (objects, players) = txn.existing_counter_holders(task, on, players)?;
            !objects.is_empty() || !players.is_empty()
        }
        Evaluated::Move { .. } => unreachable!("moves return early"),
        Evaluated::TapStatus { what, tap } => {
            matches!(txn.evaluated_objects(task, what)?, Resolved::Present(objects) if
                    objects.iter().any(|&id| txn.current(id).is_ok_and(|object|
                        object.present_on_battlefield() && object.tapped != tap)))
        }
        // CR 702.26b: a present permanent can still phase out.
        Evaluated::PhaseOut { what }
        | Evaluated::ClearStatus {
            what,
            status: kir::ClearedStatus::Damage,
        } => {
            matches!(txn.evaluated_objects(task, what)?, Resolved::Present(objects) if
                    objects.iter().any(|&id| txn.current(id).is_ok_and(Object::present_on_battlefield)))
        }
        // CR 406.3: only a card exiled face down is looked at.
        Evaluated::LetLook { what, .. } => {
            matches!(txn.evaluated_objects(task, what)?, Resolved::Present(objects) if
                    objects.iter().any(|&id| (txn.current(id)).is_ok_and(|o| o.exiled_face_down.is_some())))
        }
        // CR 701.12a: only a whole exchange can happen.
        Evaluated::ExchangeControl { what } => {
            exchange_control::exchanged_control(txn, task, what)?.is_some()
        }
        // CR 506.4: a permanent in combat can still leave it.
        Evaluated::ClearStatus {
            what,
            status: kir::ClearedStatus::Combat,
        } => {
            matches!(txn.evaluated_objects(task, what)?, Resolved::Present(objects) if
                    objects.iter().any(|&id| combat::in_combat(txn, id)))
        }
        // CR 701.3d: only something attached can become unattached.
        Evaluated::ClearStatus {
            what,
            status: kir::ClearedStatus::Attachment,
        } => {
            matches!(txn.evaluated_objects(task, what)?, Resolved::Present(objects) if
                    objects.iter().any(|&id| attachments::attached(txn, id)))
        }
        // CR 701.27d-g: a member can still turn over.
        Evaluated::ChangeFace { what, to } => !txn.turning_members(task, what, to)?.is_empty(),
        Evaluated::Destroy { what, .. } => {
            let Resolved::Present(objects) = txn.evaluated_objects(task, what)? else {
                return Ok(false);
            };
            for object in objects {
                // CR 702.26b: a phased-out permanent can't be destroyed.
                if txn
                    .current(object)
                    .is_ok_and(|o| o.present_on_battlefield())
                    && !txn.has_keyword(object, KeywordAbility::Indestructible)?
                {
                    return Ok(true);
                }
            }
            false
        }
        Evaluated::Permit {
            permit: Permit { cards: what, .. },
            ..
        }
        | Evaluated::Play {
            permit: Permit { cards: what, .. },
        }
        | Evaluated::CopyCard { what, .. } => {
            matches!(txn.evaluated_objects(task, what)?, Resolved::Present(objects) if !objects.is_empty())
        }
        Evaluated::Counter { .. }
        | Evaluated::Shuffle { .. }
        | Evaluated::PartitionLibrary { .. } => true,
        Evaluated::Sacrifice { player, .. } => {
            let Resolved::Present(players) = txn.evaluated_players(task, player)? else {
                return Ok(false);
            };
            // CR 608.2d: too few permanents make a counted sacrifice impossible.
            let needed = amount.unwrap_or_else(|| Quantity::from(1));
            let mut any = false;
            for player in players {
                let held = txn.kernel_sacrifice_candidates(task, &operands, player)?;
                any |= Quantity::from(held.len() as i64) >= needed;
            }
            any
        }
    })
}

fn stage_player_action_draws(
    txn: &mut RulesTxn,
    task: Task,
    signature: &VerbSignature,
    amount: &Amount,
    members: Vec<(PlayerId, Task)>,
) -> Result<(), String> {
    // CR 608.2h, 121.2c: every member's count is read, in APNAP
    // order, before the first of them draws; each member then
    // completes all its draws before the next begins. A member whose
    // count is 0 draws nothing at its turn.
    let mut staged = Vec::with_capacity(members.len());
    for (player, mut member) in members {
        let total = member_draw_count(txn, &member, signature, amount)?;
        member.stage = Stage::Step(StepProgress::Sequence {
            players: vec![PlayerDrawAttempts {
                player,
                attempted: Quantity::zero(),
                failed: Quantity::zero(),
            }],
            at: 0,
            total,
            chosen: Vec::new(),
            settled_counts: vec![None],
            result: StepResult {
                amount: Some(Quantity::zero()),
                ..StepResult::default()
            },
            last: None,
        });
        staged.push(member);
    }
    txn.schedule(task.resume, staged.into_iter())
}

/// CR 608.2c, 608.2f, 608.2h: the number of each live player member, read in
/// turn order before any of them acts. `None` where all have the same one.
fn member_counts(
    txn: &RulesTxn,
    task: &Task,
    quantity: &OperandSlot,
    operands: &Evaluated<'_>,
) -> Result<Option<PlayerCounts>, String> {
    let (Evaluated::PlayerAmount { player, .. }
    | Evaluated::Discard { player, .. }
    | Evaluated::Sacrifice { player, .. }) = operands
    else {
        return Ok(None);
    };
    let Some(amount) = operands.amount().filter(|n| n.as_fixed().is_none()) else {
        return Ok(None);
    };
    let Some(members) = txn.player_action_members(task)? else {
        return Ok(None);
    };
    let mut counts = vec![];
    for (_, member) in members {
        let read = txn.number(&member, amount)?;
        let Some(each) = RulesTxn::present_operand(quantity, read)? else {
            continue;
        };
        let each = quantity_rule(quantity, each)?;
        if let Resolved::Present(players) = txn.evaluated_players(&member, player)? {
            counts.extend(players.into_iter().map(|player| (player, each.clone())));
        }
    }
    Ok(Some(counts))
}

/// One simultaneous action in which each player has their own number. A
/// player whose number is 0 does nothing.
fn perform_counts(
    txn: &mut RulesTxn,
    task: Task,
    signature: &VerbSignature,
    counts: PlayerCounts,
    empty: InstructionOutcome,
    block: u32,
) -> Result<(), String> {
    let result = StepResult {
        amount: Some(Quantity::zero()),
        ..StepResult::default()
    };
    match signature.verb {
        EvaluatedVerb::Mill => {
            let mut counts = counts;
            counts.retain(|(_, count)| !count.is_zero());
            if counts.is_empty() {
                return txn.complete_evaluated(&task, Some(result), [empty]);
            }
            txn.perform_mill(&task, counts, block)
        }
        EvaluatedVerb::Discard => {
            let random = matches!(
                txn.node_at(&task)?.0.verb(),
                Some(Verb::Discard { random: true, .. })
            );
            txn.begin_discard(task, counts, random, block)
        }
        EvaluatedVerb::Sacrifice => {
            perform::collect::ask_sacrifices(txn, task, counts, empty, result)
        }
        EvaluatedVerb::GainLife | EvaluatedVerb::LoseLife | EvaluatedVerb::SetLife => {
            let changes: Vec<_> = (counts.into_iter())
                .flat_map(|(player, each)| life_changes(txn, signature.verb, vec![player], &each))
                .collect();
            if changes.is_empty() {
                return txn.complete_evaluated(&task, Some(result), [empty]);
            }
            commit_life_changes(txn, &task, signature.verb, changes, result, block)
        }
        _ => Err("unsupported number for each player".into()),
    }
}

fn dispatch_player_amount(
    txn: &mut RulesTxn,
    task: Task,
    signature: &VerbSignature,
    players: Vec<PlayerId>,
    amount: Quantity,
    result: StepResult,
    block: u32,
) -> Result<(), String> {
    match signature.distribution {
        Distribution::EachSimultaneous if signature.verb == EvaluatedVerb::Mill => {
            let counts = players.into_iter().map(|p| (p, amount.clone())).collect();
            txn.perform_mill(&task, counts, block)
        }
        Distribution::EachSimultaneous if signature.verb == EvaluatedVerb::ExileLibraryTop => {
            txn.perform_library_exile(&task, players, &amount, block)
        }
        Distribution::EachSequential => {
            txn.begin_draw_sequence(task, players, amount, Vec::new(), result)
        }
        _ => Err("unsupported evaluated distribution".into()),
    }
}

fn evaluate_step(txn: &mut RulesTxn, task: Task, verb: &Verb, block: u32) -> Result<(), String> {
    let (signature, operands) = verb.row().evaluated.ok_or("missing verb signature")?;
    if let Verb::Draw { amount, .. } = verb
        && let Some(members) = txn.player_action_members(&task)?
    {
        return stage_player_action_draws(txn, task, signature, amount, members);
    }
    if let Evaluated::Tokens { .. } = operands {
        return perform::perform_tokens(txn, &task, operands, block);
    }
    if let Evaluated::PartitionLibrary {
        player,
        amount,
        destination,
    } = operands
    {
        return txn.begin_partition(task, player, amount, destination);
    }
    if let Evaluated::Move { what, to } = operands {
        return txn.begin_move(task, what, to, block);
    }
    if let Evaluated::Shuffle { player, except } = operands {
        return txn.evaluate_shuffle(task, player, except, block);
    }
    if let Evaluated::CopyCard { what, count } = operands {
        return perform::perform_card_copies(txn, &task, what, count, block);
    }
    if let Evaluated::Play { permit } = operands {
        return txn.begin_plays(task, permit);
    }
    if let Evaluated::Permit { permit, until } = operands {
        return txn.grant_play(task, (permit, until), block);
    }
    if let Evaluated::LetLook { what, who } = operands {
        if let (Resolved::Present(cards), Resolved::Present(players)) = (
            txn.evaluated_objects(&task, what)?,
            txn.evaluated_players(&task, who)?,
        ) {
            for card in cards {
                for &player in &players {
                    linked_returns::allow_look(txn, card, player);
                }
            }
        }
        let done = InstructionOutcome::Effect { actual: None };
        return txn.complete_evaluated(&task, None, [done]);
    }
    if let Evaluated::ExchangeControl { what } = operands {
        // A lone instruction is performed without its task running.
        txn.install_kernel(task.clone());
        let outcome = exchange_control::exchange_control(txn, &task, what, block)?;
        return txn.complete_evaluated(&task, None, [outcome]);
    }
    if let Evaluated::TapStatus { what, tap } = operands {
        let objects = match txn.evaluated_objects(&task, what)? {
            Resolved::Present(objects) => objects,
            Resolved::Absent(_) => {
                return txn.complete_evaluated(
                    &task,
                    None,
                    [InstructionOutcome::Effect { actual: None }],
                );
            }
        };
        return kernel_tap_objects(txn, &task, objects, tap, block);
    }
    if matches!(
        operands,
        Evaluated::PhaseOut { .. }
            | Evaluated::ClearStatus { .. }
            | Evaluated::ChangeFace { .. }
            | Evaluated::Counter { .. }
            | Evaluated::Destroy { .. }
    ) {
        return txn.evaluate_procedure(task, operands, block);
    }
    // CR 701.10e, 701.34a: each holder's kinds say how many it gets.
    if matches!(operands, Evaluated::ExistingCounters { .. }) {
        let empty = InstructionOutcome::Effect { actual: None };
        return txn.perform_step(task, signature, &operands, Quantity::zero(), block, empty);
    }
    let quantity = signature
        .slots
        .iter()
        .find(|slot| slot.quantity.is_some())
        .ok_or("invalid evaluated signature")?;
    let empty_outcome = match signature.verb {
        EvaluatedVerb::GainLife | EvaluatedVerb::LoseLife | EvaluatedVerb::SetLife => {
            InstructionOutcome::Life { actual: None }
        }
        EvaluatedVerb::Damage => InstructionOutcome::Damage { actual: None },
        _ => InstructionOutcome::Effect { actual: None },
    };
    if let Some(counts) = member_counts(txn, &task, quantity, &operands)? {
        return perform_counts(txn, task, signature, counts, empty_outcome, block);
    }
    let amount = match operands.amount() {
        Some(amount) => txn.number(&task, amount)?,
        // A whole-zone action has no quantity operand.
        None => Resolved::Present(Quantity::zero()),
    };
    let Some(amount) = RulesTxn::present_operand(quantity, amount)? else {
        return txn.complete_evaluated(&task, None, [empty_outcome]);
    };
    let amount = quantity_rule(quantity, amount)?;
    let Evaluated::PlayerAmount { player, .. } = operands else {
        return txn.perform_step(task, signature, &operands, amount, block, empty_outcome);
    };
    let recipient = &signature.slots[0];
    let Some(players) =
        RulesTxn::present_operand(recipient, txn.evaluated_players(&task, player)?)?
    else {
        return txn.complete_evaluated(&task, None, [empty_outcome]);
    };
    let result = StepResult {
        amount: Some(Quantity::zero()),
        ..StepResult::default()
    };
    if matches!(
        signature.verb,
        EvaluatedVerb::GainLife | EvaluatedVerb::LoseLife | EvaluatedVerb::SetLife
    ) {
        if let [player] = players.as_slice()
            && let Some(link @ 1) = txn.instruction_link()?
        {
            txn.keep_player(link, *player)?;
        }
        let changes = life_changes(txn, signature.verb, players, &amount);
        if changes.is_empty() {
            return txn.complete_evaluated(&task, Some(result), [empty_outcome]);
        }
        return commit_life_changes(txn, &task, signature.verb, changes, result, block);
    }
    if amount == Quantity::zero() || players.is_empty() {
        return txn.complete_evaluated(&task, Some(result), [empty_outcome]);
    }
    dispatch_player_amount(txn, task, signature, players, amount, result, block)
}

/// CR 107.1b: read a signed statistic and apply the quantity rule at use.
/// CR 608.2h: one member's draw count, read once before any member draws.
/// An absent count draws nothing.
pub(in crate::engine::kir::control::evaluated) fn member_draw_count(
    txn: &RulesTxn,
    member: &Task,
    signature: &mtg_contracts::kir::VerbSignature,
    amount: &Amount,
) -> Result<Quantity, String> {
    let quantity = signature
        .slots
        .iter()
        .find(|slot| slot.quantity.is_some())
        .ok_or("invalid evaluated signature")?;
    let read = txn.number(member, amount)?;
    match RulesTxn::present_operand(quantity, read)? {
        Some(count) => quantity_rule(quantity, count),
        None => Ok(Quantity::zero()),
    }
}

fn quantity_rule(quantity: &OperandSlot, amount: Quantity) -> Result<Quantity, String> {
    match quantity.quantity {
        Some(QuantityDomain::NonNegative | QuantityDomain::Positive) => {
            Ok(amount.max(Quantity::zero()))
        }
        // CR 107.1b: the effect sets a life total.
        Some(QuantityDomain::Signed) => Ok(amount),
        None => Err("invalid evaluated quantity policy".into()),
    }
}

/// CR 119.3, 119.5: the change `verb` makes to each player's life total,
/// none where it stays the same. A set total is compared with each player's
/// own, so one instruction can hold gains and losses.
fn life_changes(
    txn: &RulesTxn,
    verb: EvaluatedVerb,
    players: Vec<PlayerId>,
    amount: &Quantity,
) -> Vec<ProposedEvent> {
    let change = |player: PlayerId| {
        let amount = amount.clone();
        match verb {
            EvaluatedVerb::SetLife => exchange_life::life_change(
                player,
                &txn.state.rules.players[usize::from(player.0)].life,
                &amount,
            ),
            _ if amount == Quantity::zero() => None,
            EvaluatedVerb::GainLife => Some(ProposedEvent::GainLife { player, amount }),
            _ => Some(ProposedEvent::LoseLife { player, amount }),
        }
    };
    players.into_iter().filter_map(change).collect()
}

/// CR 119.3, 608.2f: each player's life change, all in one event.
fn commit_life_changes(
    txn: &mut RulesTxn,
    task: &Task,
    verb: EvaluatedVerb,
    proposed: Vec<ProposedEvent>,
    result: StepResult,
    block: u32,
) -> Result<(), String> {
    let group = match proposed.as_slice() {
        [only] => EventGroup::Occurrence {
            proposed: only.clone(),
        },
        _ => EventGroup::Simultaneous {
            occurrences: proposed,
        },
    };
    let cause = txn.instruction_cause(txn.kernel_root()?, block)?;
    let batch = if verb == EvaluatedVerb::SetLife {
        publish::table_events::commit_set_life(txn, cause, group)?
    } else {
        txn.commit_batch(cause, group)?
    };
    let mut result = result;
    let mut outcomes = Vec::new();
    for event in batch.occurrences {
        result.events.push(event.id);
        match &event.actual {
            EventFacts {
                life: Some(change), ..
            } => {
                result.players.push(change.player);
                result
                    .amount
                    .as_mut()
                    .expect("life projection")
                    .add(&change.amount());
            }
            EventFacts {
                prevented: true, ..
            } => {}
            _ => return Err("unexpected life change receipt".into()),
        }
        outcomes.push(InstructionOutcome::Life {
            actual: Some(event.actual),
        });
    }
    txn.complete_evaluated(task, Some(result), outcomes)
}

fn kernel_tap_objects(
    txn: &mut RulesTxn,
    task: &Task,
    objects: Vec<ObjectId>,
    tap: bool,
    source_block: u32,
) -> Result<(), String> {
    let mut occurrences = Vec::new();
    let mut named = BTreeSet::new();
    for object in objects {
        let Ok(current) = txn.current(object) else {
            continue;
        };
        if !current.present_on_battlefield() || !named.insert(object) {
            continue;
        }
        if current.tapped != tap {
            occurrences.push(if tap {
                ProposedEvent::Tap { object }
            } else {
                ProposedEvent::Untap { object }
            });
        }
    }
    let mut changed = 0i64;
    if !occurrences.is_empty() {
        let batch = txn.commit_batch(
            txn.instruction_cause(txn.kernel_root()?, source_block)?,
            EventGroup::Simultaneous { occurrences },
        )?;
        // CR 701.26a-b: count committed status changes, never the offered pool.
        for receipt in batch.occurrences {
            changed += i64::from(receipt.actual.tapped == Some(tap));
        }
    }
    // CR 608.2c: "those creatures" are all the step named, also one whose
    // status was already so.
    let named: Vec<ObjectId> = named.into_iter().collect();
    let mut result = battlefield_result(txn, &named)?;
    result.amount = Some(Quantity::from(changed));
    txn.complete_evaluated(
        task,
        Some(result),
        [InstructionOutcome::Effect { actual: None }],
    )
}
