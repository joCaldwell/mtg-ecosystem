//! Object, player, value, inspected, and vote choice stepping and binding.

use std::collections::BTreeSet;

use mtg_contracts::kir::{
    Amount, ChoiceDomain, ChosenValue, Node, PlayerExpr, Pred, SetExpr, StepDecision, ValueDomain,
    ZoneExpr,
};

use super::super::{
    AskKind, Binding, CoinFlip, Frame, Shown, Stage, Task, attach, evaluated, queries,
};
use super::step_kernel_task;
use crate::engine::{Candidate, ObjectId, PlayerId, Quantity, RulesTxn, Zone, publish};

impl RulesTxn {
    /// CR 608.2d, 800.4a: a departure can change the entire mandatory domain.
    #[inline]
    pub(in crate::engine) fn refresh_action_choice(&mut self) -> Result<(), String> {
        refresh_action_choice(self)
    }
}

/// CR 701.54a: the choice an action that chooses an object makes itself.
fn choosing_for_action(txn: &RulesTxn, task: &Task) -> Result<bool, String> {
    let Frame::Kernel { task: parent } = txn.saved_frame(task.resume)? else {
        return Ok(false);
    };
    Ok(matches!(parent.stage, Stage::FinishPlayerAction { .. })
        && matches!(txn.node_at(parent)?.0, Node::Perform { action, .. } if action.chooses_object()))
}

fn refresh_action_choice(txn: &mut RulesTxn) -> Result<(), String> {
    let Frame::Kernel { task } = &txn.state.rules.frame else {
        return Ok(());
    };
    if !matches!(task.stage, Stage::Ask(AskKind::Pick { .. })) || !choosing_for_action(txn, task)? {
        return Ok(());
    }
    let mut task = task.as_ref().clone();
    txn.rules_mut().pending = None;
    task.stage = Stage::Run;
    step_kernel_task(txn, task)
}

/// CR 608.2d: rederive the exact public pick, including order and
/// the live chooser. A forced pick would already have been bound.
pub(in crate::engine::kir::control) fn current_pick(
    txn: &RulesTxn,
    task: &Task,
    node: &Node,
) -> Result<bool, String> {
    let Some((chooser, remaining, 1, 1)) = task.object_pick() else {
        return Ok(false);
    };
    if let Node::Choose {
        domain: ChoiceDomain::Objects { set, .. },
        ..
    } = node
        && forced_pick(txn, set, remaining)?
    {
        return Ok(false);
    }
    let Some((player, objects)) = attach::pick(txn, task, node)? else {
        return Ok(false);
    };
    Ok(player == chooser && ordered(txn, player, objects) == remaining)
}

/// A pick of one among exactly one object has one answer, made without
/// asking: an earlier step's live result ("it", CR 701.3a, 608.2c), or an
/// object every player sees (CR 400.2): on the battlefield or stack, or face
/// up in another public zone (CR 708.2). One card in a hand or library is
/// still asked, as `PickInspected` asks one question (engine invariant).
fn forced_pick(txn: &RulesTxn, from: &SetExpr, objects: &[ObjectId]) -> Result<bool, String> {
    let [object] = objects else {
        return Ok(false);
    };
    if matches!(from, SetExpr::Past { .. }) {
        return Ok(true);
    }
    // A stale candidate (its player left) has no answer to force.
    let Ok(current) = txn.current(*object) else {
        return Ok(false);
    };
    Ok(match current.zone {
        Zone::Battlefield | Zone::Stack => true,
        Zone::Hand { .. } | Zone::Library { .. } => false,
        _ => !txn.is_face_down(*object),
    })
}

/// CR 402.3: whether to ask a pick from a hand, `None` for any other pick:
/// whenever the hand holds a card that may stay, even if none fits. Skipping
/// the question would tell every other player what the hand holds.
pub(in crate::engine::kir::control) fn hidden_pick(
    txn: &RulesTxn,
    task: &Task,
    from: &SetExpr,
    candidates: usize,
    minimum: usize,
) -> Result<Option<bool>, String> {
    let SetExpr::Matching {
        zone: zone @ ZoneExpr::Hand { .. },
        ..
    } = from
    else {
        return Ok(None);
    };
    let hand = SetExpr::Matching {
        zone: zone.clone(),
        filter: Pred::default(),
    };
    let held = txn.control_objects(task, &hand)?.len();
    Ok(Some(
        held > 0 && (minimum < candidates || candidates < held),
    ))
}

/// CR 609.3: take as many as possible when fewer objects qualify.
pub(in crate::engine::kir::control) fn capped(n: &Quantity, available: usize) -> usize {
    (n.to_u32().unwrap_or(u32::MAX) as usize).min(available)
}

/// Public object choices use the viewer's handle order. An object that came
/// back while the choice was open has no handle until this step is published;
/// the question asked then is ordered again.
pub(in crate::engine::kir::control) fn ordered(
    txn: &RulesTxn,
    player: PlayerId,
    objects: Vec<ObjectId>,
) -> Vec<ObjectId> {
    let mut candidates = objects
        .into_iter()
        .map(|object| (txn.object_handle_id(player, object).ok(), object))
        .collect::<Vec<_>>();
    candidates.sort_by(|left, right| left.0.cmp(&right.0));
    candidates.into_iter().map(|(_, object)| object).collect()
}

/// CR 701.38a: every seat in turn order, from `starting`.
pub(super) fn vote_order(starting: PlayerId) -> impl Iterator<Item = PlayerId> {
    (0..4).map(move |offset| PlayerId((starting.0 + offset) % 4))
}

/// CR 700.3, 701.20e: one answer picks a subset, either privately
/// looked at or an entire public pile. Recovery verifies the same scope.
pub(super) fn inspected_pick(task: &Task, node: &Node, pool: u32) -> bool {
    match task.bindings.get(&pool) {
        Some(Binding::Inspected {
            shown_to: Shown::Only(_),
            ..
        }) => true,
        Some(Binding::Inspected {
            shown_to: Shown::All,
            ..
        }) => node.pile_partition().is_some(),
        _ => false,
    }
}

pub(super) fn step_object_pick_answer(
    txn: &mut RulesTxn,
    mut task: Task,
    node: &Node,
) -> Result<(), String> {
    let Some((chooser, remaining, minimum, maximum)) = task.object_pick() else {
        return Err("missing public object choice".into());
    };
    // A concession may remove a candidate or change the Equipment's
    // controller. Rebuild the question without consuming a stale answer.
    if node.attachment_operands().is_some() && !current_pick(txn, &task, node)? {
        txn.rules_mut().pending = None;
        task.stage = Stage::Run;
        txn.install_kernel(task);
        return Ok(());
    }
    let pending = txn.rules_mut().pending.take();
    if !txn.is_live(chooser) {
        return departed_choice(txn, task);
    }
    let Node::Choose { var, .. } = node else {
        return Err("missing choose node".into());
    };
    let (offered, min, max) = queries::offered_pick(txn, &task, node, remaining, minimum, maximum)?;
    if offered.is_empty() && !node.card_pick().is_some_and(|pick| pick.hidden()) {
        if choosing_for_action(txn, &task)? {
            return txn.return_kernel(task.resume);
        }
        return bind_pick(txn, task, *var, vec![]);
    }
    let objects = pending.ok_or("missing public object choice")?.objects()?;
    if !(min..=max).contains(&objects.len())
        || objects.iter().collect::<BTreeSet<_>>().len() != objects.len()
        || objects.iter().any(|o| !offered.contains(o))
    {
        return Err("invalid public object choice".into());
    }
    bind_pick(txn, task, *var, objects)
}

pub(super) fn step_vote_answer(
    txn: &mut RulesTxn,
    mut task: Task,
    node: &Node,
) -> Result<(), String> {
    let Stage::Ask(AskKind::Vote {
        ref mut remaining,
        record,
    }) = task.stage
    else {
        return Err("missing vote".into());
    };
    let input = txn.rules_mut().pending.take();
    let voter = remaining.remove(0);
    // CR 800.4a: a voter who has left the game casts no ballot.
    if txn.is_live(voter) {
        let input = input.ok_or("missing vote")?;
        let Candidate::Instruction { index } = input.one()? else {
            return Err("expected a vote for one word".into());
        };
        txn.cast_ballot(record, voter, u32::from(*index))?;
    }
    if !remaining.is_empty() {
        txn.install_kernel(task);
        return Ok(());
    }
    let Node::Choose { var, .. } = node else {
        return Err("missing vote node".into());
    };
    // CR 701.38a: the vote's instructions read its finished tally.
    let ballots = txn
        .ballots(record)?
        .iter()
        .map(|ballot| (ballot.voter, ballot.choice))
        .collect();
    let mut child = task.child(0);
    child
        .bindings
        .insert(*var, Binding::Ballots { record, ballots });
    txn.install_kernel(child);
    Ok(())
}

pub(super) fn step_value_answer(
    txn: &mut RulesTxn,
    task: Task,
    node: &Node,
    chooser: PlayerId,
) -> Result<(), String> {
    let input = txn.rules_mut().pending.take();
    if !txn.is_live(chooser) {
        return departed_choice(txn, task);
    }
    if let Node::Choose {
        domain: ChoiceDomain::Instructions { options },
        ..
    } = node
    {
        // CR 609.3: if no option remains, resume the enclosing
        // sequence or iteration without requiring an answer.
        let possible = txn.possible_options(&task, options)?;
        if possible.is_empty() {
            return txn.return_kernel(task.resume);
        }
        let input = input.ok_or("missing value decision")?;
        let Candidate::Instruction { index } = input.one()? else {
            return Err("expected an instruction option".into());
        };
        // CR 608.2d: the answer is one of the options offered.
        if !possible.contains(index) {
            return Err("instruction option not possible".into());
        }
        if node.pile_pair().is_some()
            && let Some(events) = &mut txn.table_events
        {
            events.push(publish::table_events::Beat::PileChosen(chooser, *index));
        }
        let child = task.child(u32::from(*index) + 1);
        txn.install_kernel(child);
        return Ok(());
    }
    let Node::Choose {
        var,
        domain: ChoiceDomain::Value { kind },
        ..
    } = node
    else {
        return Err("missing value choice node".into());
    };
    let input = input.ok_or("missing value decision")?;
    let value = if let ValueDomain::Colors { .. } = kind {
        ChosenValue::Colors {
            colors: input.colors()?,
        }
    } else {
        match input.one()? {
            Candidate::CreatureType { kind } => ChosenValue::CreatureType { kind: *kind },
            Candidate::BasicLandType { kind } => ChosenValue::BasicLandType { kind: *kind },
            Candidate::CounterKind { counter } if task.movable_kinds(txn)?.contains(counter) => {
                ChosenValue::CounterKind {
                    counter: counter.clone(),
                }
            }
            Candidate::CardType { kind } => ChosenValue::CardType { kind: *kind },
            _ => return Err("expected a chosen value".into()),
        }
    };
    if !value.within(kind) {
        return Err("chosen value outside its domain".into());
    }
    let mut child = task.child(0);
    child.bindings.insert(*var, Binding::Value(value));
    txn.install_kernel(child);
    Ok(())
}

pub(super) fn step_pick_players_answer(
    txn: &mut RulesTxn,
    task: Task,
    node: &Node,
) -> Result<(), String> {
    let Stage::Ask(AskKind::PickPlayers {
        chooser,
        ref candidates,
        minimum,
        maximum,
    }) = task.stage
    else {
        return Err("missing player choice".into());
    };
    let input = txn.rules_mut().pending.take();
    if !txn.is_live(chooser) {
        return txn.return_kernel(task.resume);
    }
    let offered: Vec<_> = candidates
        .iter()
        .copied()
        .filter(|player| txn.is_live(*player))
        .collect();
    let chosen = if offered.is_empty() {
        vec![]
    } else {
        input.ok_or("missing player choice")?.players()?
    };
    let maximum = maximum.min(offered.len());
    if chosen.len() < minimum.min(maximum)
        || chosen.len() > maximum
        || chosen.iter().collect::<BTreeSet<_>>().len() != chosen.len()
        || chosen.iter().any(|player| !offered.contains(player))
    {
        return Err("invalid kernel player choice".into());
    }
    let Node::Choose { var, .. } = node else {
        return Err("missing choose node".into());
    };
    // Bind in the offer's (APNAP) order, not the answer's.
    let chosen = offered
        .into_iter()
        .filter(|player| chosen.contains(player))
        .collect();
    let mut child = task.child(0);
    child.bindings.insert(*var, Binding::Players(chosen));
    txn.install_kernel(child);
    Ok(())
}

pub(super) fn step_pick_inspected_answer(
    txn: &mut RulesTxn,
    task: Task,
    node: &Node,
) -> Result<(), String> {
    let Stage::Ask(AskKind::PickInspected {
        chooser,
        ref eligible,
        minimum,
        maximum,
    }) = task.stage
    else {
        return Err("missing inspected choice".into());
    };
    let input = txn.rules_mut().pending.take();
    if !txn.is_live(chooser) {
        return departed_choice(txn, task);
    }
    // CR 800.4a: when every inspected card has left the game, nothing
    // is asked and nothing is chosen.
    let asked = txn.still_offered(&task)?;
    let chosen = if asked {
        input.ok_or("missing inspected choice")?.objects()?
    } else {
        vec![]
    };
    let offered = txn.inspected_offer(eligible);
    let maximum = maximum.min(offered.len());
    if chosen.len() < minimum.min(maximum)
        || chosen.len() > maximum
        || chosen.iter().collect::<BTreeSet<_>>().len() != chosen.len()
        || chosen.iter().any(|object| !offered.contains(object))
    {
        return Err("invalid inspected choice".into());
    }
    let Node::Choose {
        var,
        domain:
            ChoiceDomain::Objects {
                set: SetExpr::Revealed { var: pool, .. },
                ..
            },
        ..
    } = node
    else {
        return Err("missing inspected choice node".into());
    };
    let Some(Binding::Inspected { shown_to, .. }) = task.bindings.get(pool) else {
        return Err("missing inspected pool binding".into());
    };
    if asked && node.pile_partition().is_some() {
        publish::table_events::push_piles(txn, chooser, *shown_to, &offered, &chosen)?;
    }
    // CR 701.20e: the chosen cards stay shown as their pool was, in
    // the order they were looked at.
    let binding = Binding::Inspected {
        cards: eligible
            .iter()
            .copied()
            .filter(|object| chosen.contains(object))
            .collect(),
        shown_to: *shown_to,
    };
    let mut child = task.child(0);
    child.bindings.insert(*var, binding);
    txn.install_kernel(child);
    Ok(())
}

pub(super) fn step_coin_flip_choice(
    txn: &mut RulesTxn,
    task: Task,
    node: &Node,
    var: u32,
    player: &PlayerExpr,
    called: bool,
) -> Result<(), String> {
    let Some(player) = txn.chooser(&task, player)? else {
        return txn.return_kernel(task.resume);
    };
    let (heads, call) = txn.flip_coin(player, called)?;
    let landed = if heads {
        mtg_view::CoinFace::Heads
    } else {
        mtg_view::CoinFace::Tails
    };
    // CR 705.2: a called flip is won exactly when it lands on the call.
    let flip = CoinFlip {
        heads,
        call,
        won: call.map(|call| call == landed),
    };
    txn.record_coin_flip(player, flip.public())?;
    if node.called_choice() {
        evaluated::record_number(txn, &task, flip.reading())?;
    }
    let mut child = task.child(0);
    child.bindings.insert(var, Binding::Coin(flip));
    txn.install_kernel(child);
    Ok(())
}

pub(super) fn step_vote_choice(
    txn: &mut RulesTxn,
    mut task: Task,
    starting: &PlayerExpr,
    words: &[String],
) -> Result<(), String> {
    let [starting] = txn.control_players(&task, starting)?[..] else {
        return Err("a vote starts with one player".into());
    };
    let remaining: Vec<_> = vote_order(starting)
        .filter(|voter| txn.is_live(*voter))
        .collect();
    if remaining.is_empty() {
        return Err("a vote has no voter".into());
    }
    let record = txn.begin_vote(words.to_vec())?;
    task.stage = Stage::Ask(AskKind::Vote { remaining, record });
    txn.install_kernel(task);
    Ok(())
}

pub(super) fn step_value_choice(
    txn: &mut RulesTxn,
    mut task: Task,
    chooser: &PlayerExpr,
    domain: &ChoiceDomain,
) -> Result<(), String> {
    let Some(chooser) = txn.chooser(&task, chooser)? else {
        return txn.return_kernel(task.resume);
    };
    // CR 608.2d: with no possible option, the choice does nothing.
    if let ChoiceDomain::Instructions { options } = domain
        && txn.possible_options(&task, options)?.is_empty()
    {
        return txn.return_kernel(task.resume);
    }
    if matches!(
        domain,
        ChoiceDomain::Value {
            kind: ValueDomain::CounterKind
        }
    ) && task.movable_kinds(txn)?.is_empty()
    {
        return txn.return_kernel(task.resume);
    }
    task.stage = Stage::Ask(AskKind::Value { chooser });
    txn.install_kernel(task);
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub(super) fn step_object_choice(
    txn: &mut RulesTxn,
    mut task: Task,
    node: &Node,
    var: u32,
    chooser: &PlayerExpr,
    from: &SetExpr,
    minimum: &Amount,
    maximum: &Amount,
) -> Result<(), String> {
    let (player, mut objects) = if node.attachment_operands().is_some() {
        let Some(pick) = attach::pick(txn, &task, node)? else {
            return txn.return_kernel(task.resume);
        };
        pick
    } else {
        let Some(player) = txn.chooser(&task, chooser)? else {
            return skip_pick(txn, task);
        };
        (player, txn.control_objects(&task, from)?)
    };
    if objects.is_empty() && choosing_for_action(txn, &task)? {
        return txn.return_kernel(task.resume);
    }
    if !matches!(from, SetExpr::Revealed { .. }) {
        objects = ordered(txn, player, objects);
    }
    let single = minimum.as_fixed() == Some(&Quantity::from_u64(1))
        && maximum.as_fixed() == Some(&Quantity::from_u64(1));
    let min = txn.control_amount(&task, minimum)?;
    let max = txn.control_amount(&task, maximum)?;
    if min.is_negative() || max < min {
        return Err("invalid kernel choice bounds".into());
    }
    let (min, max) = (capped(&min, objects.len()), capped(&max, objects.len()));
    // CR 700.3, 701.20e: one question forms a public pile or
    // selects among privately seen cards, however many qualify.
    if let SetExpr::Revealed {
        var: pool, except, ..
    } = from
        && inspected_pick(&task, node, *pool)
        && !txn
            .revealed_objects(&task, *pool, &Pred::default(), *except)?
            .is_empty()
    {
        task.stage = Stage::Ask(AskKind::PickInspected {
            chooser: player,
            eligible: objects,
            minimum: min,
            maximum: max,
        });
        txn.install_kernel(task);
        return Ok(());
    }
    // CR 401.4: taking the whole hand still leaves its order to choose.
    let ordered = max > 1 && node.card_pick().is_some_and(|pick| pick.ordered());
    let forced = match hidden_pick(txn, &task, from, objects.len(), min)? {
        _ if ordered => false,
        Some(asked) => !asked,
        None => {
            max == 0
                || (single && forced_pick(txn, from, &objects)?)
                || (!single && min == objects.len())
        }
    };
    if forced {
        if max == 0 {
            objects.clear();
        }
        bind_pick(txn, task, var, objects)?;
    } else {
        task.stage = Stage::Ask(AskKind::Pick {
            chooser: player,
            remaining: objects,
            minimum: min,
            maximum: max,
        });
        txn.install_kernel(task);
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub(super) fn step_player_choice(
    txn: &mut RulesTxn,
    mut task: Task,
    var: u32,
    chooser: &PlayerExpr,
    players: &PlayerExpr,
    minimum: &Amount,
    maximum: &Amount,
) -> Result<(), String> {
    let Some(player) = txn.chooser(&task, chooser)? else {
        return txn.return_kernel(task.resume);
    };
    let candidates: Vec<_> = txn
        .control_players(&task, players)?
        .into_iter()
        .filter(|player| txn.is_live(*player))
        .collect();
    let min = txn.control_amount(&task, minimum)?;
    let max = txn.control_amount(&task, maximum)?;
    if min.is_negative() || max < min {
        return Err("invalid kernel choice bounds".into());
    }
    let bound = |q: Quantity| (q.to_u32().unwrap_or(u32::MAX) as usize).min(candidates.len());
    let (minimum, maximum) = (bound(min), bound(max));
    // An empty domain offers nothing, and a domain whose every
    // candidate must be chosen has one answer; either is bound
    // without asking, in the offer's (APNAP) order.
    if candidates.is_empty() || maximum == 0 || minimum == candidates.len() {
        let chosen = if maximum == 0 { vec![] } else { candidates };
        let mut child = task.child(0);
        child.bindings.insert(var, Binding::Players(chosen));
        txn.install_kernel(child);
        return Ok(());
    }
    task.stage = Stage::Ask(AskKind::PickPlayers {
        chooser: player,
        candidates,
        minimum,
        maximum,
    });
    txn.install_kernel(task);
    Ok(())
}

/// CR 800.4g: the choice `task` asks of a player who has left the game. When the
/// controller chose that player from their opponents, and something is still
/// there to choose from, the controller chooses again among those left and that
/// one is asked. Any other choice is skipped: nearly always it is about what was
/// the player's own and left with them (CR 800.4a).
fn departed_choice(txn: &mut RulesTxn, mut task: Task) -> Result<(), String> {
    let Some(depth) = task.path().len().checked_sub(2) else {
        return skip_pick(txn, task);
    };
    let naming = queries::node_at_path(txn, &task.path()[..depth])?.0;
    let Some((chosen, member)) = naming.chosen_opponent_vars() else {
        return skip_pick(txn, task);
    };
    let offers = match txn.node_at(&task)?.0 {
        Node::Choose {
            domain: ChoiceDomain::Objects { set, .. },
            ..
        } => !txn.control_objects(&task, set)?.is_empty(),
        Node::Choose {
            domain: ChoiceDomain::Instructions { options },
            ..
        } => !txn.possible_options(&task, options)?.is_empty(),
        _ => true,
    };
    if !offers {
        return skip_pick(txn, task);
    }
    task.path.truncate(depth);
    task.iterations.pop();
    task.bindings.remove(&member);
    task.bindings.remove(&chosen);
    task.stage = Stage::Run;
    txn.install_kernel(task);
    Ok(())
}

/// CR 118.12, 800.4a: a player who left picks nothing, and "if you do" still
/// reads that.
fn skip_pick(txn: &mut RulesTxn, task: Task) -> Result<(), String> {
    if txn.node_at(&task)?.0.tap_choice().is_some() {
        txn.record_decision(&task, StepDecision::Declined)?;
    }
    txn.return_kernel(task.resume)
}

fn bind_pick(
    txn: &mut RulesTxn,
    task: Task,
    var: u32,
    selected: Vec<ObjectId>,
) -> Result<(), String> {
    let node = txn.node_at(&task)?.0;
    let taps = node.tap_choice().is_some();
    // CR 118.12: a pick no one was asked for had nothing to pick from.
    if node.decided_choice().is_some() {
        let decision = match &task.stage {
            _ if !selected.is_empty() => StepDecision::Accepted,
            Stage::Ask(_) => StepDecision::Declined,
            _ => StepDecision::Unable,
        };
        txn.record_decision(&task, decision)?;
    }
    // CR 107.1c: choosing zero performs no step.
    if taps && selected.is_empty() {
        return txn.return_kernel(task.resume);
    }
    // CR 701.54d: save the selection even when the designation already holds.
    if choosing_for_action(txn, &task)?
        && let Frame::Kernel { task: parent } = txn.saved_frame_mut(task.resume)?
        && let Stage::FinishPlayerAction { chosen, .. } = &mut parent.stage
    {
        let [object] = selected.as_slice() else {
            return Err("missing mandatory selection".into());
        };
        *chosen = Some(*object);
    }
    let mut child = task.child(0);
    // CR 701.20a, 701.20e: a choice among inspected cards keeps
    // them shown as its pool was.
    let binding = match txn.node_at(&task)?.0 {
        Node::Choose {
            domain:
                ChoiceDomain::Objects {
                    set: SetExpr::Revealed { var: pool, .. },
                    ..
                },
            ..
        } => match task.bindings.get(pool) {
            Some(Binding::Inspected { shown_to, .. }) => Binding::Inspected {
                cards: selected,
                shown_to: *shown_to,
            },
            _ => return Err("missing inspected pool binding".into()),
        },
        _ => Binding::Objects(selected),
    };
    child.bindings.insert(var, binding);
    txn.install_kernel(child);
    Ok(())
}
