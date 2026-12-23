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
    let ast::AbilityKeywords {
        ability_word: word,
        keywords: listed,
    } = ability;
    // Every keyword of the block in order, `None` for ward.
    let names: Vec<Option<String>> = listed
        .iter()
        .map(|k| (k.keyword != "ward").then(|| k.keyword.replace('-', " ")))
        .collect();
    let (wards, keywords): (Vec<_>, Vec<_>) =
        listed.iter().cloned().partition(|k| k.keyword == "ward");
    let line = &face.result.lines[block.block];
    let text = &line.text;
    let rules_text = ability_word(word, text)?;
    let label = block.label;
    // CR 116.2f, 116.2h: this definition has one hand action.
    if keywords
        .iter()
        .filter(|k| matches!(k.keyword.as_str(), "foretell" | "plot" | "suspend"))
        .count()
        + usize::from(definition.hand_exile.is_some())
        > 1
    {
        return Err(unsupported(
            "keyword",
            "keyword:multiple_hand_exile_actions",
        ));
    }
    // CR 702.157b: instances need independent declaration keys.
    if keywords.iter().filter(|k| k.keyword == "squad").count()
        + usize::from(cast_options::has_keyword(definition, CastKeyword::Squad))
        > 1
    {
        return Err(unsupported("keyword", "keyword:squad:multiple-instances"));
    }
    match keywords.as_slice() {
        // CR 702.124a: a partner ability modifies deck
        // construction and functions before the game
        // begins, on any card type; "partner with" also
        // means an enter trigger (CR 702.124j).
        [one] if keywords::deck_construction(one) && wards.is_empty() && word.is_none() => {
            if one.keyword == "partner with" {
                definition
                    .triggered
                    .push(keywords::partner_with(one, label)?);
                labels.triggered.push(label);
            }
            return Ok(());
        }
        // CR 702.102a: fuse is the card's fused definition
        // (`fuse`), not an ability of either half.
        [one] if one.keyword == "fuse" => {
            if face.card_source.layout != FaceLayout::Split
                || !wards.is_empty()
                || word.is_some()
                || text != "Fuse"
            {
                return Err(unsupported("keyword", "keyword:fuse:printed"));
            }
            return Ok(());
        }
        _ if listed.iter().any(keywords::deck_construction) => {
            return Err(unsupported(
                "keyword",
                "keyword:deck-construction:combined-line",
            ));
        }
        [one] if matches!(one.keyword.as_str(), "entwine" | "escalate") => {
            *has_mode_cost = true;
            return Ok(());
        }
        [one]
            if matches!(
                one.keyword.as_str(),
                "overload"
                    | "cleave"
                    | "mutate"
                    | "bestow"
                    | "spectacle"
                    | "disturb"
                    | "prowl"
                    | "surge"
                    | "freerunning"
                    | "web-slinging"
                    | "sneak"
                    | "mayhem"
                    | "emerge"
            ) =>
        {
            let source = match one.keyword.as_str() {
                "overload" | "cleave" => face.spell_kind,
                "mutate" | "bestow" => definition.characteristics.kind == CardKind::Creature,
                "disturb" => face.card_source.layout == FaceLayout::Transforming && face.part == 0,
                // CR 702.187c: a land's mayhem has no cost and plays it.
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
            return Ok(());
        }
        // CR 702.114a and 604.3: devoid applies in every zone.
        // The frozen colors include the CDA. Preserve the mana
        // symbols and color identity independently (CR 903.4).
        [one] if one.keyword == "devoid" => {
            if !wards.is_empty() {
                return Err(unsupported("keyword", "keyword:devoid:combined-line"));
            }
            if !definition.characteristics.colors.is_empty() {
                return Err(unsupported("keyword", "keyword:devoid:source-colors"));
            }
            return Ok(());
        }
        // CR 702.21a: each ward instance is its own
        // triggered ability beside the listed keywords.
        _ if !wards.is_empty() => {
            if word.is_some() || keywords.iter().any(keywords::is_triggered) {
                return Err(unsupported("keyword", "keyword:ward:printed"));
            }
            if !keywords.is_empty() {
                keywords::lower(definition, &keywords, None)?;
            }
            for payment in keywords::ward_printed(&names, &wards, line)? {
                definition.triggered.push(keywords::ward(
                    keywords::Holder::of(&face.card),
                    payment,
                    label,
                )?);
                labels.triggered.push(label);
            }
            return Ok(());
        }
        listed
            if !listed.is_empty()
                && listed.iter().all(|keyword| keyword.keyword == "undaunted") =>
        {
            for _ in listed {
                definition.static_abilities.push(keywords::undaunted());
                labels.statics.push(label);
            }
            return Ok(());
        }
        // CR 702.29e: each typecycling of a list is its own ability, proved
        // against its own part of the printed line.
        [_, _, ..] if word.is_none() && keywords.iter().all(|k| k.keyword == "typecycling") => {
            let parts: Vec<_> = text.split(", ").collect();
            if parts.len() != keywords.len() {
                return Err(unsupported("keyword", "keyword:typecycling:printed"));
            }
            for (one, part) in keywords.iter().zip(parts) {
                let (first, rest) = part.split_at(part.chars().next().map_or(0, char::len_utf8));
                let part = first.to_uppercase() + rest;
                definition
                    .activated
                    .push(keywords::typecycling(one, label, &part)?);
                labels.activated.push(label);
            }
            return Ok(());
        }
        [one]
            if lower_casting_keyword(one, face, label, line, definition, labels, paid)?
                || lower_permanent_keyword(
                    one, word, face, label, rules_text, line, definition, labels,
                )? =>
        {
            return Ok(());
        }
        _ => {}
    }
    lower_keyword_fallback(&keywords, face, label, text, definition, labels)
}

/// Single-keyword lines that modify spell casting, alternative/additional
/// costs, graveyard casting, hand exile, or face-down casting.
fn lower_casting_keyword(
    one: &ast::KeywordInstance,
    face: &FaceCtx<'_>,
    label: u32,
    line: &SourceLine,
    definition: &mut Definition,
    labels: &mut SourceLabels,
    paid: &mut Option<SpellProgram>,
) -> Result<bool, Failure> {
    let text = &line.text;
    let spell_kind = face.spell_kind;
    match one.keyword.as_str() {
        "delve" | "convoke" | "improvise" => {
            let expected = match one.keyword.as_str() {
                "delve" => "Delve",
                "convoke" => "Convoke",
                _ => "Improvise",
            };
            if text != expected
                || one.cost.is_some()
                || one.filter.is_some()
                || one.from.is_some()
                || one.amount.is_some()
            {
                return Err(unsupported(
                    "keyword",
                    format!("keyword:{}:parameters", one.keyword),
                ));
            }
            match expected {
                "Delve" => definition.delve = true,
                "Convoke" => definition.convoke = true,
                _ => definition.improvise = true,
            }
        }
        "affinity" => {
            definition
                .static_abilities
                .push(keywords::affinity(one, text)?);
            labels.statics.push(label);
        }
        "split second" => {
            if definition.spell.is_none() || text != "Split second" {
                return Err(unsupported("keyword", "keyword:split-second:printed"));
            }
            definition.static_abilities.push(StaticAbility {
                functioning_zone: FunctioningZone::Stack,
                effect: kir::StaticEffect::Rule {
                    rule: kir::StaticRule::RestrictStackActions,
                    condition: None,
                },
            });
            labels.statics.push(label);
        }
        "kicker" | "multikicker" | "squad" | "offspring" | "replicate" | "casualty"
        | "conspire" | "buyback" => {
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
                .filter(|base| base.variable_target_count().is_none() && base.division.is_none())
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
            let (rule, trigger) = if name == "madness" {
                let mana = keywords::madness(one, text)?;
                (
                    StaticAbility::madness(),
                    TriggeredAbility::madness(ability, mana, label),
                )
            } else {
                let mana = keywords::miracle(one, text)?;
                (
                    StaticAbility::miracle(),
                    TriggeredAbility::miracle(ability, mana, label),
                )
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
            definition.hand_exile = Some(action);
            definition.cast_options.push(option);
        }
        // CR 702.170a: plot exiles this card from its owner's hand.
        "plot" => {
            if definition.spell.is_none() {
                return Err(unsupported("keyword", "keyword:plot:source"));
            }
            definition.hand_exile = Some(keywords::plot(one, text)?);
        }
        // CR 702.62a: suspend exiles this card from its
        // owner's hand; its triggers function in exile.
        "suspend" => {
            if definition.spell.is_none() {
                return Err(unsupported("keyword", "keyword:suspend:source"));
            }
            let (action, triggers) = keywords::suspend(one, label, text)?;
            definition.hand_exile = Some(action);
            definition.triggered.extend(triggers);
            labels.triggered.extend([label, label]);
            definition.keywords.push(KeywordAbility::Suspend);
        }
        // CR 702.37a-b, 702.168a: morph, megamorph and disguise let this
        // permanent card be cast face down (CR 708.2a).
        "morph" | "megamorph" | "disguise" => {
            if spell_kind || definition.face_down.is_some() {
                return Err(unsupported("keyword", "keyword:morph:source"));
            }
            definition.face_down = Some(keywords::face_down(one, text)?);
        }
        _ => return Ok(false),
    }
    Ok(true)
}

/// Single-keyword lines that lower to activated, triggered, or attachment
/// abilities on permanents, hands, or graveyards.
#[allow(clippy::too_many_arguments)]
fn lower_permanent_keyword(
    one: &ast::KeywordInstance,
    word: &Option<String>,
    face: &FaceCtx<'_>,
    label: u32,
    rules_text: &str,
    line: &SourceLine,
    definition: &mut Definition,
    labels: &mut SourceLabels,
) -> Result<bool, Failure> {
    let text = &line.text;
    let card = &face.card;
    match one.keyword.as_str() {
        "crew" => {
            if card.kind != CardKind::Artifact || card.subtypes != ["Vehicle"] {
                return Err(unsupported("keyword", "keyword:crew:parameters"));
            }
            definition.activated.push(keywords::crew(one, label, text)?);
            labels.activated.push(label);
        }
        "equip" => {
            definition
                .activated
                .push(keywords::equip(one, label, rules_text, line)?);
            labels.activated.push(label);
        }
        "living weapon" | "for mirrodin!" | "job select" => {
            definition.triggered.push(keywords::token_equipment(
                card,
                one,
                label,
                text,
                &face.card_source.source,
            )?);
            labels.triggered.push(label);
        }
        "outlast" | "level up" => {
            definition.activated.push(keywords::counter_activation(
                keywords::Holder::of(card),
                one,
                label,
                text,
            )?);
            labels.activated.push(label);
        }
        "cycling" => {
            definition
                .activated
                .push(keywords::cycling(one, label, text)?);
            labels.activated.push(label);
        }
        "ninjutsu" => {
            definition
                .activated
                .push(keywords::ninjutsu(one, label, text)?);
            labels.activated.push(label);
        }
        "typecycling" => {
            definition
                .activated
                .push(keywords::typecycling(one, label, text)?);
            labels.activated.push(label);
        }
        "sunburst" => {
            definition
                .static_abilities
                .push(keywords::sunburst(keywords::Holder::of(card), text)?);
            labels.statics.push(label);
        }
        "vanishing" => {
            let holder = keywords::Holder::of(card);
            let (entry, triggers) = keywords::vanishing(holder, one, label, text)?;
            definition.static_abilities.push(entry);
            labels.statics.push(label);
            definition.triggered.extend(triggers);
            labels.triggered.extend([label, label]);
        }
        "transmute" => {
            let mana_value = definition.characteristics.printed_mana_value();
            definition
                .activated
                .push(keywords::transmute(one, mana_value, label, text)?);
            labels.activated.push(label);
        }
        "reinforce" => {
            definition
                .activated
                .push(keywords::reinforce(one, label, text)?);
            labels.activated.push(label);
        }
        // CR 208.3, 702.97a: a card with a printed power.
        "scavenge" => {
            let powered = card.has_type(CardKind::Creature)
                || card.subtypes.iter().any(|subtype| subtype == "Vehicle");
            if !powered || word.is_some() {
                return Err(unsupported("keyword", "keyword:scavenge:source"));
            }
            definition
                .activated
                .push(keywords::scavenge(one, label, text)?);
            labels.activated.push(label);
        }
        "encore" => {
            if card.kind != CardKind::Creature || word.is_some() {
                return Err(unsupported("keyword", "keyword:encore:source"));
            }
            definition
                .activated
                .push(keywords::encore(one, label, text)?);
            labels.activated.push(label);
        }
        // CR 702.128a, 702.129a: a creature card's graveyard
        // token copy with the keyword's exceptions.
        name if let Some(copy) = keywords::graveyard_copy_kind(name) => {
            if card.kind != CardKind::Creature || word.is_some() {
                return Err(unsupported("keyword", format!("keyword:{name}:source")));
            }
            definition
                .activated
                .push(keywords::graveyard_copy(one, copy, label, text)?);
            labels.activated.push(label);
        }
        // CR 702.84a: unearth is a graveyard ability of a
        // permanent card.
        "unearth" => {
            if face.spell_kind || definition.spell.is_none() {
                return Err(unsupported("keyword", "keyword:unearth:source"));
            }
            definition
                .activated
                .push(keywords::unearth(one, label, line)?);
            labels.activated.push(label);
        }
        // CR 702.30a: echo is a triggered ability of a permanent.
        "echo" => {
            if face.spell_kind || definition.spell.is_none() {
                return Err(unsupported("keyword", "keyword:echo:source"));
            }
            definition.triggered.push(keywords::echo(one, label, text)?);
            labels.triggered.push(label);
        }
        // CR 702.89a: umbra armor appears on Auras.
        "umbra armor" => {
            let aura = definition
                .characteristics
                .subtypes
                .iter()
                .any(|subtype| subtype == "Aura");
            if !aura || text != "Umbra armor" {
                return Err(unsupported("keyword", "keyword:umbra armor:source"));
            }
            definition
                .static_abilities
                .push(StaticAbility::umbra_armor());
            labels.statics.push(label);
        }
        "enchant" => {
            let spell = definition
                .spell
                .as_mut()
                .filter(|s| {
                    s.targets.is_empty() && definition.characteristics.has_supported_aura_subtypes()
                })
                .ok_or_else(|| unsupported("keyword", "keyword:enchant:source"))?;
            spell.targets.push(keywords::enchant(one, text)?);
        }
        _ => return Ok(false),
    }
    Ok(true)
}

/// Combined keyword lines: changeling, triggered keywords, and plain marker
/// keyword lists.
fn lower_keyword_fallback(
    keywords: &[ast::KeywordInstance],
    face: &FaceCtx<'_>,
    label: u32,
    text: &str,
    definition: &mut Definition,
    labels: &mut SourceLabels,
) -> Result<(), Failure> {
    // CR 702.73a: changeling is a characteristic-defining
    // ability, "This object is every creature type"; it
    // functions in every zone (CR 604.3).
    if keywords.iter().any(|k| k.keyword == "changeling") {
        let (changeling, rest): (Vec<_>, Vec<_>) = keywords
            .iter()
            .cloned()
            .partition(|k| k.keyword == "changeling");
        if changeling.len() != 1
            || !keywords::bare(&changeling[0])
            || !definition.characteristics.can_have_creature_types()
        {
            return Err(unsupported("keyword", "keyword:changeling:source"));
        }
        definition.characteristics.all_creature_types = true;
        if !rest.is_empty() {
            keywords::lower(definition, &rest, Some(text))?;
        }
        return Ok(());
    }
    // CR 702.108a, 702.45a, 702.135a, 702.46a:
    // a triggered keyword is the trigger its rule
    // defines; each printed instance is its own ability.
    if keywords.iter().any(keywords::is_triggered) {
        let (triggers, rest): (Vec<_>, Vec<_>) =
            keywords.iter().cloned().partition(keywords::is_triggered);
        if !rest.is_empty() {
            keywords::lower(definition, &rest, None)?;
        }
        keywords::triggered_printed(keywords, text, &face.card_source.source)?;
        for keyword in &triggers {
            definition.triggered.push(keywords::triggered(
                keywords::Holder::of(&face.card),
                keyword,
                label,
            )?);
            labels.triggered.push(label);
            if let Some(ability) = keywords::triggered_static(keyword) {
                definition.static_abilities.push(ability);
                labels.statics.push(label);
            }
            // CR 702.25a, 702.147a: filters also read the marker.
            let marker = match keyword.keyword.as_str() {
                "flanking" => KeywordAbility::Flanking,
                "decayed" => KeywordAbility::Decayed,
                _ => continue,
            };
            if !definition.keywords.contains(&marker) {
                definition.keywords.push(marker);
            }
        }
        return Ok(());
    }
    keywords::lower(definition, keywords, Some(text))
}
