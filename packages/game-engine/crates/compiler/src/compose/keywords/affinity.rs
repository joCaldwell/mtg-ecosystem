//! Static keywords of a spell: affinity, undaunted and split second (CR 702.41,
//! 702.61, 702.125).
use super::*;

/// CR 702.41, 601.2f: each printed instance contributes its own generic
/// reduction using the existing stack-static cost lock.
pub(super) fn affinity(i: &Instance<'_>) -> Result<Vec<Piece>, Failure> {
    use kir::Pred;
    let line = i.line.ok_or_else(|| i.refuse("parameters"))?;
    let filter = Pred(affinity_atoms(i.keyword, &line.text)?);
    Ok(vec![reduce_generic_cast_cost(affinity_count(filter))])
}

/// CR 702.41a: count the caster's permanents as the cost locks.
pub(crate) fn affinity_count(mut filter: kir::Pred) -> kir::Amount {
    use kir::{Amount, Atom, PlayerExpr, SetExpr, ZoneExpr};
    let caster = PlayerExpr::static_controller();
    filter.0.push(Atom::ControlledBy {
        player: caster.clone(),
    });
    Amount::Count {
        set: SetExpr::Matching {
            zone: ZoneExpr::Battlefield,
            filter,
        },
    }
}

/// CR 702.125a–c: each instance reduces the spell's cost by its live
/// opponents as the common cost lock runs.
pub(super) fn undaunted(_: &Instance<'_>) -> Result<Vec<Piece>, Failure> {
    Ok(vec![reduce_generic_cast_cost(kir::Amount::CountPlayers {
        players: kir::PlayerExpr::opponents_of(kir::PlayerExpr::static_controller()),
    })])
}

/// CR 702.61a.
pub(super) fn split_second(_: &Instance<'_>) -> Result<Vec<Piece>, Failure> {
    Ok(vec![Piece::Static(StaticAbility {
        functioning_zone: FunctioningZone::Stack,
        effect: kir::StaticEffect::Rule {
            rule: kir::Rule::RestrictStackActions,
            condition: None,
        },
    })])
}

fn reduce_generic_cast_cost(multiplier: kir::Amount) -> Piece {
    use kir::{PlayerExpr, Priced, Rule, Scope};
    Piece::Static(StaticAbility {
        functioning_zone: FunctioningZone::Stack,
        effect: kir::StaticEffect::Rule {
            rule: Rule::CostChange {
                of: Priced::Spells {
                    affects: Scope::Source,
                    caster: PlayerExpr::static_controller(),
                    cast_from: None,
                    casts: kir::SpellCasts::Every,
                    paid: None,
                },
                change: generic_reduction(multiplier),
            },
            condition: None,
        },
    })
}

/// The reviewed correspondence between one printed affinity quality and its
/// typed predicate (CR 702.41a). Used by the printed proof and lowering.
pub(in crate::compose) fn affinity_atoms(
    keyword: &ast::KeywordInstance,
    text: &str,
) -> Result<Vec<kir::Atom>, Failure> {
    use kir::{Atom, Pred};
    let quality = text
        .strip_prefix("Affinity for ")
        .ok_or_else(|| unsupported("keyword", "keyword:affinity:parameters"))?;
    let reject = || unsupported("keyword", format!("keyword:affinity:parameters:{quality}"));
    let filter = keyword.filter.as_deref().ok_or_else(reject)?;
    let types = |kinds: &[&str]| only(filter, "types", &filter.types, kinds);
    let union = permanent_union(filter);
    Ok(match quality {
        "artifacts" if types(&["artifact"]) => {
            vec![Atom::Type {
                kind: CardKind::Artifact,
            }]
        }
        "creatures" if types(&["creature"]) => {
            vec![Atom::Type {
                kind: CardKind::Creature,
            }]
        }
        "artifact creatures" if types(&["artifact", "creature"]) => {
            vec![
                Atom::Type {
                    kind: CardKind::Artifact,
                },
                Atom::Type {
                    kind: CardKind::Creature,
                },
            ]
        }
        "enchantments" if types(&["enchantment"]) => {
            vec![Atom::Type {
                kind: CardKind::Enchantment,
            }]
        }
        "tokens"
            if present_fields(filter) == ["cls"]
                && filter.cls == Some(ast::ObjectFilterCls::Token) =>
        {
            vec![Atom::Token]
        }
        "historic permanents"
            if matches!(union, Some([legendary, artifact, saga])
                if only(legendary, "supertypes", &legendary.supertypes, &["legendary"])
                    && only(artifact, "types", &artifact.types, &["artifact"])
                    && only(saga, "subtypes", &saga.subtypes, &["Saga"])) =>
        {
            vec![Atom::AnyOf {
                alternatives: vec![
                    Pred(vec![Atom::LEGENDARY]),
                    Pred(vec![Atom::Type {
                        kind: CardKind::Artifact,
                    }]),
                    Pred(vec![Atom::Subtype {
                        subtype: "Saga".into(),
                    }]),
                ],
            }]
        }
        "outlaws"
            if union.is_some_and(|union| {
                union.len() == OUTLAWS.len()
                    && union
                        .iter()
                        .zip(OUTLAWS)
                        .all(|(f, subtype)| only(f, "subtypes", &f.subtypes, &[subtype]))
            }) =>
        {
            vec![Atom::AnyOf {
                alternatives: OUTLAWS
                    .into_iter()
                    .map(|subtype| {
                        Pred(vec![Atom::Subtype {
                            subtype: subtype.into(),
                        }])
                    })
                    .collect(),
            }]
        }
        _ => {
            let subtype = match quality {
                "Equipment" => quality,
                "Allies" => "Ally",
                "Elves" => "Elf",
                "Swamps" => "Swamp",
                "Forests" => "Forest",
                "Mountains" => "Mountain",
                "Islands" => "Island",
                "Plains" => "Plains",
                "Gates" => "Gate",
                "Towns" => "Town",
                "Foods" => "Food",
                _ => quality
                    .strip_suffix('s')
                    .filter(|s| kir::is_creature_subtype(s))
                    .ok_or_else(reject)?,
            };
            if !only(filter, "subtypes", &filter.subtypes, &[subtype]) {
                return Err(reject());
            }
            vec![Atom::Subtype {
                subtype: subtype.into(),
            }]
        }
    })
}

/// The outlaw creature types of "affinity for outlaws", in printed order.
const OUTLAWS: [&str; 5] = ["Assassin", "Mercenary", "Pirate", "Rogue", "Warlock"];

/// Whether `filter` prints only the string list `name`, exactly `values`
/// (`{"types": ["artifact"]}`).
pub(super) fn only(
    filter: &ast::ObjectFilter,
    name: &str,
    list: &Option<Vec<String>>,
    values: &[&str],
) -> bool {
    present_fields(filter) == [name] && strings(list) == values
}

/// "[quality] permanents": a permanent class over one union of
/// alternatives, which are returned in printed order.
fn permanent_union(filter: &ast::ObjectFilter) -> Option<&[ast::ObjectFilter]> {
    if present_fields(filter) != ["all_of", "cls"]
        || filter.cls != Some(ast::ObjectFilterCls::Permanent)
    {
        return None;
    }
    let [union] = filter.all_of.as_deref()? else {
        return None;
    };
    if present_fields(union) != ["any_of"] {
        return None;
    }
    union.any_of.as_deref()
}

/// CR 601.2f: reduce by one generic mana per instance.
pub(crate) fn generic_reduction(multiplier: kir::Amount) -> kir::CostChange {
    use kir::{CostChange, ManaChange};
    CostChange::of(
        ManaChange::Reduce {
            mana: ManaCost::new(1, vec![]),
            floor: false,
            colored_only: false,
        },
        Some(multiplier),
    )
}
