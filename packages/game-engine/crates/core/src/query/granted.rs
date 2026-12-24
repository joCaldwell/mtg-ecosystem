//! CR 113.7a, 113.10a: the ability a grant names, read from the face that
//! defines it.
use mtg_contracts::kir::{Change, GrantedAbility, Lasting, StaticEffect, Verb};
use mtg_contracts::{
    ActivatedAbility, Color, Definition, ManaAbility, StaticAbility, TriggeredAbility,
};
use mtg_view::{BorrowedPosition, GrantedAbilityId};
use std::{collections::BTreeMap, sync::LazyLock};

/// A granted ability where it is defined: quoted by its grant, or printed on
/// (or intrinsic to, CR 305.6) the card it is borrowed from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum GrantedRef<'a> {
    Mana(&'a ManaAbility),
    Activated(&'a ActivatedAbility),
    Triggered(&'a TriggeredAbility),
    Static(&'a StaticAbility),
}

impl<'a> From<&'a GrantedAbility> for GrantedRef<'a> {
    fn from(ability: &'a GrantedAbility) -> Self {
        match ability {
            GrantedAbility::Mana(a) => Self::Mana(a),
            GrantedAbility::Activated(a) => Self::Activated(a),
            GrantedAbility::Triggered(a) => Self::Triggered(a),
            GrantedAbility::Static(a) => Self::Static(a),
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
pub(crate) fn ability_at(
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

/// CR 113.7a, 113.10a: the quoted ability `grant` names in the face
/// `definition` it reads: a static's change, or the change of a resolving
/// grant step (`Definition::grant_steps`). It is read from the grant
/// itself, so it exists after the grantor, effect or recipient is gone. A
/// borrowed ability is read from the face it is printed on.
pub fn granted_ability<'a, O, E>(
    definition: &'a Definition,
    grant: &GrantedAbilityId<O, E>,
) -> Result<GrantedRef<'a>, String> {
    let change = match *grant {
        GrantedAbilityId::Borrowed { position, .. } => return ability_at(definition, position),
        GrantedAbilityId::Static {
            static_ability,
            change,
            ..
        } => match &definition
            .static_abilities
            .get(static_ability as usize)
            .ok_or("missing granting static")?
            .effect
        {
            StaticEffect::Continuous(Lasting { changes, .. }) => changes.get(change as usize),
            _ => None,
        },
        GrantedAbilityId::Effect { step, change, .. } => {
            match definition.grant_steps().get(step as usize) {
                Some((_, Verb::Continuous(Lasting { changes, .. }))) => {
                    changes.get(change as usize)
                }
                _ => return Err("missing resolving grant step".into()),
            }
        }
    };
    match change {
        Some(Change::GrantAbility { ability }) => Ok(ability.into()),
        _ => Err("grant names no granted ability".into()),
    }
}
