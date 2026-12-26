//! CR 113.10a, 607.2a, 613.8: read public sets of activated abilities in
//! dependency order. A cycle uses timestamp order, never a fixed point.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use crate::engine::effects::ReadAt;
use mtg_contracts::kir::{Past, SetExpr};
use mtg_view::{BorrowedPosition, GivenPlace};
use std::collections::BTreeMap;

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
    rows: Vec<AbilityRow<'a>>,
) -> Result<Grants<'a>, String> {
    let mut pending = Vec::new();
    let own = collect(txn, object, rows, &mut pending)?;
    if pending.is_empty() {
        return Ok(own);
    }
    let mut held = apply(txn, object, own, pending)?;
    Ok(held.remove(&object).unwrap_or_default())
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
    // CR 613.8b-c: only ignore dependencies inside a loop, and
    // reconsider them each time a member gains abilities.
    layers::apply_in_dependency_order(
        pending,
        &mut held,
        |borrow, held| borrowed(txn, borrow, held),
        Vec::is_empty,
        |borrow, lent, held| {
            held.entry(borrow.recipient)
                .or_default()
                .extend_from_slice(lent);
            Ok(())
        },
    )?;
    Ok(held)
}

/// CR 602.5c: expand the current layer's indices before paying a cost.
/// Only the chain of lending incarnations and ability places survives a
/// change in the set of grants. Rows only append in dependency order,
/// so even a dependency loop has a finite chain of earlier grants.
pub(in crate::engine) fn lending_chain(
    txn: &RulesTxn,
    object: ObjectId,
    grant: &mut GrantKey,
) -> Result<Vec<GrantKey>, String> {
    let GrantKey::Borrowed { via, parent, .. } = grant else {
        return Ok(vec![]);
    };
    let Some(mut index) = parent.take() else {
        return Ok(vec![]);
    };
    let mut lender = *via;
    let mut pending = Vec::new();
    let own = collect(txn, object, txn.ability_rows(object, None)?.0, &mut pending)?;
    let held = apply(txn, object, own, pending)?;
    let mut chain = vec![];
    loop {
        let mut prior = held
            .get(&lender)
            .and_then(|rows| rows.get(index as usize))
            .ok_or("missing lending ability")?
            .0;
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
) -> Result<Grants<'a>, String> {
    let mut lent = vec![];
    for &member in &b.members {
        let via = member;
        let mut lend = |member, effect, parent, position, ability| {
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
            lent.push((grant, ability));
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
                if mtg_contracts::kir::activated_apart(a).is_ok() {
                    lend(
                        member,
                        None,
                        None,
                        BorrowedPosition::Activated { index },
                        GrantedRef::Activated(a),
                    );
                }
            }
            for (index, a) in (0..).zip(&face.mana_abilities) {
                if mtg_contracts::kir::mana_apart(a).is_ok() {
                    lend(
                        member,
                        None,
                        None,
                        BorrowedPosition::Mana { index },
                        GrantedRef::Mana(a),
                    );
                }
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
                GrantedRef::Activated(a) => mtg_contracts::kir::activated_apart(a).is_ok(),
                GrantedRef::Mana(a) => mtg_contracts::kir::mana_apart(a).is_ok(),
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
                        for member in txn.linked_cards(grantor) {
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
