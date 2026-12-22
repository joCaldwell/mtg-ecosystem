//! CR 608.2g, 118.9, 107.3b: "you may cast [cards] without paying their
//! mana costs" while the instruction resolves. The controller chooses one
//! card at a time from a set read once; each cast follows 601.2a-i, its X
//! is 0, and the resolution then continues.
//! Supported sets: your hand or graveyard, an announced target in a printed
//! player's graveyard, the cards an earlier local step exiled or inspected
//! in a library or a hand, and the source's linked exile. A printed quality
//! is the cast spell's, not the card's (CR 601.3e). "Play" also offers lands
//! (CR 305.2a). Untargeted cards in other owners' graveyards, other holders,
//! paid costs, timing and cost riders reject by name; a condition is peeled
//! as an "if" sentence.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;

/// CR 118.9, 608.2g: an optional play by you, free and without riders.
pub(super) fn free(effect: &ast::EffectPlayCard) -> Result<&ast::CardPlayInstruction, Failure> {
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
        // CR 608.2g: a mandatory cast still needs "if able" handling.
        ("mandatory", optional.is_none()),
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
    // CR 118.9: only the "without paying its mana cost" alternative.
    match alternative_cost.as_deref() {
        Some(ast::CardPlayInstructionAlternativeCost::WithoutManaCost(_)) => {}
        Some(other) => return Err(operand("play_card_cost", variant(other))),
        None => return Err(operand("play_card_cost", "mana_cost")),
    }
    Ok(instruction)
}

pub(super) fn lower(
    cx: &mut StepCx<'_>,
    effect: &ast::EffectPlayCard,
) -> Result<Instruction, Failure> {
    let instruction = free(effect)?;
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
                    object: Ref::Target { slot },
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
            (SetExpr::LinkedExile { filter: any() }, any(), false)
        }
        // CR 707.12a: "the copy" / "the copies" an earlier step made.
        (copies @ ast::ObjectRef::CopyResult(mention), None, None) => {
            let Some(set) = card_result::copy_result(cx, copies) else {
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
        cost: kir::PlayCost::Free,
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
    match card_result::step_result(cx, exiled)? {
        Some((
            set @ SetExpr::LiveResult {
                zone: kir::ResultZone::Exile,
                ..
            },
            _,
        )) => Ok(set),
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
fn quality(cx: &StepCx<'_>, filter: &ast::ObjectFilter) -> Result<kir::Pred, Failure> {
    let mut card = filter.clone();
    if card.cls == Some(ast::ObjectFilterCls::Spell) {
        card.cls = Some(ast::ObjectFilterCls::Card);
    }
    selection::picked_filter(cx, &card)
}

/// The subjects proved for an exile-on-move replacement (CR 614.1a).
pub(crate) enum MoveExile<'a> {
    CastSpell,
    BattlefieldTarget(&'a ast::ObjectRef),
    Matching(&'a ast::ObjectFilter),
    DealtThisWay(&'a ast::ObjectFilter),
}

pub(crate) fn move_exile(
    effect: &ast::EffectCreateReplacement,
) -> Result<MoveExile<'_>, &'static str> {
    use ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner as Owner;
    let ast::EffectCreateReplacement {
        optional,
        decided_by,
        starting_with,
        for_each,
        for_each_beyond,
        for_each_vote,
        duration,
        replacement,
    } = effect;
    if optional.is_some()
        || decided_by.is_some()
        || starting_with.is_some()
        || for_each.is_some()
        || for_each_beyond.is_some()
        || for_each_vote.is_some()
    {
        return Err("replacement");
    }
    let ast::ReplacementInstruction {
        event,
        occurrence,
        condition,
        optional,
        replace,
    } = &**replacement;
    let ast::ReplacementEvent::MoveZone(event) = &**event else {
        return Err("replacement");
    };
    let ast::ReplacementEventMoveZone {
        what,
        from,
        to,
        not_controlled_by_before,
        resolving,
    } = &**event;
    let ast::ReplacementInstructionReplace::Effects(replace) = &**replace else {
        return Err("replacement");
    };
    let exile_it = matches!(replace.effects.as_slice(), [sentence]
        if sentence.condition.is_none()
            && sentence.condition_kind.is_none()
            && sentence.condition_position.is_none()
            && sentence.otherwise.is_none()
            && matches!(sentence.steps.as_slice(), [ast::Effect::Exile(exile)]
                if exile.optional.is_none()
                    && exile.decided_by.is_none()
                    && exile.starting_with.is_none()
                    && exile.for_each.is_none()
                    && exile.for_each_beyond.is_none()
                    && exile.for_each_vote.is_none()
                    && exile.duration.is_none()
                    && exile.from.is_none()
                    && exile.who.is_none()
                    && matches!(&*exile.what, ast::ObjectRef::ReplacementEventObject(object)
                        if object.role == ast::ObjectRefReplacementEventObjectRole::Affected)));
    if *occurrence != ast::EffectCreateDelayedTriggerOccurrence::Each
        || condition.is_some()
        || optional.is_some()
        || not_controlled_by_before.is_some()
        || resolving.is_some()
        || !exile_it
    {
        return Err("replacement");
    }
    let to = to.as_deref().ok_or("move_destination:missing")?;
    if to.zone != ast::Zone::Graveyard || to.position.is_some() || to.depth.is_some() {
        return Err("move_destination");
    }
    if from.is_none()
        && duration.is_none()
        && matches!(to.owner.as_deref(), None | Some(Owner::Your | Owner::Any))
        && names_cast_spell(what)
    {
        return Ok(MoveExile::CastSpell);
    }
    if !matches!(from.as_deref(), Some(ast::ObjectFilterZoneChangeHistoryFrom::ZoneRef(zone))
        if zone.zone == ast::Zone::Battlefield
            && zone.position.is_none() && zone.depth.is_none() && zone.owner.is_none())
        || to.owner.is_some()
    {
        return Err("move_zones");
    }
    if !matches!(
        duration.as_deref(),
        Some(ast::Duration::ThisTurn(_) | ast::Duration::EndOfTurn(_))
    ) {
        return Err("move_duration");
    }
    match what.as_ref() {
        ast::ObjectRef::That(that) if that.plural.is_none() => {
            Ok(MoveExile::BattlefieldTarget(what))
        }
        ast::ObjectRef::Filter(f)
            if crate::operands::fixed_count(&f.count) == Some(1)
                && f.up_to.is_none()
                && f.group_constraints.is_none()
                && f.random.is_none() =>
        {
            match f.filter.damage_history.as_deref() {
                None => Ok(MoveExile::Matching(&f.filter)),
                Some(ast::DamageHistoryPredicate::Recipient(hit))
                    if hit.damage.is_none()
                        && hit.source.is_none()
                        && matches!(
                            &*hit.window,
                            ast::PlayerFilterDamageHistoryWindow::Event(_)
                        ) =>
                {
                    Ok(MoveExile::DealtThisWay(&f.filter))
                }
                _ => Err("move_subject:damage_result"),
            }
        }
        ast::ObjectRef::It(_) => Err("move_subject:conditional"),
        _ => Err("move_subject"),
    }
}

/// "That spell", or "a spell cast this way": what the casts just before made.
fn names_cast_spell(what: &ast::ObjectRef) -> bool {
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

pub(super) fn lower_move_exile(
    cx: &mut StepCx<'_>,
    effect: &ast::EffectCreateReplacement,
) -> Result<Instruction, Failure> {
    let subject = move_exile(effect).map_err(|code| step("create-replacement", code))?;
    if !matches!(subject, MoveExile::CastSpell) && cx.context != Context::Spell {
        return Err(step("create-replacement", "move_context"));
    }
    let mut producer = None;
    let filter = match subject {
        MoveExile::CastSpell => return lower_graveyard_exile(cx),
        MoveExile::Matching(filter) => crate::operands::lower_declaration_filter(filter)?,
        MoveExile::DealtThisWay(filter) => {
            // CR 608.2c: only the immediately preceding damage action in
            // this same block can supply the unqualified "this way".
            let previous = cx
                .program
                .instructions
                .get(cx.floor.instructions..)
                .and_then(<[Instruction]>::last)
                .filter(|i| i.source_block() == cx.source_block);
            if !matches!(
                previous.and_then(Instruction::verb),
                Some(Verb::Damage { .. })
            ) {
                return Err(step("create-replacement", "move_subject:damage_result"));
            }
            let mut residual = filter.clone();
            residual.damage_history = None;
            let mut pred = crate::operands::lower_declaration_filter(&residual)?;
            pred.0.insert(
                0,
                Atom::Is {
                    object: Ref::StepResult {
                        step: 0,
                        role: kir::StepRole::Objects,
                    },
                },
            );
            let Instruction::Kernel { node, .. } =
                cx.program.instructions.pop().expect("checked damage");
            producer = Some(node);
            pred
        }
        MoveExile::BattlefieldTarget(what) => {
            let [spec] = cx.program.targets.as_slice() else {
                return Err(step("create-replacement", "move_subject:multiple_slots"));
            };
            if spec.announcement.optional
                || !matches!(
                    spec.domain,
                    TargetDomain::BattlefieldPermanent
                        | TargetDomain::ControlledBattlefieldPermanent
                )
            {
                return Err(step("create-replacement", "move_subject:target"));
            }
            let object = referent::permanent(cx, what)
                .map_err(|_| step("create-replacement", "move_subject:ambiguous"))?;
            if object != (Ref::Target { slot: spec.slot }) {
                return Err(step("create-replacement", "move_subject:target"));
            }
            Pred(vec![Atom::Is { object }])
        }
    };
    let verb = Verb::InstallReplacement {
        replacement: kir::Replacement::each(
            kir::ReplacedEvent::Move {
                object: kir::Scope::matching(filter),
                from: Some(kir::ZoneExpr::Battlefield),
                to: kir::ZoneExpr::Graveyards,
                cause: None,
            },
            kir::EventChange::Destination {
                to: Destination::exile(),
            },
        ),
        until: kir::Until::EndOfTurn,
    };
    Ok(match producer {
        Some(node) => Instruction::Kernel {
            node: kir::Node::Seq(vec![node, kir::Node::Do(verb)]),
            source_block: cx.source_block,
        },
        None => cx.act(verb),
    })
}

/// The replacement sentence folds into the immediately preceding cast:
/// each spell cast this way is exiled instead of going to a graveyard.
fn lower_graveyard_exile(cx: &mut StepCx<'_>) -> Result<Instruction, Failure> {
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
