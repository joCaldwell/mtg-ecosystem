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
    /// The selection id of each of the account's block-local target slots
    /// (CR 115.1, 601.2c), read from the target mention it resolved.
    selections: HashMap<i64, String>,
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


