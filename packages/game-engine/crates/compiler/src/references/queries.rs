//! Read-only lookups of resolved object, player, amount, filter, and exclusion answers.

use super::tracking::{selection_of, step_path};
use super::{BLOCK, Node, Owned, Owner, Resolved, in_quoted, lookup, selection, typed_node};
use crate::ast;
use crate::resolution::vocabulary::{Past, RefEntry, ResolvedRef};
use mtg_contracts::kir::{Past as Paid, Ref};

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
pub(crate) fn step_result(node: &ast::ObjectRef) -> Option<Past> {
    let RefEntry::Ref(entry) = object(node)?.entry else {
        return None;
    };
    match *entry.r#ref {
        ResolvedRef::Past(past) if past.own() => Some(past),
        _ => None,
    }
}

/// CR 608.2c: whether `sentence` mentions an object the account resolves to
/// what the earlier step `step` acted on.
pub(crate) fn names_objects_of(sentence: &ast::Sentence, step: &ast::Effect) -> bool {
    let Some(path) = step_path(step) else {
        return false;
    };
    names(sentence, |named| {
        (named.past().and_then(Past::objects))
            .and_then(|at| at.strip_prefix(path.as_str()))
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
    })
}

/// CR 608.2c: whether `sentence` names a result of a step `of` accepts.
pub(crate) fn names_result(sentence: &ast::Sentence, of: impl Fn(&str) -> bool) -> bool {
    names(sentence, |named| {
        (named.past()).is_some_and(|past| past.own() && past.path().is_some_and(&of))
    })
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
/// source: "this <noun>" whose noun the account matched to the
/// face (`compose/block_account.rs`, `source_nouns`), or the card's name; a
/// created trigger's source is its creator's (CR 603.7d, 603.12).
/// Inside a quoted ability ([`super::quoted`]) its source is the holder, scoped to
/// the grant (CR 113.7, 113.10), and the unscoped card's name is the grantor
/// instead. A node the table does not hold and any other referent are not.
pub(crate) fn names_source(node: &ast::ObjectRef) -> bool {
    let quoted = in_quoted();
    object(node).is_some_and(|resolved| {
        matches!(&resolved.entry, RefEntry::Ref(entry)
            if (entry.scope.is_some() || !quoted)
                && matches!(*entry.r#ref, ResolvedRef::Source(_)))
    })
}

/// CR 601.2h, 602.2b: the payment whose objects the account names by this
/// object node.
pub(crate) fn paid_as(node: &ast::ObjectRef) -> Option<Paid> {
    let resolved = object(node)?;
    BLOCK.with(|block| block.borrow().as_ref()?.payment(&resolved))
}

/// The payment of the cost term at the archive path `at`.
pub(crate) fn payment_at(at: &str) -> Option<Paid> {
    BLOCK.with(|block| block.borrow().as_ref()?.paid_at(at))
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
                // CR 608.2h: the mana spent on the spell is read from its cast,
                // which the trigger's event recorded.
                if !node.path.starts_with("/effects/") || table.measures_spent_mana(&node.path) {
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
                            == Some(mtg_contracts::kir::EventObjectRole::Subject)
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

/// Whether an amount of the block lowering now is the mana spent to cast its
/// own source.
pub(crate) fn measures_own_cast() -> bool {
    BLOCK.with(|block| {
        block.borrow().as_ref().is_some_and(|table| {
            table.nodes.values().any(|node| {
                table.measures_spent_mana(&node.path)
                    && matches!(&node.answer, Some(Resolved { entry: RefEntry::Ref(entry) })
                        if matches!(entry.r#ref.as_ref(), ResolvedRef::Source(_)))
            })
        })
    })
}

/// CR 400.7d, 601.2h: whether the event whose object `node` names was that
/// spell's cast or that permanent's entry.
pub(crate) fn event_was_cast(node: &ast::ObjectRef) -> bool {
    let Some(Resolved {
        entry: RefEntry::Ref(row),
    }) = object(node)
    else {
        return false;
    };
    BLOCK.with(|block| {
        block.borrow().as_ref().is_some_and(|table| {
            let around = (table.casts.iter()).filter(|(at, _)| row.path.starts_with(at.as_str()));
            (around.max_by_key(|(at, _)| at.len())).is_some_and(|(_, cast)| *cast)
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

/// "Its power" in "toughness greater than its power": the thing the
/// enclosing description describes.
pub(crate) fn describes(node: &ast::ObjectRef) -> bool {
    object(node).is_some_and(|resolved| {
        matches!(&resolved.entry, RefEntry::Ref(entry)
            if matches!(*entry.r#ref, ResolvedRef::Described))
    })
}

/// The whole group described at `at` that an instruction acts on.
pub(crate) fn acted_group(at: &str) -> Option<ast::ObjectFilter> {
    if !(at.ends_with("/on") || at.ends_with("/what")) {
        return None;
    }
    BLOCK.with(|block| {
        let block = block.borrow();
        (block.as_ref()?.nodes.values()).find_map(|held| match &held.node {
            Owned::Object(ast::ObjectRef::Each(each)) if held.path == at => {
                Some((*each.filter).clone())
            }
            Owned::Object(ast::ObjectRef::All(all)) if held.path == at => {
                Some((*all.filter).clone())
            }
            _ => None,
        })
    })
}

/// The block path of an object node of the block lowering now.
pub(crate) fn path(node: &ast::ObjectRef) -> Option<String> {
    BLOCK.with(|block| {
        let block = block.borrow();
        Some(block.as_ref()?.held(Node::Object(node))?.path.clone())
    })
}

/// CR 115.4: the account determines the identity excluded by "other".
pub(crate) fn other_damage_recipient(node: &ast::ObjectRef) -> Option<Ref> {
    BLOCK.with(|block| {
        let table = block.borrow();
        let table = table.as_ref()?;
        let held = table.held(Node::Object(node))?;
        let RefEntry::Ref(entry) = &held.other.as_ref()?.entry else {
            return None;
        };
        let object = match entry.r#ref.as_ref() {
            ResolvedRef::Source(_) => Ref::Source,
            ResolvedRef::AttachedTo(_) => Ref::AttachedTo,
            _ => return None,
        };
        table.excluded(&held.path);
        Some(object)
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
        table.selections.get(&(in_quoted(), slot)).cloned()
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

/// CR 107.3a: whether the account reads this X as the announced one.
pub(crate) fn announced_x(node: &ast::Amount) -> bool {
    matches!(amount(node).map(|found| found.entry), Some(RefEntry::Ref(row))
        if matches!(*row.r#ref, ResolvedRef::AnnouncedX(_)))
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

/// The account's answer for an implicit comparison, including in copied filters.
pub(crate) fn compared(node: &ast::ObjectFilter, index: usize) -> Option<ResolvedRef> {
    BLOCK.with(|block| {
        let block = block.borrow();
        let table = block.as_ref()?;
        let path = &table.held(Node::Filter(node))?.path;
        table
            .comparisons
            .get(&format!("{path}/compared/{index}"))
            .cloned()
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

/// CR 602.2b, 608.2h: the payment that removed `counter`s, for "each counter
/// removed this way" in the ability lowering now.
pub(crate) fn removed_as_cost(counter: &ast::ObjectRelationCountersPutCounter) -> Option<Paid> {
    let quoted = in_quoted();
    BLOCK.with(|block| {
        let block = block.borrow();
        let table = block.as_ref()?;
        // The paid amount is aggregate. A second removal cannot be
        // partitioned by kind, even when only one kind was requested.
        let mut own = table
            .removals
            .iter()
            .filter(|(at, _)| at.starts_with("/costs/") != quoted);
        let (at, kind) = own.next().filter(|_| own.next().is_none())?;
        if !matches!(counter, ast::ObjectRelationCountersPutCounter::Any) && kind != counter {
            return None;
        }
        table.paid_at(at)
    })
}

/// CR 601.2h, 608.2h: a filter's "sacrificed this way" names what the
/// block's cost took.
pub(crate) fn paid(node: &ast::ObjectFilter) -> Option<Paid> {
    BLOCK.with(|block| {
        let block = block.borrow();
        let table = block.as_ref()?;
        table.payment(table.held(Node::Filter(node))?.this_way.as_ref()?)
    })
}

/// CR 608.2c: the choice whose objects a filter's "chosen this way" names.
pub(crate) fn chosen_this_way(node: &ast::ObjectFilter) -> Option<Past> {
    BLOCK.with(|block| {
        let block = block.borrow();
        let held = block.as_ref()?.held(Node::Filter(node))?;
        let RefEntry::Ref(entry) = &held.this_way.as_ref()?.entry else {
            return None;
        };
        let event = match node.relation.as_deref()? {
            ast::ObjectRelation::EventResult(result) => result.event,
            _ => return None,
        };
        (entry.r#ref.past().cloned())
            .filter(|_| event == ast::ObjectRelationEventResultEvent::Choose)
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
