//! The block account's answer for each reference node a lowerer reads
//! (CR 608.2c). The account (`compose/block_account.rs`) is the one
//! authority for what "it", "that <noun>", "them" and "that player" name.
//! While a block lowers, this table maps each typed node of that block to
//! the account's entry at the node's archive path, so an operand lowerer
//! reads the account's referent instead of choosing one itself.
//!
//! The table is keyed by node identity in the exact typed tree being
//! lowered. Effects live in heap lists, so moving an ability out of its box
//! keeps them in place. A node the table does not hold (a lowerer's
//! clone, or a block lowered with no account) has no answer, and the
//! lowerer rejects it rather than guess.
use std::cell::RefCell;
use std::collections::HashMap;

use crate::ast;

use crate::resolution::vocabulary::{RefEntry, ResolvedRef};

/// The account's entry for one node.
#[derive(Clone, Debug)]
pub(crate) struct Resolved {
    pub entry: RefEntry,
}

#[derive(Default)]
struct Table {
    nodes: HashMap<usize, Resolved>,
    /// CR 115.3: the target occurrence an "another target" qualifier excludes.
    distinct_targets: HashMap<String, i64>,
    /// The selection id of each of the account's block-local target slots
    /// (CR 115.1, 601.2c), read from the target mention it resolved.
    selections: HashMap<i64, String>,
    /// The archive path of each object and player node. A step moves when
    /// a lowerer rebuilds its list, but its boxed operands stay in place, so
    /// they place the step at the path the account's step results
    /// (`StepResult { step }`) name.
    paths: HashMap<usize, String>,
    /// The program instruction each step path lowered to, as the block
    /// lowers (CR 608.2c: the objects that instruction affected).
    lowered: HashMap<String, usize>,
}

thread_local! {
    static BLOCK: RefCell<Option<Table>> = const { RefCell::new(None) };
}

fn key<T>(node: &T) -> usize {
    std::ptr::from_ref(node) as usize
}

/// Restores the previous table when the block's lowering ends.
pub(crate) struct Installed {
    previous: Option<Table>,
}

impl Drop for Installed {
    fn drop(&mut self) {
        let previous = self.previous.take();
        BLOCK.with(|block| *block.borrow_mut() = previous);
    }
}

/// Install `refs` (the block's account entries) for `ability`, the typed
/// block about to lower, until the returned guard drops.
pub(crate) fn install(ability: &ast::Ability, refs: &[RefEntry]) -> Installed {
    let by_path: HashMap<&str, &RefEntry> = refs
        .iter()
        .map(|entry| (crate::resolution::entry_path(entry), entry))
        .collect();
    let mut table = Table::default();
    let mut selections = HashMap::new();
    ability.visit_operands(|path, node| {
        if let Some(id) = selection(&node) {
            selections.insert(path.to_owned(), id.to_owned());
        }
        let address = match node {
            ast::AbilityNode::Object(object) => key(object),
            ast::AbilityNode::Player(player) => key(player),
            _ => return,
        };
        table.paths.insert(address, path.to_owned());
        if let Some(id) = selection(&node)
            && let Some(RefEntry::Ref(entry)) = by_path.get(format!("{path}/filter/other").as_str())
            && let ResolvedRef::Target(target) = entry.r#ref.as_ref()
        {
            table.distinct_targets.insert(id.to_owned(), target.slot);
        }
        if let Some(entry) = by_path.get(path) {
            table.nodes.insert(
                address,
                Resolved {
                    entry: (*entry).clone(),
                },
            );
        }
    });
    for entry in refs {
        if let RefEntry::Ref(entry) = entry
            && let ResolvedRef::Target(target) = &*entry.r#ref
            && let Some(id) = selections
                .get(&entry.path)
                .or_else(|| selections.get(&format!("{}/of", entry.path)))
        {
            table.selections.insert(target.slot, id.clone());
        }
    }
    let previous = BLOCK.with(|block| block.borrow_mut().replace(table));
    Installed { previous }
}

/// The account's entry for an object node of the block lowering now.
pub(crate) fn object(node: &ast::ObjectRef) -> Option<Resolved> {
    lookup(key(node))
}

pub(crate) fn distinct_target(node: &ast::ObjectRef) -> Option<String> {
    let ast::ObjectRef::Target(target) = node else {
        return None;
    };
    let id = target
        .selection_id
        .as_deref()
        .filter(|_| target.filter.other == Some(true))?;
    BLOCK.with(|block| {
        let block = block.borrow();
        let table = block.as_ref()?;
        let slot = table.distinct_targets.get(id)?;
        table.selections.get(slot).cloned()
    })
}

/// The account's entry for a player node of the block lowering now.
pub(crate) fn player(node: &ast::PlayerRef) -> Option<Resolved> {
    lookup(key(node))
}

/// A lowerer copied `original` (a step it rewrites or lowers in part)
/// into `copy`: each reference node of the copy that is equal to the node
/// at the same step-relative path of the original gets the original's
/// answer. A node the copy rewrote has none, so reading it rejects.
pub(crate) fn copied(original: &ast::Effect, copy: &ast::Effect) {
    let mut nodes = HashMap::new();
    original.visit_operands(|path, node| {
        if let Some(found) = reference_node(&node) {
            nodes.insert(path.to_owned(), found);
        }
    });
    BLOCK.with(|block| {
        let mut block = block.borrow_mut();
        let Some(table) = block.as_mut() else {
            return;
        };
        copy.visit_operands(|path, node| {
            let Some(at) = reference_node(&node) else {
                return;
            };
            // The copy lowers in place of the original step, so its nodes
            // sit where the original's do.
            if let Some(from) = nodes.get(path)
                && let Some(archived) = table.paths.get(&from.address()).cloned()
            {
                table.paths.insert(at.address(), archived);
            }
            if let Some(from) = nodes.get(path)
                && from.equals(&at)
                && let Some(entry) = table.nodes.get(&from.address()).cloned()
            {
                table.nodes.insert(at.address(), entry);
            }
        });
    });
}

/// [`copied`] for each step a copied sentence list keeps at its index.
pub(crate) fn copied_sentences(original: &[ast::Sentence], copy: &[ast::Sentence]) {
    for (original, copy) in original.iter().zip(copy) {
        for (original, copy) in original.steps.iter().zip(&copy.steps) {
            copied(original, copy);
        }
    }
}

#[derive(Clone, Copy)]
enum Node<'a> {
    Object(&'a ast::ObjectRef),
    Player(&'a ast::PlayerRef),
}

impl Node<'_> {
    fn address(self) -> usize {
        match self {
            Self::Object(node) => key(node),
            Self::Player(node) => key(node),
        }
    }

    fn equals(self, other: &Self) -> bool {
        match (self, *other) {
            (Self::Object(a), Self::Object(b)) => a == b,
            (Self::Player(a), Self::Player(b)) => a == b,
            _ => false,
        }
    }
}

fn reference_node<'a>(node: &ast::AbilityNode<'a>) -> Option<Node<'a>> {
    match *node {
        ast::AbilityNode::Object(object) => Some(Node::Object(object)),
        ast::AbilityNode::Player(player) => Some(Node::Player(player)),
        _ => None,
    }
}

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
        let mut at: Option<Option<String>> = None;
        step.visit_operands(|relative, node| {
            let Some(node) = reference_node(&node) else {
                return;
            };
            let placed = table
                .paths
                .get(&node.address())
                .filter(|_| relative.starts_with('/'))
                .and_then(|archived| archived.strip_suffix(relative).map(str::to_owned));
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
        if let Some(Some(path)) = at {
            table.lowered.insert(path, instruction);
        }
    });
}

/// The instructions from `from` on were joined into the one instruction at
/// `from`: a step lowered to one of them now lies inside it, so it is no
/// longer an instruction of its own.
pub(crate) fn joined(from: usize) {
    BLOCK.with(|block| {
        if let Some(table) = block.borrow_mut().as_mut() {
            table.lowered.retain(|_, instruction| *instruction < from);
        }
    });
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

/// The selection id of the account's target `slot` in the block lowering
/// now.
pub(crate) fn selection_of(slot: i64) -> Option<String> {
    BLOCK.with(|block| {
        block
            .borrow()
            .as_ref()
            .and_then(|table| table.selections.get(&slot).cloned())
    })
}

/// The selection id a target mention announces.
fn selection<'a>(node: &ast::AbilityNode<'a>) -> Option<&'a str> {
    use ast::{AbilityNode, DamageTarget, ObjectRef, PlayerRef};
    match *node {
        AbilityNode::Object(ObjectRef::Target(target)) => target.selection_id.as_deref(),
        AbilityNode::Object(ObjectRef::AnyTarget(target)) => target.selection_id.as_deref(),
        AbilityNode::Player(PlayerRef::TargetPlayer(target)) => target.selection_id.as_deref(),
        AbilityNode::Player(PlayerRef::TargetOpponent(target)) => target.selection_id.as_deref(),
        AbilityNode::DamageTarget(DamageTarget::AnyTarget(target)) => {
            target.selection_id.as_deref()
        }
        _ => None,
    }
}

fn lookup(address: usize) -> Option<Resolved> {
    BLOCK.with(|block| {
        block
            .borrow()
            .as_ref()
            .and_then(|table| table.nodes.get(&address).cloned())
    })
}
