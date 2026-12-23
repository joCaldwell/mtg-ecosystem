use super::*;
use mtg_contracts::kir::{Fixed, Lasting};

impl RulesTxn {
    #[inline]
    pub(in crate::engine::kir::control) fn validate_sequence(
        &self,
        task: &Task,
        progress: &StepProgress,
        verb: &Verb,
        resumed: bool,
    ) -> Result<(), String> {
        validate_sequence(self, task, progress, verb, resumed)
    }

    /// The saved task a suspended draw or specialist transaction resumes.
    #[inline]
    pub(super) fn specialist_resume(&self, frame: &Frame) -> Option<FrameLink> {
        specialist_resume(self, frame)
    }

    /// The frame a replacement order replays, with its saved link, or the
    /// current frame.
    #[inline]
    fn replayed_frame(&self) -> Result<(Option<FrameLink>, &Frame), String> {
        replayed_frame(self)
    }

    /// The current frame is the specialist transaction that resumes the task
    /// saved at `depth`.
    #[inline]
    pub(in crate::engine::kir::control) fn specialist_resumes(&self, depth: usize) -> bool {
        specialist_resumes(self, depth)
    }

    #[inline]
    pub(super) fn step_order(&self, task: &Task) -> Result<Vec<(u32, u32)>, String> {
        step_order(self, task)
    }

    #[inline]
    pub(in crate::engine::kir::control) fn validate_step_address(
        &self,
        task: &Task,
    ) -> Result<(), String> {
        validate_step_address(self, task)
    }

    #[inline]
    pub(in crate::engine::kir::control) fn validate_step_results(&self) -> Result<(), String> {
        validate_step_results(self)
    }

    /// The first batch of the instruction being performed, and the step
    /// that is active in it; an error between instructions.
    #[inline]
    pub(super) fn current_work(&self) -> Result<(u64, Option<&Task>), String> {
        current_work(self)
    }

    #[inline]
    pub(super) fn validate_result(
        &self,
        result: &StepResult,
        batches: &std::ops::Range<u64>,
        verb: EvaluatedVerb,
    ) -> Result<(), String> {
        validate_result(self, result, batches, verb)
    }
}

impl StepProgress {
    /// A draw sequence that has not begun: no attempt, settled count,
    /// result or outcome yet.
    pub(in crate::engine::kir::control) fn unstarted_sequence(&self) -> bool {
        unstarted_sequence(self)
    }
}

fn unstarted_sequence(progress: &StepProgress) -> bool {
    matches!(progress, StepProgress::Sequence {
        players,
        at: 0,
        settled_counts,
        result,
        last: None,
        ..
    } if players.iter().all(|row| row.attempted == Quantity::zero() && row.failed == Quantity::zero())
        && settled_counts.iter().all(Option::is_none)
        && *result == StepResult {
            amount: Some(Quantity::zero()),
            ..StepResult::default()
        })
}

/// CR 608.2h, 121.2c: the member draws of one step were scheduled for every
/// live member when their counts were read, in APNAP order. The member
/// this task resumes into is a later seat, and every seat between them, or
/// after the last, that is still in the game and in the domain has its own
/// task, so no member's draws are dropped, repeated or reordered.
fn validate_member_draws(
    txn: &RulesTxn,
    task: &Task,
    var: u32,
    domain: &PlayerExpr,
) -> Result<(), String> {
    let &[ordinal] = task.iterations.as_slice() else {
        return Err("invalid distributed player task".into());
    };
    let next = match txn.saved_frame(task.resume) {
        Ok(Frame::Kernel { task: next })
            if next.path == task.path && next.bindings.contains_key(&var) =>
        {
            let &[next] = next.iterations.as_slice() else {
                return Err("invalid distributed player task".into());
            };
            Some(next)
        }
        _ => None,
    };
    let seats: Vec<PlayerId> = txn.apnap_seats().collect();
    let domain = txn.control_players(task, domain)?;
    let end = next.map_or(seats.len(), |next| next as usize);
    if next.is_some_and(|next| next <= ordinal)
        || seats
            .get(ordinal as usize + 1..end)
            .ok_or("invalid distributed player task")?
            .iter()
            .any(|seat| txn.is_live(*seat) && domain.contains(seat))
    {
        return Err("member draws differ from their player action".into());
    }
    Ok(())
}

/// `resumed`: the current frame resumes this task, which may then hold its
/// last recorded draw before advancing past it (CR 702.94a).
fn validate_sequence(
    txn: &RulesTxn,
    task: &Task,
    progress: &StepProgress,
    verb: &Verb,
    resumed: bool,
) -> Result<(), String> {
    let StepProgress::Sequence {
        players,
        at,
        total,
        chosen,
        settled_counts,
        result,
        last,
    } = progress
    else {
        return Err("missing draw sequence progress".into());
    };
    let Some((
        signature,
        Evaluated::PlayerAmount {
            player: operand,
            amount,
        },
    )) = verb.evaluated()
    else {
        return Err("missing sequence signature".into());
    };
    let scope = txn.player_action_scope(task)?;
    // CR 608.2h: a member's count was fixed before the first member drew;
    // one fixed at 0 waits, unstarted, to complete with no draw.
    if *at >= players.len()
        || settled_counts.len() != players.len()
        || total.is_negative()
        || (!chosen.is_empty()
            && (chosen.len() != players.len()
                || chosen
                    .iter()
                    .any(|count| *count <= Quantity::zero() || count > total)))
        || (*total == Quantity::zero() && (scope.is_none() || !unstarted_sequence(progress)))
    {
        return Err("invalid draw sequence position or count".into());
    }
    let mut attempts = Quantity::zero();
    let mut unique = BTreeSet::new();
    for (index, row) in players.iter().enumerate() {
        let progress = settled_counts[index].as_ref();
        let count = progress.map(|p| &p.originals);
        let total = chosen.get(index).unwrap_or(total);
        let children = progress.is_some_and(|p| !p.children.is_empty());
        if row.attempted.is_negative()
            || row.failed.is_negative()
            || row.failed > row.attempted
            || count.is_some_and(|count| count < total || &row.attempted > count)
            || (count.is_none() && row.attempted != Quantity::zero())
            || !unique.insert(row.player)
            || !txn.state.rules.original_seating.contains(&row.player)
            || (index < *at && txn.is_live(row.player) && count != Some(&row.attempted))
            || progress.is_some_and(|p| !p.valid())
            || (children && (index != *at || row.attempted == Quantity::zero()))
            || (index == *at && count == Some(&row.attempted) && !children && !resumed)
            || (index > *at && count.is_some())
        {
            return Err("invalid draw sequence prefix".into());
        }
        attempts.add(&row.attempted);
    }
    if let Some((var, domain)) = scope {
        // A count settled by an earlier step reads the same now; a count
        // read from the member was fixed against the state before the
        // first member drew, so it is kept as saved.
        if !mtg_contracts::kir::member_amount(var, amount)
            && super::operands::member_draw_count(txn, task, signature, amount)? != *total
        {
            return Err("invalid member draw quantity".into());
        }
        validate_member_draws(txn, task, var, domain)?;
    }
    if amount.as_fixed().is_some_and(|fixed| fixed != total)
        || (amount.is_announced_x()
            && txn
                .announced_x(txn.entry(txn.kernel_root()?.stack_id)?)?
                .as_ref()
                != Some(total))
        || attempts != Quantity::from(result.events.len() as i64)
        || (last.is_none() != (attempts == Quantity::zero() && *at == 0))
        || result.amount.as_ref().is_none_or(|amount| {
            *amount < Quantity::from(result.objects.len() as i64)
                || *amount > cards_drawn(txn, result)
        })
    {
        return Err("invalid draw sequence progress".into());
    }
    // The choices of an optional group or "up to N" draw (`Some(up_to)`).
    let mut parent = task.clone();
    let optional = match parent.path.pop() {
        Some(0) => match txn.node_at(&parent)?.0 {
            Node::Optional { chooser, up_to, .. } if chooser.is_group() || *up_to => Some(*up_to),
            _ => None,
        },
        _ => None,
    };
    // CR 107.1c: only an "up to N" draw keeps each player's own count.
    if !chosen.is_empty() && optional != Some(true) {
        return Err("invalid chosen draw counts".into());
    }
    if let Resolved::Present(expected) = txn.evaluated_players(task, operand)? {
        let mut actual = players
            .iter()
            .filter(|p| txn.is_live(p.player))
            .map(|p| p.player);
        if optional.is_some() {
            let mut next = actual.next();
            for player in expected {
                if next == Some(player) {
                    next = actual.next();
                }
            }
            if next.is_some() {
                return Err("invalid optional draw sequence recipient".into());
            }
        } else if !expected.into_iter().eq(actual) {
            return Err("invalid draw sequence recipient".into());
        }
    }
    let (first_batch, _) = txn.current_work()?;
    let last_completed = txn.kernel_root()?.last_kept_batch();
    if result.events.iter().any(|event| !event.path.is_empty())
        || result
            .events
            .first()
            .zip(last_completed)
            .is_some_and(|(first, last)| first.batch <= last)
    {
        return Err("draw sequence events overlap completed work".into());
    }
    let batches = first_batch..txn.state.rules.next_batch_id;
    txn.validate_result(result, &batches, EvaluatedVerb::Draw)
}

fn specialist_resume(_txn: &RulesTxn, frame: &Frame) -> Option<FrameLink> {
    match frame {
        Frame::SettleBatch { batch } => match &batch.completion {
            BatchCompletion::Evaluated { resume } => Some(*resume),
            _ => None,
        },
        Frame::CounterPlacement { transaction } => transaction.kernel,
        _ => None,
    }
}

// CR 616.1: a replacement order rolls its step back and replays the frame
// it saved, which may itself be a specialist over the kernel.
fn replayed_frame(txn: &RulesTxn) -> Result<(Option<FrameLink>, &Frame), String> {
    match &txn.state.rules.frame {
        Frame::ReplacementOrder { order } => {
            Ok((Some(order.resume), txn.saved_frame(order.resume)?))
        }
        frame => Ok((None, frame)),
    }
}

fn specialist_resumes(txn: &RulesTxn, depth: usize) -> bool {
    let Ok((link, frame)) = txn.replayed_frame() else {
        return false;
    };
    let resume = match frame {
        Frame::Kernel { .. } => link,
        frame => txn.specialist_resume(frame),
    };
    resume.is_some_and(|resume| resume.0 == depth)
        && !matches!(txn.state.rules.frame, Frame::CommanderReturn { .. })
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

fn validate_step_address(txn: &RulesTxn, task: &Task) -> Result<(), String> {
    txn.step_order(task)?;
    if let Some((var, players)) = txn.player_action_scope(task)? {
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
                    if let Some(Binding::Players(chosen)) = task.bindings.get(var)
                        && task.bindings.len() == 1
                        && chosen.iter().collect::<BTreeSet<_>>().len() == chosen.len()
                        && chosen.iter().all(|p| {
                            offered.contains(p)
                                || (!txn.is_live(*p)
                                    && txn.state.rules.original_seating.contains(p))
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
                        || if let Some(step) =
                            txn.node_at(task)?.0.verb().and_then(Verb::member_result)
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
        return Err("invalid distributed player task".into());
    }
    // CR 608.2h: an object-distributed action is saved without a member.
    if txn.object_action_scope(task)?.is_some() {
        if task.iterations.is_empty() && task.bindings.is_empty() {
            return Ok(());
        }
        return Err("invalid distributed object task".into());
    }
    let mut scope = BTreeMap::new();
    let mut vote_records = BTreeSet::new();
    let mut prefix = task.clone();
    prefix.path.clear();
    for &index in &task.path {
        match txn.node_at(&prefix)?.0 {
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
                        !crate::engine::resolution_triggers::valid_capture_incarnation(txn, *id)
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
                    in_turn::validate_turn(txn, task, &prefix, *var)?;
                }
                let kind = match over {
                    Domain::Players { .. } => kir::RefKind::Player,
                    Domain::Objects { .. } => kir::RefKind::Object,
                };
                scope.insert(*var, kind);
            }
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
                    if (1..=*sides).contains(natural) && *value == super::random_choice::die_result(task, *natural, modifier.as_ref())?)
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
                domain: ChoiceDomain::Words { words },
                ..
            } => {
                let Some(Binding::Ballots { record, ballots }) = task.bindings.get(var) else {
                    return Err("invalid vote binding".into());
                };
                let cast = txn.own_ballots(*record, words)?;
                if !vote_records.insert(*record) {
                    return Err("two votes bind one record".into());
                }
                if cast.len() != ballots.len()
                    || cast.iter().zip(ballots).any(|(ballot, (voter, choice))| {
                        (ballot.voter, ballot.choice) != (*voter, *choice)
                    })
                {
                    return Err("vote binding differs from its record".into());
                }
                scope.insert(*var, kir::RefKind::Votes);
            }
            Node::Choose {
                var,
                domain: ChoiceDomain::Value { kind },
                ..
            } => {
                // CR 608.2d: a restored value is one the choice offers.
                if let Some(Binding::Value(value)) = task.bindings.get(var)
                    && !value.within(kind)
                {
                    return Err("invalid chosen value binding".into());
                }
                let bound = if matches!(kind, kir::ValueDomain::CounterKind) {
                    if !matches!(task.bindings.get(var),Some(Binding::Value(kir::ChosenValue::CounterKind{counter})) if prefix.movable_kinds(txn)?.contains(counter))
                    {
                        return Err("invalid counter selection".into());
                    }
                    kir::RefKind::CounterKind
                } else if matches!(kind, kir::ValueDomain::Colors { .. }) {
                    kir::RefKind::ChosenColors
                } else {
                    kir::RefKind::ChosenValue
                };
                scope.insert(*var, bound);
            }
            node @ Node::Choose {
                var,
                chooser,
                domain:
                    ChoiceDomain::Objects {
                        set: from, maximum, ..
                    },
                ..
            } => {
                // CR 608.2d: a bound attachment or host came from the
                // legal pairs, even after the question was answered.
                if node.attachment_operands().is_some() {
                    let Some(Binding::Objects(chosen)) = task.bindings.get(var) else {
                        return Err("missing attachment binding".into());
                    };
                    if !matches!(chosen.as_slice(), [id] if super::super::attach::pick(txn, &prefix, node)?
                        .is_some_and(|(_, candidates)| candidates.contains(id)))
                    {
                        return Err("invalid attachment binding".into());
                    }
                }
                // CR 608.2d: a random pick takes at most its fixed count.
                if matches!(chooser, kir::ChoiceBy::Random { .. })
                    && !matches!(task.bindings.get(var), Some(Binding::Objects(objects))
                        if maximum.as_fixed().is_some_and(|count| Quantity::from(objects.len() as i64) <= *count))
                {
                    return Err("invalid random pick binding".into());
                }
                // CR 700.3a,c: the saved subset must be drawn entirely
                // from the public reveal, including after a move has begun.
                if let Some((pool, subset)) = node.pile_partition()
                    && !matches!((task.bindings.get(&pool), task.bindings.get(&subset)),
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
            // CR 101.4: the kept set of a per-type choice for each player.
            Node::Choose {
                var,
                domain: ChoiceDomain::PerType { .. },
                ..
            } => {
                if !matches!(task.bindings.get(var), Some(Binding::Objects(_))) {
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
                    kir::InspectVisibility::Private => {
                        match txn.measured_player(&prefix, viewer)? {
                            Resolved::Present(player) => *shown_to == Shown::Only(player),
                            // CR 800.4a: a departed viewer's look stays bound.
                            _ => matches!(shown_to, Shown::Only(player) if !txn.is_live(*player)),
                        }
                    }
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
        prefix.path.push(index);
    }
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
            Some(Binding::Value(value)) => {
                kind == if matches!(value, kir::ChosenValue::CounterKind { .. }) {
                    kir::RefKind::CounterKind
                } else if matches!(value, kir::ChosenValue::Colors { .. }) {
                    kir::RefKind::ChosenColors
                } else {
                    kir::RefKind::ChosenValue
                }
            }
            Some(Binding::Coin(_) | Binding::Die { .. } | Binding::Number(_)) => {
                kind == kir::RefKind::Number
            }
            Some(Binding::Ballots { .. }) => kind == kir::RefKind::Votes,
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
pub(super) fn validate_step_result(
    txn: &RulesTxn,
    address: &Task,
    result: &StepResult,
    batches: &std::ops::Range<u64>,
    events: &mut BTreeSet<OccurrenceId>,
) -> Result<(), String> {
    let node = txn.node_at(address)?.0;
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
            to: Destination::Battlefield { .. } | Destination::BattlefieldWithEffects { .. },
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
    let exiles = matches!(verb, Verb::Search { search, .. }
        if search.result_zone() == Some(ZoneExpr::Exile));
    for (event, object) in result.events.iter().zip(&result.objects) {
        let successor = object.successor.ok_or("missing battlefield successor")?;
        let owner = rules.cards[&object.prior.card].owner;
        // Turn history confirms the entries; an exiled card has none.
        let settled = if exiles {
            object.destination == Some(Zone::Exile)
        } else {
            object.destination == Some(Zone::Battlefield)
                && rules.history.confirms_entry(
                    rules.turn.number,
                    verb,
                    owner,
                    successor,
                    Some(event),
                )
        };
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
fn cards_drawn(txn: &RulesTxn, result: &StepResult) -> Quantity {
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
    batches: &std::ops::Range<u64>,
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
