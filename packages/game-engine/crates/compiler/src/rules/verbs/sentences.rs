use super::*;

/// CR 107.3, 608.2h: resolve every X to its accounted origin. A fused
/// instruction must not silently exchange one producer for another.
fn calculation<'a>(
    cx: &mut StepCx<'_>,
    sentence: &'a ast::Sentence,
    uses: &[bool],
) -> Result<Option<Calculation<'a>>, Failure> {
    use crate::resolution::{Past, RefEntry, ResolvedRef};
    let mut origin = None;
    let mut conflict = false;
    let mut occurrences = 0;
    for (step, used) in sentence.steps.iter().zip(uses) {
        // Payments and created programs bind their own definitions. The
        // surrounding instruction does not consume those occurrences.
        if !used
            || references::printed_x(step).is_some()
            || matches!(step, ast::Effect::PreventDamage(p) if p.prevention.bindings.is_some())
            || matches!(
                step,
                ast::Effect::CreateReflexiveTrigger(_) | ast::Effect::CreateDelayedTrigger(_)
            )
        {
            continue;
        }
        step.visit_operands(|_, node| {
            if let ast::AbilityNode::Amount(x @ ast::Amount::X(_)) = node {
                occurrences += 1;
                if let Some(references::Resolved {
                    entry: RefEntry::Ref(row),
                }) = references::amount(x)
                {
                    conflict |= origin.as_ref().is_some_and(|prior| prior != &row.r#ref);
                    origin = Some(row.r#ref);
                }
            }
        });
    }
    if conflict {
        return Err(operand("amount", "ambiguous_x"));
    }
    let bindings = sentence.bindings.as_deref().unwrap_or_default();
    if let [binding] = bindings
        && let Some(time) = binding.as_of
    {
        // CR 601.2c–d, 602.2b: only a target bound or a division consumes
        // this snapshot. Announcing::knows audits the emitted expression.
        let matches_site = matches!(
            (time, cx.context),
            (ast::AnnouncementTime::Casting, Context::Spell)
                | (ast::AnnouncementTime::Activation, Context::Activated)
        );
        let announces = sentence.steps.iter().any(|step| {
            matches!(target_group::divided_total(step), Some(ast::Amount::X(_)))
                || target_group::field(&mut step.clone()).is_some_and(|object| {
                    matches!(
                        target_group::printed_count(object),
                        Some((ast::Amount::X(_), _, _))
                    )
                })
        });
        if !matches_site || occurrences != 1 || !announces {
            return Err(operand("bindings", "unavailable_snapshot"));
        }
        return Ok(Some(Calculation::printed(&binding.value, None)));
    }
    if let Some(printed) = crate::operands::printed_x(bindings)? {
        if !uses.contains(&true) {
            return Err(unsupported("bindings", "unused X"));
        }
        let path = sentence
            .steps
            .iter()
            .find_map(references::step_path)
            .and_then(|path| Some(format!("{}/bindings/0", path.rsplit_once("/steps/")?.0)));
        let shared = uses.iter().filter(|used| **used).count() > 1
            || path.as_deref().is_some_and(references::shared_number);
        return Ok(Some(Calculation::printed(
            printed,
            if shared {
                Some(path.ok_or_else(|| operand("bindings", "definition_path"))?)
            } else {
                None
            },
        )));
    }
    let (from, calculation) = match origin.as_deref() {
        Some(ResolvedRef::Past(Past::Number(path))) => (path, false),
        Some(ResolvedRef::BoundVar(var)) if var.id.ends_with("/bindings/0") => (&var.id, true),
        _ => return Ok(None),
    };
    if sentence
        .steps
        .iter()
        .any(|step| references::step_path(step).as_ref() == Some(from))
    {
        return Ok(None);
    }
    let index = named::instruction(cx, from).ok_or_else(|| operand("amount", "x_scope"))?;
    let Instruction::Kernel { node, .. } = &cx.program.instructions[index];
    if calculation
        && !matches!(node, kir::Node::Keep { node, .. } if matches!(**node, kir::Node::Read { .. }))
    {
        return Err(operand("amount", "x_scope"));
    }
    Ok(Some(Calculation::is(Amount::Var {
        of: Ref::kept(card_result::keep(cx, index), kir::StepRole::Amount),
    })))
}

/// CR 701.47a: creation, choice, counters and the additive type change
/// occur during one resolution.
fn lower_amass(
    cx: &mut StepCx<'_>,
    s: &ast::Effect,
    amass: &ast::EffectAmass,
) -> Result<[Instruction; 2], Failure> {
    reads_only(s, &["subtype", "amount"])?;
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
    sentence: &ast::Sentence,
    at: usize,
    instruction: Instruction,
) -> Result<(), Failure> {
    let s = &sentence.steps[at];
    let Instruction::Kernel { node, .. } = &instruction;
    if kir::reads_past(node)
        && match s {
            ast::Effect::ModifyCharacteristics(m) => m.stated_as.is_some(),
            ast::Effect::SetPt(m) => m.duration.is_none(),
            // CR 611.2e: coordinated statements of the same entrant's
            // abilities and types share the printed characteristic statement.
            ast::Effect::GainAbilities(g) if g.duration.is_none() => sentence.steps.iter().any(|other| {
                matches!(other, ast::Effect::ModifyCharacteristics(m) if m.stated_as.is_some()
                    && matches!(&*g.what, ast::EffectGainAbilitiesWhat::ObjectRef(what) if what == &m.what))
            }),
            _ => false,
        }
    {
        continuous::on_entry(program, instruction, at + 1 == sentence.steps.len())?;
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
    let base = program.instructions.len();
    let mut sentences = effects.iter().peekable();
    while let Some(sentence) = sentences.next() {
        if sentence.condition.is_some() || sentence.condition_kind.is_some() {
            return Err(unsupported(
                "effects.condition",
                "unconsumed conditional instruction",
            ));
        }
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
    // CR 608.2c: scope each referenced placement group over its readers.
    for step in effects.iter().flat_map(|s| &s.steps).rev() {
        if let ast::Effect::PutCounters(put) = step
            && let Some(path) = references::path(&put.on)
            && let Some(var) = vars.named(&path)
        {
            crate::compose::control::bind_snapshot(&mut program.instructions, base, &path, var)?;
        }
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
    let uses: Vec<_> = sentence.steps.iter().map(reads_x).collect();
    let bound = calculation(
        &mut StepCx::new(program, slots, scope, context, source_block, vars),
        sentence,
        &uses,
    )?;
    let reads = |range: std::ops::Range<usize>| {
        bound.is_some() && uses[range.start..range.end.min(uses.len())].contains(&true)
    };
    let mut at = 0;
    let mut start = program.instructions.len();
    let mut aside = SetAside::default();
    while at <= sentence.steps.len() {
        if let Some(x) = &bound {
            x.place(program, start, source_block, vars);
        }
        aside.at(&mut program.instructions, sentence.steps.get(at));
        let Some(s) = sentence.steps.get(at) else {
            break;
        };
        start = program.instructions.len();
        let mut cx = StepCx::new(program, slots, scope, context, source_block, vars);
        if reads(at..at + 1) {
            cx.x = bound.as_ref();
        }
        if declaration::declare(&mut cx, s)? {
            if cx.x.is_some() && !cx.x_consumed {
                return Err(unsupported("bindings", "unconsumed count binding"));
            }
            at += 1;
            continue;
        }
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
        // CR 705.1-705.2: a flip's printed outcomes lower inside the
        // coin's scope, each as its own sentences.
        if matches!(s, ast::Effect::FlipCoin(_)) {
            if reads(at..at + 1) {
                return Err(unsupported("bindings", "unconsumed count binding"));
            }
            let _names = vars.names.scope();
            let instruction = coin::lower(&mut cx, s, |branch, slots, effects| {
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
            if bound.is_some() {
                return Err(unsupported("bindings", "unconsumed count binding"));
            }
            let rest = later(
                sentence,
                at + 1,
                &effects[effects.len() - sentences.len()..],
            );
            sentences.by_ref().for_each(drop);
            let _names = vars.names.scope();
            let instruction =
                choices::friend_or_foe(&mut cx, choice, &rest, |branch, slots, effects| {
                    append_spell_effects(branch, effects, block, slots, scope, context, vars)
                })?;
            program.instructions.push(instruction);
            crate::references::lowered(s, program.instructions.len() - 1);
            at = sentence.steps.len();
            continue;
        }
        // CR 101.4: the later sentences act on what was chosen in secret.
        if let ast::Effect::ChooseOption(choice) = s
            && choice.secret.is_some()
        {
            reads_only(s, &["who", "options", "secret"])?;
            if bound.is_some() {
                return Err(unsupported("bindings", "unconsumed count binding"));
            }
            let rest = later(
                sentence,
                at + 1,
                &effects[effects.len() - sentences.len()..],
            );
            sentences.by_ref().for_each(drop);
            let _names = vars.names.scope();
            let instruction = choices::secret(&mut cx, choice, &rest, |branch, slots, effects| {
                append_spell_effects(branch, effects, block, slots, scope, context, vars)
            })?;
            program.instructions.push(instruction);
            crate::references::lowered(s, program.instructions.len() - 1);
            at = sentence.steps.len();
            continue;
        }
        // CR 701.38a: a vote encloses every later sentence of its
        // block, the readers of its tally.
        if matches!(s, ast::Effect::Vote(_)) {
            if bound.is_some() {
                return Err(unsupported("bindings", "unconsumed count binding"));
            }
            let rest = later(
                sentence,
                at + 1,
                &effects[effects.len() - sentences.len()..],
            );
            sentences.by_ref().for_each(drop);
            let _names = vars.names.scope();
            let instruction = vote::lower(&mut cx, s, &rest, |branch, slots, effects| {
                append_spell_effects(branch, effects, block, slots, scope, context, vars)
            })?;
            program.instructions.push(instruction);
            crate::references::lowered(s, program.instructions.len() - 1);
            at = sentence.steps.len();
            continue;
        }
        // CR 706.3a: a roll's result table lowers inside the die's
        // scope, each row as its own sentences.
        if matches!(s, ast::Effect::RollDice(roll) if roll.table.is_some()) {
            if reads(at..at + 1) {
                return Err(unsupported("bindings", "unconsumed count binding"));
            }
            let _names = vars.names.scope();
            let instruction = random::table(&mut cx, s, |branch, slots, effects| {
                append_spell_effects(branch, effects, block, slots, scope, context, vars)
            })?;
            program.instructions.push(instruction);
            crate::references::lowered(s, program.instructions.len() - 1);
            at += 1;
            continue;
        }
        if let ast::Effect::Amass(amass) = s {
            let instructions = lower_amass(&mut cx, s, amass)?;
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
        if let Some(instructions) = target_group::lower(&mut cx, s)? {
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
        let mut instruction = lower_step(&mut cx, s)?;
        if cx.x.is_some() && !cx.x_consumed {
            return Err(unsupported("bindings", "unconsumed count binding"));
        }
        // CR 611.2c: coordinated changes to one printed subject form
        // one effect. Capture before any part changes the selector's
        // membership. Both steps name that same result.
        let index = program.instructions.len().saturating_sub(1);
        if at > 0
            && let Instruction::Kernel {
                node: kir::Node::Do(Verb::Continuous(next)),
                ..
            } = &mut instruction
            && let Some(Instruction::Kernel {
                node: kir::Node::Do(Verb::Continuous(first)),
                ..
            }) = program.instructions.last_mut()
            && matches!(first.hold.what, SetExpr::Matching { .. })
            && first.hold == next.hold
            && references::shares_subject(&sentence.steps[at - 1], s, index)
        {
            first.changes.append(&mut next.changes);
            references::lowered(s, index);
        } else {
            push_step_instruction(program, sentence, at, instruction)?;
        }
        at += 1;
    }
    Ok(())
}

/// What the block says after step `at` of `sentence`, whose later sentences
/// are `sentences`.
fn later(
    sentence: &ast::Sentence,
    at: usize,
    sentences: &[ast::Sentence],
) -> crate::references::Copied<Vec<ast::Sentence>> {
    let steps = &sentence.steps[at..];
    let own = (!steps.is_empty()).then(|| compose::core_sentence(steps.to_vec(), None));
    let from = usize::from(own.is_some());
    let all: Vec<_> = own.into_iter().chain(sentences.iter().cloned()).collect();
    let mut copy = crate::references::Copied::new(all);
    for (index, step) in steps.iter().enumerate() {
        copy.register(step, |copy| &copy[0].steps[index]);
    }
    for (index, sentence) in sentences.iter().enumerate() {
        copy.register(sentence, |copy| &copy[from + index]);
    }
    copy
}

/// CR 614.15: only one of an original and its printed "instead" happens, so
/// the alternative lowers as though the original never did: its
/// instructions are nothing meanwhile.
#[derive(Default)]
struct SetAside {
    /// Where the steps of the open original began, and what it is part of.
    original: Option<(String, usize)>,
    /// Its instructions, from that place.
    instructions: Vec<Instruction>,
}

impl SetAside {
    /// Before `step`, or the end of the sentence, lowers.
    fn at(&mut self, instructions: &mut [Instruction], step: Option<&ast::Effect>) {
        let path = step.and_then(crate::references::step_path);
        let half = |whole: &str, half: &str| {
            (path.as_deref())
                .and_then(|path| path.strip_prefix(whole)?.strip_prefix(half))
                .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
        };
        if let Some((whole, start)) = &self.original {
            if half(whole, "/original") {
                return;
            }
            if half(whole, "/instead") {
                if self.instructions.is_empty() {
                    for instruction in &mut instructions[*start..] {
                        let Instruction::Kernel { source_block, .. } = *instruction;
                        let nothing = Instruction::Kernel {
                            node: kir::Node::Seq(vec![]),
                            source_block,
                        };
                        let original = std::mem::replace(instruction, nothing);
                        self.instructions.push(original);
                    }
                }
                return;
            }
            for (at, original) in self.instructions.drain(..).enumerate() {
                instructions[start + at] = original;
            }
            self.original = None;
        }
        if let Some((whole, rest)) =
            (path.as_deref()).and_then(|path| path.rsplit_once("/original"))
            && (rest.is_empty() || rest.starts_with("/sequence/"))
        {
            self.original = Some((whole.to_owned(), instructions.len()));
        }
    }
}

/// CR 608.2c-d: scope each resolution choice to its own action. A "may" the
/// sentence control doesn't peel (a mode, a for-each body) is asked first.
pub(super) fn lower_step(cx: &mut StepCx<'_>, s: &ast::Effect) -> Result<Instruction, Failure> {
    if cx.pick_player.is_none()
        && cx.group.is_none()
        && let Some(mut actions) = target_group::lower(cx, s)?
    {
        if actions.len() == 1 {
            return Ok(actions.remove(0));
        }
        return Ok(cx.act_node(kir::Node::Seq(
            actions
                .into_iter()
                .map(|Instruction::Kernel { node, .. }| node)
                .collect(),
        )));
    }
    lower_leaf(cx, s)
}

pub(super) fn lower_leaf(cx: &mut StepCx<'_>, s: &ast::Effect) -> Result<Instruction, Failure> {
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
