use super::*;

type DeferredX<'a> = (&'a ast::Amount, Failure);

/// Resolves the sentence's X binding (`bound` and any deferred `result_x`)
/// and validates reread stability.
fn resolve_sentence_x<'a>(
    cx: &mut StepCx<'_>,
    sentence: &'a ast::Sentence,
    x_readers: &[bool],
) -> Result<(Option<Amount>, Option<DeferredX<'a>>), Failure> {
    let bound = sentence_x(cx, sentence);
    // CR 608.2c, 608.2h: an X that counts an earlier step's result
    // ("where X is the number of creatures destroyed this way") is
    // read by each later step that prints it.
    let (bound, result_x) = match bound {
        Ok(bound) => (bound, None),
        Err(failure) => match (
            sentence.bindings.as_deref(),
            x_readers.iter().rposition(|r| *r),
        ) {
            (Some([binding]), Some(_)) => (None, Some((&*binding.value, failure))),
            _ => return Err(failure),
        },
    };
    // CR 107.3: an X this sentence reads from its optional payment is the
    // number the payment keeps.
    let bound = match bound {
        None if result_x.is_none()
            && x_readers.contains(&true)
            // CR 603.12: "When you do" is an ability of its own, which has
            // that X as a spell has its announced one.
            && !matches!(
                sentence.steps.as_slice(),
                [ast::Effect::CreateReflexiveTrigger(_)]
            ) =>
        {
            crate::references::kept_x(sentence).map(|id| Amount::Var {
                of: Ref::kept(id, kir::StepRole::Amount),
            })
        }
        bound => bound,
    };
    // CR 107.3, 118.12a: an X only the sentence's "unless pays {X}"
    // reads goes to that payment.
    if let Some(x) = &bound
        && !(x_readers.iter().all(|reads| !reads)
            && crate::references::defer_x_to_payment(sentence, x))
    {
        stable_rereads(&sentence.steps, x_readers, x)?;
    }
    Ok((bound, result_x))
}

/// CR 701.47a: creation, choice, counters and the additive type change
/// occur during one resolution.
fn lower_amass(
    cx: &mut StepCx<'_>,
    s: &ast::Effect,
    amass: &ast::EffectAmass,
    reads_step: bool,
    bound: Option<&Amount>,
    result_x: Option<&DeferredX<'_>>,
) -> Result<[Instruction; 2], Failure> {
    reads_only(s, &["subtype", "amount"])?;
    // CR 701.47a, 608.2h: the shared step reader, so "amass X,
    // where X is ..." reads the sentence's bound X once.
    if reads_step {
        if let Some((_, original)) = result_x {
            return Err(original.clone());
        }
        cx.x = bound.cloned();
    }
    let amount = cx.number(&amass.amount)?;
    if cx.x.is_some() && !cx.x_consumed {
        return Err(unsupported("bindings", "unconsumed count binding"));
    }
    let subtype = kir::CreatureType::from_name(&amass.subtype)
        .ok_or_else(|| step("amass", "creature-subtype"))?;
    let player = PlayerExpr::you(cx.context);
    let armies = kir::SetExpr::Matching {
        zone: kir::ZoneExpr::Battlefield,
        filter: kir::Pred(vec![
            kir::Atom::Type {
                kind: CardKind::Creature,
            },
            kir::Atom::Subtype {
                subtype: "Army".into(),
            },
            kir::Atom::ControlledBy {
                player: player.clone(),
            },
        ]),
    };
    let army = cx.vars.bind();
    let chosen = kir::SetExpr::Pool {
        pool: kir::Ref::BoundVar { id: army.id() },
    };
    let source_block = cx.source_block;
    Ok([
        Instruction::Kernel {
            source_block,
            node: kir::Node::If {
                condition: kir::Cond::Not {
                    condition: Box::new(kir::Cond::Exists {
                        set: armies.clone(),
                    }),
                },
                then: Box::new(kir::Node::Do(Verb::CreateTokens {
                    controller: player,
                    parts: vec![kir::TokenPart {
                        count: Amount::fixed(1),
                        token: kir::TokenSpec::Recipe(TokenRecipe::creature(
                            vec![Color::B],
                            vec![subtype.name().into(), "Army".into()],
                            0.into(),
                            0.into(),
                        )),
                    }],
                    tapped: false,
                    attacking: None,
                    counters: vec![],
                    attached: None,
                })),
                otherwise: None,
            },
        },
        Instruction::Kernel {
            source_block,
            node: kir::Node::Choose {
                var: army.id(),
                chooser: kir::ChoiceBy::decision(PlayerExpr::you(cx.context)),
                domain: kir::ChoiceDomain::Objects {
                    set: armies,
                    minimum: Amount::fixed(1),
                    maximum: Amount::fixed(1),
                    together: None,
                },
                body: Box::new(kir::Node::Seq(vec![
                    kir::Node::Do(Verb::put_counters(
                        chosen.clone(),
                        kir::CounterKind::PlusOnePlusOne,
                        amount,
                    )),
                    kir::Node::Do(continuous::effect(
                        chosen,
                        vec![kir::Change::Subtypes {
                            op: kir::ChangeOp::Add,
                            family: kir::SubtypeFamily::Creature,
                            subtypes: kir::SubtypesValue::list([subtype.name()]),
                        }],
                        kir::Until::Indefinite,
                    )),
                ])),
                keep: None,
            },
        },
    ])
}

fn push_step_instruction(
    program: &mut SpellProgram,
    s: &ast::Effect,
    instruction: Instruction,
) -> Result<(), Failure> {
    let Instruction::Kernel { node, .. } = &instruction;
    if kir::reads_past(node)
        && match s {
            ast::Effect::ModifyCharacteristics(m) => m.stated_as.is_some(),
            ast::Effect::SetPt(m) => m.duration.is_none(),
            _ => false,
        }
    {
        continuous::on_entry(program, instruction)?;
    } else {
        program.instructions.push(instruction);
        crate::references::lowered(s, program.instructions.len() - 1);
    }
    Ok(())
}

pub(crate) fn append_spell_effects(
    program: &mut SpellProgram,
    effects: &[ast::Sentence],
    block: usize,
    slots: &mut BTreeMap<String, u32>,
    scope: impl Into<Scope>,
    context: Context,
    vars: &VarIds,
) -> Result<(), Failure> {
    let scope = scope.into();
    if effects.is_empty() {
        return Err(unsupported("abilities.effects", "empty spell effects"));
    }
    let source_block = source_block(block)?;
    // CR 701.20a, 701.20e: an inspection's id is held for the rest of the
    // block, whose readers fold into its body.
    let _inspections = vars.scope();
    let mut sentences = effects.iter().peekable();
    let mut declared = declaration::announce(
        &mut StepCx::new(program, slots, scope, context, source_block, vars),
        &mut sentences,
    )?;
    while let Some(sentence) = sentences.next() {
        if sentence.condition.is_some() || sentence.condition_kind.is_some() {
            return Err(unsupported(
                "effects.condition",
                "unconsumed conditional instruction",
            ));
        }
        let chosen;
        let sentence = match declared {
            Some(object) if target_group::names_chosen(sentence, object) => {
                chosen = target_group::announce_chosen(sentence, object);
                declared = None;
                &chosen[0]
            }
            _ => sentence,
        };
        if sentence.steps.is_empty() {
            return Err(invalid("effects.steps", "empty instruction group"));
        }
        lower_sentence_steps(
            program,
            effects,
            sentence,
            &mut sentences,
            block,
            source_block,
            slots,
            scope,
            context,
            vars,
        )?;
    }
    // A declaration no instruction announced (a measured prefix) leaves its
    // slots unbound; the target proof then rejects the block (CR 601.2c).
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn lower_sentence_steps<'a>(
    program: &mut SpellProgram,
    effects: &'a [ast::Sentence],
    sentence: &ast::Sentence,
    sentences: &mut std::iter::Peekable<std::slice::Iter<'a, ast::Sentence>>,
    block: usize,
    source_block: u32,
    slots: &mut BTreeMap<String, u32>,
    scope: Scope,
    context: Context,
    vars: &VarIds,
) -> Result<(), Failure> {
    let x_readers: Vec<bool> = sentence.steps.iter().map(reads_x).collect();
    let (bound, result_x) = resolve_sentence_x(
        &mut StepCx::new(program, slots, scope, context, source_block, vars),
        sentence,
        &x_readers,
    )?;
    let reads = |range| {
        (bound.is_some() || result_x.is_some())
            && x_readers
                .get(range)
                .is_some_and(|r: &[bool]| r.contains(&true))
    };
    let member_sequence = card_result::member_quantity_sequence(sentence);
    let mut members = None;
    let mut deferred_x: Option<Amount> = None;
    let mut at = 0;
    while let Some(s) = sentence.steps.get(at) {
        let mut cx = StepCx::new(program, slots, scope, context, source_block, vars);
        let taken = piles::lower(
            &mut cx,
            s,
            sentence,
            at,
            sentences,
            |branch, slots, effects| {
                append_spell_effects(branch, effects, block, slots, scope, context, vars)
            },
        )?;
        if taken > 0 {
            at += taken;
            continue;
        }
        if let Some((range, subjects)) = &member_sequence
            && at == *range.start()
        {
            let players = cx.doer(subjects[0])?;
            let member = vars.bind();
            for who in subjects {
                let path = crate::references::player_path(who)
                    .ok_or_else(|| operand("ref", "member_unplaced"))?;
                member.name(&path);
            }
            members = Some((players, member, cx.program.instructions.len()));
        }
        // CR 701.23a, 701.24a: a search run spans its reveal, move and
        // shuffle steps. Only its count ("up to X ...") reads a bound X.
        if matches!(s, ast::Effect::Search(_)) {
            if reads(at..at + 1) {
                cx.x = match &result_x {
                    // CR 608.2h: read once, as the search begins.
                    Some((value, original)) => {
                        Some(cx.number(value).map_err(|_| original.clone())?)
                    }
                    None => bound.clone(),
                };
            }
            let consumed = search_run::lower(&mut cx, sentence, at, sentences)?;
            if (cx.x.is_some() && !cx.x_consumed) || reads(at + 1..at + consumed) {
                return Err(unsupported("bindings", "unconsumed count binding"));
            }
            at += consumed;
            continue;
        }
        // CR 705.1-705.2: a flip's printed outcomes lower inside the
        // coin's scope, each as its own sentences.
        if matches!(s, ast::Effect::FlipCoin(_)) {
            let last = at + 1 == sentence.steps.len() && sentences.peek().is_none();
            if reads(at..at + 1) {
                return Err(unsupported("bindings", "unconsumed count binding"));
            }
            let _names = vars.names.scope();
            let instruction = coin::lower(&mut cx, s, last, |branch, slots, effects| {
                append_spell_effects(branch, effects, block, slots, scope, context, vars)
            })?;
            program.instructions.push(instruction);
            crate::references::lowered(s, program.instructions.len() - 1);
            at += 1;
            continue;
        }
        // CR 608.2c, 608.2f: a loop whose body has sentences of its own.
        if let ast::Effect::ForEach(e) = s
            && (for_each::by_member(e).is_some() || for_each::by_player(e).is_some())
        {
            if reads(at..at + 1) {
                return Err(unsupported("bindings", "unconsumed count binding"));
            }
            let _names = vars.names.scope();
            let body = |p: &mut _, slots: &mut _, effects: &[_]| {
                append_spell_effects(p, effects, block, slots, scope, context, vars)
            };
            let instruction = match (for_each::by_member(e), for_each::by_player(e)) {
                (Some(each), _) => for_each::members(&mut cx, each, &e.effects, body)?,
                (_, Some(who)) => for_each::per_player(&mut cx, who, &e.effects, body)?,
                _ => unreachable!("a loop's domain"),
            };
            program.instructions.push(instruction);
            crate::references::lowered(s, program.instructions.len() - 1);
            at += 1;
            continue;
        }
        if let ast::Effect::VillainousChoice(faced) = s {
            reads_only(s, &["who", "options"])?;
            if reads(at..at + 1) {
                return Err(unsupported("bindings", "unconsumed count binding"));
            }
            let _names = vars.names.scope();
            let instruction = choices::faced(&mut cx, faced, |branch, slots, effects| {
                append_spell_effects(branch, effects, block, slots, scope, context, vars)
            })?;
            program.instructions.push(instruction);
            crate::references::lowered(s, program.instructions.len() - 1);
            at += 1;
            continue;
        }
        // CR 608.2d: the later sentences of the block read each word.
        if let ast::Effect::ChooseFriendOrFoe(choice) = s {
            reads_only(s, &["who", "players"])?;
            if at + 1 != sentence.steps.len() || reads(at..at + 1) {
                return Err(step("choose-friend-or-foe", "following_steps"));
            }
            let rest = &effects[effects.len() - sentences.len()..];
            sentences.by_ref().for_each(drop);
            let _names = vars.names.scope();
            let instruction =
                choices::friend_or_foe(&mut cx, choice, rest, |branch, slots, effects| {
                    append_spell_effects(branch, effects, block, slots, scope, context, vars)
                })?;
            program.instructions.push(instruction);
            crate::references::lowered(s, program.instructions.len() - 1);
            at += 1;
            continue;
        }
        // CR 101.4: the later sentences act on what was chosen in secret.
        if let ast::Effect::ChooseOption(choice) = s
            && choice.secret.is_some()
        {
            reads_only(s, &["who", "options", "secret"])?;
            if at + 1 != sentence.steps.len() || reads(at..at + 1) {
                return Err(step("secret-choice", "following_steps"));
            }
            let rest = &effects[effects.len() - sentences.len()..];
            sentences.by_ref().for_each(drop);
            let _names = vars.names.scope();
            let instruction = choices::secret(&mut cx, choice, rest, |branch, slots, effects| {
                append_spell_effects(branch, effects, block, slots, scope, context, vars)
            })?;
            program.instructions.push(instruction);
            crate::references::lowered(s, program.instructions.len() - 1);
            at += 1;
            continue;
        }
        // CR 701.38a: a vote encloses every later sentence of its
        // block, the readers of its tally.
        if matches!(s, ast::Effect::Vote(_)) {
            if at + 1 != sentence.steps.len() || reads(at..at + 1) {
                return Err(step("vote", "following_steps"));
            }
            let rest = &effects[effects.len() - sentences.len()..];
            sentences.by_ref().for_each(drop);
            let _names = vars.names.scope();
            let instruction = vote::lower(&mut cx, s, rest, |branch, slots, effects| {
                append_spell_effects(branch, effects, block, slots, scope, context, vars)
            })?;
            program.instructions.push(instruction);
            crate::references::lowered(s, program.instructions.len() - 1);
            at += 1;
            continue;
        }
        // CR 706.3a: a roll's result table lowers inside the die's
        // scope, each row as its own sentences.
        if matches!(s, ast::Effect::RollDice(roll) if roll.table.is_some()) {
            let last = at + 1 == sentence.steps.len() && sentences.peek().is_none();
            if reads(at..at + 1) {
                return Err(unsupported("bindings", "unconsumed count binding"));
            }
            let _names = vars.names.scope();
            let instruction = random::table(&mut cx, s, last, |branch, slots, effects| {
                append_spell_effects(branch, effects, block, slots, scope, context, vars)
            })?;
            program.instructions.push(instruction);
            crate::references::lowered(s, program.instructions.len() - 1);
            at += 1;
            continue;
        }
        if let ast::Effect::Amass(amass) = s {
            let instructions = lower_amass(
                &mut cx,
                s,
                amass,
                reads(at..at + 1),
                bound.as_ref(),
                result_x.as_ref(),
            )?;
            program.instructions.extend(instructions);
            crate::references::lowered(s, program.instructions.len() - 1);
            at += 1;
            continue;
        }
        // CR 608.2c-d: a choice among a library prefix's inspected cards,
        // which the block's inspection fold gives its readers.
        if !reads(at..at + 1)
            && let Some(instructions) = selection::lower(&mut cx, s)?
        {
            program.instructions.extend(instructions);
            at += 1;
            continue;
        }
        // A number the sentence binds is read once for the whole group.
        let group_x = reads(at..at + 1).then(|| bound.clone()).flatten();
        cx.x = group_x;
        if (!reads(at..at + 1) || cx.x.is_some() && result_x.is_none())
            && let Some(instructions) = target_group::lower(&mut cx, s)?
        {
            if cx.x.is_some() && !cx.x_consumed {
                return Err(unsupported("bindings", "unconsumed count binding"));
            }
            let one = instructions.len() == 1;
            program.instructions.extend(instructions);
            if one {
                crate::references::lowered(s, program.instructions.len() - 1);
            }
            at += 1;
            continue;
        }
        // CR 701.35a: one announced permanent detained by two rule
        // changes on its one slot.
        if !reads(at..at + 1)
            && let ast::Effect::Detain(detain) = s
        {
            reads_only(s, &["what"])?;
            let instructions = combat::detain(&mut cx, &detain.what)?;
            program.instructions.extend(instructions);
            at += 1;
            continue;
        }
        let mut target_x = None;
        if reads(at..at + 1) {
            cx.x = match &result_x {
                Some((value, original)) => {
                    // Deferring only admits a binding that reads a result.
                    let targets = cx.program.targets.len();
                    match cx.number(value) {
                        Ok(amount)
                            if kir::amount_reads_past(&amount)
                                && !contains_x(&amount)
                                && cx.program.targets.len() == targets =>
                        {
                            Some(amount)
                        }
                        Err(_)
                            if cx.program.targets.len() == targets
                                && let Some((named, amount)) = own_target_stat(&cx, s, value) =>
                        {
                            target_x = Some((named, targets));
                            Some(amount)
                        }
                        _ => return Err(original.clone()),
                    }
                }
                None => bound.clone(),
            };
            // CR 107.3i, 608.2h: every reader of a deferred X reads the
            // number its first reader does.
            if let (Some((_, original)), Some(x)) = (&result_x, &cx.x) {
                match &deferred_x {
                    None => {
                        stable_rereads(&sentence.steps, &x_readers, x)?;
                        deferred_x = Some(x.clone());
                    }
                    Some(first) if first != x => return Err(original.clone()),
                    Some(_) => {}
                }
            }
        }
        if let ast::Effect::SetPt(setter) = s
            && let Some(next @ ast::Effect::ModifyCharacteristics(modify)) =
                sentence.steps.get(at + 1)
            && next
                .first_unread_field(&["what", "modifiers", "snapshot", "duration"])
                .is_none()
            && let Some(duration) = modify.duration.as_deref()
            && continuous::all_types_with_setter(setter, &modify.what, &modify.modifiers, duration)
        {
            let instruction = continuous::set_pt(&mut cx, setter, true)?;
            if cx.x.is_some() && !cx.x_consumed {
                return Err(unsupported("bindings", "unconsumed count binding"));
            }
            program.instructions.push(instruction);
            at += 2;
            continue;
        }
        // CR 701.20a, 401.4, 608.2c: a reveal "until" and the words after
        // it, in its sentence and the next ones, that move its cards.
        if !reads(at..sentence.steps.len())
            && let Some(put) = reveal::until_put(
                &mut cx,
                s,
                &sentence.steps[at + 1..],
                &sentences.clone().collect::<Vec<_>>(),
            )
        {
            let (instruction, taken) = put?;
            program.instructions.push(instruction);
            sentences.by_ref().take(taken).for_each(drop);
            at = sentence.steps.len();
            continue;
        }
        let taken = try_lower_resolution_choice(
            &mut cx,
            s,
            sentence,
            at,
            sentences,
            reads(at..at + 2),
            |branch, slots, effects| {
                append_spell_effects(branch, effects, block, slots, scope, context, vars)
            },
        )?;
        if taken > 0 {
            at += taken;
            continue;
        }
        // CR 614.15: an alternative lowers as though its original never
        // happened, since only one of them does; the original's own
        // instruction then precedes it again.
        if cx.x.is_none() && reads_x(s) && !matches!(s, ast::Effect::Variant104(_)) {
            cx.x = tap::result_x(&mut cx, s)?;
        }
        let original = set_aside_original(&mut cx, s);
        let instruction = lower_step(&mut cx, s);
        cx.program.instructions.extend(original);
        let instruction = instruction?;
        if cx.x.is_some() && !cx.x_consumed {
            return Err(unsupported("bindings", "unconsumed count binding"));
        }
        // The step announced exactly the target its X was read from.
        if let (Some((named, slot)), Some((_, original))) = (target_x, &result_x)
            && (cx.program.targets.len() != slot + 1
                || referent::resolve(&mut cx, named).ok()
                    != u32::try_from(slot)
                        .ok()
                        .map(|slot| Ref::Target { slot, member: None }))
        {
            return Err(original.clone());
        }
        let Instruction::Kernel { node, .. } = &instruction;
        let read = kir::past_reads(node).unwrap_or_default();
        push_step_instruction(program, s, instruction)?;
        if let Some((range, _)) = &member_sequence
            && at == *range.end()
        {
            let (players, member, start) = members.take().expect("started member sequence");
            // Its amount is what this member did, no earlier step's.
            let made: Vec<_> = (program.instructions[start..].iter())
                .filter_map(|Instruction::Kernel { node, .. }| node.kept())
                .collect();
            if read.is_empty()
                || !read
                    .iter()
                    .all(|of| of.kept_id().is_some_and(|id| made.contains(&id)))
            {
                return Err(operand("amount", "quantity_member_scope"));
            }
            let nodes = (program.instructions.drain(start..))
                .map(|Instruction::Kernel { node, .. }| node)
                .collect();
            crate::references::enclosed(start);
            program.instructions.push(Instruction::Kernel {
                node: kir::Node::ForEach {
                    var: member.id(),
                    over: kir::Domain::players(players),
                    body: Box::new(kir::Node::Seq(nodes)),
                },
                source_block,
            });
        }
        at += 1;
    }
    Ok(())
}

/// CR 601.2c, 608.2h: "put X +1/+1 counters on target creature, where X is
/// that creature's power": the stat of the target `step` announces itself,
/// and the mention that must name it once the step has lowered.
fn own_target_stat<'a>(
    cx: &StepCx<'_>,
    step: &ast::Effect,
    value: &'a ast::Amount,
) -> Option<(&'a ast::ObjectRef, Amount)> {
    let (named @ (ast::ObjectRef::It(_) | ast::ObjectRef::That(_)), stat) =
        crate::operands::measured_attribute(value)?
    else {
        return None;
    };
    if !crate::step_shape::is_evaluated(step) {
        return None;
    }
    let slot = u32::try_from(cx.program.targets.len()).ok()?;
    let object = Ref::Target { slot, member: None };
    Some((named, Amount::StatOf { object, stat }))
}

/// The original's own instruction, set aside while its printed "instead"
/// alternative `step` lowers (CR 614.15): the last instruction, when the
/// account placed `step` as an alternative and its original there.
fn set_aside_original(cx: &mut StepCx<'_>, step: &ast::Effect) -> Option<Instruction> {
    let path = crate::references::step_path(step)?;
    let original = format!("{}/original", path.strip_suffix("/instead/0")?);
    let at = crate::references::instruction_of(&original)?;
    if at + 1 != cx.program.instructions.len() {
        return None;
    }
    cx.program.instructions.pop()
}

/// CR 608.2c-d: scope each resolution choice to its own action. A "may" the
/// sentence control doesn't peel (a mode, a for-each body) is asked first.
pub(super) fn lower_step(cx: &mut StepCx<'_>, s: &ast::Effect) -> Result<Instruction, Failure> {
    let printed = s.modifiers();
    if printed.optional && !compose::control::asks_itself(s) {
        let decider = match printed.decided_by {
            Some(who) => cx.doer(who)?,
            None => PlayerExpr::you(cx.context),
        };
        let bare = crate::references::copied(s, s.take_offer().1);
        let Instruction::Kernel { node, source_block } = lower_step(cx, &bare)?;
        let node = compose::control::offer(cx.vars, decider, node)?;
        return Ok(Instruction::Kernel { node, source_block });
    }
    if let Some(instruction) = super::choices::tied(cx, s)? {
        return Ok(instruction);
    }
    let scope = cx.vars.scope();
    let outer = cx.choice.take();
    let instruction = lower_action(cx, s);
    let Some((var, chooser, domain)) = std::mem::replace(&mut cx.choice, outer) else {
        // Inspections intentionally hold their bindings for later steps.
        scope.hold();
        return instruction;
    };
    let Instruction::Kernel { node, source_block } = instruction?;
    Ok(Instruction::Kernel {
        source_block,
        node: kir::Node::Choose {
            var,
            chooser: kir::ChoiceBy::decision(chooser),
            domain,
            body: Box::new(node),
            keep: None,
        },
    })
}
