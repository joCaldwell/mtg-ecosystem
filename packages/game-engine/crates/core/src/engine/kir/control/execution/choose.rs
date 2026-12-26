//! Object and inspected choice stepping and binding.

use std::collections::BTreeSet;

use mtg_contracts::kir::{
    Atom, ChoiceBy, ChoiceDomain, Node, Past, PlayerExpr, Pred, SetExpr, ShownCards, StepDecision,
};

use super::super::{
    AskKind, Asked, Binding, CoinFlip, Frame, Picked, Shown, Stage, Task, attach, choosing,
    evaluated, finding, queries,
};
use super::performable::whole_hand;
use super::{StepProgress, step_kernel_task};
use crate::engine::{ObjectId, PlayerId, Quantity, RulesTxn, Zone, chosen_cost, publish};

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
    // CR 608.2d, 800.4a: rebuild an unanswered choice whose legal pairs,
    // search limit or ordering player changed. Preserve picks already made.
    let restart = match &task.stage {
        Stage::Ask(AskKind::Pick { .. }) if choosing_for_action(txn, task)? => {
            let mut task = task.as_ref().clone();
            txn.rules_mut().pending = None;
            task.stage = Stage::Run;
            return step_kernel_task(txn, task);
        }
        Stage::Ask(AskKind::Pick {
            remaining,
            minimum,
            maximum,
            ..
        }) => {
            let node = txn.node_at(task)?.0;
            if task.finds(node)
                && node.found_together().is_none()
                && remaining.iter().all(|card| txn.current(*card).is_ok())
                && let Node::Choose { domain, .. } = node
            {
                finding::pick_bounds(txn, task, domain, remaining)? != (*minimum, *maximum)
            } else {
                !txn.still_offered(task)?
            }
        }
        Stage::Ask(AskKind::Optional { chooser }) => {
            !txn.is_live(*chooser) || !txn.still_offered(task)?
        }
        Stage::Step(StepProgress::Moves {
            controller: None,
            orders,
            ..
        }) if orders.is_empty() => task.library_order_ended(txn)?,
        _ => return Ok(()),
    };
    if restart {
        let task = task.as_ref().clone();
        txn.rules_mut().pending = None;
        return choose_again(txn, task);
    }
    Ok(())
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
        && forced_pick(txn, task, set, remaining)?
    {
        return Ok(false);
    }
    let Some((player, objects)) = attach::pick(txn, task, node)? else {
        return Ok(false);
    };
    Ok(player == chooser && ordered(txn, player, objects) == remaining)
}

/// CR 608.2d: the members of `from` that `node`'s choice may take now: none
/// that the action it is for can't affect.
pub(in crate::engine::kir::control) fn pickable(
    txn: &RulesTxn,
    task: &Task,
    node: &Node,
    from: &SetExpr,
) -> Result<Vec<ObjectId>, String> {
    let mut objects = txn.control_objects(task, from)?;
    if let (Node::Choose { var, .. }, Some(body)) = (node.unnamed(), node.done_to_pick()) {
        let mut child = task.child(0);
        let mut possible = vec![];
        for object in objects {
            (child.bindings).insert(*var, Binding::Objects(vec![object]));
            if txn.performable(&child, body)? {
                possible.push(object);
            }
        }
        objects = possible;
    }
    Ok(objects)
}

/// A pick of one among exactly one object has one answer, made without
/// asking: an earlier step's live result ("it", CR 701.3a, 608.2c), or an
/// object every player sees (CR 400.2): on the battlefield or stack, or face
/// up in another public zone (CR 708.2). One card in a hand or library is
/// still asked, as `PickInspected` asks one question (engine invariant).
fn forced_pick(
    txn: &RulesTxn,
    task: &Task,
    from: &SetExpr,
    objects: &[ObjectId],
) -> Result<bool, String> {
    let [object] = objects else {
        return Ok(false);
    };
    // CR 701.20a: everyone was shown the only card found.
    if task.searches_for(*object) && task.publicly_reveals(*object) {
        return Ok(true);
    }
    if matches!(
        from,
        SetExpr::Past {
            of: Past::Step { .. },
            ..
        }
    ) {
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

/// CR 402.3, 701.23a: whether to ask a pick from a hand or a search, `None`
/// for any other pick: whenever it holds a card that may stay, even if none
/// fits. Skipping the question would tell every other player what is there.
pub(in crate::engine::kir::control) fn hidden_pick(
    txn: &RulesTxn,
    task: &Task,
    from: &SetExpr,
    candidates: usize,
    minimum: usize,
) -> Result<Option<bool>, String> {
    let held = match (whole_hand(from), from) {
        (Some((_, hand)), _) => txn.control_objects(task, &hand)?,
        (_, from) if task.searched(from).is_some() => {
            let shown = from.shown_cards().ok_or("missing searched cards")?;
            // CR 101.4: one of several searchers finds only among their own.
            let own = Pred(
                (shown.filter.0.iter())
                    .filter(|atom| matches!(atom, Atom::OwnedBy { .. }))
                    .cloned()
                    .collect(),
            );
            let pool = ShownCards {
                filter: &own,
                ..shown
            };
            txn.revealed_objects(task, pool)?
        }
        _ => return Ok(None),
    };
    // CR 400.2: a graveyard has nothing to hide.
    let hides = |card: &ObjectId| !matches!(txn.zone(*card), Some(Zone::Graveyard { .. }));
    Ok(Some(
        minimum < candidates || candidates < held.len() && held.iter().any(hides),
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

pub(super) fn inspected_pick(task: &Task, node: &Node, pool: u32) -> bool {
    match task.bindings.get(&pool) {
        Some(Binding::Inspected {
            shown_to: Shown::Only(_),
            searched: false,
            ..
        }) => true,
        Some(Binding::Inspected {
            shown_to: Shown::All,
            ..
        }) => node.separated().is_some(),
        _ => false,
    }
}

/// CR 800.4g: the player asked has left, so the choice is offered anew.
fn choose_again(txn: &mut RulesTxn, mut task: Task) -> Result<(), String> {
    task.stage = Stage::Run;
    txn.install_kernel(task);
    Ok(())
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
        return choose_again(txn, task);
    }
    let Node::Choose { var, .. } = node else {
        return Err("missing choose node".into());
    };
    let (offered, min, max) = queries::offered_pick(txn, &task, node, remaining, minimum, maximum)?;
    let hidden = task.picks_hidden(node);
    if offered.is_empty() && !hidden {
        if choosing_for_action(txn, &task)? {
            return txn.return_kernel(task.resume);
        }
        // Nothing more fits with those picked so far.
        let picked = (task.found_so_far()).map_or(vec![], |(picked, _)| picked.to_vec());
        return bind_pick(txn, task, *var, chooser, picked);
    }
    let objects = pending.ok_or("missing public object choice")?.objects()?;
    if !(min..=max).contains(&objects.len())
        || objects.iter().collect::<BTreeSet<_>>().len() != objects.len()
        || objects.iter().any(|o| !offered.contains(o))
    {
        return Err("invalid public object choice".into());
    }
    if node.found_together().is_some() {
        let Stage::Ask(AskKind::Pick {
            maximum, picked, ..
        }) = &mut task.stage
        else {
            return Err("missing search".into());
        };
        // CR 701.23b: asked again even when nothing more fits, so nobody
        // learns that from the question.
        let more = !objects.is_empty();
        picked.extend(objects);
        if more && picked.len() < *maximum {
            txn.install_kernel(task);
            return Ok(());
        }
        let found = std::mem::take(picked);
        return bind_pick(txn, task, *var, chooser, found);
    }
    let mut found = task
        .found_so_far()
        .map_or(vec![], |(found, _)| found.to_vec());
    found.extend(objects);
    bind_pick(txn, task, *var, chooser, found)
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
        return choose_again(txn, task);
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
        domain: ChoiceDomain::Objects { set, .. },
        ..
    } = node
    else {
        return Err("missing inspected choice node".into());
    };
    let pool = &(set.shown_cards()).ok_or("missing inspected pool")?.var;
    let Some(Binding::Inspected { shown_to, .. }) = task.bindings.get(pool) else {
        return Err("missing inspected pool binding".into());
    };
    if asked && node.separated().is_some() {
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
        searched: false,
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

#[allow(clippy::too_many_arguments)]
pub(super) fn step_object_choice(
    txn: &mut RulesTxn,
    mut task: Task,
    node: &Node,
    var: u32,
    chooser: &PlayerExpr,
    from: &SetExpr,
    by: Option<PlayerId>,
) -> Result<(), String> {
    let (named, mut objects) = if node.attachment_operands().is_some() {
        let Some(pick) = attach::pick(txn, &task, node)? else {
            return txn.return_kernel(task.resume);
        };
        pick
    } else {
        let Some(named) = choosing::named_chooser(txn, &task, chooser)? else {
            return txn.return_kernel(task.resume);
        };
        (named, pickable(txn, &task, node, from)?)
    };
    if choosing::nobody_chooses(txn, named)? {
        return txn.return_kernel(task.resume);
    }
    // CR 800.4g: someone else chooses for a player who has left.
    let by = match by {
        None => choosing::stand_in(txn, named)?,
        by => by,
    };
    let player = by.unwrap_or(named);
    if objects.is_empty() && choosing_for_action(txn, &task)? {
        return txn.return_kernel(task.resume);
    }
    // CR 113.7a, 609.7a: reuse the aliases of a pending ability's source.
    // A successor in a new zone has no part in this question.
    if matches!(from, SetExpr::DamageSources { .. }) {
        for &id in &objects {
            if txn.current(id).is_ok() {
                continue;
            }
            let handles = txn
                .state
                .rules
                .stack
                .iter()
                .filter(|entry| entry.source == Some(id))
                .find_map(|entry| entry.kind.ability_source_handles());
            if let Some(handles) = handles {
                let seats = txn
                    .seating()
                    .seats(|seat| handles.get(usize::from(seat.0)).cloned());
                txn.restore_issued_object_handles(id, &seats)?;
            } else if let Some(seats) = chosen_cost::payment_handles(txn, id).cloned() {
                txn.restore_issued_object_handles(id, &seats)?;
            } else {
                txn.capture_trigger_source_handles(id)?;
            }
        }
    }
    if from.shown_cards().is_none() {
        objects = ordered(txn, player, objects);
    }
    let Node::Choose {
        domain: domain @ ChoiceDomain::Objects {
            minimum, maximum, ..
        },
        ..
    } = node
    else {
        return Err("missing object choice".into());
    };
    let single = minimum.as_fixed() == Some(&Quantity::from_u64(1))
        && maximum.as_fixed() == Some(&Quantity::from_u64(1));
    let (min, max) = finding::pick_bounds(txn, &task, domain, &objects)?;
    // CR 700.3, 701.20e: one question forms a public pile or
    // selects among privately seen cards, however many qualify.
    if let Some(shown) = from.shown_cards()
        && inspected_pick(&task, node, shown.var)
        && !txn.revealed_objects(&task, shown.any())?.is_empty()
    {
        if by.is_none() {
            choosing::name_stand_in(txn, task, named);
            return Ok(());
        }
        // CR 701.20e: they look at the cards that player was looking at.
        if let Some(Binding::Inspected { shown_to, .. }) = task.bindings.get_mut(&shown.var)
            && *shown_to == Shown::Only(named)
        {
            *shown_to = Shown::Only(player);
        }
        task.stage = Stage::Ask(match node.found_together() {
            // Cards that must fit together are asked for one at a time.
            Some(_) => AskKind::Pick {
                picked: vec![],
                chooser: player,
                remaining: objects,
                minimum: min,
                maximum: max,
            },
            None => AskKind::PickInspected {
                chooser: player,
                eligible: objects,
                minimum: min,
                maximum: max,
            },
        });
        txn.install_kernel(task);
        return Ok(());
    }
    // CR 401.4: taking the whole hand still leaves its order to choose.
    let ordered = max > 1 && node.card_pick().is_some_and(|pick| pick.ordered());
    let forced = match hidden_pick(txn, &task, from, objects.len(), min)? {
        // Which cards fit together is asked however many there are.
        hidden if node.found_together().is_some() => {
            hidden != Some(true) && (objects.is_empty() || max == 0 && hidden.is_none())
        }
        _ if ordered => false,
        Some(asked) => !asked,
        None => {
            max == 0
                || (single && forced_pick(txn, &task, from, &objects)?)
                || (!single && min == objects.len())
        }
    };
    if forced {
        if max == 0 {
            objects.clear();
        }
        bind_pick(txn, task, var, player, objects)?;
    } else if by.is_none() {
        choosing::name_stand_in(txn, task, named);
    } else {
        task.stage = Stage::Ask(AskKind::Pick {
            picked: finding::found_first(txn, &task, domain, &objects)?,
            chooser: player,
            remaining: objects,
            minimum: min,
            maximum: max,
        });
        txn.install_kernel(task);
    }
    Ok(())
}

fn bind_pick(
    txn: &mut RulesTxn,
    task: Task,
    var: u32,
    chooser: PlayerId,
    selected: Vec<ObjectId>,
) -> Result<(), String> {
    let node = txn.node_at(&task)?.0;
    let free = node.free_choice().is_some();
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
    if free && selected.is_empty() {
        return txn.return_kernel(task.resume);
    }
    if let [other] = selected.as_slice()
        && matches!(
            txn.writing_instruction()?.write(),
            Some(mtg_contracts::kir::LinkWrite::Join {
                kind: mtg_contracts::kir::LinkKind::Paired,
                ..
            })
        )
    {
        let source = txn.entry(txn.kernel_root()?.stack_id)?.source_id()?;
        txn.pair(source, *other, chooser)?;
    }
    // CR 701.54d: save the selection even when it is the bearer already.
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
            domain: ChoiceDomain::Objects { set, .. },
            ..
        } if let Some(shown) = set.shown_cards() => match task.bindings.get(&shown.var) {
            Some(Binding::Inspected { shown_to, .. }) => Binding::Inspected {
                cards: selected,
                shown_to: *shown_to,
                searched: false,
            },
            _ => return Err("missing inspected pool binding".into()),
        },
        Node::Choose {
            chooser: ChoiceBy::Decision { player, .. },
            ..
        } => {
            // CR 800.4g: `for_` stays the player it was to be chosen by.
            let named = choosing::named_chooser(txn, &task, player)?;
            let asked = Asked {
                by: chooser,
                for_: named.unwrap_or(chooser),
            };
            Binding::answered(asked.answered(Picked::things(selected)))
        }
        _ => return Err("missing choose node".into()),
    };
    child.bindings.insert(var, binding);
    txn.install_kernel(child);
    Ok(())
}
