//! CR 608.2h, 603.7e, 702.51c: the last-known facts of departed permanents
//! that something still names, in one ledger.

use super::{
    RulesTxn,
    events::ObjectBefore,
    state::{ObjectId, PaidPermanent, RulesTables},
    triggers::{self, TriggerEventWitness},
};
use std::collections::BTreeSet;

/// CR 707.10: the creatures that convoked each spell something can still
/// read: a spell that hasn't finished resolving, or one an unresolved
/// trigger may copy.
fn convoked_lists(rules: &RulesTables) -> impl Iterator<Item = &[PaidPermanent]> {
    let entries = || rules.stack.iter().chain(rules.detached.values());
    let witnesses = rules
        .pending_triggers
        .iter()
        .map(|trigger| &trigger.witness)
        .chain(entries().filter_map(|entry| entry.trigger_witness()))
        .chain(
            rules
                .resolution_triggers
                .values()
                .flatten()
                .filter_map(|row| row.live_witness()),
        );
    entries()
        .map(|entry| entry.convoked_by.as_slice())
        .chain(witnesses.filter_map(|witness| match witness {
            TriggerEventWitness::SpellCast { cast } => {
                Some(cast.announcement.as_ref()?.convoked_by.as_slice())
            }
            _ => None,
        }))
}

/// Whether pooled trigger mana or a convoked spell still names `object`.
pub(super) fn is_named(rules: &RulesTables, object: ObjectId) -> bool {
    triggers::pools_mana_from(rules, object)
        || convoked_lists(rules)
            .flatten()
            .any(|row| row.object == object)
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

/// The facts of `object` as it left the battlefield, while something names it.
pub(super) fn departed(txn: &RulesTxn, object: ObjectId) -> Option<&ObjectBefore> {
    let ledger = &txn.state.rules.departed_facts;
    let at = ledger
        .binary_search_by_key(&object, |fact| fact.object)
        .ok()?;
    Some(&ledger[at])
}

/// Every listed creature is on the battlefield or has its last-known row.
pub(super) fn validate_convoked_facts(txn: &RulesTxn) -> Result<(), String> {
    if convoked_lists(&txn.state.rules)
        .flatten()
        .any(|row| txn.current(row.object).is_err() && departed(txn, row.object).is_none())
    {
        return Err("a convoking creature has no facts".into());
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
