//! Each cost term lowers in its printed position. CR 601.2h governs the
//! order in which the player pays the completed, locked cost.
//!
//! CR 602.1a (cost before the colon), 118.1-118.3 (costs are paid in full),
//! 701.21a (sacrifice), 106.1/107.4 (mana symbols), 119.4 (paying life) -
//! pinned 2026-11-06.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;

pub(crate) mod chosen;

/// CR 107.14. Energy always charges the payer, never the source.
pub(super) fn energy<M, A>(pay: &ast::CostEnergy) -> Result<CostTerm<M, A>, Failure> {
    Ok(CostTerm::RemovePlayerCounters {
        counter: kir::PlayerCounterKind::Energy,
        amount: fixed_positive_amount(&pay.amount)?,
    })
}

fn duplicate() -> Failure {
    unsupported("compose.cost", "repeated cost term")
}

/// "N [filter]": a fixed positive number of chosen objects, with no "up
/// to", group constraint or random choice (CR 107.1a, 701.21a).
pub(super) fn chosen_objects(what: &ast::ObjectRef) -> Option<(&ast::ObjectFilter, u32)> {
    let (filter, count) = chosen_ref(what)?;
    Some((filter, fixed_count(count).filter(|n| *n > 0)?))
}

/// CR 107.3a, 601.2b: "N [filter]" or "X [filter]", X being announced.
pub(super) fn chosen_quantity(what: &ast::ObjectRef) -> Option<(&ast::ObjectFilter, CostQuantity)> {
    let (filter, count) = chosen_ref(what)?;
    match count {
        ast::Amount::X(_) => Some((filter, CostQuantity::X)),
        count if any_number(count) => Some((filter, CostQuantity::AnyNumber)),
        _ => Some((
            filter,
            CostQuantity::fixed(fixed_count(count).filter(|n| *n > 0)?),
        )),
    }
}

/// CR 107.1c: "any number of".
fn any_number(count: &ast::Amount) -> bool {
    matches!(count, ast::Amount::Chosen(chosen) if chosen.minimum == 0 && chosen.maximum.is_none())
}

/// CR 107.3a: a chosen-object cost term whose count is the announced X.
pub(crate) fn counts_x(cost: &ast::Cost) -> bool {
    let what = match cost {
        ast::Cost::Sacrifice(c) => &*c.what,
        ast::Cost::TapObjects(c) => &*c.what,
        ast::Cost::Exile(c) => &*c.what,
        ast::Cost::Return(c) => &*c.what,
        ast::Cost::Reveal(c) => &*c.what,
        ast::Cost::Discard(c) => match &*c.what {
            ast::CostDiscardWhat::ObjectRef(what) => &**what,
            _ => return false,
        },
        _ => return false,
    };
    matches!(chosen_quantity(what), Some((_, CostQuantity::X)))
}

fn chosen_ref(what: &ast::ObjectRef) -> Option<(&ast::ObjectFilter, &ast::Amount)> {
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
    Some((filter, count))
}

/// "your graveyard" (CR 404.1), with no position or depth.
pub(crate) fn your_graveyard(zone: &ast::ZoneRef) -> bool {
    your_zone(zone, ast::Zone::Graveyard)
}

pub(crate) fn your_hand(zone: &ast::ZoneRef) -> bool {
    your_zone(zone, ast::Zone::Hand)
}

fn your_zone(zone: &ast::ZoneRef, named: ast::Zone) -> bool {
    matches!(zone, ast::ZoneRef {
        zone,
        position: None,
        depth: None,
        owner: Some(owner),
    } if *zone == named && matches!(**owner, ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner::Your))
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

/// CR 602.1a: the printed text an activated ability's cost terms are checked
/// against, and the recorded P6 spans of its chosen terms by cost index.
#[derive(Clone, Copy)]
pub(super) struct PrintedCosts<'a> {
    pub(super) text: &'a str,
    // canonical_blocks rewrites self to this. Check spelling against the
    // printed AST, then use the installed canonical tree for references.
    pub(super) original: &'a [ast::Cost],
    pub(super) line: &'a SourceLine,
    pub(super) path: &'a str,
    /// The archived field that lists them.
    pub(super) list: &'static str,
    pub(super) offset: usize,
}

impl<'a> PrintedCosts<'a> {
    pub(super) fn outer(line: &'a SourceLine, ability: &'a ast::Ability) -> Result<Self, Failure> {
        let original = match ability {
            ast::Ability::Activated(activated) => &activated.costs,
            ast::Ability::ClassLevelBar(bar) => &bar.costs,
            _ => return Err(unsupported("compose.cost", "missing printed activation")),
        };
        Ok(Self {
            text: &line.text,
            original,
            line,
            path: "",
            list: "costs",
            offset: 0,
        })
    }

    /// The exact term or operand of this ability, relative to its own text.
    fn span(&self, index: usize, suffix: &str) -> Option<std::ops::Range<usize>> {
        let path = format!("{}/{}/{index}{suffix}", self.path, self.list);
        let span = self.line.recorded_costs.get(&path)?;
        let local = span.start.checked_sub(self.offset)?..span.end.checked_sub(self.offset)?;
        self.text.get(local.clone())?;
        Some(local)
    }
}

/// CR 201.5, 201.5c: the account identifies the source. The normalized
/// spelling still has to agree with the AST and the functioning zone.
fn exiles_source(exile: &ast::CostExile) -> bool {
    crate::references::names_source(&exile.what)
}

fn printed_source_exile(exile: &ast::CostExile, term: &str) -> bool {
    let Some(object) = term.strip_prefix("Exile ") else {
        return false;
    };
    let object = match exile.from.as_deref() {
        Some(from) if your_graveyard(from) => object.strip_suffix(" from your graveyard"),
        Some(_) => None,
        None => Some(object),
    };
    match &*exile.what {
        ast::ObjectRef::SelfObject(_) => object == Some("~"),
        ast::ObjectRef::This(this) => {
            object.and_then(|o| o.strip_prefix("this ")) == Some(this.noun.as_str())
                && if exile.from.is_some() {
                    this.noun == "card"
                } else {
                    matches!(
                        this.noun.as_str(),
                        "artifact"
                            | "creature"
                            | "enchantment"
                            | "land"
                            | "planeswalker"
                            | "permanent"
                    )
                }
        }
        _ => false,
    }
}

/// CR 602.1a: match each AST term at its printed position before the
/// colon. Only a recorded boundary between terms can introduce a join.
pub(super) fn printed(costs: &[ast::Cost], line: PrintedCosts<'_>) -> Result<(), Failure> {
    let mismatch = || unsupported("compose.cost", "printed cost differs from the AST");
    let (text, _) = line.text.split_once(": ").ok_or_else(mismatch)?;
    let end = text.len();
    // An ability word and its dash precede the cost (CR 207.2c).
    let text = text
        .rsplit_once(" \u{2014} ")
        .map_or(text, |(_, rest)| rest);
    spelled(costs, line, end - text.len()..end)
}

/// Match each AST term at its printed position in `within`.
fn spelled(
    costs: &[ast::Cost],
    line: PrintedCosts<'_>,
    within: std::ops::Range<usize>,
) -> Result<(), Failure> {
    let mismatch = || unsupported("compose.cost", "printed cost differs from the AST");
    if costs.is_empty() {
        return Err(mismatch());
    }
    let std::ops::Range { mut start, end } = within;
    let mut joined = false;
    for (index, cost) in costs.iter().enumerate() {
        let chosen = !discards_source(cost)
            && matches!(
                cost,
                ast::Cost::Discard(_) | ast::Cost::TapObjects(_) | ast::Cost::PutCounters(_)
            )
            || matches!(cost, ast::Cost::Exile(exile) if !exiles_source(exile));
        let rest = line.text.get(start..end).ok_or_else(mismatch)?;
        let more = index + 1 < costs.len();
        let span = line.span(index, "");
        let term_end = if chosen {
            let span = span.as_ref().ok_or_else(mismatch)?;
            // The placement's recorded span starts at its amount, after "Put ".
            let operand_start = if matches!(cost, ast::Cost::PutCounters(_)) {
                start + "Put ".len()
            } else {
                start
            };
            if span.start != operand_start || span.end <= span.start || span.end > end {
                return Err(mismatch());
            }
            span.end
        } else if more
            && let Some(span) = &span
            && span.start == start
            && line
                .text
                .get(span.end..end)
                .is_some_and(|s| s.starts_with(" and "))
        {
            span.end
        } else if let Some(phrase) = half_life_phrase(cost)
            && rest.starts_with(phrase)
        {
            // CR 107.1a: the rounding is part of the life term.
            start + phrase.len()
        } else {
            start + rest.find(", ").unwrap_or(rest.len())
        };
        let term = line.text.get(start..term_end).ok_or_else(mismatch)?;
        // CR 602.1a: the second sacrifice can share the first verb.
        // Its recorded object must then occupy the entire second term.
        let elided = joined
            && matches!(cost, ast::Cost::Sacrifice(_))
            && matches!(&costs[index - 1], ast::Cost::Sacrifice(_))
            && line.span(index, "/what") == Some(start..term_end);
        if joined && !elided && !chosen && span != Some(start..term_end) {
            return Err(mismatch());
        }
        let same = printed_term(cost, term, line.original.get(index), chosen, joined, elided)?;
        if !same {
            return Err(mismatch());
        }
        let tail = line.text.get(term_end..end).ok_or_else(mismatch)?;
        if !more {
            if !tail.is_empty() {
                return Err(mismatch());
            }
        } else if tail.starts_with(", ") {
            joined = false;
            start = term_end + 2;
        } else if tail.starts_with(" and ") && (chosen || span == Some(start..term_end)) {
            joined = true;
            start = term_end + " and ".len();
        } else {
            return Err(mismatch());
        }
    }
    Ok(())
}

fn printed_term(
    cost: &ast::Cost,
    term: &str,
    original: Option<&ast::Cost>,
    chosen: bool,
    joined: bool,
    elided: bool,
) -> Result<bool, Failure> {
    Ok(match cost {
        ast::Cost::TapSelf(_) => term == "{T}",
        ast::Cost::RevealChosenPlayer(_) => term == "Reveal the player you chose",
        ast::Cost::Mana(mana) => {
            term == unmultiplied(mana)?
                .iter()
                .map(|s| format!("{{{s}}}"))
                .collect::<String>()
        }
        ast::Cost::Waterbend(bend) => {
            term == format!("Waterbend {}", keywords::printed_mana(&bend.symbols))
        }
        ast::Cost::Sacrifice(_) => {
            elided || term.starts_with("Sacrifice ") || (joined && term.starts_with("sacrifice "))
        }
        ast::Cost::Return(_) => {
            term.starts_with("Return ")
                && (term.ends_with(" to its owner's hand")
                    || term.ends_with(" to their owner's hand"))
        }
        ast::Cost::Energy(pay) => block_account::energy_clause(term, pay),
        ast::Cost::PayLife(pay) => match &*pay.amount {
            ast::Amount::Fixed(n) if pay.multiplier.is_none() => {
                term == format!("Pay {} life", n.value)
            }
            _ => term.starts_with("Pay "),
        },
        ast::Cost::RemoveCounters(_) => term.starts_with("Remove "),
        ast::Cost::PutCounters(_) => chosen && term.starts_with("Put "),
        ast::Cost::Blight(blight) => {
            fixed_positive_amount(&blight.amount).is_ok_and(|n| term == format!("Blight {n}"))
        }
        ast::Cost::Exile(_) => {
            chosen
                || matches!(original,
                Some(ast::Cost::Exile(exile)) if printed_source_exile(exile, term))
        }
        ast::Cost::Discard(_) if !chosen => term == "Discard this card",
        ast::Cost::Discard(_) | ast::Cost::TapObjects(_) => chosen,
        other => return Err(unread(other)),
    })
}

/// The printed term of a half-life cost, its rounding after a comma.
fn half_life_phrase(cost: &ast::Cost) -> Option<&'static str> {
    let ast::Cost::PayLife(pay) = cost else {
        return None;
    };
    match &*pay.amount {
        ast::Amount::Half(half) if matches!(&*half.of, ast::Amount::LifeTotal(_)) => {
            match half.round {
                ast::AmountHalfRound::Up => Some("Pay half your life, rounded up"),
                ast::AmountHalfRound::Down => Some("Pay half your life, rounded down"),
                ast::AmountHalfRound::Exact => None,
            }
        }
        _ => None,
    }
}

fn exile_gap() -> Failure {
    unsupported(
        "compose.cost",
        "activation exile cost outside the block tables",
    )
}

/// "Discard this card": the source card itself, never a chosen card.
fn discards_source(cost: &ast::Cost) -> bool {
    matches!(cost, ast::Cost::Discard(discard) if discard.random.is_none()
        && matches!(&*discard.what, ast::CostDiscardWhat::ObjectRef(what)
            if matches!(&**what, ast::ObjectRef::This(this) if this.noun == "card")))
}

type SourceZoneCost = (
    ActivationCost<kir::Amount>,
    FunctioningZone,
    Vec<ColorHybridSymbol>,
    u8,
);

/// CR 113.6j, 602.2, 700.7: a cost that moves the source out of a zone sets
/// the zone the ability functions from: the explicit graveyard phrase, the
/// battlefield, or the hand for "Discard this card" (Channel, Bloodrush).
/// The battlefield noun proved by printed and source_nouns identifies the
/// source even if its type changes before payment.
///
/// The hybrid symbols and X that the other terms announce (CR 601.2b) are
/// returned as [`announced_terms`] reads them; the checks refuse a zone that
/// cannot announce them.
pub(super) fn source_zone(costs: &[ast::Cost]) -> Result<Option<SourceZoneCost>, Failure> {
    let Some((last, prefix)) = costs.split_last() else {
        return Ok(None);
    };
    let (action, zone) = match last {
        ast::Cost::Discard(_) if discards_source(last) => match prefix {
            [] | [ast::Cost::Mana(_)] => (ChosenCostAction::Discard, FunctioningZone::Hand),
            _ => {
                return Err(unsupported(
                    "compose.cost",
                    "activation discard-source cost beside other terms",
                ));
            }
        },
        ast::Cost::Exile(exile) if exiles_source(exile) => exile_zone(exile, prefix)?,
        _ => return Ok(None),
    };
    let (mut cost, hybrid, x) = if prefix.is_empty() {
        Default::default()
    } else {
        announced_terms(prefix)?
    };
    cost.0.push(CostTerm::Object {
        cost: ObjectCost::Source { action },
    });
    Ok(Some((cost, zone, hybrid, x)))
}

fn exile_zone(
    exile: &ast::CostExile,
    prefix: &[ast::Cost],
) -> Result<(ChosenCostAction, FunctioningZone), Failure> {
    Ok(match (exile.from.as_deref(), prefix) {
        (Some(from), [ast::Cost::Mana(_)]) if your_graveyard(from) => (
            ChosenCostAction::EXILE_FROM_GRAVEYARD,
            FunctioningZone::Graveyard,
        ),
        (
            None,
            []
            | [ast::Cost::Mana(_)]
            | [ast::Cost::TapSelf(_)]
            | [ast::Cost::Mana(_), ast::Cost::TapSelf(_)],
        ) => (
            ChosenCostAction::EXILE_FROM_BATTLEFIELD,
            FunctioningZone::Battlefield,
        ),
        _ => return Err(exile_gap()),
    })
}

/// A cost with what its payer announces (CR 107.3a, 107.4e-f).
#[derive(Default)]
pub(crate) struct Paid {
    pub(crate) cost: ActivationCost<kir::Amount>,
    pub(crate) hybrid: Vec<ColorHybridSymbol>,
    pub(crate) x: u8,
}

/// The keyword's own printed line, behind any ability word, spells a cost
/// other than mana after a dash.
pub(super) fn keyword_spelled(k: &ast::KeywordInstance, line: &SourceLine) -> Result<(), Failure> {
    let reject = || unsupported("keyword", format!("keyword:{}:cost", k.keyword));
    let after = match keywords::parameters(k)[..] {
        ["cost"] => ".",
        // CR 702.6a: the restriction is its own sentence.
        ["cost", "restriction"] => {
            keywords::once_each_turn(k).ok_or_else(reject)?;
            ". Activate only once each turn."
        }
        _ => return Err(reject()),
    };
    let costs = k.cost.as_deref().ok_or_else(reject)?;
    let word = line.text.find(" \u{2014} ");
    let named = word.map_or(0, |word| word + " \u{2014} ".len());
    let start = named + k.keyword.len() + "\u{2014}".len();
    let name = line.text[named..]
        .split_once('\u{2014}')
        .ok_or_else(reject)?
        .0;
    let end = line.text.strip_suffix(after).ok_or_else(reject)?.len();
    if !name.starts_with(|c: char| c.is_uppercase())
        || !name.eq_ignore_ascii_case(&k.keyword)
        || start >= end
    {
        return Err(reject());
    }
    let printed = PrintedCosts {
        text: &line.text,
        original: costs,
        line,
        path: "/keywords/0",
        list: "cost",
        offset: 0,
    };
    spelled(costs, printed, start..end).map_err(|_| reject())
}

/// CR 118.1, 702: the cost of a keyword, whatever it is; where it is paid
/// says which terms can be paid there. `line` is its own printed line. The
/// keyword list's own proof reads a cost of mana.
pub(super) fn keyword_paid(
    k: &ast::KeywordInstance,
    line: Option<&SourceLine>,
) -> Result<Paid, Failure> {
    let reject = || unsupported("keyword", format!("keyword:{}:cost", k.keyword));
    let costs = k.cost.as_deref().ok_or_else(reject)?;
    if let Some(line) = line
        && !matches!(costs, [ast::Cost::Mana(_)])
    {
        keyword_spelled(k, line)?;
    }
    let (cost, hybrid, x) = announced_terms(costs).map_err(|_| reject())?;
    Ok(Paid { cost, hybrid, x })
}

/// The fixed terms of a keyword's cost, as a cast pays them.
pub(super) fn keyword(
    k: &ast::KeywordInstance,
    line: &SourceLine,
) -> Result<Vec<CostTerm>, Failure> {
    let reject = || unsupported("keyword", format!("keyword:{}:cost", k.keyword));
    if keywords::parameters(k) != ["cost"] {
        return Err(reject());
    }
    if let Some([ast::Cost::Mana(_)]) = k.cost.as_deref() {
        let mut name = k.keyword.clone();
        name.get_mut(..1).ok_or_else(reject)?.make_ascii_uppercase();
        return Ok(vec![CostTerm::Mana {
            cost: keywords::keyword_mana(k, &name, &line.text)?,
        }]);
    }
    let paid = keyword_paid(k, Some(line))?;
    let terms = printed_life(paid.cost)?.0;
    let colorless =
        |term: &CostTerm| matches!(term, CostTerm::Mana {cost} if cost.colored.contains(&Color::C));
    if paid.x > 0 || !paid.hybrid.is_empty() || terms.iter().any(colorless) {
        return Err(reject());
    }
    Ok(terms)
}

/// CR 701.67a: the costs with the mana of a waterbend cost as plain mana, if
/// there is one. Other costs stay as they are: their references are looked up
/// by the printed node.
pub(super) fn waterbend(costs: &[ast::Cost]) -> Option<Vec<ast::Cost>> {
    let bends = |cost: &ast::Cost| matches!(cost, ast::Cost::Waterbend(_));
    costs.iter().any(bends).then(|| {
        let mana = |cost: &ast::Cost| match cost {
            ast::Cost::Waterbend(bend) => ast::Cost::Mana(Box::new(ast::CostMana {
                symbols: bend.symbols.clone(),
                multiplier: None,
            })),
            cost => cost.clone(),
        };
        costs.iter().map(mana).collect()
    })
}

/// CR 700.2h: what a printed mode costs, and the words that say so.
pub(super) fn of_mode(cost: &ast::CostMana) -> Result<(ManaCost, String), Failure> {
    let symbols = unmultiplied(cost)?;
    let mana = activation_mana(symbols, "compose.cost")?;
    if mana.x > 0 || !mana.hybrid.is_empty() {
        return Err(unsupported("compose.cost", "verb:modal:mode_cost"));
    }
    Ok((mana.base, format!("{} — ", keywords::printed_mana(symbols))))
}

/// CR 107.3a, 107.4e-f, 602.2b: the cost with its fixed mana, and the hybrid
/// symbols and the count of leading X symbols its activation announces. Both routes read the
/// same printed terms. The caller supplies its own CR 602/605 announcement
/// site and checks which bindings it can supply.
pub(crate) fn announced_terms(
    costs: &[ast::Cost],
) -> Result<(ActivationCost<kir::Amount>, Vec<ColorHybridSymbol>, u8), Failure> {
    if costs.is_empty() {
        return Err(unsupported("compose.cost", "missing activation cost"));
    }
    let mut terms = Vec::with_capacity(costs.len());
    let mut hybrid = Vec::new();
    let mut x = 0;
    for cost in costs {
        let term = match cost {
            ast::Cost::TapSelf(_) => CostTerm::TapSource,
            ast::Cost::Mana(mana) => {
                // A parser symbol is a complete symbol. Reject embedded
                // braces instead of reinterpreting them as other terms.
                let mana = activation_mana(unmultiplied(mana)?, "compose.cost")?;
                hybrid = mana.hybrid;
                x = mana.x;
                CostTerm::Mana { cost: mana.base }
            }
            ast::Cost::Sacrifice(sacrifice) if crate::references::names_source(&sacrifice.what) => {
                CostTerm::Object {
                    cost: ObjectCost::Source {
                        action: ChosenCostAction::Sacrifice,
                    },
                }
            }
            ast::Cost::Return(ret)
                if ret.from.is_none()
                    && matches!(ret.owner, ast::CostReturnOwner::Owner)
                    && crate::references::names_source(&ret.what) =>
            {
                CostTerm::Object {
                    cost: ObjectCost::Source {
                        action: ChosenCostAction::ReturnToHand,
                    },
                }
            }
            ast::Cost::Sacrifice(_)
            | ast::Cost::Discard(_)
            | ast::Cost::TapObjects(_)
            | ast::Cost::Exile(_)
            | ast::Cost::Return(_) => CostTerm::Object {
                cost: ObjectCost::Chosen(chosen::lower(cost)?),
            },
            ast::Cost::Energy(pay) => energy(pay)?,
            ast::Cost::PayLife(pay) => {
                if pay.multiplier.is_some() {
                    return Err(multiplied());
                }
                CostTerm::PayLife {
                    amount: activation_life(&pay.amount)?,
                }
            }
            ast::Cost::RemoveCounters(remove) => match chosen_counter_removal(cost, remove) {
                Some(term) => term,
                None => CostTerm::RemoveSourceCounters {
                    cost: crate::rules::lower_remove_counter_cost(remove)?,
                },
            },
            ast::Cost::PutCounters(put) => {
                let subject = if crate::references::names_source(&put.on) {
                    CounterPlacementSubject::Source
                } else {
                    CounterPlacementSubject::Chosen {
                        filter: counter_cost_filter(cost, &put.on)?,
                    }
                };
                CostTerm::PlaceCounters {
                    subject,
                    counter: crate::operands::object_counter_kind(&put.counter.r#type)?,
                    amount: fixed_positive_amount(&put.count)?,
                }
            }
            ast::Cost::Blight(blight) => blight_term(fixed_positive_amount(&blight.amount)?),
            ast::Cost::RevealChosenPlayer(_) => CostTerm::RevealChoice {
                link: crate::operands::kept_player_link().ok_or_else(|| unread(cost))?,
            },
            other => return Err(unread(other)),
        };
        if terms.iter().any(|prior| same_slot(prior, &term)) {
            return Err(duplicate());
        }
        terms.push(term);
    }
    // CR 601.2h, 701.21a: the source pays its own sacrifice, so a chosen
    // sacrifice in the same cost takes only other permanents.
    let sacrifices_source = terms.iter().any(|term| {
        matches!(
            term,
            CostTerm::Object {
                cost: ObjectCost::Source {
                    action: ChosenCostAction::Sacrifice
                }
            }
        )
    });
    for term in &mut terms {
        if let CostTerm::Object {
            cost: ObjectCost::Chosen(cost),
        } = term
            && sacrifices_source
            && cost.action == ChosenCostAction::Sacrifice
        {
            cost.another = true;
        }
    }
    // CR 107.3a, 107.3i: one X names both the mana and the counters removed;
    // the counter removal is chosen apart from the mana announcement.
    if x > 0 && costs.iter().any(crate::rules::removes_x_counters) {
        return Err(unsupported("compose.cost", "x-mana-and-counter-x"));
    }
    Ok((ActivationCost(terms), hybrid, x))
}

/// CR 119.4, 601.2f, 602.2b: an activation's life amount: a positive
/// number, half your life rounded as printed (CR 107.1a), or the number of
/// colors in your commanders' color identity (CR 903.4f). Either computed
/// amount locks with the total cost; any other stays refused.
fn activation_life(amount: &ast::Amount) -> Result<kir::Amount, Failure> {
    let you = || PlayerExpr::you(kir::Context::Activated);
    let is_you = |who: &ast::PlayerRef| matches!(who, ast::PlayerRef::You(_));
    match amount {
        ast::Amount::Half(half) if matches!(&*half.of, ast::Amount::LifeTotal(total) if is_you(&total.of)) =>
        {
            let round_up = match half.round {
                ast::AmountHalfRound::Up => true,
                ast::AmountHalfRound::Down => false,
                ast::AmountHalfRound::Exact => {
                    return Err(unsupported("compose.cost", "half life cost: exact"));
                }
            };
            Ok(kir::Amount::Fraction {
                divisor: 2,
                of: Box::new(kir::Amount::LifeOf { player: you() }),
                round_up,
            })
        }
        ast::Amount::CommanderColorIdentityCount(count) if is_you(&count.whose) => {
            Ok(kir::Amount::CommanderIdentityColors { player: you() })
        }
        _ => Ok(kir::Amount::Fixed {
            value: fixed_positive_amount(amount)?,
        }),
    }
}

/// CR 119.4: the cost with its printed life number; a computed life amount
/// is refused where no stack ability locks it.
pub(crate) fn printed_life(cost: ActivationCost<kir::Amount>) -> Result<ActivationCost, Failure> {
    if cost.computed_life().is_some() {
        return Err(unsupported(
            "compose.cost",
            "computed life cost outside a stack ability",
        ));
    }
    let terms = cost.0.iter().map(|term| {
        term.map_life(|amount| amount.as_fixed().cloned().unwrap_or_else(Quantity::zero))
    });
    Ok(ActivationCost(terms.collect()))
}

/// CR 601.2h: choose one matching permanent controlled by the payer.
fn counter_cost_filter(cost: &ast::Cost, subject: &ast::ObjectRef) -> Result<kir::Pred, Failure> {
    let Some((filter, 1)) = chosen_objects(subject) else {
        return Err(unread(cost));
    };
    if filter.control != Some(ast::ObjectFilterControl::You) {
        return Err(unread(cost));
    }
    let mut filter = filter.clone();
    filter.control = None;
    crate::operands::lower_cost_permanent_filter(&filter)
}

/// CR 118.3, 601.2h, 602.2b: "Remove [N] [kind] counter(s) from a [quality]
/// you control", or "a counter" of any kind. One permanent is chosen as the
/// cost is paid; counters among several permanents are another cost.
fn chosen_counter_removal<A>(
    cost: &ast::Cost,
    remove: &ast::CostRemoveCounters,
) -> Option<CostTerm<ManaCost, A>> {
    if remove.distributed.is_some() || crate::references::names_source(&remove.from) {
        return None;
    }
    let filter = counter_cost_filter(cost, &remove.from).ok()?;
    let ast::CostRemoveCountersCount::Amount(count) = &*remove.count else {
        return None;
    };
    let amount = fixed_positive_amount(count).ok()?;
    let counter = match &*remove.counter {
        ast::ObjectFilterCounterConstraintsItemCounter::CounterSpec(spec) => {
            Some(crate::operands::object_counter_kind(&spec.r#type).ok()?)
        }
        ast::ObjectFilterCounterConstraintsItemCounter::Any if amount == Quantity::from(1) => None,
        _ => return None,
    };
    Some(CostTerm::RemoveChosenCounters {
        filter,
        counter,
        amount,
    })
}

/// CR 701.68a: N -1/-1 counters on a creature you control.
fn blight_term<M, A>(amount: Quantity) -> CostTerm<M, A> {
    CostTerm::PlaceCounters {
        subject: CounterPlacementSubject::Chosen {
            filter: kir::Pred::creatures(),
        },
        counter: kir::CounterKind::MinusOneMinusOne,
        amount,
    }
}

fn same_slot<A>(left: &CostTerm<ManaCost, A>, right: &CostTerm<ManaCost, A>) -> bool {
    if let (CostTerm::Object { cost: left }, CostTerm::Object { cost: right }) = (left, right) {
        return std::mem::discriminant(left) == std::mem::discriminant(right);
    }
    std::mem::discriminant(left) == std::mem::discriminant(right)
}

fn unread_additional(detail: &str) -> Failure {
    unsupported("additional-cost", format!("kind:additional-cost:{detail}"))
}

/// CR 107.3a, 118.8, 601.2f-h: one cost beside the mana cost. "Pay N life"
/// pays N, or the X the caster announced; "[act on] N [quality]" acts on
/// objects the caster chooses.
fn additional_term(cost: &ast::Cost, line: &str) -> Result<SpellCostTerm, Failure> {
    if let ast::Cost::PayLife(pay) = cost {
        let (amount, printed) = if crate::rules::pays_x_life(cost) {
            (CostQuantity::X, "X".to_owned())
        } else if pay.multiplier.is_none() {
            let amount =
                fixed_positive_amount(&pay.amount).map_err(|_| unread_additional("life"))?;
            let printed = amount.to_string();
            (CostQuantity::Fixed(amount), printed)
        } else {
            return Err(unread_additional("life"));
        };
        if !line.contains(&format!("pay {printed} life")) {
            return Err(unread_additional("printed"));
        }
        return Ok(CostTerm::PayLife { amount });
    }
    if let ast::Cost::Blight(blight) = cost {
        let amount = fixed_positive_amount(&blight.amount)?;
        if !line.contains(&format!("blight {amount}")) {
            return Err(unread_additional("printed"));
        }
        return Ok(blight_term(amount));
    }
    if !matches!(
        cost,
        ast::Cost::Sacrifice(_)
            | ast::Cost::Discard(_)
            | ast::Cost::Reveal(_)
            | ast::Cost::TapObjects(_)
            | ast::Cost::Exile(_)
            | ast::Cost::Return(_)
    ) {
        return Err(unread_additional(&variant(cost)));
    }
    let cost =
        chosen::lower(cost).map_err(|_| unread_additional(&format!("{}-filter", variant(cost))))?;
    if cost.another {
        return Err(unread_additional("chosen_count"));
    }
    Ok(CostTerm::Object {
        cost: ObjectCost::Chosen(cost),
    })
}

/// CR 118.8, 601.2b: "As an additional cost to cast this spell, [costs]",
/// "..., [cost] or [cost]", of which each cast pays one, or "..., you may
/// [cost]" with what the choice takes off the mana. The option is declared
/// before targets and paid with the locked total.
pub(super) fn spell_additional(
    printed: &ast::AbilityAdditionalCost,
    line: &str,
    definition: &Definition,
) -> Result<Vec<CastOption>, Failure> {
    let ast::AbilityAdditionalCost {
        ability_word: _,
        costs,
        optional,
        cost_modifications,
        variable_constraints: None,
    } = printed
    else {
        return Err(unread_additional("variable-constraints"));
    };
    let own = |option: &CastOption| {
        option.keyword.is_none() && (option.announced_extra() || option.required())
    };
    let prefix = match optional {
        Some(_) => "As an additional cost to cast this spell, you may ",
        None => "As an additional cost to cast this spell, ",
    };
    if !line.starts_with(prefix) || definition.cast_options.iter().any(own) {
        return Err(unread_additional("printed"));
    }
    let extra = |costs: &[ast::Cost], role| {
        let mut option = CastOption::new(None, role);
        for cost in costs {
            match cost {
                ast::Cost::Mana(mana) if role == CastRole::Branch && option.mana.is_none() => {
                    option.mana = Some(mana_cost(&keywords::printed_mana(unmultiplied(mana)?))?);
                }
                // CR 701.67a: "waterbend [cost]" pays that mana.
                ast::Cost::Waterbend(bend) if option.mana.is_none() => {
                    let words = format!("waterbend {}", keywords::printed_mana(&bend.symbols));
                    if !line.contains(&words) {
                        return Err(unread_additional("printed"));
                    }
                    let mana = activation_mana(&bend.symbols, "additional-cost")?;
                    option.label = "Waterbend".into();
                    option.mana = Some(mana.base);
                    option.hybrid = mana.hybrid;
                    option.x = mana.x;
                    option.tap_generic = true;
                }
                cost => option.terms.push(additional_term(cost, line)?),
            }
        }
        Ok::<_, Failure>(option)
    };
    if let ([ast::Cost::Choice(choice)], None, None) =
        (costs.as_slice(), optional, cost_modifications)
    {
        return choice
            .options
            .iter()
            .map(|costs| extra(costs, CastRole::Branch))
            .collect();
    }
    let role = CastRole::Extra {
        required: optional.is_none(),
        repeat: false,
    };
    let mut option = extra(costs, role)?;
    if let Some(changes) = cost_modifications {
        let less = match (changes.as_slice(), option.chosen_object()) {
            ([change], Some(cost)) if optional.is_some() => paid_reduction(change, cost),
            _ => None,
        };
        option.less = Some(less.ok_or_else(|| unread_additional("cost-modifications"))?);
    }
    Ok(vec![option])
}

/// CR 601.2f: "This spell costs {N} less to cast for each [object] [paid]
/// this way."
fn paid_reduction(
    change: &ast::CostModification,
    cost: &ChosenObjectCost,
) -> Option<mtg_contracts::PaidReduction> {
    use ast::ObjectRelationEventResultEvent as Event;
    let ast::CostModification {
        change,
        multiplier: Some(multiplier),
        bindings: None,
        minimum_total_mana: None,
        maximum_reduction: None,
        colored_only: None,
        only_color: None,
        condition: None,
    } = change
    else {
        return None;
    };
    let (ast::CostModificationChangeDirection::Reduce, [amount], ast::Amount::Count(counted)) =
        (change.direction, change.symbols.as_slice(), &**multiplier)
    else {
        return None;
    };
    let mut of = (*counted.of).clone();
    let ast::ObjectRelation::EventResult(paid) = *of.relation.take()? else {
        return None;
    };
    let event = match cost.action {
        ChosenCostAction::Sacrifice => Event::Sacrifice,
        ChosenCostAction::Exile { .. } => Event::Exile,
        ChosenCostAction::Tap => Event::Tap,
        _ => return None,
    };
    // The counted noun names the chosen objects again.
    let noun = match present_fields(&of).as_slice() {
        ["cls"] => true,
        ["types"] => crate::operands::lower_cost_permanent_filter(&of).ok()? == cost.filter,
        _ => false,
    };
    let whole = paid.event == event
        && paid.scope == ast::ObjectRelationEventResultScope::ThisWay
        && paid.period.is_none()
        && paid.who.is_none()
        && noun;
    let amount = amount.parse().ok().filter(|amount| *amount > 0)?;
    whole.then_some(mtg_contracts::PaidReduction::Each(amount))
}

pub(super) fn this_spell_cost_paid(condition: &ast::Condition) -> bool {
    matches!(condition, ast::Condition::Variant28(paid)
        if matches!(paid.what.as_ref(), ast::ObjectRef::This(source) if source.noun == "spell"))
}
