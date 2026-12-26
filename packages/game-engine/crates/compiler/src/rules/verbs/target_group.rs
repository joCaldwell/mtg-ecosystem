//! Counted target occurrences: "two target creatures", "up to three target
//! cards from your graveyard" (CR 115.1d, 115.3, 601.2c, 608.2b).
//!
//! One printed occurrence announces one target group: its number of distinct
//! picks, and one domain and filter. A simultaneous action uses the set of
//! legal picks. A step reading its own pick instead gets one leaf per pick.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
//!
//! Child modules:
//! - `counted`: any number of targets, divided or not, and acting on a whole group.
//! - `per_player`: one target for each player.

mod counted;
mod per_player;

pub(super) use counted::lower;
pub(super) use per_player::{declare_each, per_player};

use super::*;

/// The objects `step` names itself, without those of the instructions and
/// abilities it holds.
pub(super) fn own_objects(step: &ast::Effect) -> Vec<&ast::ObjectRef> {
    let mut objects = vec![];
    step.visit_operands(|path, node| {
        if let ast::AbilityNode::Object(object) = node
            && !path.contains("/steps/")
            && !path.contains("/abilit")
        {
            objects.push(object);
        }
    });
    objects
}

/// The one occurrence of `step` that announces other than one target.
pub(super) fn announced(step: &ast::Effect) -> Option<&ast::ObjectRef> {
    let mut groups = own_objects(step).into_iter().filter(|object| {
        printed_count(object)
            .is_some_and(|(count, ..)| !matches!(count, ast::Amount::Fixed(one) if one.value == 1))
    });
    groups.next().filter(|_| groups.next().is_none())
}

/// An operand's printed target count, its "up to" and its selection
/// identity. CR 115.4: "N targets" announces N any-target occurrences.
pub(super) fn printed_count(
    field: &ast::ObjectRef,
) -> Option<(&ast::Amount, Option<bool>, &Option<String>)> {
    match field {
        ast::ObjectRef::Target(target) => {
            Some((&*target.count, target.up_to, &target.selection_id))
        }
        ast::ObjectRef::AnyTarget(target) => {
            Some((target.count.as_deref()?, target.up_to, &target.selection_id))
        }
        _ => None,
    }
}

/// CR 601.2d: the total a "divided as you choose" damage step or a counter
/// distribution divides.
pub(super) fn divided_total(step: &ast::Effect) -> Option<&ast::Amount> {
    match step {
        ast::Effect::Damage(damage) if matches!(&*damage.to, ast::DamageTarget::Divided(to) if to.evenly.is_none()) => {
            Some(&damage.amount)
        }
        ast::Effect::DistributeCounters(d)
            if plain_distribution(d) && matches!(&*d.among, ast::ObjectRef::Target(_)) =>
        {
            Some(&d.count)
        }
        _ => None,
    }
}

/// CR 601.2d: "distribute N counters among ... target ..." with none of
/// the optional, chooser, starting, per-count or duration riders.
pub(crate) fn plain_distribution(d: &ast::EffectDistributeCounters) -> bool {
    d.optional.is_none() && unqualified_distribution(d)
}

/// A distribution with no riders beyond a printed "you may" (CR 608.2d).
pub(crate) fn unqualified_distribution(d: &ast::EffectDistributeCounters) -> bool {
    d.decided_by.is_none()
        && d.starting_with.is_none()
        && d.for_each.is_none()
        && d.for_each_beyond.is_none()
        && d.for_each_vote.is_none()
        && d.duration.is_none()
}

/// CR 601.2b-c: the number of any targets a declaration announces from what
/// was paid ("any target, then another target for each time this spell was
/// kicked"), one being printed.
pub(super) fn paid_count(object: &ast::ObjectRef) -> Option<&ast::Amount> {
    match printed_count(object)? {
        (count @ ast::Amount::Plus(_), None, _)
            if matches!(object, ast::ObjectRef::AnyTarget(_)) =>
        {
            Some(count)
        }
        _ => None,
    }
}
