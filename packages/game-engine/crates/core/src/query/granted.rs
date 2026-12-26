//! CR 113.7a, 113.10a: the ability a grant names, read from the face that
//! defines it.
use mtg_contracts::ClauseAt;
use mtg_contracts::kir::{Change, CopyChange, GrantedAbility, Lasting, StaticEffect, Verb};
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
        BorrowedPosition::Gained { .. } => return Err("unresolved copy grant".into()),
        BorrowedPosition::Exception { at } => {
            exception(definition, at).map(|(a, _)| GrantedRef::from(a))
        }
        BorrowedPosition::Given {
            place,
            change,
            inner,
        } => {
            let inner = inner.map(|change| mtg_view::InnerGrant { holder: (), change });
            let origin = match place {
                mtg_view::GivenPlace::Static(static_ability) => GrantedAbilityId::Static {
                    grantor: (),
                    static_ability,
                    change,
                    inner,
                },
                mtg_view::GivenPlace::Effect(step) => GrantedAbilityId::Effect {
                    effect: (),
                    step,
                    change,
                    inner,
                },
            };
            return granted_ability(definition, &origin);
        }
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
    let (change, inner) = match grant {
        GrantedAbilityId::Borrowed { position, .. } => return ability_at(definition, *position),
        GrantedAbilityId::Static {
            static_ability,
            change,
            inner,
            ..
        } => {
            let gives = (definition.static_abilities.get(*static_ability as usize))
                .ok_or("missing granting static")?;
            (changes_of(gives).nth(*change as usize), inner)
        }
        GrantedAbilityId::Effect {
            step,
            change,
            inner,
            ..
        } => {
            let at = *change as usize;
            let change = match definition.grant_steps().get(*step as usize) {
                Some((_, Verb::Continuous(Lasting { changes, .. }))) => changes.get(at),
                // CR 114.4: through all the static abilities it has.
                Some((_, Verb::CreateEmblem { statics, .. })) => {
                    statics.iter().flat_map(changes_of).nth(at)
                }
                _ => return Err("missing resolving grant step".into()),
            };
            (change, inner)
        }
    };
    let quoted = |change: Option<&'a Change>| match change {
        Some(Change::GrantAbility { ability }) => Ok(GrantedRef::from(ability)),
        _ => Err("grant names no granted ability".to_owned()),
    };
    match (quoted(change)?, inner) {
        (given, None) => Ok(given),
        (GrantedRef::Static(given), Some(inner)) => {
            quoted(changes_of(given).nth(inner.change as usize))
        }
        _ => Err("a quote inside what is no static ability".into()),
    }
}

fn changes_of(ability: &StaticAbility) -> impl Iterator<Item = &Change> {
    match &ability.effect {
        StaticEffect::Continuous(Lasting { changes, .. }) => changes.as_slice(),
        _ => &[],
    }
    .iter()
}

/// CR 707.9a: the ability written out at `at` in a list of `face`'s copy
/// exceptions, and its text: those of a permanent that enters as a copy, or
/// of a step that makes one a copy.
pub(crate) fn exception(face: &Definition, at: ClauseAt) -> Option<(&GrantedAbility, &str)> {
    let (exceptions, change): (&[CopyChange], _) = match at {
        ClauseAt::Static {
            static_ability,
            change,
        } => match &face.static_abilities.get(static_ability as usize)?.effect {
            StaticEffect::EnterAsCopy { exceptions, .. } => (exceptions, change),
            _ => return None,
        },
        ClauseAt::Step { step, change } => match face.grant_steps().get(step as usize)?.1 {
            Verb::Continuous(Lasting { changes, .. }) => (
                changes.iter().find_map(|change| match change {
                    Change::Copy { exceptions, .. } => Some(exceptions),
                    _ => None,
                })?,
                change,
            ),
            _ => return None,
        },
        ClauseAt::Followup { .. } => return None,
    };
    exceptions.get(change as usize)?.ability()
}
