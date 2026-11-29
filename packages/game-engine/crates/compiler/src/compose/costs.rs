//! Cost table: each printed cost term lowers independently, then the complete
//! term set selects one runtime cost. A term set the runtime cannot pay as one
//! atomic cost is rejected; no term is dropped or reordered.
//!
//! CR 602.1a (cost before the colon), 118.1-118.3 (costs are paid in full),
//! 701.21a (sacrifice), 106.1/107.4 (mana symbols), 119.4 (paying life) -
//! pinned 2026-09-25.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;

pub(crate) mod chosen;

#[derive(Default)]
struct Terms {
    tap: bool,
    mana: Option<ManaCost>,
    hybrid: Vec<ColorHybridSymbol>,
    x: bool,
    sacrifice_source: bool,
    sacrifice_other: Option<SacrificeOther>,
    chosen: Option<ChosenObjectCost>,
    life: Option<Quantity>,
    counters: Option<RemoveCounterCost>,
}

fn duplicate() -> Failure {
    unsupported("compose.cost", "repeated cost term")
}

/// "Sacrifice a/an T": one permanent of one permanent type, of one subtype,
/// or of any type in a printed union. The runtime reads the candidate's
/// derived types (CR 701.21a, 205.2a); `types` is a union and a subtype is a
/// conjunction, so a multi-type conjunction is rejected rather than widened.
struct SacrificeOther {
    count: u32,
    filter: SacrificeFilter,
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
fn sacrifice_quality(filter: &ast::ObjectFilter) -> Result<SacrificeFilter, Failure> {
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
    let mut result = SacrificeFilter {
        // CR 110.1: "a permanent" is any permanent its controller controls;
        // CR 111.1: "a token" is a token permanent.
        token: match (filter.cls, filter.non_token) {
            (None | Some(Permanent), None) => None,
            (Some(Token), None) => Some(true),
            (None | Some(Permanent), Some(true)) => Some(false),
            _ => return Err(unsupported_filter()),
        },
        ..SacrificeFilter::default()
    };
    result.types = match (strings(&filter.types), &filter.all_of) {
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
    if filter.subtypes.is_some() {
        let [subtype] = strings(&filter.subtypes) else {
            return Err(unsupported_filter());
        };
        if subtype.is_empty() || !subtype.chars().all(|c| c.is_ascii_alphabetic() || c == '-') {
            return Err(unsupported_filter());
        }
        result.subtypes = vec![subtype.clone()];
    }
    // CR 105.2: "a black creature" has that color.
    if let Some(colors) = &filter.colors {
        for color in colors {
            let color = crate::operands::color(color);
            if result.colors.contains(&color) {
                return Err(unsupported_filter());
            }
            result.colors.push(color);
        }
        // No printed sacrifice cost conjoins colors.
        if result.colors.len() != 1 {
            return Err(unsupported_filter());
        }
    }
    // A subtype is a conjunction with at most the one type it narrows.
    if !result.subtypes.is_empty() && result.types.len() > 1 {
        return Err(unsupported_filter());
    }
    Ok(result)
}

fn term(card: &Card<'_>, terms: &mut Terms, cost: &ast::Cost) -> Result<(), Failure> {
    match cost {
        ast::Cost::Discard(_) | ast::Cost::TapObjects(_) | ast::Cost::Exile(_) => {
            if terms.chosen.replace(chosen::lower(cost)?).is_some() {
                return Err(duplicate());
            }
        }
        ast::Cost::TapSelf(_) => {
            if std::mem::replace(&mut terms.tap, true) {
                return Err(duplicate());
            }
        }
        ast::Cost::Mana(mana) => {
            // Each parser symbol is one complete mana symbol; reject injected
            // braces instead of reinterpreting them.
            let mana = activation_mana(unmultiplied(mana)?, "compose.cost")?;
            if mana.base.colored.contains(&Color::C) {
                return Err(unsupported("compose.cost", "colorless-specific cost"));
            }
            if terms.mana.replace(mana.base).is_some() {
                return Err(duplicate());
            }
            terms.hybrid = mana.hybrid;
            terms.x = mana.x;
        }
        ast::Cost::Sacrifice(sacrifice) => {
            if matches!(&*sacrifice.what, ast::ObjectRef::This(this) if card.is_self(&this.noun)) {
                if std::mem::replace(&mut terms.sacrifice_source, true) {
                    return Err(duplicate());
                }
            } else if terms
                .sacrifice_other
                .replace(sacrifice_filter(&sacrifice.what)?)
                .is_some()
            {
                return Err(duplicate());
            }
        }
        // CR 119.4: a fixed positive life payment.
        ast::Cost::PayLife(pay) => {
            if pay.multiplier.is_some() {
                return Err(multiplied());
            }
            let life = fixed_positive_amount(&pay.amount)?;
            if terms.life.replace(life).is_some() {
                return Err(duplicate());
            }
        }
        ast::Cost::RemoveCounters(remove) => {
            let counters =
                crate::rules::lower_remove_counter_cost(remove, &|noun| card.is_self(noun))?;
            if terms.counters.replace(counters).is_some() {
                return Err(duplicate());
            }
        }
        other => return Err(unread(other)),
    }
    Ok(())
}

/// CR 602.1a: an activated ability is printed "[cost]: [effect]", its cost a
/// comma-separated list. Each AST term must be the printed term at the same
/// position: `{T}` for tapping, the same mana symbols for mana, and a
/// "Sacrifice" phrase for a sacrifice. Reference binding does not cover tap
/// and mana terms, so this keeps a changed cost from lowering.
pub(super) fn printed(costs: &[ast::Cost], line: &str) -> Result<(), Failure> {
    let mismatch = || unsupported("compose.cost", "printed cost differs from the AST");
    let (text, _) = line.split_once(": ").ok_or_else(mismatch)?;
    // An ability word and its dash precede the cost (CR 207.2c).
    let text = text
        .rsplit_once(" \u{2014} ")
        .map_or(text, |(_, rest)| rest);
    let terms: Vec<&str> = text.split(", ").collect();
    if terms.len() != costs.len() {
        return Err(mismatch());
    }
    for (term, cost) in terms.into_iter().zip(costs) {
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
            ast::Cost::Discard(_) | ast::Cost::TapObjects(_) | ast::Cost::Exile(_) => {
                chosen::matches_printed(&chosen::lower(cost)?, term)
            }
            other => return Err(unread(other)),
        };
        if !same {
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
    let ActivationCost::Mana { cost } = lower(card, std::slice::from_ref(mana))? else {
        return Err(exile_gap());
    };
    Ok(Some((
        ActivationCost::ExileSource { mana: cost },
        FunctioningZone::Graveyard,
    )))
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
    if costs.is_empty() {
        return Err(unsupported("compose.cost", "missing activation cost"));
    }
    let mut terms = Terms::default();
    for cost in costs {
        term(card, &mut terms, cost)?;
    }
    let Terms {
        tap,
        mana,
        hybrid,
        x,
        sacrifice_source,
        sacrifice_other,
        chosen,
        life,
        counters,
    } = terms;
    if let Some(mut cost) = chosen {
        if sacrifice_source || sacrifice_other.is_some() || life.is_some() || counters.is_some() {
            return Err(unsupported(
                "compose.cost",
                "unsupported chosen-object cost combination",
            ));
        }
        cost.tap_source = tap;
        cost.mana = mana;
        return Ok((ActivationCost::ChooseObjects(cost), hybrid, x));
    }
    if life.is_some() || counters.is_some() {
        if sacrifice_other.is_some() {
            return Err(unsupported(
                "compose.cost",
                "life or counter payment with another sacrificed permanent",
            ));
        }
        // CR 602.2b, 118.3: "{T}, Pay N life, Sacrifice [this]" keeps its
        // atomic ordered batch; every other source-bound term set is paid
        // by the composite cost after its mana (CR 601.2h, 119.4, 122.1).
        let cost = match (tap, mana, sacrifice_source, life, counters) {
            (true, None, true, Some(life), None) => {
                ActivationCost::TapPayLifeSacrificeSource { life }
            }
            (tap, mana, sacrifice, pay_life, counters) => ActivationCost::Composite {
                costs: PermanentActivationCosts {
                    remove_source_counters: counters,
                    tap,
                    mana,
                    sacrifice,
                    pay_life,
                },
            },
        };
        return Ok((cost, hybrid, x));
    }
    let cost = match (tap, mana, sacrifice_source, sacrifice_other) {
        // CR 602.2b: tapping the source and mana are paid with the chosen
        // sacrifice as one complete cost.
        (
            tap,
            mana,
            false,
            Some(SacrificeOther {
                count,
                filter,
                another,
            }),
        ) => ActivationCost::SacrificePermanent {
            count,
            filter,
            mana,
            tap,
            another,
        },
        (_, _, _, Some(_)) => {
            return Err(unsupported(
                "compose.cost",
                "sacrificing another permanent and the source",
            ));
        }
        (true, None, false, None) => ActivationCost::TapSource,
        (false, Some(cost), false, None) => ActivationCost::Mana { cost },
        (false, None, true, None) if card.kind == CardKind::Creature => {
            ActivationCost::SacrificeSource
        }
        (tap, mana, sacrifice, None) => ActivationCost::Composite {
            costs: PermanentActivationCosts {
                remove_source_counters: None,
                tap,
                mana,
                sacrifice,
                pay_life: None,
            },
        },
    };
    Ok((cost, hybrid, x))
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
        || spell.additional_sacrifice.is_some()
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
    spell.additional_sacrifice = Some(filter);
    Ok(())
}
