//! CR 701.12a-b: two permanents each come under the control of the other's
//! controller, or nothing changes.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::super::*;
use mtg_contracts::kir::{SetExpr, Until};

/// The one effect that moves both permanents, when the whole exchange can
/// happen: both are still there, under different players in the game.
pub(in crate::engine) fn exchanged_control(
    txn: &RulesTxn,
    task: &Task,
    what: &SetExpr,
) -> Result<Option<ResolvedEffectKind>, String> {
    let Resolved::Present(targets) = txn.evaluated_objects(task, what)? else {
        return Ok(None);
    };
    let &[a, b] = targets.as_slice() else {
        return Ok(None);
    };
    let controller = |id| {
        let object = txn.current(id).ok()?;
        (object.present_on_battlefield() && txn.is_live(object.controller))
            .then_some(object.controller)
    };
    let (Some(of_a), Some(of_b)) = (controller(a), controller(b)) else {
        return Ok(None);
    };
    Ok((of_a != of_b).then(|| ResolvedEffectKind::Continuous {
        targets,
        changes: vec![ResolvedChange::Exchange {
            controllers: vec![of_b, of_a],
        }],
        announced_x: None,
    }))
}

/// CR 611.2a: the exchange states no end, so it lasts indefinitely.
pub(in crate::engine::kir) fn exchange_control(
    txn: &mut RulesTxn,
    task: &Task,
    what: &SetExpr,
    block: u32,
) -> Result<InstructionOutcome, String> {
    let Some(kind) = exchanged_control(txn, task, what)? else {
        return Ok(InstructionOutcome::Effect { actual: None });
    };
    let frame = txn.kernel_root()?.clone();
    let origin = (&frame, task.path());
    let actual = txn.create_resolved_effect(origin, kind, &Until::Indefinite, block)?;
    Ok(InstructionOutcome::Effect {
        actual: Some(actual),
    })
}
