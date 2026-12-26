use super::*;

pub(super) fn lower_keywords_block(
    ability: &ast::AbilityKeywords,
    face: &FaceCtx<'_>,
    block: &BlockCtx<'_>,
    definition: &mut Definition,
    labels: &mut SourceLabels,
    has_mode_cost: &mut bool,
    paid: &mut Option<SpellProgram>,
) -> Result<(), Failure> {
    let line = &face.result.lines[block.block];
    let label = block.label;
    let holder = keywords::Holder::of(&face.card);
    let mana_value = definition.characteristics.printed_mana_value();
    // CR 702.131a: on an instant or sorcery ascend is a step of its own, in
    // printed order.
    if face.spell_kind
        && let [one] = ability.keywords.as_slice()
        && one.keyword == "ascend"
    {
        let program = definition.spell.as_mut();
        let program = program.filter(|_| line.text.starts_with("Ascend") && paid.is_none());
        let program = program.ok_or_else(|| unsupported("keyword", "keyword:ascend:source"))?;
        program.instructions.push(Instruction::Kernel {
            node: kir::Node::ascend(),
            source_block: label,
        });
        return Ok(());
    }
    for keyword in &ability.keywords {
        keywords::expand(&keywords::Instance {
            keyword,
            holder,
            block: label,
            line: Some(line),
            mana_value: Some(&mana_value),
        })?
        .print(label, definition, labels);
    }
    let one = match ability.keywords.as_slice() {
        [] => return Err(unsupported("abilities.keywords", "empty keyword block")),
        [one] if keywords::casts(one) => one,
        // CR 702.73a: changeling can stand in a list. Any other keyword the
        // block lowers reads its whole line.
        listed => {
            for keyword in listed.iter().filter(|k| keywords::casts(k)) {
                if keyword.keyword != "changeling" {
                    return Err(unsupported(
                        "keyword",
                        format!("keyword:{}:combined-line", keyword.keyword),
                    ));
                }
                changeling(definition)?;
            }
            return Ok(());
        }
    };
    lower_casting_keyword(
        one,
        face,
        label,
        line,
        definition,
        labels,
        has_mode_cost,
        paid,
    )
}

/// CR 702.73a: changeling is a characteristic-defining ability, "This object
/// is every creature type"; it functions in every zone (CR 604.3).
fn changeling(definition: &mut Definition) -> Result<(), Failure> {
    let characteristics = &mut definition.characteristics;
    if characteristics.all_creature_types || !characteristics.can_have_creature_types() {
        return Err(unsupported("keyword", "keyword:changeling:source"));
    }
    characteristics.all_creature_types = true;
    Ok(())
}

/// Single-keyword lines that change how their card is cast, what it costs or
/// its characteristics.
#[allow(clippy::too_many_arguments)]
fn lower_casting_keyword(
    one: &ast::KeywordInstance,
    face: &FaceCtx<'_>,
    label: u32,
    line: &SourceLine,
    definition: &mut Definition,
    labels: &mut SourceLabels,
    has_mode_cost: &mut bool,
    paid: &mut Option<SpellProgram>,
) -> Result<(), Failure> {
    let text = &line.text;
    let spell_kind = face.spell_kind;
    match one.keyword.as_str() {
        "prototype" => {
            let printed = printed_keywords::prototype(one, label)
                .filter(|p| {
                    p.line() == *text
                        && face.card_source.layout.prototype()
                        && face.part == 0
                        && definition.prototype.is_none()
                })
                .ok_or_else(|| unsupported("keyword", "invalid prototype box"))?;
            definition.prototype = Some(printed);
        }
        "changeling" => changeling(definition)?,
        // CR 702.102a: fuse is the card's fused definition
        // (`fuse`), not an ability of either half.
        "fuse" => {
            if face.card_source.layout != FaceLayout::Split || text != "Fuse" {
                return Err(unsupported("keyword", "keyword:fuse:printed"));
            }
        }
        // CR 702.114a and 604.3: devoid applies in every zone.
        // The frozen colors include the CDA. Preserve the mana
        // symbols and color identity independently (CR 903.4).
        "devoid" => {
            if !definition.characteristics.colors.is_empty() {
                return Err(unsupported("keyword", "keyword:devoid:source-colors"));
            }
        }
        "entwine" | "escalate" => *has_mode_cost = true,
        "enchant" => {
            let spell = definition
                .spell
                .as_mut()
                .filter(|s| s.targets.is_empty() && definition.characteristics.is_aura())
                .ok_or_else(|| unsupported("keyword", "keyword:enchant:source"))?;
            spell.targets.push(keywords::enchant(one, text)?);
        }
        // CR 702.187c: a land's mayhem has no cost and plays it.
        "mayhem" if definition.characteristics.kind == CardKind::Land => {
            definition
                .static_abilities
                .push(keywords::land_mayhem(one, text)?);
            labels.statics.push(label);
        }
        "overload" | "cleave" | "mutate" | "bestow" | "spectacle" | "disturb" | "prowl"
        | "surge" | "freerunning" | "web-slinging" | "sneak" | "mayhem" | "emerge" => {
            let source = match one.keyword.as_str() {
                "overload" | "cleave" => face.spell_kind,
                "mutate" | "bestow" => definition.characteristics.kind == CardKind::Creature,
                "disturb" => face.card_source.layout == FaceLayout::Transforming && face.part == 0,
                "mayhem" => definition.spell.is_some() && !definition.can_cast_from_graveyard(),
                _ => true,
            };
            if !source || one.keyword != "mayhem" && cast_options::has_alternative(definition) {
                return Err(unsupported(
                    "keyword",
                    format!("keyword:{}:source", one.keyword),
                ));
            }
            let option = keywords::alternative_cost(one, line, !face.spell_kind)?;
            definition.cast_options.push(option);
        }
        "delve" | "convoke" | "improvise" => {
            let (expected, pays) = match one.keyword.as_str() {
                "delve" => ("Delve", &mut definition.delve),
                "convoke" => ("Convoke", &mut definition.convoke),
                _ => ("Improvise", &mut definition.improvise),
            };
            if text != expected {
                return Err(unsupported(
                    "keyword",
                    format!("keyword:{}:printed", one.keyword),
                ));
            }
            *pays = true;
        }
        "kicker" | "multikicker" | "squad" | "offspring" | "replicate" | "casualty"
        | "conspire" | "buyback" | "bargain" | "teamwork" => {
            // CR 702.33b: "Kicker [A] and/or [B]" is two kickers.
            if let Some([left, right]) = one.additional_costs.as_deref()
                && definition.spell.is_some()
                && !cast_options::has_keyword(definition, CastKeyword::Kicker)
            {
                let texts = text.strip_prefix("Kicker ");
                let texts = texts.and_then(|text| text.split_once(" and/or "));
                let texts =
                    texts.ok_or_else(|| unsupported("keyword", "keyword:kicker:printed"))?;
                for (cost, text) in [(left, texts.0), (right, texts.1)] {
                    let (mut one, mut line) = (one.clone(), line.clone());
                    one.cost = Some(cost.clone());
                    one.additional_costs = None;
                    line.text = format!("Kicker {text}");
                    let (_, option) = keywords::optional_cost(&one, &line)?;
                    definition.cast_options.push(option);
                }
                return Ok(());
            }
            let (keyword, option) = keywords::optional_cost(one, line)?;
            let source = match keyword {
                CastKeyword::Squad | CastKeyword::Offspring => !spell_kind,
                CastKeyword::Buyback | CastKeyword::Conspire => spell_kind,
                _ => true,
            };
            if !source
                || definition.spell.is_none()
                || cast_options::has_keyword(definition, keyword)
            {
                return Err(unsupported(
                    "keyword",
                    format!("keyword:{}:source", keyword.wire_name()),
                ));
            }
            let trigger = match keyword {
                CastKeyword::Squad | CastKeyword::Offspring => {
                    Some(keywords::paid_tokens(keyword, &option, label))
                }
                CastKeyword::Replicate | CastKeyword::Casualty | CastKeyword::Conspire => {
                    Some(keywords::paid_copies(keyword, &option, label))
                }
                _ => None,
            };
            definition.cast_options.push(option);
            if let Some(trigger) = trigger {
                definition.triggered.push(trigger);
                labels.triggered.push(label);
            }
        }
        // CR 702.174a-b, j: the choice of an opponent, and what they get:
        // the first instruction of the spell cast with it, or a trigger of
        // the permanent.
        "gift" => {
            let (option, given) = keywords::gift(one, text)?;
            if definition.spell.is_none()
                || cast_options::has_keyword(definition, CastKeyword::Gift)
            {
                return Err(unsupported("keyword", "keyword:gift:source"));
            }
            definition.cast_options.push(option);
            match paid {
                Some(paid) if paid.instructions.is_empty() => {
                    paid.instructions.push(Instruction::Kernel {
                        node: given,
                        source_block: label,
                    });
                }
                None if !spell_kind => {
                    definition
                        .triggered
                        .push(keywords::gift_trigger(given, label));
                    labels.triggered.push(label);
                }
                _ => return Err(unsupported("keyword", "keyword:gift:source")),
            }
        }
        // CR 702.74a, 702.109a, 702.152a, 702.185a: an alternative cost of a
        // permanent spell and what the permanent does if it was paid.
        "evoke" | "dash" | "blitz" | "warp" => {
            let name = one.keyword.as_str();
            let refuse = || unsupported("keyword", format!("keyword:{name}:source"));
            if spell_kind
                || definition.spell.is_none()
                || cast_options::has_alternative(definition)
                || matches!(name, "dash" | "blitz")
                    && definition.characteristics.kind != CardKind::Creature
            {
                return Err(refuse());
            }
            let key = |keyword| match cast_options::own(keyword).as_slice() {
                [key] => Ok(*key),
                _ => Err(refuse()),
            };
            let (option, trigger) = keywords::permanent_cost(one, label, line, key)?;
            definition.cast_options.push(option);
            if let Some(trigger) = trigger {
                definition.triggered.push(trigger);
                labels.triggered.push(label);
            }
        }
        // CR 702.113a-b: the face's last line, so its program is complete.
        "awaken" => {
            let last = source_block(face.label_base + face.result.lines.len())? == label + 1;
            let base = definition
                .spell
                .as_ref()
                .filter(|_| {
                    spell_kind
                        && last
                        && paid.is_none()
                        && definition.modal_spell.is_none()
                        && !cast_options::has_alternative(definition)
                })
                .filter(|base| base.division.is_none())
                .ok_or_else(|| unsupported("keyword", "keyword:awaken:source"))?;
            let (mut option, count) =
                keywords::numbered_alternative(one, CastKeyword::Awaken, text)?;
            option.becomes = Some(CastForm::Program(Box::new(base.awakened(count, label))));
            definition.cast_options.push(option);
        }
        // CR 702.176a.
        "impending" => {
            let refuse = || unsupported("keyword", "keyword:impending:source");
            if definition.characteristics.kind != CardKind::Creature
                || definition.spell.is_none()
                || cast_options::has_alternative(definition)
            {
                return Err(refuse());
            }
            let [key] = cast_options::own(CastKeyword::Impending)[..] else {
                return Err(refuse());
            };
            let (option, count) =
                keywords::numbered_alternative(one, CastKeyword::Impending, text)?;
            definition.cast_options.push(option);
            definition
                .static_abilities
                .extend(StaticAbility::impending(count, key));
            labels.statics.extend([label, label]);
            definition
                .triggered
                .push(TriggeredAbility::impending(label, key));
            labels.triggered.push(label);
        }
        // CR 702.138a: escape casts the card from its owner's
        // graveyard for an alternative cost.
        "escape" => {
            if definition.spell.is_none() || definition.can_cast_from_graveyard() {
                return Err(unsupported("keyword", "keyword:escape:source"));
            }
            definition.cast_options.push(keywords::escape(one, text)?);
        }
        // CR 702.88a, c: rebound exiles an instant or sorcery
        // cast from hand as it resolves and casts it free at
        // its controller's next upkeep; instances are redundant.
        "rebound" => {
            if !spell_kind || text != "Rebound" {
                return Err(unsupported("keyword", "keyword:rebound:source"));
            }
            definition
                .rebound
                .get_or_insert_with(|| kir::Node::rebound(label));
        }
        // CR 702.35a, 702.94a: madness and miracle are a
        // hand static and the trigger linked to it.
        "madness" | "miracle" => {
            let name = one.keyword.as_str();
            let ability = u32::try_from(definition.static_abilities.len());
            let (Some(_), Ok(ability)) = (&definition.spell, ability) else {
                return Err(unsupported("keyword", format!("keyword:{name}:source")));
            };
            let cost = keywords::later_cost(one, line, definition.announces_x())?;
            let (rule, trigger) = match name {
                "madness" => (
                    StaticAbility::madness(),
                    TriggeredAbility::madness(ability, cost, label),
                ),
                _ => (
                    StaticAbility::miracle(),
                    TriggeredAbility::miracle(ability, cost, label),
                ),
            };
            definition.static_abilities.push(rule);
            labels.statics.push(label);
            definition.triggered.push(trigger);
            labels.triggered.push(label);
        }
        // CR 702.127a: only the half bearing the keyword.
        "aftermath" => {
            if face.card_source.layout != FaceLayout::Split
                || !spell_kind
                || definition.can_cast_from_graveyard()
                || text != "Aftermath"
            {
                return Err(unsupported("keyword", "keyword:aftermath:source"));
            }
            definition.only_from_graveyard = true;
        }
        // CR 702.81a: retrace lets an instant or sorcery be
        // cast from its owner's graveyard for a land discard.
        "retrace" => {
            if !spell_kind || definition.can_cast_from_graveyard() {
                return Err(unsupported("keyword", "keyword:retrace:source"));
            }
            let land = Pred(vec![Atom::Type {
                kind: CardKind::Land,
            }]);
            definition
                .cast_options
                .push(keywords::discard_to_cast(CastKeyword::Retrace, land));
        }
        // CR 702.133a: discard a card as an additional cost
        // on the graveyard route; exile it on stack departure.
        "jump-start" => {
            if !spell_kind || definition.can_cast_from_graveyard() || text != "Jump-start" {
                return Err(unsupported("keyword", "keyword:jump-start:source"));
            }
            let mut option = keywords::discard_to_cast(CastKeyword::JumpStart, Pred::default());
            option.then = Some(CastDeparture::Exile);
            definition.cast_options.push(option);
        }
        // CR 702.34a: flashback is an instant's or sorcery's
        // alternative cost from its owner's graveyard.
        "flashback" => {
            if !spell_kind || definition.can_cast_from_graveyard() {
                return Err(unsupported("keyword", "keyword:flashback:source"));
            }
            definition
                .cast_options
                .push(keywords::flashback(one, line)?);
        }
        "harmonize" => {
            if !spell_kind || definition.can_cast_from_graveyard() {
                return Err(unsupported("keyword", "keyword:harmonize:source"));
            }
            definition
                .cast_options
                .push(keywords::harmonize(one, text)?);
        }
        // CR 702.143a: foretell exiles this card from its
        // owner's hand as a special action, to be cast later.
        "foretell" => {
            if definition.spell.is_none() {
                return Err(unsupported("keyword", "keyword:foretell:source"));
            }
            let (action, option) = keywords::foretell(one, text)?;
            hand_exile(definition, action)?;
            definition.cast_options.push(option);
        }
        // CR 702.170a: plot exiles this card from its owner's hand.
        "plot" => {
            if definition.spell.is_none() {
                return Err(unsupported("keyword", "keyword:plot:source"));
            }
            hand_exile(definition, keywords::plot(one, text)?)?;
        }
        // CR 702.62a: suspend exiles this card from its
        // owner's hand; its triggers function in exile.
        "suspend" => {
            if definition.spell.is_none() {
                return Err(unsupported("keyword", "keyword:suspend:source"));
            }
            hand_exile(definition, keywords::suspend(one, text)?)?;
        }
        // CR 702.37a-b, 702.168a: morph, megamorph and disguise let this
        // permanent card be cast face down (CR 708.2a).
        "morph" | "megamorph" | "disguise" => {
            if spell_kind || definition.face_down.is_some() {
                return Err(unsupported("keyword", "keyword:morph:source"));
            }
            definition.face_down = Some(keywords::face_down(one, line)?);
        }
        name => return Err(unsupported("keyword", format!("keyword:{name}"))),
    }
    Ok(())
}

/// CR 116.2f, 116.2h: a card has one hand action here.
fn hand_exile(definition: &mut Definition, action: HandExileAction) -> Result<(), Failure> {
    if definition.hand_exile.replace(action).is_some() {
        return Err(unsupported(
            "keyword",
            "keyword:multiple_hand_exile_actions",
        ));
    }
    Ok(())
}
