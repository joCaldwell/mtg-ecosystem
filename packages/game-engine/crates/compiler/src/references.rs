//! The block account's answer for each reference node a lowerer reads
//! (CR 608.2c). The account (`compose/block_account.rs`) is the one
//! authority for what "it", "that <noun>", "them" and "that player" name.
//! While a block lowers, this table maps each typed node of that block to
//! the account's entry at the node's archive path, so an operand lowerer
//! reads the account's referent instead of choosing one itself.
//!
//! The table is keyed by node identity in the exact typed tree being
//! lowered, and keeps a copy of each node: an address whose node is no
//! longer that node has no answer. A registered node stays allocated and
//! unchanged while it is registered, so no other node can take its address:
//! [`install`] borrows the block's tree until the table is removed, and a
//! lowerer's copy is registered only inside a [`Copied`], which owns it,
//! exposes it read-only and unregisters it before freeing it. A node the
//! table does not hold (an unregistered clone, or a block lowered with no
//! account) has no answer, and the lowerer rejects it rather than guess.
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::marker::PhantomData;
use std::ops::Deref;
use std::rc::Rc;

use crate::ast;
use ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner as Owner;

use crate::resolution::vocabulary::{RefEntry, ResolvedRef};

/// The account's entry for one node.
#[derive(Clone, Debug)]
pub(crate) struct Resolved {
    pub entry: RefEntry,
}

impl Resolved {
    /// Whether this mention denotes the lexical member introduced at `path`.
    pub(crate) fn names_member(&self, path: &str) -> bool {
        matches!(&self.entry, RefEntry::Ref(row)
            if matches!(&*row.r#ref, ResolvedRef::BoundVar(bound) if bound.id == path))
    }

    pub(crate) fn event_object_role(&self) -> Option<mtg_contracts::kir::EventObjectRole> {
        let RefEntry::Ref(entry) = &self.entry else {
            return None;
        };
        let ResolvedRef::EventObject(object) = entry.r#ref.as_ref() else {
            return None;
        };
        crate::resolution::object_role(&object.role)
    }

    /// The event participant proved for this exact mention.
    pub(crate) fn event_role(&self) -> Option<mtg_contracts::kir::EventPlayerRole> {
        let RefEntry::Ref(entry) = &self.entry else {
            return None;
        };
        let ResolvedRef::EventPlayer(player) = entry.r#ref.as_ref() else {
            return None;
        };
        crate::resolution::player_role(&player.role)
    }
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
    /// The printed zone owner of a filter or a library prefix.
    zone_owner: Option<Resolved>,
    /// CR 115.3: the account slot an "another target" qualifier excludes.
    distinct_target: Option<i64>,
    /// CR 608.2c: what a filter's printed "other" excludes, at `/other`.
    other: Option<Resolved>,
}

#[derive(Clone, PartialEq)]
enum Owned {
    Object(ast::ObjectRef),
    Player(ast::PlayerRef),
    Amount(ast::Amount),
    Filter(ast::ObjectFilter),
    Recipient(ast::EffectGainAbilitiesWhat),
    ZoneOwner(Owner),
}

/// A node's kind and address: a field at offset 0 shares its parent's
/// address, so the kind keeps the two apart.
type Address = (u8, usize);

#[derive(Default)]
struct Table {
    /// Distinguishes this block's table from an enclosing one, so a copy
    /// unregisters only from the table it registered in.
    id: u64,
    /// Each object, player and amount node by address. A step's list may
    /// be rebuilt, but its fields live in its boxed payload, so these nodes
    /// place the step at the path the account's step results
    /// (`StepResult { step }`) name.
    nodes: HashMap<Address, Held>,
    /// The selection id of each of the account's block-local target slots
    /// (CR 115.1, 601.2c), read from the target mention it resolved.
    selections: HashMap<i64, String>,
    /// The program instruction each step path lowered to, as the block
    /// lowers (CR 608.2c: the objects that instruction affected).
    lowered: HashMap<String, usize>,
    /// The bound variable of each step lowered to an inspection
    /// (CR 701.20a, 701.20e) or to a choice among inspected cards, the
    /// player whose cards they are, and whether they are a whole hand: a
    /// later "it" or "that card" reads them.
    inspected: HashMap<String, (u32, mtg_contracts::kir::PlayerExpr, bool)>,
    /// The inspections of a library's top cards (CR 401.2, 701.20a,
    /// 701.20e), by bound variable, with a fixed number of cards inspected.
    prefixes: Vec<(u32, Option<u32>)>,
    /// Each pick made among the cards of a library-prefix inspection
    /// (CR 608.2d), in printed order. A later pick and "the rest" leave
    /// out what an earlier one took (CR 608.2c).
    prefix_choices: Vec<PrefixPick>,
    /// CR 603.12: each "When you do" step (an archive path) that reads the
    /// action of the one-step sentence before it, and that action's step
    /// path ([`performed_reflexive`]).
    performed: HashMap<String, String>,
    /// CR 107.3, 118.12a: each sentence (an archive path) whose "unless
    /// [player] pays {X}" reads the sentence's bound X, and that X once its
    /// steps have lowered it ([`payment_reads_x`]).
    payment_x: HashMap<String, Option<mtg_contracts::kir::Amount>>,
    /// CR 608.2c: each printed "other" that excludes an object besides the
    /// source, by the path of the noun it qualifies, and whether a lowerer
    /// has read what that is ([`unread_exclusion`]).
    exclusions: RefCell<HashMap<String, bool>>,
    /// CR 107.3: each "If you do" sentence (an archive path) that reads the
    /// X of its optional payment ([`payment_binds_x`]).
    paid_x: HashMap<String, PaidX>,
    /// CR 707.10: the operand of each "copy [spell]" step, by archive path.
    copied: HashSet<String>,
}

/// CR 107.3: what fixes the X of an optional payment that its "If you do"
/// sentence reads.
#[derive(Clone)]
pub(crate) enum PaymentX<A> {
    /// CR 107.3f: the payer chooses it, up to any printed maximum.
    Chosen { maximum: Option<A> },
    /// CR 107.3c: the payment's text defines it.
    Defined { amount: A },
}

/// A printed maximum or definition the table owns for as long as it lives.
type HeldAmount = Rc<Copied<ast::Amount>>;

struct PaidX {
    /// The payment's step path.
    payment: String,
    printed: PaymentX<HeldAmount>,
    /// The variable the payment binds and its lowered maximum or
    /// definition, once the reading sentence has lowered.
    bound: Option<mtg_contracts::kir::PaidX>,
}

impl Table {
    fn held(&self, node: Node<'_>) -> Option<&Held> {
        self.nodes
            .get(&node.address())
            .filter(|held| node.is(&held.node))
    }

    /// A lowerer read what the "other" of the noun at `path` excludes.
    fn excluded(&self, path: &str) {
        if let Some(read) = self.exclusions.borrow_mut().get_mut(path) {
            *read = true;
        }
    }
}

thread_local! {
    static BLOCK: RefCell<Option<Table>> = const { RefCell::new(None) };
    static TABLES: Cell<u64> = const { Cell::new(0) };
    /// A quoted ability of the block is lowering ([`quoted`]).
    static QUOTED: Cell<bool> = const { Cell::new(false) };
    /// The quoted ability lowering is one a resolving step grants
    /// ([`resolving_quoted`]).
    static RESOLVING: Cell<bool> = const { Cell::new(false) };
}

/// CR 113.10a, 611.2c: lower `body`, a quoted ability a resolving step of
/// the block grants, as [`quoted`] lowers a static's. Its grant outlives
/// the object whose ability or spell resolved, so nothing in it may name
/// that object ([`in_resolving_quote`]).
pub(crate) fn resolving_quoted<R>(body: impl FnOnce() -> R) -> R {
    struct Restore(bool);
    impl Drop for Restore {
        fn drop(&mut self) {
            RESOLVING.with(|resolving| resolving.set(self.0));
        }
    }
    let _restore = Restore(RESOLVING.with(|resolving| resolving.replace(true)));
    quoted(body)
}

/// Whether the quoted ability lowering is a resolving step's grant.
pub(crate) fn in_resolving_quote() -> bool {
    RESOLVING.with(Cell::get)
}

/// CR 113.10a, 201.5a: lower `body`, a quoted ability a static of the block
/// grants. Inside it the source is the object that has the ability, the
/// holder, whose Source rows the account scopes to the grant; the card's
/// name, unscoped, names the grantor ([`grantor`]).
pub(crate) fn quoted<R>(body: impl FnOnce() -> R) -> R {
    struct Restore(bool);
    impl Drop for Restore {
        fn drop(&mut self) {
            QUOTED.with(|quoted| quoted.set(self.0));
        }
    }
    let _restore = Restore(QUOTED.with(|quoted| quoted.replace(true)));
    body()
}

/// Whether a quoted ability of the block is lowering: a syntactic `self`
/// there is never the ability's source.
pub(crate) fn in_quoted() -> bool {
    QUOTED.with(Cell::get)
}

/// CR 201.5a: inside a quoted ability, the account names this object node
/// the grantor: the granting static's own source, unscoped.
pub(crate) fn grantor(node: &ast::ObjectRef) -> bool {
    in_quoted()
        && object(node).is_some_and(|resolved| {
            matches!(&resolved.entry, RefEntry::Ref(entry)
                if entry.scope.is_none() && matches!(*entry.r#ref, ResolvedRef::Source(_)))
        })
}

fn key<T>(node: &T) -> usize {
    std::ptr::from_ref(node) as usize
}

/// Restores the previous table when the block's lowering ends. It borrows
/// the installed tree, so no registered node moves, changes or frees while
/// the table can answer for it.
pub(crate) struct Installed<'a> {
    previous: Option<Table>,
    tree: PhantomData<&'a ast::Ability>,
}

impl Drop for Installed<'_> {
    fn drop(&mut self) {
        let previous = self.previous.take();
        BLOCK.with(|block| {
            // A second program of the same block has read for both.
            let second = std::mem::replace(&mut *block.borrow_mut(), previous);
            if let (Some(first), Some(second)) = (block.borrow().as_ref(), second) {
                for (path, _) in second.exclusions.take().iter().filter(|(_, read)| **read) {
                    first.excluded(path);
                }
            }
        });
    }
}

/// Install `refs` (the block's account entries) for `ability`, the typed
/// block about to lower, until the returned guard drops.
pub(crate) fn install<'a>(ability: &'a ast::Ability, refs: &[RefEntry]) -> Installed<'a> {
    let by_path: HashMap<&str, &RefEntry> = refs
        .iter()
        .map(|entry| (crate::resolution::entry_path(entry), entry))
        .collect();
    let mut table = Table {
        id: TABLES.with(|tables| {
            tables.set(tables.get() + 1);
            tables.get()
        }),
        exclusions: RefCell::new(
            refs.iter()
                .filter_map(|entry| match entry {
                    RefEntry::Ref(row) if !matches!(*row.r#ref, ResolvedRef::Source(_)) => {
                        Some((row.path.strip_suffix("/other")?.to_owned(), false))
                    }
                    _ => None,
                })
                .collect(),
        ),
        ..Table::default()
    };
    let mut selections = HashMap::new();
    ability.visit_operands(|path, node| {
        if let Some(id) = selection(&node) {
            selections.insert(path.to_owned(), id.to_owned());
        }
        let Some(node) = typed_node(&node) else {
            return;
        };
        let answer = match node {
            Node::Object(_)
            | Node::Player(_)
            | Node::Recipient(_)
            | Node::Amount(_)
            | Node::ZoneOwner(_) => by_path.get(path),
            // CR 608.2c: the account's answer for the filter's printed
            // "that player controls" or "that player owns".
            Node::Filter(_) => by_path.get(format!("{path}/control").as_str()),
        }
        .map(|entry| Resolved {
            entry: (*entry).clone(),
        });
        let child = |field: &str| {
            by_path
                .get(format!("{path}/{field}").as_str())
                .map(|entry| Resolved {
                    entry: (*entry).clone(),
                })
        };
        let (zone_owner, other) = match node {
            Node::Filter(_) => (child("zone/owner"), child("other")),
            Node::Object(ast::ObjectRef::LibraryCards(_)) => (child("of/owner"), None),
            _ => (None, None),
        };
        let other_target = match node {
            Node::Object(ast::ObjectRef::Target(target))
                if target.selection_id.is_some() && target.filter.other == Some(true) =>
            {
                Some(format!("{path}/filter/other"))
            }
            Node::Object(ast::ObjectRef::AnyTarget(target))
                if target.selection_id.is_some() && target.other.is_some() =>
            {
                Some(format!("{path}/other"))
            }
            _ => None,
        };
        let distinct_target = if let Some(at) = other_target
            && let Some(RefEntry::Ref(entry)) = by_path.get(at.as_str())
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
                zone_owner,
                distinct_target,
                other,
            },
        );
    });
    // The recipient pronoun is placed at its grant's "what".
    ability.visit_steps(|path, step| {
        if matches!(step, ast::Effect::CopyStackObject(_)) {
            table.copied.insert(format!("{path}/what"));
        }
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
                zone_owner: None,
                distinct_target: None,
                other: None,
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
    Installed {
        previous,
        tree: PhantomData,
    }
}

/// The account's entry for an object node of the block lowering now.
pub(crate) fn object(node: &ast::ObjectRef) -> Option<Resolved> {
    let resolved = lookup(Node::Object(node))?;
    // "The other creature" of an event is the one its "other" leaves.
    if let ast::ObjectRef::That(that) = node
        && that.filter.other == Some(true)
        && matches!(&resolved.entry, RefEntry::Ref(row)
            if matches!(row.r#ref.as_ref(), ResolvedRef::EventObject(_)))
    {
        other(&that.filter);
    }
    Some(resolved)
}

/// CR 608.2c: the earlier step whose result the account names by this node.
pub(crate) fn step_result(
    node: &ast::ObjectRef,
) -> Option<crate::resolution::vocabulary::ResolvedRefStepResult> {
    let RefEntry::Ref(entry) = object(node)?.entry else {
        return None;
    };
    match *entry.r#ref {
        ResolvedRef::StepResult(result) => Some(*result),
        _ => None,
    }
}

/// CR 608.2c: whether `sentence` mentions an object the account resolves to
/// what the earlier step `step` acted on.
pub(crate) fn names_objects_of(sentence: &ast::Sentence, step: &ast::Effect) -> bool {
    use crate::resolution::vocabulary::StepResultRole;
    let Some(path) = step_path(step) else {
        return false;
    };
    names(sentence, |named| {
        matches!(named, ResolvedRef::StepResult(result)
            if matches!(result.role, StepResultRole::Objects | StepResultRole::Selection)
                && result.step.strip_prefix(path.as_str())
                    .is_some_and(|rest| rest.is_empty() || rest.starts_with('/')))
    })
}

/// CR 608.2c: whether `sentence` names a result of a step `of` accepts.
pub(crate) fn names_result(sentence: &ast::Sentence, of: impl Fn(&str) -> bool) -> bool {
    names(
        sentence,
        |named| matches!(named, ResolvedRef::StepResult(result) if of(&result.step)),
    )
}

/// CR 608.2c: whether `sentence` names "the rest" of an earlier group.
pub(crate) fn names_remainder(sentence: &ast::Sentence) -> bool {
    names(
        sentence,
        |named| matches!(named, ResolvedRef::StepResult(result) if result.role == crate::resolution::vocabulary::StepResultRole::Remainder),
    )
}

/// CR 601.2c: whether `sentence` names a target that `earlier` announces.
pub(crate) fn names_target_of(sentence: &ast::Sentence, earlier: &[ast::Sentence]) -> bool {
    let mut announced = std::collections::HashSet::new();
    for sentence in earlier {
        sentence.visit_operands(|_, node| {
            announced.extend(selection(&node).map(str::to_owned));
        });
    }
    names(sentence, |named| {
        matches!(named, ResolvedRef::Target(target)
            if selection_of(target.slot).is_some_and(|id| announced.contains(&id)))
    })
}

fn names(sentence: &ast::Sentence, named: impl Fn(&ResolvedRef) -> bool) -> bool {
    let mut any = false;
    sentence.visit_operands(|_, node| {
        any |= typed_node(&node).and_then(lookup).is_some_and(
            |resolved| matches!(&resolved.entry, RefEntry::Ref(entry) if named(&entry.r#ref)),
        );
    });
    any
}

/// CR 201.5, 700.7: the account names this object node the ability's
/// source, unscoped: "this <noun>" whose noun the account matched to the
/// face (`compose/block_account.rs`, `source_nouns`), or the card's name.
/// Inside a quoted ability ([`quoted`]) its source is the holder, scoped to
/// the grant (CR 113.7, 113.10), and the unscoped card's name is the grantor
/// instead. A node the table does not hold and any other referent are not.
pub(crate) fn names_source(node: &ast::ObjectRef) -> bool {
    let quoted = in_quoted();
    object(node).is_some_and(|resolved| {
        matches!(&resolved.entry, RefEntry::Ref(entry)
            if entry.scope.is_some() == quoted
                && matches!(*entry.r#ref, ResolvedRef::Source(_)))
    })
}

/// CR 601.2h, 602.2b: the account names this object node the one object a
/// cost term (`/costs/N/what`) acted on: the invocation's own cost, or a
/// spell's additional cost in an earlier block of the face.
pub(crate) fn names_cost(node: &ast::ObjectRef) -> bool {
    object(node).is_some_and(|resolved| match &resolved.entry {
        RefEntry::Ref(entry) => match entry.r#ref.as_ref() {
            ResolvedRef::StepResult(result) => result.step.starts_with("/costs/"),
            ResolvedRef::LinkedResult(result) => result.step.starts_with("/costs/"),
            _ => false,
        },
        _ => false,
    })
}

/// CR 113.7a, 400.7: a triggered ability can outlive the spell it was on.
/// An own-cast body that reads that spell needs an exact stack binding, as
/// "copy this spell" has (CR 707.10, `rules/verbs/copy_spell.rs`). A
/// reference scoped to a quoted ability names the object that has that
/// ability, not this spell (CR 113.7). The card's own name there is
/// unscoped: it names this spell (CR 201.5a), so it is refused.
pub(crate) fn effects_read_cast_source() -> bool {
    BLOCK.with(|block| {
        block.borrow().as_ref().is_some_and(|table| {
            table.nodes.values().any(|node| {
                if !node.path.starts_with("/effects/") {
                    return false;
                }
                let Some(Resolved {
                    entry: RefEntry::Ref(entry),
                }) = &node.answer
                else {
                    return false;
                };
                if entry.scope.is_some() && crate::resolution::in_quoted(&node.path) {
                    return false;
                }
                match entry.r#ref.as_ref() {
                    ResolvedRef::Source(_) => {
                        entry.scope.is_some() || !table.copied.contains(&node.path)
                    }
                    ResolvedRef::EventObject(object) => {
                        // Only the explicit event operand was proved as a
                        // stack reference by the account (CR 707.10).
                        crate::resolution::object_role(&object.role)
                            == Some(mtg_contracts::kir::EventObjectRole::CastSpell)
                            && !matches!(
                                node.node,
                                Owned::Object(ast::ObjectRef::TriggerEventObject(_))
                            )
                    }
                    _ => false,
                }
            })
        })
    })
}

/// CR 301.5, 303.4: the account names this object node the permanent the
/// source is attached to ("enchanted creature", or "it" after it), outside
/// any quoted ability. A node the table does not hold is not.
pub(crate) fn names_attached_host(node: &ast::ObjectRef) -> bool {
    !in_quoted()
        && object(node).is_some_and(|resolved| {
            matches!(&resolved.entry, RefEntry::Ref(entry)
                if entry.scope.is_none()
                    && matches!(*entry.r#ref, ResolvedRef::AttachedTo(_)))
        })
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
        let held = table.held(Node::Object(node))?;
        let slot = held.distinct_target?;
        table.excluded(&format!("{}/filter", held.path));
        table.excluded(&held.path);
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

/// The printed node which introduces a group's lexical member.
pub(crate) fn player_path(node: &ast::PlayerRef) -> Option<String> {
    BLOCK.with(|block| {
        let block = block.borrow();
        Some(block.as_ref()?.held(Node::Player(node))?.path.clone())
    })
}

/// The account's entry for an amount mention in the block lowering now.
pub(crate) fn amount(node: &ast::Amount) -> Option<Resolved> {
    lookup(Node::Amount(node))
}

/// The account's entry for the player a filter of the block lowering now
/// prints as "that player" in its `control` word.
pub(crate) fn filter_control(node: &ast::ObjectFilter) -> Option<Resolved> {
    lookup(Node::Filter(node))
}

/// CR 401.1: the account's player for a possessive printed directly on a
/// zone, the zone's own `owner` node.
pub(crate) fn possessive(owner: Option<&Owner>) -> Option<Resolved> {
    lookup(Node::ZoneOwner(owner?))
}

/// CR 401.2: the owner printed in "the top N cards of their library".
pub(crate) fn library_owner(node: &ast::ObjectRef) -> Option<Resolved> {
    BLOCK.with(|block| {
        block
            .borrow()
            .as_ref()?
            .held(Node::Object(node))?
            .zone_owner
            .clone()
    })
}

/// The account's entry for the owner of a filter's printed zone.
pub(crate) fn zone_owner(node: &ast::ObjectFilter) -> Option<Resolved> {
    BLOCK.with(|block| {
        let block = block.borrow();
        block.as_ref()?.held(Node::Filter(node))?.zone_owner.clone()
    })
}

/// CR 608.2c: the account's answer for what a filter node's printed
/// "other" excludes, in the block lowering now.
pub(crate) fn other(node: &ast::ObjectFilter) -> Option<Resolved> {
    BLOCK.with(|block| {
        let block = block.borrow();
        let table = block.as_ref()?;
        let held = table.held(Node::Filter(node))?;
        table.excluded(&held.path);
        held.other.clone()
    })
}

/// Whether the block printed an "other" that excludes an object besides
/// the source and no lowerer asked which: it would have excluded the source.
pub(crate) fn unread_exclusion() -> bool {
    BLOCK.with(|block| {
        block
            .borrow()
            .as_ref()
            .is_some_and(|table| table.exclusions.borrow().values().any(|read| !read))
    })
}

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
    pub(crate) fn register<N: Operands + ?Sized>(
        &mut self,
        original: &N,
        at: impl FnOnce(&T) -> &N,
    ) {
        self.register_where(original, at, |_| true);
    }

    /// [`Self::register`] for the relative paths `keep` accepts.
    pub(crate) fn register_where<N: Operands + ?Sized>(
        &mut self,
        original: &N,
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
                let unchanged = from.equals(at);
                let held = Held {
                    node: at.owned(),
                    path: held.path.clone(),
                    answer: held.answer.clone().filter(|_| unchanged),
                    zone_owner: held.zone_owner.clone().filter(|_| unchanged),
                    distinct_target: held.distinct_target.filter(|_| unchanged),
                    // What "other" excludes does not hang on the other words.
                    other: held.other.clone().filter(
                        |_| matches!(at, Node::Filter(filter) if filter.other == Some(true)),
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
pub(crate) fn copied<N: Operands>(original: &N, copy: N) -> Copied<N> {
    let mut copied = Copied::new(copy);
    copied.register(original, |copy| copy);
    copied
}

/// A copy of `original` whose registrations last as long as the table that
/// is to hold it.
fn held_amount(original: &ast::Amount) -> HeldAmount {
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

#[derive(Clone, Copy)]
enum Node<'a> {
    Object(&'a ast::ObjectRef),
    Player(&'a ast::PlayerRef),
    Amount(&'a ast::Amount),
    Filter(&'a ast::ObjectFilter),
    /// "They gain haste": a grant's recipient pronoun, held by the grant's
    /// `what` field. The pronoun node itself is zero-sized, so every one
    /// has the same address; the field's address is the grant's own.
    Recipient(&'a ast::EffectGainAbilitiesWhat),
    ZoneOwner(&'a Owner),
}

impl Node<'_> {
    fn address(self) -> Address {
        match self {
            Self::Object(node) => (0, key(node)),
            Self::Player(node) => (1, key(node)),
            Self::Amount(node) => (2, key(node)),
            Self::Filter(node) => (3, key(node)),
            Self::Recipient(node) => (4, key(node)),
            Self::ZoneOwner(node) => (5, key(node)),
        }
    }

    fn equals(self, other: Self) -> bool {
        match (self, other) {
            (Self::Object(a), Self::Object(b)) => a == b,
            (Self::Player(a), Self::Player(b)) => a == b,
            (Self::Amount(a), Self::Amount(b)) => a == b,
            (Self::Filter(a), Self::Filter(b)) => a == b,
            (Self::Recipient(a), Self::Recipient(b)) => a == b,
            (Self::ZoneOwner(a), Self::ZoneOwner(b)) => a == b,
            _ => false,
        }
    }

    /// The node is the one `held` copies.
    fn is(self, held: &Owned) -> bool {
        match (self, held) {
            (Self::Object(a), Owned::Object(b)) => a == b,
            (Self::Player(a), Owned::Player(b)) => a == b,
            (Self::Amount(a), Owned::Amount(b)) => a == b,
            (Self::Filter(a), Owned::Filter(b)) => a == b,
            (Self::Recipient(a), Owned::Recipient(b)) => a == b,
            (Self::ZoneOwner(a), Owned::ZoneOwner(b)) => a == b,
            _ => false,
        }
    }

    fn owned(self) -> Owned {
        match self {
            Self::Object(node) => Owned::Object(node.clone()),
            Self::Player(node) => Owned::Player(node.clone()),
            Self::Amount(node) => Owned::Amount(node.clone()),
            Self::Filter(node) => Owned::Filter(node.clone()),
            Self::Recipient(node) => Owned::Recipient(node.clone()),
            Self::ZoneOwner(node) => Owned::ZoneOwner(node.clone()),
        }
    }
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

fn typed_node<'a>(node: &ast::AbilityNode<'a>) -> Option<Node<'a>> {
    match *node {
        ast::AbilityNode::Object(object) => Some(Node::Object(object)),
        ast::AbilityNode::Player(player) => Some(Node::Player(player)),
        ast::AbilityNode::Amount(amount) => Some(Node::Amount(amount)),
        ast::AbilityNode::Filter(filter) => Some(Node::Filter(filter)),
        ast::AbilityNode::ZoneOwner(owner @ (Owner::Their | Owner::ThatPlayer)) => {
            Some(Node::ZoneOwner(owner))
        }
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
        if let Some(path) = placed(table, step) {
            table.lowered.insert(path, instruction);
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

/// CR 603.12: `control::peel` read the "When you do" step at `reflexive`
/// (an archive path) as reading the action at `producer`, the one step of
/// the sentence before it, rather than a payment.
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
            table.payment_x.insert(sentence, None);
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
        match table.payment_x.get_mut(&path) {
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
pub(crate) fn payment_binds_x(body: String, payment: String, x: PaymentX<&ast::Amount>) {
    let printed = match x {
        PaymentX::Chosen { maximum } => PaymentX::Chosen {
            maximum: maximum.map(held_amount),
        },
        PaymentX::Defined { amount } => PaymentX::Defined {
            amount: held_amount(amount),
        },
    };
    BLOCK.with(|block| {
        if let Some(table) = block.borrow_mut().as_mut() {
            table.paid_x.insert(
                body,
                PaidX {
                    payment,
                    printed,
                    bound: None,
                },
            );
        }
    });
}

fn with_paid_x<R>(sentence: &ast::Sentence, read: impl FnOnce(&mut PaidX) -> R) -> Option<R> {
    BLOCK.with(|block| {
        let mut block = block.borrow_mut();
        let table = block.as_mut()?;
        let path = placed(table, sentence.steps.first()?)?;
        let (sentence, _) = path.rsplit_once("/steps/")?;
        table.paid_x.get_mut(sentence).map(read)
    })
}

/// What fixes the X `sentence` reads from its payment; `None` when no
/// payment prints the sentence's X ([`payment_binds_x`]).
pub(crate) fn printed_payment_x(sentence: &ast::Sentence) -> Option<PaymentX<HeldAmount>> {
    with_paid_x(sentence, |paid| paid.printed.clone())
}

/// Record the lowered X of the payment `sentence` reads, for its `IfPays`.
pub(crate) fn bind_payment_x(sentence: &ast::Sentence, x: mtg_contracts::kir::PaidX) {
    with_paid_x(sentence, |paid| paid.bound = Some(x));
}

/// The X [`bind_payment_x`] recorded for the payment at `payment` (an
/// archive step path).
pub(crate) fn bound_payment_x(payment: &str) -> Option<mtg_contracts::kir::PaidX> {
    BLOCK.with(|block| {
        let block = block.borrow();
        let mut paid = block.as_ref()?.paid_x.values();
        paid.find(|paid| paid.payment == payment)?.bound.clone()
    })
}

/// The bound X [`defer_x_to_payment`] handed to the payment printed on
/// `sentence` (an archive path), taken once.
pub(crate) fn payment_x(sentence: &str) -> Option<mtg_contracts::kir::Amount> {
    BLOCK.with(|block| {
        block
            .borrow_mut()
            .as_mut()?
            .payment_x
            .get_mut(sentence)?
            .take()
    })
}

/// The producing step [`performed_reflexive`] recorded for the "When you
/// do" step whose own "you" is `who`, and the instruction that producing
/// step lowered to while it is still an instruction of its own.
pub(crate) fn performed_producer(who: &ast::PlayerRef) -> Option<(String, Option<usize>)> {
    BLOCK.with(|block| {
        let block = block.borrow();
        let table = block.as_ref()?;
        let path = table.held(Node::Player(who))?.path.as_str();
        let step = path.strip_suffix("/event/who")?;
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
    let ResolvedRef::StepResult(result) = *entry.r#ref else {
        return None;
    };
    (result.role == crate::resolution::vocabulary::StepResultRole::Remainder).then(prefix_picks)
}

/// CR 608.2c: the step path the account resolved `what` to, when `what`
/// names the objects of an earlier step ("from among them").
pub(crate) fn objects_step(what: &ast::ObjectRef) -> Option<String> {
    use crate::resolution::vocabulary::StepResultRole;
    let RefEntry::Ref(entry) = object(what)?.entry else {
        return None;
    };
    let ResolvedRef::StepResult(result) = *entry.r#ref else {
        return None;
    };
    (result.role == StepResultRole::Objects).then_some(result.step)
}

/// CR 608.2c, 701.20a: the inspection variable of the step the account
/// resolved `what` to, when that step's objects are the cards it inspected,
/// and those cards' owner.
pub(crate) fn inspection(what: &ast::ObjectRef) -> Option<(u32, mtg_contracts::kir::PlayerExpr)> {
    inspected_entry(what).map(|(var, owner, _)| (var, owner))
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
    use crate::resolution::vocabulary::StepResultRole;
    let RefEntry::Ref(entry) = object(what)?.entry else {
        return None;
    };
    let ResolvedRef::StepResult(result) = *entry.r#ref else {
        return None;
    };
    if !matches!(
        result.role,
        StepResultRole::Objects | StepResultRole::Selection
    ) {
        return None;
    }
    BLOCK.with(|block| {
        block
            .borrow()
            .as_ref()
            .and_then(|table| table.inspected.get(&result.step).cloned())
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
        let mut slots = table.selections.iter().filter(|(_, id)| *id == selection);
        let (&slot, _) = slots.next()?;
        slots.next().is_none().then_some(slot)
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
pub(crate) fn selection<'a>(node: &ast::AbilityNode<'a>) -> Option<&'a str> {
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
