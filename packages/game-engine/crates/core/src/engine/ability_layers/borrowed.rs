//! CR 113.10a, 607.2a, 613.8: read a public set once per borrower in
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
    while !pending.is_empty() {
        let first = pending
            .iter()
            .position(|b| {
                !pending
                    .iter()
                    .any(|other| !std::ptr::eq(b, other) && b.members.contains(&other.recipient))
            })
            .unwrap_or(0);
        let b = pending.remove(first);
        let mut lent = vec![];
        for &member in &b.members {
            let mut lend = |member, position, ability| {
                let grant = GrantKey::Borrowed {
                    grantor: b.grantor,
                    static_ability: b.static_ability,
                    change: b.change,
                    member,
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
                            BorrowedPosition::Activated { index },
                            GrantedRef::Activated(a),
                        );
                    }
                }
                for (index, a) in (0..).zip(&face.mana_abilities) {
                    if mtg_contracts::kir::mana_apart(a).is_ok() {
                        lend(
                            member,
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
                        lend(member, position, crate::query::ability_at(face, position)?);
                    }
                }
            }
            for &(key, ability) in &held[&member] {
                if !match ability {
                    GrantedRef::Activated(a) => mtg_contracts::kir::activated_apart(a).is_ok(),
                    GrantedRef::Mana(a) => mtg_contracts::kir::mana_apart(a).is_ok(),
                    _ => false,
                } {
                    continue;
                }
                let (giver, position) = match key {
                    GrantKey::Borrowed {
                        member, position, ..
                    } => (member, position),
                    _ => {
                        let Some(giver) = grant_source(txn, key) else {
                            continue;
                        };
                        let (_, grant) = grant_origin(txn, key)?;
                        let (place, change, inner) = match grant {
                            GrantKey::Static {
                                static_ability,
                                change,
                                inner,
                                ..
                            } => (GivenPlace::Static(static_ability), change, inner),
                            GrantKey::Effect {
                                step,
                                change,
                                inner,
                                ..
                            } => (GivenPlace::Effect(step), change, inner),
                            _ => unreachable!(),
                        };
                        (
                            giver,
                            BorrowedPosition::Given {
                                place,
                                change,
                                inner: inner.map(|i| i.change),
                            },
                        )
                    }
                };
                lend(giver, position, ability);
            }
        }
        held.entry(b.recipient).or_default().extend(lent);
    }
    Ok(held.remove(&object).unwrap_or_default())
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
                    } => txn
                        .linked_cards(grantor)
                        .into_iter()
                        .filter(|&member| {
                            txn.current(member).is_ok_and(|row| {
                                row.exiled_face_down.is_none()
                                    && txn
                                        .face_definition(copiable_identity::ValuesKey::of_card(
                                            member,
                                        ))
                                        .is_ok_and(|face| {
                                            crate::query::matches_pred(
                                                &crate::query::CharacteristicsFacts(
                                                    &face.characteristics,
                                                ),
                                                row.controller,
                                                filter,
                                            )
                                            .is_yes()
                                        })
                            })
                        })
                        .collect(),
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
