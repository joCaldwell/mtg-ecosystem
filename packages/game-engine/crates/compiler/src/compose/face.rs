use super::*;

mod activated;
mod keywords_block;
mod static_trigger;

/// Immutable face-wide context shared by every block lowerer.
struct FaceCtx<'a> {
    card_source: &'a CardSource,
    part: usize,
    card: Card<'a>,
    kind: CardKind,
    spell_kind: bool,
    result: &'a ParseResult,
    typed_blocks: &'a [ast::Ability],
    anchors: &'a [Option<anchor_words::Anchor>],
    resolution: &'a resolution::Resolution,
    label_base: usize,
    /// The option whose payment gives the spell a program of its own.
    paid_option: Option<CastOptionKey>,
}

/// Per-block lowered context while its installed tree is borrowed.
struct BlockCtx<'a> {
    block: usize,
    label: u32,
    installed: &'a ast::Ability,
    refs: &'a [crate::resolution::RefEntry],
    segments: &'a [(Vec<String>, usize, usize)],
    vars: &'a VarIds,
    producer: bool,
}

#[allow(clippy::too_many_arguments)]
pub(super) fn compose_face(
    archive: &AcceptedArchive,
    card_source: &CardSource,
    part: usize,
    (source, result): (SourceFace, ParseResult),
    // The face's complete typed AST, decoded and split once by the block
    // account, and what an anchor-word split made of each block.
    (typed_blocks, anchors): block_account::SplitBlocks,
    resolution: &resolution::Resolution,
    mut deferred: Option<&mut Blockers>,
    // CR 702.102d: the lowered left half a fused lowering continues.
    seed: Option<&fuse::Seed<'_>>,
) -> Result<Definition, Failure> {
    {
        binding_gate(
            resolution.references_with_types(&typed_blocks),
            &mut deferred,
        )?;
        // Every unaccounted step is its own binding blocker; `lower`
        // rejects at the first.
        match resolution.unaccounted_steps(&typed_blocks) {
            Err(failure) => binding_gate(Err(failure), &mut deferred)?,
            Ok(steps) => {
                for (_, _, effect) in steps {
                    binding_gate(
                        Err(unsupported("resolution", format!("step:{effect}"))),
                        &mut deferred,
                    )?;
                }
            }
        }
        binding_gate(resolution.referenced(&typed_blocks), &mut deferred)?;
        binding_gate(resolution.source_exclusions(&typed_blocks), &mut deferred)?;
    }
    let types = type_line::parse(
        &source.type_line,
        card_source.layout == FaceLayout::Adventurer && part == 1,
        card_source.is_room(),
    )?;
    let kind = types.kind;
    let noun = match kind {
        CardKind::Kindred => return Err(invalid("source.type_line", "missing primary card type")),
        CardKind::Creature => "creature",
        CardKind::Planeswalker => "planeswalker",
        CardKind::Artifact => "artifact",
        CardKind::Enchantment => "enchantment",
        CardKind::Land => "land",
        CardKind::Instant | CardKind::Sorcery => "spell",
    };
    let _options = cast_options::install(&typed_blocks);
    let canonical = resolution.canonical_blocks(&typed_blocks, noun)?;
    if typed_blocks.len() != result.lines.len() {
        return Err(invalid("lines", "unaccounted archived ability block"));
    }
    let block_offset = resolution.block_offset();
    let spell_kind = matches!(kind, CardKind::Instant | CardKind::Sorcery);
    let stars = [&source.power, &source.toughness].map(|stat| {
        stat.as_deref()
            .and_then(|text| assemble::printed_stat(text).ok())
            .and_then(|(_, star)| star)
    });
    let (mut definition, mut labels) =
        assemble::shell(archive, card_source, part, source, &result, types)?;
    // CR 601.2c, 702.102d: a fused right half's blocks follow the left
    // half's, in its program and its labels.
    let label_base = seed.map_or(0, fuse::Seed::blocks);
    if let Some(seed) = seed {
        seed.start(&mut definition, &mut labels)?;
    }
    let paid_option = if spell_kind && definition.spell.is_some() {
        branched::option(&typed_blocks)?
    } else {
        None
    };
    if paid_option.is_some() && seed.is_some() {
        return Err(unsupported("compose.control", "two_cost_programs"));
    }
    let mut paid = paid_option.and(definition.spell.clone());
    let additional_types = definition.characteristics.additional_types.clone();
    let subtypes = definition.characteristics.subtypes.clone();
    let face = FaceCtx {
        card_source,
        part,
        card: Card {
            kind,
            additional_types: &additional_types,
            subtypes: &subtypes,
            bestows: !cast_options::own(CastKeyword::Bestow).is_empty(),
            door: card_source.is_room().then_some(if part == 0 {
                kir::SplitHalf::Left
            } else {
                kir::SplitHalf::Right
            }),
        },
        kind,
        spell_kind,
        result: &result,
        typed_blocks: &typed_blocks,
        anchors: &anchors,
        resolution,
        label_base,
        paid_option,
    };
    let mut has_mode_cost = false;
    // CR 607.2h, 614.12c: the static ability index of each anchor-word
    // choice and each optional cost to attack, by block.
    let mut anchor_choices = BTreeMap::new();
    let mut class_level = None;
    let mut band: Option<class::Band> = None;
    for (block, ability) in canonical.into_iter().enumerate() {
        if let Some(symbol) = class::band(&ability) {
            if let Some(previous) = band.take() {
                previous.finish(&mut definition, &mut labels)?;
            }
            band = Some(class::Band::new(
                symbol,
                definition.clone(),
                source_block(block)?,
            ));
        }
        let gated = match &ability {
            ast::Ability::ClassLevelBar(bar) => {
                class_level = Some(class::level(bar.level)?);
                None
            }
            _ => class_level.map(|level| (level, definition.clone())),
        };
        let refs = resolution.block_refs(block)?;
        // The block is one ability: one id space for its bound variables.
        let vars = VarIds::default();
        // CR 614.12c: an anchor option may only add its triggered abilities.
        let before = matches!(anchors[block], Some(anchor_words::Anchor::Option { .. }))
            .then(|| definition.clone());
        let first_trigger = definition.triggered.len();
        // `lower` stops at the first failing block; `blockers` records the
        // first failure of each block and goes on to the next.
        let lowered = lower_block(
            block,
            ability,
            refs,
            &vars,
            &face,
            &mut definition,
            &mut labels,
            &mut paid,
            &mut has_mode_cost,
            &mut anchor_choices,
        );
        let lowered = lowered.and_then(|()| match gated {
            Some((level, before)) => class::gate(
                &mut definition,
                &mut labels,
                before,
                "class",
                class::condition(Cmp::AtLeast, level),
                source_block(block)?,
                vec![],
            ),
            None => Ok(()),
        });
        let lowered = lowered.and_then(|()| match (&anchors[block], before) {
            (Some(anchor_words::Anchor::Option { choice, word }), Some(before)) => {
                let choice = anchor_choices
                    .get(choice)
                    .copied()
                    .ok_or_else(|| unsupported("compose.kind", "anchor-words:unlinked"))?;
                anchor_words::link_option(&mut definition, &before, choice, *word)
            }
            (Some(anchor_words::Anchor::CostPaid { cost }), _) => {
                let cost = anchor_choices
                    .get(cost)
                    .copied()
                    .ok_or_else(|| unsupported("compose.kind", "exert:unlinked"))?;
                anchor_words::link_cost(&mut definition, first_trigger, cost)
            }
            _ => Ok(()),
        });
        if let Err(failure) = lowered {
            match deferred.as_deref_mut() {
                Some(found) => {
                    // A partially lowered band cannot be gated. Keep its body's
                    // located refusal and continue accounting subsequent blocks.
                    band = None;
                    found.blocks.push((block_offset + block, failure));
                }
                None => return Err(failure),
            }
        }
    }
    if deferred.as_ref().is_some_and(|found| {
        found
            .blocks
            .last()
            .is_some_and(|(index, _)| *index >= block_offset)
    }) {
        return Err(unsupported("compose", BLOCKS_FAILED));
    }
    if let Some(last) = band {
        last.finish(&mut definition, &mut labels)?;
    }
    if has_mode_cost && definition.modal_spell.is_none() {
        return Err(unsupported(
            "keyword",
            "keyword:mode-cost:missing-modal-spell",
        ));
    }
    let changed = if cast_options::has_keyword(&definition, CastKeyword::Overload) {
        Some(alternate_spell::replace_target_with_each(&definition)?)
    } else if cast_options::has_keyword(&definition, CastKeyword::Mutate) {
        definition.spell.as_ref().map(SpellProgram::mutating)
    } else {
        None
    };
    let bestowed = definition.spell.as_ref().map(SpellProgram::bestowed);
    for option in &mut definition.cast_options {
        match option.keyword {
            Some(CastKeyword::Overload | CastKeyword::Mutate) => {
                option.becomes = changed.clone().map(Box::new).map(CastForm::Program);
            }
            Some(CastKeyword::Bestow) => {
                option.becomes = bestowed.clone().map(Box::new).map(CastForm::Aura);
            }
            _ => {}
        }
    }
    cast_options::finish(&mut definition)?;
    if let (Some(CastOptionKey::Printed(key)), Some(paid)) = (paid_option, paid) {
        definition.cast_options[usize::from(key)].becomes = Some(CastForm::Program(Box::new(paid)));
    }
    // Checked once every block lowered, so a block that fails keeps its own
    // first blocker.
    let lines: Vec<String> = result.lines.iter().map(|l| l.text.clone()).collect();
    keywords::triggered_instances_printed(&lines, &typed_blocks)?;
    assemble::stars_defined(&definition.static_abilities, &stars)?;
    opening_hand::entry_admitted(&definition)?;
    labels.clauses = match seed {
        Some(seed) => seed.clauses(&definition, &labels, &result.lines, &typed_blocks),
        None => clauses::clauses(&definition, &labels, &result.lines, &typed_blocks),
    };
    Ok(assemble::finish(definition, labels))
}

#[allow(clippy::too_many_arguments)]
fn lower_block(
    block: usize,
    mut ability: ast::Ability,
    refs: &[crate::resolution::RefEntry],
    vars: &VarIds,
    face: &FaceCtx<'_>,
    definition: &mut Definition,
    labels: &mut SourceLabels,
    paid: &mut Option<SpellProgram>,
    has_mode_cost: &mut bool,
    anchor_choices: &mut BTreeMap<usize, usize>,
) -> Result<(), Failure> {
    let label = source_block(face.label_base + block)?;
    // CR 607.2a: a block that reads the face's linked exile, and the
    // one block whose exile it reads.
    let _reading = linked_exile::reading(face.typed_blocks, block)?;
    let producer = linked_exile::producer(face.typed_blocks, block);
    let line = &face.result.lines[block].text;
    face.resolution
        .spans(block, line, &face.typed_blocks[block])?;
    let segments = face.resolution.segments(block)?;
    if line.contains("you may have ") || line.contains("You may have ") {
        let effects = match &mut ability {
            ast::Ability::Chapter(ability) => Some(&mut ability.effects),
            ast::Ability::Spell(ability) => Some(&mut ability.effects),
            ast::Ability::Loyalty(ability) => Some(&mut ability.effects),
            ast::Ability::Activated(ability) => Some(&mut ability.effects),
            ast::Ability::Triggered(ability) => Some(&mut ability.effects),
            _ => None,
        };
        if let Some(effects) = effects {
            printed::bind_evaluated_choosers(effects, line, &segments);
        }
    }
    // CR 702.21a: ward instances lower whole from the typed AST; every
    // other keyword instance is admitted by name before a row reads it.
    if let ast::Ability::Keywords(ability) = &mut ability {
        for keyword in ability.keywords.iter_mut().filter(|k| k.keyword != "ward") {
            keywords::admit(keyword)?;
        }
    }
    // CR 603.2c: a trigger's turn window, ordinal and grouping are
    // read apart from its event, before the account table borrows
    // the block.
    let trigger_modifiers = match &mut ability {
        ast::Ability::Triggered(ability) => Some(trigger_limit(ability.limit.as_deref()).map(
            |once_each_turn| {
                // CR 508.1m: even under a turn limit the declaration
                // is one event, with no individual attacker binding.
                let fold =
                    once_each_turn && !matches!(ability.trigger.as_ref(), ast::Trigger::Attacks(_));
                (once_each_turn, ability.trigger.take_modifiers(fold))
            },
        )),
        _ => None,
    };
    // CR 608.2c: the account answers what each of this block's
    // reference nodes names while it lowers. The table borrows the
    // block's final tree, so none of its nodes moves or frees while
    // it answers.
    let _references = crate::references::install(&ability, refs);
    let installed = &ability;
    let _resolving_quotes = ResolvingQuotes::install(&QuotedSite {
        card: &face.card,
        resolution: face.resolution,
        block,
        tree: installed,
        typed: &face.typed_blocks[block],
        line: &face.result.lines[block],
        vars,
    });
    printed::numbers_printed(line, &face.typed_blocks[block], &segments)?;
    printed::amass_printed(line, &face.typed_blocks[block], &segments)?;
    let (activated_len, triggered_len) = (definition.activated.len(), definition.triggered.len());
    // A spell's printed blocks share one program; each announces its own
    // targets after the earlier blocks' (CR 601.2c).
    let spell_targets = [definition.spell.as_ref(), paid.as_ref()]
        .map(|program| program.map_or(0, |p| p.targets.len()));
    if matches!(ability, ast::Ability::Static(_)) {
        attachment_words(&face.card, &ability)?;
    }
    let ctx = BlockCtx {
        block,
        label,
        installed,
        refs,
        segments: &segments,
        vars,
        producer,
    };
    let finished_early = match &ability {
        ast::Ability::ClassLevelBar(bar) => {
            let printed =
                costs::PrintedCosts::outer(&face.result.lines[block], &face.typed_blocks[block])?;
            definition
                .activated
                .push(class::activation(bar, printed, label)?);
            labels.activated.push(label);
            false
        }
        ast::Ability::Keywords(ability) => {
            keywords_block::lower_keywords_block(
                ability,
                face,
                &ctx,
                definition,
                labels,
                has_mode_cost,
                paid,
            )?;
            false
        }
        ast::Ability::Static(ability) => {
            static_trigger::lower_static_block(ability, face, &ctx, definition, labels)?
        }
        ast::Ability::Spell(ability) if face.spell_kind => {
            activated::lower_spell_block(ability, face, &ctx, definition, paid)?
        }
        ast::Ability::Loyalty(ability) => {
            activated::lower_loyalty_block(ability, face, &ctx, definition, labels)?;
            false
        }
        ast::Ability::Activated(ability) => {
            activated::lower_activated_block(ability, face, &ctx, definition, labels)?
        }
        ast::Ability::AdditionalCost(ability) => {
            activated::lower_additional_cost_block(ability, face, &ctx, definition)?;
            false
        }
        ast::Ability::Chapter(ability) => {
            static_trigger::lower_chapter_block(ability, face, &ctx, definition, labels)?;
            false
        }
        ast::Ability::Triggered(ability) => static_trigger::lower_triggered_block(
            ability,
            face,
            &ctx,
            trigger_modifiers,
            definition,
            labels,
        )?,
        // CR 614.12c: the choice block of an anchor-word split.
        ast::Ability::AnchorWords(_) => {
            static_trigger::lower_anchor_words_block(
                face,
                &ctx,
                definition,
                labels,
                anchor_choices,
            )?;
            false
        }
        ast::Ability::ExertOnAttack(exert) => {
            static_trigger::lower_exert_block(exert, &ctx, definition, labels, anchor_choices)?;
            false
        }
        _ => {
            return Err(unsupported(
                "compose.kind",
                "ability kind outside the block tables",
            ));
        }
    };
    if finished_early {
        return Ok(());
    }
    // Every block that lowered, keyword blocks included, must also
    // print exactly the choices, limits and conditions its AST
    // carries, sentence by sentence (`printed`). Checked once lowering
    // succeeded, so a block a table cannot lower keeps that blocker.
    printed::choices_printed(
        &face.result.lines[block].text,
        &face.typed_blocks[block],
        &segments,
        &face.result.lines[block].node_starts,
    )?;
    check_block_targets(
        face,
        block,
        label,
        (definition, paid.as_ref()),
        activated_len,
        triggered_len,
        spell_targets,
    )
}

/// CR 601.2c: the block's announced targets are the resolution's
/// block-relative slots.
fn check_block_targets(
    face: &FaceCtx<'_>,
    block: usize,
    label: u32,
    (definition, paid): (&Definition, Option<&SpellProgram>),
    activated_len: usize,
    triggered_len: usize,
    [spell_targets, paid_targets]: [usize; 2],
) -> Result<(), Failure> {
    let (program, first) = if definition.activated.len() > activated_len {
        (definition.activated.last().map(|a| &a.program), 0)
    } else if definition.triggered.len() > triggered_len {
        (definition.triggered.last().map(|t| &t.program), 0)
    } else if face.spell_kind {
        (definition.spell.as_ref(), spell_targets)
    } else {
        (None, 0)
    };
    let own = |program: Option<&SpellProgram>, first: usize| -> Result<Vec<_>, Failure> {
        let first = u32::try_from(first).map_err(|_| invalid("targets", "slot range"))?;
        Ok((program.iter().flat_map(|p| &p.targets))
            .filter(|t| t.slot >= first)
            .map(|t| TargetSpec {
                slot: t.slot - first,
                ..t.clone()
            })
            .collect())
    };
    let mut targets = own(program, first)?;
    if paid.is_some() {
        targets = branched::announced(targets, own(paid, paid_targets)?);
    }
    let reflexive = program
        .and_then(|p| p.instructions.last())
        .and_then(|i| match i {
            Instruction::Kernel { node, source_block } if *source_block == label => {
                node.resolution_followup().and_then(|(trigger, program)| {
                    matches!(trigger, kir::Node::Reflexive { .. })
                        .then_some(program.targets.as_slice())
                })
            }
            _ => None,
        });
    face.resolution.target_slots_with_reflexive(
        block,
        &face.typed_blocks[block],
        &targets,
        reflexive,
    )
}
