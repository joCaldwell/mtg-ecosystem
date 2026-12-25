//! One ability's names for the steps whose results later words read
//! ([`Node::Keep`], CR 608.2c).
//!
//! A name is given once in a program. A step takes the first name free in
//! the program it is lowered into, so the same words lowered again
//! (`control::apply` lowers a block's beginning to measure it) give the same
//! names. Words lowered on their own and moved into the program later (a
//! coin's outcomes, a mode) first reserve the names in use on both sides.

use std::cell::Cell;

use mtg_contracts::{Instruction, kir::Node};

/// The nodes of `instructions`.
pub(crate) fn nodes(instructions: &[Instruction]) -> impl Iterator<Item = &Node> {
    (instructions.iter()).map(|Instruction::Kernel { node, .. }| node)
}

/// The allocator of one ability, held by its [`super::vars::VarIds`].
#[derive(Debug, Default)]
pub(crate) struct Names {
    /// Every name below it is reserved.
    floor: Cell<u32>,
}

impl Names {
    /// The first name neither reserved nor given in `nodes`.
    pub(crate) fn free<'a>(&self, nodes: impl IntoIterator<Item = &'a Node>) -> u32 {
        let mut free = self.floor.get();
        for node in nodes {
            node.each_node(&mut |node| {
                if let Some(id) = node.kept() {
                    free = free.max(id + 1);
                }
            });
        }
        free
    }

    /// Reserve the names given in `nodes`.
    pub(crate) fn reserve<'a>(&self, nodes: impl IntoIterator<Item = &'a Node>) {
        self.floor.set(self.free(nodes));
    }

    /// The first name free after `nodes`, reserved until [`Self::placed`] gets
    /// what this returns with it: the node that has it is not in them yet.
    pub(crate) fn ahead<'a>(&self, nodes: impl IntoIterator<Item = &'a Node>) -> (u32, u32) {
        let floor = self.floor.get();
        self.reserve(nodes);
        (self.next(), floor)
    }

    pub(crate) fn placed(&self, floor: u32) {
        self.floor.set(floor);
    }

    /// The next name, which no later one repeats.
    pub(crate) fn next(&self) -> u32 {
        self.floor.replace(self.floor.get() + 1)
    }

    /// Forget what was reserved since, when the scope drops.
    pub(crate) fn scope(&self) -> Scope<'_> {
        Scope {
            names: self,
            floor: self.floor.get(),
        }
    }
}

/// [`Names::scope`].
pub(crate) struct Scope<'a> {
    names: &'a Names,
    floor: u32,
}

impl Drop for Scope<'_> {
    fn drop(&mut self) {
        self.names.floor.set(self.floor);
    }
}
