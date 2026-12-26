//! Lowering-time tracking of lowered steps, payment X bindings and target slots.

use std::collections::HashMap;

use super::copy::held_amount;
use super::{BLOCK, HeldAmount, Node, Owned, PrintedX, Resolved, Table, typed_node};
use crate::ast;
use crate::resolution::vocabulary::Past;

/// `step`, a step of the block lowering now, lowered to the program
/// instruction at `instruction`.
/// The step's archive path is where its operands' archive paths end in
/// their step-relative paths; a step with no placed operand, or whose
/// operands disagree, is not recorded.
pub(crate) fn lowered(step: &ast::Effect, instruction: usize) {
    BLOCK.with(|block| {
        let mut block = block.borrow_mut();
        let Some(table) = block.as_mut() else {
            return;
        };
        if let Some(path) = placed(table, step) {
            table.lowered.insert(path, instruction);
        }
    });
}

/// The step at the archive path `step` is what the program instruction at
/// `instruction` does.
pub(crate) fn lowered_at(step: String, instruction: usize) {
    BLOCK.with(|block| {
        if let Some(table) = block.borrow_mut().as_mut() {
            table.lowered.insert(step, instruction);
        }
    });
}

/// CR 611.2c: does this change repeat the preceding instruction's
/// printed subject? Two separately printed selectors need not agree.
pub(crate) fn shares_subject(previous: &ast::Effect, step: &ast::Effect, index: usize) -> bool {
    BLOCK.with(|block| {
        let table = block.borrow();
        let Some(table) = table.as_ref() else {
            return false;
        };
        let Some(first) = placed(table, previous) else {
            return false;
        };
        let Some(second) = placed(table, step) else {
            return false;
        };
        table.lowered.get(&first) == Some(&index)
            && table
                .subjects
                .get(&first)
                .is_some_and(|at| table.subjects.get(&second) == Some(at))
    })
}

/// The archive path of `step`, as [`lowered`] places it.
pub(crate) fn step_path(step: &ast::Effect) -> Option<String> {
    BLOCK.with(|block| placed(block.borrow().as_ref()?, step))
}

/// CR 608.2h: whether this calculation feeds distinct instructions.
pub(crate) fn shared_number(definition: &str) -> bool {
    BLOCK.with(|block| {
        block
            .borrow()
            .as_ref()
            .and_then(|table| table.number_uses.get(definition).map(|uses| uses.len() > 1))
            .unwrap_or(false)
    })
}

fn placed(table: &Table, step: &ast::Effect) -> Option<String> {
    let mut at: Option<Option<String>> = None;
    step.visit_operands(|relative, node| {
        let Some(node) = typed_node(&node) else {
            return;
        };
        let placed = table
            .held(node)
            .filter(|_| relative.starts_with('/'))
            .and_then(|held| held.path.strip_suffix(relative).map(str::to_owned));
        // A node a lowerer rewrote has no place; every placed node
        // must agree.
        let Some(placed) = placed else {
            return;
        };
        at = match at.take() {
            None => Some(Some(placed)),
            Some(Some(path)) if path == placed => Some(Some(path)),
            _ => Some(None),
        };
    });
    at.flatten()
}

/// CR 106.6, 608.2c: `nodes`, which the account leaves out with the mana
/// rider that prints them, name the spell of that rider's event. A node the
/// account did answer keeps its answer.
pub(crate) fn name_event_spell(nodes: &[&ast::ObjectRef]) {
    BLOCK.with(|block| {
        let mut block = block.borrow_mut();
        let Some(table) = block.as_mut() else {
            return;
        };
        for node in nodes.iter().map(|node| Node::Object(node)) {
            let Some(held) = table.nodes.get_mut(&node.address()) else {
                continue;
            };
            if held.answer.is_none() && node.is(&held.node) {
                held.answer = Some(Resolved {
                    entry: crate::resolution::event_spell(&held.path),
                });
            }
        }
    });
}

/// CR 603.7, 603.12: lower `body`, steps of this block that make a program
/// of their own: neither program's instructions answer for the other's.
pub(crate) fn own_program<R>(body: impl FnOnce() -> R) -> R {
    fn swap(steps: HashMap<String, usize>) -> HashMap<String, usize> {
        BLOCK.with(|block| match block.borrow_mut().as_mut() {
            Some(table) => std::mem::replace(&mut table.lowered, steps),
            None => steps,
        })
    }
    let lowered = swap(HashMap::new());
    let result = body();
    swap(lowered);
    result
}

/// The instructions from `from` on now lie inside one: a step lowered to one
/// of them is no longer an instruction of its own.
pub(crate) fn enclosed(from: usize) {
    BLOCK.with(|block| {
        if let Some(table) = block.borrow_mut().as_mut() {
            table.lowered.retain(|_, instruction| *instruction < from);
        }
    });
}

/// One instruction was put in at `at`, before those there.
pub(crate) fn shifted(at: usize) {
    BLOCK.with(|block| {
        if let Some(table) = block.borrow_mut().as_mut() {
            let later = table.lowered.values_mut().filter(|index| **index >= at);
            later.for_each(|index| *index += 1);
        }
    });
}

/// CR 603.12: `control::peel` read the "When you do" step at `reflexive`
/// (an archive path) as reading the action at `producer`, the one step of
/// the sentence before it.
pub(crate) fn performed_reflexive(reflexive: String, producer: String) {
    BLOCK.with(|block| {
        if let Some(table) = block.borrow_mut().as_mut() {
            table.performed.insert(reflexive, producer);
        }
    });
}

/// CR 107.3: the next sentence reads the X of the optional payment at the
/// archive path `payment`, which `x` fixes.
pub(crate) fn payment_binds_x(payment: String, x: PrintedX<&ast::Amount>) {
    let printed = match x {
        PrintedX::Chosen(most) => PrintedX::Chosen(most.map(held_amount)),
        PrintedX::Is(amount) => PrintedX::Is(held_amount(amount)),
    };
    BLOCK.with(|block| {
        if let Some(table) = block.borrow_mut().as_mut() {
            table.payment_x.insert(payment, printed);
        }
    });
}

/// What fixes the X of the payment `step`, when the sentence after it reads
/// that X ([`payment_binds_x`]).
pub(crate) fn printed_x(step: &ast::Effect) -> Option<PrintedX<HeldAmount>> {
    let path = step_path(step)?;
    BLOCK.with(|block| block.borrow().as_ref()?.payment_x.get(&path).cloned())
}

/// CR 118.12: the step at `path` is a cost its next sentence asks about.
pub(crate) fn payment(path: String) {
    BLOCK.with(|block| {
        if let Some(table) = block.borrow_mut().as_mut() {
            table.payments.insert(path);
        }
    });
}

pub(crate) fn is_payment(step: &ast::Effect) -> bool {
    matches!(step, ast::Effect::Sacrifice(_) | ast::Effect::Exile(_))
        && BLOCK.with(|block| {
            let block = block.borrow();
            let Some(table) = block.as_ref().filter(|table| !table.payments.is_empty()) else {
                return false;
            };
            placed(table, step).is_some_and(|path| table.payments.contains(&path))
        })
}

/// The producing step [`performed_reflexive`] recorded for the "When you
/// do" step whose own "you" is `who`, and the instruction that producing
/// step lowered to while it is still an instruction of its own.
pub(crate) fn reflexive_event(said: ast::AbilityNode<'_>) -> Option<(String, Option<usize>)> {
    BLOCK.with(|block| {
        let block = block.borrow();
        let table = block.as_ref()?;
        let path = table.held(typed_node(&said)?)?.path.as_str();
        let (step, _) = path.split_once("/event/")?;
        let producer = table.performed.get(step)?;
        Some((producer.clone(), table.lowered.get(producer).copied()))
    })
}

/// The instruction of each step lowered so far that is one of its own.
pub(crate) fn lowered_steps() -> HashMap<String, usize> {
    BLOCK.with(|block| {
        let block = block.borrow();
        (block.as_ref()).map_or_else(HashMap::new, |table| table.lowered.clone())
    })
}

/// CR 608.2c: the step path the account resolved `what` to, when `what`
/// names the objects of an earlier step ("from among them").
pub(crate) fn objects_step(what: &ast::ObjectRef) -> Option<String> {
    match super::step_result(what)? {
        Past::Step(at) => Some(at),
        _ => None,
    }
}

/// The program instruction the account's step `step` (an archive path)
/// lowered to, while it is still an instruction of its own.
pub(crate) fn instruction_of(step: &str) -> Option<usize> {
    BLOCK.with(|block| {
        block
            .borrow()
            .as_ref()
            .and_then(|table| table.lowered.get(step).copied())
    })
}

/// CR 608.2c: "each player" performs the step that lowered to the
/// instruction at `instruction`, still an instruction of its own.
pub(crate) fn each_player_performs(instruction: usize) -> bool {
    BLOCK.with(|block| {
        let block = block.borrow();
        let Some(table) = block.as_ref() else {
            return false;
        };
        let mut steps = table.lowered.iter().filter(|(_, at)| **at == instruction);
        let (Some((step, _)), None) = (steps.next(), steps.next()) else {
            return false;
        };
        table.nodes.values().any(|held| {
            held.path.strip_prefix(step.as_str()) == Some("/who")
                && matches!(held.node, Owned::Player(ast::PlayerRef::EachPlayer(_)))
        })
    })
}

/// The program instruction of the account's step that encloses `path`, a
/// selection that step made ("/effects/0/steps/0/what"), while it is still
/// an instruction of its own.
pub(crate) fn instruction_enclosing(path: &str) -> Option<usize> {
    BLOCK.with(|block| {
        let block = block.borrow();
        let table = block.as_ref()?;
        table
            .lowered
            .iter()
            .filter(|(step, _)| {
                path.strip_prefix(step.as_str())
                    .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
            })
            .max_by_key(|(step, _)| step.len())
            .map(|(_, instruction)| *instruction)
    })
}

/// The account's block-local target slot announcing `selection`.
pub(crate) fn slot_of_selection(selection: &str) -> Option<i64> {
    BLOCK.with(|block| {
        let block = block.borrow();
        let table = block.as_ref()?;
        let mut slots = (table.selections.iter())
            .filter(|((quoted, _), id)| *quoted == super::in_quoted() && *id == selection);
        let (&(_, slot), _) = slots.next()?;
        slots.next().is_none().then_some(slot)
    })
}

/// CR 601.2c: the player target the account's `slot` announces, for a
/// mention lowered before the phrase that prints it.
pub(crate) fn target_player(slot: i64) -> Option<ast::PlayerRef> {
    let selection = selection_of(slot)?;
    BLOCK.with(|block| {
        let block = block.borrow();
        block.as_ref()?.target_players.get(&selection).cloned()
    })
}

/// The selection id of the account's target `slot` in the block lowering
/// now.
pub(crate) fn selection_of(slot: i64) -> Option<String> {
    BLOCK.with(|block| {
        block
            .borrow()
            .as_ref()
            .and_then(|table| table.selections.get(&(super::in_quoted(), slot)).cloned())
    })
}
