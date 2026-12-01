//! Fixed chosen-object terms (CR 302.6, 602.2b, 701.9, 701.13, 701.26).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;
use ChosenCostAction::{Discard, ExileFromGraveyard, Tap};

pub(crate) fn lower(cost: &ast::Cost) -> Result<ChosenObjectCost, Failure> {
    use ast::ObjectFilterCls::Card;
    let (action, what) = match cost {
        // CR 601.2h: this cost belongs after the other terms. This
        // activation path only orders terms in the first payment phase.
        ast::Cost::Discard(discard) if discard.random == Some(true) => {
            return Err(unsupported(
                "compose.cost",
                "random discard requires the later cost-payment phase",
            ));
        }
        ast::Cost::Discard(discard) => match (&*discard.what, discard.random) {
            (ast::CostDiscardWhat::ObjectRef(what), None) => (Discard, &**what),
            _ => return Err(gap()),
        },
        ast::Cost::TapObjects(tap) => (Tap, &*tap.what),
        ast::Cost::Exile(exile) if exile.from.is_none() => (ExileFromGraveyard, &*exile.what),
        _ => return Err(gap()),
    };
    let (quality, count) = chosen_objects(what).ok_or_else(gap)?;
    let mut filter = quality.clone();
    let another = match filter.other.take() {
        None => false,
        Some(true) if action != Discard => true,
        _ => return Err(gap()),
    };
    // The action binds the candidate's zone, controller and tap state.
    let filter = match action {
        Tap if filter.control == Some(ast::ObjectFilterControl::You)
            && strings(&filter.status) == ["untapped"] =>
        {
            filter.control = None;
            filter.status = None;
            crate::operands::lower_cost_permanent_filter(&filter)?
        }
        Discard if filter.cls == Some(Card) => crate::operands::lower_card_filter(&filter)?,
        ExileFromGraveyard
            if filter.cls == Some(Card) && filter.zone.as_deref().is_some_and(your_graveyard) =>
        {
            filter.zone = None;
            crate::operands::lower_card_filter(&filter)?
        }
        _ => return Err(gap()),
    };
    if !kir::cost_characteristic_predicate(&filter, action == Tap) {
        return Err(gap());
    }
    Ok(ChosenObjectCost {
        minimum_power: None,
        action,
        filter,
        count,
        another,
    })
}

fn gap() -> Failure {
    unsupported("compose.cost", "unsupported complete chosen-object cost")
}
