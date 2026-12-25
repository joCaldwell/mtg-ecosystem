//! Entry-copy static abilities and copy exceptions (CR 707.5, 707.9).
use super::*;

/// CR 707.5, 614.1c: "you may have this enter as a copy of [a permanent]",
/// with its exceptions (CR 707.9, [`copy_change`]) modifying the copied
/// values; entering tapped, the entry counters and an end-of-turn duration
/// ride on the entry. Every other exception is refused by name.
pub(super) fn entry_copy(
    x: &ast::StaticEffectEntryCopy,
    site: &StaticSite<'_>,
) -> Result<StaticEffect, Failure> {
    let ast::StaticEffectEntryCopy {
        what,
        model,
        optional,
        changes,
        entry,
        entry_exceptions,
        duration,
    } = x;
    if !crate::references::names_source(what) {
        return Err(gap("entry-copy:source"));
    }
    let ast::StaticEffectEntryCopyModel::Choose(choose) = &**model else {
        return Err(gap("entry-copy:reference"));
    };
    let you = |who: &ast::PlayerRef| matches!(who, ast::PlayerRef::You(_));
    if !you(&choose.who) || optional.as_ref().is_some_and(|o| !you(&o.who)) {
        return Err(gap("entry-copy:who"));
    }
    let mut filter = (*choose.filter).clone();
    // CR 707.5: the choice is among permanents, as the AST's zone says.
    if filter
        .zone
        .take()
        .is_some_and(|zone| zone.zone != ast::Zone::Battlefield)
    {
        return Err(gap("entry-copy:zone"));
    }
    let choices = static_filter(&filter)?;
    let duration = match duration.as_deref() {
        None => None,
        Some(ast::Duration::EndOfTurn(_)) => Some(mtg_contracts::Duration::UntilEndOfTurn),
        Some(_) => return Err(gap("entry-copy:duration")),
    };
    Ok(StaticEffect::EnterAsCopy {
        choices,
        optional: optional.is_some(),
        exceptions: changes
            .iter()
            .flatten()
            .map(|change| {
                copy_change(change, Some(site), &|code| {
                    gap(&format!("entry-copy:{code}"))
                })
            })
            .collect::<Result<Vec<_>, _>>()?
            .concat(),
        counters: entry_exceptions
            .iter()
            .flatten()
            .map(entry_copy_counter)
            .collect::<Result<_, _>>()?,
        tapped: entry.is_some(),
        duration,
    })
}

/// CR 707.9b, 707.9d: the copy exceptions one printed change makes: card
/// types and subtypes added "in addition to its other types" (CR 205.3d:
/// each subtype names its card type), supertypes removed, keywords gained
/// (CR 707.9a), or a constant base power and toughness. `refuse` names
/// every other change (a set type line, colours, a name, a computed
/// power or toughness, a chosen or every-type subtype).
pub(crate) fn copy_change(
    change: &ast::CopyCharacteristicChange,
    site: Option<&StaticSite<'_>>,
    refuse: &dyn Fn(&str) -> Failure,
) -> Result<Vec<kir::CopyException>, Failure> {
    match change {
        ast::CopyCharacteristicChange::Types(change) => {
            let ast::TypeChange {
                card_types,
                subtypes,
                chosen_subtype: None,
                supertypes,
            } = &*change.types
            else {
                return Err(refuse("chosen-subtype"));
            };
            let add = match card_types.as_deref() {
                None => vec![],
                Some(ast::TypeChangeCardTypes {
                    operation: ast::TypeChangeCardTypesOperation::Add,
                    types,
                }) => types
                    .iter()
                    .map(|kind| {
                        crate::operands::spelled(kind)
                            .ok_or_else(|| refuse(&format!("type:{kind}")))
                    })
                    .collect::<Result<_, _>>()?,
                Some(_) => return Err(refuse("set-types")),
            };
            let remove_supertypes = match supertypes.as_deref() {
                None => vec![],
                Some(ast::TypeChangeSupertypes {
                    operation: ast::TypeChangeSupertypesOperation::Remove,
                    types,
                }) => types
                    .iter()
                    .map(|name| {
                        crate::operands::spelled(name)
                            .ok_or_else(|| refuse(&format!("supertype:{name}")))
                    })
                    .collect::<Result<_, _>>()?,
                Some(_) => return Err(refuse("add-supertypes")),
            };
            let mut added = Vec::new();
            for item in subtypes.iter().flatten() {
                let names = match (&item.operation, &*item.types) {
                    (
                        ast::TypeChangeCardTypesOperation::Add,
                        ast::TypeChangeSubtypesItemTypes::Array(names),
                    ) => names,
                    _ => return Err(refuse("subtypes")),
                };
                for name in names {
                    let family = crate::operands::spelled::<CardKind>(item.family.as_str());
                    added.push(copy_subtype(name, family, refuse)?);
                }
            }
            let mut out = Vec::new();
            if !add.is_empty() || !remove_supertypes.is_empty() {
                out.push(kir::CopyException::Types {
                    add,
                    remove_supertypes,
                });
            }
            if !added.is_empty() {
                out.push(kir::CopyException::Subtypes {
                    add: added,
                    set_creature_types: false,
                });
            }
            if out.is_empty() {
                return Err(refuse("types"));
            }
            Ok(out)
        }
        ast::CopyCharacteristicChange::Abilities(change) => {
            let mut exceptions = Vec::new();
            let mut keywords = Vec::new();
            for gain in &change.abilities {
                let ast::GainedAbility::Quoted(quote) = gain else {
                    let (names, abilities) = crate::rules::gained_keyword(gain, 0)
                        .and_then(crate::compose::keywords::Recipe::given)
                        .map_err(|_| refuse("ability"))?;
                    keywords.extend(names);
                    exceptions.extend((abilities.into_iter()).map(|ability| {
                        kir::CopyException::Ability {
                            ability: Box::new(ability),
                        }
                    }));
                    continue;
                };
                // CR 707.9a: only the entering static supplies a quote site.
                let site = site.ok_or_else(|| refuse("ability"))?;
                if matches!(&*quote.ability, ast::Ability::Static(_)) {
                    return Err(refuse("ability:static"));
                }
                // As for a resolving grant, a further copy has no live grantor.
                let ability =
                    match crate::references::resolving_quoted(|| (site.quoted)(&quote.ability))? {
                        QuotedAbility::Activated(a) => GrantedAbility::Activated(a),
                        QuotedAbility::Triggered(a) => GrantedAbility::Triggered(a),
                        QuotedAbility::Mana(_) => return Err(refuse("ability:mana")),
                        QuotedAbility::Static(_) => return Err(refuse("ability:static")),
                    };
                exceptions.push(kir::CopyException::Ability {
                    ability: Box::new(ability),
                });
            }
            if !keywords.is_empty() {
                exceptions.push(kir::CopyException::Keywords { keywords });
            }
            if exceptions.is_empty() {
                return Err(refuse("ability"));
            }
            Ok(exceptions)
        }
        ast::CopyCharacteristicChange::PowerToughness(change) => Ok(vec![copy_power_toughness(
            &change.power,
            &change.toughness,
            refuse,
        )?]),
        ast::CopyCharacteristicChange::Colors(change)
            if change.operation == ast::TypeChangeChosenSubtypeOperation::Set =>
        {
            copy_colors(&change.colors, refuse).map(|colors| vec![colors])
        }
        ast::CopyCharacteristicChange::Colors(_) => Err(refuse("colors")),
        ast::CopyCharacteristicChange::Name(_) => Err(refuse("name")),
    }
}

/// CR 707.9b, 707.9a: the exceptions of a token copy's printed "except"
/// clause ("except it isn't legendary", "except it's a 1/1 Soldier
/// creature in addition to its other types", "except it has flying"), the
/// same exceptions [`copy_change`] makes. Subtypes with no "in addition"
/// replace the creature types (CR 205.1a). Set card types, a computed power
/// or toughness and quoted abilities reject through `refuse`.
pub(crate) fn token_copy_change(
    change: &ast::CopyModification,
    refuse: &dyn Fn(&str) -> Failure,
) -> Result<Vec<kir::CopyException>, Failure> {
    let spec = match change {
        ast::CopyModification::NotLegendary(_) => {
            return Ok(vec![kir::CopyException::Types {
                add: vec![],
                remove_supertypes: vec![kir::Supertype::Legendary],
            }]);
        }
        ast::CopyModification::Abilities(change) => {
            return copy_change(
                &ast::CopyCharacteristicChange::Abilities(Box::new(
                    ast::CopyCharacteristicChangeAbilities {
                        abilities: change.abilities.clone(),
                    },
                )),
                None,
                refuse,
            );
        }
        ast::CopyModification::Characteristics(change) => &*change.spec,
    };
    let ast::BecomeSpec {
        copy_of: None,
        copy_exceptions: None,
        types,
        subtypes,
        colors,
        power,
        toughness,
        in_addition,
    } = spec
    else {
        return Err(refuse("characteristics"));
    };
    let mut out = Vec::new();
    let set_creature_types = in_addition.is_none();
    match in_addition {
        None if types.is_none() => {}
        Some(ast::BecomeSpecInAddition::Types) if types.is_some() || subtypes.is_some() => {}
        None => return Err(refuse("set-types")),
        Some(_) => return Err(refuse("characteristics")),
    }
    if let Some(colors) = colors {
        out.push(copy_colors(colors, refuse)?);
    }
    if let Some(types) = types {
        out.push(kir::CopyException::Types {
            add: types
                .iter()
                .map(|kind| {
                    crate::operands::spelled(kind).ok_or_else(|| refuse(&format!("type:{kind}")))
                })
                .collect::<Result<_, _>>()?,
            remove_supertypes: vec![],
        });
    }
    if let Some(subtypes) = subtypes {
        let family = set_creature_types.then_some(CardKind::Creature);
        out.push(kir::CopyException::Subtypes {
            add: subtypes
                .iter()
                .map(|name| copy_subtype(name, family, refuse))
                .collect::<Result<_, _>>()?,
            set_creature_types,
        });
    }
    match (power, toughness) {
        (None, None) => {}
        (Some(power), Some(toughness)) => {
            out.push(copy_power_toughness(power, toughness, refuse)?);
        }
        _ => return Err(refuse("power-toughness")),
    }
    if out.is_empty() {
        return Err(refuse("characteristics"));
    }
    Ok(out)
}

/// CR 205.3d: a subtype a copy exception adds, of the card type it
/// correlates to (and of `family` when the parse names one).
fn copy_subtype(
    name: &str,
    family: Option<CardKind>,
    refuse: &dyn Fn(&str) -> Failure,
) -> Result<String, Failure> {
    match kir::subtype_card_type(name) {
        Some(kind) if family.is_none_or(|family| family == kind) => Ok(name.to_owned()),
        _ => Err(refuse(&format!("subtype:{name}"))),
    }
}

/// CR 707.9b, 105.1: a copy exception that sets the copy's colors.
fn copy_colors(
    colors: &[ast::Color],
    refuse: &dyn Fn(&str) -> Failure,
) -> Result<kir::CopyException, Failure> {
    let colors: Vec<_> = colors.iter().map(crate::operands::color).collect();
    if colors.is_empty() || colors.contains(&Color::C) {
        return Err(refuse("colors"));
    }
    Ok(kir::CopyException::Colors { colors })
}

/// CR 707.9b, 707.9d: a copy exception's constant base power and
/// toughness; a computed one rejects through `refuse`.
fn copy_power_toughness(
    power: &ast::Amount,
    toughness: &ast::Amount,
    refuse: &dyn Fn(&str) -> Failure,
) -> Result<kir::CopyException, Failure> {
    let constant = |stat: &ast::Amount| match stat {
        ast::Amount::Fixed(n) if n.value >= 0 => Ok(Quantity::from(n.value)),
        _ => Err(refuse("power-toughness")),
    };
    Ok(kir::CopyException::BasePowerToughness {
        power: constant(power)?,
        toughness: constant(toughness)?,
    })
}

/// CR 707.9e, 707.9f, 122.6: "it enters with N additional [kind] counters
/// on it if it's a [type]".
fn entry_copy_counter(
    item: &ast::StaticEffectEntryCopyEntryExceptionsItem,
) -> Result<kir::EntryCopyCounter, Failure> {
    use ast::StaticEffectEntryCopyEntryExceptionsItemEntrantType as Entrant;
    let if_type = match item.entrant_type {
        Some(Entrant::Creature) => CardKind::Creature,
        Some(Entrant::Planeswalker) => CardKind::Planeswalker,
        None => return Err(gap("entry-copy:counter-entrant")),
    };
    let count = crate::operands::fixed_count(&item.count)
        .filter(|count| *count > 0)
        .ok_or_else(|| gap("entry-copy:counter-count"))?;
    let counter = match item.counter.r#type.as_str() {
        "loyalty" => kir::CounterKind::Loyalty,
        name => crate::operands::object_counter_kind(name)?,
    };
    Ok(kir::EntryCopyCounter {
        entry: kir::EntryCounter {
            counter,
            amount: kir::Amount::fixed(i64::from(count)),
            only: None,
        },
        if_type,
    })
}
