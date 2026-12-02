//! The block account's answer for each reference node a lowerer reads
//! (CR 608.2c). The account (`compose/block_account.rs`) is the one
//! authority for what "it", "that <noun>", "them" and "that player" name.
//! While a block lowers, this table maps each typed node of that block to
//! the account's entry at the node's archive path, so an operand lowerer
//! reads the account's referent instead of choosing one itself.
//!
//! The table is keyed by node identity in the exact typed tree being
//! lowered, and keeps a copy of each node: an address whose node is no
//! longer that node has no answer. Step fields live in each step's boxed
//! payload, so rebuilding a step list keeps them in place. A node the table
//! does not hold (a lowerer's clone, or a block lowered with no account)
//! has no answer, and the lowerer rejects it rather than guess.
use std::cell::RefCell;
use std::collections::HashMap;

use crate::ast;

use crate::resolution::vocabulary::{RefEntry, ResolvedRef};

/// The account's entry for one node.
#[derive(Clone, Debug)]
pub(crate) struct Resolved {
    pub entry: RefEntry,
}

/// A typed node of the block lowering now, held by the address it has in
/// the tree being lowered, with a copy of its value. A lookup at an address
/// whose node is no longer equal to the held copy (a dropped lowerer copy
/// whose memory was reused) has no answer.
struct Held {
    node: Owned,
    /// The node's archive path.
    path: String,
    /// The account's answer, for an object or player node it resolved.
    answer: Option<Resolved>,
    /// CR 115.3: the account slot an "another target" qualifier excludes.
    distinct_target: Option<i64>,
}

#[derive(Clone, PartialEq)]
enum Owned {
    Object(ast::ObjectRef),
    Player(ast::PlayerRef),
    Amount(ast::Amount),
    Recipient(ast::EffectGainAbilitiesWhat),
}

#[derive(Default)]
struct Table {
    /// Each object, player and amount node by address. A step's list may
    /// be rebuilt, but its fields live in its boxed payload, so these nodes
    /// place the step at the path the account's step results
    /// (`StepResult { step }`) name.
    nodes: HashMap<usize, Held>,
    /// The selection id of each of the account's block-local target slots
    /// (CR 115.1, 601.2c), read from the target mention it resolved.
    selections: HashMap<i64, String>,
    /// The program instruction each step path lowered to, as the block
    /// lowers (CR 608.2c: the objects that instruction affected).
    lowered: HashMap<String, usize>,
    /// Each step joined into a result-sharing sequence: the instruction
    /// holding that sequence and the step's member index in it.
    joined: HashMap<String, (usize, usize)>,
}

impl Table {
    fn held(&self, node: Node<'_>) -> Option<&Held> {
        self.nodes
            .get(&node.address())
            .filter(|held| node.is(&held.node))
    }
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
        let Some(node) = typed_node(&node) else {
            return;
        };
        let answer = match node {
            Node::Object(_) | Node::Player(_) | Node::Recipient(_) => {
                by_path.get(path).map(|entry| Resolved {
                    entry: (*entry).clone(),
                })
            }
            Node::Amount(_) => None,
        };
        let distinct_target = if let Node::Object(ast::ObjectRef::Target(target)) = node
            && target.selection_id.is_some()
            && target.filter.other == Some(true)
            && let Some(RefEntry::Ref(entry)) = by_path.get(format!("{path}/filter/other").as_str())
            && let ResolvedRef::Target(prior) = entry.r#ref.as_ref()
        {
            Some(prior.slot)
        } else {
            None
        };
        table.nodes.insert(
            node.address(),
            Held {
                node: node.owned(),
                path: path.to_owned(),
                answer,
                distinct_target,
            },
        );
    });
    // The recipient pronoun is placed at its grant's "what".
    ability.visit_steps(|path, step| {
        let ast::Effect::GainAbilities(grant) = step else {
            return;
        };
        if !matches!(*grant.what, ast::EffectGainAbilitiesWhat::Recipient(_)) {
            return;
        }
        let path = format!("{path}/what");
        let node = Node::Recipient(&grant.what);
        table.nodes.insert(
            node.address(),
            Held {
                node: node.owned(),
                answer: by_path.get(path.as_str()).map(|entry| Resolved {
                    entry: (*entry).clone(),
                }),
                path,
                distinct_target: None,
            },
        );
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
    lookup(Node::Object(node))
}

/// CR 201.5, 700.7: the account names this object node the ability's
/// source, unscoped: "this <noun>" whose noun the account matched to the
/// face (`compose/block_account.rs`, `source_nouns`), or the card's name.
/// A quoted ability's "this" (its holder, CR 113.10), a node the table does
/// not hold and any other referent are not.
pub(crate) fn names_source(node: &ast::ObjectRef) -> bool {
    object(node).is_some_and(|resolved| {
        matches!(&resolved.entry, RefEntry::Ref(entry)
            if entry.scope.is_none() && matches!(*entry.r#ref, ResolvedRef::Source(_)))
    })
}

/// A lowering test's fragment (archive JSON for one ability) has no printed
/// row for the account to read. This installs the answer the account gives
/// every `this` and self node of a face whose nouns agree with its type
/// line (CR 700.7): the source, unscoped. The account's own noun check is
/// tested on frozen rows. The guard drops the table; the ability's boxed
/// nodes keep their addresses when it moves.
#[cfg(test)]
pub(crate) fn source_fragment(raw: serde_json::Value) -> (ast::Ability, Installed) {
    use crate::resolution::vocabulary::{RefEntryRef, ResolvedRefSource};
    use serde::Deserialize;
    let ability = ast::Ability::deserialize(raw).unwrap();
    let mut refs = Vec::new();
    ability.visit_operands(|path, node| {
        if matches!(
            node,
            ast::AbilityNode::Object(ast::ObjectRef::This(_) | ast::ObjectRef::SelfObject(_))
        ) {
            refs.push(RefEntry::Ref(Box::new(RefEntryRef {
                path: path.to_owned(),
                scope: None,
                r#ref: Box::new(ResolvedRef::Source(Box::new(ResolvedRefSource {}))),
            })));
        }
    });
    let installed = install(&ability, &refs);
    (ability, installed)
}

/// The block path of an object node of the block lowering now.
pub(crate) fn path(node: &ast::ObjectRef) -> Option<String> {
    BLOCK.with(|block| {
        let block = block.borrow();
        Some(block.as_ref()?.held(Node::Object(node))?.path.clone())
    })
}

pub(crate) fn distinct_target(node: &ast::ObjectRef) -> Option<String> {
    BLOCK.with(|block| {
        let block = block.borrow();
        let table = block.as_ref()?;
        let slot = table.held(Node::Object(node))?.distinct_target?;
        table.selections.get(&slot).cloned()
    })
}

/// The account's entry for a grant's recipient pronoun ("they gain
/// haste"), the grant's `what`, in the block lowering now.
pub(crate) fn recipient(what: &ast::EffectGainAbilitiesWhat) -> Option<Resolved> {
    lookup(Node::Recipient(what))
}

/// The account's entry for a player node of the block lowering now.
pub(crate) fn player(node: &ast::PlayerRef) -> Option<Resolved> {
    lookup(Node::Player(node))
}

/// A lowerer copied `original` (a step it rewrites or lowers in part)
/// into `copy`: each node of the copy sits at the path of the node at the
/// same step-relative path of the original, and an object or player node
/// equal to the original's gets its answer. A node the copy rewrote has
/// none, so reading it rejects.
pub(crate) fn copied(original: &ast::Effect, copy: &ast::Effect) {
    let mut nodes = HashMap::new();
    original.visit_operands(|path, node| {
        if let Some(found) = typed_node(&node) {
            nodes.insert(path.to_owned(), found);
        }
    });
    BLOCK.with(|block| {
        let mut block = block.borrow_mut();
        let Some(table) = block.as_mut() else {
            return;
        };
        copy.visit_operands(|path, node| {
            let Some(at) = typed_node(&node) else {
                return;
            };
            // The copy lowers in place of the original step, so its nodes
            // sit where the original's do.
            let Some(from) = nodes.get(path) else {
                return;
            };
            let Some(held) = table.held(*from) else {
                return;
            };
            let unchanged = from.equals(at);
            let held = Held {
                node: at.owned(),
                path: held.path.clone(),
                answer: held.answer.clone().filter(|_| unchanged),
                distinct_target: held.distinct_target.filter(|_| unchanged),
            };
            table.nodes.insert(at.address(), held);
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
    Amount(&'a ast::Amount),
    /// "They gain haste": a grant's recipient pronoun, held by the grant's
    /// `what` field. The pronoun node itself is zero-sized, so every one
    /// has the same address; the field's address is the grant's own.
    Recipient(&'a ast::EffectGainAbilitiesWhat),
}

impl Node<'_> {
    fn address(self) -> usize {
        match self {
            Self::Object(node) => key(node),
            Self::Player(node) => key(node),
            Self::Amount(node) => key(node),
            Self::Recipient(node) => key(node),
        }
    }

    fn equals(self, other: Self) -> bool {
        match (self, other) {
            (Self::Object(a), Self::Object(b)) => a == b,
            (Self::Player(a), Self::Player(b)) => a == b,
            (Self::Amount(a), Self::Amount(b)) => a == b,
            (Self::Recipient(a), Self::Recipient(b)) => a == b,
            _ => false,
        }
    }

    /// The node is the one `held` copies.
    fn is(self, held: &Owned) -> bool {
        match (self, held) {
            (Self::Object(a), Owned::Object(b)) => a == b,
            (Self::Player(a), Owned::Player(b)) => a == b,
            (Self::Amount(a), Owned::Amount(b)) => a == b,
            (Self::Recipient(a), Owned::Recipient(b)) => a == b,
            _ => false,
        }
    }

    fn owned(self) -> Owned {
        match self {
            Self::Object(node) => Owned::Object(node.clone()),
            Self::Player(node) => Owned::Player(node.clone()),
            Self::Amount(node) => Owned::Amount(node.clone()),
            Self::Recipient(node) => Owned::Recipient(node.clone()),
        }
    }
}

fn typed_node<'a>(node: &ast::AbilityNode<'a>) -> Option<Node<'a>> {
    match *node {
        ast::AbilityNode::Object(object) => Some(Node::Object(object)),
        ast::AbilityNode::Player(player) => Some(Node::Player(player)),
        ast::AbilityNode::Amount(amount) => Some(Node::Amount(amount)),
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
            let Table {
                lowered, joined, ..
            } = table;
            lowered.retain(|step, instruction| {
                if *instruction < from {
                    return true;
                }
                joined.insert(step.clone(), (from, *instruction - from));
                false
            });
        }
    });
}

/// The instruction at `instruction` is a sequence earlier steps were joined
/// into, so a later reader of one of its members extends it.
pub(crate) fn is_joined(instruction: usize) -> bool {
    BLOCK.with(|block| {
        block.borrow().as_ref().is_some_and(|table| {
            table
                .joined
                .values()
                .any(|(joined, _)| *joined == instruction)
        })
    })
}

/// The joined sequence holding the account's step that encloses `path`,
/// and that step's member index in it.
pub(crate) fn member_enclosing(path: &str) -> Option<(usize, usize)> {
    BLOCK.with(|block| {
        let block = block.borrow();
        let table = block.as_ref()?;
        table
            .joined
            .iter()
            .filter(|(step, _)| {
                path.strip_prefix(step.as_str())
                    .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
            })
            .max_by_key(|(step, _)| step.len())
            .map(|(_, member)| *member)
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

fn lookup(node: Node<'_>) -> Option<Resolved> {
    BLOCK.with(|block| {
        block
            .borrow()
            .as_ref()
            .and_then(|table| table.held(node)?.answer.clone())
    })
}
