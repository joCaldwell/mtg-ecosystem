//! CR 113.10a, 607.2a, 613.8: read public sets of activated abilities in
//! dependency order. A cycle uses timestamp order, never a fixed point.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use crate::engine::effects::ReadAt;
use mtg_contracts::kir::{Past, SetExpr};
use mtg_view::{BorrowedPosition, GivenPlace};
use std::collections::{BTreeMap, BTreeSet};

type Grants<'a> = Vec<(GrantKey, GrantedRef<'a>)>;

struct Borrow {
    recipient: ObjectId,
    grantor: ObjectId,
    static_ability: u32,
    change: u32,
    time: (u64, u8),
    members: Vec<ObjectId>,
}

/// Collect the ordinary grants that survive removal, then apply each
/// borrower that can contribute to this object's activated abilities.
pub(super) fn grants<'a>(
    txn: &'a RulesTxn,
    object: ObjectId,
    sources: Option<&'a [CardId]>,
) -> Result<Grants<'a>, String> {
    // Many offers and visibility queries read the same dependency loop.
    // Every member's upstream closure was evaluated in that pass.
    let cache = &txn.state.rules.given_cache().loans;
    if let Some(keys) = cache.get().and_then(|loans| loans.get(&object)) {
        return keys
            .iter()
            .map(|&key| {
                let (face, origin) = grant_origin(txn, key)?;
                Ok((
                    key,
                    crate::query::granted_ability(txn.face_definition(face)?, &origin)?,
                ))
            })
            .collect();
    }
    let rows = txn.ability_rows(object, sources)?.0;
    let mut pending = Vec::new();
    let own = collect(txn, object, rows, &mut pending)?;
    if pending.is_empty() {
        return Ok(own);
    }
    let mut held = apply(txn, object, own, pending)?;
    cache.get_or_init(|| {
        held.iter()
            .filter(|(_, rows)| {
                rows.iter()
                    .any(|(k, _)| matches!(k, GrantKey::Borrowed { .. }))
            })
            .map(|(&id, rows)| (id, rows.iter().map(|r| r.0).collect()))
            .collect()
    });
    Ok(held.remove(&object).unwrap_or_default())
}

// CR 602.5c, 607.5: keep every path distinguished by a recorded use
// or a link, including its suffixes on intermediate lenders. Other paths
// between the same lenders supply identical fresh activations. Using one
// distinguishes it and exposes the next fresh path on the next read.
type Hop = (ObjectId, u32, u32, ObjectId);

fn hop(key: GrantKey) -> Option<Hop> {
    match key {
        GrantKey::Borrowed {
            grantor,
            static_ability,
            change,
            via,
            ..
        } => Some((grantor, static_ability, change, via)),
        _ => None,
    }
}

fn distinguished(txn: &RulesTxn) -> BTreeSet<Vec<Hop>> {
    let rules = &txn.state.rules;
    let mut paths = BTreeSet::new();
    let mut remember = |path: Vec<Hop>| {
        for start in 0..path.len() {
            paths.insert(path[start..].to_vec());
        }
    };
    for row in rules.activation_uses.iter() {
        if let stack_costs::UsedAbility::Given { grant } = row.ability {
            remember(
                std::iter::once(grant)
                    .chain(row.lenders.iter().copied())
                    .filter_map(hop)
                    .collect(),
            );
        }
    }
    for chain in rules
        .ability_uses
        .iter()
        .map(|row| row.lenders.as_slice())
        .chain(
            rules
                .battlefield_cards()
                .iter()
                .filter_map(|card| rules.objects.get(card))
                .flat_map(|o| &o.choices)
                .map(|row| row.lenders.as_slice()),
        )
        .chain(rules.linked_exile.iter().map(|row| row.lenders.as_slice()))
        .chain(
            rules
                .stack
                .iter()
                .chain(rules.detached.values())
                .map(|entry| entry.kind.lenders()),
        )
    {
        remember(chain.iter().copied().filter_map(hop).collect());
    }
    paths
}

fn apply<'a>(
    txn: &'a RulesTxn,
    object: ObjectId,
    own: Grants<'a>,
    mut pending: Vec<Borrow>,
) -> Result<BTreeMap<ObjectId, Grants<'a>>, String> {
    let mut held = BTreeMap::from([(object, own)]);
    let mut next = 0;
    while next < pending.len() {
        for member in pending[next].members.clone() {
            if let std::collections::btree_map::Entry::Vacant(entry) = held.entry(member) {
                let rows = txn.ability_rows(member, None)?.0;
                entry.insert(collect(txn, member, rows, &mut pending)?);
            }
        }
        next += 1;
    }
    pending.sort_by_key(|b| (b.time, b.grantor, b.static_ability, b.change));
    // CR 613.8: membership is fixed below this layer. A nonempty grant
    // changes exactly the effects reading its recipient, even if the new
    // instance later shares an activation offer with another one.
    let paths = distinguished(txn);
    let mut live = pending
        .iter()
        .map(|b| borrowed(txn, b, &held, &paths).map(|a| !a.is_empty()))
        .collect::<Result<Vec<_>, _>>()?;
    while !pending.is_empty() {
        let edges = pending
            .iter()
            .map(|b| {
                pending
                    .iter()
                    .zip(&live)
                    .map(|(other, &adds)| adds && b.members.contains(&other.recipient))
                    .collect()
            })
            .collect();
        let pick = layers::next_effect(edges)?;
        let b = pending.remove(pick);
        if live.remove(pick) {
            let lent = borrowed(txn, &b, &held, &paths)?;
            held.entry(b.recipient).or_default().extend(lent);
            for (other, adds) in pending.iter().zip(&mut live) {
                *adds |= other.members.contains(&b.recipient);
            }
        }
    }
    Ok(held)
}

/// CR 602.5c: expand the current layer's indices before paying a cost.
/// Only the chain of lending incarnations and ability places survives a
/// change in the set of grants. Rows only append in dependency order,
/// so even a dependency loop has a finite chain of earlier grants.
pub(in crate::engine) fn lending_chain(
    txn: &RulesTxn,
    grant: &mut GrantKey,
) -> Result<Vec<GrantKey>, String> {
    let GrantKey::Borrowed { via, parent, .. } = grant else {
        return Ok(vec![]);
    };
    let Some(mut index) = parent.take() else {
        return Ok(vec![]);
    };
    let mut lender = *via;
    let mut chain = vec![];
    loop {
        let mut prior = match txn
            .state
            .rules
            .given_cache()
            .loans
            .get()
            .and_then(|cache| cache.get(&lender))
        {
            Some(keys) => keys.get(index as usize).copied(),
            None => grants(txn, lender, None)?.get(index as usize).map(|r| r.0),
        }
        .ok_or("missing lending ability")?;
        let GrantKey::Borrowed { via, parent, .. } = &mut prior else {
            return Err("invalid lending ability".into());
        };
        lender = *via;
        let next = parent.take();
        chain.push(prior);
        let Some(at) = next else { break };
        index = at;
    }
    Ok(chain)
}

/// CR 113.10a: which abilities this change would give at this point in layer 6.
fn borrowed<'a>(
    txn: &'a RulesTxn,
    b: &Borrow,
    held: &BTreeMap<ObjectId, Grants<'a>>,
    paths: &BTreeSet<Vec<Hop>>,
) -> Result<Grants<'a>, String> {
    let mut lent = vec![];
    let mut shared = BTreeSet::new();
    for &member in &b.members {
        let via = member;
        let mut lend = |member, effect, parent, position, ability: GrantedRef<'a>| {
            // CR 113.2c, 602.5c: repeated paths to the very same text
            // offer one action only when no use can distinguish them.
            let separate = match ability {
                GrantedRef::Activated(a) => {
                    a.limit().is_some()
                        || a.modal.as_ref().is_some_and(|m| m.unchosen.is_some())
                        || a.cost().terms.is_loyalty()
                        || mtg_contracts::kir::activated_apart(a).is_err()
                        || a.programs().any(|p| p.counts_its_uses())
                }
                GrantedRef::Mana(a) => {
                    a.limit.is_some() || a.then.as_ref().is_some_and(|p| p.counts_its_uses())
                }
                _ => false,
            };
            let grant = GrantKey::Borrowed {
                grantor: b.grantor,
                static_ability: b.static_ability,
                change: b.change,
                via,
                parent,
                member,
                effect,
                position,
            };
            let (known, endpoints) = if separate {
                let mut path = vec![];
                let mut key = grant;
                while let Some(step) = hop(key) {
                    path.push(step);
                    let GrantKey::Borrowed {
                        via,
                        parent: Some(parent),
                        ..
                    } = key
                    else {
                        break;
                    };
                    key = held[&via][parent as usize].0;
                }
                (paths.contains(&path), Some((via, path.last().copied())))
            } else {
                (false, None)
            };
            if known || shared.insert((member, effect, position, endpoints)) {
                lent.push((grant, ability));
            }
        };
        let object = txn.current(member)?;
        if object.exiled_face_down.is_some() {
            continue;
        }
        let permanent = object.present_on_battlefield();
        let face = if permanent {
            txn.copiable_definition(member)?
        } else {
            txn.face_definition(copiable_identity::ValuesKey::of_card(member))?
        };
        if !permanent || !txn.printed_abilities_lost(member)? {
            for (index, a) in (0..).zip(&face.activated) {
                if a.functioning_zone == FunctioningZone::Battlefield {
                    lend(
                        member,
                        None,
                        None,
                        BorrowedPosition::Activated { index },
                        GrantedRef::Activated(a),
                    );
                }
            }
            if permanent {
                for (index, gained) in (0..).zip(txn.gained_abilities(object)) {
                    if let copiable_identity::Gained::Activated(a) = gained.resolve(txn)?
                        && a.functioning_zone == FunctioningZone::Battlefield
                    {
                        lend(
                            member,
                            None,
                            None,
                            BorrowedPosition::Gained { index },
                            GrantedRef::Activated(a),
                        );
                    }
                }
            }
            for (index, a) in (0..).zip(&face.mana_abilities) {
                lend(
                    member,
                    None,
                    None,
                    BorrowedPosition::Mana { index },
                    GrantedRef::Mana(a),
                );
            }
        }
        // CR 305.6: land types, not the text printed on that card.
        if !permanent || !txn.intrinsic_mana_lost(member)? {
            let values;
            let c = if permanent {
                values = txn.structural_characteristics(member)?;
                &*values
            } else {
                &face.characteristics
            };
            if c.has_type(CardKind::Land) {
                for color in c.subtypes.iter().filter_map(|s| basic_land_color(s)) {
                    let position = BorrowedPosition::Intrinsic { color };
                    lend(
                        member,
                        None,
                        None,
                        position,
                        crate::query::ability_at(face, position)?,
                    );
                }
            }
        }
        for (index, &(key, ability)) in (0u32..).zip(&held[&member]) {
            if !match ability {
                GrantedRef::Activated(a) => a.functioning_zone == FunctioningZone::Battlefield,
                GrantedRef::Mana(_) => true,
                _ => false,
            } {
                continue;
            }
            let given = |place, change, inner: Option<mtg_view::InnerGrant<ObjectId>>| {
                BorrowedPosition::Given {
                    place,
                    change,
                    inner: inner.map(|i| i.change),
                }
            };
            let (giver, effect, position) = match key {
                GrantKey::Borrowed {
                    member,
                    effect,
                    position,
                    ..
                } => (member, effect, position),
                GrantKey::Static {
                    grantor,
                    static_ability,
                    change,
                    inner,
                } => (
                    grantor,
                    None,
                    given(GivenPlace::Static(static_ability), change, inner),
                ),
                GrantKey::Effect {
                    effect,
                    step,
                    change,
                    inner,
                } => (
                    member,
                    Some(effect),
                    given(GivenPlace::Effect(step), change, inner),
                ),
            };
            let parent = matches!(key, GrantKey::Borrowed { .. }).then_some(index);
            lend(giver, effect, parent, position, ability);
        }
    }
    Ok(lent)
}

fn collect<'a>(
    txn: &'a RulesTxn,
    recipient: ObjectId,
    rows: Vec<AbilityRow<'a>>,
    pending: &mut Vec<Borrow>,
) -> Result<Grants<'a>, String> {
    let mut given = vec![];
    let first = pending.len();
    for row in rows {
        match row {
            AbilityRow::RemoveAll => {
                given.clear();
                pending.truncate(first);
            }
            AbilityRow::GrantAbility(key, ability) => given.push((key, ability)),
            AbilityRow::Borrow(key, change, of) => {
                let (Some(grantor), Some(static_ability)) = (key.source.object(), key.at.index())
                else {
                    return Err("only a permanent's own ability borrows".into());
                };
                let source = txn.current(grantor)?;
                let members = match of {
                    SetExpr::Past {
                        of: Past::Linked { .. },
                        filter,
                        ..
                    } => {
                        let mut members = Vec::new();
                        for member in txn.linked_cards(grantor, None) {
                            let row = txn.current(member)?;
                            if row.exiled_face_down.is_some() {
                                continue;
                            }
                            let face =
                                txn.face_definition(copiable_identity::ValuesKey::of_card(member))?;
                            let facts = crate::query::CharacteristicsFacts(&face.characteristics);
                            if crate::query::matches_pred(&facts, row.controller, filter).is_yes() {
                                members.push(member);
                            }
                        }
                        members
                    }
                    set => txn
                        .static_members(source.into(), set, ReadAt::Below(Layer::Ability), &[])?
                        .into_iter()
                        .map(|o| o.id)
                        .collect(),
                };
                pending.push(Borrow {
                    recipient,
                    grantor,
                    static_ability,
                    change,
                    time: (source.keyword_timestamp.unwrap_or(0), source.keyword_rank),
                    members,
                });
            }
            _ => {}
        }
    }
    Ok(given)
}
