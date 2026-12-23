//! Layer-6 all-ability removal dependency ordering (CR 613.6, 613.8), printed-ability loss, and static existence.

use super::StaticKey;
use crate::engine::{CardId, Object, ObjectId, PlayerId, ResolvedChange, RulesTxn, StaticEffect};
use mtg_contracts::kir::{Change, Lasting, Layer, Open, Scope};

/// A static all-ability removal that exists after layer-6 ordering.
#[derive(Clone, Copy)]
pub(in crate::engine) struct Removal<'a> {
    pub key: StaticKey,
    pub source: &'a Object,
    affects: &'a Scope,
    first: Layer,
    time: u64,
    rank: u8,
}

pub(in crate::engine) fn first_layer(changes: &[Change]) -> Option<Layer> {
    changes.iter().map(Change::layer).min()
}

pub(super) fn apnap_rank(txn: &RulesTxn, player: PlayerId) -> u8 {
    let seats = u8::try_from(txn.state.rules.players.len().max(1)).unwrap_or(u8::MAX);
    let active = txn.state.rules.active.map_or(0, |p| p.0) % seats;
    (player.0 % seats + seats - active) % seats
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
        Layer::Type => txn.type_layer(target.id)?.applied.contains(&r.key),
        Layer::Color => {
            let facts = txn.structural_characteristics(target.id)?;
            txn.static_matches(r.affects, r.source, target, &facts, target.controller)?
        }
        _ => {
            let facts = txn.color_layer(target.id)?;
            txn.static_matches(r.affects, r.source, target, &facts, target.controller)?
        }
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
    for (source, key, effect) in txn.indexed_battlefield_statics(sources) {
        let StaticEffect::Continuous(Lasting {
            hold: Open { scope: affects, .. },
            changes,
        }) = effect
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
            key,
            source,
            affects,
            first,
            time: source.keyword_timestamp.unwrap_or(0),
            rank: source.keyword_rank,
        };
        if first == Layer::Type {
            // Its existence and recipients are fixed in layer 4.
            alive.push(removal);
        } else if !setters || txn.keeps_rules_text(source.id)? {
            if first < Layer::Ability {
                alive.push(removal);
            } else if !txn.resolved_removal(source.id) {
                // CR 613.6, 613.8a: a resolved removal on its source
                // applies first and ends a removal that starts in layer 6.
                pending.push(removal);
            }
        }
    }
    pending.sort_by_key(|r| (r.time, r.rank));
    loop {
        let mut kept = vec![];
        for p in pending {
            let mut killed = false;
            for a in &alive {
                if a.key != p.key && txn.removal_applies(a, p.source)? {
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
                if j != i && txn.removal_applies(q, pending[i].source)? {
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
            out.push((r.time, r.key));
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
    source: &Object,
    key: StaticKey,
    first: Option<Layer>,
    alive: &[Removal<'_>],
    setters: bool,
) -> Result<bool, String> {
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
            if alive.iter().any(|r| r.key == key) {
                return Ok(true);
            }
            for r in alive {
                if r.key != key && txn.removal_applies(r, source)? {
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
