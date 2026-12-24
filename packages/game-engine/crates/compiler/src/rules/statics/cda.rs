//! Characteristic-defining static abilities (CR 604.3, 208.2a, 613.4a).
use super::*;

pub(super) fn every_creature_type(change: &ast::TypeChange) -> bool {
    use ast::TypeChangeCardTypesOperation::{Add, Set};
    matches!(change, ast::TypeChange {
        card_types: None,
        subtypes: Some(items),
        chosen_subtype: None,
        supertypes: None,
    } if matches!(items.as_slice(), [item] if item.family == ast::SubtypeFamily::Creature
        && matches!(item.operation, Set | Add)
        && matches!(&*item.types, ast::TypeChangeSubtypesItemTypes::All(all) if all.basic.is_none())))
}

/// CR 604.3, 702.73a: "This object is every creature type" as a
/// characteristic-defining ability of the object itself. It functions in
/// every zone, so it is a printed characteristic rather than a static
/// ability.
pub(crate) fn every_creature_type_cda(effect: &ast::StaticEffect) -> bool {
    matches!(effect, ast::StaticEffect::CdaTypes(x)
        if crate::references::names_source(&x.what) && every_creature_type(&x.change))
}

/// CR 604.3, 604.3a: the colors or subtypes a card defines for itself.
/// `None` means the block is some other static.
pub(crate) fn defined_characteristic(
    effect: &ast::StaticEffect,
) -> Option<Result<Change, Failure>> {
    use ast::TypeChangeSubtypesItemTypes::All;
    let (what, reason) = match effect {
        ast::StaticEffect::CdaColors(x) => (&x.what, "cda-colors"),
        ast::StaticEffect::CdaTypes(x) => (&x.what, "cda-types"),
        _ => return None,
    };
    if !crate::references::names_source(what) {
        return Some(Err(gap(reason)));
    }
    Some(match effect {
        ast::StaticEffect::CdaColors(x) => {
            super::modify::static_colors(&x.colors).map(|colors| Change::Colors {
                op: super::super::verbs::change_op(x.operation),
                colors,
            })
        }
        ast::StaticEffect::CdaTypes(x) => match &*x.change {
            // CR 205.3i: "is every nonbasic land type".
            ast::TypeChange {
                card_types: None,
                subtypes: Some(items),
                chosen_subtype: None,
                supertypes: None,
            } if matches!(items.as_slice(), [item]
                if item.family == ast::SubtypeFamily::Land
                    && item.operation != ast::TypeChangeCardTypesOperation::Remove
                    && matches!(&*item.types, All(all) if all.basic == Some(false))) =>
            {
                Ok(Change::Subtypes {
                    op: kir::ChangeOp::Add,
                    family: kir::SubtypeFamily::Land,
                    subtypes: kir::SubtypesValue::list(kir::nonbasic_land_types()),
                })
            }
            change => match type_changes::of_chosen_type(change) {
                Some(change) => Ok(change),
                None => type_changes::lower(change, &|_| gap(reason), &mut |_| None).and_then(
                    |changes| match changes.as_slice() {
                        [
                            one @ Change::Subtypes {
                                op: kir::ChangeOp::Add,
                                ..
                            },
                        ] => Ok(one.clone()),
                        _ => Err(gap(reason)),
                    },
                ),
            },
        },
        _ => Err(gap(reason)),
    })
}

/// CR 604.3: a defining ability works in every zone, so what it lists is
/// part of the card's own values; what its permanent chose on entry exists
/// only on the battlefield. A permanent card keeps the ability as well,
/// since it outlasts a merge under another card (CR 702.140e). No land type
/// needs that: the card on top decides whether the permanent is a land.
pub(crate) fn define(change: Change, definition: &mut Definition) -> Option<StaticAbility> {
    let c = &mut definition.characteristics;
    match &change {
        Change::Colors {
            op,
            colors: kir::ColorsValue::Listed { colors },
        } => {
            if *op == kir::ChangeOp::Set {
                c.colors.clear();
            }
            c.colors.extend(colors);
            c.colors.sort_unstable();
            c.colors.dedup();
        }
        Change::Subtypes {
            subtypes: kir::SubtypesValue::Listed { subtypes },
            ..
        } => {
            for subtype in subtypes {
                if !c.subtypes.contains(subtype) {
                    c.subtypes.push(subtype.clone());
                }
            }
        }
        _ => {}
    }
    let land =
        matches!(&change, Change::Subtypes { family, .. } if *family == kir::SubtypeFamily::Land);
    (!land && !matches!(c.kind, CardKind::Instant | CardKind::Sorcery)).then(|| {
        ability(
            FunctioningZone::Battlefield,
            StaticEffect::Continuous(kir::Lasting {
                hold: kir::Open {
                    scope: Scope::Source,
                    condition: None,
                },
                changes: vec![change],
            }),
        )
    })
}

/// CR 604.3, 208.2a, 613.4a: "[This creature's] power [and/or toughness]
/// is equal to ..." (or a group of such sentences) as one
/// characteristic-defining ability of the source itself, functioning in
/// every zone. `None` means the block is some other static.
pub(crate) fn characteristic_pt(
    effect: &ast::StaticEffect,
) -> Option<Result<StaticAbility, Failure>> {
    let parts: Vec<&ast::StaticEffectCdaPt> = match effect {
        ast::StaticEffect::CdaPt(x) => vec![&**x],
        ast::StaticEffect::Group(g)
            if !g.effects.is_empty()
                && g.effects
                    .iter()
                    .all(|e| matches!(e, ast::StaticEffect::CdaPt(_))) =>
        {
            g.effects
                .iter()
                .filter_map(|e| match e {
                    ast::StaticEffect::CdaPt(x) => Some(&**x),
                    _ => None,
                })
                .collect()
        }
        _ => return None,
    };
    Some((|| {
        let (mut power, mut toughness) = (None, None);
        for part in parts {
            if !crate::references::names_source(&part.what) {
                return Err(gap("cda-pt:source"));
            }
            let value = number(&part.value)?;
            use ast::EffectMultiplyPtStat as Stat;
            for (defined, slot) in [
                (matches!(part.stat, Stat::Power | Stat::Both), &mut power),
                (
                    matches!(part.stat, Stat::Toughness | Stat::Both),
                    &mut toughness,
                ),
            ] {
                if defined {
                    if slot.is_some() {
                        return Err(gap("cda-pt:repeated-stat"));
                    }
                    *slot = Some(value.clone());
                }
            }
        }
        Ok(ability(
            FunctioningZone::Any,
            StaticEffect::DefinePowerToughness { power, toughness },
        ))
    })())
}
