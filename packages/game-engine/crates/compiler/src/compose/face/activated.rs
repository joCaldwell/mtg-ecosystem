use super::*;

/// Returns `Ok(true)` when the block already ran `printed::choices_printed`
/// (modal declarations) or short-circuited before target slot verification.
pub(super) fn lower_spell_block(
    ability: &ast::AbilitySpell,
    face: &FaceCtx<'_>,
    block: &BlockCtx<'_>,
    definition: &mut Definition,
    paid: &mut Option<SpellProgram>,
) -> Result<bool, Failure> {
    let ast::AbilitySpell {
        ability_word: word,
        effects,
        variable_constraints,
        cleaved,
    } = ability;
    check_block_fields(&[
        ("variableConstraints", variable_constraints.is_some()),
        ("cleaved", cleaved.is_some()),
    ])?;
    ability_word(word, &face.result.lines[block.block].text)?;
    let mut extras =
        (definition.cast_options.iter()).filter(|o| o.optional() && o.timing.is_none());
    let optional_sentence =
        extras.next().is_some_and(|cost| cost.keyword.is_none()) && extras.next().is_none();
    let site = control::Site {
        resolution: face.resolution,
        index: block.block,
        typed: &face.typed_blocks[block.block],
        context: Context::Spell,
        optional_sentence,
        vars: block.vars,
        trigger: None,
        targets: &[],
    };
    if modal::declared(effects) {
        if definition.modal_spell.is_some() || paid.is_some() {
            return Err(unsupported(
                "compose.effects",
                "multiple modal declarations",
            ));
        }
        let program = definition.spell.as_ref().expect("spell program");
        definition.modal_spell = Some(modal::lower(
            effects,
            program.timing,
            &face.result.lines[block.block],
            &site,
            keywords::mode_cost(face.typed_blocks, &face.result.lines)?,
        )?);
        printed::choices_printed(
            &face.result.lines[block.block].text,
            &face.typed_blocks[block.block],
            block.segments,
            &face.result.lines[block.block].node_starts,
        )?;
        return Ok(true);
    }
    let branch = |paid| (face.paid_option).map(|option| branched::Branch { option, paid });
    let program = definition.spell.as_mut().expect("spell program");
    lower_spell_program(effects, branch(false), face, block, &site, program)?;
    if let Some(program) = paid {
        // Each program reads its own steps' results.
        let _references = crate::references::install(
            block.installed,
            block.refs,
            &face.result.lines[block.block].node_starts,
        );
        lower_spell_program(effects, branch(true), face, block, &site, program)?;
    }
    Ok(false)
}

fn lower_spell_program(
    effects: &[ast::Sentence],
    branch: Option<branched::Branch>,
    face: &FaceCtx<'_>,
    block: &BlockCtx<'_>,
    site: &control::Site<'_>,
    program: &mut SpellProgram,
) -> Result<(), Failure> {
    let peeled = control::peel_branch(effects, branch)?;
    if branch.is_some() && peeled.sentences.is_empty() {
        return Ok(());
    }
    let refs = face.resolution.block_refs(block.block)?;
    let counted = control::counted_operand(refs)?;
    let binding = counted.map(|path| block.vars.bind_named(path));
    let base = lower_controlled(
        program,
        // CR 115.3: each printed block announces its own target occurrences.
        &mut BTreeMap::new(),
        &peeled,
        site,
        |program, slots, sentences| {
            append_effects(
                program,
                sentences,
                face.label_base + block.block,
                slots,
                Context::Spell,
                Scope::default(),
                block.vars,
            )
        },
    )?;
    if let Some((path, binding)) = counted.zip(binding) {
        if !peeled.is_plain() {
            return Err(unsupported("compose.control", "conditional_count"));
        }
        control::bind_snapshot(&mut program.instructions, base, path, binding.id())?;
    }
    control::capture_scope(refs, &program.instructions, base)?;
    control::admitted(
        &peeled,
        &program.instructions,
        base,
        &control_env(
            Context::Spell,
            FunctioningZone::Stack,
            &program.targets,
            None,
        ),
    )?;
    Ok(())
}

pub(super) fn lower_loyalty_block(
    ability: &ast::AbilityLoyalty,
    face: &FaceCtx<'_>,
    block: &BlockCtx<'_>,
    definition: &mut Definition,
    labels: &mut SourceLabels,
) -> Result<(), Failure> {
    let ast::AbilityLoyalty {
        cost,
        effects,
        restriction,
        cost_modifications,
        permission,
    } = ability;
    check_block_fields(&[
        ("restriction", restriction.is_some()),
        ("costModifications", cost_modifications.is_some()),
        ("permission", permission.is_some()),
    ])?;
    // CR 606.4: the printed loyalty change is the sole cost, and CR 107.3a:
    // a [-X] cost announces X on activation.
    let text = &face.result.lines[block.block].text;
    let ast::AbilityLoyaltyCost { sign, amount } = &**cost;
    let sign = match **sign {
        ast::AbilityLoyaltyCostSign::N1 => 1,
        ast::AbilityLoyaltyCostSign::Minus1 => -1,
        ast::AbilityLoyaltyCostSign::N0 => 0,
    };
    use ast::AbilityLoyaltyCostAmount as Amount;
    let printed_cost = match (sign, &**amount) {
        (1, Amount::Number(n)) if *n > 0 => format!("+{n}"),
        (-1, Amount::Number(n)) if *n > 0 => format!("-{n}"),
        (-1, Amount::X) => "-X".to_owned(),
        (0, Amount::Number(0)) => "0".to_owned(),
        _ => return Err(unsupported("compose.cost", "unsupported loyalty cost")),
    };
    if face.kind != CardKind::Planeswalker
        || text.split_once(": ").map(|(cost, _)| cost) != Some(printed_cost.as_str())
    {
        return Err(unsupported(
            "compose.cost",
            "printed loyalty cost differs from the AST",
        ));
    }
    let peeled = control::peel(effects)?;
    let lower = |sentences: &[ast::Sentence]| -> Result<SpellProgram, Failure> {
        direct_sentences(sentences)?;
        let mut program = SpellProgram::instructions(SpellTiming::MainPhase);
        append_effects(
            &mut program,
            sentences,
            block.block,
            &mut BTreeMap::new(),
            Context::Activated,
            Scope::default(),
            block.vars,
        )?;
        Ok(program)
    };
    let mut program = lower(&peeled.sentences)?;
    let site = control::Site {
        resolution: face.resolution,
        index: block.block,
        typed: &face.typed_blocks[block.block],
        context: Context::Activated,
        optional_sentence: false,
        vars: block.vars,
        trigger: None,
        targets: &[],
    };
    let instructions = (&mut program.instructions, &program.targets[..]);
    control::apply(&peeled, &site, instructions, 0, |prefix| {
        Ok(lower(prefix)?.instructions)
    })?;
    control::admitted(
        &peeled,
        &program.instructions,
        0,
        &control_env(
            Context::Activated,
            FunctioningZone::Battlefield,
            &program.targets,
            None,
        ),
    )?;
    definition.activated.push(ActivatedAbility {
        keyword: None,
        name: None,
        modal: None,
        cost_changes: vec![],
        functioning_zone: FunctioningZone::Battlefield,
        restriction: None,
        price: CostTerm::Loyalty {
            up: sign > 0,
            n: match **amount {
                Amount::Number(n) => kir::CostN::of(n),
                Amount::X => kir::CostN::X,
            },
        }
        .into(),
        program,
    });
    labels.activated.push(block.label);
    Ok(())
}

/// Returns `Ok(true)` when the block finished early (modal or conditional
/// mana ability) before the shared post-block checks.
pub(super) fn lower_activated_block(
    ability: &ast::AbilityActivated,
    face: &FaceCtx<'_>,
    block: &BlockCtx<'_>,
    definition: &mut Definition,
    labels: &mut SourceLabels,
) -> Result<bool, Failure> {
    let line = &face.result.lines[block.block];
    let printed = costs::PrintedCosts::outer(line, &face.typed_blocks[block.block])?;
    let [ast::Cost::Choice(choice)] = ability.costs.as_slice() else {
        return lower_priced(ability, printed, face, block, definition, labels);
    };
    // CR 118.12b, 602.1a: "{3}, {T} or {U}, {T}: ..." does the same for either
    // cost, so its player sees one ability for each.
    let mut rest = line.text.as_str();
    let mut early = false;
    for (at, costs) in choice.options.iter().enumerate() {
        let end = if at + 1 < choice.options.len() {
            " or "
        } else {
            ": "
        };
        let mismatch = || unsupported("compose.cost", "printed cost differs from the AST");
        let (text, after) = rest.split_once(end).ok_or_else(mismatch)?;
        rest = after;
        let text = format!("{text}: ");
        let printed = costs::PrintedCosts {
            text: &text,
            original: costs,
            ..printed
        };
        let mut ability = ability.clone();
        ability.costs.clone_from(costs);
        early |= lower_priced(&ability, printed, face, block, definition, labels)?;
    }
    Ok(early)
}

fn lower_priced(
    ability: &ast::AbilityActivated,
    printed_costs: costs::PrintedCosts<'_>,
    face: &FaceCtx<'_>,
    block: &BlockCtx<'_>,
    definition: &mut Definition,
    labels: &mut SourceLabels,
) -> Result<bool, Failure> {
    let idx = block.block;
    let label = block.label;
    let adds_mana = adds_mana(&face.typed_blocks[idx])?;
    let ast::AbilityActivated {
        ability_word: word,
        restriction,
        costs,
        effects,
        cost_modifications,
        variable_constraints,
        variable_definitions,
        payment_restriction,
        keyword,
        permission,
    } = ability;
    check_block_fields(&[
        ("variableConstraints", variable_constraints.is_some()),
        ("variableDefinitions", variable_definitions.is_some()),
        ("permission", permission.is_some()),
    ])?;
    ability_word(word, &face.result.lines[idx].text)?;
    let spend_only = (payment_restriction.as_deref())
        .map(turn_facts::spend_only)
        .transpose()?;
    let stacked = !adds_mana && !modal::declared(effects);
    if spend_only.is_some_and(|only| !only.on_x || !stacked) {
        return Err(unsupported("compose.block", "payment restriction"));
    }
    let mut cost_changes = cost_modifications
        .iter()
        .flatten()
        .map(activation_cost_change)
        .collect::<Result<Vec<_>, _>>()?;
    // CR 702.193b: "If it entered this turn, this ability costs [this
    // permanent's mana cost] less to activate."
    if *keyword == Some(ast::AbilityActivatedKeyword::PowerUp) {
        cost_changes.push(kir::CostChange {
            by: kir::ManaChange::Reduce {
                mana: ManaCost::default(),
                floor: false,
                colored_only: false,
            },
            own_mana_cost: true,
            for_each: None,
            when: Some(kir::Cond::source_entered()),
            targets: None,
        });
    }
    let printed_restriction = restriction.as_deref();
    let (timing, restriction) =
        activation_restrictions::lower(*keyword, printed_restriction, &|path| {
            face.resolution.control_player(
                idx,
                &face.typed_blocks[idx],
                path,
                Context::Activated,
                |_| None,
            )
        })?;
    let keyword = keyword.and_then(|k| KeywordAbility::named(k.as_str()));
    // The whole ability as one that uses the stack.
    let whole = |peeled: &control::Peeled<'_>| -> Result<ActivatedAbility, Failure> {
        let lower = |sentences: &[ast::Sentence]| {
            activation(costs, sentences, timing, idx, printed_costs, block.vars)
        };
        let mut ability = lower(&peeled.sentences)?;
        let site = control::Site {
            resolution: face.resolution,
            index: idx,
            typed: &face.typed_blocks[idx],
            context: Context::Activated,
            optional_sentence: false,
            vars: block.vars,
            trigger: None,
            targets: &[],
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
                Context::Activated,
                ability.functioning_zone,
                &ability.program.targets,
                None,
            ),
        )?;
        Ok(ability)
    };
    // CR 602.2b, 700.2: the stack routes choose modes as
    // the ability is activated.
    if modal::declared(effects) {
        if !cost_changes.is_empty() {
            return Err(unsupported("compose.block", "modal activation cost change"));
        }
        let line = &face.result.lines[idx];
        let site = control::Site {
            resolution: face.resolution,
            index: idx,
            typed: &face.typed_blocks[idx],
            context: Context::Activated,
            optional_sentence: false,
            vars: block.vars,
            trigger: None,
            targets: &[],
        };
        let (mut ability, modal) = modal::lower_ability(
            effects,
            line,
            modal::Header::Activated,
            &site,
            whole,
            None,
            |a: &mut ActivatedAbility| &mut a.program,
        )?;
        if face.spell_kind {
            return Err(unsupported(
                "compose.block",
                "battlefield activation on a spell card",
            ));
        }
        ability.restriction = restriction;
        ability.keyword = keyword;
        ability.name = shown_name(word, ability.functioning_zone);
        ability.modal = Some(modal);
        labels.activated.push(label);
        definition.activated.push(ability);
        printed::choices_printed(
            &line.text,
            &face.typed_blocks[idx],
            block.segments,
            &face.result.lines[idx].node_starts,
        )?;
        return Ok(true);
    }
    if adds_mana
        && let Some(mana) = conditional_mana::lower(effects, costs, idx, &|path| {
            face.resolution.control_player(
                idx,
                &face.typed_blocks[idx],
                path,
                Context::Activated,
                |_| None,
            )
        })?
    {
        if face.spell_kind
            || restriction.is_some()
            || !cost_changes.is_empty()
            || kir::mana_ability_tiers(&mana).is_err()
        {
            return Err(conditional_mana::reject());
        }
        labels.mana.push(label);
        definition.mana_abilities.push(mana);
        return Ok(true);
    }
    let lower_all = |effects: &[ast::Sentence]| {
        let mut ability = whole(&control::peel(effects)?)?;
        if block.producer {
            linked_exile::mark_producer(&mut ability.program.instructions)?;
        }
        Ok(ability)
    };
    // CR 605.1a: nor is one whose cost moves a card from a library.
    let mills = costs
        .iter()
        .any(|cost| matches!(cost, ast::Cost::Mill(_)) || costs::exile_top(cost).is_some());
    let mana = if adds_mana && !mills {
        mana_steps::split(effects, &lower_all)?
    } else {
        mana_steps::Block::Stack(lower_all(effects)?)
    };
    let (adding, then) = match &mana {
        mana_steps::Block::Stack(ability) => {
            let mut ability = ability.clone();
            if face.spell_kind && ability.functioning_zone == FunctioningZone::Battlefield {
                return Err(unsupported(
                    "compose.block",
                    "battlefield activation on a spell card",
                ));
            }
            ability.restriction = restriction;
            ability.keyword = keyword;
            ability.name = shown_name(word, ability.functioning_zone);
            ability.cost_changes = cost_changes;
            if let Some(mana) = (ability.price.0.iter_mut()).find_map(|cost| cost.mana.as_mut()) {
                mana.x_from = spend_only;
            }
            labels.activated.push(label);
            definition.activated.push(ability);
            return Ok(false);
        }
        mana_steps::Block::Plain => (&effects[..], None),
        mana_steps::Block::Mana(adding, then) => (&adding[..], Some(then.clone())),
    };
    // CR 605.1a, 605.3b: a mana ability has its own form.
    if !cost_changes.is_empty() {
        return Err(unsupported("compose.block", "mana ability cost change"));
    }
    if face.spell_kind {
        return Err(unsupported("restriction", "mana ability on a spell card"));
    }
    let peeled = control::peel(adding)?;
    if !peeled.is_plain() {
        return Err(unsupported("mana.activation", "unsupported mana control"));
    }
    let mana = lower_mana_ability(
        costs,
        &peeled.sentences,
        activation_restrictions::mana_gate(printed_restriction, timing, restriction),
        then,
        idx,
        Some(definition.triggered.len() as u32),
    )?
    .ok_or_else(|| unsupported("mana.activation", "unproved mana production"))?;
    if mana.cost().terms.things().is_some() {
        costs::printed(costs, printed_costs)?;
    }
    // CR 603.7a: the rider's delayed trigger is carried on the face at the
    // index the spend rule names.
    if let Some(rider) = spend_trigger_rider(&peeled.sentences) {
        let trigger = crate::rules::lower_spend_trigger(rider, idx)?;
        labels.triggered.push(label);
        definition.triggered.push(trigger);
    }
    labels.mana.push(label);
    definition.mana_abilities.push(mana);
    Ok(false)
}

pub(super) fn lower_additional_cost_block(
    ability: &ast::AbilityAdditionalCost,
    face: &FaceCtx<'_>,
    block: &BlockCtx<'_>,
    definition: &mut Definition,
) -> Result<(), Failure> {
    let line = &face.result.lines[block.block].text;
    ability_word(&ability.ability_word, line)?;
    if definition.spell.is_none() {
        return Err(unsupported("additional-cost", "source"));
    }
    let options = costs::spell_additional(ability, line, definition)?;
    definition.cast_options.extend(options);
    Ok(())
}
