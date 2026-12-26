//! CR 608.2h, 603.7e, 702.51c: the last-known facts of departed permanents
//! that something still names, in one ledger.

use super::{
    RulesTxn,
    combat::{Attacker, DamageRecipient},
    events::ObjectBefore,
    frame::Frame,
    state::{AttachmentHost, ObjectId, PaidPermanent, RulesTables},
    triggers::{self, AttackDestination, DeclaredAttacker, TriggerEventWitness},
};
use crate::query::Attacked;
use std::collections::BTreeSet;

/// The event of every trigger that hasn't finished resolving.
fn live_witnesses(rules: &RulesTables) -> impl Iterator<Item = &TriggerEventWitness> {
    let entries = rules.stack.iter().chain(rules.detached.values());
    rules
        .pending_triggers
        .iter()
        .map(|trigger| &trigger.witness)
        .chain(entries.filter_map(|entry| entry.trigger_witness()))
        .chain(
            rules
                .resolution_triggers
                .values()
                .flatten()
                .filter_map(|row| row.live_witness()),
        )
}

/// CR 608.2h, 707.10: a declaration still readable by its spell or
/// ability, or by a trigger that might copy the spell.
pub(super) fn declarations(rules: &RulesTables) -> impl Iterator<Item = &super::cast::Declaration> {
    let entries = rules.stack.iter().chain(rules.detached.values());
    entries
        .map(|entry| &entry.declaration)
        .chain(live_witnesses(rules).filter_map(|witness| match witness {
            TriggerEventWitness::SpellCast { cast } => {
                Some(&cast.announcement.as_ref()?.declaration)
            }
            _ => None,
        }))
}

fn payments(rules: &RulesTables) -> impl Iterator<Item = ObjectId> {
    declarations(rules).flat_map(super::cast::Declaration::paid_permanents)
}

impl super::cast::Declaration {
    /// The battlefield incarnations a resolution can still measure.
    pub(super) fn paid_permanents(&self) -> impl Iterator<Item = ObjectId> + '_ {
        self.convoked_by
            .iter()
            .map(|row| row.object)
            .chain(self.paid.iter().filter_map(|row| row.stayed()))
    }
}

/// CR 508.6, 608.2h: the creatures of each attack declaration an unresolved
/// trigger may still read.
fn declared_attackers(rules: &RulesTables) -> impl Iterator<Item = ObjectId> {
    live_witnesses(rules)
        .filter_map(|witness| match witness {
            TriggerEventWitness::AttackDeclared { attackers, .. } => Some(attackers),
            _ => None,
        })
        .flatten()
        .map(|row| row.attacker.object)
}

/// CR 608.2h, 113.7a: whether something on the stack comes from a permanent
/// attached to `object`, now or as that source last was.
fn is_host(rules: &RulesTables, object: ObjectId) -> bool {
    (rules.stack.iter().chain(rules.detached.values())).any(|entry| {
        let Ok(source) = entry.source_id() else {
            return false;
        };
        let now = (rules.objects.get(&source.card)).filter(|row| row.id == source);
        let host = match (now, &entry.source_facts) {
            (Some(row), _) if row.present_on_battlefield() => row.attached_to,
            (_, Some(last)) => last.attached_to,
            _ => None,
        };
        host.and_then(AttachmentHost::object) == Some(object)
    })
}

/// CR 702.26b: the source's host and permanents used for payment
/// remain measurable even when phased out.
pub(super) fn reads_phased(rules: &RulesTables, object: ObjectId) -> bool {
    is_host(rules, object) || payments(rules).any(|id| id == object)
}

/// CR 608.2b: whether `object` is one of several targets chosen together,
/// which may be compared with each other once it has left.
pub(super) fn is_joint_target(rules: &RulesTables, object: ObjectId) -> bool {
    let groups = rules.stack.iter().flat_map(|entry| entry.targets.groups());
    (groups.filter(|group| group.len() > 1).flatten())
        .any(|pick| pick.target.object() == Some(object))
}

/// Whether pooled trigger mana, a payment, a joint target, a declaration, a named
/// step of an unfinished resolution, a created trigger or something from a
/// permanent attached to it still names `object`.
pub(super) fn is_named(rules: &RulesTables, object: ObjectId) -> bool {
    triggers::pools_mana_from(rules, object)
        || reads_phased(rules, object)
        || is_joint_target(rules, object)
        || declared_attackers(rules).any(|attacker| attacker == object)
        || (rules.frames.iter().chain([&rules.frame]))
            .any(|frame| matches!(frame, Frame::Resolve { frame } if frame.keeps(object)))
        || (rules.resolution_triggers.values().flatten())
            .any(|row| row.taken().iter().any(|taken| taken.names(object)))
}

/// CR 506.4, 608.2h: whom a declared creature is attacking: its live combat
/// row, or once it has left the battlefield, that row as it left. A
/// creature removed from combat attacks nothing.
pub(super) fn attacked_now(txn: &RulesTxn, row: &DeclaredAttacker) -> Attacked {
    let attacker = row.attacker.object;
    if txn.current(attacker).is_ok() {
        let combat = &txn.state.rules.combat;
        return (combat.iter().find(|row| row.attacker == attacker))
            .map_or(Attacked::Nothing, Attacker::attacked);
    }
    match departed(txn, attacker).and_then(|facts| facts.attacked) {
        Some(DamageRecipient::Player { player }) => Attacked::Player(player),
        // CR 506.4: a planeswalker whose controller changes leaves combat,
        // so the declared one's controller is as declared.
        Some(DamageRecipient::Permanent { object }) => match row.defender {
            AttackDestination::Planeswalker {
                object: declared,
                controller,
            } if declared == object => Attacked::Planeswalker(controller),
            _ => Attacked::Nothing,
        },
        None => Attacked::Nothing,
    }
}

/// Keeps one row for each departed object; the last write wins.
pub(super) fn remember(rules: &mut RulesTables, fact: ObjectBefore) {
    let ledger = &mut rules.departed_facts;
    match ledger.binary_search_by_key(&fact.object, |kept| kept.object) {
        Ok(at) => ledger[at] = fact,
        Err(at) => ledger.insert(at, fact),
    }
}

/// CR 106.4: emptied mana takes its delayed triggers with it; rows nothing
/// names any more go at the same time.
pub(super) fn forget_unnamed(rules: &mut RulesTables) {
    let mut ledger = std::mem::take(&mut rules.departed_facts);
    ledger.retain(|fact| is_named(rules, fact.object));
    rules.departed_facts = ledger;
}

/// CR 702.26c, 734.1: a permanent that phased in, or whose departure was
/// undone, left nothing to remember.
pub(super) fn forget_undone(rules: &mut RulesTables, object: ObjectId) {
    rules.departed_facts.retain(|fact| fact.object != object);
}

/// The facts of `object` as it left the battlefield, while something names it.
pub(super) fn departed(txn: &RulesTxn, object: ObjectId) -> Option<&ObjectBefore> {
    let ledger = &txn.state.rules.departed_facts;
    let at = ledger
        .binary_search_by_key(&object, |fact| fact.object)
        .ok()?;
    Some(&ledger[at])
}

/// CR 608.2h, 702.26b: the permanent `object` as it is, or as it last was once
/// it left or phased out; `None` if nothing kept it.
pub(super) fn known(txn: &RulesTxn, object: ObjectId) -> Option<ObjectBefore> {
    (txn.current_source_facts(object).ok()).or_else(|| departed(txn, object).cloned())
}

/// Every listed creature is on the battlefield or has its last-known row.
pub(super) fn validate_named_facts(txn: &RulesTxn) -> Result<(), String> {
    let rules = &txn.state.rules;
    let unknown = |object| txn.current(object).is_err() && departed(txn, object).is_none();
    if payments(rules).any(|id| {
        !txn.current(id).is_ok_and(|o| o.present_on_battlefield()) && departed(txn, id).is_none()
    }) {
        return Err("a paid permanent has no facts".into());
    }
    if declared_attackers(rules).any(unknown) {
        return Err("a declared attacker has no facts".into());
    }
    Ok(())
}

/// CR 601.2h: distinct permanents, each with the handle every seat knew it
/// by.
pub(super) fn validate_paid(txn: &RulesTxn, rows: &[PaidPermanent]) -> Result<(), String> {
    let mut seen = BTreeSet::new();
    for row in rows {
        if !seen.insert(row.object) || row.handles.iter().any(Option::is_none) {
            return Err("invalid paid permanent".into());
        }
        txn.check_issued_object_handles(row.object, &row.handles)
            .map_err(|_| "invalid paid permanent handle")?;
    }
    Ok(())
}
