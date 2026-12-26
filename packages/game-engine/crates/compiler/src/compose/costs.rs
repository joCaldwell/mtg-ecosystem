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
mod terms;
pub(crate) use resolving::price as resolving;
pub(super) use terms::exile_top;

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
pub(crate) fn asks_chosen_amount(pay: &ast::EffectPayCost) -> bool {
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
        ast::Cost::Mana(mana) => return mana.symbols.iter().any(|symbol| symbol == "X"),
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

/// The ability's own source is what `act` takes.
pub(super) fn source(act: kir::Act) -> CostTerm {
    CostTerm::The {
        act,
        what: kir::Ref::Source,
    }
}

/// The keyword's own printed line, behind any ability word, says its name and
/// a dash, and nothing after its cost but the restriction it has.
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
    let text = (line.text.split_once(" \u{2014} ")).map_or(&*line.text, |(_, text)| text);
    let (name, cost) = text.split_once('\u{2014}').ok_or_else(reject)?;
    let cost = cost.strip_suffix(after).ok_or_else(reject)?;
    let named = name.starts_with(char::is_uppercase) && name.eq_ignore_ascii_case(&k.keyword);
    (named && !cost.is_empty()).then_some(()).ok_or_else(reject)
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

/// CR 700.2h: what a printed mode costs, and the words that say so.
pub(super) fn of_mode(cost: &ast::CostMana) -> Result<(ManaCost, String), Failure> {
    let symbols = unmultiplied(cost)?;
    let mana = activation_mana(symbols, "compose.cost")?;
    if mana.xs > 0 || !mana.hybrid.is_empty() {
        return Err(unsupported("compose.cost", "verb:modal:mode_cost"));
    }
    Ok((mana.base, format!("{} — ", keywords::printed_mana(symbols))))
}

/// CR 602.2b, 605.3a: a printed cost paid from the battlefield, with what
/// paying it announces (CR 107.3a, 107.4e-f). The caller checks which of its
/// terms can be paid where it is.
pub(crate) fn activation(costs: &[ast::Cost]) -> Result<Cost, Failure> {
    match terms::announced(costs)? {
        (cost, FunctioningZone::Battlefield) => Ok(cost),
        _ => Err(unsupported("compose.cost", "cost:source_zone")),
    }
}

/// The same for an ability its source can have in another zone.
pub(super) fn from_any_zone(costs: &[ast::Cost]) -> Result<(Cost, FunctioningZone), Failure> {
    terms::announced(costs)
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

fn unread_additional(detail: &str) -> Failure {
    unsupported("additional-cost", format!("kind:additional-cost:{detail}"))
}

/// CR 118.8, 601.2b: "As an additional cost to cast this spell, [costs]",
/// "..., [cost] or [cost]", of which each cast pays one, or "..., you may
/// [cost]" with what the choice takes off the mana. The option is declared
/// before targets and paid with the locked total.
pub(super) fn spell_additional(
    printed: &ast::AbilityAdditionalCost,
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
    if definition.cast_options.iter().any(own) {
        return Err(unread_additional("second"));
    }
    let role = CastRole::Extra {
        required: optional.is_none(),
        repeat: false,
    };
    let extra = |costs: &[ast::Cost]| {
        let keyword = optional.and_then(|_| cast_options::named(costs));
        let mut option = CastOption::new(keyword, role);
        let paid = activation(costs)?;
        if paid.by_tapping() {
            option.label = "Waterbend".into();
        }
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
                costs => each.push(extra(costs)?.cost().clone()),
            }
        }
        option.price = kir::Price(each);
        return Ok(vec![option]);
    }
    let mut option = extra(costs)?;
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
