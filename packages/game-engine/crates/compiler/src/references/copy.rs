//! Copy-on-rewrite registration of AST nodes against the active block reference table.

use std::collections::HashMap;
use std::ops::Deref;
use std::rc::Rc;

use super::{Address, BLOCK, Held, HeldAmount, Node, typed_node};
use crate::ast;

/// A typed tree a lowerer may copy: its operand nodes at tree-relative
/// paths.
pub(crate) trait Operands {
    fn operands<'a>(&'a self, node: &mut dyn FnMut(&str, ast::AbilityNode<'a>));
}

impl Operands for ast::Ability {
    fn operands<'a>(&'a self, node: &mut dyn FnMut(&str, ast::AbilityNode<'a>)) {
        self.visit_operands(node);
    }
}

impl Operands for ast::Effect {
    fn operands<'a>(&'a self, node: &mut dyn FnMut(&str, ast::AbilityNode<'a>)) {
        self.visit_operands(node);
    }
}

impl Operands for ast::Sentence {
    fn operands<'a>(&'a self, node: &mut dyn FnMut(&str, ast::AbilityNode<'a>)) {
        self.visit_operands(node);
    }
}

impl Operands for ast::Amount {
    fn operands<'a>(&'a self, node: &mut dyn FnMut(&str, ast::AbilityNode<'a>)) {
        self.visit_operands(node);
    }
}

impl Operands for ast::TriggerCastWhatObjectFilter {
    fn operands<'a>(&'a self, node: &mut dyn FnMut(&str, ast::AbilityNode<'a>)) {
        self.visit_operands(node);
    }
}

impl Operands for ast::ObjectFilter {
    fn operands<'a>(&'a self, node: &mut dyn FnMut(&str, ast::AbilityNode<'a>)) {
        self.visit_operands(node);
    }
}

/// A lowerer's copy of typed nodes of the block lowering now, owned with
/// its registrations. The copy is boxed and read-only, so its registered
/// nodes keep their addresses and values; dropping it unregisters them
/// before their memory is freed.
pub(crate) struct Copied<T> {
    value: Box<T>,
    table: u64,
    addresses: Vec<Address>,
}

impl<T> Copied<T> {
    /// `value`, with nothing registered yet.
    pub(crate) fn new(value: T) -> Self {
        Self {
            value: Box::new(value),
            table: BLOCK.with(|block| block.borrow().as_ref().map_or(0, |table| table.id)),
            addresses: Vec::new(),
        }
    }

    /// The part `at` of the copy copies `original` (a step it rewrites or
    /// lowers in part): each node of the part sits at the path of the node
    /// at the same relative path of the original, and an object or player
    /// node equal to the original's gets its answer. A node the copy
    /// rewrote has none, so reading it rejects.
    pub(crate) fn register<O: Operands + ?Sized, N: Operands + ?Sized>(
        &mut self,
        original: &O,
        at: impl FnOnce(&T) -> &N,
    ) {
        self.register_where(original, at, |_| true);
    }

    /// [`Self::register`] for the relative paths `keep` accepts.
    pub(crate) fn register_where<O: Operands + ?Sized, N: Operands + ?Sized>(
        &mut self,
        original: &O,
        at: impl FnOnce(&T) -> &N,
        keep: impl Fn(&str) -> bool,
    ) {
        let copy = at(&self.value);
        let mut nodes = HashMap::new();
        original.operands(&mut |path, node| {
            if let Some(found) = copied_node(&node) {
                nodes.insert(path.to_owned(), found);
            }
        });
        let (id, addresses) = (self.table, &mut self.addresses);
        BLOCK.with(|block| {
            let mut block = block.borrow_mut();
            let Some(table) = block.as_mut().filter(|table| table.id == id) else {
                return;
            };
            copy.operands(&mut |path, node| {
                let Some(at) = copied_node(&node) else {
                    return;
                };
                // The copy lowers in place of the original, so its nodes
                // sit where the original's do.
                let Some(from) = nodes.get(path).filter(|_| keep(path)) else {
                    return;
                };
                let Some(held) = table.held(*from) else {
                    return;
                };
                // CR 608.2d: "it" stands for the tied object chosen.
                let tied = matches!(from, Node::Object(ast::ObjectRef::Extremum(_)))
                    && matches!(at, Node::Object(ast::ObjectRef::It(_)));
                let unchanged = tied || from.equals(at);
                let held = Held {
                    node: at.owned(),
                    path: held.path.clone(),
                    answer: held.answer.clone().filter(|_| unchanged),
                    zone_owner: held.zone_owner.clone().filter(|_| unchanged),
                    distinct_target: held.distinct_target.filter(|_| unchanged),
                    // Nor does what "this way" names.
                    paid: held.paid.filter(
                        |_| matches!(at, Node::Filter(filter) if filter.relation.is_some()),
                    ),
                    // What "other" excludes does not hang on the other words.
                    other: held.other.clone().filter(
                        |_| matches!(at, Node::Filter(filter) if filter.other == Some(true)) || matches!(at, Node::Object(ast::ObjectRef::AnyTarget(t)) if t.other.is_some()),
                    ),
                };
                table.nodes.insert(at.address(), held);
                addresses.push(at.address());
            });
        });
    }
}

impl<T> Deref for Copied<T> {
    type Target = T;

    fn deref(&self) -> &T {
        &self.value
    }
}

impl<T> Drop for Copied<T> {
    fn drop(&mut self) {
        // The table frees what it holds itself ([`held_amount`]).
        if self.addresses.is_empty() {
            return;
        }
        BLOCK.with(|block| {
            if let Some(table) = block.borrow_mut().as_mut()
                && table.id == self.table
            {
                for address in &self.addresses {
                    table.nodes.remove(address);
                }
            }
        });
    }
}

/// `copy` of the step or filter `original`, registered (see
/// [`Copied::register`]).
pub(crate) fn copied<O: Operands, N: Operands>(original: &O, copy: N) -> Copied<N> {
    let mut copied = Copied::new(copy);
    copied.register(original, |copy| copy);
    copied
}

/// A copy of `original` whose registrations last as long as the table that
/// is to hold it.
pub(super) fn held_amount(original: &ast::Amount) -> HeldAmount {
    let mut held = copied(original, original.clone());
    held.addresses.clear();
    Rc::new(held)
}

/// `copy` of the sentences `original`, each registered against the
/// sentence at its index.
pub(crate) fn copied_sentences(
    original: &[ast::Sentence],
    copy: Vec<ast::Sentence>,
) -> Copied<Vec<ast::Sentence>> {
    let mut copied = Copied::new(copy);
    for (index, original) in original.iter().enumerate().take(copied.len()) {
        copied.register(original, |copy| &copy[index]);
    }
    copied
}

/// A node a copy registers: a typed node, or a grant step whose recipient
/// pronoun is held by its `what` field.
fn copied_node<'a>(node: &ast::AbilityNode<'a>) -> Option<Node<'a>> {
    match *node {
        ast::AbilityNode::Effect(ast::Effect::GainAbilities(grant))
            if matches!(*grant.what, ast::EffectGainAbilitiesWhat::Recipient(_)) =>
        {
            Some(Node::Recipient(&grant.what))
        }
        _ => typed_node(node),
    }
}
