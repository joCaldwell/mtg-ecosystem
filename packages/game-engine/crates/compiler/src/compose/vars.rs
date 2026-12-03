//! One ability's bound-variable ids.
//!
//! Every KIR construct that binds a variable over a body (`ForEach`,
//! `Choose` (of objects or of a value), `RevealTop` and its found subset,
//! `Cond::AnyPlayer`) takes its id from the one allocator of the ability it
//! lowers. Ids are lexical: an id is held while its binder's body is lowered,
//! so nested binders get distinct ids and siblings reuse them. The kernel
//! checker rejects an id that is already in scope
//! (`mtg_contracts::kir::check`), so nothing shadows.

use std::cell::Cell;

/// The allocator of one ability: one per printed block, and one for each
/// ability a resolution creates (CR 603.12 reflexive triggers).
#[derive(Debug, Default)]
pub(crate) struct VarIds {
    depth: Cell<u32>,
}

impl VarIds {
    /// The next id, held until the returned guard drops. A binder keeps the
    /// guard alive while it lowers its body.
    pub(crate) fn bind(&self) -> BoundId<'_> {
        let id = self.depth.get();
        self.depth.set(id + 1);
        BoundId { ids: self, id }
    }
}

/// An id held by a binder whose body is being lowered.
#[derive(Debug)]
pub(crate) struct BoundId<'a> {
    ids: &'a VarIds,
    id: u32,
}

impl BoundId<'_> {
    pub(crate) fn id(&self) -> u32 {
        self.id
    }
}

impl Drop for BoundId<'_> {
    fn drop(&mut self) {
        // Leaving the binder's scope frees its id and every id bound in it.
        // Taking the minimum makes the result independent of the order in
        // which guards held together drop.
        self.ids.depth.set(self.ids.depth.get().min(self.id));
    }
}

#[cfg(test)]
mod tests {
    use super::VarIds;

    #[test]
    fn nested_ids_differ_and_siblings_reuse() {
        let vars = VarIds::default();
        {
            let outer = vars.bind();
            let inner = vars.bind();
            assert_eq!((outer.id(), inner.id()), (0, 1));
        }
        let sibling = vars.bind();
        assert_eq!(sibling.id(), 0);
        drop(sibling);
        // A pair dropped front to back still frees both ids.
        let pair = (vars.bind(), vars.bind());
        drop(pair);
        assert_eq!(vars.bind().id(), 0);
    }
}
