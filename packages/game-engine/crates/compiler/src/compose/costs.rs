//! Each cost term lowers in its printed position. CR 601.2h governs the
//! order in which the player pays the completed, locked cost.
//!
//! CR 602.1a (cost before the colon), 118.1-118.3 (costs are paid in full),
//! 701.21a (sacrifice), 106.1/107.4 (mana symbols), 119.4 (paying life) -
//! pinned 2026-11-06.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use crate::operands::{Printed, Thing};

pub(crate) mod chosen;
mod resolving;
pub(crate) use resolving::price as resolving;

/// CR 701.17a: "Mill N cards" from the payer's own library.
pub(super) fn mill_term(mill: &ast::CostMill) -> Result<CostTerm, Failure> {
    Ok(CostTerm::Top {
        exile: false,
        n: CostN::of(fixed_positive_amount(&mill.amount)?),
    })
}

/// "Exile the top N cards of your library".
pub(super) fn exile_top(cost: &ast::Cost) -> Option<Result<CostTerm, Failure>> {
    let ast::Cost::Exile(exile) = cost else {
        return None;
    };
    let ast::ObjectRef::LibraryCards(cards) = &*exile.what else {
        return None;
    };
    let top = cards.position == ast::ZoneRefPosition::Top;
    (top && exile.from.is_none() && your_zone(&cards.of, ast::Zone::Library)).then(|| {
        Ok(CostTerm::Top {
            exile: true,
            n: CostN::of(fixed_positive_amount(&cards.count)?),
        })
    })
}

/// CR 107.14. Energy always charges the payer, never the source.
pub(super) fn energy(pay: &ast::CostEnergy) -> Result<CostTerm, Failure> {
    Ok(CostTerm::Player {
        kind: kir::PlayerCounterKind::Energy,
        n: match &*pay.amount {
            ast::Amount::X(_) => CostN::X,
            fixed => CostN::of(fixed_positive_amount(fixed)?),
        },
    })
}

/// How much mana, energy or life `cost` asks for, where it is one amount.
pub(crate) fn paid_amount(cost: &ast::Cost) -> Option<&ast::Amount> {
    match cost {
        ast::Cost::ManaAmount(pay) => Some(&pay.amount),
        ast::Cost::Energy(pay) => Some(&pay.amount),
        ast::Cost::PayLife(pay) if pay.multiplier.is_none() => Some(&pay.amount),
        _ => None,
    }
}

/// CR 107.3f: "pay any amount of" one thing, or "one or more".
pub(crate) fn pays_any_amount(pay: &ast::EffectPayCost) -> bool {
    matches!(pay.costs.as_slice(), [cost]
        if matches!(paid_amount(cost), Some(ast::Amount::Chosen(_))))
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
pub(super) fn chosen_quantity(what: &ast::ObjectRef) -> Option<(&ast::ObjectFilter, CostN)> {
    let (filter, count) = chosen_ref(what)?;
    match count {
        ast::Amount::X(_) => Some((filter, CostN::X)),
        count if any_number(count) => Some((filter, CostN::Any)),
        _ => Some((
            filter,
            CostN::of(i64::from(fixed_count(count).filter(|n| *n > 0)?)),
        )),
    }
}

/// CR 107.1c: "any number of".
fn any_number(count: &ast::Amount) -> bool {
    matches!(count, ast::Amount::Chosen(chosen) if chosen.minimum == 0 && chosen.maximum.is_none())
}

/// CR 107.1c, 601.2b, 602.2b: how many of "any number" are paid is announced
/// with the rest of a cost everyone who acts pays, as an X is.
pub(super) fn announced_number(cost: Cost) -> Cost {
    if cost.announces_x() {
        return cost;
    }
    let mut cost = cost;
    let any = |term: &&mut CostTerm| term.things().is_some_and(kir::Things::picked_count);
    if let Some(CostTerm::Things(things)) = cost.terms.iter_mut().find(any)
        && things.n == CostN::Any
    {
        things.n = CostN::X;
    }
    cost
}

/// CR 107.3a: the cost's number is an X its payer announces.
pub(crate) fn prints_x(cost: &ast::Cost) -> bool {
    let what = match cost {
        ast::Cost::Waterbend(bend) => return bend.symbols.iter().any(|symbol| symbol == "X"),
        ast::Cost::Energy(pay) => return matches!(*pay.amount, ast::Amount::X(_)),
        ast::Cost::PayLife(pay) => {
            return pay.multiplier.is_none() && matches!(*pay.amount, ast::Amount::X(_));
        }
        ast::Cost::RemoveCounters(remove) => {
            return matches!(&*remove.count, ast::CostRemoveCountersCount::Amount(count)
                if matches!(**count, ast::Amount::X(_)));
        }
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
    matches!(chosen_quantity(what), Some((_, CostN::X)))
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
    } if *zone == named && matches!(**owner, ast::ZoneRefOwner::Your))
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
        let elided = !term.starts_with("Sacrifice ")
            && matches!(cost, ast::Cost::Sacrifice(_))
            && matches!(
                index.checked_sub(1).map(|prior| &costs[prior]),
                Some(ast::Cost::Sacrifice(_))
            )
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
        } else if tail.starts_with(", and ") {
            joined = true;
            start = term_end + ", and ".len();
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
        ast::Cost::UntapSelf(_) => term == "{Q}",
        ast::Cost::UntapObjects(_) => term.starts_with("Untap "),
        ast::Cost::Mill(_) => term.starts_with("Mill "),
        ast::Cost::Exert(_) => term.starts_with("Exert "),
        ast::Cost::Unattach(_) => term.starts_with("Unattach "),
        ast::Cost::Behold(_) => term.starts_with("Behold "),
        ast::Cost::CollectEvidence(evidence) => {
            fixed_count(&evidence.amount).is_some_and(|n| term == format!("Collect evidence {n}"))
        }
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
        ast::Cost::Reveal(_) => term.starts_with("Reveal "),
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

/// CR 113.6j, 602.2, 700.7: a cost that moves the source out of a zone sets
/// the zone the ability functions from: the explicit graveyard phrase, the
/// battlefield, or the hand for "Discard this card" (Channel, Bloodrush).
/// The battlefield noun proved by printed and source_nouns identifies the
/// source even if its type changes before payment.
///
/// The checks refuse a zone that cannot announce what the other terms do
/// (CR 601.2b).
pub(super) fn source_zone(costs: &[ast::Cost]) -> Result<Option<(Cost, FunctioningZone)>, Failure> {
    let Some((last, prefix)) = costs.split_last() else {
        return Ok(None);
    };
    let (act, zone) = match last {
        ast::Cost::Discard(_) if discards_source(last) => match prefix {
            [] | [ast::Cost::Mana(_)] => (kir::Act::Discard, FunctioningZone::Hand),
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
    let mut cost = match prefix {
        [] => Cost::default(),
        prefix => activation(prefix)?,
    };
    cost.terms.push(source(act));
    Ok(Some((cost, zone)))
}

fn exile_zone(
    exile: &ast::CostExile,
    prefix: &[ast::Cost],
) -> Result<(kir::Act, FunctioningZone), Failure> {
    Ok(match (exile.from.as_deref(), prefix) {
        (Some(from), [ast::Cost::Mana(_)]) if your_graveyard(from) => {
            (kir::Act::Exile, FunctioningZone::Graveyard)
        }
        (
            None,
            []
            | [ast::Cost::Mana(_)]
            | [ast::Cost::TapSelf(_)]
            | [ast::Cost::Mana(_), ast::Cost::TapSelf(_)],
        ) => (kir::Act::Exile, FunctioningZone::Battlefield),
        _ => return Err(exile_gap()),
    })
}

/// The ability's own source is what `act` takes.
pub(super) fn source(act: kir::Act) -> CostTerm {
    CostTerm::The {
        act,
        what: kir::Ref::Source,
    }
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
) -> Result<Cost, Failure> {
    let reject = || unsupported("keyword", format!("keyword:{}:cost", k.keyword));
    let costs = k.cost.as_deref().ok_or_else(reject)?;
    if let Some(line) = line
        && !matches!(costs, [ast::Cost::Mana(_)])
    {
        keyword_spelled(k, line)?;
    }
    activation(costs).map_err(|_| reject())
}

/// A keyword's cost that announces nothing, as a cast pays it.
pub(super) fn keyword(k: &ast::KeywordInstance, line: &SourceLine) -> Result<Cost, Failure> {
    let reject = || unsupported("keyword", format!("keyword:{}:cost", k.keyword));
    if keywords::parameters(k) != ["cost"] {
        return Err(reject());
    }
    if let Some([ast::Cost::Mana(_)]) = k.cost.as_deref() {
        let mut name = k.keyword.clone();
        name.get_mut(..1).ok_or_else(reject)?.make_ascii_uppercase();
        return Ok(Cost::mana(keywords::keyword_mana(k, &name, &line.text)?));
    }
    let paid = keyword_paid(k, Some(line))?;
    printed_life(&paid)?;
    if paid.announces_mana() || paid.base_mana().colored.contains(&Color::C) {
        return Err(reject());
    }
    Ok(paid)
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
    if mana.xs > 0 || !mana.hybrid.is_empty() {
        return Err(unsupported("compose.cost", "verb:modal:mode_cost"));
    }
    Ok((mana.base, format!("{} — ", keywords::printed_mana(symbols))))
}

/// CR 602.2b, 605.3a: a printed cost, with what paying it announces
/// (CR 107.3a, 107.4e-f). The caller supplies its own CR 602/605
/// announcement site and checks which bindings it can supply.
pub(crate) fn activation(costs: &[ast::Cost]) -> Result<Cost, Failure> {
    if costs.is_empty() {
        return Err(unsupported("compose.cost", "missing activation cost"));
    }
    let mut mana = None;
    let mut terms = kir::Terms::default();
    for cost in costs {
        let term = match cost {
            ast::Cost::TapSelf(_) => CostTerm::Tap,
            ast::Cost::UntapSelf(_) => source(kir::Act::Untap),
            ast::Cost::Exert(exert) if crate::references::names_source(&exert.what) => {
                source(kir::Act::Exert)
            }
            ast::Cost::Unattach(unattach)
                if crate::references::names_source(&unattach.what)
                    && !crate::references::grantor(&unattach.what) =>
            {
                source(kir::Act::Unattach)
            }
            ast::Cost::Unattach(unattach) if crate::references::grantor(&unattach.what) => {
                CostTerm::The {
                    act: kir::Act::Unattach,
                    what: kir::Ref::Grantor,
                }
            }
            ast::Cost::Mill(mill) => mill_term(mill)?,
            _ if let Some(top) = exile_top(cost) => top?,
            ast::Cost::Mana(printed) => {
                // A parser symbol is a complete symbol. Reject embedded
                // braces instead of reinterpreting them as other terms.
                let price = activation_mana(unmultiplied(printed)?, "compose.cost")?;
                if mana.replace(price).is_some() {
                    return Err(duplicate());
                }
                continue;
            }
            ast::Cost::Sacrifice(sacrifice) if crate::references::names_source(&sacrifice.what) => {
                source(kir::Act::Sacrifice)
            }
            ast::Cost::Return(ret)
                if ret.from.is_none()
                    && matches!(ret.owner, ast::CostReturnOwner::Owner)
                    && crate::references::names_source(&ret.what) =>
            {
                source(kir::Act::Return)
            }
            ast::Cost::Sacrifice(_)
            | ast::Cost::Discard(_)
            | ast::Cost::TapObjects(_)
            | ast::Cost::UntapObjects(_)
            | ast::Cost::CollectEvidence(_)
            | ast::Cost::Behold(_)
            | ast::Cost::Reveal(_)
            | ast::Cost::Exile(_)
            | ast::Cost::Return(_) => CostTerm::Things(chosen::lower(cost)?),
            ast::Cost::Energy(pay) => energy(pay)?,
            ast::Cost::PayLife(pay) => {
                if pay.multiplier.is_some() {
                    return Err(multiplied());
                }
                CostTerm::Life(CostN::Is(activation_life(&pay.amount)?))
            }
            ast::Cost::RemoveCounters(remove) => match chosen_counter_removal(cost, remove) {
                Some(term) => term,
                None => crate::rules::lower_remove_counter_cost(remove)?,
            },
            ast::Cost::PutCounters(put) => {
                let on = if crate::references::names_source(&put.on) {
                    kir::On::The(kir::Ref::Source)
                } else {
                    kir::On::One(holder_paying(cost, &put.on)?)
                };
                CostTerm::Counters {
                    put: true,
                    on,
                    kind: kir::CounterPick::Named(crate::operands::object_counter_kind(
                        &put.counter.r#type,
                    )?),
                    n: CostN::of(fixed_positive_amount(&put.count)?),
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
    let sacrifices_source = terms.source_act(kir::Act::Sacrifice);
    for term in terms.iter_mut() {
        if let CostTerm::Things(things) = term
            && sacrifices_source
            && things.act == kir::Act::Sacrifice
        {
            *things = things.clone().another(true);
        }
    }
    Ok(Cost::of(mana, terms))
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

/// CR 119.4: a computed life amount is refused where no stack ability locks it.
pub(crate) fn printed_life(cost: &Cost) -> Result<(), Failure> {
    if cost.terms.computed_life().is_some() {
        return Err(unsupported(
            "compose.cost",
            "computed life cost outside a stack ability",
        ));
    }
    Ok(())
}

/// CR 601.2h: choose one matching permanent controlled by the payer.
fn holder_paying(cost: &ast::Cost, subject: &ast::ObjectRef) -> Result<kir::Pred, Failure> {
    if crate::references::names_source(subject) {
        return Ok(kir::Pred(vec![Atom::Is {
            object: kir::Ref::Source,
        }]));
    }
    let Some((filter, 1)) = chosen_objects(subject) else {
        return Err(unread(cost));
    };
    if filter.control != Some(ast::ObjectFilterControl::You) {
        return Err(unread(cost));
    }
    let mut chosen = Printed::cost().describe(filter, Thing::Permanent)?;
    // CR 118.3: a cost is paid with the payer's own.
    chosen
        .0
        .retain(|atom| !matches!(atom, Atom::ControlledBy { .. }));
    Ok(chosen)
}

/// CR 118.3, 601.2h, 602.2b: "Remove [N] [kind] counter(s) from a [quality]
/// you control", or "a counter" of any kind. One permanent is chosen as the
/// cost is paid; counters among several permanents are another cost.
fn chosen_counter_removal(cost: &ast::Cost, remove: &ast::CostRemoveCounters) -> Option<CostTerm> {
    // Counters of one kind on the source are a cost of their own.
    let any = matches!(
        &*remove.counter,
        ast::ObjectFilterCounterConstraintsItemCounter::Any
    );
    if remove.distributed.is_some() || crate::references::names_source(&remove.from) && !any {
        return None;
    }
    let filter = holder_paying(cost, &remove.from).ok()?;
    let ast::CostRemoveCountersCount::Amount(count) = &*remove.count else {
        return None;
    };
    let amount = fixed_positive_amount(count).ok()?;
    let counter = match &*remove.counter {
        ast::ObjectFilterCounterConstraintsItemCounter::CounterSpec(spec) => {
            kir::CounterPick::Named(crate::operands::object_counter_kind(&spec.r#type).ok()?)
        }
        ast::ObjectFilterCounterConstraintsItemCounter::Any if amount == Quantity::from(1) => {
            kir::CounterPick::Any
        }
        _ => return None,
    };
    Some(CostTerm::Counters {
        put: false,
        on: kir::On::One(filter),
        kind: counter,
        n: CostN::of(amount),
    })
}

/// CR 701.68a: N -1/-1 counters on a creature you control.
fn blight_term(amount: Quantity) -> CostTerm {
    CostTerm::Counters {
        put: true,
        on: kir::On::One(kir::Pred::creatures()),
        kind: kir::CounterPick::Named(kir::CounterKind::MinusOneMinusOne),
        n: CostN::of(amount),
    }
}

/// CR 118.8, 601.2h: whether the payer chooses what `cost` acts on, so its
/// payment records it. A cost that acts on the source itself has no choice.
pub(crate) fn takes_chosen(cost: &ast::Cost) -> bool {
    use ast::ObjectRef::{SelfObject, This};
    let chosen = |what: &ast::ObjectRef| !matches!(what, This(_) | SelfObject(_));
    match cost {
        ast::Cost::Sacrifice(cost) => chosen(&cost.what),
        ast::Cost::Exile(cost) => chosen(&cost.what),
        ast::Cost::Return(cost) => chosen(&cost.what),
        ast::Cost::Discard(cost) => {
            !matches!(&*cost.what, ast::CostDiscardWhat::ObjectRef(what) if !chosen(what))
        }
        ast::Cost::TapObjects(_)
        | ast::Cost::UntapObjects(_)
        | ast::Cost::CollectEvidence(_)
        | ast::Cost::Behold(_)
        | ast::Cost::Reveal(_) => true,
        _ => false,
    }
}

fn same_slot(left: &CostTerm, right: &CostTerm) -> bool {
    if let (
        CostTerm::Counters { put, on, .. },
        CostTerm::Counters {
            put: other,
            on: its,
            ..
        },
    ) = (left, right)
    {
        return put == other && (*put || std::mem::discriminant(on) == std::mem::discriminant(its));
    }
    // CR 118.10: "sacrifice a Swamp and a Forest" is two costs.
    let discriminant = std::mem::discriminant(left);
    left.things().is_none() && discriminant == std::mem::discriminant(right)
}

fn unread_additional(detail: &str) -> Failure {
    unsupported("additional-cost", format!("kind:additional-cost:{detail}"))
}

/// CR 107.3a, 118.8, 601.2f-h: one cost beside the mana cost. "Pay N life"
/// pays N, or the X the caster announced; "[act on] N [quality]" acts on
/// objects the caster chooses.
fn additional_term(cost: &ast::Cost, line: &str) -> Result<CostTerm, Failure> {
    if let ast::Cost::PayLife(pay) = cost {
        let (amount, printed) = if prints_x(cost) {
            (CostN::X, "X".to_owned())
        } else if pay.multiplier.is_none() {
            let amount =
                fixed_positive_amount(&pay.amount).map_err(|_| unread_additional("life"))?;
            let printed = amount.to_string();
            (CostN::of(amount), printed)
        } else {
            return Err(unread_additional("life"));
        };
        if !line.contains(&format!("pay {printed} life")) {
            return Err(unread_additional("printed"));
        }
        return Ok(CostTerm::Life(amount));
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
            | ast::Cost::Behold(_)
            | ast::Cost::CollectEvidence(_)
    ) {
        return Err(unread_additional(&variant(cost)));
    }
    let cost =
        chosen::lower(cost).map_err(|_| unread_additional(&format!("{}-filter", variant(cost))))?;
    if cost.excludes_source() {
        return Err(unread_additional("chosen_count"));
    }
    Ok(CostTerm::Things(cost))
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
    let role = CastRole::Extra {
        required: optional.is_none(),
        repeat: false,
    };
    let extra = |costs: &[ast::Cost], between: bool| {
        let keyword = optional.and_then(|_| cast_options::named(costs));
        let mut option = CastOption::new(keyword, role);
        let (mut price, mut terms) = (None, kir::Terms::default());
        for cost in costs {
            match cost {
                ast::Cost::Mana(mana) if between && price.is_none() => {
                    price = Some(mana_cost(&keywords::printed_mana(unmultiplied(mana)?))?.into());
                }
                // CR 701.67a: "waterbend [cost]" pays that mana.
                ast::Cost::Waterbend(bend) if price.is_none() => {
                    let words = format!("waterbend {}", keywords::printed_mana(&bend.symbols));
                    if !line.contains(&words) {
                        return Err(unread_additional("printed"));
                    }
                    option.label = "Waterbend".into();
                    price = Some(kir::ManaPrice {
                        by_tapping: true,
                        ..activation_mana(&bend.symbols, "additional-cost")?
                    });
                }
                cost => terms.push(additional_term(cost, line)?),
            }
        }
        let paid = Cost::of(price, terms);
        option.price = match optional {
            Some(_) => paid,
            None => announced_number(paid),
        }
        .into();
        Ok::<_, Failure>(option)
    };
    if let ([ast::Cost::Choice(choice)], None, None) =
        (costs.as_slice(), optional, cost_modifications)
    {
        let mut option = CastOption::new(None, role);
        let mut each = vec![];
        for costs in &choice.options {
            match costs.as_slice() {
                [ast::Cost::Forage(_)] => each.extend(forage()),
                costs => each.push(extra(costs, true)?.cost().clone()),
            }
        }
        option.price = kir::Price(each);
        return Ok(vec![option]);
    }
    let mut option = extra(costs, false)?;
    if let Some(changes) = cost_modifications {
        let less = match (changes.as_slice(), option.things()) {
            ([change], Some(cost)) if optional.is_some() => {
                paid_once(change, option.keyword).or_else(|| paid_reduction(change, cost))
            }
            _ => None,
        };
        option.less = Some(less.ok_or_else(|| unread_additional("cost-modifications"))?);
    }
    Ok(vec![option])
}

/// CR 701.61a: "Exile three cards from your graveyard or sacrifice a Food."
pub(super) fn forage() -> [Cost; 2] {
    let food = Pred(vec![kir::Atom::Subtype {
        subtype: "Food".into(),
    }]);
    let exiled = kir::Things::new(kir::Act::Exile, Pred::default(), 3);
    [
        exiled.from(kir::CostCardZone::Graveyard),
        kir::Things::new(kir::Act::Sacrifice, food, 1),
    ]
    .map(|things| Cost::of(None, vec![CostTerm::Things(things)]))
}

/// CR 601.2f: "This spell costs {N} less to cast if [its own `keyword` cost
/// was paid]".
fn paid_once(
    change: &ast::CostModification,
    keyword: Option<CastKeyword>,
) -> Option<mtg_contracts::PaidReduction> {
    let ast::CostModification {
        change,
        multiplier: None,
        bindings: None,
        minimum_total_mana: None,
        maximum_reduction: None,
        colored_only: None,
        only_color: None,
        condition: Some(paid),
    } = change
    else {
        return None;
    };
    generic_less(change, paid, keyword?)
}

fn generic_less(
    change: &ast::CostModificationChange,
    paid: &ast::Condition,
    keyword: CastKeyword,
) -> Option<mtg_contracts::PaidReduction> {
    let ast::Condition::KeywordChoice(choice) = paid else {
        return None;
    };
    let named = match choice.keyword {
        ast::LinkedChoiceKeyword::Bargain => CastKeyword::Bargain,
        ast::LinkedChoiceKeyword::CollectEvidence => CastKeyword::CollectEvidence,
        _ => return None,
    };
    let (ast::CostModificationChangeDirection::Reduce, [amount]) =
        (change.direction, change.symbols.as_slice())
    else {
        return None;
    };
    (named == keyword).then_some(mtg_contracts::PaidReduction::Once(amount.parse().ok()?))
}

/// The same as a static ability of its own, after the keyword's line: what
/// paying the option takes off the price.
pub(super) fn static_paid_less(
    effect: &ast::StaticEffect,
    definition: &mut Definition,
) -> Option<()> {
    let ast::StaticEffect::Conditional(x) = effect else {
        return None;
    };
    let ast::StaticEffect::CostModification(cost) = x.effect.as_ref() else {
        return None;
    };
    let ast::StaticEffectCostModification {
        scope,
        change,
        condition: None,
        multiplier: None,
        bindings: None,
        minimum_total_mana: None,
        maximum_reduction: None,
        colored_only: None,
        only_color: None,
    } = cost.as_ref()
    else {
        return None;
    };
    let ast::CostModificationScope::Cast(cast) = scope.as_ref() else {
        return None;
    };
    let own = matches!(cast.spells.as_ref(), ast::ObjectRef::This(this) if this.noun == "spell")
        && cast.caster.is_none()
        && cast.from.is_none()
        && cast.not_from.is_none()
        && cast.occurrence.is_none();
    let option = (definition.cast_options.iter_mut())
        .find(|option| option.keyword == Some(CastKeyword::Bargain) && option.less.is_none())?;
    option.less = Some(generic_less(change, &x.condition, CastKeyword::Bargain).filter(|_| own)?);
    Some(())
}

/// CR 601.2f: "This spell costs {N} less to cast for each [object] [paid]
/// this way."
fn paid_reduction(
    change: &ast::CostModification,
    cost: &kir::Things,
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
    let event = match cost.act {
        kir::Act::Sacrifice => Event::Sacrifice,
        kir::Act::Exile => Event::Exile,
        kir::Act::Tap => Event::Tap,
        _ => return None,
    };
    // The counted noun names the chosen objects again.
    let noun = match present_fields(&of).as_slice() {
        ["cls"] => true,
        ["types"] => {
            let named = Printed::cost().describe(&of, Thing::Permanent).ok()?;
            cost.filters().eq([&named])
        }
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
    matches!(condition, ast::Condition::Variant19(paid)
        if matches!(paid.what.as_ref(), ast::ObjectRef::This(source) if source.noun == "spell"))
}
