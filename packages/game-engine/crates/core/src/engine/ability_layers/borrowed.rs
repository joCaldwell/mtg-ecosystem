//! CR 607.2a, 113.10a, 613.1f: the activated abilities an object has from
//! the cards exiled with a static's source. One reader lists them in the
//! grant's layer-6 place, and each is named by the grant, the incarnation
//! of the card and the ability's position on it.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use mtg_contracts::{FaceLayout, kir::SetExpr};
use mtg_view::BorrowedPosition;
use std::sync::LazyLock;

/// A granted ability where it is defined: quoted by its grant, or printed on
/// (or intrinsic to, CR 305.6) the card it is borrowed from.
#[derive(Clone, Copy, Debug)]
pub enum GrantedRef<'a> {
    Mana(&'a ManaAbility),
    Activated(&'a ActivatedAbility),
    Triggered(&'a mtg_contracts::TriggeredAbility),
}

impl<'a> From<&'a GrantedAbility> for GrantedRef<'a> {
    fn from(ability: &'a GrantedAbility) -> Self {
        match ability {
            GrantedAbility::Mana(a) => Self::Mana(a),
            GrantedAbility::Activated(a) => Self::Activated(a),
            GrantedAbility::Triggered(a) => Self::Triggered(a),
        }
    }
}

impl GrantedRef<'_> {
    pub(in crate::engine) fn to_owned(self) -> GrantedAbility {
        match self {
            Self::Mana(a) => GrantedAbility::Mana(a.clone()),
            Self::Activated(a) => GrantedAbility::Activated(a.clone()),
            Self::Triggered(a) => GrantedAbility::Triggered(a.clone()),
        }
    }
}

/// CR 305.6: "{T}: Add [mana symbol]", by color.
static INTRINSIC: LazyLock<BTreeMap<Color, ManaAbility>> = LazyLock::new(|| {
    [Color::W, Color::U, Color::B, Color::R, Color::G]
        .map(|color| (color, ManaAbility::intrinsic(color)))
        .into()
});

/// The ability at `position` of a card whose face is `definition`.
pub(super) fn ability_at(
    definition: &Definition,
    position: BorrowedPosition,
) -> Result<GrantedRef<'_>, String> {
    match position {
        BorrowedPosition::Activated { index } => definition
            .activated
            .get(index as usize)
            .map(GrantedRef::Activated),
        BorrowedPosition::Mana { index } => definition
            .mana_abilities
            .get(index as usize)
            .map(GrantedRef::Mana),
        BorrowedPosition::Intrinsic { color } => INTRINSIC.get(&color).map(GrantedRef::Mana),
    }
    .ok_or_else(|| "missing borrowed ability".into())
}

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
    let SetExpr::LinkedExile { filter } = of else {
        return Err("unsupported source of borrowed abilities".into());
    };
    let grantor = key.source.object()?;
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
                static_ability: key.index,
                change,
                member,
                position,
            };
            abilities.push((grant, ability_at(face, position)?));
        }
    }
    Ok(abilities)
}
