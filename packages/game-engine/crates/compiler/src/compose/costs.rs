//! Each cost term lowers in its printed position. CR 601.2h governs the
//! order in which the player pays the completed, locked cost.
//!
//! CR 602.1a (cost before the colon), 118.1-118.3 (costs are paid in full),
//! 701.21a (sacrifice), 106.1/107.4 (mana symbols), 119.4 (paying life) -
//! pinned 2026-09-25.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;

pub(crate) mod chosen;

fn duplicate() -> Failure {
    unsupported("compose.cost", "repeated cost term")
}

/// "Sacrifice a/an T": one permanent of one permanent type, of one subtype,
/// or of any type in a printed union. The runtime reads the candidate's
/// derived types (CR 701.21a, 205.2a); `types` is a union and a subtype is a
/// conjunction, so a multi-type conjunction is rejected rather than widened.
struct SacrificeOther {
    count: u32,
    filter: Pred,
    another: bool,
}

/// "N [filter]": a fixed positive number of chosen objects, with no "up
/// to", group constraint or random choice (CR 107.1a, 701.21a).
pub(super) fn chosen_objects(what: &ast::ObjectRef) -> Option<(&ast::ObjectFilter, u32)> {
    let ast::ObjectRef::Filter(what) = what else {
        return None;
    };
    let ast::ObjectRefFilter {
        filter,
        count,
        up_to: None,
        group_constraints: None,
        random: None,
    } = &**what
    else {
        return None;
    };
    Some((filter, fixed_count(count).filter(|n| *n > 0)?))
}

/// "your graveyard" (CR 404.1), with no position or depth.
pub(super) fn your_graveyard(zone: &ast::ZoneRef) -> bool {
    matches!(zone, ast::ZoneRef {
        zone: ast::Zone::Graveyard,
        position: None,
        depth: None,
        owner: Some(owner),
    } if matches!(**owner, ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner::Your))
}

/// The parser spells a printed "A or B" type union as
/// allOf[anyOf[{types:[A]}, {types:[B]}, ...]]; the printed type names.
fn type_union(all_of: &[ast::ObjectFilter]) -> Option<Vec<&str>> {
    let [union] = all_of else {
        return None;
    };
    if present_fields(union) != ["any_of"] {
        return None;
    }
    union
        .any_of
        .as_deref()?
        .iter()
        .map(|alternative| {
            match (
                present_fields(alternative).as_slice(),
                strings(&alternative.types),
            ) {
                (["types"], [only]) => Some(only.as_str()),
                _ => None,
            }
        })
        .collect()
}

/// The symbols of an unmultiplied mana term. "{1} for each ..." has no
/// fixed form here.
fn unmultiplied(mana: &ast::CostMana) -> Result<&[String], Failure> {
    match mana.multiplier {
        None => Ok(&mana.symbols),
        Some(_) => Err(multiplied()),
    }
}

fn multiplied() -> Failure {
    unsupported("compose.cost", "cost:multiplied")
}

/// A cost term outside the ones the cost table reads.
fn unread(cost: &ast::Cost) -> Failure {
    unsupported("compose.cost", format!("cost:{}", variant(cost)))
}

fn sacrifice_filter(what: &ast::ObjectRef) -> Result<SacrificeOther, Failure> {
    let unsupported_filter = || unsupported("cost", "unsupported complete sacrifice filter");
    // CR 701.21a: "Sacrifice N [filter]" chooses N distinct permanents.
    let (filter, count) = chosen_objects(what).ok_or_else(unsupported_filter)?;
    // CR 109.1: "another" is any permanent other than the ability's source.
    let another = match filter.other {
        None => false,
        Some(true) => true,
        Some(false) => return Err(unsupported_filter()),
    };
    let quality = ast::ObjectFilter {
        other: None,
        ..filter.clone()
    };
    sacrifice_quality(&quality).map(|filter| SacrificeOther {
        count,
        filter,
        another,
    })
}

/// The quality a sacrificed permanent must have.
fn sacrifice_quality(filter: &ast::ObjectFilter) -> Result<Pred, Failure> {
    use ast::ObjectFilterCls::{Permanent, Token};
    let unsupported_filter = || unsupported("cost", "unsupported complete sacrifice filter");
    let kind = |name: &str| -> Result<CardKind, Failure> {
        match card_kind(name, "sacrifice") {
            Ok(
                kind @ (CardKind::Creature
                | CardKind::Artifact
                | CardKind::Enchantment
                | CardKind::Land),
            ) => Ok(kind),
            _ => Err(unsupported_filter()),
        }
    };
    let fields = present_fields(filter);
    if fields.is_empty()
        || fields.iter().any(|field| {
            !matches!(
                *field,
                "cls" | "non_token" | "types" | "all_of" | "subtypes" | "colors"
            )
        })
    {
        return Err(unsupported_filter());
    }
    // CR 110.1, 111.1: a token is a permanent, with a token identity.
    let token = match (filter.cls, filter.non_token) {
        (None | Some(Permanent), None) => None,
        (Some(Token), None) => Some(Atom::Token),
        (None | Some(Permanent), Some(true)) => Some(Atom::NotToken),
        _ => return Err(unsupported_filter()),
    };
    let types = match (strings(&filter.types), &filter.all_of) {
        ([], None) if filter.types.is_none() => vec![],
        ([only], None) => vec![kind(only)?],
        ([], Some(all_of)) if filter.types.is_none() => {
            let mut kinds = vec![];
            for name in type_union(all_of).ok_or_else(unsupported_filter)? {
                let kind = kind(name)?;
                if kinds.contains(&kind) {
                    return Err(unsupported_filter());
                }
                kinds.push(kind);
            }
            if kinds.len() < 2 {
                return Err(unsupported_filter());
            }
            kinds
        }
        _ => return Err(unsupported_filter()),
    };
    let mut atoms = match types.as_slice() {
        [] => vec![],
        [kind] => vec![Atom::Type { kind: *kind }],
        _ => vec![Atom::AnyType { kinds: types }],
    };
    if filter.subtypes.is_some() {
        let [subtype] = strings(&filter.subtypes) else {
            return Err(unsupported_filter());
        };
        if matches!(atoms.as_slice(), [Atom::AnyType { .. }])
            || subtype.is_empty()
            || !subtype.chars().all(|c| c.is_ascii_alphabetic() || c == '-')
        {
            return Err(unsupported_filter());
        }
        atoms.push(Atom::Subtype {
            subtype: subtype.clone(),
        });
    }
    // CR 105.2: "a black creature" has that color.
    if let Some(colors) = &filter.colors {
        let [color] = colors.as_slice() else {
            return Err(unsupported_filter());
        };
        atoms.push(Atom::Color {
            color: crate::operands::color(color),
        });
    }
    atoms.extend(token);
    Ok(Pred(atoms))
}

/// CR 602.1a: an activated ability is printed "[cost]: [effect]", its cost a
/// comma-separated list. Each AST term must be the printed term at the same
/// position: `{T}` for tapping, the same mana symbols for mana, and a
/// "Sacrifice" phrase for a sacrifice. Chosen terms must instead occupy
/// their full recorded P6 span in the pinned source.
pub(super) fn printed(costs: &[ast::Cost], line: &SourceLine) -> Result<(), Failure> {
    let mismatch = || unsupported("compose.cost", "printed cost differs from the AST");
    let (text, _) = line.text.split_once(": ").ok_or_else(mismatch)?;
    let end = text.len();
    if costs.is_empty() {
        return Err(mismatch());
    }
    // An ability word and its dash precede the cost (CR 207.2c).
    let text = text
        .rsplit_once(" \u{2014} ")
        .map_or(text, |(_, rest)| rest);
    let mut start = end - text.len();
    for (index, cost) in costs.iter().enumerate() {
        let chosen = matches!(cost, ast::Cost::Discard(_) | ast::Cost::TapObjects(_))
            || matches!(cost, ast::Cost::Exile(exile) if !matches!(*exile.what, ast::ObjectRef::This(_)));
        let rest = line.text.get(start..end).ok_or_else(mismatch)?;
        let term_end = if chosen {
            let span = line.recorded_costs.get(&index).ok_or_else(mismatch)?;
            if span.start != start || span.end <= span.start || span.end > end {
                return Err(mismatch());
            }
            span.end
        } else {
            start + rest.find(", ").unwrap_or(rest.len())
        };
        let term = line.text.get(start..term_end).ok_or_else(mismatch)?;
        let same = match cost {
            ast::Cost::TapSelf(_) => term == "{T}",
            ast::Cost::Mana(mana) => {
                term == unmultiplied(mana)?
                    .iter()
                    .map(|s| format!("{{{s}}}"))
                    .collect::<String>()
            }
            ast::Cost::Sacrifice(_) => term.starts_with("Sacrifice "),
            ast::Cost::PayLife(_) => term.starts_with("Pay "),
            ast::Cost::RemoveCounters(_) => term.starts_with("Remove "),
            ast::Cost::Exile(exile) if matches!(*exile.what, ast::ObjectRef::This(_)) => {
                exile.from.as_deref().is_some_and(your_graveyard)
                    && term == "Exile this card from your graveyard"
            }
            ast::Cost::Discard(_) | ast::Cost::TapObjects(_) | ast::Cost::Exile(_) => chosen,
            other => return Err(unread(other)),
        };
        if !same {
            return Err(mismatch());
        }
        if index + 1 == costs.len() {
            if term_end != end {
                return Err(mismatch());
            }
        } else if line
            .text
            .get(term_end..end)
            .is_some_and(|rest| rest.starts_with(", "))
        {
            start = term_end + 2;
        } else {
            return Err(mismatch());
        }
    }
    Ok(())
}

fn exile_gap() -> Failure {
    unsupported(
        "compose.cost",
        "activation exile cost outside the block tables",
    )
}

/// CR 113.6j, 602.2a-b, 701.13a: the cost defines which zone this
/// activation comes from. Only one fixed mana term and the exact source
/// card in its owner's graveyard are admitted; a hand exile cost rejects.
pub(super) fn exile_source(
    card: &Card<'_>,
    costs: &[ast::Cost],
) -> Result<Option<(ActivationCost, FunctioningZone)>, Failure> {
    if !costs.iter().any(|term| {
        matches!(term, ast::Cost::Exile(exile) if matches!(*exile.what, ast::ObjectRef::This(_)))
    }) {
        return Ok(None);
    }
    let [mana @ ast::Cost::Mana(_), ast::Cost::Exile(exile)] = costs else {
        return Err(exile_gap());
    };
    if !matches!(&*exile.what, ast::ObjectRef::This(this) if this.noun == "card")
        || !exile.from.as_deref().is_some_and(your_graveyard)
    {
        return Err(exile_gap());
    }
    let ActivationCost(mut terms) = lower(card, std::slice::from_ref(mana))?;
    terms.push(CostTerm::Object {
        cost: ObjectCost::Source {
            action: ChosenCostAction::ExileFromGraveyard,
        },
    });
    Ok(Some((ActivationCost(terms), FunctioningZone::Graveyard)))
}

/// A cost whose mana term announces nothing: a keyword or graveyard
/// activation has no announcement route for X or hybrid symbols.
pub(super) fn lower(card: &Card<'_>, costs: &[ast::Cost]) -> Result<ActivationCost, Failure> {
    match announced(card, costs)? {
        (cost, hybrid, false) if hybrid.is_empty() => Ok(cost),
        _ => Err(unsupported(
            "source.mana_cost",
            "variable/hybrid/Phyrexian/special mana is not supported",
        )),
    }
}

/// CR 107.3a, 107.4e-f, 602.2b: the cost with its fixed mana, and the hybrid
/// symbols and leading X its activation announces.
pub(super) fn announced(
    card: &Card<'_>,
    costs: &[ast::Cost],
) -> Result<(ActivationCost, Vec<ColorHybridSymbol>, bool), Failure> {
    announced_terms(costs, &|noun| card.is_self(noun))
}

/// Both routes read the same printed terms. The caller supplies its own
/// CR 602/605 announcement site and checks which bindings it can supply.
pub(crate) fn announced_terms(
    costs: &[ast::Cost],
    is_self: &dyn Fn(&str) -> bool,
) -> Result<(ActivationCost, Vec<ColorHybridSymbol>, bool), Failure> {
    if costs.is_empty() {
        return Err(unsupported("compose.cost", "missing activation cost"));
    }
    let mut terms = Vec::with_capacity(costs.len());
    let mut hybrid = Vec::new();
    let mut x = false;
    for cost in costs {
        let term = match cost {
            ast::Cost::TapSelf(_) => CostTerm::TapSource,
            ast::Cost::Mana(mana) => {
                // A parser symbol is a complete symbol. Reject embedded
                // braces instead of reinterpreting them as other terms.
                let mana = activation_mana(unmultiplied(mana)?, "compose.cost")?;
                if mana.base.colored.contains(&Color::C) {
                    return Err(unsupported("compose.cost", "colorless-specific cost"));
                }
                hybrid = mana.hybrid;
                x = mana.x;
                CostTerm::Mana { cost: mana.base }
            }
            ast::Cost::Sacrifice(sacrifice) => {
                use ChosenCostAction::Sacrifice;
                let cost = if matches!(&*sacrifice.what, ast::ObjectRef::This(this) if is_self(&this.noun))
                {
                    ObjectCost::Source { action: Sacrifice }
                } else {
                    let SacrificeOther {
                        count,
                        filter,
                        another,
                    } = sacrifice_filter(&sacrifice.what)?;
                    ObjectCost::Chosen(ChosenObjectCost {
                        action: Sacrifice,
                        count,
                        filter,
                        another,
                        minimum_power: None,
                    })
                };
                CostTerm::Object { cost }
            }
            ast::Cost::Discard(_) | ast::Cost::TapObjects(_) | ast::Cost::Exile(_) => {
                CostTerm::Object {
                    cost: ObjectCost::Chosen(chosen::lower(cost)?),
                }
            }
            ast::Cost::PayLife(pay) => {
                if pay.multiplier.is_some() {
                    return Err(multiplied());
                }
                CostTerm::PayLife {
                    amount: fixed_positive_amount(&pay.amount)?,
                }
            }
            ast::Cost::RemoveCounters(remove) => CostTerm::RemoveSourceCounters {
                cost: crate::rules::lower_remove_counter_cost(remove, is_self)?,
            },
            other => return Err(unread(other)),
        };
        if terms.iter().any(|prior| same_slot(prior, &term)) {
            return Err(duplicate());
        }
        terms.push(term);
    }
    Ok((ActivationCost(terms), hybrid, x))
}

fn same_slot(left: &CostTerm, right: &CostTerm) -> bool {
    if let (CostTerm::Object { cost: left }, CostTerm::Object { cost: right }) = (left, right) {
        return std::mem::discriminant(left) == std::mem::discriminant(right);
    }
    std::mem::discriminant(left) == std::mem::discriminant(right)
}

/// CR 601.2b, 601.2f-h, 701.21a: "As an additional cost to cast this spell,
/// sacrifice a/an [quality]." The caster chooses the permanent after mana
/// and sacrifices it as part of the total cost; every other additional cost
/// has no runtime row and rejects.
pub(super) fn spell_additional(
    costs: &[ast::Cost],
    line: &str,
    spell: &mut SpellProgram,
) -> Result<(), Failure> {
    let reject =
        |detail: &str| unsupported("additional-cost", format!("kind:additional-cost:{detail}"));
    let [cost] = costs else {
        return Err(reject("terms"));
    };
    let ast::Cost::Sacrifice(sacrifice) = cost else {
        return Err(reject(&variant(cost)));
    };
    if !line.starts_with("As an additional cost to cast this spell, sacrifice ")
        || !spell.additional_costs.is_empty()
    {
        return Err(reject("printed"));
    }
    let SacrificeOther {
        count,
        filter,
        another,
    } = sacrifice_filter(&sacrifice.what).map_err(|_| reject("sacrifice-filter"))?;
    if count != 1 || another {
        return Err(reject("sacrifice_count"));
    }
    spell.additional_costs.push(CostTerm::Object {
        cost: ObjectCost::Chosen(ChosenObjectCost {
            action: ChosenCostAction::Sacrifice,
            filter,
            count,
            minimum_power: None,
            another,
        }),
    });
    Ok(())
}
