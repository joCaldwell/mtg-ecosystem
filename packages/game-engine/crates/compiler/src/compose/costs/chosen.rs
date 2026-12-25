//! Fixed chosen-object terms (CR 302.6, 400.3, 602.2b, 701.9, 701.13, 701.20, 701.21, 701.26).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use kir::Act::{Discard, Exile, Return, Reveal, Sacrifice, Tap, Untap};
use kir::{CostCardZone, Things};

pub(crate) fn lower(cost: &ast::Cost) -> Result<Things, Failure> {
    use ast::ObjectFilterCls::Card;
    let gap = || match cost {
        ast::Cost::Sacrifice(_) => unsupported("cost", "unsupported complete sacrifice filter"),
        _ => unsupported("compose.cost", "unsupported complete chosen-object cost"),
    };
    if let Some(cost) = takes_all(cost)? {
        return Ok(cost);
    }
    match cost {
        ast::Cost::CollectEvidence(evidence) => {
            let least = fixed_count(&evidence.amount).filter(|n| *n > 0);
            return least.map(Things::evidence).ok_or_else(gap);
        }
        ast::Cost::Behold(behold) => return beheld(behold).ok_or_else(gap),
        _ => {}
    }
    let mut from = CostCardZone::Graveyard;
    let (act, what) = match cost {
        ast::Cost::Discard(discard) => match &*discard.what {
            ast::CostDiscardWhat::ObjectRef(what) => (Discard, &**what),
            _ => return Err(gap()),
        },
        ast::Cost::Reveal(reveal) if reveal.from.is_none() => (Reveal, &*reveal.what),
        ast::Cost::TapObjects(tap) => {
            if let Some(cost) = crewed(&tap.what) {
                return Ok(cost);
            }
            (Tap, &*tap.what)
        }
        ast::Cost::UntapObjects(untap) => (Untap, &*untap.what),
        ast::Cost::Sacrifice(sacrifice) => {
            if let Some((creatures, least)) = total_power(&sacrifice.what)
                && creatures.other_than.is_none()
            {
                let filter = crate::operands::lower_cost_permanent_filter(&creatures)?;
                return Ok(Things::new(Sacrifice, filter, 1).reaching(kir::Stat::Power, least));
            }
            (Sacrifice, &*sacrifice.what)
        }
        // The exiled card's zone is in its filter.
        ast::Cost::Exile(exile) if exile.from.is_none() => (Exile, &*exile.what),
        ast::Cost::Return(ret)
            if ret.from.is_none() && matches!(ret.owner, ast::CostReturnOwner::Owner) =>
        {
            (Return, &*ret.what)
        }
        _ => return Err(gap()),
    };
    let random = matches!(cost, ast::Cost::Discard(discard) if discard.random.is_some());
    let (quality, count) = chosen_quantity(what).ok_or_else(gap)?;
    let mut filter = quality.clone();
    let another = match filter.other.take() {
        None => false,
        Some(true) if act != Discard => true,
        _ => return Err(gap()),
    };
    // "Another creature or an artifact" excludes the source only from the
    // creature branch; the parser keeps "another creature or artifact" apart,
    // as one alternative inside `allOf`.
    // Throne of Eldraine Release Notes, Elite Headhunter:
    // https://magic.wizards.com/en/news/feature/throne-eldraine-release-notes-2019-09-20
    if act == Sacrifice
        && another
        && let Some(branches) = filter.any_of.take()
    {
        if !present_fields(&filter).is_empty() {
            return Err(gap());
        }
        let mut any_of = vec![];
        for (at, branch) in branches.iter().enumerate() {
            any_of.push(kir::Part {
                filter: crate::operands::lower_cost_permanent_filter(branch)?,
                zone: CostCardZone::Battlefield,
                another: at == 0,
            });
        }
        let things = Things::new(act, Pred::default(), 1).number(count);
        return Ok(Things { any_of, ..things });
    }
    // The action binds the candidate's zone, controller and tap state.
    let battlefield = matches!(act, Return | Sacrifice | Tap | Untap);
    let filter = match act {
        Tap if filter.control == Some(ast::ObjectFilterControl::You)
            && strings(&filter.status) == ["untapped"] =>
        {
            filter.control = None;
            filter.status = None;
            crate::operands::lower_cost_permanent_filter(&filter)?
        }
        Untap
            if filter.control == Some(ast::ObjectFilterControl::You)
                && strings(&filter.status) == ["tapped"] =>
        {
            filter.control = None;
            filter.status = None;
            crate::operands::lower_cost_permanent_filter(&filter)?
        }
        Return if filter.control == Some(ast::ObjectFilterControl::You) => {
            filter.control = None;
            crate::operands::lower_cost_permanent_filter(&filter)?
        }
        Sacrifice if !present_fields(&filter).is_empty() => {
            crate::operands::lower_cost_permanent_filter(&filter)?
        }
        Discard
            if filter.cls == Some(Card)
                || (filter.any_of.iter().flatten()).any(|_| true)
                    && (filter.any_of.iter().flatten()).all(|one| one.cls == Some(Card)) =>
        {
            crate::operands::lower_card_filter(&filter)?
        }
        // CR 701.20b: the revealed card stays in its owner's hand.
        Reveal
            if filter.cls == Some(Card) && filter.zone.take().as_deref().is_some_and(your_hand) =>
        {
            crate::operands::lower_card_filter(&filter)?
        }
        Exile if filter.cls.is_none() && filter.control == Some(ast::ObjectFilterControl::You) => {
            filter.control = None;
            from = CostCardZone::Battlefield;
            crate::operands::lower_cost_permanent_filter(&filter)?
        }
        Exile if filter.cls == Some(Card) => {
            from = match filter.zone.take().as_deref() {
                Some(zone) if your_graveyard(zone) => CostCardZone::Graveyard,
                Some(zone) if your_hand(zone) => CostCardZone::Hand,
                _ => return Err(gap()),
            };
            crate::operands::lower_card_filter(&filter)?
        }
        _ => return Err(gap()),
    };
    if !kir::cost_characteristic_predicate(
        &filter,
        battlefield || from == CostCardZone::Battlefield,
    ) {
        return Err(gap());
    }
    let mut things = Things::new(act, filter, 1).number(count).another(another);
    if act == Exile {
        things = things.from(from);
    }
    Ok(Things { random, ..things })
}

/// CR 701.4a: "Behold N [quality]".
fn beheld(behold: &ast::CostBehold) -> Option<Things> {
    if behold.exile.is_some() {
        return None;
    }
    let count = fixed_count(&behold.count).filter(|n| *n > 0)?;
    let mut card = (*behold.quality).clone();
    card.cls = Some(ast::ObjectFilterCls::Card);
    Some(Things::beheld(
        crate::operands::lower_card_filter(&card).ok()?,
        crate::operands::lower_cost_permanent_filter(&behold.quality).ok()?,
        count,
    ))
}

/// CR 118.3, 601.2h, 701.9a, 701.13a, 701.21a: "Discard your hand", "sacrifice
/// all [quality] you control" and "exile all cards from their graveyard":
/// every such card or permanent, chosen by nobody. "Their" is the payer's.
fn takes_all(cost: &ast::Cost) -> Result<Option<Things>, Failure> {
    let (act, filter) = match cost {
        ast::Cost::Discard(discard) if discard.random.is_none() => {
            let hand = match &*discard.what {
                ast::CostDiscardWhat::Hand => true,
                ast::CostDiscardWhat::ObjectRef(what) => matches!(&**what,
                    ast::ObjectRef::ZoneCards(cards)
                        if matches!(cards.zone, ast::ObjectRefZoneCardsZone::Hand)
                            && matches!(*cards.owner, ast::PlayerRef::You(_) | ast::PlayerRef::They(_))),
            };
            if !hand {
                return Ok(None);
            }
            (Discard, Pred::default())
        }
        ast::Cost::Exile(exile) if exile.from.is_none() => {
            let ast::ObjectRef::All(all) = &*exile.what else {
                return Ok(None);
            };
            let mut filter = (*all.filter).clone();
            let graveyard = (filter.zone.take()).is_some_and(|zone| {
                let theirs = ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner::Their;
                your_graveyard(&zone)
                    || zone.zone == ast::Zone::Graveyard
                        && zone.position.is_none()
                        && zone.depth.is_none()
                        && zone.owner.as_deref() == Some(&theirs)
            });
            if !graveyard {
                return Ok(None);
            }
            let cards = crate::operands::lower_card_filter(&filter)?;
            let things = Things::new(Exile, cards, 1).from(CostCardZone::Graveyard);
            return Ok(Some(things.number(CostN::All)));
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
    Ok(Some(Things::new(act, filter, 1).number(CostN::All)))
}

/// CR 602.2b, 701.26a: "Tap any number of other untapped creatures you
/// control with total power N or greater". Any other wording keeps the gap.
fn crewed(what: &ast::ObjectRef) -> Option<Things> {
    let (mut candidates, minimum) = total_power(what)?;
    let untapped = strings(&candidates.status) == ["untapped"];
    candidates.status = None;
    let others = matches!(
        candidates.other_than.take().as_deref(),
        Some(ast::ObjectFilterOtherThan::ObjectRef(object))
            if matches!(**object, ast::ObjectRef::This(_))
    );
    let yours = candidates.control.take() == Some(ast::ObjectFilterControl::You);
    let filter = crate::operands::lower_cost_permanent_filter(&candidates).ok()?;
    (untapped && others && yours && filter == Pred::creatures()).then(|| Things::crewed_by(minimum))
}

/// "Any number of [creatures] with total power N or greater".
fn total_power(what: &ast::ObjectRef) -> Option<(ast::ObjectFilter, u32)> {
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
    {
        return None;
    }
    let minimum = fixed_count(&sum.comparison.value).filter(|minimum| *minimum > 0)?;
    Some(((**filter).clone(), minimum))
}
