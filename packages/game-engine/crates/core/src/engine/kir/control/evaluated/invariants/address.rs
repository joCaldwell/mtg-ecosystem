//! Step ordering, address validation, and lexical binding scope checks.

use std::collections::{BTreeMap, BTreeSet};

use mtg_contracts::kir::{
    self, ChoiceDomain, Domain, Node, PlayerExpr, Ref, Resolved, SetExpr, Verb,
};

use super::super::super::{
    Binding, ChoiceAnswer, Picked, REPEAT_LIMIT, Shown, Stage, Task, attach, bound_player, in_turn,
};
use super::super::random_choice;
use crate::engine::{PlayerId, Quantity, RulesTxn, resolution_triggers, votes};

impl RulesTxn {
    #[inline]
    pub(in crate::engine::kir::control::evaluated) fn step_order(
        &self,
        task: &Task,
    ) -> Result<Vec<(u32, u32)>, String> {
        step_order(self, task)
    }

    #[inline]
    pub(in crate::engine::kir::control) fn validate_step_address(
        &self,
        task: &Task,
    ) -> Result<(), String> {
        validate_step_address(self, task)
    }
}

fn step_order(txn: &RulesTxn, task: &Task) -> Result<Vec<(u32, u32)>, String> {
    let players = txn.player_action_scope(task)?.is_some();
    let distributed = players || txn.object_action_scope(task)?.is_some();
    let mut prefix = task.clone();
    prefix.path.clear();
    let mut iterations = task.iterations.iter().copied();
    let mut order = Vec::new();
    let mut member = None;
    for &index in &task.path {
        let iteration = match txn.node_at(&prefix)?.0 {
            Node::ForEach { .. } if distributed => {
                member = iterations.next();
                if players
                    && member.is_some_and(|ordinal| {
                        txn.apnap_seats()
                            .nth(ordinal as usize)
                            .is_none_or(|player| {
                                !txn.state.rules.original_seating.contains(&player)
                            })
                    })
                {
                    return Err("invalid distributed player ordinal".into());
                }
                0
            }
            Node::ForEach { over, .. } => {
                let ordinal = iterations.next().ok_or("missing step iteration")?;
                let limit = match over {
                    Domain::Players { .. } => txn.state.rules.original_seating.len(),
                    Domain::Objects { .. } => txn.state.rules.cards.len(),
                };
                if ordinal as usize >= limit {
                    return Err("invalid step iteration ordinal".into());
                }
                ordinal
            }
            // CR 608.2c: each pass of a repeat is its own iteration.
            Node::Repeat { .. } => {
                let ordinal = iterations.next().ok_or("missing step iteration")?;
                if ordinal >= REPEAT_LIMIT {
                    return Err("invalid repeat pass ordinal".into());
                }
                ordinal
            }
            _ => 0,
        };
        order.push((index, iteration));
        prefix.path.push(index);
    }
    if iterations.next().is_some() {
        return Err("unexpected step iteration ordinal".into());
    }
    if let Some(member) = member {
        order.push((u32::MAX, member));
    }
    // CR 608.2c: a repeat between passes follows every step of the pass it
    // just performed and precedes the next pass.
    if let Stage::Repeat { iteration, .. } = task.stage {
        order.extend([(0, iteration), (u32::MAX, 0)]);
    }
    // CR 701.44d: likewise between two members' turns.
    if let Stage::Order { done, .. } = task.stage
        && let Some(last) = done.checked_sub(1)
    {
        order.extend([(0, last), (u32::MAX, 0)]);
    }
    // A completion follows every descendant of this action.
    if matches!(
        task.stage,
        Stage::FinishAction { .. } | Stage::FinishPlayerAction { .. }
    ) {
        order.push((u32::MAX, 0));
    }
    Ok(order)
}

fn validate_distributed_address(
    txn: &RulesTxn,
    task: &Task,
    var: u32,
    players: &PlayerExpr,
) -> Result<(), String> {
    match (task.iterations.as_slice(), task.bindings.get(&var)) {
        ([], None) => {
            let root = txn.resolving_node(txn.kernel_root()?)?.0.unnamed();
            if let Node::Choose {
                var,
                domain: ChoiceDomain::Players { players, .. },
                ..
            } = root
                && root.distributes_selection()
            {
                // CR 608.2d, 800.4a: the selected set is the only outer binding.
                let offered = txn.control_players(task, players)?;
                if let Some(chosen) = task.players(*var)
                    && task.bindings.len() == 1
                    && chosen.iter().collect::<BTreeSet<_>>().len() == chosen.len()
                    && chosen.iter().all(|p| {
                        offered.contains(p)
                            || (!txn.is_live(*p) && txn.state.rules.original_seating.contains(p))
                    })
                {
                    return Ok(());
                }
            } else if task.bindings.is_empty() {
                return Ok(());
            }
        }
        ([ordinal], Some(Binding::Players(members)))
            if let [player] = members.as_slice()
                && task.bindings.len() == 1
                && txn.apnap_seats().nth(*ordinal as usize) == Some(*player)
                && (matches!(txn.node_at(task)?.0, Node::Do(Verb::Draw { .. }))
                    || if let Some(step) = txn.node_at(task)?.0.verb().and_then(Verb::member_result)
                    {
                        !txn.kept_objects(task, step)?.is_empty()
                    } else {
                        false
                    })
                && (!txn.is_live(*player)
                    || txn.control_players(task, players)?.contains(player)) =>
        {
            return Ok(());
        }
        _ => {}
    }
    Err("invalid distributed player task".into())
}

fn validate_choose_binding(
    txn: &RulesTxn,
    task: &Task,
    prefix: &Task,
    node: &Node,
    scope: &mut BTreeMap<u32, kir::RefKind>,
    vote_records: &mut BTreeSet<u64>,
) -> Result<(), String> {
    match node {
        // CR 705.2: a flip binds a number; a called flip has a winner.
        Node::Choose {
            var,
            domain:
                ChoiceDomain::Value {
                    kind: kir::ValueDomain::Coin { called },
                },
            ..
        } => {
            if !matches!(task.bindings.get(var), Some(Binding::Coin(flip))
                if flip.call.is_some() == *called && flip.is_consistent())
            {
                return Err("invalid coin flip binding".into());
            }
            scope.insert(*var, kir::RefKind::Number);
        }
        // CR 706.1a: a roll binds a number among its die's sides.
        Node::Choose {
            var,
            domain:
                ChoiceDomain::Value {
                    kind: kir::ValueDomain::Die { sides, modifier },
                },
            ..
        } => {
            if !matches!(task.bindings.get(var), Some(Binding::Die { natural, value })
                if (1..=*sides).contains(natural) && *value == random_choice::die_result(task, *natural, modifier.as_ref())?)
            {
                return Err("invalid die roll binding".into());
            }
            scope.insert(*var, kir::RefKind::Number);
        }
        // CR 701.38a: a finished vote binds its own record's ballots: the
        // record is this resolution's vote between the node's words
        // (`own_ballots`), and no other vote in scope binds it. The
        // record's own invariant keeps one ballot per seat, each for one
        // of its words.
        Node::Choose {
            var,
            chooser: kir::ChoiceBy::Each { vote: false, .. },
            domain: domain @ ChoiceDomain::Words { .. },
            ..
        } => {
            let Some(Binding::Answers {
                answers,
                vote: None,
            }) = task.bindings.get(var)
            else {
                return Err("invalid chosen word binding".into());
            };
            if !answers
                .iter()
                .all(|answer| crate::engine::kir::control::choosing::fits(answer, domain))
            {
                return Err("invalid chosen word binding".into());
            }
            scope.insert(*var, kir::RefKind::Word);
        }
        Node::Choose {
            var,
            domain: ChoiceDomain::Words { words },
            ..
        } => {
            let Some(Binding::Answers {
                answers,
                vote: Some(record),
            }) = task.bindings.get(var)
            else {
                return Err("invalid vote binding".into());
            };
            if !vote_records.insert(*record) {
                return Err("two votes bind one record".into());
            }
            if txn.own_ballots(*record, Some(words))? != answers {
                return Err("vote binding differs from its record".into());
            }
            scope.insert(*var, kir::RefKind::Votes { words: words.len() });
        }
        Node::Choose {
            var,
            domain: ChoiceDomain::Value { kind },
            ..
        } => {
            // CR 608.2d: a restored value is one the choice offers.
            if !(task.values(*var))
                .is_some_and(|values| values.iter().all(|value| value.within(kind)))
            {
                return Err("invalid chosen value binding".into());
            }
            if matches!(kind, kir::ValueDomain::CounterKind)
                && !matches!(task.value(*var), Some(kir::PickedValue::CounterKind { counter }) if prefix.movable_kinds(txn)?.contains(counter))
            {
                return Err("invalid counter selection".into());
            }
            let kind = kind.kind().ok_or("invalid chosen value binding")?;
            scope.insert(*var, kir::RefKind::Value(kind));
        }
        node @ Node::Choose {
            var,
            chooser,
            domain: ChoiceDomain::Objects {
                set: from, maximum, ..
            },
            ..
        } => {
            // CR 608.2d: a bound attachment or host came from the
            // legal pairs, even after the question was answered.
            if node.attachment_operands().is_some() {
                let chosen = task.objects(*var).ok_or("missing attachment binding")?;
                if !matches!(&chosen[..], [id] if attach::pick(txn, prefix, node)?
                    .is_some_and(|(_, candidates)| candidates.contains(id)))
                {
                    return Err("invalid attachment binding".into());
                }
            }
            // CR 701.38a: a finished vote binds its own record's leaders.
            if matches!(chooser, kir::ChoiceBy::Each { vote: true, .. }) {
                let Some(Binding::Answers {
                    answers,
                    vote: Some(record),
                }) = task.bindings.get(var)
                else {
                    return Err("invalid vote binding".into());
                };
                if !vote_records.insert(*record)
                    || votes::leading(txn.own_ballots(*record, None)?) != *answers
                {
                    return Err("vote binding differs from its record".into());
                }
            }
            // CR 608.2d: a random pick takes at most its fixed count.
            if matches!(chooser, kir::ChoiceBy::Random { .. })
                && !matches!(task.objects(*var), Some(objects)
                    if maximum.as_fixed().is_some_and(|count| Quantity::from(objects.len() as i64) <= *count))
            {
                return Err("invalid random pick binding".into());
            }
            // CR 700.3a,c: the saved pile must be drawn entirely
            // from the public reveal, including after a move has begun.
            if node.separated().is_some()
                && let SetExpr::Revealed { var: pool, .. } = from
                && !matches!((task.bindings.get(pool), task.bindings.get(var)),
                    (Some(Binding::Inspected { cards, shown_to: Shown::All }),
                     Some(Binding::Inspected { cards: chosen, shown_to: Shown::All }))
                    if chosen.iter().all(|id| cards.contains(id)))
            {
                return Err("pile outside the revealed set".into());
            }
            let kind = if matches!(from, SetExpr::Revealed { .. }) {
                kir::RefKind::Inspected
            } else {
                kir::RefKind::Pool
            };
            scope.insert(*var, kind);
        }
        Node::Choose {
            var,
            domain: ChoiceDomain::Pile { set, .. },
            ..
        } => {
            let kind = match set {
                SetExpr::Revealed { .. } => kir::RefKind::Inspected,
                _ => kir::RefKind::Pool,
            };
            scope.insert(*var, kind);
        }
        // CR 101.4: the kept set of a per-type choice for each player.
        Node::Choose {
            var,
            domain: ChoiceDomain::PerType { .. },
            ..
        } => {
            if task.objects(*var).is_none() {
                return Err("missing kept set binding".into());
            }
            scope.insert(*var, kir::RefKind::Pool);
        }
        Node::Choose {
            var,
            domain: ChoiceDomain::Players { .. },
            ..
        } => {
            scope.insert(*var, kir::RefKind::Players);
        }
        Node::Choose {
            var,
            domain: ChoiceDomain::Division { .. },
            ..
        } => {
            scope.insert(*var, kir::RefKind::Pool);
        }
        _ => {}
    }
    Ok(())
}

fn validate_ancestor_binding(
    txn: &RulesTxn,
    task: &Task,
    prefix: &Task,
    scope: &mut BTreeMap<u32, kir::RefKind>,
    vote_records: &mut BTreeSet<u64>,
) -> Result<(), String> {
    match txn.node_at(prefix)?.0 {
        Node::BindObjects { var, .. } => {
            let zone = txn
                .counted_zone(task, *var)?
                .ok_or("missing counted zone")?;
            let Some(Binding::Objects(objects)) = task.bindings.get(var) else {
                return Err("missing counted binding".into());
            };
            if scope.insert(*var, kir::RefKind::Pool).is_some()
                || !objects.windows(2).all(|w| w[0].card < w[1].card)
                || objects.iter().any(|id| {
                    !resolution_triggers::valid_capture_incarnation(txn, *id)
                        || txn.current(*id).is_ok_and(|o| o.zone != zone)
                })
            {
                return Err("invalid counted binding".into());
            }
        }
        Node::ForEach { var, over, .. } => {
            if let Domain::Objects { set } = over
                && let Some(id) = set.kept_id()
                && let Some(taken) = txn.taken_entry(txn.kernel_root()?, id)?
                && !matches!(task.bindings.get(var), Some(Binding::Objects(bound))
                    if matches!(bound.as_slice(), [bound] if taken.members().any(|member|
                        bound.card == member.card && bound.incarnation == member.incarnation)))
            {
                return Err("invalid taken object iteration binding".into());
            }
            if matches!(
                over,
                Domain::Objects {
                    set: SetExpr::TappedFor { .. }
                }
            ) {
                in_turn::validate_turn(txn, task, prefix, *var)?;
            }
            let kind = match over {
                Domain::Players { .. } => kir::RefKind::Player,
                Domain::Objects { .. } => kir::RefKind::Object,
            };
            scope.insert(*var, kind);
        }
        node @ Node::Choose { .. } => {
            validate_choose_binding(txn, task, prefix, node, scope, vote_records)?;
        }
        // CR 107.3c, 107.3f: a paid body reads the X its payer paid.
        Node::IfPays {
            x: Some(kir::PaidX { var, .. }),
            ..
        } => {
            if !matches!(task.bindings.get(var), Some(Binding::Number(value)) if !value.is_negative())
            {
                return Err("invalid payment X binding".into());
            }
            scope.insert(*var, kir::RefKind::Number);
        }
        Node::Perform {
            actor,
            participant: Ref::Controller { .. },
            ..
        }
        | Node::Perform {
            actor,
            participant: Ref::Target { .. },
            action: kir::KeywordAction::ManifestDread,
            ..
        } => {
            // CR 701.62a: the actor is the player the action measured
            // as it began, saved on its suspended completion.
            if Some(bound_player(task, *actor)?) != prefix.saved_player_action(txn) {
                return Err("incorrect player action controller".into());
            }
            scope.insert(*actor, kir::RefKind::Player);
        }
        Node::Perform { actor, .. } => {
            task.action_parent(txn)?.ok_or("unbound keyword action")?;
            scope.insert(*actor, kir::RefKind::Player);
        }
        Node::Inspect {
            var,
            viewer,
            source,
            visibility,
            ..
        } => {
            // CR 701.20e, 701.40a: a bound inspection shows its cards to
            // exactly the instruction's audience; an unshown prefix to
            // nobody.
            let Some(Binding::Inspected { shown_to, .. }) = task.bindings.get(var) else {
                return Err("missing inspection binding".into());
            };
            let shown = match visibility {
                kir::InspectVisibility::Public => *shown_to == Shown::All,
                kir::InspectVisibility::Unshown => *shown_to == Shown::Nobody,
                kir::InspectVisibility::Private => match txn.measured_player(prefix, viewer)? {
                    Resolved::Present(player) => *shown_to == Shown::Only(player),
                    // CR 800.4a: a departed viewer's look stays bound.
                    _ => matches!(shown_to, Shown::Only(player) if !txn.is_live(*player)),
                },
            };
            if !shown {
                return Err("inspection binding outside its audience".into());
            }
            scope.insert(*var, kir::RefKind::Inspected);
            if let kir::InspectSource::LibraryTop {
                until: Some(until), ..
            } = source
            {
                scope.insert(until.found, kir::RefKind::Inspected);
            }
        }
        _ => {}
    }
    Ok(())
}

/// CR 608.2d: the record of a finished choice holds one answer for each
/// player asked, all of the kind its readers read.
fn valid_answers(txn: &RulesTxn, answers: &[ChoiceAnswer], kind: kir::RefKind) -> bool {
    use kir::RefKind;
    let seated = |player: &PlayerId| txn.state.rules.original_seating.contains(player);
    let members: BTreeSet<_> = answers.iter().map(|answer| answer.for_).collect();
    members.len() == answers.len()
        && answers.iter().all(|answer| {
            seated(&answer.for_)
                && answer.by.as_ref().is_none_or(seated)
                && answer.picked.is_canonical()
                && match (&answer.picked, kind) {
                    (Picked::Things(objects), RefKind::Object) => objects.len() == 1,
                    (Picked::Things(_) | Picked::Nothing, RefKind::Pool) => true,
                    (Picked::Players(players), RefKind::Players) => players.iter().all(seated),
                    (Picked::Nothing, RefKind::Players)
                    | (Picked::Option(_), RefKind::Votes { .. }) => true,
                    (Picked::Value(value), _) => value.kind() == kind,
                    _ => false,
                }
        })
}

fn validate_scope_values(
    txn: &RulesTxn,
    task: &Task,
    scope: BTreeMap<u32, kir::RefKind>,
) -> Result<(), String> {
    if scope.len() != task.bindings.len() {
        return Err("unexpected lexical step bindings".into());
    }
    for (var, kind) in scope {
        let valid = match task.bindings.get(&var) {
            Some(Binding::Players(players)) => {
                (kind == kir::RefKind::Players
                    || kind == kir::RefKind::Player && players.len() == 1)
                    && players.iter().collect::<BTreeSet<_>>().len() == players.len()
                    && players
                        .iter()
                        .all(|player| txn.state.rules.original_seating.contains(player))
            }
            Some(Binding::Objects(objects)) => {
                (kind == kir::RefKind::Pool || kind == kir::RefKind::Object && objects.len() == 1)
                    && objects.iter().collect::<BTreeSet<_>>().len() == objects.len()
            }
            Some(Binding::Inspected { cards: objects, .. }) => {
                kind == kir::RefKind::Inspected
                    && objects.iter().collect::<BTreeSet<_>>().len() == objects.len()
            }
            Some(Binding::Answers { answers, .. }) => valid_answers(txn, answers, kind),
            Some(Binding::Coin(_) | Binding::Die { .. } | Binding::Number(_)) => {
                kind == kir::RefKind::Number
            }
            // CR 608.2d: distinct members, each given at least one.
            Some(Binding::Shares(shares)) => {
                kind == kir::RefKind::Pool
                    && shares
                        .iter()
                        .map(|(object, _)| object)
                        .collect::<BTreeSet<_>>()
                        .len()
                        == shares.len()
                    && shares.iter().all(|(_, share)| *share >= Quantity::from(1))
            }
            None => false,
        };
        if !valid {
            return Err("invalid lexical step binding".into());
        }
    }
    Ok(())
}

fn validate_step_address(txn: &RulesTxn, task: &Task) -> Result<(), String> {
    txn.step_order(task)?;
    if let Some((var, players)) = txn.player_action_scope(task)? {
        return validate_distributed_address(txn, task, var, players);
    }
    // CR 608.2h: an object-distributed action is saved without a member, so
    // its bindings are those of the instructions around it.
    let distributed = txn.object_action_scope(task)?.map(|(var, _)| var);
    if distributed.is_some() && !task.iterations.is_empty() {
        return Err("invalid distributed object task".into());
    }
    let mut scope = BTreeMap::new();
    let mut vote_records = BTreeSet::new();
    let mut prefix = task.clone();
    prefix.path.clear();
    for &index in &task.path {
        if matches!(txn.node_at(&prefix)?.0, Node::ForEach { var, .. } if distributed == Some(*var))
        {
            break;
        }
        validate_ancestor_binding(txn, task, &prefix, &mut scope, &mut vote_records)?;
        prefix.path.push(index);
    }
    validate_scope_values(txn, task, scope)
}
