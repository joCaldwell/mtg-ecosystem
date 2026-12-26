use super::*;

/// Returns `Ok(true)` when the block finished early (a level or station symbol or
/// characteristic-defining static) before the shared post-block checks.
pub(super) fn lower_static_block(
    ability: &ast::AbilityStatic,
    face: &FaceCtx<'_>,
    block: &BlockCtx<'_>,
    definition: &mut Definition,
    labels: &mut SourceLabels,
) -> Result<bool, Failure> {
    let ast::AbilityStatic {
        ability_word: word,
        effect,
    } = ability;
    let idx = block.block;
    let label = block.label;
    ability_word(word, &face.result.lines[idx].text)?;
    // CR 113.6n: a deck-construction rule belongs to the card alone.
    if let ast::StaticEffect::DeckCopyLimit(rule) = &**effect {
        let invalid = || unsupported("static", "invalid_deck_construction_rule");
        if word.is_some()
            || face.part != 0
            || !face.card_source.layout.is_single()
            || definition.deck_limit.is_some()
            || rule.name.value != definition.name
        {
            return Err(invalid());
        }
        let maximum = rule
            .maximum
            .map(|n| {
                u32::try_from(n)
                    .ok()
                    .and_then(std::num::NonZeroU32::new)
                    .ok_or_else(invalid)
            })
            .transpose()?;
        definition.deck_limit = Some(DeckLimit {
            block: label,
            maximum,
        });
        return Ok(true);
    }
    if matches!(&**effect, ast::StaticEffect::LevelBand(b) if b.abilities.is_empty())
        || matches!(&**effect, ast::StaticEffect::StationBand(b) if b.abilities.is_empty())
    {
        // The gate consumes this symbol and its P/T box with the body.
        return Ok(true);
    }
    if let Some(cda) = rules::characteristic_pt(effect) {
        definition.static_abilities.push(cda?);
        labels.statics.push(label);
        return Ok(true);
    } else if rules::every_creature_type_cda(effect) {
        if !definition.characteristics.can_have_creature_types() {
            return Err(unsupported("static", "static:cda-types:noncreature"));
        }
        definition.characteristics.all_creature_types = true;
        return Ok(true);
    } else if let Some(change) = rules::defined_characteristic(effect) {
        if let Some(ability) = rules::define(change?, definition) {
            definition.static_abilities.push(ability);
            labels.statics.push(label);
        }
        return Ok(true);
    } else if let Some(cost) = printed_alternative::lower(effect) {
        let cost = cost?;
        // CR 118.9a: one alternative cost per card.
        if cost.alternative() && cast_options::has_alternative(definition) {
            return Err(unsupported("static", "static:alternative-cost:second"));
        }
        definition.cast_options.push(cost);
    } else if let Some(restriction) = cast_restriction::lower(effect) {
        if definition.cast_restriction.replace(restriction?).is_some() {
            return Err(unsupported("static", "static:cast-restriction:second"));
        }
    } else if let ast::StaticEffect::BeginOnBattlefield(action) = &**effect {
        definition.opening_hand_action = Some(opening_hand::begin(action, definition)?);
    } else if let ast::StaticEffect::PaymentRestriction(paid) = &**effect {
        let only = turn_facts::spend_only(&paid.restriction)?;
        if definition.spend_only.replace(only).is_some() {
            return Err(unsupported("static", "static:payment-restriction:second"));
        }
    } else if let ast::StaticEffect::Reveal(reveal) = &**effect {
        definition.opening_hand_action = Some(opening_hand::reveal(reveal, label, definition)?);
    } else if super::costs::static_paid_less(effect, definition).is_none() {
        let site = QuotedSite {
            card: &face.card,
            resolution: face.resolution,
            block: idx,
            tree: block.installed,
            typed: &face.typed_blocks[idx],
            line: &face.result.lines[idx],
            vars: block.vars,
        };
        let quoted = |ability: &ast::Ability| quoted_ability(ability, &site);
        let keyword = |grant: &ast::GainedAbility, affects: &kir::Scope| {
            granted_keyword(grant, affects, label, &site)
        };
        // CR 603.2d: the cause is a trigger event, lowered as one.
        let cause = |trigger: &ast::Trigger| match events::pattern(&face.card, trigger)? {
            (event, None) => Ok(event),
            (_, Some(_)) => Err(unsupported(
                "static",
                "static:additional-triggers:gated-cause",
            )),
        };
        let abilities = lower_static(
            effect,
            &StaticSite {
                quoted: &quoted,
                keyword: &keyword,
                block: label,
                vars: block.vars,
                cause: &cause,
                sentences: &|sentences, lower| replaced_draw(&site, sentences, lower),
            },
        )?;
        labels.statics.extend(abilities.iter().map(|_| label));
        definition.static_abilities.extend(abilities);
    }
    Ok(false)
}

pub(super) fn lower_chapter_block(
    ability: &ast::AbilityChapter,
    face: &FaceCtx<'_>,
    block: &BlockCtx<'_>,
    definition: &mut Definition,
    labels: &mut SourceLabels,
) -> Result<(), Failure> {
    let ast::AbilityChapter {
        chapters,
        ability_word,
        effects,
    } = ability;
    let idx = block.block;
    let site = control::Site {
        resolution: face.resolution,
        index: idx,
        typed: &face.typed_blocks[idx],
        context: Context::Triggered,
        optional_sentence: false,
        vars: block.vars,
        trigger: None,
        targets: &[],
    };
    let abilities = sagas::chapters(
        &face.card,
        chapters.clone(),
        ability_word,
        effects,
        &face.result.lines[idx].text,
        &site,
        block.producer,
    )?;
    labels
        .triggered
        .extend(std::iter::repeat_n(block.label, abilities.len()));
    definition.triggered.extend(abilities);
    Ok(())
}

/// Returns `Ok(true)` when the block finished early (modal trigger) after
/// running `printed::choices_printed`.
pub(super) fn lower_triggered_block(
    ability: &ast::AbilityTriggered,
    face: &FaceCtx<'_>,
    block: &BlockCtx<'_>,
    trigger_modifiers: Option<Result<(bool, ast::TriggerModifiers), Failure>>,
    definition: &mut Definition,
    labels: &mut SourceLabels,
) -> Result<bool, Failure> {
    let ast::AbilityTriggered {
        ability_word: word,
        condition,
        trigger: event,
        effects,
        limit: _,
        variable_constraints,
        action_limit,
    } = ability;
    let idx = block.block;
    let label = block.label;
    // CR 107.3f: the block's one constraint is the maximum of its one
    // payment's X, which `control::peel_triggered` gives that payment.
    check_block_fields(&[(
        "variableConstraints",
        variable_constraints.is_some()
            && control::priced_x(effects, variable_constraints.as_deref()).is_none(),
    )])?;
    // CR 603.2h: the AST admits only "Do this only once each
    // turn" (maximum 1, period turn).
    let action_once = action_limit.is_some();
    let (once_each_turn, modifiers) =
        trigger_modifiers.ok_or_else(|| invalid("compose.block", "trigger modifiers"))??;
    ability_word(word, &face.result.lines[idx].text)?;
    printed::intervening_if(
        &face.result.lines[idx].text,
        &face.typed_blocks[idx],
        block.segments,
    )?;
    let condition = condition.as_deref().map(|clause| (clause, block.refs));
    let site = control::Site {
        resolution: face.resolution,
        index: idx,
        typed: &face.typed_blocks[idx],
        context: Context::Triggered,
        optional_sentence: false,
        vars: block.vars,
        trigger: None,
        targets: &[],
    };
    let modal = modal::declared(effects);
    let limited = once_each_turn || action_once || modifiers.occurrence.is_some();
    for zone in trigger_zones(&face.card, event, limited)? {
        let event = (&**event, zone);
        let lower = |sentences: &[ast::Sentence]| {
            trigger(
                &face.card, event, &modifiers, sentences, condition, idx, block.vars,
            )
        };
        let whole = |peeled: &control::Peeled<'_>| -> Result<TriggeredAbility, Failure> {
            let mut ability = lower(&peeled.sentences)?;
            // CR 603.2, 608.2c: a resolving "if" may read the
            // source this lowered event proves.
            let site = control::Site {
                trigger: Some(control::Trigger {
                    roles: ability
                        .condition
                        .event()
                        .map(crate::operands::EventRoles::of)
                        .unwrap_or_default(),
                    zone: ability.functioning_zone,
                }),
                ..site
            };
            control::apply(
                peeled,
                &site,
                (&mut ability.program.instructions, &ability.program.targets),
                0,
                |prefix| Ok(lower(prefix)?.program.instructions),
            )?;
            control::admitted(
                peeled,
                &ability.program.instructions,
                0,
                &control_env(
                    Context::Triggered,
                    ability.functioning_zone,
                    &ability.program.targets,
                    ability.condition.event(),
                ),
            )?;
            Ok(ability)
        };
        // CR 603.3c, 700.2: modes are chosen as the trigger is
        // put on the stack.
        let mut ability = if modal {
            let (mut ability, modal) = modal::lower_ability(
                effects,
                &face.result.lines[idx],
                modal::Header::Triggered,
                &site,
                whole,
                Some(&|ability: &TriggeredAbility, program, sentences| {
                    crate::rules::append_triggered_mode(
                        &ability.condition,
                        sentences,
                        idx,
                        program,
                        block.vars,
                    )
                }),
                |a: &mut TriggeredAbility| &mut a.program,
            )?;
            ability.modal = Some(modal);
            ability
        } else {
            // Read the original payment and body before peeling
            // control.
            modal::certify_reflexive(effects, &face.result.lines[idx], &site)?;
            let mut ability = whole(&control::peel_triggered(ability)?)?;
            if block.producer {
                linked_exile::mark_producer(&mut ability.program.instructions)?;
            }
            ability
        };
        finish_printed_trigger(
            &mut ability,
            (once_each_turn, action_once),
            modifiers.grouped,
            face.spell_kind,
        )?;
        labels.triggered.push(label);
        definition.triggered.push(ability);
    }
    if modal {
        printed::choices_printed(
            &face.result.lines[idx].text,
            &face.typed_blocks[idx],
            block.segments,
            &face.result.lines[idx].node_starts,
        )?;
        return Ok(true);
    }
    Ok(false)
}

pub(super) fn lower_anchor_words_block(
    face: &FaceCtx<'_>,
    block: &BlockCtx<'_>,
    definition: &mut Definition,
    labels: &mut SourceLabels,
    anchor_choices: &mut BTreeMap<usize, usize>,
) -> Result<(), Failure> {
    let Some(anchor_words::Anchor::Choice(words)) = &face.anchors[block.block] else {
        return Err(unsupported("compose.kind", "anchor-words"));
    };
    anchor_choices.insert(block.block, definition.static_abilities.len());
    definition.static_abilities.push(StaticAbility {
        functioning_zone: FunctioningZone::Battlefield,
        effect: StaticEffect::ChooseOnEntry {
            choice: kir::EntryChoice::yours(
                crate::operands::next_link(),
                kir::ChoiceDomain::Words {
                    words: words.clone(),
                },
            ),
        },
    });
    labels.statics.push(block.label);
    Ok(())
}

/// CR 508.1g, 701.43d: "You may exert this creature as it attacks", the
/// source's own optional cost to attack.
pub(super) fn lower_exert_block(
    exert: &ast::AbilityExertOnAttack,
    block: &BlockCtx<'_>,
    definition: &mut Definition,
    labels: &mut SourceLabels,
    anchor_choices: &mut BTreeMap<usize, usize>,
) -> Result<(), Failure> {
    if exert.reflexive.is_some() || !crate::references::names_source(&exert.what) {
        return Err(unsupported("compose.kind", "exert-on-attack"));
    }
    anchor_choices.insert(block.block, definition.static_abilities.len());
    definition.static_abilities.push(StaticAbility {
        functioning_zone: FunctioningZone::Battlefield,
        effect: StaticEffect::Rule {
            condition: None,
            rule: kir::StaticRule::Combat {
                affects: kir::Scope::Source,
                rules: vec![kir::CombatRule::Declare {
                    act: kir::CombatAct::Attack,
                    other: kir::CombatOther::Any,
                    says: kir::CombatSays::Optional {
                        cost: kir::KeywordAction::Exert,
                    },
                }],
            },
        },
    });
    labels.statics.push(block.label);
    Ok(())
}
