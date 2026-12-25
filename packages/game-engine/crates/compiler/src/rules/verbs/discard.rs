//! "Discard" (CR 701.9, 101.4, 608.2b-d).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;

pub(super) fn lower(
    cx: &mut StepCx<'_>,
    discard: &ast::EffectDiscard,
) -> Result<Instruction, Failure> {
    let ast::EffectDiscard {
        optional,
        decided_by,
        starting_with,
        for_each,
        for_each_beyond,
        for_each_vote,
        duration,
        who,
        what,
        random,
    } = discard;
    if starting_with.is_some()
        || for_each_beyond.is_some()
        || for_each_vote.is_some()
        || duration.is_some()
        || optional.is_some()
        || decided_by.is_some()
        || *random == Some(false)
    {
        return Err(step("discard", "qualified"));
    }
    let player = pilot_player(cx, who)?;
    // CR 701.9a-b: "that player discards that card": the cards a choice
    // of this block named, discarded by the player whose hand they are in.
    if let ast::CostDiscardWhat::ObjectRef(object) = what.as_ref()
        && let Some(shown) = referent::inspection(object)
    {
        if random.is_some() || for_each.is_some() {
            return Err(step("discard", "card_selection"));
        }
        if player != shown.owner {
            return Err(step("discard", "named_card_owner"));
        }
        return Ok(cx.act(Verb::Discard {
            player,
            amount: None,
            up_to: false,
            random: false,
            what: Some(shown.set()),
        }));
    }
    // CR 701.20a: "discards each nonland card revealed this way".
    if let ast::CostDiscardWhat::ObjectRef(object) = what.as_ref()
        && random.is_none()
        && for_each.is_none()
        && let Some(every) = selection::every(cx, object)?
        && every.pool.owner == player
    {
        return Ok(cx.act(Verb::Discard {
            player,
            amount: None,
            up_to: false,
            random: false,
            what: Some(every.set),
        }));
    }
    let random = *random == Some(true);
    let mut up_to = false;
    let amount = match what.as_ref() {
        ast::CostDiscardWhat::Hand => None,
        ast::CostDiscardWhat::ObjectRef(object) => match object.as_ref() {
            ast::ObjectRef::Filter(cards)
                if hand_card(cx, who, &player, object, &cards.filter)?
                    && cards.group_constraints.is_none()
                    && cards.random.is_none() =>
            {
                let any = counters::any_number(&cards.count) && for_each.is_none();
                up_to = any || cards.up_to.is_some();
                if up_to && random {
                    return Err(step("discard", "card_selection"));
                }
                match for_each {
                    _ if any => None,
                    Some(filter) => {
                        Some(pilot_each_filter(cx, filter, &cards.count, Some(&player))?)
                    }
                    None => Some(cx.number(&cards.count)?),
                }
            }
            // CR 701.9b: "reveals their hand and discards all nonland cards",
            // among the cards shown.
            ast::ObjectRef::All(cards)
                if cards.filter.cls == Some(ast::ObjectFilterCls::Card)
                    && cards.filter.zone.is_none()
                    && !random
                    && for_each.is_none() =>
            {
                let var = crate::references::shown_hand(&player)
                    .ok_or_else(|| step("discard", "whole_hand_filter"))?;
                let what = Some(SetExpr::shown(
                    var,
                    crate::operands::lower_card_filter(&cards.filter)?,
                ));
                return Ok(cx.act(Verb::Discard {
                    player,
                    amount: None,
                    up_to: false,
                    random: false,
                    what,
                }));
            }
            ast::ObjectRef::All(cards) => {
                let filter = &cards.filter;
                if filter.cls != Some(ast::ObjectFilterCls::Card)
                    || present_fields(filter) != ["cls", "zone"]
                {
                    return Err(step("discard", "whole_hand_filter"));
                }
                let Some(ast::ZoneRef {
                    zone: ast::Zone::Hand,
                    owner: Some(_),
                    position: None,
                    depth: None,
                }) = filter.zone.as_deref()
                else {
                    return Err(step("discard", "whole_hand_filter"));
                };
                if !referent::mover_matches(cx, who, &player, object)? {
                    return Err(step("discard", "whole_hand_filter"));
                }
                None
            }
            // CR 701.9a-b: "discard a land card": its player, or chance, picks
            // it among those of their hand. CR 121.1, 608.2c-d: "discard one
            // of them", among the cards an earlier step put there.
            _ if for_each.is_none() && !player.is_group() => {
                let refused = || step("discard", "card_selection");
                let (chooser, domain) = match object.as_ref() {
                    ast::ObjectRef::Filter(cards)
                        if cards.filter.zone.is_none() && cards.filter.from_among.is_none() =>
                    {
                        moving::from_hand(cx, player.clone(), cards, random)?.ok_or_else(refused)?
                    }
                    ast::ObjectRef::FromPool(pick)
                        if pick.group_constraints.is_none() && pick.random.is_none() && !random =>
                    {
                        let set = named::live(cx, &pick.pool)?.ok_or_else(refused)?;
                        let count = (&*pick.count, pick.up_to.is_some());
                        (
                            kir::ChoiceBy::decision(player.clone()),
                            choose_object::selected(set, Some(count), None)?,
                        )
                    }
                    _ => return Err(refused()),
                };
                let var = cx.vars.bind().hold();
                return Ok(Instruction::Kernel {
                    node: moving::choice(var, chooser, domain, |what| {
                        kir::Node::Do(Verb::Discard {
                            player,
                            amount: None,
                            up_to: false,
                            random: false,
                            what: Some(what),
                        })
                    }),
                    source_block: cx.source_block,
                });
            }
            _ => return Err(step("discard", "card_selection")),
        },
    };
    if amount.is_none() && !up_to && (random || for_each.is_some()) {
        return Err(step("discard", "whole_hand_qualified"));
    }
    Ok(cx.act(Verb::Discard {
        player,
        amount,
        up_to,
        random,
        what: None,
    }))
}

/// CR 701.9a: whether `filter`, of `object`, says no more than a card of the
/// hand of `who`. "Another card" is any of those left after a discard.
fn hand_card(
    cx: &mut StepCx<'_>,
    who: &ast::PlayerRef,
    player: &PlayerExpr,
    object: &ast::ObjectRef,
    filter: &ast::ObjectFilter,
) -> Result<bool, Failure> {
    let mut plain = filter.clone();
    if plain.other.is_some()
        && matches!(cx.program.instructions.last().and_then(Instruction::verb),
            Some(Verb::Discard { player: before, .. }) if before == player)
        && references::other(filter).is_none_or(|one| one.past().is_some())
    {
        plain.other = None;
    }
    if let Some(zone) = plain.zone.take()
        && (zone.zone != ast::Zone::Hand || !referent::mover_matches(cx, who, player, object)?)
    {
        return Ok(false);
    }
    Ok(card_result::bare_card_filter(&plain))
}
