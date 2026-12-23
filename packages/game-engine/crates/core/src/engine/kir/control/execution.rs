use super::*;

/// CR 118.3, 118.12, 800.4a. The node fixes the price even if the payer
/// has left. Only a payable cost supplies a debit event.
fn scalar_payment(
    txn: &RulesTxn,
    task: &Task,
    node: &Node,
    player: PlayerId,
) -> Result<(Quantity, Option<ProposedEvent>), String> {
    let (Node::IfPays { payer, payment, .. } | Node::UnlessPays { payer, payment, .. }) = node
    else {
        return Err("missing scalar payment".into());
    };
    if txn.control_players(task, payer)? != [player] {
        return Err("kernel payer differs from its node".into());
    }
    match payment {
        ResolutionCost::PayLife { amount } => {
            let defined;
            let task = match node {
                Node::IfPays { x: Some(x), .. } => {
                    let Some(value) = defined_x(txn, task, x)? else {
                        return Ok((Quantity::zero(), None));
                    };
                    defined = task.with_number(x.var, value)?;
                    &defined
                }
                _ => task,
            };
            let amount = txn.control_amount(task, amount)?;
            let event = (txn.is_live(player) && txn.can_pay_life(player, &amount)?)
                .then(|| activation_payment::life_cost_event(player, amount.clone()));
            Ok((amount, event))
        }
        ResolutionCost::RemovePlayerCounters { counter, amount } => {
            let event = txn.can_pay_counters(player, *counter, amount).then(|| {
                ProposedEvent::RemovePlayerCounters {
                    player,
                    counter: *counter,
                    amount: amount.clone(),
                }
            });
            Ok((amount.clone(), event))
        }
        _ => Err("invalid scalar cost".into()),
    }
}

/// CR 107.3c, 608.2h: the value the text gives a payment's X, determined
/// once: read as the payment is offered, then the number the waiting offer
/// holds, which a player's departure doesn't change. `None` when nothing
/// supplies it. CR 107.1b: never below zero.
fn defined_x(txn: &RulesTxn, task: &Task, x: &PaidX) -> Result<Option<Quantity>, String> {
    let PaidXValue::Defined { amount } = &x.value else {
        return Err("a chosen X is not paid in life".into());
    };
    if let Some(held) = task.scalar_payment() {
        return Ok(Some(held.clone()));
    }
    Ok(match txn.evaluated_amount(task, amount)? {
        Resolved::Present(value) => Some(value.max(Quantity::zero())),
        Resolved::Absent(_) => None,
    })
}

impl RulesTxn {
    /// CR 107.3f: the most X the payer of the payment waiting at `resume`
    /// may choose, read now; `None` when the text prints no maximum.
    #[inline]
    pub(in crate::engine) fn payment_x_maximum(
        &self,
        resume: FrameLink,
    ) -> Result<Option<Quantity>, String> {
        payment_x_maximum(self, resume)
    }

    /// CR 608.2d, 800.4a: a departure can change the entire mandatory domain.
    #[inline]
    pub(in crate::engine) fn refresh_action_choice(&mut self) -> Result<(), String> {
        refresh_action_choice(self)
    }

    /// CR 118.12. The pending choice stays installed through this one debit.
    #[inline]
    pub(in crate::engine) fn accepted_counter_payment(
        &self,
    ) -> Result<(BatchCause, EventGroup), String> {
        accepted_counter_payment(self)
    }

    #[inline]
    pub(in crate::engine) fn validate_kernel_task(
        &self,
        task: &Task,
        depth: usize,
    ) -> Result<(), String> {
        validate_kernel_task(self, task, depth)
    }

    #[inline]
    pub(in crate::engine) fn step_kernel_task(&mut self, task: Task) -> Result<(), String> {
        step_kernel_task(self, task)
    }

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
    pub(super) fn performable(&self, task: &Task, node: &Node) -> Result<bool, String> {
        performable(self, task, node)
    }

    #[inline]
    pub(in crate::engine) fn kernel_mana_requirement(
        &self,
        resume: FrameLink,
    ) -> Result<(PlayerId, u32, std::borrow::Cow<'_, ManaRequirement>), String> {
        kernel_mana_requirement(self, resume)
    }

    #[inline]
    /// CR 107.3f: `x` is the X the payer chose; until they choose, the
    /// price reads X as 0.
    pub(in crate::engine) fn bind_resolution_mana(
        &self,
        task: &Task,
        requirement: &ManaRequirement,
        x: Option<&Quantity>,
    ) -> Result<ManaCost, String> {
        bind_resolution_mana(self, task, requirement, x)
    }

    /// CR 118.3, 118.12: `able` is whether the payer could pay: false when
    /// the payment was abandoned or could not be completed. CR 107.3f: a
    /// paid body reads the X `payment` chose.
    #[inline]
    pub(in crate::engine) fn finish_kernel_payment(
        &mut self,
        resume: FrameLink,
        payment: Option<(&CommittedBatch, Option<Quantity>)>,
        able: bool,
    ) -> Result<(), String> {
        finish_kernel_payment(self, resume, payment, able)
    }

    /// CR 118.3, 118.12, 608.2d: settle one decision step, one player's
    /// optional action or a resolution payment, and continue. The one place
    /// a decision is recorded for a later sibling's "if you do/don't"
    /// (`Cond::Decision`). `able` is whether the player could start the
    /// action or payment (CR 118.3): a player who couldn't recorded "can't",
    /// whatever they answered. `accepted` is whether they chose to; a
    /// replacement of what they then did doesn't change it (CR 118.11-12).
    /// An optional action and `IfPays` perform their node when accepted,
    /// `UnlessPays` when not (CR 118.12a).
    #[inline]
    pub(super) fn decide(
        &mut self,
        task: Task,
        node: &Node,
        able: bool,
        accepted: bool,
    ) -> Result<(), String> {
        decide(self, task, node, able, accepted)
    }
}

fn accepted_counter_payment(txn: &RulesTxn) -> Result<(BatchCause, EventGroup), String> {
    let Frame::Kernel { task } = &txn.state.rules.frame else {
        return Err("missing payment task".into());
    };
    let Stage::Ask(AskKind::ScalarPayment { payer, amount }) = &task.stage else {
        return Err("missing payment offer".into());
    };
    let (node, block) = txn.node_at(task)?;
    let (price, Some(proposed)) = scalar_payment(txn, task, node, *payer)? else {
        return Err("unpayable cost".into());
    };
    if price != *amount
        || !txn
            .state
            .rules
            .pending
            .as_ref()
            .ok_or("missing payment decision")?
            .flag(Flag::Accept)?
    {
        return Err("payment was not accepted".into());
    }
    Ok((
        txn.instruction_cause(txn.kernel_root()?, block)?,
        EventGroup::Occurrence { proposed },
    ))
}

fn validate_kernel_task(txn: &RulesTxn, task: &Task, depth: usize) -> Result<(), String> {
    let (node, _) = txn.node_at(task)?;
    let root = txn.kernel_root()?;
    txn.validate_resolving(root)?;
    if root
        .condition_check
        .as_ref()
        .is_some_and(|check| !check.passed)
    {
        return Err("snapshot kernel task after failed intervening condition".into());
    }
    if task.chooser().is_some_and(|p| p.0 >= 4) {
        return Err("invalid kernel chooser".into());
    }
    if !matches!(task.stage, Stage::Complete { .. })
        && !matches!(txn.state.rules.frames.get(1), Some(Frame::Kernel { task }) if matches!(task.stage, Stage::Complete { .. }))
    {
        return Err("missing kernel completion".into());
    }
    txn.validate_step_address(task)?;
    // The step the current frame resumes still owns its picks and progress
    // while that frame's decision is active: a replacement order replays it
    // (CR 616.1) and a reveal as drawn continues its draws (CR 702.94a).
    let resumed = txn.state.rules.frame.parent() == Some(FrameLink(depth));
    let active = depth == txn.state.rules.frames.len() || resumed;
    match (&task.stage, node) {
        (Stage::Step(StepProgress::Search { search: progress }), Node::Do(Verb::Search { .. }))
            if active =>
        {
            txn.validate_search(task, progress)
        }
        (Stage::Step(StepProgress::PartitionCaptured { captured }), Node::Do(_)) if active => {
            txn.validate_partition(task, captured)
        }
        (Stage::Step(progress), Node::Do(verb @ Verb::Draw { .. })) if active => {
            txn.validate_sequence(task, progress, verb, resumed)
        }
        // CR 608.2h, 121.2c: a member's draws, staged with the count fixed
        // before the first member drew, wait for the members before it.
        (Stage::Step(progress), Node::Do(verb @ Verb::Draw { .. }))
            if txn.player_action_scope(task)?.is_some() && progress.unstarted_sequence() =>
        {
            txn.validate_sequence(task, progress, verb, false)
        }
        (
            Stage::Step(progress @ StepProgress::Collect { .. }),
            Node::Do(Verb::Sacrifice { .. } | Verb::Discard { .. }),
        ) if active => txn.validate_collect(task, progress),
        (
            Stage::Step(progress @ StepProgress::Sample { .. }),
            Node::Do(Verb::Discard { random: true, .. }),
        ) if active => txn.validate_sample(task, progress),
        (
            Stage::Step(StepProgress::RandomChoice { .. }),
            Node::Choose {
                chooser: ChoiceBy::Random { .. },
                ..
            },
        ) if active => txn.validate_random_choice(task),
        (Stage::Step(StepProgress::Plays { play }), Node::Do(Verb::Play { .. })) => {
            txn.validate_plays(task, play, depth)
        }
        (Stage::Step(progress @ StepProgress::Moves { .. }), Node::Do(Verb::Move { .. }))
            if active =>
        {
            txn.validate_moves(task, progress)
        }
        (Stage::Ask(AskKind::Divide { .. }), node) => txn.validate_division(task, node),
        (Stage::Ask(AskKind::Mana { .. }), node) => txn.validate_mana(task, node),
        (Stage::Step(StepProgress::Transfer { .. }), Node::Do(Verb::TransferCounters { .. }))
            if txn.specialist_resumes(depth) =>
        {
            Ok(())
        }
        // A specialist transaction holds this saved task as its parent.
        (Stage::Step(StepProgress::Damage { .. } | StepProgress::Counters { .. }), Node::Do(_))
            if txn.specialist_resumes(depth) =>
        {
            Ok(())
        }

        (Stage::Complete { outcomes, .. }, _)
            if task.resume == FrameLink(0)
                && task.path.is_empty()
                && task.iterations.is_empty()
                && task.bindings.is_empty()
                && depth == 1
                && depth < txn.state.rules.frames.len() =>
        {
            txn.validate_step_results()?;
            let instruction =
                &txn.program_for(txn.entry(root.stack_id)?)?.instructions[root.cursor as usize];
            for outcome in outcomes {
                txn.validate_counter_outcome(root, root.cursor, instruction, outcome)?;
            }
            Ok(())
        }
        (Stage::AwaitProcedure, Node::Do(verb))
            if depth < txn.state.rules.frames.len() && txn.procedure_child(depth, verb) =>
        {
            Ok(())
        }
        (Stage::FinishPlayerAction { .. }, Node::Perform { .. }) => task.completion(txn).map(drop),
        (Stage::FinishAction { binding }, Node::Perform { .. }) => {
            // The action itself may already have changed the participant's
            // counters and characteristics. Authenticate the original actor
            // and incarnation independently of those mutable facts.
            txn.validate_fact_identity(&binding.participant)?;
            let current = task.participant(txn)?.ok_or("invalid suspended action")?;
            if binding.origin != current.origin
                || binding.role != current.role
                || binding.action != current.action
                || binding.participant.zone != Zone::Battlefield
                || binding.participant.object != current.participant.object
                // CR 701.44a–b, 800.4a. A change of control cannot reassign
                // an action in progress. The child binding and any placement
                // record authenticate the actor independently of current control.
                || !txn.state.rules.original_seating.contains(&binding.participant.controller)
            {
                return Err("invalid suspended action".into());
            }
            Ok(())
        }
        (Stage::Run, _) => Ok(()),
        // CR 608.2c: between passes; a capped repeat keeps its remaining count.
        (Stage::Repeat { iteration, more }, Node::Repeat { more: capped, .. })
            if *iteration < REPEAT_LIMIT && more.is_some() == capped.is_some() =>
        {
            Ok(())
        }
        (
            Stage::Order { remaining, done },
            Node::ForEach {
                over:
                    Domain::Objects {
                        set: SetExpr::TappedFor { .. },
                    },
                ..
            },
        ) => in_turn::validate_order(txn, remaining, *done),
        // The saved chooser is the one the admitted node names.
        (
            Stage::Ask(AskKind::Optional { chooser }),
            Node::Optional {
                chooser: named,
                up_to: false,
                node: child,
            },
        ) => {
            if txn.control_players(task, named)? != [*chooser]
                || (child.attachment_operands().is_some() && !txn.performable(task, child)?)
            {
                return Err("kernel chooser differs from its node".into());
            }
            Ok(())
        }
        (
            Stage::Ask(AskKind::Value { chooser }),
            Node::Choose {
                chooser: ChoiceBy::Decision { player: named },
                domain: ChoiceDomain::Value { .. } | ChoiceDomain::Instructions { .. },
                ..
            },
        ) if txn.control_players(task, named)? == [*chooser] => Ok(()),
        (
            Stage::Ask(AskKind::Each { .. }),
            node @ Node::Choose {
                chooser: ChoiceBy::Each { .. },
                ..
            },
        ) => txn.validate_each_stage(task, node),
        // CR 701.38a: the vote is this resolution's own record between the
        // node's words; the ballots cast and the voters left are a
        // subsequence of the seats in turn order from the starting player,
        // and every player still in the game is among them, so each votes.
        // A ballot cast before its voter left stays (CR 800.4a).
        (
            Stage::Ask(AskKind::Vote { remaining, record }),
            Node::Choose {
                chooser: ChoiceBy::Vote { starting },
                domain: ChoiceDomain::Words { words },
                ..
            },
        ) => {
            let [starting] = txn.control_players(task, starting)?[..] else {
                return Err("a vote starts with one player".into());
            };
            let cast = txn.own_ballots(*record, words)?;
            if vote_order(starting).any(|seat| {
                txn.is_live(seat)
                    && !remaining.contains(&seat)
                    && cast.iter().all(|ballot| ballot.voter != seat)
            }) {
                return Err("a live seat is missing from its vote".into());
            }
            let mut ordered = cast
                .iter()
                .map(|ballot| ballot.voter)
                .chain(remaining.iter().copied());
            let mut next = ordered.next();
            for seat in vote_order(starting) {
                if next == Some(seat) {
                    next = ordered.next();
                }
            }
            if remaining.is_empty() || next.is_some() {
                return Err("invalid vote progress".into());
            }
            Ok(())
        }
        (
            Stage::Ask(AskKind::OptionalDraws { remaining, choices }),
            Node::Optional {
                chooser: named,
                up_to,
                node,
            },
        ) if (named.is_group() || *up_to)
            && matches!(node.verb(), Some(Verb::Draw { player, .. }) if player == named) =>
        {
            // CR 107.1c: a count from 0 to N, or all or none of the draw.
            let most = txn.optional_draw_count(task)?;
            if choices.iter().any(|(_, count)| {
                count.is_negative()
                    || *count > most
                    || (!*up_to && *count != Quantity::zero() && *count != most)
            }) {
                return Err("invalid optional draw count".into());
            }
            if !named.is_group() {
                return if remaining.len() == 1 && choices.is_empty() {
                    Ok(())
                } else {
                    Err("invalid optional draw chooser".into())
                };
            }
            let controller = txn.entry(root.stack_id)?.controller;
            let mut ordered = choices
                .iter()
                .map(|(player, _)| *player)
                .chain(remaining.iter().copied());
            let mut next = ordered.next();
            for player in txn
                .apnap_seats()
                .filter(|&player| *named == PlayerExpr::EachPlayer || player != controller)
            {
                if next == Some(player) {
                    next = ordered.next();
                }
            }
            if remaining.is_empty() || next.is_some() {
                return Err("invalid optional draw choices".into());
            }
            Ok(())
        }
        (
            Stage::Ask(AskKind::ObjectPayment { payer }),
            Node::IfPays {
                payer: named,
                payment:
                    ResolutionCost::Object {
                        cost: ObjectCost::Chosen(_),
                    },
                ..
            }
            | Node::UnlessPays {
                payer: named,
                payment:
                    ResolutionCost::Object {
                        cost: ObjectCost::Chosen(_),
                    },
                ..
            },
        ) => {
            if txn.control_players(task, named)? != [*payer] {
                return Err("kernel object payment differs from its node".into());
            }
            Ok(())
        }
        // CR 118.12: the saved payer and amount are the admitted terms.
        (Stage::Ask(AskKind::ScalarPayment { payer, amount }), _) => {
            let (price, event) = scalar_payment(txn, task, node, *payer)?;
            // CR 104.3a, 800.4a/j. Between concession and the next step a
            // departed payer still owns the offer that will be skipped.
            if price != *amount || (txn.is_live(*payer) && event.is_none()) {
                return Err("kernel payment differs from its node".into());
            }
            // CR 608.2h: the held X was read as the payment was offered;
            // only a player's departure since then can change that reading.
            if let Node::IfPays { x: Some(x), .. } = node {
                let mut offered = task.clone();
                offered.stage = Stage::Run;
                if defined_x(txn, &offered, x)?.as_ref() != Some(amount)
                    && (0..4).all(|seat| txn.is_live(PlayerId(seat)))
                {
                    return Err("kernel payment X differs from its definition".into());
                }
            }
            Ok(())
        }
        (
            Stage::Ask(AskKind::Pick {
                chooser,
                remaining,
                minimum,
                maximum,
                ..
            }),
            Node::Choose {
                chooser: ChoiceBy::Decision { player: named },
                domain:
                    ChoiceDomain::Objects {
                        set: from,
                        minimum: admitted_minimum,
                        maximum: admitted_maximum,
                    },
                ..
            },
        ) if !matches!(from, SetExpr::Revealed { var, .. } if inspected_pick(task, node, *var))
            && minimum <= maximum
            && !remaining.is_empty()
            && *maximum > 0
            && remaining.iter().collect::<BTreeSet<_>>().len() == remaining.len() =>
        {
            if node.attachment_operands().is_some() {
                return if current_pick(txn, task, node)? {
                    Ok(())
                } else {
                    Err("kernel attachment pick differs from its legal pairs".into())
                };
            }
            if txn.control_players(task, named)? != [*chooser] {
                return Err("kernel choice differs from its chooser".into());
            }
            // CR 800.4a: a departure can change eligibility in either
            // direction. The saved bounds describe the original offer.
            let bound = |amount: &Amount| -> Result<usize, String> {
                if matches!(amount, Amount::Count { set } if set == from) {
                    return Ok(remaining.len());
                }
                Ok(capped(&txn.control_amount(task, amount)?, remaining.len()))
            };
            if *minimum != bound(admitted_minimum)? || *maximum != bound(admitted_maximum)? {
                return Err("kernel choice differs from its bounds".into());
            }
            Ok(())
        }
        // CR 700.3, 701.20e: one choice over the inspected pool, with the
        // eligible cards and bounds the node gives now.
        (
            Stage::Ask(AskKind::PickInspected {
                chooser,
                eligible,
                minimum,
                maximum,
            }),
            Node::Choose {
                chooser: ChoiceBy::Decision { player: named },
                domain:
                    ChoiceDomain::Objects {
                        set:
                            from @ SetExpr::Revealed {
                                var: pool_var,
                                except,
                                ..
                            },
                        minimum: admitted_minimum,
                        maximum: admitted_maximum,
                    },
                ..
            },
        ) => {
            if txn.control_players(task, named)? != [*chooser] {
                return Err("kernel choice differs from its chooser".into());
            }
            if !txn.is_live(*chooser) {
                return Ok(());
            }
            let bound = |q: Quantity| (q.to_u32().unwrap_or(u32::MAX) as usize).min(eligible.len());
            // CR 800.4a: a concession may remove inspected cards after the
            // question was installed; the rest are still the eligible ones.
            let pool = txn.revealed_objects(task, *pool_var, &Pred::default(), *except)?;
            if !inspected_pick(task, node, *pool_var)
                || eligible
                    .iter()
                    .any(|object| txn.current(*object).is_ok() && !pool.contains(object))
                || txn.control_objects(task, from)? != txn.inspected_offer(eligible)
                || bound(txn.control_amount(task, admitted_minimum)?) != *minimum
                || bound(txn.control_amount(task, admitted_maximum)?) != *maximum
                || minimum > maximum
            {
                return Err("invalid inspected choice".into());
            }
            Ok(())
        }
        // CR 608.2d, 800.4a: the saved candidates are the admitted
        // domain's players, less any who have since left the game.
        (
            Stage::Ask(AskKind::PickPlayers {
                chooser,
                candidates,
                minimum,
                maximum,
            }),
            Node::Choose {
                chooser: ChoiceBy::Decision { player: named },
                domain: ChoiceDomain::Players { players, .. },
                ..
            },
        ) if minimum <= maximum
            && *maximum <= candidates.len()
            && !candidates.is_empty()
            && candidates.iter().collect::<BTreeSet<_>>().len() == candidates.len() =>
        {
            if txn.control_players(task, named)? != [*chooser] {
                return Err("kernel choice differs from its chooser".into());
            }
            let permitted = txn.control_players(task, players)?;
            if candidates
                .iter()
                .any(|player| txn.is_live(*player) && !permitted.contains(player))
            {
                return Err("kernel choice includes an unrelated player".into());
            }
            Ok(())
        }
        _ => Err("invalid kernel suspension".into()),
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
pub(super) fn current_pick(txn: &RulesTxn, task: &Task, node: &Node) -> Result<bool, String> {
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

/// CR 609.3: take as many as possible when fewer objects qualify.
pub(super) fn capped(n: &Quantity, available: usize) -> usize {
    (n.to_u32().unwrap_or(u32::MAX) as usize).min(available)
}

/// Public object choices use the viewer's handle order. An object that came
/// back while the choice was open has no handle until this step is published;
/// the question asked then is ordered again.
pub(super) fn ordered(txn: &RulesTxn, player: PlayerId, objects: Vec<ObjectId>) -> Vec<ObjectId> {
    let mut candidates = objects
        .into_iter()
        .map(|object| (txn.object_handle_id(player, object).ok(), object))
        .collect::<Vec<_>>();
    candidates.sort_by(|left, right| left.0.cmp(&right.0));
    candidates.into_iter().map(|(_, object)| object).collect()
}

fn step_kernel_task(txn: &mut RulesTxn, mut task: Task) -> Result<(), String> {
    let (node, block) = txn.node_at(&task)?;
    let node = node.clone();
    if task.pending_action().is_some() || matches!(task.stage, Stage::FinishPlayerAction { .. }) {
        if let Stage::FinishPlayerAction { player, .. } = task.stage
            && !txn.is_live(player)
        {
            return txn.return_kernel(task.resume);
        }
        let completion = Box::new(task.completion(txn)?);
        let actual = txn.commit(
            ProposedEvent::CompleteAction { completion },
            txn.instruction_cause(txn.kernel_root()?, block)?,
        )?;
        txn.kernel_results()?.push(InstructionOutcome::Effect {
            actual: Some(actual),
        });
        return txn.return_kernel(task.resume);
    }
    if let Some((chooser, remaining, minimum, maximum)) = task.object_pick() {
        // A concession may remove a candidate or change the Equipment's
        // controller. Rebuild the question without consuming a stale answer.
        if node.attachment_operands().is_some() && !current_pick(txn, &task, &node)? {
            txn.rules_mut().pending = None;
            task.stage = Stage::Run;
            txn.install_kernel(task);
            return Ok(());
        }
        let pending = txn.rules_mut().pending.take();
        if !txn.is_live(chooser) {
            return skip_pick(txn, task);
        }
        let Node::Choose { var, .. } = &node else {
            return Err("missing choose node".into());
        };
        let (offered, min, max) =
            queries::offered_pick(txn, &task, &node, remaining, minimum, maximum)?;
        if offered.is_empty() {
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
        return bind_pick(txn, task, *var, objects);
    }
    match &task.stage {
        Stage::Step(StepProgress::Search { search: progress }) => {
            let progress = progress.clone();
            return txn.step_search(task, progress);
        }
        Stage::Step(StepProgress::PartitionCaptured { captured }) => {
            let captured = captured.clone();
            return txn.step_partition(task, captured);
        }
        Stage::Step(StepProgress::Sequence { .. }) => return txn.step_sequence(task),
        Stage::Step(StepProgress::Collect { .. }) => return txn.step_collect(task),
        Stage::Step(StepProgress::Sample { .. }) => return txn.step_sample(task),
        Stage::Step(StepProgress::RandomChoice { .. }) => return txn.step_random_choice(task),
        Stage::Step(StepProgress::Moves { .. }) => return txn.step_moves(task),
        Stage::Step(StepProgress::Plays { .. }) => return txn.step_plays(task),
        Stage::Step(_) => return Err("a specialist transaction resumes this step".into()),
        &Stage::Repeat { iteration, more } => {
            return repeat_after(txn, task, &node, iteration, more);
        }
        Stage::Order { remaining, done } => {
            let (remaining, done) = (remaining.clone(), *done);
            return in_turn::advance(txn, task, remaining, done);
        }
        _ => {}
    }
    if let Stage::Ask(AskKind::ObjectPayment { payer }) = task.stage {
        let input = txn.rules_mut().pending.take();
        let required = matches!(node, Node::IfPays { required: true, .. });
        if !txn.is_live(payer) || !txn.still_offered(&task)? {
            return txn.decide(task, &node, false, false);
        }
        // CR 402.3: inability and decline give the same public answer.
        let input = input.ok_or("missing object payment decision")?;
        let choice = input.one()?;
        optional_answered(
            txn,
            &task,
            &node,
            payer,
            matches!(choice, Candidate::Object { .. }),
        )?;
        let candidates = txn.object_payment_candidates(payer, &node)?;
        return match choice {
            // CR 118.3: declining a private offer with no eligible
            // card is being unable to pay.
            Candidate::Flag {
                flag: Flag::Decline,
            } if !required => txn.decide(task, &node, !candidates.is_empty(), false),
            Candidate::Object { object } => {
                if !candidates.contains(object) {
                    return Err("ineligible kernel object payment".into());
                }
                let cost = RulesTxn::resolution_object_cost(&node)
                    .ok_or("missing resolution object cost")?;
                pay_object(txn, task, &node, block, payer, *object, cost.action)
            }
            _ => Err("invalid object payment decision".into()),
        };
    }
    if matches!(task.stage, Stage::Ask(AskKind::Each { .. })) {
        return txn.answer_each_choice(task, &node);
    }
    if let Stage::Ask(AskKind::Vote {
        ref mut remaining,
        record,
    }) = task.stage
    {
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
            .insert(var, Binding::Ballots { record, ballots });
        txn.install_kernel(child);
        return Ok(());
    }
    if matches!(task.stage, Stage::Ask(AskKind::Divide { .. })) {
        return txn.answer_division(task, &node);
    }
    if matches!(task.stage, Stage::Ask(AskKind::Mana { .. })) {
        return txn.answer_mana(task);
    }
    if let Stage::Ask(AskKind::Value { chooser }) = task.stage {
        let input = txn.rules_mut().pending.take();
        if !txn.is_live(chooser) {
            return txn.return_kernel(task.resume);
        }
        if let Node::Choose {
            domain: ChoiceDomain::Instructions { options },
            ..
        } = &node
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
                Candidate::CounterKind { counter }
                    if task.movable_kinds(txn)?.contains(counter) =>
                {
                    ChosenValue::CounterKind {
                        counter: counter.clone(),
                    }
                }
                Candidate::CardType { kind } => ChosenValue::CardType { kind: *kind },
                _ => return Err("expected a chosen value".into()),
            }
        };
        if !value.within(&kind) {
            return Err("chosen value outside its domain".into());
        }
        let mut child = task.child(0);
        child.bindings.insert(var, Binding::Value(value));
        txn.install_kernel(child);
        return Ok(());
    }
    if let Stage::Ask(AskKind::PickPlayers {
        chooser,
        ref candidates,
        minimum,
        maximum,
    }) = task.stage
    {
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
        child.bindings.insert(var, Binding::Players(chosen));
        txn.install_kernel(child);
        return Ok(());
    }
    if let Stage::Ask(AskKind::PickInspected {
        chooser,
        ref eligible,
        minimum,
        maximum,
    }) = task.stage
    {
        let input = txn.rules_mut().pending.take();
        // CR 800.4a: a chooser who has left the game makes no choice.
        if !txn.is_live(chooser) {
            return txn.return_kernel(task.resume);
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
        let Some(Binding::Inspected { shown_to, .. }) = task.bindings.get(&pool) else {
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
        child.bindings.insert(var, binding);
        txn.install_kernel(child);
        return Ok(());
    }
    if let Stage::Ask(AskKind::ScalarPayment { payer, amount }) = &task.stage {
        let offered = txn.is_live(*payer) && txn.still_offered(&task)?;
        let accepted = offered
            && txn
                .state
                .rules
                .pending
                .as_ref()
                .ok_or("missing kernel decision")?
                .flag(Flag::Accept)?;
        if offered {
            optional_answered(txn, &task, &node, *payer, accepted)?;
        }
        if !accepted {
            txn.rules_mut().pending = None;
            return txn.decide(task, &node, offered, false);
        }
        let (price, Some(proposed)) = scalar_payment(txn, &task, &node, *payer)? else {
            return Err("unpayable kernel cost".into());
        };
        if price != *amount {
            return Err("kernel payment amount changed".into());
        }
        let batch = if price > Quantity::zero() {
            let frame = txn.kernel_root()?.clone();
            Some(txn.settle_resolution_cost(&frame, block, proposed)?)
        } else {
            None
        };
        txn.rules_mut().pending = None;
        // CR 107.3c: the body reads the X that was paid.
        let task = match &node {
            Node::IfPays { x: Some(x), .. } => task.with_number(x.var, price)?,
            _ => task,
        };
        return paid(txn, task, &node, batch.as_ref());
    }
    if let Some(player) = task.chooser() {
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
                    optional_answered(txn, &task, &node, player, perform)?;
                }
                return txn.decide(task, &node, offered, perform);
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
                    optional_answered(txn, &task, &node, player, draw_accepted(&count))?;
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
            | Stage::Ask(AskKind::Value { .. })
            | Stage::Ask(AskKind::Vote { .. })
            | Stage::Ask(AskKind::Each { .. })
            | Stage::Ask(AskKind::PickPlayers { .. })
            | Stage::Ask(AskKind::Divide { .. })
            | Stage::Ask(AskKind::Mana { .. })
            | Stage::Ask(AskKind::PickInspected { .. })
            | Stage::Ask(AskKind::ScalarPayment { .. })
            | Stage::Ask(AskKind::ObjectPayment { .. }) => {
                return Err("unexpected kernel input".into());
            }
        }
        return Ok(());
    }
    match &node {
        Node::Perform { actor, action, .. } => {
            let (player, finish) = if let Some(player) = task.acting_player(txn)? {
                (
                    player,
                    Stage::FinishPlayerAction {
                        player,
                        chosen: None,
                    },
                )
            } else if *action == mtg_contracts::kir::KeywordAction::ManifestDread {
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
            if *action == mtg_contracts::kir::KeywordAction::Tempt {
                txn.grant_ring(player)?;
            }
            let mut body = task.child(0).with_player(*actor, player)?;
            task.stage = finish;
            body.resume = txn.save_frame(Frame::Kernel {
                task: Box::new(task),
            });
            txn.install_kernel(body);
        }
        Node::BindObjects { var, set, .. } => {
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
            child.bindings.insert(*var, Binding::Objects(objects));
            txn.install_kernel(child);
        }
        Node::Seq(nodes) => {
            txn.schedule(task.resume, (0..nodes.len() as u32).map(|i| task.child(i)))?
        }
        // CR 608.2c, 608.2h: a capped repeat fixes its count as it begins.
        // CR 107.1b: a computed count below zero (an action performed N <= 0
        // times) performs no pass at all.
        Node::Repeat { more, .. } => {
            let more = match more {
                Some(more) => {
                    let more = txn.signed_control_amount(&task, more)?;
                    if more.is_negative() {
                        return txn.return_kernel(task.resume);
                    }
                    Some(more.to_u32().unwrap_or(u32::MAX))
                }
                None => None,
            };
            return repeat_pass(txn, task, 0, more);
        }
        Node::If {
            condition,
            otherwise,
            ..
        } => {
            if txn.condition(&task, condition)? {
                txn.install_kernel(task.child(0));
            } else if otherwise.is_some() {
                txn.install_kernel(task.child(1));
            } else {
                txn.return_kernel(task.resume)?;
            }
        }
        Node::Optional {
            chooser,
            up_to,
            node: child,
        } => {
            if chooser.is_group() || *up_to {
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
                return txn.decide(task, &node, false, false);
            };
            if action_spent(txn)? {
                return txn.decide(task, &node, true, false);
            }
            // CR 608.2d, 701.26a: no choice is offered to perform an
            // action that cannot be performed.
            if !txn.performable(&task, child)? {
                return txn.decide(task, &node, false, false);
            }
            task.stage = Stage::Ask(AskKind::Optional { chooser });
            txn.install_kernel(task);
        }
        Node::Attempt { actor, node: child } => {
            // CR 118.12, 800.4a: a departed player can't take the action.
            let able = txn.chooser(&task, actor)?.is_some() && txn.performable(&task, child)?;
            return txn.decide(task, &node, able, able);
        }
        Node::ForEach {
            over: Domain::Players { .. },
            ..
        } if txn.player_action_scope(&task.child(0))?.is_some() => {
            // CR 608.2e: schedule the actions, then bind each player when
            // the action is evaluated. A Seq child advances the action
            // address only after its earlier siblings have completed.
            txn.install_kernel(task.child(0));
        }
        // CR 120.3, 608.2h: every member deals its damage in the one event;
        // the action binds each member when it reads the member's amount.
        // An owner return moves its whole set the same way (CR 110.2a).
        Node::ForEach {
            over: Domain::Objects { .. },
            ..
        } if txn.object_action_scope(&task.child(0))?.is_some() => {
            txn.install_kernel(task.child(0));
        }
        Node::ForEach {
            over: Domain::Objects {
                set: SetExpr::TappedFor { .. },
            },
            ..
        } => return in_turn::start(txn, task),
        Node::ForEach { var, over, .. } => {
            let members = match over {
                Domain::Players { players } => txn
                    .control_players(&task, players)?
                    .into_iter()
                    .map(|player| Binding::Players(vec![player]))
                    .collect::<Vec<_>>(),
                Domain::Objects { set } => txn
                    .control_objects(&task, set)?
                    .into_iter()
                    .map(|id| Binding::Objects(vec![id]))
                    .collect(),
            };
            txn.schedule(
                task.resume,
                members.into_iter().enumerate().map(|(ordinal, member)| {
                    let mut child = task.child(0);
                    child.iterations.push(ordinal as u32);
                    child.bindings.insert(*var, member);
                    child
                }),
            )?;
        }
        // CR 705.1-705.2: a coin flip asks nobody. It takes one word of the
        // flipper's seeded stream in this step, so no flip is ever in
        // flight; replay re-derives it. A flipper who has left the game
        // flips nothing (CR 800.4a).
        Node::Choose {
            var,
            chooser: ChoiceBy::Random { player },
            domain:
                ChoiceDomain::Value {
                    kind: ValueDomain::Coin { called },
                },
            ..
        } => {
            let Some(player) = txn.chooser(&task, player)? else {
                return txn.return_kernel(task.resume);
            };
            let (heads, call) = txn.flip_coin(player, *called)?;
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
            child.bindings.insert(*var, Binding::Coin(flip));
            txn.install_kernel(child);
        }
        // CR 608.2d, 706.1: a die roll or a random pick may need several
        // words, so it settles through its own suspended stage.
        Node::Choose {
            chooser: ChoiceBy::Random { .. },
            ..
        } => return txn.begin_random_choice(task),
        // CR 101.4: each member's choices in APNAP order, then the body once.
        Node::Choose {
            chooser: ChoiceBy::Each { .. },
            ..
        } => return txn.begin_each_choice(task, &node),
        // CR 701.38a, 800.4a: each player still in the game votes once,
        // starting with the starting player and proceeding in turn order;
        // the vote's record is public as each ballot is cast (CR 101.4b).
        Node::Choose {
            chooser: ChoiceBy::Vote { starting },
            domain: ChoiceDomain::Words { words },
            ..
        } => {
            let [starting] = txn.control_players(&task, starting)?[..] else {
                return Err("a vote starts with one player".into());
            };
            let remaining: Vec<_> = vote_order(starting)
                .filter(|voter| txn.is_live(*voter))
                .collect();
            if remaining.is_empty() {
                return Err("a vote has no voter".into());
            }
            let record = txn.begin_vote(words.clone())?;
            task.stage = Stage::Ask(AskKind::Vote { remaining, record });
            txn.install_kernel(task);
        }
        Node::Choose {
            chooser: ChoiceBy::Decision { player: chooser },
            domain: domain @ (ChoiceDomain::Value { .. } | ChoiceDomain::Instructions { .. }),
            ..
        } => {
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
        }
        Node::Inspect {
            var,
            viewer,
            source,
            visibility,
            ..
        } => {
            let Some((viewer, cards, found, until)) = txn.inspected_cards(&task, viewer, source)?
            else {
                return txn.return_kernel(task.resume);
            };
            let shown_to = match visibility {
                mtg_contracts::kir::InspectVisibility::Public => Shown::All,
                mtg_contracts::kir::InspectVisibility::Private => Shown::Only(viewer),
                mtg_contracts::kir::InspectVisibility::Unshown => Shown::Nobody,
            };
            let source = txn.entry(txn.kernel_root()?.stack_id)?.source;
            txn.remember_inspection(&cards, shown_to, source)?;
            let mut child = task.child(0);
            child
                .bindings
                .insert(*var, Binding::Inspected { cards, shown_to });
            if let Some(until) = until {
                child.bindings.insert(
                    until,
                    Binding::Inspected {
                        cards: found,
                        shown_to,
                    },
                );
            }
            txn.install_kernel(child);
        }
        Node::Choose {
            var,
            chooser: ChoiceBy::Decision { player: chooser },
            domain:
                ChoiceDomain::Objects {
                    set: from,
                    minimum,
                    maximum,
                },
            ..
        } => {
            let (player, mut objects) = if node.attachment_operands().is_some() {
                let Some(pick) = attach::pick(txn, &task, &node)? else {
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
                && inspected_pick(&task, &node, *pool)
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
            if max == 0 {
                bind_pick(txn, task, *var, vec![])?;
            } else if (single && forced_pick(txn, from, &objects)?)
                || (!single && min == objects.len())
            {
                bind_pick(txn, task, *var, objects)?;
            } else {
                task.stage = Stage::Ask(AskKind::Pick {
                    chooser: player,
                    remaining: objects,
                    minimum: min,
                    maximum: max,
                });
                txn.install_kernel(task);
            }
        }
        Node::Choose {
            var,
            chooser: ChoiceBy::Decision { player: chooser },
            domain:
                ChoiceDomain::Players {
                    players,
                    minimum,
                    maximum,
                },
            ..
        } => {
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
            let bound =
                |q: Quantity| (q.to_u32().unwrap_or(u32::MAX) as usize).min(candidates.len());
            let (minimum, maximum) = (bound(min), bound(max));
            // An empty domain offers nothing, and a domain whose every
            // candidate must be chosen has one answer; either is bound
            // without asking, in the offer's (APNAP) order.
            if candidates.is_empty() || maximum == 0 || minimum == candidates.len() {
                let chosen = if maximum == 0 { vec![] } else { candidates };
                let mut child = task.child(0);
                child.bindings.insert(*var, Binding::Players(chosen));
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
        }
        Node::Choose {
            domain: ChoiceDomain::Division { .. },
            ..
        } => return txn.start_division(task, &node),
        // `kir::check` admits a per-type domain only for each player.
        Node::Choose {
            domain: ChoiceDomain::PerType { .. },
            ..
        } => return Err("a per-type choice is made for each player".into()),
        // `kir::check` admits words only for a vote, and a vote only over
        // words.
        Node::Choose {
            chooser: ChoiceBy::Vote { .. },
            ..
        }
        | Node::Choose {
            domain: ChoiceDomain::Words { .. },
            ..
        } => return Err("a vote is cast only over named words".into()),
        Node::UnlessPays { payer, payment, .. } | Node::IfPays { payer, payment, .. } => {
            // CR 800.4a: a payer who has left the game pays nothing.
            let Some(player) = txn.chooser(&task, payer)? else {
                return txn.decide(task, &node, false, false);
            };
            if matches!(node, Node::IfPays { .. }) && action_spent(txn)? {
                return txn.decide(task, &node, true, false);
            }
            match payment {
                ResolutionCost::Object {
                    cost: ObjectCost::Source { action },
                } => {
                    // CR 400.7, 701.21a, 701.13a: only sacrifice needs control.
                    let source = txn.entry(txn.kernel_root()?.stack_id)?.source_id()?;
                    let legal = match *action {
                        ChosenCostAction::Sacrifice => txn.sacrificeable(player, source),
                        ChosenCostAction::EXILE_FROM_BATTLEFIELD => {
                            txn.is_battlefield_object(source)
                        }
                        _ => return Err("unsupported source payment".into()),
                    };
                    if !legal {
                        return txn.decide(task, &node, false, false);
                    }
                    return pay_object(txn, task, &node, block, player, source, *action);
                }
                // Keep a private discard offer even with no matching card.
                // CR 400.2: only the payer may see the eligible hand objects.
                ResolutionCost::Object {
                    cost: ObjectCost::Chosen(_),
                } => {
                    task.stage = Stage::Ask(AskKind::ObjectPayment { payer: player });
                    txn.install_kernel(task);
                }
                ResolutionCost::PayLife { .. } | ResolutionCost::RemovePlayerCounters { .. } => {
                    if let (amount, Some(_)) = scalar_payment(txn, &task, &node, player)? {
                        task.stage = Stage::Ask(AskKind::ScalarPayment {
                            payer: player,
                            amount,
                        });
                        txn.install_kernel(task);
                    } else {
                        txn.decide(task, &node, false, false)?;
                    }
                }
                ResolutionCost::Mana { cost } => {
                    // CR 605.3a, 608.2h: the instruction determines this
                    // price before the payer can activate mana abilities.
                    let locked = txn.bind_resolution_mana(&task, cost, None)?;
                    if cost.colored.is_empty()
                        || txn.can_pay_for(
                            player,
                            &locked,
                            payments::ManaUse::Resolution {
                                x_cost: cost.contains_x,
                            },
                        )?
                        || txn
                            .state
                            .rules
                            .objects
                            .values()
                            .any(|object| txn.validate_mana_activation(player, object.id).is_ok())
                    {
                        txn.begin_kernel_payment(task, player, locked)?;
                    } else {
                        txn.decide(task, &node, false, false)?;
                    }
                }
                _ => return Err("unsupported resolution payment".into()),
            }
        }
        Node::Do(Verb::CopyStackObject { .. }) => {
            let frame = txn.begin_evaluated_procedure(task)?;
            txn.begin_spell_copies(frame)?;
        }
        Node::Do(verb @ (Verb::SetClassLevel { .. } | Verb::DesignateObjects { .. })) => {
            // CR 608.2c: "those creatures" are all it acted on, also one the
            // designation changes nothing about.
            let acted_on = match verb {
                Verb::DesignateObjects { on, .. } => txn.control_objects(&task, on)?,
                _ => vec![],
            };
            if let Some((cause, group)) = txn.designation_batch()? {
                txn.commit_batch(cause, group)?;
            }
            evaluated::record_acted_on(txn, &task, acted_on)?;
            txn.kernel_results()?
                .push(InstructionOutcome::Effect { actual: None });
            return txn.return_kernel(task.resume);
        }
        Node::Do(Verb::GiveCounters {
            player,
            counter,
            amount,
        }) => {
            return task.give_counters(txn, player, *counter, amount, block);
        }
        Node::Do(Verb::RemovePlayerCounters {
            player,
            counter,
            amount,
        }) => {
            if let Some(group) = task.player_counter_removal(txn, player, *counter, amount)? {
                let cause = txn.instruction_cause(txn.kernel_root()?, block)?;
                txn.commit_batch(cause, group)?;
            }
            txn.kernel_results()?
                .push(InstructionOutcome::Effect { actual: None });
            return txn.return_kernel(task.resume);
        }
        Node::Do(Verb::TransferCounters { .. }) => return task.start_transfer(txn, block),
        Node::Do(Verb::AddMana { .. }) => return txn.start_mana(task, &node),
        Node::Do(Verb::RemoveCounters {
            from,
            counter,
            amount,
        }) => {
            let cause = txn.instruction_cause(txn.kernel_root()?, block)?;
            // CR 608.2f: one batch; only a single recipient has one actual count.
            let mut removed = Quantity::zero();
            let actual = match counter_placement::counter_removal(
                txn,
                &task,
                from,
                counter.as_ref(),
                amount.as_ref(),
            )? {
                None => None,
                Some(group) => {
                    let single = matches!(group, EventGroup::Occurrence { .. });
                    let (batch, journal) =
                        txn.with_actual_journal(|txn| txn.commit_batch(cause, group))?;
                    for change in journal.actuals.iter().filter_map(Actual::counters) {
                        removed.subtract(&change.delta());
                    }
                    single.then(|| batch.result(&[]).cloned()).flatten()
                }
            };
            // CR 608.2c, 609.3: a later step reads the number really removed.
            if node
                .verb()
                .and_then(mtg_contracts::kir::producer_signature)
                .is_some()
            {
                evaluated::record_number(txn, &task, removed)?;
            }
            txn.kernel_results()?
                .push(InstructionOutcome::Effect { actual });
            txn.return_kernel(task.resume)?;
        }
        // CR 608.2c, 611.2c: subsequent effects of a distributed creation
        // each read only that member's actual result, in action order.
        _ if let Some(id) = node.verb().and_then(Verb::member_result)
            && let Some(members) = txn.player_action_members(&task)? =>
        {
            let mut actions = Vec::new();
            for (_, member) in members {
                if !txn.kept_objects(&member, id)?.is_empty() {
                    actions.push(member);
                }
            }
            txn.schedule(task.resume, actions.into_iter())?;
        }
        Node::Do(verb) if verb.is_evaluated() => {
            txn.evaluate_step(task, verb, block)?;
        }
        Node::Do(verb @ Verb::Continuous(_)) => {
            let verb = verb.clone();
            txn.nested_continuous(task, &verb, block)?;
        }
        Node::Do(
            verb @ (Verb::SetCombatRules { .. }
            | Verb::InstallReplacement { .. }
            | Verb::InstallRule { .. }),
        ) => {
            let verb = verb.clone();
            txn.nested_effect(task, &verb, block)?;
        }
        Node::Do(Verb::Attach { what, to }) => {
            txn.nested_attach(task, *what, *to, block)?;
        }
        Node::Do(Verb::AddPhases { phases }) => {
            let phases = phases.clone();
            txn.nested_add_phases(task, &phases)?;
        }
        Node::Do(Verb::SetDayNight { to }) => {
            let to = *to;
            txn.nested_set_day_night(task, to, block)?;
        }
        Node::Do(Verb::AddTurns { player, count }) => {
            let (player, count) = (player.clone(), *count);
            txn.nested_add_turns(task, &player, count)?;
        }
        Node::Do(Verb::Skip {
            player,
            what,
            times,
            during,
        }) => {
            let (player, skip) = (player.clone(), (*what, *times, *during));
            txn.nested_add_skips(task, &player, skip)?;
        }
        Node::Do(_) => return Err("kernel control requires an evaluated verb".into()),
        // CR 603.12: the enclosing payment already created this trigger
        // (`paid`); its decision is the event.
        Node::Reflexive {
            when: mtg_contracts::kir::ReflexiveWhen::Paid,
            ..
        } => txn.return_kernel(task.resume)?,
        Node::Reflexive {
            when:
                mtg_contracts::kir::ReflexiveWhen::Did {
                    of: Past::Kept { id },
                },
            ..
        } => {
            txn.collect_reflexive_step(&task, *id)?;
            txn.return_kernel(task.resume)?;
        }
        Node::Delayed { take, .. } => {
            let (frame, take) = (txn.kernel_root()?.clone(), take.clone());
            txn.create_delayed_trigger(&frame, &take)?;
            txn.return_kernel(task.resume)?;
        }
        Node::Reflexive { .. } => return Err("unsupported kernel trigger control".into()),
        Node::Keep { .. } => return Err("a kernel step is read without its name".into()),
    }
    Ok(())
}

/// CR 608.2c: performs pass `iteration` of a repeat's body, then returns to
/// the repeat between passes.
/// CR 701.38a: every seat in turn order, from `starting`.
fn vote_order(starting: PlayerId) -> impl Iterator<Item = PlayerId> {
    (0..4).map(move |offset| PlayerId((starting.0 + offset) % 4))
}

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
fn repeat_after(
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

/// CR 700.3, 701.20e: one answer picks a subset, either privately
/// looked at or an entire public pile. Recovery verifies the same scope.
fn inspected_pick(task: &Task, node: &Node, pool: u32) -> bool {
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

/// CR 402.3, 701.20e: compose::inspection asks about a private match
/// regardless of the cards. Publishing either answer could distinguish a
/// miss from a decline. Follow the same nested offers as `performable`.
pub(super) fn offered_without_private_read(node: &Node) -> bool {
    match node.unnamed() {
        Node::If {
            otherwise: None, ..
        } => true,
        Node::Seq(steps)
        | Node::Choose {
            domain: ChoiceDomain::Instructions { options: steps },
            ..
        } => steps.iter().any(offered_without_private_read),
        Node::Inspect {
            source: mtg_contracts::kir::InspectSource::Objects { .. },
            visibility: mtg_contracts::kir::InspectVisibility::Public,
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
                        what: SetExpr::Past { .. },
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
        node if let Some(pool) = node.pile_source() => !txn
            .revealed_objects(task, pool, &Pred::default(), None)?
            .is_empty(),
        Node::Inspect {
            viewer,
            source: source @ mtg_contracts::kir::InspectSource::LibraryTop { .. },
            visibility: mtg_contracts::kir::InspectVisibility::Public,
            ..
        } if mtg_contracts::kir::optional_feasible(node) => txn
            .inspected_cards(task, viewer, source)?
            .is_some_and(|(_, cards, _, _)| !cards.is_empty()),
        // CR 701.20a: revealing cards already looked at is possible exactly
        // when what is done with them is; the body reads the looked-at
        // binding, which is live here.
        Node::Inspect {
            source: mtg_contracts::kir::InspectSource::Objects { .. },
            visibility: mtg_contracts::kir::InspectVisibility::Public,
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
        Node::UnlessPays { node, .. } => txn.performable(&task.child(0), node)?,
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
            domain: ChoiceDomain::Instructions { options },
            ..
        } => !txn.possible_options(task, options)?.is_empty(),
        // CR 609.3: if accepted, do as much as possible on a match.
        node if offered_without_private_read(node) => true,
        // The checker admits optional bodies of the verbs above only
        // (`kir::optional_feasible`).
        _ => return Err("optional body outside kir::optional_feasible".into()),
    })
}

fn kernel_mana_requirement(
    txn: &RulesTxn,
    resume: FrameLink,
) -> Result<(PlayerId, u32, std::borrow::Cow<'_, ManaRequirement>), String> {
    use std::borrow::Cow;
    let Frame::Kernel { task } = txn.saved_frame(resume)? else {
        return Err("missing kernel payment parent".into());
    };
    let (node, block) = txn.node_at(task)?;
    match node {
        Node::UnlessPays {
            payer,
            payment: ResolutionCost::Mana { cost },
            ..
        }
        | Node::IfPays {
            payer,
            payment: ResolutionCost::Mana { cost },
            ..
        } => {
            let players = txn.control_players(task, payer)?;
            let [player] = players.as_slice() else {
                return Err("invalid kernel payer".into());
            };
            Ok((*player, block, Cow::Borrowed(cost)))
        }
        _ => Err("invalid kernel mana payment parent".into()),
    }
}

fn bind_resolution_mana(
    txn: &RulesTxn,
    task: &Task,
    requirement: &ManaRequirement,
    x: Option<&Quantity>,
) -> Result<ManaCost, String> {
    let chosen;
    let task = match txn.node_at(task)?.0 {
        Node::IfPays { x: Some(paid), .. } => {
            chosen = task.with_number(paid.var, x.cloned().unwrap_or_default())?;
            &chosen
        }
        _ if x.is_some() => return Err("payment X without its binder".into()),
        _ => task,
    };
    Ok(ManaCost {
        generic: txn.control_amount(task, &requirement.generic)?,
        colored: requirement.colored.clone(),
    })
}

fn payment_x_maximum(txn: &RulesTxn, resume: FrameLink) -> Result<Option<Quantity>, String> {
    let Frame::Kernel { task } = txn.saved_frame(resume)? else {
        return Err("missing kernel payment parent".into());
    };
    let Node::IfPays {
        x:
            Some(PaidX {
                value:
                    PaidXValue::Chosen {
                        maximum: Some(maximum),
                    },
                ..
            }),
        ..
    } = txn.node_at(task)?.0
    else {
        return Ok(None);
    };
    match txn.evaluated_amount(task, maximum)? {
        Resolved::Present(value) => Ok(Some(value.max(Quantity::zero()))),
        Resolved::Absent(_) => Err("payment X maximum read an absent operand".into()),
    }
}

fn finish_kernel_payment(
    txn: &mut RulesTxn,
    resume: FrameLink,
    payment: Option<(&CommittedBatch, Option<Quantity>)>,
    able: bool,
) -> Result<(), String> {
    let Frame::Kernel { task } = txn.saved_frame(resume)?.clone() else {
        return Err("invalid kernel payment parent".into());
    };
    let node = txn.node_at(&task)?.0.clone();
    if able {
        let payer = txn.kernel_mana_requirement(resume)?.0;
        optional_answered(txn, &task, &node, payer, payment.is_some())?;
    }
    match (payment, &node) {
        (
            Some((batch, Some(x))),
            Node::IfPays {
                x: Some(paid_x), ..
            },
        ) => paid(txn, task.with_number(paid_x.var, x)?, &node, Some(batch)),
        (Some((batch, None)), Node::IfPays { x: None, .. } | Node::UnlessPays { .. }) => {
            paid(txn, *task, &node, Some(batch))
        }
        (Some(_), _) => Err("resolution payment X binding invariant".into()),
        (None, _) => txn.decide(*task, &node, able, false),
    }
}

/// CR 118.11, 118.12: "If you do" reads the legal start of payment,
/// even if replacement changes or prevents the event in the committed batch.
fn pay_object(
    txn: &mut RulesTxn,
    task: Task,
    node: &Node,
    block: u32,
    payer: PlayerId,
    object: ObjectId,
    action: ChosenCostAction,
) -> Result<(), String> {
    let frame = txn.kernel_root()?.clone();
    let event = activation_payment::object_cost_event(
        txn,
        payer,
        object,
        action,
        txn.entry(frame.stack_id)?.source,
    )?;
    let batch = txn.settle_resolution_cost(&frame, block, event)?;
    paid(txn, task, node, Some(&batch))
}

/// CR 118.12: the payer paid `node`'s cost by `batch`. CR 603.12: "When
/// you do" is that payment, the event of the original ability, so its
/// reflexive body triggers here, once (CR 603.12a).
fn paid(
    txn: &mut RulesTxn,
    task: Task,
    node: &Node,
    batch: Option<&CommittedBatch>,
) -> Result<(), String> {
    if let Some((_, payment, _)) = node.reflexive_payment() {
        let batch = batch.ok_or("reflexive payment without its event")?;
        txn.collect_reflexive_payment(payment, batch)?;
    }
    txn.decide(task, node, true, true)
}

/// CR 603.2h, 603.3: the resolving trigger's allowance as stored when it
/// triggered, for the ability's controller.
fn resolving_action(txn: &RulesTxn) -> Result<Option<triggers::ActionUse>, String> {
    let entry = txn.entry(txn.kernel_root()?.stack_id)?;
    Ok(match &entry.kind {
        StackKind::Triggered {
            action_use: Some(used),
            ..
        } => Some(triggers::ActionUse {
            player: entry.controller,
            ..*used
        }),
        _ => None,
    })
}

/// CR 603.2h: an action limited to once each turn that the ability's
/// controller already took this turn is declined.
fn action_spent(txn: &RulesTxn) -> Result<bool, String> {
    Ok(resolving_action(txn)?.is_some_and(|used| txn.state.rules.action_uses.contains(&used)))
}

fn decide(
    txn: &mut RulesTxn,
    task: Task,
    node: &Node,
    able: bool,
    accepted: bool,
) -> Result<(), String> {
    let decision = match (able, accepted) {
        (false, _) => StepDecision::Unable,
        (true, true) => StepDecision::Accepted,
        (true, false) => StepDecision::Declined,
    };
    let perform = match node {
        Node::Optional { .. } | Node::Attempt { .. } | Node::IfPays { .. } => {
            decision == StepDecision::Accepted
        }
        Node::UnlessPays { .. } => decision != StepDecision::Accepted,
        _ => return Err("invalid kernel decision node".into()),
    };
    txn.record_decision(&task, decision)?;
    // CR 603.2h: taking the indicated action spends the turn's allowance
    // before the action is performed. A payment has been made by now; a
    // trigger its own events caused is declined as it resolves.
    if perform
        && matches!(node, Node::Optional { .. } | Node::IfPays { .. })
        && let Some(used) = resolving_action(txn)?
    {
        txn.rules_mut().action_uses.insert(used);
    }
    if perform {
        txn.install_kernel(task.child(0));
        Ok(())
    } else {
        txn.return_kernel(task.resume)
    }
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
