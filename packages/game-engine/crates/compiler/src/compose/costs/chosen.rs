//! Fixed chosen-object terms (CR 302.6, 602.2b, 701.9, 701.13, 701.21, 701.26).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;
use ChosenCostAction::{Discard, ExileFromGraveyard, Sacrifice, Tap};

pub(crate) fn lower(cost: &ast::Cost) -> Result<ChosenObjectCost, Failure> {
    use ast::ObjectFilterCls::Card;
    let gap = || match cost {
        ast::Cost::Sacrifice(_) => unsupported("cost", "unsupported complete sacrifice filter"),
        _ => unsupported("compose.cost", "unsupported complete chosen-object cost"),
    };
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
        ast::Cost::Sacrifice(sacrifice) => (Sacrifice, &*sacrifice.what),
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
    let battlefield = matches!(action, Tap | Sacrifice);
    let filter = match action {
        Tap if filter.control == Some(ast::ObjectFilterControl::You)
            && strings(&filter.status) == ["untapped"] =>
        {
            filter.control = None;
            filter.status = None;
            crate::operands::lower_cost_permanent_filter(&filter)?
        }
        Sacrifice if !present_fields(&filter).is_empty() => {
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
    if !kir::cost_characteristic_predicate(&filter, battlefield) {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compose::tests::accounted;

    #[test]
    fn ooze_garden_sacrifice_clause() {
        let raw = include_str!(
            "../../../../../tests/fixtures/cards/ed1e065d-93b8-4017-9e12-427443548fc5.json"
        );
        // Clause only: the variable token body still rejects.
        let (_, ast::Ability::Activated(ability)) = accounted(raw, 0, None).unwrap() else {
            panic!("expected the printed activation");
        };
        let [_, cost @ ast::Cost::Sacrifice(_)] = ability.costs.as_slice() else {
            panic!("expected mana and the printed sacrifice");
        };
        assert_eq!(
            lower(cost).unwrap().filter,
            Pred(vec![
                Atom::Type {
                    kind: CardKind::Creature,
                },
                Atom::NotSubtype {
                    subtype: "Ooze".into(),
                },
            ])
        );
    }
}
