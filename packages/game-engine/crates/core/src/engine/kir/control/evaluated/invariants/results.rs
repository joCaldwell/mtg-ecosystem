//! Step result, kept-entry, battlefield arrival, and reported-player invariants.

use std::collections::BTreeSet;
use std::ops::Range;

use mtg_contracts::kir::{
    self, Destination, EvaluatedVerb, Fixed, Lasting, Node, Past, PlayerExpr, Ref, SetExpr,
    StepRole, Until, Verb, ZoneExpr,
};

use super::super::super::{REPEAT_LIMIT, Stage, Task};
use super::super::StepResult;
use crate::engine::{
    Frame, OccurrenceId, Quantity, ResolvedEffectKind, RulesTxn, Zone, history_query,
};

impl RulesTxn {
    #[inline]
    pub(in crate::engine::kir::control) fn validate_step_results(&self) -> Result<(), String> {
        validate_step_results(self)
    }

    /// The first batch of the instruction being performed, and the step
    /// that is active in it; an error between instructions.
    #[inline]
    pub(in crate::engine::kir::control::evaluated) fn current_work(
        &self,
    ) -> Result<(u64, Option<&Task>), String> {
        current_work(self)
    }

    #[inline]
    pub(in crate::engine::kir::control::evaluated) fn validate_result(
        &self,
        result: &StepResult,
        batches: &Range<u64>,
        verb: EvaluatedVerb,
    ) -> Result<(), String> {
        validate_result(self, result, batches, verb)
    }
}

fn current_work(txn: &RulesTxn) -> Result<(u64, Option<&Task>), String> {
    let Some(Frame::Kernel { task: root }) = txn.state.rules.frames.get(1) else {
        return Err("missing step collector".into());
    };
    let Stage::Complete { first_batch, .. } = root.stage else {
        return Err("invalid result collector".into());
    };
    let active = match txn.replayed_frame()?.1 {
        Frame::Kernel { task } => Some(task.as_ref()),
        frame => match txn.specialist_resume(frame) {
            Some(resume) => match txn.saved_frame(resume)? {
                Frame::Kernel { task } => Some(task.as_ref()),
                _ => return Err("missing saved kernel step".into()),
            },
            None => None,
        },
    };
    Ok((first_batch, active))
}

fn validate_step_results(txn: &RulesTxn) -> Result<(), String> {
    let (first_batch, active) = txn.current_work()?;
    if first_batch > txn.state.rules.next_batch_id {
        return Err("invalid result batch boundary".into());
    }
    txn.validate_kept(txn.kernel_root()?)?;
    let Some(active) = active else {
        return Ok(());
    };
    // CR 608.2c: a group's named movement settles before any later member
    // of its sequence begins, and saves its entry even when nothing moved.
    let mut parent = active.clone();
    while let Some(current) = parent.path.pop() {
        let looped = matches!(
            txn.node_at(&parent)?.0,
            Node::ForEach { .. } | Node::Repeat { .. }
        );
        if looped {
            parent.iterations.pop();
        }
        let (Node::Seq(nodes), _) = txn.node_at(&parent)? else {
            continue;
        };
        for node in nodes.iter().take(current as usize) {
            if let Some(id) = node.kept()
                && node.verb().and_then(kir::group_movement_player).is_some()
                && txn.kept_result(&parent, id)?.is_none()
            {
                return Err("missing settled group movement result".into());
            }
        }
    }
    if let [0, current] = active.path.as_slice()
        && let Some((_, players)) = txn.player_action_scope(active)?
    {
        let live = txn.control_players(active, players)?;
        let group = Task {
            path: vec![0],
            ..active.clone()
        };
        let (Node::Seq(nodes), _) = txn.node_at(&group)? else {
            return Ok(());
        };
        for node in nodes.iter().take(*current as usize) {
            let Some(id) = node
                .kept()
                .filter(|_| matches!(node.verb(), Some(Verb::Discard { .. })))
            else {
                continue;
            };
            for (ordinal, player) in txn.apnap_seats().enumerate() {
                let member = Task {
                    iterations: vec![ordinal as u32],
                    ..group.clone()
                };
                if txn.is_live(player)
                    && live.contains(&player)
                    && txn.kept_result(&member, id)?.is_none()
                {
                    return Err("missing member discard result".into());
                }
            }
        }
    }
    Ok(())
}

/// `result` is what the step at `address` can do, and what history says it
/// did in `batches`; `events` are the events of the entries before it.
pub(in crate::engine::kir::control::evaluated) fn validate_step_result(
    txn: &RulesTxn,
    address: &Task,
    result: &StepResult,
    batches: &Range<u64>,
    events: &mut BTreeSet<OccurrenceId>,
) -> Result<(), String> {
    let node = txn.node_at(address)?.0;
    // CR 118.12: a payment's events, and its number if the price has one.
    if let Node::Pay(pay) = node {
        let known = |id: &OccurrenceId| batches.contains(&id.batch);
        if !result
            .events
            .iter()
            .all(|id| known(id) && events.insert(id.clone()))
            || !result.players.is_empty()
            || result.amount.is_some() != pay.has_number()
            || result.objects.len() > result.events.len()
        {
            return Err("invalid payment result".into());
        }
        return Ok(());
    }
    if node.projects_number() {
        return validate_number(txn, address, node, result);
    }
    // CR 608.2d, 101.4: the members who said yes, once each, in APNAP order.
    if node.projects_players() {
        let mut seats = txn.apnap_seats();
        if !result.events.is_empty()
            || !result.objects.is_empty()
            || result.amount.is_some()
            || !result.players.iter().all(|p| seats.any(|seat| seat == *p))
        {
            return Err("invalid accepted players".into());
        }
        return Ok(());
    }
    let verb = node.verb().ok_or("result does not name a verb")?;
    let signature =
        kir::producer_signature(verb).ok_or("result does not name an evaluated step")?;
    if !signature.projections.contains(&StepRole::Objects) && !result.objects.is_empty() {
        return Err("step result has objects outside its projection".into());
    }
    if result.events.iter().any(|id| !events.insert(id.clone())) {
        return Err("duplicate step event".into());
    }
    txn.validate_result(result, batches, signature.verb)?;
    validate_battlefield_result(txn, address, verb, result)?;
    let group = kir::group_movement_player(verb).or_else(|| match verb {
        Verb::Draw { player, .. }
            if *player == PlayerExpr::EachPlayer || player.is_opponents_of_you() =>
        {
            Some(player)
        }
        _ => None,
    });
    if let Some(group) = group {
        validate_reported_players(txn, group, signature.verb, result)?;
    }
    if signature.verb == EvaluatedVerb::Discard
        && let Some((_, domain)) = txn.player_action_scope(address)?
    {
        validate_member_discard(txn, address, domain, result)?;
    }
    Ok(())
}

fn validate_number(
    txn: &RulesTxn,
    address: &Task,
    node: &Node,
    result: &StepResult,
) -> Result<(), String> {
    if !result.events.is_empty() || !result.objects.is_empty() || !result.players.is_empty() {
        return Err("numeric projection contains unrelated results".into());
    }
    let amount = result
        .amount
        .as_ref()
        .and_then(Quantity::to_u32)
        .ok_or("invalid numeric step result")?;
    if node.called_choice() {
        if amount > 1 {
            return Err("invalid called result".into());
        }
        return Ok(());
    }
    let Some(player) = node.repeated_flipper() else {
        return Ok(());
    };
    // The terminating pass is a loss or the flipper has left.
    let flip = (node.child(0).and_then(|body| body.written_child(0)))
        .and_then(Node::kept)
        .ok_or("a repeated flip has no name")?;
    let pass = |i| {
        let mut reader = address.clone();
        reader.iterations.push(i);
        let pass = txn.kept_result(&reader, flip)?;
        Ok::<_, String>(pass.and_then(|pass| pass.amount.clone()))
    };
    let won = Quantity::from(1);
    for i in 0..amount.min(REPEAT_LIMIT) {
        if pass(i)?.as_ref() != Some(&won) {
            return Err("invalid successful repeat count".into());
        }
    }
    let ended = match pass(amount)? {
        Some(last) => last == Quantity::zero(),
        None => txn.chooser(address, player)?.is_none(),
    };
    if amount >= REPEAT_LIMIT || !ended || pass(amount + 1)?.is_some() {
        return Err("invalid successful repeat count".into());
    }
    Ok(())
}

/// CR 400.7j, 611.2c: a saved arrival must have settled, and a
/// continuous step reports exactly the identities it captured.
fn validate_battlefield_result(
    txn: &RulesTxn,
    task: &Task,
    verb: &Verb,
    result: &StepResult,
) -> Result<(), String> {
    let rules = &txn.state.rules;
    let count = result.objects.len();
    match verb {
        Verb::Search { player, search } => {
            let maximum = search.maximum.as_fixed().filter(|_| !player.is_group());
            if search.result_zone().is_none()
                || maximum.is_some_and(|max| Quantity::from(count as i64) > *max)
                || !(result.players.iter())
                    .all(|p| result.objects.iter().any(|o| o.controller_before == *p))
                || result.objects.iter().any(|o| {
                    o.public_card.is_some()
                        || o.last_known.is_some()
                        || !result.players.contains(&o.controller_before)
                        || rules.cards[&o.prior.card].owner != o.controller_before
                })
            {
                return Err("invalid searched battlefield result".into());
            }
        }
        Verb::Move {
            what,
            to: Destination::Battlefield { .. },
        } => match what {
            SetExpr::Past {
                of: Past::Kept { id },
                reached: Some(ZoneExpr::Exile),
                ..
            } => {
                let earlier = txn.kept_result(task, *id)?;
                for object in &result.objects {
                    if !earlier.as_ref().is_some_and(|prior| {
                        prior.objects.iter().any(|member| {
                            member.arrivals().any(|part| {
                                part.destination == Zone::Exile && part.successor == object.prior
                            })
                        })
                    }) {
                        return Err("return outside its exiled result".into());
                    }
                }
            }
            SetExpr::One {
                object: object @ (Ref::Target { .. } | Ref::Source | Ref::EventObject { .. }),
            } => {
                // CR 731.3c: an event may name a merged permanent's cards.
                let named = match object {
                    Ref::EventObject { role } => txn
                        .entry(txn.kernel_root()?.stack_id)?
                        .kind
                        .event_binding()?
                        .captured_objects_at_match(*role)
                        .len(),
                    _ => 1,
                };
                if count > named.max(1) {
                    return Err("multiple arrivals for one move".into());
                }
            }
            _ => {}
        },
        Verb::Continuous(Lasting {
            hold: Fixed { until, .. },
            ..
        }) => return validate_captured_result(txn, task, until, result),
        _ => return Ok(()),
    }
    if result.events.len() != count || result.amount != Some(Quantity::from(count as i64)) {
        return Err("invalid battlefield arrival count".into());
    }
    for (event, object) in result.events.iter().zip(&result.objects) {
        let successor = object.successor.ok_or("missing battlefield successor")?;
        let owner = rules.cards[&object.prior.card].owner;
        let settled = object.destination == Some(Zone::Battlefield)
            && rules
                .history
                .confirms_entry(rules.turn.number, verb, owner, successor, Some(event));
        if !settled {
            return Err("unconfirmed step arrival".into());
        }
    }
    Ok(())
}

/// CR 611.2c: a continuous instruction reports its exact captured set.
fn validate_captured_result(
    txn: &RulesTxn,
    task: &Task,
    until: &Until,
    result: &StepResult,
) -> Result<(), String> {
    let frame = txn.kernel_root()?;
    let rules = &txn.state.rules;
    let capture = rules
        .effects
        .iter()
        .chain(&rules.pending_effects)
        .find(|effect| {
            effect.origin.stack_id == frame.stack_id
                && effect.origin.cursor == frame.cursor
                && effect.origin.path == task.path
        });
    let matches = match capture.map(|effect| &effect.kind) {
        Some(ResolvedEffectKind::Continuous { targets, .. }) => targets
            .iter()
            .copied()
            .eq(result.objects.iter().map(|o| o.prior)),
        Some(ResolvedEffectKind::Copy { target, .. }) => {
            matches!(result.objects.as_slice(), [one] if one.prior == *target)
        }
        // A bound can already have ended during the same resolution.
        None => matches!(until, Until::AsLongAs { .. }),
        _ => false,
    };
    if !matches
        || result.objects.is_empty()
        || result.amount != Some(Quantity::from(result.objects.len() as i64))
        || !result.events.is_empty()
        || !result.players.is_empty()
        || result
            .objects
            .iter()
            .any(|o| o.public_card.is_some() || o.last_known.is_some())
        || !result
            .objects
            .windows(2)
            .all(|pair| pair[0].prior < pair[1].prior)
    {
        return Err("invalid captured battlefield result".into());
    }
    Ok(())
}

/// CR 121.6b: the cards drawn since the first attempt of a draw sequence
/// that is still going on: its own, those a replaced draw drew instead, and
/// any another replacement effect's own instruction drew.
pub(super) fn cards_drawn(txn: &RulesTxn, result: &StepResult) -> Quantity {
    use history_query::{HistoryFact, HistoryId};

    let Some(first) = result.events.first() else {
        return Quantity::zero();
    };
    let drawn = (txn.state.rules.history.records.iter().rev())
        .filter(|row| {
            matches!(row.fact, HistoryFact::Drew {})
                && matches!(&row.id, HistoryId::Actual(id) if id.occurrence.batch >= first.batch)
        })
        .count();
    Quantity::from(drawn as i64)
}

/// CR 121.2, 701.9a, 701.21a: the player projection is derived from
/// settled actions. A failed draw has no Drew row. A sacrifice's public
/// departure retains its prior object and controller, even on a redirect.
fn validate_reported_players(
    txn: &RulesTxn,
    group: &PlayerExpr,
    verb: EvaluatedVerb,
    result: &StepResult,
) -> Result<(), String> {
    use history_query::{HistoryFact, HistoryId};

    let invalid = || "invalid reported player receipts".to_owned();
    let controller = txn.entry(txn.kernel_root()?.stack_id)?.controller;
    let mut actual = Vec::new();
    let mut objects = result.objects.iter();
    for event in &result.events {
        let object = objects.clone().next();
        let actor = txn
            .state
            .rules
            .history
            .records
            .iter()
            .rev()
            .find_map(|row| {
                if !matches!(&row.id, HistoryId::Actual(id) if id.occurrence == *event) {
                    return None;
                }
                let proved = match (verb, &row.fact) {
                    (EvaluatedVerb::Draw, HistoryFact::Drew {}) => true,
                    (EvaluatedVerb::Discard, HistoryFact::Discarded { cycled: false, .. }) => {
                        object.is_some_and(|object| {
                            txn.state.rules.cards[&object.prior.card].owner == row.player
                        })
                    }
                    (
                        EvaluatedVerb::Sacrifice,
                        HistoryFact::Moved {
                            from: Some(Zone::Battlefield),
                            to,
                            appearance,
                            ..
                        },
                    ) => object.is_some_and(|object| {
                        appearance.object == Some(object.prior)
                            && appearance.controller == row.player
                            && object.destination == *to
                    }),
                    _ => false,
                };
                proved.then_some(row.player)
            });
        if actor.is_none() && verb == EvaluatedVerb::Draw {
            continue;
        }
        let player = actor.ok_or_else(invalid)?;
        let object = objects.next().ok_or_else(invalid)?;
        if object.controller_before != player
            || (group.is_opponents_of_you() && player == controller)
        {
            return Err(invalid());
        }
        if !actual.contains(&player) {
            actual.push(player);
        } else if verb != EvaluatedVerb::Draw {
            return Err(invalid());
        }
    }
    if objects.next().is_some()
        // CR 121.6c: a replaced draw's own cards are counted, not named.
        || result.amount.as_ref().is_none_or(|amount| {
            let named = Quantity::from(result.objects.len() as i64);
            *amount < named || (verb != EvaluatedVerb::Draw && *amount != named)
        })
        || result.players != actual
    {
        return Err(invalid());
    }
    Ok(())
}

/// CR 701.9a: the count for a member is the committed discard receipts
/// for that seat. A restore must not turn an empty hand into an amount
/// or substitute a different player's receipts at this iteration.
fn validate_member_discard(
    txn: &RulesTxn,
    task: &Task,
    domain: &PlayerExpr,
    result: &StepResult,
) -> Result<(), String> {
    use history_query::{HistoryFact, HistoryId};

    let [ordinal] = task.iterations.as_slice() else {
        return Err("discard result has no member ordinal".into());
    };
    let player = txn
        .apnap_seats()
        .nth(*ordinal as usize)
        .ok_or("invalid discard member")?;
    if (txn.is_live(player) && !txn.control_players(task, domain)?.contains(&player))
        || result.amount != Some(Quantity::from(result.events.len() as i64))
        || result.objects.len() != result.events.len()
        || (if result.events.is_empty() {
            !result.players.is_empty()
        } else {
            result.players.as_slice() != [player]
        })
        || result.objects.iter().any(|object| {
            object.controller_before != player
                || txn.state.rules.cards[&object.prior.card].owner != player
        })
        || result.events.iter().any(|event| {
            !txn.state.rules.history.records.iter().rev().any(|row| {
                row.player == player
                    && matches!(&row.id, HistoryId::Actual(id) if id.occurrence == *event)
                    && matches!(row.fact, HistoryFact::Discarded { cycled: false, .. })
            })
        })
    {
        return Err("invalid member discard receipts".into());
    }
    Ok(())
}

fn validate_result(
    txn: &RulesTxn,
    result: &StepResult,
    batches: &Range<u64>,
    verb: EvaluatedVerb,
) -> Result<(), String> {
    // CR 400.7: drawn and sacrificed objects are new incarnations; a
    // damaged permanent or a counter recipient stays the same object.
    let moved = matches!(
        verb,
        EvaluatedVerb::Draw
            | EvaluatedVerb::Sacrifice
            | EvaluatedVerb::Discard
            | EvaluatedVerb::Mill
            | EvaluatedVerb::ExileLibraryTop
            | EvaluatedVerb::Move
            | EvaluatedVerb::Search
            | EvaluatedVerb::Destroy
    );
    // CR 701.26a: a tap counts only those whose status it changed.
    let named = Quantity::from(result.objects.len() as i64);
    let counted = match (verb, &result.amount) {
        (EvaluatedVerb::TapStatus, Some(changed)) => {
            *changed <= named && *changed >= Quantity::from(0)
        }
        (_, amount) => *amount == Some(named),
    };
    if matches!(verb, EvaluatedVerb::TapStatus | EvaluatedVerb::Designate)
        && (!counted
            || !result
                .objects
                .windows(2)
                .all(|pair| pair[0].prior < pair[1].prior))
    {
        return Err("invalid set an instruction acted on".into());
    }
    let rules = &txn.state.rules;
    if result
        .events
        .iter()
        .any(|event| !batches.contains(&event.batch))
        || !result
            .events
            .windows(2)
            .all(|pair| (&pair[0].batch, &pair[0].path) < (&pair[1].batch, &pair[1].path))
        || result.amount.as_ref().is_none_or(Quantity::is_negative)
        || result.players.iter().collect::<BTreeSet<_>>().len() != result.players.len()
        || result
            .players
            .iter()
            .any(|p| !rules.original_seating.contains(p))
        || result.objects.iter().any(|object| {
            !rules.original_seating.contains(&object.controller_before)
                || object.destination.is_some() != moved
                || match (moved, object.successor) {
                    (true, Some(next)) => {
                        next.card != object.prior.card
                            || object.prior.incarnation.checked_add(1) != Some(next.incarnation)
                    }
                    (false, None) => false,
                    _ => true,
                }
                || object.components.iter().any(|part| {
                    part.successor.card != part.previous.card
                        || part.previous.incarnation.checked_add(1)
                            != Some(part.successor.incarnation)
                })
                || !rules.cards.contains_key(&object.prior.card)
        })
    {
        return Err("invalid evaluated step result".into());
    }
    Ok(())
}
