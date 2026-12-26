//! Layer-6 all-ability removal dependency ordering (CR 613.6, 613.8), printed-ability loss, and static existence.

use super::{HeldStatic, StaticAt, StaticKey};
use crate::engine::{CardId, Object, ObjectId, ResolvedChange, RulesTxn};
use mtg_contracts::kir::{Change, Lasting, Layer, Open, Scope};

/// A static all-ability removal that exists after layer-6 ordering.
#[derive(Clone, Copy)]
pub(in crate::engine) struct Removal<'a> {
    held: HeldStatic<'a>,
    affects: &'a Scope,
    first: Layer,
}

pub(in crate::engine) fn first_layer(changes: &[Change]) -> Option<Layer> {
    changes.iter().map(Change::layer).min()
}

pub(super) fn removal_applies(
    txn: &RulesTxn,
    r: &Removal<'_>,
    target: &Object,
) -> Result<bool, String> {
    if !target.present_on_battlefield() {
        return Ok(false);
    }
    Ok(match r.first {
        // KIR admits a control change only as a static's sole change.
        Layer::Control => return Err("layer-2 ability removal".into()),
        Layer::Type => txn.type_layer(target.id)?.applied.contains(&r.held.key),
        first => txn.scope_reaches(r.affects, r.held.maker, target, first, None)?,
    })
}
pub(super) fn alive_removals<'a>(
    txn: &'a RulesTxn,
    sources: Option<&'a [CardId]>,
) -> Result<Vec<Removal<'a>>, String> {
    if !txn.ability_removers(sources) {
        return Ok(vec![]);
    }
    let setters = txn.land_type_setters(sources);
    let mut alive = vec![];
    let mut pending = vec![];
    // No given static ability removes abilities (`kir::given`).
    for held in txn.own_statics(sources, false) {
        let Some(Lasting {
            hold: Open { scope: affects, .. },
            changes,
        }) = held.lasting()
        else {
            continue;
        };
        if !changes
            .iter()
            .any(|c| matches!(c, Change::RemoveAllAbilities))
        {
            continue;
        }
        let first = first_layer(changes).ok_or("empty continuous static")?;
        let removal = Removal {
            held,
            affects,
            first,
        };
        let Some(source) = held.maker.id().filter(|_| first != Layer::Type) else {
            // Its existence and recipients are fixed in layer 4; nothing
            // takes an emblem's.
            alive.push(removal);
            continue;
        };
        if !setters || txn.keeps_rules_text(source)? {
            if first < Layer::Ability {
                alive.push(removal);
            } else if !txn.resolved_removal(source) {
                // CR 613.6, 613.8a: a resolved removal on its source
                // applies first and ends a removal that starts in layer 6.
                pending.push(removal);
            }
        }
    }
    pending.sort_by_key(|r| (r.held.time, r.held.maker.rank()));
    let strips = |a: &Removal<'_>, b: &Removal<'_>| match b.held.maker.object() {
        Some(source) => txn.removal_applies(a, source),
        None => Ok(false),
    };
    loop {
        let mut kept = vec![];
        for p in pending {
            let mut killed = false;
            for a in &alive {
                if a.held.key != p.held.key && strips(a, &p)? {
                    killed = true;
                    break;
                }
            }
            if !killed {
                kept.push(p);
            }
        }
        pending = kept;
        if pending.is_empty() {
            return Ok(alive);
        }
        let mut pick = None;
        'candidates: for i in 0..pending.len() {
            for (j, q) in pending.iter().enumerate() {
                if j != i && strips(q, &pending[i])? {
                    continue 'candidates;
                }
            }
            pick = Some(i);
            break;
        }
        // CR 613.8b: a loop applies in timestamp order (APNAP, then
        // object-table order, for ties).
        alive.push(pending.remove(pick.unwrap_or(0)));
    }
}
pub(super) fn removals_on<'a>(
    txn: &'a RulesTxn,
    alive: &[Removal<'a>],
    object: ObjectId,
) -> Result<Vec<(u64, StaticKey)>, String> {
    let Ok(target) = txn.current(object) else {
        return Ok(vec![]);
    };
    let mut out = vec![];
    for r in alive {
        if txn.removal_applies(r, target)? {
            out.push((r.held.time, r.held.key));
        }
    }
    Ok(out)
}
pub(super) fn printed_abilities_lost(txn: &RulesTxn, object: ObjectId) -> Result<bool, String> {
    txn.printed_abilities_lost_with_sources(object, None)
}
pub(super) fn printed_abilities_lost_with_sources(
    txn: &RulesTxn,
    object: ObjectId,
    sources: Option<&[CardId]>,
) -> Result<bool, String> {
    if !txn
        .current(object)
        .is_ok_and(|o| o.present_on_battlefield())
    {
        return Ok(false);
    }
    // CR 305.7: rules text is gone only while an effect sets a land type.
    if txn.resolved_removal(object)
        || (txn.land_type_setters(sources) && txn.type_layer(object)?.rules_text_removed)
    {
        return Ok(true);
    }
    let alive = txn.alive_removals(sources)?;
    Ok(!txn.removals_on(&alive, object)?.is_empty())
}
pub(super) fn intrinsic_mana_lost(txn: &RulesTxn, object: ObjectId) -> Result<bool, String> {
    if txn.resolved_removal(object) {
        return Ok(true);
    }
    let alive = txn.alive_removals(None)?;
    Ok(!txn.removals_on(&alive, object)?.is_empty())
}
pub(super) fn resolved_removal(txn: &RulesTxn, object: ObjectId) -> bool {
    txn.resolved_changes(object)
        .any(|(_, change)| matches!(change, ResolvedChange::RemoveAllAbilities))
}

pub(super) fn static_exists(
    txn: &RulesTxn,
    held: &HeldStatic<'_>,
    first: Option<Layer>,
    alive: &[Removal<'_>],
    setters: bool,
) -> Result<bool, String> {
    // The list of given abilities holds only those that exist, and nothing
    // takes an emblem's.
    let (Some(source), StaticAt::Printed { .. }) = (held.maker.object(), held.key.at) else {
        return Ok(true);
    };
    match first {
        // Decided with its recipients in layer 4.
        Some(Layer::Type) => return Ok(true),
        // CR 613.6: it starts in layer 2, before any layer-4 rules-text
        // loss or layer-6 removal of its source.
        Some(Layer::Control) => return Ok(true),
        _ => {}
    }
    if setters && !txn.keeps_rules_text(source.id)? {
        return Ok(false);
    }
    // CR 613.6: a removal ends a static whose effect starts in layer 6
    // or later; one that started earlier continues.
    if first.is_none_or(|layer| layer >= Layer::Ability) && txn.resolved_removal(source.id) {
        return Ok(false);
    }
    match first {
        Some(layer) if layer < Layer::Ability => Ok(true),
        Some(Layer::Ability) => {
            if alive.iter().any(|r| r.held.key == held.key) {
                return Ok(true);
            }
            for r in alive {
                if r.held.key != held.key && txn.removal_applies(r, source)? {
                    return Ok(false);
                }
            }
            Ok(true)
        }
        _ => {
            for r in alive {
                if txn.removal_applies(r, source)? {
                    return Ok(false);
                }
            }
            Ok(true)
        }
    }
}
