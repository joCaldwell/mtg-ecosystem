//! CR 301.5c, 303.4j, 608.2b–d, 701.3, 702.16: targeting is already
//! settled. A choice can be offered only if the actual attachment can move.
use super::*;

/// A concrete pair at the current instruction, including a tentative
/// binding when enumerating one side of a choice.
fn pair(
    txn: &RulesTxn,
    task: &Task,
    what: &Ref,
    to: &Ref,
) -> Result<Option<(ObjectId, ObjectId)>, String> {
    let (Resolved::Present(object), Resolved::Present(target)) = (
        txn.evaluated_object(task, what)?,
        txn.evaluated_object(task, to)?,
    ) else {
        return Ok(None);
    };
    let present = |id| {
        txn.current(id)
            .is_ok_and(|row| row.present_on_battlefield() && txn.is_live(row.controller))
    };
    Ok((object != target
        && present(object)
        && present(target)
        && txn.current(object)?.attached_to != Some(AttachmentHost::Object(target))
        && txn.attachment_legal(object, target)?
        && !txn.protected_from(target, txn.color_layer(object)?.as_ref())?)
    .then_some((object, target)))
}

pub(super) fn attach_during_resolution(
    txn: &mut RulesTxn,
    task: &Task,
    what: &Ref,
    to: &Ref,
    block: u32,
) -> Result<Option<EventFacts>, String> {
    let Some((object, target)) = pair(txn, task, what, to)? else {
        return Ok(None);
    };
    txn.commit(
        ProposedEvent::Attach {
            object,
            target: Some(target),
        },
        txn.instruction_cause(txn.kernel_root()?, block)?,
    )
    .map(Some)
}

pub(super) fn possible(txn: &RulesTxn, task: &Task, node: &Node) -> Result<bool, String> {
    match node {
        Node::Do(Verb::Attach { what, to }) => Ok(pair(txn, task, what, to)?.is_some()),
        _ => Ok(pick(txn, task, node)?.is_some()),
    }
}

/// CR 301.5c: a trigger's controller creates the tokens. Only the
/// Equipment's current controller gets to choose among them. Never use
/// last known information to act for an Equipment that has left.
pub(super) fn pick(
    txn: &RulesTxn,
    task: &Task,
    node: &Node,
) -> Result<Option<(PlayerId, Vec<ObjectId>)>, String> {
    let Node::Choose {
        var,
        chooser: ChoiceBy::Decision { player },
        domain: ChoiceDomain::Objects { set, .. },
        body,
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
        if !row.present_on_battlefield()
            || !txn.is_live(row.controller)
            || !txn.structural_characteristics(id)?.has_subtype("Equipment")
        {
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
