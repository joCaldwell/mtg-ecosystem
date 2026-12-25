//! One ability's bound-variable ids.
//!
//! Every KIR construct that binds a variable over a body (`ForEach`,
//! `Choose` (of objects or of a value), `Inspect` and its found subset,
//! `PlayerExpr::Where`) takes its id from the one allocator of the ability it
//! lowers. Ids are lexical: an id is held while its binder's body is lowered,
//! so nested binders get distinct ids and siblings reuse them. The kernel
//! checker rejects an id that is already in scope
//! (`mtg_contracts::kir::check`), so nothing shadows.

use std::cell::{Cell, RefCell};
use std::collections::BTreeSet;

/// The allocator of one ability: one per printed block, and one for each
/// ability a resolution creates (CR 603.12 reflexive triggers).
#[derive(Default)]
pub(crate) struct VarIds<'b> {
    /// The printed block they are for, where a step lowers sentences of its
    /// own ([`super::control`]).
    pub(crate) block: Option<Block<'b>>,
    depth: Cell<u32>,
    named: RefCell<Vec<(String, u32)>>,
    chosen_opponents: RefCell<std::collections::BTreeMap<String, u32>>,
    /// The names of its saved results.
    pub(crate) names: super::names::Names,
    /// CR 603.7c: what a created trigger takes, named before its own steps.
    pub(crate) takes: super::takes::Takes,
    /// The printed modes of the block's reflexive trigger, until the step
    /// that creates it lowers.
    pub(crate) reflexive_modes: RefCell<Option<super::modal::ReflexiveModes>>,
}

/// A printed block: its account, its place among the card's, and its tree.
pub(crate) type Block<'b> = (
    &'b crate::resolution::Resolution,
    usize,
    &'b crate::ast::Ability,
);

impl VarIds<'_> {
    /// The ids of a created trigger that takes `takes`.
    pub(crate) fn taking(takes: super::takes::Takes) -> Self {
        let ids = Self {
            takes,
            ..Self::default()
        };
        for _ in ids.takes.entries() {
            ids.names.next();
        }
        ids
    }

    /// The next id, held until the returned guard drops. A binder keeps the
    /// guard alive while it lowers its body.
    pub(crate) fn bind(&self) -> BoundId<'_> {
        let id = self.depth.get();
        self.depth.set(id + 1);
        BoundId { ids: self, id }
    }

    /// [`Self::bind`], passing over the ids that lowered words already use:
    /// a binder put around them after they were lowered.
    pub(crate) fn bind_around(&self, used: &BTreeSet<u32>) -> BoundId<'_> {
        while used.contains(&self.depth.get()) {
            self.depth.set(self.depth.get() + 1);
        }
        self.bind()
    }

    /// Bind the printed quantifier that the block account names.
    pub(crate) fn bind_named(&self, path: &str) -> BoundId<'_> {
        let guard = self.bind();
        guard.name(path);
        guard
    }

    /// A scope over the rest of one printed block: dropping it frees every
    /// id bound since, including ids [`BoundId::hold`] kept past their
    /// binder's own lowering.
    pub(crate) fn scope(&self) -> BoundId<'_> {
        BoundId {
            ids: self,
            id: self.depth.get(),
        }
    }

    /// Whether this exact lexical member was bound by "choose an opponent".
    pub(crate) fn chosen_opponent(&self, id: u32) -> bool {
        self.named
            .borrow()
            .iter()
            .any(|(path, member)| *member == id && self.opponent_at(path) == Some(id))
    }

    /// CR 608.2d: control wraps the instructions after their lexical ids
    /// are released. Keep the assignment for the account's exact choice
    /// path until the block is done. The inspection fold scopes its readers.
    pub(crate) fn opponent_at(&self, path: &str) -> Option<u32> {
        self.chosen_opponents.borrow().get(path).copied()
    }

    pub(crate) fn named(&self, path: &str) -> Option<u32> {
        self.named
            .borrow()
            .iter()
            .rev()
            .find_map(|(name, id)| (name == path).then_some(*id))
    }

    /// The member of the player group that performs the instruction whose
    /// operand stands at `path`.
    pub(crate) fn named_beside(&self, path: &str) -> Option<u32> {
        (self.named.borrow().iter().rev()).find_map(|(name, id)| {
            let step = name.strip_suffix("/who")?;
            let within = path.strip_prefix(step)?.starts_with('/');
            within.then_some(*id)
        })
    }
}

/// The ids lowered words bind or read.
pub(crate) fn ids_in(words: &impl serde::Serialize) -> BTreeSet<u32> {
    fn collect(words: &serde_json::Value, ids: &mut BTreeSet<u32>) {
        match words {
            serde_json::Value::Object(fields) => {
                let read = fields.get("ref").is_some_and(|kind| kind == "bound_var");
                for (name, value) in fields {
                    if matches!(name.as_str(), "var" | "member" | "found") || read && name == "id" {
                        ids.extend(value.as_u64().and_then(|id| u32::try_from(id).ok()));
                    }
                    collect(value, ids);
                }
            }
            serde_json::Value::Array(values) => {
                values.iter().for_each(|value| collect(value, ids));
            }
            _ => {}
        }
    }
    let mut ids = BTreeSet::new();
    // Lowered words always have a wire form.
    if let Ok(words) = serde_json::to_value(words) {
        collect(&words, &mut ids);
    }
    ids
}

/// An id held by a binder whose body is being lowered.
pub(crate) struct BoundId<'a> {
    ids: &'a VarIds<'a>,
    id: u32,
}

impl BoundId<'_> {
    pub(crate) fn id(&self) -> u32 {
        self.id
    }

    /// Keep the id held until the enclosing [`VarIds::scope`] drops: a
    /// binder whose body is the rest of its block (CR 701.20a, 701.20e: an
    /// inspection read by later instructions) is folded around them after
    /// they lower, so their ids must nest inside it.
    pub(crate) fn hold(self) -> u32 {
        let id = self.id;
        std::mem::forget(self);
        id
    }

    /// Keep the opponent's member in scope for the following instructions.
    pub(crate) fn name_opponent(&self, path: &str) {
        self.name(path);
        self.ids
            .chosen_opponents
            .borrow_mut()
            .insert(path.to_owned(), self.id);
    }

    /// A repeated printed group can name the same proved sequence member.
    pub(crate) fn name(&self, path: &str) {
        self.ids.named.borrow_mut().push((path.to_owned(), self.id));
    }
}

impl Drop for BoundId<'_> {
    fn drop(&mut self) {
        // Leaving the binder's scope frees its id and every id bound in it.
        // Taking the minimum makes the result independent of the order in
        // which guards held together drop.
        let depth = self.ids.depth.get().min(self.id);
        self.ids.depth.set(depth);
        self.ids.named.borrow_mut().retain(|(_, id)| *id < depth);
    }
}
