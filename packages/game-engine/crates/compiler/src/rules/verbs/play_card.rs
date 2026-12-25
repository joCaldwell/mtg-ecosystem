//! CR 608.2g, 118.9, 107.3b: "you may cast [cards]", for their own costs or
//! "without paying their mana costs", while the instruction resolves. The
//! controller chooses one card at a time from a set read once; each cast
//! follows 601.2a-i, X is 0 in a free one, and the resolution then continues.
//! Supported sets: your hand or graveyard, an announced target in a printed
//! player's graveyard, the cards an earlier local step exiled or inspected
//! in a library or a hand, and the source's linked exile. A printed quality
//! is the cast spell's, not the card's (CR 601.3e). "Play" also offers lands
//! (CR 305.2a). Untargeted cards in other owners' graveyards, other holders,
//! other costs, timing and cost riders reject by name; a condition is peeled
//! as an "if" sentence.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;

/// CR 118.9, 608.2g: an optional play by you without riders, and what it
/// pays: nothing, or the card's own costs.
pub(super) fn offered(
    effect: &ast::EffectPlayCard,
) -> Result<(&ast::CardPlayInstruction, Option<kir::PlayPrice>), Failure> {
    let ast::EffectPlayCard {
        optional,
        decided_by,
        starting_with,
        for_each,
        for_each_beyond,
        for_each_vote,
        duration,
        instruction,
    } = effect;
    for (field, present) in [
        ("decided_by", decided_by.is_some()),
        ("starting_with", starting_with.is_some()),
        ("for_each", for_each.is_some()),
        ("for_each_beyond", for_each_beyond.is_some()),
        ("for_each_vote", for_each_vote.is_some()),
        ("duration", duration.is_some()),
        // CR 608.2g: a mandatory cast still needs "if able" handling; "cast
        // any number" may cast none.
        (
            "mandatory",
            optional.is_none()
                && !matches!(&*instruction.what, ast::ObjectRef::Filter(chosen)
                    if matches!(chosen_count(chosen), Ok(true))),
        ),
    ] {
        if present {
            return Err(operand("play_card", field));
        }
    }
    let ast::CardPlayInstruction {
        who,
        action: _,
        what: _,
        from: _,
        from_among: _,
        alternative_cost,
        optional_alternative_cost,
        required_if_able,
        additional_costs,
        spell_abilities,
        timing,
        using_keyword,
        as_adventure,
        occurrence,
        condition,
        use_limit,
        mana_payment,
        riders,
    } = &**instruction;
    for (field, present) in [
        (
            "optional_alternative_cost",
            optional_alternative_cost.is_some(),
        ),
        ("required_if_able", required_if_able.is_some()),
        ("additional_costs", additional_costs.is_some()),
        ("spell_abilities", spell_abilities.is_some()),
        ("timing", timing.is_some()),
        ("using_keyword", using_keyword.is_some()),
        ("as_adventure", as_adventure.is_some()),
        ("occurrence", occurrence.is_some()),
        ("condition", condition.is_some()),
        ("use_limit", use_limit.is_some()),
        ("mana_payment", mana_payment.is_some()),
        ("riders", riders.is_some()),
    ] {
        if present {
            return Err(operand("play_card", field));
        }
    }
    let ast::PlayerRef::You(_) = **who else {
        return Err(operand("play_card_holder", variant(&**who)));
    };
    // CR 118.9: no alternative but "without paying its mana cost".
    let cost = match alternative_cost.as_deref() {
        Some(ast::CardPlayInstructionAlternativeCost::WithoutManaCost(_)) => {
            Some(kir::PlayPrice::free())
        }
        Some(other) => return Err(operand("play_card_cost", variant(other))),
        None => None,
    };
    Ok((instruction, cost))
}

/// CR 113.6m, 201.5: "this card from your graveyard", the ability's source.
pub(crate) fn casts_own_graveyard_card(effect: &ast::EffectPlayCard) -> bool {
    use ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner::Your;
    let instruction = &effect.instruction;
    crate::references::names_source(&instruction.what)
        && instruction.from_among.is_none()
        && (instruction.from.as_deref().map(plain_zone)).is_some_and(|zone| {
            zone.is_ok_and(|zone| {
                zone.zone == ast::Zone::Graveyard && zone.owner.as_deref() == Some(&Your)
            })
        })
}

pub(super) fn lower(
    cx: &mut StepCx<'_>,
    effect: &ast::EffectPlayCard,
) -> Result<Instruction, Failure> {
    let (instruction, cost) = offered(effect)?;
    let (what, from, from_among) = (
        &instruction.what,
        &instruction.from,
        &instruction.from_among,
    );
    // CR 305.2a: "play" also offers a land, played during the resolution.
    let action = match instruction.action {
        ast::CardPlayInstructionAction::Cast => kir::PlayAction::Cast,
        ast::CardPlayInstructionAction::Play => kir::PlayAction::Play,
    };
    let any = kir::Pred::default;
    let (what, spell, any_number) = match (&**what, from.as_deref(), from_among.as_deref()) {
        // "a spell ... from your hand/graveyard"
        (ast::ObjectRef::Filter(chosen), Some(from), None) => {
            let any_number = chosen_count(chosen)?;
            let zone = own_zone(cx, from)?;
            let spell = quality(cx, &chosen.filter)?;
            (
                SetExpr::Matching {
                    zone,
                    filter: any(),
                },
                spell,
                any_number,
            )
        }
        (ast::ObjectRef::This(_), Some(_), None) if casts_own_graveyard_card(effect) => {
            let object = Ref::Source;
            (SetExpr::One { object }, any(), false)
        }
        // "spells from among them/those cards" after an earlier exile or
        // inspection.
        (ast::ObjectRef::Filter(chosen), None, Some(among)) => {
            let any_number = chosen_count(chosen)?;
            let spell = quality(cx, &chosen.filter)?;
            (among_cards(cx, among)?, spell, any_number)
        }
        // CR 608.2g: "you may cast each [spell] from among them" lets you
        // cast any of them, one at a time.
        (ast::ObjectRef::Each(each), None, Some(among)) => {
            let spell = quality(cx, &each.filter)?;
            (among_cards(cx, among)?, spell, true)
        }
        // CR 607.2a: "[any number of] [filter] cards exiled with this".
        (ast::ObjectRef::Filter(chosen), None, None)
            if let Some(cards) = crate::compose::linked_exile::matching(&chosen.filter) =>
        {
            let any_number = chosen_count(chosen)?;
            (named::linked(cx, cards)?, any(), any_number)
        }
        // CR 608.2c: "it", the one card the step just before exiled.
        (it @ ast::ObjectRef::It(_), None, None) => (exiled_cards(cx, it)?, any(), false),
        // "target [card] from [a player's] graveyard"
        (target @ ast::ObjectRef::Target(chosen), Some(from), None) => {
            // CR 601.2c, 115.6: a per-player pick's "up to one" is the
            // announcement's; no other cast target is optional.
            let up_to = chosen.up_to.filter(|_| cx.pick_player.is_none());
            if count(&chosen.count, up_to)? {
                return Err(operand("play_card_subject", "target_count"));
            }
            let zone = plain_zone(from)?;
            if zone.zone != ast::Zone::Graveyard || chosen.filter.zone.is_some() {
                return Err(operand("play_card_subject", "target_zone"));
            }
            // The account answers for the printed zone, not for its copy.
            let owner = crate::references::possessive(zone.owner.as_deref())
                .map(|owner| referent::answer(cx, &owner))
                .transpose()?;
            // CR 601.2c: the printed "from [a player's] graveyard"
            // restricts the target itself.
            let mut printed = target.clone();
            let ast::ObjectRef::Target(card) = &mut printed else {
                unreachable!("matched a target");
            };
            card.filter.zone = Some(Box::new(ast::ZoneRef {
                zone: zone.zone,
                position: None,
                depth: None,
                owner: zone.owner.clone(),
            }));
            let slot = owned_graveyard_target(cx, &printed, false, owner)?;
            (
                SetExpr::One {
                    object: Ref::Target { slot, member: None },
                },
                any(),
                false,
            )
        }
        // CR 607.2a: "the exiled card" a linked ability reads.
        (exiled, None, None) if crate::compose::linked_exile::read(exiled) => {
            if !matches!(exiled, ast::ObjectRef::Related(related)
                if related.number == ast::ObjectRefCopyResultNumber::Singular)
            {
                return Err(operand("play_card_subject", "linked_exile_cards"));
            }
            (SetExpr::linked(any()), any(), false)
        }
        // CR 707.12a: "the copy" / "the copies" an earlier step made.
        (copies @ ast::ObjectRef::CopyResult(mention), None, None) => {
            let Some(set) = named::live(cx, copies)? else {
                return Err(operand("play_card_subject", "copy_result"));
            };
            (
                set,
                any(),
                mention.number == ast::ObjectRefCopyResultNumber::Plural,
            )
        }
        (other, _, _) => return Err(operand("play_card_subject", variant(other))),
    };
    Ok(cx.act(Verb::Play {
        what,
        action,
        spell,
        cost,
        any_number,
        graveyard_exile: false,
    }))
}

/// CR 608.2c: the cards "from among them" names: the ones an earlier step
/// looked at or revealed, or the live ones the step just before exiled.
fn among_cards(cx: &mut StepCx<'_>, among: &ast::ObjectRef) -> Result<SetExpr, Failure> {
    match selection::cast_pool(among)? {
        Some(pool) => Ok(pool),
        None => exiled_cards(cx, among),
    }
}

fn exiled_cards(cx: &mut StepCx<'_>, exiled: &ast::ObjectRef) -> Result<SetExpr, Failure> {
    match named::live(cx, exiled)? {
        Some(
            set @ (SetExpr::Past {
                of: kir::Past::Linked { .. },
                ..
            }
            | SetExpr::Past {
                reached: Some(kir::ZoneExpr::Exile),
                ..
            }),
        ) => Ok(set),
        Some(_) => Err(operand("play_card_subject", "result_zone")),
        None => Err(operand("play_card_subject", variant(exiled))),
    }
}

/// One card (`false`) or any number of them (`true`).
fn chosen_count(chosen: &ast::ObjectRefFilter) -> Result<bool, Failure> {
    if chosen.group_constraints.is_some() || chosen.random.is_some() {
        return Err(operand("play_card_count", "constrained"));
    }
    count(&chosen.count, chosen.up_to)
}

fn count(count: &ast::Amount, up_to: Option<bool>) -> Result<bool, Failure> {
    if up_to == Some(true) {
        return Err(operand("play_card_count", "up_to"));
    }
    match count {
        ast::Amount::Fixed(n) if n.value == 1 => Ok(false),
        ast::Amount::Chosen(n) if n.minimum == 0 && n.maximum.is_none() => Ok(true),
        other => Err(operand("play_card_count", variant(other))),
    }
}

/// The one whole zone a card is printed as played from.
fn plain_zone(
    from: &ast::CardPlayInstructionFrom,
) -> Result<&ast::CardPlayInstructionFromZoneRef, Failure> {
    let ast::CardPlayInstructionFrom::ZoneRef(zone) = from else {
        return Err(operand("play_card_from", "any_of"));
    };
    if zone.position.is_some() || zone.depth.is_some() {
        return Err(operand("play_card_from", "position"));
    }
    Ok(zone)
}

/// CR 108.3, 400.3: only your own hand or graveyard; the resolution offers
/// cards there only to their owner.
fn own_zone(
    cx: &StepCx<'_>,
    from: &ast::CardPlayInstructionFrom,
) -> Result<kir::ZoneExpr, Failure> {
    use ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner as Owner;
    let zone = plain_zone(from)?;
    let Some(Owner::Your) = zone.owner.as_deref() else {
        return Err(operand("play_card_from", "owner"));
    };
    let of = PlayerExpr::you(cx.context);
    match zone.zone {
        ast::Zone::Hand => Ok(kir::ZoneExpr::Hand { of }),
        ast::Zone::Graveyard => Ok(kir::ZoneExpr::Graveyard { of }),
        other => Err(operand("play_card_from", variant(&other))),
    }
}

/// CR 601.1a, 601.3e: the quality of the spell a card would be cast as;
/// lands are never offered because they have no spell.
fn quality(cx: &mut StepCx<'_>, filter: &ast::ObjectFilter) -> Result<kir::Pred, Failure> {
    let card = crate::references::copied(filter, as_card(filter));
    selection::picked_filter(cx, &card)
}

/// `filter` asking a card, in every alternative, what it asks a spell.
fn as_card(filter: &ast::ObjectFilter) -> ast::ObjectFilter {
    let mut card = filter.clone();
    if card.cls == Some(ast::ObjectFilterCls::Spell) {
        card.cls = Some(ast::ObjectFilterCls::Card);
    }
    for parts in [&mut card.any_of, &mut card.all_of].into_iter().flatten() {
        *parts = parts.iter().map(as_card).collect();
    }
    card
}

/// "That spell", or "a spell cast this way": what the casts just before made.
pub(super) fn names_cast_spell(what: &ast::ObjectRef) -> bool {
    let spell = |filter: &ast::ObjectFilter, fields: &[&str]| {
        filter.cls == Some(ast::ObjectFilterCls::Spell)
            && crate::operands::present_fields(filter) == fields
    };
    match what {
        ast::ObjectRef::That(that) => that.plural.is_none() && spell(&that.filter, &["cls"]),
        ast::ObjectRef::Filter(one) => {
            crate::operands::fixed_count(&one.count) == Some(1)
                && one.up_to.is_none()
                && one.group_constraints.is_none()
                && one.random.is_none()
                && spell(&one.filter, &["cls", "relation"])
                && matches!(one.filter.relation.as_deref(),
                    Some(ast::ObjectRelation::EventResult(result))
                        if result.period.is_none()
                            && result.who.is_none()
                            && result.event == ast::ObjectRelationEventResultEvent::Cast
                            && result.scope == ast::ObjectRelationEventResultScope::ThisWay)
        }
        _ => false,
    }
}

/// The replacement sentence folds into the immediately preceding cast:
/// each spell cast this way is exiled instead of going to a graveyard.
pub(super) fn lower_graveyard_exile(cx: &mut StepCx<'_>) -> Result<Instruction, Failure> {
    let previous = cx
        .program
        .instructions
        .get(cx.floor.instructions..)
        .and_then(<[Instruction]>::last)
        .and_then(Instruction::verb);
    if !matches!(previous, Some(Verb::Play { .. })) {
        return Err(step("create-replacement", "replacement"));
    }
    let Instruction::Kernel { node, .. } = cx.program.instructions.pop().expect("checked cast");
    let kir::Node::Do(Verb::Play {
        what,
        action,
        spell,
        cost,
        any_number,
        graveyard_exile: false,
    }) = node
    else {
        return Err(operand("play_card", "graveyard_exile_twice"));
    };
    Ok(cx.act(Verb::Play {
        what,
        action,
        spell,
        cost,
        any_number,
        graveyard_exile: true,
    }))
}
