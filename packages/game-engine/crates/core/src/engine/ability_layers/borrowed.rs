//! CR 607.2a, 113.10a, 613.1f: the activated abilities an object has from
//! the cards exiled with a static's source. One reader lists them in the
//! grant's layer-6 place, and each is named by the grant, the incarnation
//! of the card and the ability's position on it.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use mtg_contracts::kir::Past;
use mtg_contracts::{FaceLayout, kir::SetExpr};
use mtg_view::BorrowedPosition;

/// CR 607.2a, 607.3: every activated ability the static `key` gives through
/// its `change`th change, read from the cards `of` names now. An ability
/// that would not work as another object's own is not among them
/// (`mtg_contracts::kir::borrowed_activated_supported`).
pub(super) fn abilities_of<'a>(
    txn: &'a RulesTxn,
    key: StaticKey,
    change: u32,
    of: &SetExpr,
) -> Result<Vec<(GrantKey, GrantedRef<'a>)>, String> {
    let SetExpr::Past {
        of: Past::Linked { .. },
        filter,
        ..
    } = of
    else {
        return Err("unsupported source of borrowed abilities".into());
    };
    let (Some(grantor), Some(static_ability)) = (key.source.object(), key.at.index()) else {
        return Err("only a permanent's own ability borrows".into());
    };
    let mut abilities = vec![];
    for member in txn.linked_cards(grantor) {
        let object = txn.current(member)?;
        // CR 406.3: a card exiled face down has no characteristics.
        if object.exiled_face_down.is_some() {
            continue;
        }
        let face = txn.face_definition(copiable_identity::ValuesKey::of_card(member))?;
        // CR 709.4: no producer exiles a split card for its abilities.
        if face.layout == FaceLayout::Split
            || !crate::query::matches_pred(
                &crate::query::CharacteristicsFacts(&face.characteristics),
                object.controller,
                filter,
            )
            .is_yes()
        {
            continue;
        }
        let activated = face
            .activated
            .iter()
            .zip(0..)
            .filter(|(a, _)| mtg_contracts::kir::borrowed_activated_supported(a))
            .map(|(_, index)| BorrowedPosition::Activated { index });
        let mana = face
            .mana_abilities
            .iter()
            .zip(0..)
            .filter(|(a, _)| mtg_contracts::kir::borrowed_mana_supported(a))
            .map(|(_, index)| BorrowedPosition::Mana { index });
        let c = &face.characteristics;
        let intrinsic = (c.has_type(CardKind::Land).then_some(&c.subtypes))
            .into_iter()
            .flatten()
            .filter_map(|subtype| basic_land_color(subtype))
            .map(|color| BorrowedPosition::Intrinsic { color });
        for position in activated.chain(mana).chain(intrinsic) {
            let grant = GrantKey::Borrowed {
                grantor,
                static_ability,
                change,
                member,
                position,
            };
            abilities.push((grant, crate::query::ability_at(face, position)?));
        }
    }
    Ok(abilities)
}
