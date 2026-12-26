//! CR 701.44d, 701.50c: permanents perform one keyword action one at a
//! time. Players go in APNAP order, each choosing the next of their own.

use super::*;

/// The player choosing next, and the members they may choose from.
type Offer = (PlayerId, Vec<ObjectId>);

impl RulesTxn {
    /// CR 702.51c: the creatures tapped for the cost of the resolving spell,
    /// or of the spell that became the permanent whose entry triggered this.
    #[inline]
    pub(super) fn tapped_for(&self) -> Result<Vec<ObjectId>, String> {
        tapped_for(self)
    }

    /// CR 609.7a, 701.44d, 701.50c: old objects still offered for a choice.
    #[inline]
    pub(in crate::engine) fn departed_offers(&self) -> Result<publish::DepartedOffers, String> {
        departed_offers(self)
    }
}

fn tapped_for(txn: &RulesTxn) -> Result<Vec<ObjectId>, String> {
    let entry = txn.entry(txn.kernel_root()?.stack_id)?;
    match &entry.kind {
        StackKind::Spell => Ok(entry
            .declaration
            .convoked_by
            .iter()
            .map(|row| row.object)
            .collect()),
        StackKind::Triggered { witness, .. } => {
            super::super::entry_convoked(txn, entry.source_id()?, witness)
        }
        StackKind::Activated { .. } | StackKind::Body { .. } => {
            Err("only a spell is convoked".into())
        }
    }
}

/// CR 608.2h, 701.44c, 701.50b: a member as it is, or as it last existed on
/// the battlefield.
pub(super) fn member_facts(txn: &RulesTxn, member: ObjectId) -> Result<ObjectBefore, String> {
    // CR 702.26b: a phased-out member is still the same incarnation.
    // Its retained appearance must not put it back in the action.
    if txn.current(member).is_err()
        && let Some(facts) = last_known::departed(txn, member)
    {
        return Ok(facts.clone());
    }
    txn.object_before(member)
}

/// CR 101.4, 701.44d: the first player in APNAP order who controls, or last
/// controlled, a member left, and their members.
fn offer(txn: &RulesTxn, remaining: &[ObjectId]) -> Result<Option<Offer>, String> {
    let controlled = remaining
        .iter()
        .map(|&member| Ok((member_facts(txn, member)?.controller, member)))
        .collect::<Result<Vec<_>, String>>()?;
    Ok(txn
        .apnap_seats()
        .filter(|&player| txn.is_live(player))
        .find_map(|player| {
            let own: Vec<_> = controlled
                .iter()
                .filter(|(controller, _)| *controller == player)
                .map(|&(_, member)| member)
                .collect();
            (!own.is_empty()).then_some((player, own))
        }))
}

/// CR 608.2c, 608.2h: the members are fixed as the loop starts. One that is
/// phased out (CR 702.26b) or isn't a creature takes no part, and neither
/// does one that was so as it left.
pub(super) fn start(txn: &mut RulesTxn, task: Task) -> Result<(), String> {
    let mut remaining = txn.tapped_for()?;
    let mut facts = remaining
        .iter()
        .map(|&member| member_facts(txn, member))
        .collect::<Result<Vec<_>, _>>()?
        .into_iter();
    remaining.retain(|_| {
        facts.next().is_some_and(|facts| {
            facts.phased_out.is_none() && facts.characteristics.has_type(CardKind::Creature)
        })
    });
    advance(txn, task, remaining, 0)
}

/// The next member acts: the only one its controller has left, or the one
/// they chose. The loop ends once no player in the game has one
/// (CR 800.4a).
pub(super) fn advance(
    txn: &mut RulesTxn,
    mut task: Task,
    mut remaining: Vec<ObjectId>,
    done: u32,
) -> Result<(), String> {
    let answer = txn.rules_mut().pending.take();
    let Some((player, own)) = offer(txn, &remaining)? else {
        return txn.return_kernel(task.resume);
    };
    // CR 800.4a: an answer counts only from the player choosing now; if a
    // departure changed who that is, they are asked instead.
    let chosen = match answer.filter(|answer| answer.decision.player == player) {
        Some(answer) => answer.objects()?.into_iter().find(|id| own.contains(id)),
        None => None,
    };
    let member = match (own.as_slice(), chosen) {
        (&[only], _) => only,
        (_, Some(chosen)) => chosen,
        _ => {
            task.stage = Stage::Order { remaining, done };
            txn.install_kernel(task);
            return Ok(());
        }
    };
    let Node::ForEach { var, .. } = txn.node_at(&task)?.0 else {
        return Err("missing ordered loop".into());
    };
    let mut turn = task.child(0);
    turn.iterations.push(done);
    turn.bindings.insert(*var, Binding::Objects(vec![member]));
    remaining.retain(|&left| left != member);
    task.stage = Stage::Order {
        remaining,
        done: done + 1,
    };
    let resume = task.resume;
    txn.schedule(resume, [turn, task].into_iter())
}

/// Which member acts next, asked of a player with more than one left.
pub(super) fn request(
    txn: &RulesTxn,
    remaining: &[ObjectId],
) -> Result<Option<Decision<Rules>>, String> {
    Ok(offer(txn, remaining)?
        .filter(|(_, own)| own.len() > 1)
        .map(|(player, own)| {
            let members = own.into_iter().map(|object| Candidate::Object { object });
            txn.pick(player, Reason::ResolveObjectChoice, members.collect(), 1, 1)
        }))
}

fn departed_offers(txn: &RulesTxn) -> Result<publish::DepartedOffers, String> {
    let Frame::Kernel { task } = &txn.state.rules.frame else {
        return Ok(BTreeMap::new());
    };
    if let Some((_, remaining, min, max)) = task.object_pick()
        && let node @ Node::Choose {
            domain:
                ChoiceDomain::Objects {
                    set: SetExpr::DamageSources { .. },
                    ..
                },
            ..
        } = txn.node_at(task)?.0
    {
        let (offered, _, _) = queries::offered_pick(txn, task, node, remaining, min, max)?;
        return Ok(offered
            .into_iter()
            .filter(|id| txn.current(*id).is_err())
            .map(|id| (id, txn.issued_object_handles(id)))
            .collect());
    }
    let Stage::Order { remaining, .. } = &task.stage else {
        return Ok(BTreeMap::new());
    };
    let Some((_, own)) = offer(txn, remaining)?.filter(|(_, own)| own.len() > 1) else {
        return Ok(BTreeMap::new());
    };
    let entry = txn.entry(txn.kernel_root()?.stack_id)?;
    Ok(entry
        .declaration
        .convoked_by
        .iter()
        .filter(|row| own.contains(&row.object) && txn.current(row.object).is_err())
        .map(|row| (row.object, row.handles.clone()))
        .collect())
}

/// The members left are distinct, and each was tapped for the cost.
pub(super) fn validate_order(
    txn: &RulesTxn,
    remaining: &[ObjectId],
    done: u32,
) -> Result<(), String> {
    let members = txn.tapped_for()?;
    let distinct: BTreeSet<_> = remaining.iter().collect();
    if distinct.len() != remaining.len()
        || !remaining.iter().all(|member| members.contains(member))
        || remaining.len() + done as usize > members.len()
    {
        return Err("invalid members left to act".into());
    }
    Ok(())
}

/// The member whose turn `task` is in was tapped for the cost, is no longer
/// among those left, and its turn is the loop's latest.
pub(super) fn validate_turn(
    txn: &RulesTxn,
    task: &Task,
    looped: &Task,
    var: u32,
) -> Result<(), String> {
    let (Some(Binding::Objects(bound)), Some(&turn)) =
        (task.bindings.get(&var), task.iterations.first())
    else {
        return Err("missing member of an ordered loop".into());
    };
    let waiting = txn.state.rules.frames.iter().find_map(|frame| match frame {
        Frame::Kernel { task } if task.path == looped.path => match &task.stage {
            Stage::Order { remaining, done } => Some((remaining, *done)),
            _ => None,
        },
        _ => None,
    });
    match (bound.as_slice(), waiting) {
        ([member], Some((remaining, done)))
            if turn.checked_add(1) == Some(done)
                && !remaining.contains(member)
                && txn.tapped_for()?.contains(member) =>
        {
            Ok(())
        }
        _ => Err("invalid member of an ordered loop".into()),
    }
}
