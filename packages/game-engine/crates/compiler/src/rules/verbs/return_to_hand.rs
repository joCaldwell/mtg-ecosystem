//! "Return to its owner's hand" (CR 400.3, 400.7).
use super::*;

/// Every member of an "all"/"each" set, or one announced permanent or
/// creature, to its owner's hand; or cards from a player's own graveyard.
pub(super) fn lower(
    cx: &mut StepCx<'_>,
    movement: &ast::EffectReturnToHand,
) -> Result<Instruction, Failure> {
    let ast::EffectReturnToHand {
        optional,
        decided_by,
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
    if decided_by.is_some() {
        return Err(step("return-to-hand", "mover"));
    }
    if let Some(who) = who {
        if optional.is_some() || from.is_some() || to.as_str() != "their" {
            return Err(step("return-to-hand", "mover"));
        }
        let player = pilot_player(cx, who)?;
        // CR 400.3, 608.2f: each player returns all matching cards
        // simultaneously. No member makes a selection.
        if let ast::ObjectRef::All(all) = what.as_ref()
            && referent::each_graveyard(who, what)
        {
            let what = graveyard_filter(cx, &all.filter, Some(player))?
                .ok_or_else(|| step("return-to-hand", "mover_zone"))?;
            return Ok(cx.act(Verb::Move {
                what,
                to: Destination::OwnerHand,
            }));
        }
        if !referent::mover_matches(cx, who, &player, what)? {
            return Err(step("return-to-hand", "mover"));
        }
        return move_zone::chosen(cx, what, Destination::OwnerHand, Some(player))?
            .ok_or_else(|| step("return-to-hand", "mover_selection"));
    }
    let optional = optional.is_some().then_some(true);
    let to = to.as_str();
    if to == "your"
        && from.is_none()
        && let Some(Instruction::Kernel { node, source_block }) =
            selection::earlier_cards(cx, what, |_, yours| {
                (yours.then_some(Destination::OwnerHand))
                    .ok_or_else(|| step("return-to-hand", "earlier_cards"))
            })?
    {
        let node = match optional {
            Some(_) => {
                crate::compose::control::optional(PlayerExpr::you(cx.context), Box::new(node))?
            }
            None => node,
        };
        return Ok(Instruction::Kernel { node, source_block });
    }
    if let Some(from) = from {
        if to != "your" {
            return Err(step("return-to-hand", "from"));
        }
        return super::move_zone::own_zone_card(
            cx,
            what,
            from,
            optional.is_some(),
            Destination::OwnerHand,
            "return-to-hand",
        );
    }
    if to == "your" {
        let what = what.as_ref();
        // CR 400.3: a card put into a hand goes to its owner's hand.
        if let Some(object) = referent::successor(cx, what, &Destination::OwnerHand)? {
            if optional.is_some() {
                return Err(step("return-to-hand", "optional"));
            }
            return Ok(cx.act(Verb::Move {
                what: SetExpr::One { object },
                to: Destination::OwnerHand,
            }));
        }
        if let Some(set) = graveyard_set(cx, what)? {
            if optional.is_some()
                || !matches!(&set, SetExpr::Matching { zone: kir::ZoneExpr::Graveyard { of }, .. } if of.is_you())
            {
                return Err(operand("set", "graveyard_return_owner"));
            }
            return Ok(cx.act(Verb::Move {
                what: set,
                to: Destination::OwnerHand,
            }));
        }
        if let Some(choice) = move_zone::chosen(cx, what, Destination::OwnerHand, None)? {
            return match (optional, choice) {
                (None, choice) => Ok(choice),
                (
                    Some(true),
                    Instruction::Kernel {
                        node: kir::Node::Do(Verb::Search { player, mut search }),
                        source_block,
                    },
                ) => {
                    search.optional = true;
                    Ok(Instruction::act(
                        Verb::Search { player, search },
                        source_block,
                    ))
                }
                _ => Err(step("return-to-hand", "optional")),
            };
        }
        // CR 400.3: from the battlefield, the hand is its owner's too.
        if optional.is_none()
            && let Some(what) = referent::pronoun(cx, what)?
        {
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
            _ => graveyard_target(cx, what, true)?,
        };
        let movement = Instruction::move_target(slot, Destination::OwnerHand, cx.source_block);
        return match optional {
            None => Ok(movement),
            // CR 603.5, 603.3d: announce the target when the ability is
            // stacked, then offer the controller the choice at resolution.
            Some(true) => {
                let Instruction::Kernel { node, source_block } = movement;
                Ok(Instruction::Kernel {
                    node: kir::Node::Optional {
                        chooser: PlayerExpr::you(cx.context),
                        up_to: false,
                        node: Box::new(node),
                    },
                    source_block,
                })
            }
            Some(false) => Err(step("return-to-hand", "optional")),
        };
    }
    if optional.is_some() {
        return Err(step("return-to-hand", "optional"));
    }
    if to != "owner" {
        return Err(step("return-to-hand", "destination"));
    }
    let what = what.as_ref();
    // CR 607.2a, 400.3: the cards linked to the source.
    if let Some(cards) = crate::compose::linked_exile::cards(what) {
        let what = named::linked(cx, cards)?;
        return Ok(cx.act(Verb::Move {
            what,
            to: Destination::OwnerHand,
        }));
    }
    if is_set(what) {
        let what = match graveyard_set(cx, what)? {
            Some(set) => set,
            None => referent::board_set(cx, what)?,
        };
        return Ok(cx.act(Verb::Move {
            what,
            to: Destination::OwnerHand,
        }));
    }
    if let Some(object) = referent::successor(cx, what, &Destination::OwnerHand)? {
        return Ok(cx.act(Verb::Move {
            what: SetExpr::One { object },
            to: Destination::OwnerHand,
        }));
    }
    // CR 700.7: the account binds "this <noun>" to the source; a source that
    // left through its trigger is the event object, read above.
    if crate::references::names_source(what) && cx.context != Context::Spell {
        return Ok(cx.act(Verb::Move {
            what: SetExpr::source(),
            to: Destination::OwnerHand,
        }));
    }
    if let Some(object) = attached_host(cx, what, TargetRequirement::Permanent)? {
        return Ok(cx.act(Verb::Move {
            what: SetExpr::One { object },
            to: Destination::OwnerHand,
        }));
    }
    if let Some(what) = referent::pronoun(cx, what)? {
        return Ok(cx.act(Verb::Move {
            what,
            to: Destination::OwnerHand,
        }));
    }
    let what = zoned_target(cx, what, TargetRequirement::Object)?;
    Ok(cx.act(Verb::Move {
        what,
        to: Destination::OwnerHand,
    }))
}
