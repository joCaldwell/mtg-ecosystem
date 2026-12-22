//! Cast-cost, alternative-cost, modal and hand-exile keyword lowerers (CR 702).
use super::*;

/// The printed mana symbols of a keyword cost, as written.
pub(super) fn printed_mana(symbols: &[String]) -> String {
    symbols.iter().map(|s| format!("{{{s}}}")).collect()
}

/// A keyword's single fixed mana cost, printed exactly as `"{Name} {cost}"`
/// (CR 702.29a, 702.33a, 702.34a). Hybrid, X, Phyrexian and nonmana costs
/// reject under `keyword:{name}:cost`.
pub(in crate::compose) fn keyword_mana(
    keyword: &ast::KeywordInstance,
    name: &str,
    text: &str,
) -> Result<ManaCost, Failure> {
    spelled_keyword_mana(keyword, &format!("{name} "), text)
}

/// The keyword's one fixed mana cost, printed as `text` = `prefix` + cost.
pub(super) fn spelled_keyword_mana(
    keyword: &ast::KeywordInstance,
    prefix: &str,
    text: &str,
) -> Result<ManaCost, Failure> {
    let costs = keyword.cost.as_deref().unwrap_or_default();
    let reject = || unsupported("keyword", format!("keyword:{}:cost", keyword.keyword));
    let [ast::Cost::Mana(mana)] = costs else {
        return Err(reject());
    };
    let ast::CostMana {
        symbols,
        multiplier: None,
    } = &**mana
    else {
        return Err(reject());
    };
    if (keyword.keyword != "typecycling" && keyword.filter.is_some())
        || symbols.is_empty()
        || symbols
            .iter()
            .any(|s| s.is_empty() || s.contains(['{', '}']))
        || text != format!("{prefix}{}", printed_mana(symbols))
    {
        return Err(reject());
    }
    let mana = mana_cost(&printed_mana(symbols)).map_err(|_| reject())?;
    if mana.colored.contains(&Color::C) {
        return Err(reject());
    }
    Ok(mana)
}

/// CR 702.35a: "Madness [cost]"'s one fixed mana cost.
pub(in crate::compose) fn madness(
    keyword: &ast::KeywordInstance,
    text: &str,
) -> Result<ManaCost, Failure> {
    keyword_mana(keyword, "Madness", text)
}

/// CR 702.94a: "Miracle [cost]"'s one fixed mana cost.
pub(in crate::compose) fn miracle(
    keyword: &ast::KeywordInstance,
    text: &str,
) -> Result<ManaCost, Failure> {
    keyword_mana(keyword, "Miracle", text)
}

/// CR 702.143a: "Foretell [cost]" means "During your turn, you may pay {2}
/// and exile this card from your hand face down. Cast it on a later turn for
/// [cost] rather than its mana cost."
pub(in crate::compose) fn foretell(
    keyword: &ast::KeywordInstance,
    text: &str,
) -> Result<HandExileAction, Failure> {
    Ok(HandExileAction {
        cost: ManaCost {
            generic: Quantity::from(2),
            colored: vec![],
        },
        timing: HandExileTiming::OwnersTurn,
        exiled: HandExiled::Foretold {
            cast_cost: keyword_mana(keyword, "Foretell", text)?,
        },
    })
}

/// CR 702.62a: "Suspend N—[cost]" exiles this card from its owner's hand
/// face up with N time counters ([`HandExileTiming::CouldBeginToCast`]),
/// and is the two exile triggers counting them down to a free play.
pub(in crate::compose) fn suspend(
    keyword: &ast::KeywordInstance,
    block: u32,
    text: &str,
) -> Result<(HandExileAction, [TriggeredAbility; 2]), Failure> {
    let amount = amount(keyword).ok_or_else(|| unsupported("keyword", "keyword:suspend:amount"))?;
    let cost = spelled_keyword_mana(keyword, &format!("Suspend {amount}—"), text)?;
    Ok((
        HandExileAction {
            cost,
            timing: HandExileTiming::CouldBeginToCast,
            exiled: HandExiled::WithCounters {
                counter: kir::CounterKind::Time,
                amount,
            },
        },
        [
            TriggeredAbility::suspend_upkeep(block),
            TriggeredAbility::suspend_last_counter(block),
        ],
    ))
}

/// A keyword's single mana cost as printed, when it has exactly one.
pub(super) fn single_mana(keyword: &ast::KeywordInstance) -> Option<String> {
    match keyword.cost.as_deref()? {
        [ast::Cost::Mana(mana)] if mana.multiplier.is_none() => Some(printed_mana(&mana.symbols)),
        _ => None,
    }
}

/// CR 702.74a: "Evoke [cost]" is an alternative cost of this permanent
/// spell; its sacrifice trigger is [`TriggeredAbility::evoke_sacrifice`].
pub(in crate::compose) fn evoke(
    keyword: &ast::KeywordInstance,
    block: u32,
    line: &SourceLine,
) -> Result<OptionalCostDeclaration, Failure> {
    Ok(OptionalCostDeclaration {
        identity: mtg_contracts::EVOKE_COST.into(),
        source_block: block,
        terms: costs::keyword(keyword, line)?,
        repeatable: false,
        permanent_completion: None,
        condition: None,
    })
}

/// CR 702.109a: "Dash [cost]" is an alternative cost of this creature
/// spell; its haste and end-step return follow from paying it.
pub(in crate::compose) fn dash(
    keyword: &ast::KeywordInstance,
    block: u32,
    text: &str,
) -> Result<OptionalCostDeclaration, Failure> {
    Ok(OptionalCostDeclaration {
        identity: mtg_contracts::DASH_COST.into(),
        source_block: block,
        terms: vec![CostTerm::Mana {
            cost: keyword_mana(keyword, "Dash", text)?,
        }],
        repeatable: false,
        permanent_completion: Some(mtg_contracts::PermanentCompletion {
            grant_haste: true,
            delayed: mtg_contracts::kir::Node::delayed_permanent_move(
                block,
                mtg_contracts::kir::DelayedEvent::step(
                    mtg_contracts::BeginningStep::End,
                    mtg_contracts::kir::PlayerExpr::EachPlayer,
                    false,
                ),
                mtg_contracts::kir::Destination::OwnerHand,
            ),
        }),
        condition: None,
    })
}

/// CR 702.138a: "Escape—[mana], Exile [N] other cards from your
/// graveyard.", printed exactly; other escape costs reject.
pub(in crate::compose) fn escape(
    keyword: &ast::KeywordInstance,
    text: &str,
) -> Result<EscapeCost, Failure> {
    let reject = || unsupported("keyword", "keyword:escape:cost");
    let [ast::Cost::Mana(mana), ast::Cost::Exile(exile)] =
        keyword.cost.as_deref().unwrap_or_default()
    else {
        return Err(reject());
    };
    let (
        ast::CostMana {
            symbols,
            multiplier: None,
        },
        ast::CostExile { what, from: None },
    ) = (&**mana, &**exile)
    else {
        return Err(reject());
    };
    let words = [
        "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten",
    ];
    let (filter, count) = costs::chosen_objects(what)
        .filter(|(_, n)| (2..=10).contains(n))
        .ok_or_else(reject)?;
    // "N other cards from your graveyard" (CR 109.1, 404.1).
    if present_fields(filter) != ["cls", "other", "zone"]
        || filter.cls != Some(ast::ObjectFilterCls::Card)
        || filter.other != Some(true)
        || !filter.zone.as_deref().is_some_and(costs::your_graveyard)
        || keyword.filter.is_some()
        || symbols.is_empty()
        || symbols
            .iter()
            .any(|s| s.is_empty() || s.contains(['{', '}']))
        || text
            != format!(
                "Escape\u{2014}{}, Exile {} other cards from your graveyard.",
                printed_mana(symbols),
                words[count as usize - 2]
            )
    {
        return Err(reject());
    }
    let mana = mana_cost(&printed_mana(symbols)).map_err(|_| reject())?;
    if mana.colored.contains(&Color::C) {
        return Err(reject());
    }
    Ok(EscapeCost {
        mana,
        exile_other: count,
    })
}

/// CR 702.34a: flashback substitutes its exact printed alternative cost.
pub(in crate::compose) fn flashback(
    keyword: &ast::KeywordInstance,
    line: &SourceLine,
) -> Result<(ManaCost, Option<CostTerm>), Failure> {
    let reject = || {
        unsupported(
            "keyword",
            "keyword:flashback:compound-graveyard-cast-payment",
        )
    };
    let terms = costs::keyword(keyword, line).map_err(|error| {
        if matches!(keyword.cost.as_deref(), Some([ast::Cost::Mana(_)])) {
            error
        } else {
            reject()
        }
    })?;
    let (mana, rest) = match terms.as_slice() {
        [CostTerm::Mana { cost }, rest @ ..] => (cost.clone(), rest),
        rest => (
            ManaCost {
                generic: Quantity::zero(),
                colored: vec![],
            },
            rest,
        ),
    };
    match rest {
        [] | [CostTerm::PayLife { .. }] => {}
        // Keep the existing graveyard route's fixed sacrifice domain.
        [term] if term.chosen_object().is_some_and(|cost| {
            cost.action == ChosenCostAction::Sacrifice && !cost.another
                && cost.minimum_power.is_none() && matches!(cost.fixed_count(), Some(1..=10))
                && (cost.filter == Pred::creatures()
                    || matches!(cost.filter.0.as_slice(), [Atom::Subtype { subtype }] if kir::is_basic_land_type(subtype)))
        }) => {}
        _ => return Err(reject()),
    }
    Ok((mana, rest.first().cloned()))
}

pub(in crate::compose) fn overload(
    keyword: &ast::KeywordInstance,
    block: u32,
    text: &str,
) -> Result<OptionalCostDeclaration, Failure> {
    alternate_program(
        keyword,
        mtg_contracts::OVERLOAD_COST,
        "Overload",
        block,
        text,
    )
}

/// CR 702.140a: mutate is an alternative mana cost.
pub(in crate::compose) fn mutate(
    keyword: &ast::KeywordInstance,
    block: u32,
    text: &str,
) -> Result<OptionalCostDeclaration, Failure> {
    alternate_program(keyword, mtg_contracts::MUTATE_COST, "Mutate", block, text)
}

/// An alternative mana cost that also changes the spell's program.
fn alternate_program(
    keyword: &ast::KeywordInstance,
    identity: &str,
    name: &str,
    block: u32,
    text: &str,
) -> Result<OptionalCostDeclaration, Failure> {
    Ok(OptionalCostDeclaration {
        identity: identity.into(),
        source_block: block,
        terms: vec![CostTerm::Mana {
            cost: keyword_mana(keyword, name, text)?,
        }],
        repeatable: false,
        permanent_completion: None,
        condition: None,
    })
}

pub(in crate::compose) fn alternative_mana(
    keyword: &ast::KeywordInstance,
    block: u32,
    text: &str,
) -> Result<OptionalCostDeclaration, Failure> {
    use mtg_contracts::kir::{
        Cmp, HistoryAggregate, HistoryEvent, HistoryPlayer, HistoryQuery, HistoryWindow,
    };
    let (name, condition) = match keyword.keyword.as_str() {
        // CR 702.137a: "if an opponent lost life this turn", counting an
        // opponent who has since left the game (CR 800.4).
        mtg_contracts::SPECTACLE_COST => (
            "Spectacle",
            Some(
                HistoryQuery {
                    aggregate: HistoryAggregate::Exists {},
                    ..HistoryQuery::count(
                        HistoryWindow::Turn,
                        HistoryEvent::Life { gain: false },
                        HistoryPlayer::Opponents,
                    )
                }
                .compare(Cmp::AtLeast, 1.into()),
            ),
        ),
        mtg_contracts::DISTURB_COST => ("Disturb", None),
        _ => return Err(invalid("keyword", "missing alternative mana keyword name")),
    };
    Ok(OptionalCostDeclaration {
        identity: keyword.keyword.clone(),
        source_block: block,
        terms: vec![CostTerm::Mana {
            cost: keyword_mana(keyword, name, text)?,
        }],
        repeatable: false,
        permanent_completion: None,
        condition,
    })
}

/// CR 702.42a, 702.120a: one qualified cost applies to the selected modes.
pub(in crate::compose) fn mode_cost(
    blocks: &[ast::Ability],
    lines: &[crate::ingest::SourceLine],
) -> Result<Option<mtg_contracts::ModeCost>, Failure> {
    let mut found = None;
    for (block, line) in blocks.iter().zip(lines) {
        let ast::Ability::Keywords(block) = block else {
            continue;
        };
        let Some(keyword) = block
            .keywords
            .iter()
            .find(|keyword| matches!(keyword.keyword.as_str(), "entwine" | "escalate"))
        else {
            continue;
        };
        if found.is_some() || block.keywords.len() != 1 {
            return Err(unsupported("keyword", "keyword:mode-cost:multiple"));
        }
        found = mode_cost_instance(keyword, line)?;
    }
    Ok(found)
}

pub(in crate::compose) fn mode_cost_instance(
    keyword: &ast::KeywordInstance,
    line: &SourceLine,
) -> Result<Option<mtg_contracts::ModeCost>, Failure> {
    use mtg_contracts::ModeCost;
    let name = match keyword.keyword.as_str() {
        "entwine" => "Entwine",
        "escalate" => "Escalate",
        _ => return Ok(None),
    };
    let path = "keywords[0].cost";
    let refuse = |kind: &str| unsupported(path, format!("cell:modal:mode_cost_term:{kind}"));
    let [printed] = keyword.cost.as_deref().unwrap_or_default() else {
        return Err(refuse(if keyword.cost.as_ref().is_none_or(Vec::is_empty) {
            "empty"
        } else {
            "multiple"
        }));
    };
    if parameters(keyword) != ["cost"] {
        return Err(unsupported(path, "keyword:mode-cost:printed"));
    }
    let terms = costs::keyword(keyword, line).map_err(|error| match printed {
        ast::Cost::Mana(_) => refuse("mana"),
        ast::Cost::Sacrifice(_) | ast::Cost::TapObjects(_) => {
            if error.path == "keyword" {
                return unsupported(path, "keyword:mode-cost:printed");
            }
            let what = match printed {
                ast::Cost::TapObjects(cost) => cost.what.as_ref(),
                ast::Cost::Sacrifice(cost) => cost.what.as_ref(),
                _ => unreachable!(),
            };
            let ast::ObjectRef::Filter(cohort) = what else {
                return refuse(if matches!(what, ast::ObjectRef::SelfObject(_)) {
                    "object_source"
                } else {
                    "filter"
                });
            };
            if cohort.group_constraints.iter().flatten().any(|constraint| {
                matches!(constraint, ast::GroupConstraint::AttributeSum(sum)
                    if sum.attribute == ast::ObjectFilterImplicitComparisonAttribute::Power)
            }) {
                return refuse("minimum_power");
            }
            if cohort.filter.other == Some(true) {
                return refuse("another");
            }
            if cohort.up_to.is_some() || fixed_count(&cohort.count).is_none_or(|count| count == 0) {
                return refuse("count");
            }
            refuse("filter")
        }
        ast::Cost::TapSelf(_) => refuse("tap_source"),
        ast::Cost::RemoveCounters(_) => refuse("remove_source_counters"),
        ast::Cost::Exile(cost) if matches!(*cost.what, ast::ObjectRef::SelfObject(_)) => {
            refuse("object_source")
        }
        other => refuse(&variant(other)),
    })?;
    ModeCost::validate_terms(&terms).map_err(|reason| unsupported(path, reason))?;
    Ok(Some(match name {
        "Entwine" => ModeCost::All { terms },
        _ => ModeCost::EachBeyondFirst { terms },
    }))
}

/// CR 702.37a-b, 702.168a,e: morph, megamorph or disguise with one fixed mana
/// cost. Nonmana morph costs (reveal, discard, life, return, sacrifice)
/// reject under `keyword:{name}:cost`.
pub(in crate::compose) fn face_down(
    keyword: &ast::KeywordInstance,
    text: &str,
) -> Result<FaceDownCast, Failure> {
    let (kind, name) = match keyword.keyword.as_str() {
        "disguise" if text.contains("{X}") => {
            return Err(unsupported("keyword", "keyword:disguise:x"));
        }
        "disguise" => (FaceDownKind::Disguise, "Disguise"),
        "morph" => (FaceDownKind::Morph, "Morph"),
        "megamorph" => (FaceDownKind::Megamorph, "Megamorph"),
        other => return Err(unsupported("keyword", format!("keyword:{other}"))),
    };
    Ok(FaceDownCast {
        kind,
        cost: keyword_mana(keyword, name, text)?,
    })
}

/// CR 702.33a/c, 702.56a, 702.153a, 702.157a, 702.175a: the keyword's one
/// linked optional additional cost.
pub(in crate::compose) fn linked_cost(
    keyword: &ast::KeywordInstance,
    block: u32,
    line: &SourceLine,
) -> Result<OptionalCostDeclaration, Failure> {
    let (identity, repeatable) = match keyword.keyword.as_str() {
        "kicker" => (mtg_contracts::KICKER_COST, false),
        "multikicker" => (mtg_contracts::KICKER_COST, true),
        "squad" => (mtg_contracts::SQUAD_COST, true),
        "replicate" => (mtg_contracts::REPLICATE_COST, true),
        "offspring" => (mtg_contracts::OFFSPRING_COST, false),
        "casualty" => (mtg_contracts::CASUALTY_COST, false),
        other => return Err(unsupported("keyword", format!("keyword:{other}"))),
    };
    let terms = if identity == mtg_contracts::CASUALTY_COST {
        vec![casualty(keyword, &line.text)?]
    } else {
        costs::keyword(keyword, line)?
    };
    Ok(OptionalCostDeclaration {
        identity: identity.into(),
        source_block: block,
        terms,
        repeatable,
        permanent_completion: None,
        condition: None,
    })
}

/// CR 702.153a: "Casualty N" sacrifices a creature with power N or greater.
pub(super) fn casualty(keyword: &ast::KeywordInstance, text: &str) -> Result<CostTerm, Failure> {
    let power = amount(keyword)
        .filter(|n| parameters(keyword) == ["amount"] && text == format!("Casualty {n}"))
        .ok_or_else(|| unsupported("keyword", "keyword:casualty:printed"))?;
    let mut filter = Pred::creatures();
    filter.0.push(kir::Atom::Power {
        cmp: kir::Cmp::AtLeast,
        value: Amount::fixed(i64::from(power)),
    });
    Ok(CostTerm::Object {
        cost: ObjectCost::Chosen(ChosenObjectCost {
            action: ChosenCostAction::Sacrifice,
            filter,
            count: CostQuantity::fixed(1),
            minimum_power: None,
            another: false,
        }),
    })
}

/// CR 702.27a: "Buyback [cost]" is an optional additional cost of this spell.
pub(in crate::compose) fn buyback(
    keyword: &ast::KeywordInstance,
    block: u32,
    line: &SourceLine,
) -> Result<OptionalCostDeclaration, Failure> {
    Ok(OptionalCostDeclaration {
        identity: mtg_contracts::BUYBACK_COST.into(),
        source_block: block,
        terms: costs::keyword(keyword, line)?,
        repeatable: false,
        permanent_completion: None,
        condition: None,
    })
}
