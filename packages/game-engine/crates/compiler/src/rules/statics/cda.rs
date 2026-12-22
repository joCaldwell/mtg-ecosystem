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
/// ability. `None` means the block is some other static.
pub(crate) fn every_creature_type_cda(effect: &ast::StaticEffect) -> Option<Result<(), Failure>> {
    let ast::StaticEffect::CdaTypes(x) = effect else {
        return None;
    };
    Some(
        if crate::references::names_source(&x.what) && every_creature_type(&x.change) {
            Ok(())
        } else {
            Err(gap("cda-types"))
        },
    )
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
            let value = cda_value(&part.value)?;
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

/// CR 208.2a: the values a characteristic-defining ability can define.
/// Each reads public facts continuously (CR 604.3); anything else rejects
/// by name under `static:cda-pt:*`.
pub(in crate::rules) fn cda_value(value: &ast::Amount) -> Result<Amount, Failure> {
    use ast::Amount as A;
    Ok(match value {
        A::Fixed(n) if n.value >= 0 => Amount::fixed(n.value),
        A::Count(n) => Amount::Count {
            set: count_set(&n.of)?,
        },
        A::Plus(x) => {
            let mut terms = Vec::new();
            for term in [&x.a, &x.b] {
                match cda_value(term)? {
                    Amount::Sum { terms: inner } => terms.extend(inner),
                    other => terms.push(other),
                }
            }
            Amount::Sum { terms }
        }
        A::Twice(x) => Amount::Times {
            factor: Quantity::from(2),
            of: Box::new(cda_value(&x.of)?),
        },
        A::Devotion(_) => amount(value)?,
        // CR 122.1: the counters you or your opponents have.
        A::CounterCount(count) if matches!(*count.on, ast::AmountCounterCountOn::PlayerRef(_)) => {
            amount(value)?
        }
        // CR 119.1, 604.3: your own life total.
        A::LifeTotal(total) if matches!(&*total.of, ast::PlayerRef::You(_)) => Amount::LifeOf {
            player: PlayerExpr::static_controller(),
        },
        // CR 700.5: the mana symbols of one color among the mana costs of
        // the permanents you control are your devotion to that color.
        A::ManaSymbols(x)
            if present_fields(&x.r#in) == ["cls", "control"]
                && x.r#in.cls == Some(ast::ObjectFilterCls::Permanent)
                && x.r#in.control == Some(ast::ObjectFilterControl::You) =>
        {
            Amount::Devotion {
                player: PlayerExpr::static_controller(),
                colors: vec![color(&x.color)],
            }
        }
        A::AttributeExtremum(x)
            if x.extremum == ast::AmountAttributeExtremumExtremum::Maximum
                && x.attribute == ast::ObjectFilterImplicitComparisonAttribute::ManaValue =>
        {
            let set = cda_set(&x.among)?;
            if matches!(
                set,
                SetExpr::Matching {
                    zone: ZoneExpr::Hand { .. },
                    ..
                }
            ) {
                return Err(gap("cda-pt:greatest:zone"));
            }
            // A static ability's own allocator: no enclosing binder.
            Amount::greatest_stat_of(0, set, kir::Stat::ManaValue)
        }
        A::DistinctCount(x) => {
            use ast::AmountDistinctCountCharacteristic as C;
            let characteristic = match x.characteristic {
                C::CardType => kir::DistinctCharacteristic::CardType,
                C::BasicLandType => kir::DistinctCharacteristic::BasicLandType,
                C::Color => kir::DistinctCharacteristic::Color,
                other => return Err(gap(&format!("cda-pt:distinct:{}", variant(&other)))),
            };
            let ast::ObjectRef::Each(each) = &*x.among else {
                return Err(gap("cda-pt:distinct:among"));
            };
            Amount::Distinct {
                set: cda_set(&each.filter)?,
                characteristic,
            }
        }
        other => return Err(gap(&format!("cda-pt:amount:{}", variant(other)))),
    })
}

/// CR 301.5a, 303.4b: a count may name one attachment host at its top,
/// "each Aura attached to it": the source, or the permanent the source is
/// attached to, as the block account resolves the host. Any other host
/// (a player, a target, a recipient, an unresolved "it") keeps
/// `cda-pt:filter:attached_to`.
pub(super) fn count_set(filter: &ast::ObjectFilter) -> Result<SetExpr, Failure> {
    // The account's table is keyed by the printed node, so the host is
    // read from `filter` itself, not from the copy without it.
    let Some(host) = filter.attached_to.as_deref() else {
        return cda_set(filter);
    };
    let mut terms = filter.clone();
    terms.attached_to = None;
    // A quoted static's source is its holder, a host no count binds.
    let host = match host {
        ast::DamageHistoryPredicateSourceTo::ObjectRef(node) if !crate::references::in_quoted() => {
            if crate::references::names_source(node) {
                kir::Ref::Source
            } else if crate::references::names_attached_host(node) {
                kir::Ref::AttachedTo
            } else {
                return Err(gap("cda-pt:filter:attached_to"));
            }
        }
        _ => return Err(gap("cda-pt:filter:attached_to")),
    };
    match cda_set(&terms)? {
        SetExpr::Matching {
            zone: ZoneExpr::Battlefield,
            mut filter,
        } => {
            filter.0.push(kir::Atom::AttachedTo { host });
            Ok(SetExpr::battlefield(filter))
        }
        _ => Err(gap("cda-pt:filter:attached_to")),
    }
}

/// CR 400.2, 404.2: the public objects a characteristic-defining count
/// reads: permanents, graveyard cards, or a whole hand (whose size is
/// public). "You" is the source's controller, or its owner outside the
/// battlefield and stack (CR 109.4, 109.5).
fn cda_set(filter: &ast::ObjectFilter) -> Result<SetExpr, Failure> {
    use ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner as Owner;
    let mut terms = filter.clone();
    let zone = match terms.zone.take().as_deref() {
        None
        | Some(ast::ZoneRef {
            zone: ast::Zone::Battlefield,
            depth: None,
            position: None,
            owner: None,
        }) => ZoneExpr::Battlefield,
        Some(ast::ZoneRef {
            zone: zone @ (ast::Zone::Graveyard | ast::Zone::Hand),
            depth: None,
            position: None,
            owner,
        }) => {
            let of = match owner.as_deref() {
                Some(Owner::Your) => PlayerExpr::static_controller(),
                Some(Owner::AllOpponents | Owner::EachOpponent) => {
                    PlayerExpr::opponents_of(PlayerExpr::static_controller())
                }
                Some(Owner::AllPlayers | Owner::EachPlayer | Owner::Any) => PlayerExpr::EachPlayer,
                _ => return Err(gap("cda-pt:zone-owner")),
            };
            match zone {
                ast::Zone::Hand => ZoneExpr::Hand { of },
                _ if of == PlayerExpr::EachPlayer => ZoneExpr::Graveyards,
                _ => ZoneExpr::Graveyard { of },
            }
        }
        Some(_) => return Err(gap("cda-pt:zone")),
    };
    if zone != ZoneExpr::Battlefield && terms.cls == Some(ast::ObjectFilterCls::Card) {
        terms.cls = None;
    }
    // A filter term outside the static tables (snow, face-down, ...)
    // rejects in the CDA family.
    let filter = lower_static_filter(&terms).map_err(|e| {
        let term = e
            .reason
            .strip_prefix("operand:filter:")
            .unwrap_or(&e.reason);
        gap(&format!("cda-pt:filter:{term}"))
    })?;
    if matches!(zone, ZoneExpr::Hand { .. }) && !filter.0.is_empty() {
        return Err(gap("cda-pt:filtered-hand"));
    }
    Ok(SetExpr::Matching { zone, filter })
}
