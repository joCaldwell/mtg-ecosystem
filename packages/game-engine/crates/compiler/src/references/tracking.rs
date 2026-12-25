//! Lowering-time tracking of lowered steps, payment X bindings, library inspections, and target slots.

use std::collections::HashMap;

use super::copy::held_amount;
use super::queries::object;
use super::{BLOCK, HeldAmount, KeptX, Node, Owned, PrintedX, Resolved, Table, typed_node};
use crate::ast;
use crate::resolution::vocabulary::{Past, RefEntry, ResolvedRef};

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

/// The archive path of `step`, as [`lowered`] places it.
pub(crate) fn step_path(step: &ast::Effect) -> Option<String> {
    BLOCK.with(|block| placed(block.borrow().as_ref()?, step))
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

/// CR 107.3, 118.12a: the "unless pays {X}" printed on `sentence` (an
/// archive path) reads its bound X, which its steps leave unread.
pub(crate) fn payment_reads_x(sentence: String) {
    BLOCK.with(|block| {
        if let Some(table) = block.borrow_mut().as_mut() {
            table.unless_x.insert(sentence, None);
        }
    });
}

/// Hand `x`, the bound X of `sentence` lowered with its steps' context
/// (CR 608.2h), to the payment that reads it; false when no payment of
/// that sentence reads X.
pub(crate) fn defer_x_to_payment(sentence: &ast::Sentence, x: &mtg_contracts::kir::Amount) -> bool {
    let [binding] = sentence.bindings.as_deref().unwrap_or_default() else {
        return false;
    };
    BLOCK.with(|block| {
        let mut block = block.borrow_mut();
        let Some(table) = block.as_mut() else {
            return false;
        };
        let Some(path) = table
            .held(Node::Amount(&binding.value))
            .and_then(|held| held.path.rsplit_once("/bindings/"))
            .map(|(sentence, _)| sentence.to_owned())
        else {
            return false;
        };
        match table.unless_x.get_mut(&path) {
            Some(slot @ None) => {
                *slot = Some(x.clone());
                true
            }
            _ => false,
        }
    })
}

/// CR 107.3: the "If you do" sentence `body` (an archive path) reads the
/// X of the optional payment at `payment`, which `x` fixes.
pub(crate) fn payment_binds_x(body: String, payment: String, x: PrintedX<&ast::Amount>) {
    let printed = match x {
        PrintedX::Chosen(most) => PrintedX::Chosen(most.map(held_amount)),
        PrintedX::Is(amount) => PrintedX::Is(held_amount(amount)),
    };
    BLOCK.with(|block| {
        if let Some(table) = block.borrow_mut().as_mut() {
            table.kept_x.insert(
                body,
                KeptX {
                    payment,
                    printed,
                    id: None,
                },
            );
        }
    });
}

/// What fixes the X of the payment `step`, when the sentence after it reads
/// that X ([`payment_binds_x`]).
pub(crate) fn printed_x(step: &ast::Effect) -> Option<PrintedX<HeldAmount>> {
    let path = step_path(step)?;
    BLOCK.with(|block| {
        let block = block.borrow();
        let mut kept = block.as_ref()?.kept_x.values();
        Some(kept.find(|kept| kept.payment == path)?.printed.clone())
    })
}

/// The payment `step` is kept as `id`.
pub(crate) fn keep_x(step: &ast::Effect, id: u32) {
    let path = step_path(step);
    BLOCK.with(|block| {
        if let Some(table) = block.borrow_mut().as_mut() {
            for kept in table.kept_x.values_mut() {
                if Some(&kept.payment) == path.as_ref() {
                    kept.id = Some(id);
                }
            }
        }
    });
}

/// The payment whose X `sentence` reads, once it has lowered.
pub(crate) fn kept_x(sentence: &ast::Sentence) -> Option<u32> {
    BLOCK.with(|block| {
        let block = block.borrow();
        let table = block.as_ref()?;
        let path = placed(table, sentence.steps.first()?)?;
        let (sentence, _) = path.rsplit_once("/steps/")?;
        table.kept_x.get(sentence)?.id
    })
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

/// The bound X [`defer_x_to_payment`] handed to the payment printed on
/// `sentence` (an archive path), taken once.
pub(crate) fn unless_x(sentence: &str) -> Option<mtg_contracts::kir::Amount> {
    BLOCK.with(|block| {
        block
            .borrow_mut()
            .as_mut()?
            .unless_x
            .get_mut(sentence)?
            .take()
    })
}

/// The producing step [`performed_reflexive`] recorded for the "When you
/// do" step whose own "you" is `who`, and the instruction that producing
/// step lowered to while it is still an instruction of its own.
pub(crate) fn reflexive_event(who: &ast::PlayerRef) -> Option<(String, Option<usize>)> {
    BLOCK.with(|block| {
        let block = block.borrow();
        let table = block.as_ref()?;
        let path = table.held(Node::Player(who))?.path.as_str();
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

/// CR 701.20a, 701.20e: `step`, lowered now, binds the cards of `owner` it
/// inspects to `var`. A step with no placed operand is not recorded.
pub(crate) fn inspected(
    step: &ast::Effect,
    var: u32,
    owner: mtg_contracts::kir::PlayerExpr,
    hand: bool,
) {
    BLOCK.with(|block| {
        let mut block = block.borrow_mut();
        let Some(table) = block.as_mut() else {
            return;
        };
        if let Some(path) = placed(table, step) {
            table.inspected.insert(path, (var, owner, hand));
        }
    });
}

/// CR 608.2c-d: `var` binds the cards of `owner` chosen by the selection
/// printed at `what`, which the account names as that selection's result
/// ("put it into your hand" after "reveal a card from among them"). A
/// selection with no placed operand is not recorded.
pub(crate) fn selected(what: &ast::ObjectRef, var: u32, owner: mtg_contracts::kir::PlayerExpr) {
    BLOCK.with(|block| {
        let mut block = block.borrow_mut();
        let Some(table) = block.as_mut() else {
            return;
        };
        if let Some(path) = table.held(Node::Object(what)).map(|held| held.path.clone()) {
            table.inspected.insert(path, (var, owner, false));
        }
    });
}

/// CR 401.2, 701.20e: the inspection bound to `var` looked at or revealed
/// the top `count` cards of a library.
pub(crate) fn inspected_prefix(var: u32, count: &mtg_contracts::kir::Amount) {
    let fixed = count.as_fixed().and_then(mtg_contracts::Quantity::to_u32);
    BLOCK.with(|block| {
        if let Some(table) = block.borrow_mut().as_mut() {
            table.prefixes.push((var, fixed));
        }
    });
}

/// How many cards the library-prefix inspection bound to `var` looks at or
/// reveals, when that number is fixed ([`inspected_prefix`]).
pub(crate) fn prefix_count(var: u32) -> Option<u32> {
    BLOCK.with(|block| {
        let block = block.borrow();
        let mut prefixes = block.as_ref()?.prefixes.iter();
        prefixes.find(|(prefix, _)| *prefix == var)?.1
    })
}

/// Whether `var` is the variable of a library-prefix inspection
/// ([`inspected_prefix`]).
pub(crate) fn is_prefix(var: u32) -> bool {
    BLOCK.with(|block| {
        block
            .borrow()
            .as_ref()
            .is_some_and(|table| table.prefixes.iter().any(|(prefix, _)| *prefix == var))
    })
}

/// Whether `var` binds cards of a library prefix: its inspection
/// ([`inspected_prefix`]) or a choice among them ([`picked_from_prefix`]).
pub(crate) fn library_cards(var: u32) -> bool {
    BLOCK.with(|block| {
        block.borrow().as_ref().is_some_and(|table| {
            table.prefixes.iter().any(|(prefix, _)| *prefix == var)
                || table
                    .prefix_choices
                    .iter()
                    .any(|pick| pick.chosen == Some(var))
        })
    })
}

/// CR 608.2c-d: one pick among the cards of the library-prefix inspection
/// bound to `pool`.
#[derive(Clone, Copy)]
pub(crate) struct PrefixPick {
    pub(crate) pool: u32,
    /// The choice's variable; `None` for "all [X] cards revealed this way",
    /// which nobody chooses.
    pub(crate) chosen: Option<u32>,
    /// Its cards can still be in the library once it has acted.
    pub(crate) stays: bool,
    /// It put its cards at an end of the library, or left it to a later
    /// step to say where they go: a shuffle could lose their place.
    pub(crate) placed: bool,
}

/// Record a pick the block just lowered.
pub(crate) fn picked_from_prefix(pick: PrefixPick) {
    BLOCK.with(|block| {
        if let Some(table) = block.borrow_mut().as_mut() {
            table.prefix_choices.push(pick);
        }
    });
}

/// The block's picks among library-prefix cards so far.
pub(crate) fn prefix_picks() -> Vec<PrefixPick> {
    BLOCK.with(|block| {
        block
            .borrow()
            .as_ref()
            .map(|table| table.prefix_choices.clone())
            .unwrap_or_default()
    })
}

/// Run `lower` over a prefix of the block again. It makes its own picks,
/// and leaves those of the block's first lowering as they were.
pub(crate) fn lowered_again<T>(lower: impl FnOnce() -> T) -> T {
    let swap = |picks: Vec<PrefixPick>| {
        BLOCK.with(|block| match block.borrow_mut().as_mut() {
            Some(table) => std::mem::replace(&mut table.prefix_choices, picks),
            None => vec![],
        })
    };
    let first = swap(vec![]);
    let again = lower();
    swap(first);
    again
}

/// CR 608.2c: when the account resolved `what` to "the rest" of a
/// selection, the block's picks among library-prefix cards so far. `None`
/// for any other operand.
pub(crate) fn remainder(what: &ast::ObjectRef) -> Option<Vec<PrefixPick>> {
    let RefEntry::Ref(entry) = object(what)?.entry else {
        return None;
    };
    matches!(*entry.r#ref, ResolvedRef::Past(Past::Rest(_))).then(prefix_picks)
}

/// CR 608.2c: the step path the account resolved `what` to, when `what`
/// names the objects of an earlier step ("from among them").
pub(crate) fn objects_step(what: &ast::ObjectRef) -> Option<String> {
    match super::step_result(what)? {
        Past::Step(at) => Some(at),
        _ => None,
    }
}

/// CR 608.2c, 701.20a: the inspection variable of the step the account
/// resolved `what` to, when that step's objects are the cards it inspected,
/// and those cards' owner.
pub(crate) fn inspection(what: &ast::ObjectRef) -> Option<(u32, mtg_contracts::kir::PlayerExpr)> {
    inspected_entry(what).map(|(var, owner, _)| (var, owner))
}

/// CR 701.20e: only `player` sees the cards `var` binds.
pub(crate) fn looked_by(var: u32, player: mtg_contracts::kir::PlayerExpr) {
    BLOCK.with(|block| {
        if let Some(table) = block.borrow_mut().as_mut() {
            table.lookers.push((var, player));
        }
    });
}

/// The one player who sees the cards `var` binds; `None` when they were
/// revealed.
pub(crate) fn looker(var: u32) -> Option<mtg_contracts::kir::PlayerExpr> {
    BLOCK.with(|block| {
        let block = block.borrow();
        let mut lookers = block.as_ref()?.lookers.iter();
        lookers
            .find(|(bound, _)| *bound == var)
            .map(|(_, player)| player.clone())
    })
}

/// The variable of the block's last inspection of `player`'s hand.
pub(crate) fn shown_hand(player: &mtg_contracts::kir::PlayerExpr) -> Option<u32> {
    BLOCK.with(|block| {
        let block = block.borrow();
        let inspected = block.as_ref()?.inspected.values();
        inspected
            .filter(|(_, owner, hand)| *hand && owner == player)
            .map(|(var, ..)| *var)
            .max()
    })
}

/// The owner of the cards the inspection bound to `var` showed.
pub(crate) fn inspected_owner(var: u32) -> Option<mtg_contracts::kir::PlayerExpr> {
    BLOCK.with(|block| {
        let block = block.borrow();
        let mut inspected = block.as_ref()?.inspected.values();
        inspected
            .find(|(bound, ..)| *bound == var)
            .map(|(_, owner, _)| owner.clone())
    })
}

/// [`inspection`], when the step inspected a whole hand (CR 402.3).
pub(crate) fn hand_inspection(
    what: &ast::ObjectRef,
) -> Option<(u32, mtg_contracts::kir::PlayerExpr)> {
    inspected_entry(what).and_then(|(var, owner, hand)| hand.then_some((var, owner)))
}

fn inspected_entry(what: &ast::ObjectRef) -> Option<(u32, mtg_contracts::kir::PlayerExpr, bool)> {
    let past = super::step_result(what)?;
    let at = past.objects()?;
    BLOCK.with(|block| {
        block
            .borrow()
            .as_ref()
            // The cards a step picks at random are its operand's own.
            .and_then(|table| {
                let step = at.strip_suffix("/what").unwrap_or(at);
                table.inspected.get(step).cloned()
            })
    })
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
