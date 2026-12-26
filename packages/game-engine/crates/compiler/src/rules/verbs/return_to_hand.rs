//! "Return to its owner's hand" (CR 400.3, 400.7).
use super::*;

/// Every member of an "all"/"each" set, or one announced permanent or
/// creature, to its owner's hand; or cards from a player's own graveyard.
pub(super) fn lower(
    cx: &mut StepCx<'_>,
    movement: &ast::EffectReturnToHand,
) -> Result<Instruction, Failure> {
    let ast::EffectReturnToHand {
        optional: _,
        decided_by: _,
        starting_with,
        for_each,
        for_each_beyond,
        for_each_vote,
        duration,
        what,
        to,
        from,
        who,
    } = movement;
    if starting_with.is_some()
        || for_each.is_some()
        || for_each_beyond.is_some()
        || for_each_vote.is_some()
        || duration.is_some()
    {
        return Err(step("return-to-hand", "qualified"));
    }
    if let Some(who) = who {
        if from.is_some() || to.as_str() == "your" {
            return Err(step("return-to-hand", "mover"));
        }
        let player = cx.doer(who)?;
        // CR 400.3, 608.2f: each player returns all matching cards
        // simultaneously. No member makes a selection.
        if let ast::ObjectRef::All(all) = what.as_ref()
            && referent::each_graveyard(who, what)
        {
            let what = cx.set(&all.filter, Some(&player))?;
            return Ok(cx.act(Verb::Move {
                what,
                to: Destination::OwnerHand,
            }));
        }
        return moving::own_pick(cx, who, what, Destination::OwnerHand)?
            .ok_or_else(|| step("return-to-hand", "mover_selection"));
    }
    let to = to.as_str();
    // CR 400.3: "their" is the owner of the named graveyard.
    // "Your" from exile needs an independent ownership restriction.
    if from.is_none()
        && let ast::ObjectRef::Target(t) = what.as_ref()
        && let Some(zone) = printed_target_zone(what)
        && (to == "their"
            && zone.zone == ast::Zone::Graveyard
            && matches!(
                zone.owner.as_deref(),
                Some(ast::ZoneRefOwner::AnOpponent | ast::ZoneRefOwner::PlayerRef(_))
            )
            || to == "your"
                && zone.zone == ast::Zone::Exile
                && t.filter.own == Some(ast::ObjectFilterOwn::You))
    {
        let slot = card_slot(cx, what, Cards::Public, true, None)?;
        return Ok(cx.act(Verb::Move {
            what: announced_set(cx, slot),
            to: Destination::OwnerHand,
        }));
    }
    if to == "owner"
        && from.is_none()
        && let Some(moved) = selection::earlier_cards(cx, what, |_, _| Ok(Destination::OwnerHand))?
    {
        return Ok(moved);
    }
    if to == "your"
        && from.is_none()
        && let Some(moved) = selection::earlier_cards(cx, what, |_, owner| {
            ((owner.is_some_and(PlayerExpr::is_you)).then_some(Destination::OwnerHand))
                .ok_or_else(|| step("return-to-hand", "earlier_cards"))
        })?
    {
        return Ok(moved);
    }
    if let Some(from) = from {
        if to != "your" {
            return Err(step("return-to-hand", "from"));
        }
        return super::move_zone::own_zone_card(
            cx,
            what,
            from,
            Destination::OwnerHand,
            "return-to-hand",
        );
    }
    if to == "your" {
        let what = what.as_ref();
        // CR 400.3: a card put into a hand goes to its owner's hand.
        if let Some(object) = referent::successor(cx, what)? {
            return Ok(cx.act(Verb::Move {
                what: SetExpr::One { object },
                to: Destination::OwnerHand,
            }));
        }
        if let Some(set) = cards_elsewhere(cx, what)? {
            if !matches!(&set, SetExpr::Matching { zone: kir::ZoneExpr::Graveyard { of }, .. } if of.is_you())
            {
                return Err(operand("set", "graveyard_return_owner"));
            }
            return Ok(cx.act(Verb::Move {
                what: set,
                to: Destination::OwnerHand,
            }));
        }
        if let Some(choice) = move_zone::chosen(cx, what, Destination::OwnerHand)? {
            return Ok(choice);
        }
        // CR 608.2c: a card a choice took from your graveyard.
        if let Some((what, _)) = crate::operands::chosen_cards_of(what) {
            return Ok(cx.act(Verb::Move {
                what,
                to: Destination::OwnerHand,
            }));
        }
        // CR 400.3: from the battlefield, the hand is its owner's too.
        if let Some(what) = named::live(cx, what)? {
            return Ok(cx.act(Verb::Move {
                what,
                to: Destination::OwnerHand,
            }));
        }
        let slot = match what {
            // CR 108.3, 400.3: a permanent you own.
            ast::ObjectRef::Target(target)
                if printed_target_zone(what).is_none()
                    && (target.filter.zone.is_some()
                        || target.filter.own == Some(ast::ObjectFilterOwn::You)) =>
            {
                printed_target(cx, what, TargetRequirement::Permanent)?
            }
            _ => card_slot(cx, what, Cards::YourGraveyard, false, None)?,
        };
        return Ok(Instruction::move_target(
            slot,
            Destination::OwnerHand,
            cx.source_block,
        ));
    }
    if to != "owner" {
        return Err(step("return-to-hand", "destination"));
    }
    let what = what.as_ref();
    // CR 607.2a, 400.3: the cards linked to the source.
    if let Some(cards) = crate::compose::links::cards(what) {
        let what = named::linked(cx, cards)?;
        return Ok(cx.act(Verb::Move {
            what,
            to: Destination::OwnerHand,
        }));
    }
    if is_set(what) {
        let what = referent::board_set(cx, what)?;
        return Ok(cx.act(Verb::Move {
            what,
            to: Destination::OwnerHand,
        }));
    }
    let to = Destination::OwnerHand;
    let what = moving::which(cx, what, TargetRequirement::Permanent)?;
    Ok(cx.act(Verb::Move { what, to }))
}
