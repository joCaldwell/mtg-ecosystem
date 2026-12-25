//! Control-flow stepping, loops, optionals, inspections, and performability.

use mtg_contracts::kir::{
    Amount, ChoiceDomain, Domain, InspectSource, InspectVisibility, KeywordAction, Node, Past,
    PlayerExpr, Resolved, SetExpr, ValueDomain, Verb, ZoneExpr,
};

use super::super::{
    AskKind, Binding, Frame, REPEAT_LIMIT, Shown, Stage, Task, attach, draw_accepted, evaluated,
    optional_answered,
};
use super::payment::action_spent;
use crate::engine::{
    Answer, EventGroup, Flag, InstructionOutcome, PlayerId, ProposedEvent, Quantity, RuleFault,
    RulesTxn, Zone, counter_placement, publish,
};

impl RulesTxn {
    /// CR 608.2d: whether an optional body can be performed now, so that
    /// accepting it is a legal choice. A sequence is performable when any of
    /// its verbs is.
    /// * Tap, untap, counters: an object the verb names is on the
    ///   battlefield in a state it can change (CR 701.26a-b, 122.1).
    /// * Transform: the source can transform now (CR 701.27d-g).
    /// * Move: the object's incarnation still exists; a zone change makes a
    ///   new one (CR 400.7).
    /// * Draw, life: a live player and a positive amount. An empty library
    ///   does not make a draw impossible (CR 121.3, 608.2d).
    /// * Mill: a live player whose library holds the whole amount (CR 701.17b).
    /// * A value choice: always (CR 608.2d).
    /// * An instruction choice: when any of its options is (CR 608.2d).
    #[inline]
    pub(in crate::engine::kir::control) fn performable(
        &self,
        task: &Task,
        node: &Node,
    ) -> Result<bool, String> {
        performable(self, task, node)
    }
}

pub(super) fn step_action_completion(
    txn: &mut RulesTxn,
    task: Task,
    block: u32,
) -> Result<(), String> {
    if let Stage::FinishPlayerAction { player, .. } = task.stage
        && !txn.is_live(player)
    {
        return txn.return_kernel(task.resume);
    }
    if let Stage::FinishPlayerAction { player, .. } = task.stage
        && txn.node_at(&task)?.0.done_by().is_some()
    {
        super::super::evaluated::record_players(txn, &task, vec![player])?;
    }
    let completion = Box::new(task.completion(txn)?);
    let actual = txn.commit(
        ProposedEvent::CompleteAction { completion },
        txn.instruction_cause(txn.kernel_root()?, block)?,
    )?;
    txn.kernel_results()?.push(InstructionOutcome::Effect {
        actual: Some(actual),
    });
    txn.return_kernel(task.resume)
}

pub(super) fn step_chooser_answer(
    txn: &mut RulesTxn,
    mut task: Task,
    node: &Node,
    player: PlayerId,
) -> Result<(), String> {
    let offered = txn.is_live(player) && txn.still_offered(&task)?;
    // CR 107.1c: an "up to N" draw answers its count; every other ask
    // accepts or declines.
    let up_to = matches!(node, Node::Optional { up_to: true, .. });
    let mut count = Quantity::zero();
    let perform = if offered {
        let input = txn
            .rules_mut()
            .pending
            .take()
            .ok_or("missing kernel decision")?;
        if up_to {
            let Answer::Number { value } = &input.answer else {
                return Err("expected a draw count".into());
            };
            if value.is_negative() || *value > txn.optional_draw_count(&task)? {
                return Err("draw count out of range".into());
            }
            count = value.clone();
            draw_accepted(&count)
        } else {
            input.flag(Flag::Accept)?
        }
    } else {
        txn.rules_mut().pending = None;
        false
    };
    match std::mem::take(&mut task.stage) {
        Stage::Ask(AskKind::Optional { .. }) => {
            if offered {
                optional_answered(txn, &task, node, player, perform, up_to.then_some(&count))?;
            }
            return txn.decide(task, node, offered, perform);
        }
        Stage::Ask(AskKind::OptionalDraws {
            mut remaining,
            mut choices,
        }) => {
            // An accepted "may draw N" takes all N.
            if perform && !up_to {
                count = txn.optional_draw_count(&task)?;
            }
            remaining.remove(0);
            if offered {
                let number = up_to.then_some(&count);
                optional_answered(txn, &task, node, player, draw_accepted(&count), number)?;
                choices.push((player, count));
            }
            if remaining.is_empty() {
                return txn.perform_optional_draws(task.child(0), choices, up_to);
            }
            task.stage = Stage::Ask(AskKind::OptionalDraws { remaining, choices });
            txn.install_kernel(task);
        }
        Stage::Ask(AskKind::Pick { .. })
        | Stage::Run
        | Stage::FinishAction { .. }
        | Stage::FinishPlayerAction { .. }
        | Stage::AwaitProcedure
        | Stage::Step(_)
        | Stage::Repeat { .. }
        | Stage::Order { .. }
        | Stage::Complete { .. }
        | Stage::Ask(AskKind::Choosing { .. })
        | Stage::Ask(AskKind::Divide { .. })
        | Stage::Ask(AskKind::Mana { .. })
        | Stage::Ask(AskKind::PickInspected { .. }) => {
            return Err("unexpected kernel input".into());
        }
    }
    Ok(())
}

pub(super) fn step_perform_node(
    txn: &mut RulesTxn,
    mut task: Task,
    actor: u32,
    action: KeywordAction,
) -> Result<(), String> {
    let (player, finish) = if let Some(player) = task.acting_player(txn)? {
        (
            player,
            Stage::FinishPlayerAction {
                player,
                chosen: None,
            },
        )
    } else if matches!(
        action,
        KeywordAction::ManifestDread | KeywordAction::WinClash
    ) {
        // CR 608.2b: a target with no controller to act leaves
        // nothing to perform.
        return txn.return_kernel(task.resume);
    } else {
        // CR 608.2b: a target slot with no legal object leaves
        // nothing to perform.
        let Some(binding) = task.participant(txn)? else {
            return txn.return_kernel(task.resume);
        };
        let binding = Box::new(binding);
        (
            binding.participant.controller,
            Stage::FinishAction { binding },
        )
    };
    // CR 701.54a: The Ring comes before the choice of its bearer.
    if action == KeywordAction::Tempt {
        txn.grant_ring(player)?;
    }
    // CR 701.30d: a win has no steps of its own.
    if action == KeywordAction::WinClash {
        task.stage = finish;
        txn.install_kernel(task);
        return Ok(());
    }
    let mut body = task.child(0).with_player(actor, player)?;
    task.stage = finish;
    body.resume = txn.save_frame(Frame::Kernel {
        task: Box::new(task),
    });
    txn.install_kernel(body);
    Ok(())
}

pub(super) fn step_bind_objects_node(
    txn: &mut RulesTxn,
    task: Task,
    var: u32,
    set: &SetExpr,
) -> Result<(), String> {
    // CR 608.2h: one snapshot, even when the count is zero.
    let mut objects = txn.control_objects(&task, set)?;
    if matches!(
        set,
        SetExpr::Matching {
            zone: ZoneExpr::Graveyard { .. },
            ..
        }
    ) {
        objects.retain(|id| !txn.state.rules.tokens.contains_key(&id.card));
    }
    objects.sort();
    objects.dedup();
    let mut child = task.child(0);
    child.bindings.insert(var, Binding::Objects(objects));
    txn.install_kernel(child);
    Ok(())
}

pub(super) fn step_repeat_node(
    txn: &mut RulesTxn,
    task: Task,
    more: Option<&Amount>,
) -> Result<(), String> {
    let more = match more {
        Some(more) => {
            let more = match txn.number(&task, more)? {
                Resolved::Present(more) if !more.is_negative() => more,
                _ => return txn.return_kernel(task.resume),
            };
            Some(more.to_u32().unwrap_or(u32::MAX))
        }
        None => None,
    };
    repeat_pass(txn, task, 0, more)
}

pub(super) fn step_optional_node(
    txn: &mut RulesTxn,
    mut task: Task,
    node: &Node,
    chooser: &PlayerExpr,
    up_to: bool,
    child: &Node,
) -> Result<(), String> {
    if chooser.is_group() || up_to {
        if !txn.performable(&task, child)? {
            return txn.return_kernel(task.resume);
        }
        let remaining = if chooser.is_group() {
            txn.control_players(&task, chooser)?
        } else {
            // CR 800.4a: a departed chooser draws nothing.
            txn.chooser(&task, chooser)?.into_iter().collect()
        };
        if remaining.is_empty() {
            return txn.return_kernel(task.resume);
        }
        task.stage = Stage::Ask(AskKind::OptionalDraws {
            remaining,
            choices: Vec::new(),
        });
        txn.install_kernel(task);
        return Ok(());
    }
    // CR 800.4a: a departed chooser can't take the action.
    let Some(chooser) = txn.chooser(&task, chooser)? else {
        return txn.decide(task, node, false, false);
    };
    if action_spent(txn)? {
        return txn.decide(task, node, true, false);
    }
    // CR 608.2d, 701.26a: no choice is offered to perform an
    // action that cannot be performed.
    if !txn.performable(&task, child)? {
        return txn.decide(task, node, false, false);
    }
    task.stage = Stage::Ask(AskKind::Optional { chooser });
    txn.install_kernel(task);
    Ok(())
}

pub(super) fn step_for_each_node(
    txn: &mut RulesTxn,
    task: Task,
    node: &Node,
    var: u32,
    over: &Domain,
) -> Result<(), String> {
    if node.projects_number() {
        evaluated::record_number(txn, &task, Quantity::zero())?;
    }
    let members = match over {
        Domain::Players { players, from_you } => {
            let mut players = txn.control_players(&task, players)?;
            if *from_you {
                let you = txn.entry(txn.kernel_root()?.stack_id)?.controller;
                players.sort_by_key(|player| txn.seating().distance(you, *player));
            }
            (players
                .into_iter()
                .map(|player| Binding::Players(vec![player])))
            .collect::<Vec<_>>()
        }
        // CR 608.2f: in turn order of their controllers.
        Domain::Objects { set } => {
            let mut members = txn.control_objects(&task, set)?;
            members.sort_by_key(|id| (txn.current(*id).ok()).map(|o| txn.apnap_rank(o.controller)));
            (members.into_iter())
                .map(|id| Binding::Objects(vec![id]))
                .collect()
        }
    };
    txn.schedule(
        task.resume,
        members.into_iter().enumerate().map(|(ordinal, member)| {
            let mut child = task.child(0);
            child.iterations.push(ordinal as u32);
            child.bindings.insert(var, member);
            child
        }),
    )
}

pub(super) fn step_inspect_node(
    txn: &mut RulesTxn,
    task: Task,
    var: u32,
    viewer: &PlayerExpr,
    source: &InspectSource,
    visibility: InspectVisibility,
) -> Result<(), String> {
    let group = viewer.is_group();
    let searching = match source {
        InspectSource::Search { of, zones } => Some((of, zones)),
        _ => None,
    };
    let Some((viewer, cards, found, until)) = txn.inspected_cards(&task, viewer, source)? else {
        return txn.return_kernel(task.resume);
    };
    let shown_to = match visibility {
        InspectVisibility::Public => Shown::All,
        InspectVisibility::Private if group => Shown::Own,
        InspectVisibility::Private => Shown::Only(viewer),
        InspectVisibility::Unshown => Shown::Nobody,
    };
    let source = txn.entry(txn.kernel_root()?.stack_id)?.source;
    if let Some((of, zones)) = searching {
        let searchers = match shown_to {
            Shown::Own => txn.live_in_turn_order(&task, of)?,
            _ => vec![viewer],
        };
        let block = txn.node_at(&task)?.1;
        for player in searchers {
            let owners = match shown_to {
                Shown::Own => vec![player],
                _ => txn.live_in_turn_order(&task, of)?,
            };
            // CR 701.23a-b: the player searches their library, whatever they
            // find.
            if owners == [player] && zones.contains(&mtg_contracts::kir::SearchZone::Library) {
                if !txn.record_search(&task, player)? {
                    continue;
                }
                let cause = txn.instruction_cause(txn.kernel_root()?, block)?;
                let searched = ProposedEvent::PlayerActed {
                    player,
                    action: KeywordAction::Search,
                };
                txn.commit(searched, cause)?;
            }
            publish::table_events::push_search(txn, player, &owners, zones);
        }
        // CR 402.3: a hand is seen whole; nobody may know a library's order.
        let hand: Vec<_> = (cards.iter().copied())
            .filter(|card| matches!(txn.zone(*card), Some(Zone::Hand { .. })))
            .collect();
        txn.remember_inspection(&task, &hand, shown_to, source)?;
    } else {
        txn.remember_inspection(&task, &cards, shown_to, source)?;
    }
    let mut child = task.child(0);
    child.bindings.insert(
        var,
        Binding::Inspected {
            cards,
            shown_to,
            searched: searching.is_some(),
        },
    );
    if let Some(until) = until {
        child.bindings.insert(
            until,
            Binding::Inspected {
                cards: found,
                shown_to,
                searched: false,
            },
        );
    }
    txn.install_kernel(child);
    Ok(())
}

/// CR 608.2c: performs pass `iteration` of a repeat's body, then returns to
/// the repeat between passes.
fn repeat_pass(
    txn: &mut RulesTxn,
    task: Task,
    iteration: u32,
    more: Option<u32>,
) -> Result<(), String> {
    let mut pass = task.child(0);
    pass.iterations.push(iteration);
    let mut between = task;
    between.stage = Stage::Repeat { iteration, more };
    let resume = between.resume;
    txn.schedule(resume, [pass, between].into_iter())
}

/// CR 608.2c: after a pass, the repeat reads `again` as a condition printed
/// after the body's last step of that pass. A capped repeat stops once its
/// repeats are used; an uncapped one is bounded by its checked progress, so
/// reaching [`REPEAT_LIMIT`] is a rules fault, never a silent stop.
pub(super) fn repeat_after(
    txn: &mut RulesTxn,
    task: Task,
    node: &Node,
    iteration: u32,
    more: Option<u32>,
) -> Result<(), String> {
    let Node::Repeat { body, again, .. } = node else {
        return Err("missing repeat node".into());
    };
    let Node::Seq(steps) = body.as_ref() else {
        return Err("repeat body is not a sequence".into());
    };
    let mut reader = task.child(0);
    reader.iterations.push(iteration);
    reader.path.push(steps.len() as u32);
    // CR 800.4a: if the flipper left, this pass produced no result.
    // Never continue on an earlier pass's win or invent a terminal loss.
    let flipper = node.repeated_flipper();
    let missing = if let Some(player) = flipper
        && let Some(flip) = steps.first().and_then(Node::kept)
        && txn.kept_result(&reader, flip)?.is_none()
    {
        if txn.chooser(&task, player)?.is_some() {
            return Err("missing called flip for a live player".into());
        }
        true
    } else {
        false
    };
    if more == Some(0) || missing || !txn.condition(&reader, again)? {
        if flipper.is_some() {
            evaluated::record_number(txn, &task, Quantity::from_u64(iteration.into()))?;
        }
        return txn.return_kernel(task.resume);
    }
    let next = iteration + 1;
    if next >= REPEAT_LIMIT {
        return Err(txn.capacity_error(RuleFault::RepeatCapacityExceeded {
            capacity: REPEAT_LIMIT,
            requested: next + 1,
        }));
    }
    repeat_pass(txn, task, next, more.map(|more| more - 1))
}

/// CR 402.3, 701.20e: compose::inspection asks about a private match
/// regardless of the cards. Publishing either answer could distinguish a
/// miss from a decline. Follow the same nested offers as `performable`.
pub(in crate::engine::kir::control) fn offered_without_private_read(node: &Node) -> bool {
    match node.unnamed() {
        Node::If {
            otherwise: None, ..
        } => true,
        Node::Seq(steps)
        | Node::Choose {
            domain: ChoiceDomain::Instructions { options: steps, .. },
            ..
        } => steps.iter().any(offered_without_private_read),
        Node::Inspect {
            source: InspectSource::Objects { .. },
            visibility: InspectVisibility::Public,
            body,
            ..
        }
        | Node::Choose {
            domain:
                ChoiceDomain::Value {
                    kind: ValueDomain::CounterKind,
                },
            body,
            ..
        } => offered_without_private_read(body),
        _ => false,
    }
}

fn performable(txn: &RulesTxn, task: &Task, node: &Node) -> Result<bool, String> {
    let node = node.unnamed();
    Ok(match node {
        Node::Seq(nodes) => {
            for node in nodes {
                // A local dependent move can only become possible once the
                // earlier step of this optional sequence has been performed.
                if matches!(
                    node.verb(),
                    Some(Verb::Move {
                        what: SetExpr::Past {
                            of: Past::Step { .. },
                            ..
                        },
                        ..
                    })
                ) {
                    continue;
                }
                if txn.performable(task, node)? {
                    return Ok(true);
                }
            }
            false
        }
        Node::Do(Verb::CopyStackObject { what, copier, .. }) => {
            txn.control_players(task, copier)?
                .into_iter()
                .any(|player| txn.is_live(player))
                && txn.copy_operand_present(txn.kernel_root()?, *what)?
        }
        Node::Do(Verb::RemoveCounters {
            from,
            counter,
            amount,
        }) => {
            // CR 608.2d: only a counted removal is optional.
            matches!((counter_placement::counter_removal(txn, task, from, counter.as_ref(), amount.as_ref())?, amount),
                (Some(EventGroup::Occurrence { proposed: ProposedEvent::RemoveCounters { counters, .. } }), Some(amount))
                    if counters[0].amount == *amount)
        }
        // CR 608.2b/d: use execution's target capture without installing
        // the grant or allocating a timestamp before the choice.
        Node::Do(verb @ Verb::Continuous(_)) if mtg_contracts::kir::optional_feasible(node) => {
            txn.nested_continuous_kind(task, verb)?.is_some()
        }
        Node::Do(Verb::SetCombatRules { affects, rules, .. }) => !txn
            .combat_rule_kinds(txn.kernel_root()?, Some(task), affects, rules)?
            .is_empty(),
        node if node.attachment_operands().is_some() => attach::possible(txn, task, node)?,
        // CR 608.2d: probe the same action with all candidates. No
        // selection is committed before the optional is accepted.
        Node::Choose { var, body, .. }
            if let Some((set, minimum, _)) = node.fixed_battlefield_choice() =>
        {
            let pool = txn.control_objects(task, set)?;
            let enough = Quantity::from(pool.len() as i64) >= *minimum;
            let mut child = task.child(0);
            child.bindings.insert(*var, Binding::Objects(pool));
            enough && txn.performable(&child, body)?
        }
        Node::Do(verb) if verb.is_evaluated() => txn.evaluated_performable(task, verb)?,
        // CR 701.34a: zero permanents and players is a legal choice.
        node if node.proliferate_choice() => true,
        // CR 700.3, 701.20a: before the reveal only existence matters,
        // never a hidden characteristic. Afterwards read the public set.
        node if let Some(set) = node.separated() => !txn.control_objects(task, set)?.is_empty(),
        Node::Inspect {
            viewer,
            source: source @ (InspectSource::LibraryTop { .. } | InspectSource::Hand { .. }),
            ..
        } if mtg_contracts::kir::optional_feasible(node) => txn
            .inspected_cards(task, viewer, source)?
            .is_some_and(|(_, cards, _, _)| !cards.is_empty()),
        // CR 701.23a, 701.23g: a player may search an empty library.
        Node::Inspect {
            source: InspectSource::Search { of, .. },
            ..
        } => (txn.control_players(task, of)?.into_iter()).any(|player| txn.is_live(player)),
        // CR 701.20a: revealing cards already looked at is possible exactly
        // when what is done with them is; the body reads the looked-at
        // binding, which is live here.
        Node::Inspect {
            source: InspectSource::Objects { .. },
            visibility: InspectVisibility::Public,
            body,
            ..
        } => txn.performable(task, body)?,
        // CR 701.15a: goading needs a creature still there.
        Node::Do(Verb::DesignateObjects { on, .. }) => !txn.control_objects(task, on)?.is_empty(),
        Node::Do(Verb::AddMana { .. }) => true,
        Node::Do(Verb::GiveCounters { player, .. }) => txn
            .control_players(task, player)?
            .into_iter()
            .any(|player| txn.is_live(player)),
        // CR 122.5, 608.2d: a move needs both live ends and the counters.
        Node::Do(verb @ Verb::TransferCounters { .. }) => task.transfer_possible(txn, verb)?,
        // CR 608.2d: a counter kind can be chosen only when the move it
        // names can happen with one of them.
        Node::Choose {
            domain:
                ChoiceDomain::Value {
                    kind: ValueDomain::CounterKind,
                },
            body,
            ..
        } => txn.performable(task, body)?,
        // CR 608.2d, 701.30b: with no opponent left there is no clash; the
        // instructions after the choice are done with whoever is chosen.
        Node::Choose {
            domain: ChoiceDomain::Players { players, .. },
            ..
        } => !txn.control_players(task, players)?.is_empty(),
        // CR 608.2d: a value from a nonempty domain can always be chosen.
        Node::Choose {
            domain: ChoiceDomain::Value { .. },
            ..
        } => true,
        Node::Choose {
            domain: ChoiceDomain::Division { .. },
            ..
        } => txn.division_possible(task, node)?,
        Node::Choose {
            domain: domain @ ChoiceDomain::Instructions { .. },
            ..
        } => !txn.possible_options(task, domain)?.is_empty(),
        // CR 609.3: if accepted, do as much as possible on a match.
        node if offered_without_private_read(node) => true,
        // The checker admits optional bodies of the verbs above only
        // (`kir::optional_feasible`).
        _ => return Err("optional body outside kir::optional_feasible".into()),
    })
}
