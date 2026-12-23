//! Fixed chosen-object terms (CR 302.6, 400.3, 602.2b, 701.9, 701.13, 701.20, 701.21, 701.26).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use ChosenCostAction::{Discard, Exile, ReturnToHand, Reveal, Sacrifice, Tap};

pub(crate) fn lower(cost: &ast::Cost) -> Result<ChosenObjectCost, Failure> {
    use ast::ObjectFilterCls::Card;
    let gap = || match cost {
        ast::Cost::Sacrifice(_) => unsupported("cost", "unsupported complete sacrifice filter"),
        _ => unsupported("compose.cost", "unsupported complete chosen-object cost"),
    };
    if let Some(cost) = takes_all(cost)? {
        return Ok(cost);
    }
    let (mut action, what) = match cost {
        ast::Cost::Discard(discard) => match &*discard.what {
            ast::CostDiscardWhat::ObjectRef(what) => (Discard, &**what),
            _ => return Err(gap()),
        },
        ast::Cost::Reveal(reveal) if reveal.from.is_none() => (Reveal, &*reveal.what),
        ast::Cost::TapObjects(tap) => {
            if let Some(cost) = total_power(&tap.what) {
                return Ok(cost);
            }
            (Tap, &*tap.what)
        }
        ast::Cost::Sacrifice(sacrifice) => (Sacrifice, &*sacrifice.what),
        // The exiled card's zone is in its filter; the action names it.
        ast::Cost::Exile(exile) if exile.from.is_none() => (
            Exile {
                from: CostCardZone::Graveyard,
            },
            &*exile.what,
        ),
        ast::Cost::Return(ret)
            if ret.from.is_none() && matches!(ret.owner, ast::CostReturnOwner::Owner) =>
        {
            (ReturnToHand, &*ret.what)
        }
        _ => return Err(gap()),
    };
    let random = matches!(cost, ast::Cost::Discard(discard) if discard.random.is_some());
    let (quality, count) = chosen_quantity(what).ok_or_else(gap)?;
    let mut filter = quality.clone();
    let another = match filter.other.take() {
        None => false,
        Some(true) if action != Discard => true,
        _ => return Err(gap()),
    };
    // "Another creature or an artifact" excludes the source only from
    // the creature branch. R7 attaches `other` to the whole object union,
    // while the cost's `another` would apply it to both branches.
    // Throne of Eldraine Release Notes, Elite Headhunter:
    // https://magic.wizards.com/en/news/feature/throne-eldraine-release-notes-2019-09-20
    if action == Sacrifice && another && filter.any_of.is_some() {
        return Err(unsupported(
            "cost",
            "unresolved source exclusion across sacrifice alternatives",
        ));
    }
    // The action binds the candidate's zone, controller and tap state.
    let battlefield = action.takes_permanents();
    let filter = match action {
        Tap if filter.control == Some(ast::ObjectFilterControl::You)
            && strings(&filter.status) == ["untapped"] =>
        {
            filter.control = None;
            filter.status = None;
            crate::operands::lower_cost_permanent_filter(&filter)?
        }
        ReturnToHand if filter.control == Some(ast::ObjectFilterControl::You) => {
            filter.control = None;
            crate::operands::lower_cost_permanent_filter(&filter)?
        }
        Sacrifice if !present_fields(&filter).is_empty() => {
            crate::operands::lower_cost_permanent_filter(&filter)?
        }
        Discard if filter.cls == Some(Card) => crate::operands::lower_card_filter(&filter)?,
        // CR 701.20b: the revealed card stays in its owner's hand.
        Reveal
            if filter.cls == Some(Card) && filter.zone.take().as_deref().is_some_and(your_hand) =>
        {
            crate::operands::lower_card_filter(&filter)?
        }
        Exile { .. } if filter.cls == Some(Card) => {
            let from = match filter.zone.take().as_deref() {
                Some(zone) if your_graveyard(zone) => CostCardZone::Graveyard,
                Some(zone) if your_hand(zone) => CostCardZone::Hand,
                _ => return Err(gap()),
            };
            action = Exile { from };
            crate::operands::lower_card_filter(&filter)?
        }
        _ => return Err(gap()),
    };
    if !kir::cost_characteristic_predicate(&filter, battlefield) {
        return Err(gap());
    }
    Ok(ChosenObjectCost {
        random,
        minimum_power: None,
        action,
        filter,
        count,
        another,
    })
}

/// CR 118.3, 601.2h, 701.9a, 701.21a: "Discard your hand" and "sacrifice all
/// [quality] you control": every such card or permanent, chosen by nobody.
fn takes_all(cost: &ast::Cost) -> Result<Option<ChosenObjectCost>, Failure> {
    let (action, filter) = match cost {
        ast::Cost::Discard(discard)
            if discard.random.is_none() && matches!(*discard.what, ast::CostDiscardWhat::Hand) =>
        {
            (Discard, Pred::default())
        }
        ast::Cost::Sacrifice(sacrifice) => {
            let ast::ObjectRef::All(all) = &*sacrifice.what else {
                return Ok(None);
            };
            let mut filter = (*all.filter).clone();
            if filter.control.take() != Some(ast::ObjectFilterControl::You) {
                return Ok(None);
            }
            (
                Sacrifice,
                crate::operands::lower_cost_permanent_filter(&filter)?,
            )
        }
        _ => return Ok(None),
    };
    Ok(Some(ChosenObjectCost {
        random: false,
        minimum_power: None,
        action,
        filter,
        count: CostQuantity::All,
        another: false,
    }))
}

/// CR 602.2b, 701.26a: "Tap any number of other untapped creatures you
/// control with total power N or greater". Any other wording keeps the gap.
fn total_power(what: &ast::ObjectRef) -> Option<ChosenObjectCost> {
    let ast::ObjectRef::Filter(what) = what else {
        return None;
    };
    let ast::ObjectRefFilter {
        filter,
        count,
        up_to: None,
        group_constraints: Some(constraints),
        random: None,
    } = &**what
    else {
        return None;
    };
    let [ast::GroupConstraint::AttributeSum(sum)] = constraints.as_slice() else {
        return None;
    };
    if !any_number(count)
        || sum.attribute != ast::ObjectFilterImplicitComparisonAttribute::Power
        || sum.comparison.op != ast::ComparisonOp::Ge
        || strings(&filter.status) != ["untapped"]
    {
        return None;
    }
    let minimum = fixed_count(&sum.comparison.value).filter(|minimum| *minimum > 0)?;
    let mut candidates = (**filter).clone();
    candidates.status = None;
    let others = matches!(
        candidates.other_than.take().as_deref(),
        Some(ast::ObjectFilterOtherThan::ObjectRef(object))
            if matches!(**object, ast::ObjectRef::This(_))
    );
    let yours = candidates.control.take() == Some(ast::ObjectFilterControl::You);
    let filter = crate::operands::lower_cost_permanent_filter(&candidates).ok()?;
    (others && yours && filter == Pred::creatures()).then(|| ChosenObjectCost {
        random: false,
        minimum_power: Some(minimum),
        action: Tap,
        filter,
        count: CostQuantity::fixed(1),
        another: true,
    })
}
