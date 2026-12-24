use super::super::branched::Branch;
use super::super::resolution_triggers::{Performed, performed_by_you};
use super::*;

/// CR 608.2c: a block's closing "[if C,] repeat this process [N times]",
/// which performs every earlier instruction of the block again.
pub(super) struct Repeat<'e> {
    /// The printed condition's path, the condition, and whether it is
    /// "unless".
    pub(super) condition: Option<(String, &'e ast::Condition, bool)>,
    /// "once" / "N times": the repeats after the first pass.
    pub(super) times: Option<i64>,
}

/// The closing sentence of `effects` when it is only "repeat this
/// process", which [`apply`] wraps around the block. "You may repeat
/// [this process] any number of times" is a chosen repeat
/// (`compose.control:repeat:chosen`); a repeat for each object, vote or
/// player, or for a duration, rejects as `repeat:<field>`.
fn repeat_tail<'e>(
    effects: &'e [ast::Sentence],
    root: &str,
) -> Result<(&'e [ast::Sentence], Option<Repeat<'e>>), Failure> {
    let Some((last, body)) = effects.split_last() else {
        return Ok((effects, None));
    };
    let [ast::Effect::RepeatProcess(repeat)] = last.steps.as_slice() else {
        return Ok((effects, None));
    };
    let ast::Sentence {
        condition,
        condition_kind,
        condition_position: None,
        otherwise: None,
        bindings,
        after_conditional: None,
        ..
    } = last
    else {
        return reject("repeat:sentence_shape");
    };
    if body.is_empty() || bindings.as_ref().is_some_and(|bound| !bound.is_empty()) {
        return reject("repeat:sentence_shape");
    }
    let ast::EffectRepeatProcess {
        optional,
        decided_by,
        starting_with,
        for_each,
        for_each_beyond,
        for_each_vote,
        duration,
        process: _,
        times,
    } = &**repeat;
    if optional.is_some()
        || decided_by.is_some()
        || matches!(
            times.as_deref(),
            Some(ast::EffectRepeatProcessTimes::AnyNumber)
        )
    {
        return reject("repeat:chosen");
    }
    if starting_with.is_some() || for_each.is_some() || for_each_beyond.is_some() {
        return reject("repeat:for_each");
    }
    if for_each_vote.is_some() {
        return reject("repeat:for_each_vote");
    }
    if duration.is_some() {
        return reject("repeat:duration");
    }
    let times = match times.as_deref() {
        None => None,
        Some(ast::EffectRepeatProcessTimes::Amount(amount)) => match amount.as_ref() {
            ast::Amount::Fixed(fixed) if fixed.value >= 1 => Some(fixed.value),
            _ => return reject("repeat:times"),
        },
        Some(_) => return reject("repeat:chosen"),
    };
    let condition = match (condition.as_deref(), condition_kind) {
        (None, None) => None,
        (Some(ast::Condition::Pays(_)), _) => return reject("repeat:condition"),
        (Some(condition), Some(kind)) => Some((
            format!("{root}/effects/{}/condition", body.len()),
            condition,
            *kind == ast::SentenceConditionKind::Unless,
        )),
        _ => return reject("condition_kind"),
    };
    Ok((body, Some(Repeat { condition, times })))
}

/// Peel every control construct off a block's printed sentences.
///
/// The printed sentences are borrowed: each core step is a copy registered
/// against its printed step, and its sentence's bindings against the
/// printed sentence's, so the block's account table answers for both
/// (`crate::references`).
pub(in super::super) fn peel(effects: &[ast::Sentence]) -> Result<Peeled<'_>, Failure> {
    peel_at(effects, "")
}

/// [`peel`] for one of a spell's two programs: what its cost decides is
/// printed text to keep whole or to leave out, not a condition.
pub(in super::super) fn peel_branch(
    effects: &[ast::Sentence],
    branch: Option<Branch>,
) -> Result<Peeled<'_>, Failure> {
    peel_capped(effects, "", None, branch)
}

/// [`peel`] for a triggered ability's own sentences, whose X the block may
/// cap (`capped_payment`).
pub(in super::super) fn peel_triggered(
    block: &ast::AbilityTriggered,
) -> Result<Peeled<'_>, Failure> {
    peel_capped(&block.effects, "", capped_payment(block), None)
}

/// [`peel`] for sentences at `root` in the block's tree: a quoted ability's
/// sentences are read where the static's account certified them.
pub(in super::super) fn peel_at<'e>(
    effects: &'e [ast::Sentence],
    root: &str,
) -> Result<Peeled<'e>, Failure> {
    peel_capped(effects, root, None, None)
}

fn peel_capped<'e>(
    effects: &'e [ast::Sentence],
    root: &str,
    cap: Option<(usize, &'e ast::Amount)>,
    branch: Option<Branch>,
) -> Result<Peeled<'e>, Failure> {
    let (effects, repeat) = repeat_tail(effects, root)?;
    if repeat.is_some() && effects.iter().any(|s| s.otherwise.is_some()) {
        return reject("repeat:sentence_shape");
    }
    if crate::rules::reveal::until_asks(effects) {
        direct_sentences(effects)?;
        return Ok(Peeled {
            sentences: crate::references::copied_sentences(effects, effects.to_vec()),
            wraps: vec![],
            repeat,
        });
    }
    let prefixes = prefix_inspections(effects);
    let mut sentences = Vec::with_capacity(effects.len());
    // Each core sentence's printed sentence, and each core step's printed
    // step, by core position.
    let mut printed_sentences = Vec::with_capacity(effects.len());
    let mut printed_steps = Vec::new();
    let mut wraps = Vec::new();
    let mut printed = effects.iter().enumerate().peekable();
    // The printed optional payment an "if you do/don't" sentence reads.
    let mut payment = None;
    // CR 701.38a: after a vote, every sentence reads its tally and lowers
    // inside it (`rules::verbs::vote`), keeping its own condition.
    let mut voted = false;
    // CR 608.2c: the wrap of the printed "if" that may govern the sentence
    // after it, and the first sentence it governs.
    let mut governor: Option<(usize, usize)> = None;
    while let Some((index, sentence)) = printed.next() {
        // CR 611.2e: peeling a test on the entrant off its characteristic
        // statement would make that change unconditional on the Move.
        if matches!(
            sentence.condition.as_deref(),
            Some(ast::Condition::IsFilter(_))
        ) && sentence
            .steps
            .iter()
            .any(|s| matches!(s, ast::Effect::ModifyCharacteristics(m) if m.stated_as.is_some()))
            && effects[..index].iter().flat_map(|s| &s.steps).any(
                |s| matches!(s, ast::Effect::MoveZone(m) if m.to.zone == ast::Zone::Battlefield),
            )
        {
            return reject("conditional_entry_characteristics");
        }
        if let Some((step, outcome, who)) =
            paid_sentence(sentence, printed.peek().map(|(_, next)| *next))
        {
            // CR 107.3: the "If you do" sentence reads the payment's X.
            if let Some(mut x) = pays_x(sentence, printed.peek().map(|(_, next)| *next)) {
                if let Some((_, maximum)) = cap.filter(|(at, _)| *at == index) {
                    x = PaymentX::Chosen {
                        maximum: Some(maximum),
                    };
                }
                crate::references::payment_binds_x(
                    format!("{root}/effects/{}", index + 1),
                    format!("{root}/effects/{index}/steps/0"),
                    x,
                );
            }
            payment = Some(Kind::Pays {
                path: format!("{root}/effects/{index}/steps/0"),
                step,
                outcome,
                reader: format!("{root}/effects/{}/condition", index + 1),
                who,
                otherwise: (printed.peek())
                    .and_then(|(_, next)| next.otherwise.as_deref())
                    .map(|other| other.on),
            });
            governor = None;
            continue;
        }
        let core_index = sentences.len();
        let ast::Sentence {
            condition,
            condition_kind,
            condition_position,
            steps: sentence_steps,
            otherwise,
            bindings,
            after_conditional,
        } = sentence;
        let governed = match governor.take() {
            Some((wrap, first)) => governs(effects, root, (first, index))?.then_some((wrap, first)),
            None if after_conditional.is_some() => return reject("afterConditional"),
            None => None,
        };
        let decided = branch
            .zip(condition.as_deref())
            .and_then(|(branch, condition)| branch.decides(condition))
            .map(|holds| holds != (*condition_kind == Some(ast::SentenceConditionKind::Unless)));
        let (condition, condition_kind, condition_position, sentence_steps, otherwise, list) =
            match (decided, otherwise) {
                (None, _) => (
                    condition,
                    condition_kind,
                    condition_position,
                    sentence_steps,
                    otherwise,
                    "steps",
                ),
                (Some(_), _) if payment.is_some() || voted => {
                    return reject("cost_program_shape");
                }
                (Some(true), _) => (&None, &None, &None, sentence_steps, &None, "steps"),
                (Some(false), Some(other))
                    if other.on != ast::SentenceOtherwiseOn::ConditionTrue =>
                {
                    (&None, &None, &None, &other.steps, &None, "otherwise/steps")
                }
                (Some(false), Some(_)) => return reject("otherwise:condition-true"),
                (Some(false), None) => continue,
            };
        let mut steps = Vec::with_capacity(sentence_steps.len());
        let peeled_wraps = wraps.len();
        // CR 608.2c-d: a test of the thing the sentence before it chose lowers
        // inside that choice (`rules::verbs::choices`), as printed.
        if payment.is_none()
            && !voted
            && governed.is_none()
            && index > 0
            && tests_chosen(&effects[index - 1], sentence)
        {
            let other = sentence.otherwise.as_deref();
            let printed_of = other.map_or(&[][..], |other| &other.steps);
            printed_steps.extend(
                (sentence.steps.iter().chain(printed_of).enumerate())
                    .map(|(j, step)| (core_index, j, step)),
            );
            printed_sentences.push(sentence);
            sentences.push(sentence.clone());
            continue;
        }
        // CR 118.12: a later sentence reads whether this one's required
        // action was taken.
        if required_action(sentence).is_some()
            && !matches!(condition.as_deref(), Some(ast::Condition::Pays(_)))
            && let Some((_, next)) = printed.peek()
            && next.condition.as_deref().and_then(decision_read).is_some()
            && decision_sentence(index + 1, |at| effects.get(at)) == Some(index)
        {
            wraps.push(Wrap {
                sentence: core_index,
                last: core_index,
                start: 0,
                end: 1,
                depth: 2,
                kind: Kind::Attempt {
                    path: format!("{root}/effects/{index}/steps/0"),
                },
            });
        }
        for (j, step) in sentence_steps.iter().enumerate() {
            peel_step(
                step,
                &format!("{root}/effects/{index}/{list}/{j}"),
                core_index,
                &mut steps,
                &mut wraps,
                &prefixes,
                branch,
            )?;
        }
        if let Some(other) = otherwise {
            if other.on == ast::SentenceOtherwiseOn::ConditionTrue {
                return reject("otherwise:condition-true");
            }
            if voted
                || condition.is_none()
                || *condition_kind != Some(ast::SentenceConditionKind::If)
                || steps.is_empty()
                || other.steps.is_empty()
            {
                return reject("otherwise:sentence_shape");
            }
            let split = steps.len();
            for (j, step) in other.steps.iter().enumerate() {
                peel_step(
                    step,
                    &format!("{root}/effects/{index}/otherwise/steps/{j}"),
                    core_index,
                    &mut steps,
                    &mut wraps,
                    &prefixes,
                    branch,
                )?;
            }
            // CR 608.2c: keep both printed lists intact even if one step
            // produces several instructions. A may belongs inside its list.
            for (start, end) in [(0, split), (split, steps.len())] {
                wraps.push(Wrap {
                    sentence: core_index,
                    last: core_index,
                    start,
                    end,
                    depth: 0,
                    kind: Kind::Branch,
                });
            }
        }
        // CR 608.2c-d: "you may choose a <value>. If you do, [step]": the
        // reader is the choice's own body, so it joins the choice's core
        // sentence and the may encloses both. The reader runs only when the
        // choice was made, and the choice lowers it inside its scope.
        if optional_value_choice(sentence)
            && let Some((next_index, next)) = printed.next_if(|(_, next)| choice_reader(next))
        {
            let may = wraps
                .iter()
                .rposition(|wrap| {
                    wrap.sentence == core_index && matches!(wrap.kind, Kind::Optional { .. })
                })
                .ok_or_else(|| unsupported("compose.control", "value_choice_may"))?;
            peel_step(
                &next.steps[0],
                &format!("{root}/effects/{next_index}/steps/0"),
                core_index,
                &mut steps,
                &mut wraps,
                &prefixes,
                branch,
            )?;
            wraps[may].end = steps.len();
        }
        // CR 603.12: a reflexive trigger here is the body of the payment
        // it follows. Otherwise "When you do" reads the action of the
        // one-step sentence printed just before it, whose result says
        // whether it was performed; any other preceding action rejects.
        // "When you [verb] a card this way" reads the one action of that
        // verb printed before it.
        let paid = matches!(payment, Some(Kind::Pays { .. }));
        if !paid
            && sentence
                .steps
                .iter()
                .any(|step| matches!(step, ast::Effect::CreateReflexiveTrigger(_)))
        {
            let producer = match reflexive_reader(sentence) {
                Some(Performed::Before) => index
                    .checked_sub(1)
                    .filter(|before| sole_action(&effects[*before], governed.is_some()))
                    .map(|before| (before, 0)),
                Some(Performed::ThisWay(verb)) => action_this_way(&effects[..index], verb),
                None => None,
            };
            let Some((before, step)) = producer else {
                return Err(unsupported(
                    "effects.steps",
                    "verb:create-reflexive-trigger:preceding_action",
                ));
            };
            crate::references::performed_reflexive(
                format!("{root}/effects/{index}/steps/0"),
                format!("{root}/effects/{before}/steps/{step}"),
            );
        }
        if voted {
            if wraps.len() != peeled_wraps || payment.is_some() {
                return reject("vote:reader_control");
            }
            if condition.is_some()
                && !matches!(condition.as_deref(), Some(ast::Condition::VoteResult(_)))
            {
                return reject("vote:reader_condition");
            }
            let (steps, printed): (Vec<_>, Vec<_>) = steps.into_iter().unzip();
            printed_steps.extend(
                printed
                    .into_iter()
                    .enumerate()
                    .map(|(j, step)| (core_index, j, step)),
            );
            printed_sentences.push(sentence);
            let mut core = core_sentence(steps, bindings.clone());
            core.condition = condition.clone();
            core.condition_kind = *condition_kind;
            sentences.push(core);
            continue;
        }
        voted = condition.is_none() && matches!(sentence_steps.last(), Some(ast::Effect::Vote(_)));
        if let Some((wrap, first)) = governed {
            wraps[wrap].last = core_index;
            wraps[wrap].end = steps.len();
            governor = Some((wrap, first));
        }
        // CR 608.2c: where the condition is printed does not change it.
        if let Some(kind) = payment.take() {
            governor = otherwise.is_none().then_some((wraps.len(), index));
            wraps.push(Wrap {
                sentence: core_index,
                last: core_index,
                start: 0,
                end: steps.len(),
                depth: 0,
                kind,
            });
        } else if let Some(condition) = condition.as_deref() {
            let condition_kind =
                condition_kind.ok_or_else(|| unsupported("compose.control", "condition_kind"))?;
            let unless = condition_kind == ast::SentenceConditionKind::Unless;
            let path = format!("{root}/effects/{index}/condition");
            let kind = match condition {
                ast::Condition::Pays(condition) => {
                    if !unless {
                        return reject("condition:pays");
                    }
                    if condition
                        .multiplier
                        .as_deref()
                        .is_some_and(|amount| !matches!(amount, ast::Amount::Count(_)))
                    {
                        return reject("payment_shape");
                    }
                    if bindings.as_ref().is_some_and(|bound| !bound.is_empty())
                        && reads_x(&condition.cost)
                    {
                        crate::references::payment_reads_x(format!("{root}/effects/{index}"));
                    }
                    Kind::UnlessPays { path, condition }
                }
                ast::Condition::HasDamageDealt(condition) => {
                    if otherwise.is_some() {
                        return reject("damage_acceptance");
                    }
                    Kind::Accepts {
                        path,
                        condition,
                        unless,
                    }
                }
                _ => Kind::Condition {
                    path,
                    condition,
                    unless,
                    otherwise: otherwise.as_deref().map(|other| other.on),
                },
            };
            if steps.is_empty() {
                return reject("empty_condition");
            }
            governor = (!unless && otherwise.is_none()).then_some((wraps.len(), index));
            wraps.push(Wrap {
                sentence: core_index,
                last: core_index,
                start: 0,
                end: steps.len(),
                depth: 0,
                kind,
            });
        } else if condition_kind.is_some() || condition_position.is_some() {
            return reject("condition_kind");
        }
        let (steps, printed): (Vec<_>, Vec<_>) = steps.into_iter().unzip();
        printed_steps.extend(
            printed
                .into_iter()
                .enumerate()
                .map(|(j, step)| (core_index, j, step)),
        );
        printed_sentences.push(sentence);
        sentences.push(core_sentence(steps, bindings.clone()));
    }
    let mut sentences = crate::references::Copied::new(sentences);
    for (core, j, step) in printed_steps {
        sentences.register(step, |sentences| {
            let sentence = &sentences[core];
            let own = sentence.steps.len();
            match &sentence.otherwise {
                Some(other) if j >= own => &other.steps[j - own],
                _ => &sentence.steps[j],
            }
        });
    }
    for (core, sentence) in printed_sentences.into_iter().enumerate() {
        sentences.register_where(
            sentence,
            |sentences| &sentences[core],
            |path| path.starts_with("/bindings/"),
        );
    }
    Ok(Peeled {
        sentences,
        wraps,
        repeat,
    })
}

/// CR 608.2c: whether the "if" that governs sentences `first..index` also
/// governs the sentence at `index`. One with a condition of its own stands
/// alone. Another is governed when it names what a governed instruction made,
/// chose or did, or is the "When you do" of one: without the condition there
/// is no such thing. "[Do this] if C. Then it fights" conditions only its own
/// sentence. Any other sentence that refers back could be read either way
/// and rejects, unless its target is first named under a leading "if".
fn governs(
    effects: &[ast::Sentence],
    root: &str,
    (first, index): (usize, usize),
) -> Result<bool, Failure> {
    let sentence = &effects[index];
    if sentence.condition.is_some() {
        return Ok(false);
    }
    let made = |step: &str| {
        (first..index).any(|at| {
            step.strip_prefix(&format!("{root}/effects/{at}"))
                .is_some_and(|rest| rest.starts_with('/'))
        })
    };
    // "The rest" are left of the group a sentence inside looked at.
    let rest = || {
        !prefix_inspections(&effects[first..index]).is_empty()
            && crate::references::names_remainder(sentence)
    };
    if reflexive_reader(sentence).is_some()
        || crate::references::names_result(sentence, made)
        || rest()
    {
        Ok(true)
    } else if sentence.after_conditional.is_none() || effects[first].condition_position.is_some() {
        Ok(false)
    } else if crate::references::names_target_of(sentence, &effects[first..index]) {
        Ok(true)
    } else {
        reject("afterConditional")
    }
}

/// "Choose [one thing]. If you do, ..." or "If it's a [filter], ...
/// Otherwise, ...", whose steps hold no choice or condition of their own.
pub(in super::super) fn tests_chosen(chooses: &ast::Sentence, sentence: &ast::Sentence) -> bool {
    let (chosen, may) = match chooses.steps.as_slice() {
        [ast::Effect::ChooseObject(choice)] => (true, choice.optional.is_some()),
        [ast::Effect::ChooseRandom(_)] => (true, false),
        _ => (false, false),
    };
    let tests = match sentence.condition.as_deref() {
        Some(ast::Condition::YouDo(_)) => may && sentence.otherwise.is_none(),
        Some(ast::Condition::IsFilter(is)) => {
            !may && is.time.is_none()
                && matches!(
                    is.what.as_ref(),
                    ast::ObjectRef::It(_) | ast::ObjectRef::That(_)
                )
        }
        _ => false,
    };
    let other = sentence.otherwise.as_deref();
    chosen
        && tests
        && chooses.condition.is_none()
        && sentence.condition_kind == Some(ast::SentenceConditionKind::If)
        && sentence.condition_position.is_none()
        && sentence.after_conditional.is_none()
        && sentence.bindings.as_ref().is_none_or(Vec::is_empty)
        && !sentence.steps.is_empty()
        && other.is_none_or(|other| {
            other.on == ast::SentenceOtherwiseOn::ConditionFalse && !other.steps.is_empty()
        })
        && (sentence.steps.iter())
            .chain(other.map_or(&[][..], |other| &other.steps))
            .all(|step| {
                !step.modifiers().optional
                    && !matches!(
                        step,
                        ast::Effect::OptionalGroup(_)
                            | ast::Effect::SelfReplacement(_)
                            | ast::Effect::CreateReflexiveTrigger(_)
                    )
            })
}

/// A sentence that is only "you may choose a <value>", with no condition.
fn optional_value_choice(sentence: &ast::Sentence) -> bool {
    sentence.condition.is_none()
        && match sentence.steps.as_slice() {
            [ast::Effect::CardType(choice)] => choice.optional.is_some(),
            [ast::Effect::CreatureType(choice)] => choice.optional.is_some(),
            _ => false,
        }
}

/// "If you do, [one step]" with nothing else the sentence binds or prints.
fn choice_reader(sentence: &ast::Sentence) -> bool {
    matches!(
        sentence.condition.as_deref(),
        Some(ast::Condition::YouDo(_))
    ) && sentence.condition_kind == Some(ast::SentenceConditionKind::If)
        && sentence.condition_position.is_none()
        && sentence.otherwise.is_none()
        && sentence.after_conditional.is_none()
        && sentence.bindings.as_ref().is_none_or(Vec::is_empty)
        && sentence.steps.len() == 1
}

/// The account paths of the block's inspections of a library's top cards
/// (CR 401.2, 701.20a, 701.20e).
fn prefix_inspections(effects: &[ast::Sentence]) -> Vec<String> {
    effects
        .iter()
        .flat_map(|sentence| &sentence.steps)
        .filter(|step| match step {
            ast::Effect::LookAt(looked) => {
                matches!(looked.what.as_ref(), ast::EffectLookAtWhat::LookTop(_))
            }
            ast::Effect::Reveal(shown) => {
                matches!(shown.what.as_ref(), ast::ObjectRef::LibraryCards(_))
            }
            _ => false,
        })
        .filter_map(crate::references::step_path)
        .collect()
}

/// CR 608.2d: `step` chooses among the cards of one of the block's library
/// prefix inspections (`prefixes`). Its printed "may" is the choice's own
/// lower bound (`rules::selection`), not a control wrap.
fn prefix_choice(step: &ast::Effect, prefixes: &[String]) -> bool {
    let what = match step {
        ast::Effect::MoveZone(movement) if movement.decided_by.is_none() => &movement.what,
        ast::Effect::Reveal(shown) => &shown.what,
        _ => return false,
    };
    let pool = match what.as_ref() {
        ast::ObjectRef::Filter(selected) => selected.filter.from_among.as_deref(),
        ast::ObjectRef::FromPool(selected) => Some(selected.pool.as_ref()),
        ast::ObjectRef::CardExtractionGroup(group) => match group.source.as_deref() {
            Some(ast::ObjectRefCardExtractionGroupSource::Pool(source)) => Some(&*source.pool),
            _ => None,
        },
        _ => None,
    };
    pool.and_then(crate::references::objects_step)
        .is_some_and(|pool| prefixes.contains(&pool))
}

/// CR 118.12, 608.2c: a sentence that is only "[player] may pay [cost]",
/// followed by an "If [they] do" or "If [they] don't" sentence, is the
/// payment that sentence performs on. An intervening action cannot supply
/// this dependency, and the clause reads the choice to pay.
///
/// CR 609.3, 701.21a: "If [they] can't" after a required sacrifice
/// reads the decision separately, outside the payment's success body.
///
/// CR 603.12, 118.12: "You may pay [cost]. When you do, ..." reads the same
/// decision: starting to pay an optional cost is paying it in full (CR
/// 118.3), and that payment is the event "due to" this ability. The
/// reflexive trigger is then the payment's body.
fn paid_sentence<'e>(
    sentence: &'e ast::Sentence,
    next: Option<&'e ast::Sentence>,
) -> Option<(PaymentStep<'e>, Outcome, Option<&'e ast::PlayerRef>)> {
    let next = next?;
    let reflexive = reflexive_reader(next) == Some(Performed::Before);
    let (who, outcome) = if reflexive {
        (None, Outcome::Performed)
    } else {
        if next.condition_kind != Some(ast::SentenceConditionKind::If)
            || next.condition_position.is_some()
        {
            return None;
        }
        decision_read(next.condition.as_deref()?)?
    };
    let ast::Sentence {
        condition: None,
        condition_kind: None,
        condition_position: None,
        otherwise: None,
        bindings,
        after_conditional: None,
        steps,
    } = sentence
    else {
        return None;
    };
    let [step] = steps.as_slice() else {
        return None;
    };
    let step = match step {
        // CR 107.3: a printed maximum or definition of X is read only with
        // the "If you do" sentence that reads X.
        ast::Effect::PayCost(pay)
            if pay.optional.is_some()
                && step
                    .first_unread_field(&[
                        "who",
                        "optional",
                        "decidedBy",
                        "costs",
                        "variableConstraints",
                        "times",
                    ])
                    .is_none()
                && (pay.times.is_none() || reflexive)
                && ((bindings.is_none() && pay.variable_constraints.is_none())
                    || (outcome == Outcome::Performed
                        && !reflexive
                        && payment_x(sentence, pay).is_ok())) =>
        {
            PaymentStep::Pay(pay)
        }
        _ if bindings.is_some() => return None,
        ast::Effect::Sacrifice(sacrifice)
            if !optional_named_sacrifice(sacrifice)
                // CR 608.2c, 608.2h: a payment names no object, so "if you
                // do" text that reads the sacrificed one lowers as the
                // action and its recorded decision.
                && !(sacrifice.optional.is_some()
                    && !reflexive
                    && outcome == Outcome::Performed
                    && crate::references::names_objects_of(next, step))
                && sacrifice
                    .chosen_by
                    .as_deref()
                    .is_none_or(|chooser| chooser == sacrifice.who.as_ref())
                && step
                    .first_unread_field(&["who", "optional", "decidedBy", "what", "chosenBy"])
                    .is_none() =>
        {
            PaymentStep::Sacrifice(sacrifice)
        }
        // The bare imperative has an implicit payer. The reference account
        // must prove its object is the source when wrapping the payment.
        ast::Effect::Exile(exile)
            if outcome == Outcome::Performed
                && who.is_none()
                && matches!(
                    exile.what.as_ref(),
                    ast::ObjectRef::SelfObject(_) | ast::ObjectRef::This(_) | ast::ObjectRef::It(_)
                )
                && step.first_unread_field(&["what"]).is_none() =>
        {
            PaymentStep::Exile
        }
        _ => return None,
    };
    // CR 603.12: "when you do" after a mandatory sacrifice reads the
    // event. Only a required payment supports the separate inability read.
    match outcome {
        Outcome::Unable if !step.required() => None,
        Outcome::NotPerformed if step.required() => None,
        _ if reflexive && step.required() => None,
        _ => Some((step, outcome, who)),
    }
}

/// CR 701.21a, 118.12: "[you] may sacrifice [it, that, this or its own
/// name]" offers one permanent the text names. With nothing chosen to pay
/// with, this cost lowers as an optional action, not a payment step: "if you
/// do" reads the recorded decision and "when you do" the action (CR 603.12).
fn optional_named_sacrifice(sacrifice: &ast::EffectSacrifice) -> bool {
    sacrifice.optional.is_some()
        && matches!(
            sacrifice.what.as_ref(),
            ast::ObjectRef::It(_)
                | ast::ObjectRef::That(_)
                | ast::ObjectRef::This(_)
                | ast::ObjectRef::SelfObject(_)
        )
}

/// A bare exile payment whose implicit controller has no printed player path.
pub(in super::super) fn exile_payment(sentence: &ast::Sentence, next: &ast::Sentence) -> bool {
    matches!(
        paid_sentence(sentence, Some(next)),
        Some((PaymentStep::Exile, _, None))
    )
}

/// CR 603.12, 701.21a: `sentence` is "[you] may sacrifice [an object]"
/// whose payment the reflexive `next` reads; that body's "that [object]"
/// is the sacrificed permanent (CR 608.2h).
pub(crate) fn reflexive_sacrifice(sentence: &ast::Sentence, next: &ast::Sentence) -> bool {
    reflexive_reader(next) == Some(Performed::Before)
        && matches!(
            paid_sentence(sentence, Some(next)),
            Some((PaymentStep::Sacrifice(_), Outcome::Performed, _))
        )
}

/// CR 107.3: `sentence` is an optional payment of an X that the "If you
/// do" sentence `next` reads, and what the sentence prints to fix it.
pub(super) fn pays_x<'e>(
    sentence: &'e ast::Sentence,
    next: Option<&'e ast::Sentence>,
) -> Option<PaymentX<&'e ast::Amount>> {
    match paid_sentence(sentence, next)? {
        (PaymentStep::Pay(pay), Outcome::Performed, _) => {
            payment_x(sentence, pay).ok()?.filter(|x| {
                // CR 603.12: its own ability has no other X defined.
                matches!(x, PaymentX::Chosen { .. } | PaymentX::Times { .. })
                    || next.is_some_and(|next| reflexive_reader(next).is_none())
            })
        }
        _ => None,
    }
}

/// CR 107.3c: `sentence` is a payment of an X its own "where X is ..."
/// defines, which the "If you do" sentence `next` reads.
pub(in super::super) fn pays_defined_x(sentence: &ast::Sentence, next: &ast::Sentence) -> bool {
    matches!(pays_x(sentence, Some(next)), Some(PaymentX::Defined { .. }))
}

/// A sentence that is only "When you do, ...": the event of its reflexive
/// trigger, an action of "you" (CR 603.12).
fn reflexive_reader(sentence: &ast::Sentence) -> Option<Performed> {
    let ast::Sentence {
        condition: None,
        condition_kind: None,
        condition_position: None,
        otherwise: None,
        bindings: None,
        after_conditional: _,
        steps,
    } = sentence
    else {
        return None;
    };
    match steps.as_slice() {
        [ast::Effect::CreateReflexiveTrigger(trigger)] => Some(performed_by_you(trigger)?.0),
        _ => None,
    }
}

/// The sentence and step of the one action in `effects` that is `verb`, in
/// a sentence without a condition (CR 608.2c).
fn action_this_way(
    effects: &[ast::Sentence],
    verb: ast::ObjectRelationEventResultEvent,
) -> Option<(usize, usize)> {
    use ast::ObjectRelationEventResultEvent as Event;
    let mut found = effects.iter().enumerate().flat_map(|(at, sentence)| {
        let steps = sentence.steps.iter().enumerate();
        steps.filter_map(move |(step, effect)| {
            let same = match effect {
                ast::Effect::Discard(_) => Event::Discard,
                ast::Effect::Exile(_) => Event::Exile,
                ast::Effect::Mill(_) => Event::Mill,
                ast::Effect::Sacrifice(_) => Event::Sacrifice,
                _ => return None,
            } == verb;
            same.then_some((at, step, sentence.condition.is_none()))
        })
    });
    match (found.next()?, found.next()) {
        ((at, step, true), None) => Some((at, step)),
        _ => None,
    }
}

/// A sentence that is one action, which a following "When you do" can read
/// (CR 603.12): with no condition, or the one that governs both.
fn sole_action(sentence: &ast::Sentence, governed: bool) -> bool {
    matches!(sentence, ast::Sentence {
        condition,
        otherwise: None,
        bindings: None,
        steps,
        ..
    } if (condition.is_none() || governed) && matches!(steps.as_slice(), [step]
        if !matches!(step, ast::Effect::CreateReflexiveTrigger(_))))
}

/// Append one typed printed step's core steps, each with the printed step
/// it copies, recording its choice.
fn peel_step<'e>(
    step: &'e ast::Effect,
    path: &str,
    sentence: usize,
    steps: &mut Vec<(ast::Effect, &'e ast::Effect)>,
    wraps: &mut Vec<Wrap<'e>>,
    prefixes: &[String],
    branch: Option<Branch>,
) -> Result<(), Failure> {
    let start = steps.len();
    match step {
        // CR 608.2d, 701.20a: "you may reveal a [filter] card from among
        // them and put it into your hand" is one choice among a library
        // prefix's cards with a minimum of zero, revealed, then the moves of
        // the chosen cards and the rest.
        ast::Effect::OptionalGroup(group)
            if matches!(group.who.as_ref(), ast::PlayerRef::You(_))
                && group.optional.is_none()
                && group.decided_by.is_none()
                && group.steps.first().is_some_and(|first| {
                    matches!(first, ast::Effect::Reveal(_)) && prefix_choice(first, prefixes)
                })
                && group.steps[1..]
                    .iter()
                    .all(|step| matches!(step, ast::Effect::MoveZone(_))) =>
        {
            let [first, rest @ ..] = group.steps.as_slice() else {
                unreachable!("a prefix choice is the group's first step");
            };
            let mut core = first.clone();
            if let ast::Effect::Reveal(shown) = &mut core {
                shown.optional = Some(ast::True);
            }
            steps.push((core, first));
            for (k, child) in rest.iter().enumerate() {
                peel_step(
                    child,
                    &format!("{path}/steps/{}", k + 1),
                    sentence,
                    steps,
                    wraps,
                    prefixes,
                    branch,
                )?;
            }
        }
        // CR 608.2d: "[player] may [steps]" as one choice.
        ast::Effect::OptionalGroup(group) => {
            let ast::EffectOptionalGroup {
                optional: None,
                decided_by: None,
                starting_with: None,
                for_each: None,
                for_each_beyond: None,
                for_each_vote: None,
                duration: None,
                who: _,
                steps: inner,
            } = &**group
            else {
                return reject("optional_group_shape");
            };
            if inner.is_empty() {
                return reject("optional_group_shape");
            }
            // Pushed before its children: among wraps over the same steps
            // the earlier one is the printed ancestor and encloses the rest.
            let at = wraps.len();
            wraps.push(Wrap {
                sentence,
                last: sentence,
                start,
                end: start,
                depth: 1,
                kind: Kind::Optional {
                    who: Some(format!("{path}/who")),
                },
            });
            for (k, child) in inner.iter().enumerate() {
                peel_step(
                    child,
                    &format!("{path}/steps/{k}"),
                    sentence,
                    steps,
                    wraps,
                    prefixes,
                    branch,
                )?;
            }
            wraps[at].end = steps.len();
        }
        // CR 601.2c: this program has only the side its cost chose.
        ast::Effect::SelfReplacement(replacement)
            if by_cost(replacement)
                && let Some(holds) =
                    branch.and_then(|branch| branch.decides(&replacement.condition)) =>
        {
            let sides = sides(replacement)?;
            if sides.choice {
                return reject("cost_program_shape");
            }
            for child in if holds {
                sides.alternatives
            } else {
                sides.original
            } {
                let path = crate::references::step_path(child)
                    .ok_or_else(|| unsupported("compose.control", "cost_program_shape"))?;
                peel_step(child, &path, sentence, steps, wraps, prefixes, branch)?;
            }
        }
        // CR 614.15: select the event before applying either alternative.
        ast::Effect::SelfReplacement(replacement) => {
            let Instead {
                original,
                alternatives,
                choice,
            } = instead(replacement)?;
            let split = start + original.len();
            steps.extend(
                original
                    .into_iter()
                    .chain(alternatives)
                    .map(|step| (step.clone(), step)),
            );
            wraps.push(Wrap {
                sentence,
                last: sentence,
                start,
                end: steps.len(),
                depth: 2,
                kind: Kind::Instead {
                    path: format!("{path}/condition"),
                    condition: &replacement.condition,
                    choice,
                },
            });
            // Each printed branch of several steps is one sequence.
            for (start, end) in [(start, split), (split, steps.len())] {
                if end - start > 1 {
                    wraps.push(Wrap {
                        sentence,
                        last: sentence,
                        start,
                        end,
                        depth: 3,
                        kind: Kind::Branch,
                    });
                }
            }
        }
        _ if prefix_choice(step, prefixes) => steps.push((step.clone(), step)),
        _ => {
            let mut core = step.clone();
            // CR 608.2c: "you may play [it] ... if [condition]" is checked
            // as the instruction is performed, as a printed "if" sentence is.
            if let (ast::Effect::PlayCard(play), ast::Effect::PlayCard(printed)) = (&mut core, step)
                && let Some(condition) = printed.instruction.condition.as_deref()
            {
                play.instruction.condition = None;
                wraps.push(Wrap {
                    sentence,
                    last: sentence,
                    start,
                    end: start + 1,
                    depth: 2,
                    kind: Kind::Condition {
                        path: format!("{path}/instruction/condition"),
                        condition,
                        unless: false,
                        otherwise: None,
                    },
                });
            }
            if let Some(who) = peel_may(&mut core, path) {
                wraps.push(Wrap {
                    sentence,
                    last: sentence,
                    start,
                    end: start + 1,
                    depth: 2,
                    kind: Kind::Optional { who },
                });
            }
            steps.push((core, step));
        }
    }
    Ok(())
}

/// CR 608.2d: a typed action's printed "may" and its chooser: `Some(None)`
/// is decided by the action's own subject.
pub(crate) fn may_decider(step: &ast::Effect) -> Option<Option<&ast::PlayerRef>> {
    let (optional, chooser) =
        may_fields!(step, effect => (&effect.optional, effect.decided_by.as_deref()), return None);
    optional.as_ref()?;
    Some(chooser)
}

/// CR 608.2d: peel the generic may from the typed actions that reach the
/// shared resolution-control check. Destroy, draw, life changes and mill
/// keep their own typed optional rows.
///
/// CR 115.1, 601.2c: a chooser that is a target player is announced with
/// the spell's other targets, so the peeled step keeps it for
/// [`announced_decider`] to bind before the step lowers.
///
/// "Each player may put a counter on a creature they control" keeps its may:
/// it is each player's own choice of none.
fn peel_may(step: &mut ast::Effect, path: &str) -> Option<Option<String>> {
    if matches!(step, ast::Effect::PutCounters(put) if crate::rules::member_placement(put).is_some())
    {
        return None;
    }
    let (optional, chooser) =
        may_fields!(step, effect => (&mut effect.optional, &mut effect.decided_by), return None);
    optional.take()?;
    let decider = chooser.is_some().then(|| format!("{path}/decidedBy"));
    if !chooser.as_deref().is_some_and(target_chooser) {
        *chooser = None;
    }
    Some(decider)
}

fn target_chooser(player: &ast::PlayerRef) -> bool {
    match player {
        ast::PlayerRef::TargetOpponent(target) => target.selection_id.is_some(),
        ast::PlayerRef::TargetPlayer(target) => target.selection_id.is_some(),
        _ => false,
    }
}

/// The target chooser a peeled optional step still carries (its may is
/// gone, its `decidedBy` kept by [`peel_may`]), with a copy of the step
/// without it for the step's own lowerer. The parser sets `decidedBy` only
/// together with `optional` (oracle-parser `EffectBase.decidedBy`), so an
/// optional-less step with a target chooser is one [`peel_may`] peeled.
pub(crate) fn announced_decider(step: &ast::Effect) -> Option<(&ast::PlayerRef, ast::Effect)> {
    let (optional, chooser) = may_fields!(
        step,
        effect => (effect.optional.is_some(), effect.decided_by.as_deref()),
        return None
    );
    let chooser = chooser.filter(|chooser| !optional && target_chooser(chooser))?;
    let mut copy = step.clone();
    may_fields!(&mut copy, effect => effect.decided_by = None, ());
    Some((chooser, copy))
}
