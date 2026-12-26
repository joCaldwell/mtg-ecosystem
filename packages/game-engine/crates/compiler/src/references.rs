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
//!
//! - `copy`: copy-on-rewrite node registration (`Operands`, `Copied`, `register_where`).
//! - `queries`: read-only lookups of resolved object, player, amount, filter, and exclusion answers.
//! - `tracking`: lowering-time tracking of lowered steps, payment X, inspections, and target slots.

mod copy;
mod queries;
mod shown;
mod tracking;

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::marker::PhantomData;
use std::rc::Rc;

use crate::ast;
use ast::ZoneRefOwner as Owner;

use crate::resolution::vocabulary::{Past, RefEntry, ResolvedRef};

pub(crate) use copy::{Copied, copied, copied_sentences};
pub(crate) use queries::{
    acted_group, amount, announced_x, chosen_this_way, compared, describes, distinct_target,
    effects_read_cast_source, event_was_cast, filter_control, library_owner, measures_own_cast,
    names_attached_host, names_objects_of, names_result, names_source, names_target_of, object,
    other, other_damage_recipient, paid, paid_as, path, payment_at, player, player_path,
    possessive, recipient, removed_as_cost, step_result, unread_exclusion, zone_owner,
};
pub(crate) use shown::{
    Shown, lowered_again, picked_from, picks, rest_of, revealed_this_way, shown, shown_as,
    shown_hand, shown_past, shown_rest, shows,
};
pub(crate) use tracking::{
    each_player_performs, enclosed, instruction_enclosing, instruction_of, is_payment, lowered,
    lowered_at, lowered_steps, name_event_spell, objects_step, own_program, payment,
    payment_binds_x, performed_reflexive, printed_x, reflexive_event, selection_of, shared_number,
    shares_subject, shifted, slot_of_selection, step_path, target_player,
};

/// The account's entry for one node.
#[derive(Clone, Debug)]
pub(crate) struct Resolved {
    pub entry: RefEntry,
}

impl Resolved {
    /// What this mention names of an earlier step.
    pub(crate) fn past(&self) -> Option<&Past> {
        match &self.entry {
            RefEntry::Ref(row) => row.r#ref.past(),
            _ => None,
        }
    }

    /// Whether this mention denotes the lexical member introduced at `path`.
    pub(crate) fn names_member(&self, path: &str) -> bool {
        matches!(&self.entry, RefEntry::Ref(row)
            if matches!(&*row.r#ref, ResolvedRef::BoundVar(bound) if bound.id == path))
    }

    /// Whether this mention denotes what the instruction's phrase at `path`
    /// selected.
    pub(crate) fn names_selection(&self, path: &str) -> bool {
        matches!(&self.entry, RefEntry::Ref(row)
            if matches!(&*row.r#ref, ResolvedRef::Past(Past::Picked(at)) if at == path))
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
    /// What a filter's "sacrificed this way" or "chosen this way" names, when
    /// the account resolved it.
    this_way: Option<Resolved>,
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
    /// ([`Past`]) name.
    nodes: HashMap<Address, Held>,
    /// CR 608.2h: comparisons with no printed object, by comparison path.
    comparisons: HashMap<String, ResolvedRef>,
    /// The selection id of each of the account's block-local target slots
    /// (CR 115.1, 601.2c), read from the target mention it resolved. A
    /// quoted ability numbers its own (CR 113.10).
    selections: HashMap<(bool, i64), String>,
    /// The printed player each selection that announces one names.
    target_players: HashMap<String, ast::PlayerRef>,
    /// The program instruction each step path lowered to, as the block
    /// lowers (CR 608.2c: the objects that instruction affected).
    lowered: HashMap<String, usize>,
    /// Printed positions of the subjects of coordinated changes. The
    /// archive gives an elided subject the original's position.
    subjects: HashMap<String, usize>,
    /// The cards each step showed or picked, by where the text names them
    /// (CR 701.20a, 701.20e): a later "it" or "that card" reads them.
    shown: HashMap<String, Shown>,
    /// CR 701.20a: each description of cards revealed this way and its producer.
    revealed_by: HashMap<String, String>,
    /// CR 603.12: each "When you do" step (an archive path) that reads the
    /// action of the one-step sentence before it, and that action's step
    /// path ([`performed_reflexive`]).
    performed: HashMap<String, String>,
    /// CR 608.2c: each printed "other" that excludes an object besides the
    /// source, by the path of the noun it qualifies, and whether a lowerer
    /// has read what that is ([`unread_exclusion`]).
    exclusions: RefCell<HashMap<String, bool>>,
    /// CR 107.3: what fixes the X of each optional payment (an archive path)
    /// the next sentence reads ([`payment_binds_x`]).
    payment_x: HashMap<String, PrintedX<HeldAmount>>,
    /// CR 118.10: each cost that takes chosen objects, by its path in the
    /// archive, in printed order ([`paid_at`]).
    chosen_costs: Vec<String>,
    /// CR 122.1: each cost that removes counters, and which.
    removals: Vec<(String, ast::ObjectRelationCountersPutCounter)>,
    /// CR 118.12: the sacrifices and exiles that are costs ([`payment`]).
    payments: HashSet<String>,
    /// CR 601.2h: where each trigger on a spell's cast or a permanent's entry
    /// is, whose own words can read the mana spent on it.
    casts: Vec<(String, bool)>,
    /// CR 707.10: the operand of each "copy [spell]" step, by archive path.
    copied: HashSet<String>,
    /// The original users of a printed definition, before prefixes are
    /// copied or control steps are peeled. Placements live in `lowered`.
    number_uses: HashMap<String, HashSet<String>>,
}

/// CR 107.3: what a payment prints about its X, or about how often it is
/// paid.
#[derive(Clone)]
pub(crate) enum PrintedX<A> {
    /// CR 107.3f: the payer chooses it, up to any printed maximum.
    Chosen(Option<A>),
    /// CR 107.3c: the payment's text defines it.
    Is(A),
}

/// A printed maximum or definition the table owns for as long as it lives.
type HeldAmount = Rc<Copied<ast::Amount>>;

impl Table {
    /// CR 601.2h, 602.2b: the payment `resolved` names: an object, or the
    /// number, a term of a cost took. The invocation's own cost, or a
    /// spell's additional cost in an earlier block of the face.
    fn payment(&self, resolved: &Resolved) -> Option<mtg_contracts::kir::Past> {
        let RefEntry::Ref(entry) = &resolved.entry else {
            return None;
        };
        match entry.r#ref.as_ref() {
            ResolvedRef::Past(past) => self.paid_at(past.path()?),
            _ => None,
        }
    }

    /// CR 118.10: the payment of the term at the archive path `at`, or of what
    /// it acts on. A quoted ability has its own costs (CR 113.10); a payment
    /// an instruction asks for is a step.
    fn paid_at(&self, at: &str) -> Option<mtg_contracts::kir::Past> {
        let (ability, term) = at.rsplit_once("/costs/")?;
        let holds = ability.is_empty()
            || ability.ends_with("/ability")
            || (ability.rsplit_once('/')).is_some_and(|(list, _)| list.ends_with("/abilities"));
        if !holds {
            return None;
        }
        let term = term.split('/').next()?;
        let costs = format!("{ability}/costs/");
        let own: Vec<_> = (self.chosen_costs.iter())
            .filter_map(|cost| cost.strip_prefix(&costs))
            .collect();
        Some(mtg_contracts::kir::Past::Cost {
            term: (own.len() > 1)
                .then(|| own.iter().position(|cost| *cost == term))
                .flatten()
                .and_then(|index| u8::try_from(index).ok()),
        })
    }

    /// Whether the object at `path` is the spell of a "mana spent to cast"
    /// amount.
    fn measures_spent_mana(&self, path: &str) -> bool {
        path.strip_suffix("/what").is_some_and(|amount| {
            self.nodes.values().any(|node| {
                node.path == amount
                    && matches!(&node.node, Owned::Amount(ast::Amount::ManaSpent(_)))
            })
        })
    }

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
pub(crate) fn install<'a>(
    ability: &'a ast::Ability,
    refs: &[RefEntry],
    starts: &std::collections::BTreeMap<String, Option<usize>>,
) -> Installed<'a> {
    let by_path: HashMap<&str, &RefEntry> = refs
        .iter()
        .map(|entry| (crate::resolution::entry_path(entry), entry))
        .collect();
    let mut table = Table {
        id: TABLES.with(|tables| {
            tables.set(tables.get() + 1);
            tables.get()
        }),
        subjects: starts
            .iter()
            .filter_map(|(path, start)| Some((path.strip_suffix("/what")?.to_owned(), (*start)?)))
            .collect(),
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
    for entry in refs {
        if let RefEntry::Ref(row) = entry
            && row
                .path
                .rsplit_once('/')
                .is_some_and(|(at, _)| at.ends_with("/compared"))
        {
            table
                .comparisons
                .insert(row.path.clone(), (*row.r#ref).clone());
        }
        if let RefEntry::Ref(row) = entry
            && let Some(filter) = row.path.strip_suffix("/relation")
            && let ResolvedRef::Past(Past::Step(at)) = &*row.r#ref
        {
            table.revealed_by.insert(filter.to_owned(), at.clone());
        }
        if let RefEntry::Ref(row) = entry
            && let ResolvedRef::BoundVar(definition) = &*row.r#ref
            && definition.id.ends_with("/bindings/0")
            && let Some((sentence, tail)) = row.path.rsplit_once("/steps/")
        {
            let step = tail.split('/').next().unwrap_or_default();
            table
                .number_uses
                .entry(definition.id.clone())
                .or_default()
                .insert(format!("{sentence}/steps/{step}"));
        }
    }
    let mut selections = HashMap::new();
    ability.visit_operands(|path, node| {
        if let ast::AbilityNode::Trigger(event) = node
            && let Some(around) = path.strip_suffix("trigger")
        {
            use crate::resolution::printed_events::{enters, of_spell};
            let cast = of_spell(event) || enters(event);
            table.casts.push((around.to_owned(), cast));
        }
        let ast::AbilityNode::Cost(cost) = node else {
            return;
        };
        if crate::compose::costs::takes_chosen(cost) {
            table.chosen_costs.push(path.to_owned());
        }
        if let ast::Cost::RemoveCounters(removal) = cost {
            table
                .removals
                .push((path.to_owned(), (*removal.counter).clone()));
        }
    });
    ability.visit_operands(|path, node| {
        if let Some(id) = selection(&node) {
            selections.insert(path.to_owned(), id.to_owned());
            if let ast::AbilityNode::Player(who) = node {
                table.target_players.insert(id.to_owned(), who.clone());
            }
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
            Node::Object(ast::ObjectRef::AnyTarget(_)) => (None, child("other")),
            Node::Object(ast::ObjectRef::LibraryCards(_)) => (child("of/owner"), None),
            _ => (None, None),
        };
        let this_way = (matches!(node, Node::Filter(_)).then(|| child("relation"))).flatten();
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
                this_way,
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
                this_way: None,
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
            let quoted = crate::resolution::in_quoted(&entry.path);
            table.selections.insert((quoted, target.slot), id.clone());
        }
    }
    let previous = BLOCK.with(|block| block.borrow_mut().replace(table));
    Installed {
        previous,
        tree: PhantomData,
    }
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

/// The selection id a target mention announces.
pub(crate) fn selection<'a>(node: &ast::AbilityNode<'a>) -> Option<&'a str> {
    use ast::{AbilityNode, ObjectRef, PlayerRef};
    match *node {
        AbilityNode::Object(ObjectRef::Target(target)) => target.selection_id.as_deref(),
        AbilityNode::Object(ObjectRef::AnyTarget(target)) => target.selection_id.as_deref(),
        AbilityNode::Player(PlayerRef::TargetPlayer(target)) => target.selection_id.as_deref(),
        AbilityNode::Player(PlayerRef::TargetOpponent(target)) => target.selection_id.as_deref(),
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
