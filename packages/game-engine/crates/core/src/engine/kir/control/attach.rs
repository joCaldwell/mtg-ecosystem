//! CR 301.5c, 303.4j, 608.2b–d, 701.3, 702.16: targeting is already
//! settled. A choice can be offered only if the actual attachment can move.
use super::*;

/// CR 701.3b: the members of `what` that can move onto `to` now, in object
/// order, including under a tentative binding when enumerating one side of a
/// choice.
fn movers(
    txn: &RulesTxn,
    task: &Task,
    what: &SetExpr,
    to: &Ref,
) -> Result<Vec<(ObjectId, ObjectId)>, String> {
    let (Resolved::Present(objects), Resolved::Present(target)) = (
        txn.evaluated_objects(task, what)?,
        txn.evaluated_object(task, to)?,
    ) else {
        return Ok(vec![]);
    };
    let present = |id| {
        txn.current(id)
            .is_ok_and(|row| row.present_on_battlefield() && txn.is_live(row.controller))
    };
    if !present(target) {
        return Ok(vec![]);
    }
    let mut moving = vec![];
    for object in objects.into_iter().collect::<BTreeSet<_>>() {
        if object != target
            && present(object)
            && txn.current(object)?.attached_to != Some(AttachmentHost::Object(target))
            && txn.attachment_legal(object, target)?
            && !txn.protected_from_object(target, object)?
        {
            moving.push((object, target));
        }
    }
    Ok(moving)
}

pub(super) fn attach_during_resolution(
    txn: &mut RulesTxn,
    task: &Task,
    what: &SetExpr,
    to: &Ref,
    block: u32,
) -> Result<(), String> {
    let occurrences: Vec<_> = (movers(txn, task, what, to)?.into_iter())
        .map(|(object, target)| ProposedEvent::Attach {
            object,
            target: Some(target),
        })
        .collect();
    let mut events = vec![];
    if !occurrences.is_empty() {
        let cause = txn.instruction_cause(txn.kernel_root()?, block)?;
        let batch = txn.commit_batch(cause, EventGroup::Simultaneous { occurrences })?;
        events.extend(batch.occurrences.into_iter().map(|receipt| receipt.id));
    }
    evaluated::record_done(txn, task, events)
}

pub(super) fn possible(txn: &RulesTxn, task: &Task, node: &Node) -> Result<bool, String> {
    match node {
        Node::Do(Verb::Attach { what, to }) => Ok(!movers(txn, task, what, to)?.is_empty()),
        _ => Ok(pick(txn, task, node)?.is_some()),
    }
}

/// CR 301.5c, 303.4d: a trigger's controller creates the tokens. Only the
/// attachment's current controller gets to choose among them. Never use
/// last known information to act for an attachment that has left.
pub(super) fn pick(
    txn: &RulesTxn,
    task: &Task,
    node: &Node,
) -> Result<Option<(PlayerId, Vec<ObjectId>)>, String> {
    let Node::Choose {
        var,
        chooser: ChoiceBy::Decision { player, .. },
        domain: ChoiceDomain::Objects { set, .. },
        body,
        ..
    } = node
    else {
        return Err("expected an attachment choice".into());
    };
    let chooser = if let PlayerExpr::ControllerOf { object } = player {
        let Resolved::Present(id) = txn.evaluated_object(task, object)? else {
            return Ok(None);
        };
        let Ok(row) = txn.current(id) else {
            return Ok(None);
        };
        if !row.present_on_battlefield() || !txn.is_live(row.controller) {
            return Ok(None);
        }
        row.controller
    } else if let Some(chooser) = txn.chooser(task, player)? {
        chooser
    } else {
        return Ok(None);
    };
    let mut child = task.child(0);
    let mut legal = Vec::new();
    for object in txn.control_objects(task, set)? {
        child.bindings.insert(*var, Binding::Objects(vec![object]));
        if possible(txn, &child, body)? {
            legal.push(object);
        }
    }
    if legal.is_empty() {
        return Ok(None);
    }
    Ok(Some((chooser, legal)))
}
