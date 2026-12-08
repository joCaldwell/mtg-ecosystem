//! Wave W5 control: printed choices and conditions over complete steps.
//!
//! A printed sentence may wrap ordinary steps in control: "you may"
//! (an `optional` step or an `optional-group`), "unless [a player] pays"
//! and an "if"/"unless" condition. The typed core sentences lower through the
//! shared verb lowerers. Each control wraps the range of instructions its
//! steps produced, with chooser and condition paths in the printed AST:
//!
//! * CR 603.5, 608.2d: "may" is [`Node::Optional`]. Its chooser must be the
//!   ability's controller: a departed non-controlling chooser would need the
//!   CR 800.4g reassignment the continuation does not perform. A target's
//!   controller may choose to search and shuffle their own library: that
//!   library leaves with them (CR 800.4a), so no reassigned choice acts.
//!   Its body is made of verbs whose feasibility the continuation decides
//!   before offering the choice ([`kir::optional_feasible`]; CR 701.26a:
//!   tapping a tapped permanent is impossible). Hidden hand and graveyard selection expresses the choice
//!   in the selection's own bounds, as do private looks and public reveals.
//! * CR 118.12a: a typed "unless [player] pays" sentence is
//!   [`Node::UnlessPays`] for mana, life or a single artifact discard.
//! * CR 118.12, 608.2c: the typed "[player] may pay [cost]. If they
//!   do/don't, ..." pair is [`Node::IfPays`] / [`Node::UnlessPays`] over
//!   the next sentence.
//!   A controller's optional sacrifice of one creature uses the same route.
//! * CR 614.15: a typed "instead" alternative to one step, announcing and
//!   binding nothing the step does not by the block account's answer for
//!   each reference, is one [`Node::If`] with both branches; no later step
//!   reads either (`self_replacement_read`). Its condition may read the
//!   instruction's own announced target now when no earlier step may have
//!   moved any object and neither branch acts beyond that target.
//! * CR 608.2c: typed "if"/"unless" is [`Node::If`] over a condition the
//!   continuation evaluates on resolution: counts of permanents a player
//!   controls (CR 109.5), exact turn history for graveyard casts and
//!   activations (CR 601.2i, 602.2b), and Boolean combinations.
//!
//! A wrapped step whose instruction range is empty, partially overlapping
//! ranges, a chooser or payer the resolution does not bind to a kernel
//! player, and any condition outside these rows reject under
//! `compose.control:<detail>`. "If you do / don't" reads the decision of
//! the immediately preceding optional step or resolution payment
//! ([`Cond::Decision`], CR 118.12); any other dependent clause rejects under
//! `compose.control:you_do`. A destroy step uses its checked optional-target
//! procedure.
//!
//! Pinned Comprehensive Rules 2026-09-25:
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;
use kir::{Cmp, Cond, Node, Ref, ResolutionCost};
use resolution::vocabulary::{RefEntry, ResolvedRef};

fn reject<T>(detail: &str) -> Result<T, Failure> {
    Err(unsupported("compose.control", detail))
}

/// One printed control construct over core steps `[start, end)` of core
/// sentence `sentence`. `depth` orders wraps over the same range: a
/// sentence condition encloses a group, which encloses a step choice.
#[derive(Clone, Debug)]
struct Wrap<'e> {
    sentence: usize,
    start: usize,
    end: usize,
    depth: u8,
    kind: Kind<'e>,
}

/// The printed nodes a wrap reads are the block's own (installed) nodes.
#[derive(Clone, Debug)]
enum Kind<'e> {
    /// The chooser's printed player path, or the imperative "you".
    Optional { who: Option<String> },
    /// `path` points to the condition in the printed reference account.
    Condition {
        path: String,
        condition: &'e ast::Condition,
        unless: bool,
    },
    /// The exact preceding typed payment and its printed reference paths.
    Pays {
        path: String,
        step: PaymentStep<'e>,
        unless: bool,
        /// The reading sentence's printed decider; `None` is "you".
        decider: Option<String>,
    },
    UnlessPays {
        path: String,
        condition: &'e ast::ConditionPays,
    },
    /// The step's original instructions precede its replacement's.
    Instead {
        path: String,
        condition: &'e ast::Condition,
        /// CR 608.2c-d: the controller may choose the alternative.
        choice: bool,
    },
    /// One branch of an [`Kind::Instead`] that prints several steps.
    Branch,
}

#[derive(Clone, Copy, Debug)]
enum PaymentStep<'e> {
    Pay(&'e ast::EffectPayCost),
    Sacrifice(&'e ast::EffectSacrifice),
}

/// A block's sentences with their control peeled off.
pub(super) struct Peeled<'e> {
    /// The core sentences: printed steps, groups flattened, without
    /// control. Each step is a registered copy of its printed step.
    pub sentences: crate::references::Copied<Vec<ast::Sentence>>,
    wraps: Vec<Wrap<'e>>,
    repeat: Option<Repeat<'e>>,
}

impl Peeled<'_> {
    pub(super) fn is_plain(&self) -> bool {
        self.wraps.is_empty() && self.repeat.is_none()
    }
}

/// CR 608.2c: a block's closing "[if C,] repeat this process [N times]",
/// which performs every earlier instruction of the block again.
struct Repeat<'e> {
    /// The printed condition's path, the condition, and whether it is
    /// "unless".
    condition: Option<(String, &'e ast::Condition, bool)>,
    /// "once" / "N times": the repeats after the first pass.
    times: Option<i64>,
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
pub(super) fn peel(effects: &[ast::Sentence]) -> Result<Peeled<'_>, Failure> {
    peel_at(effects, "")
}

/// [`peel`] for sentences at `root` in the block's tree: a quoted ability's
/// sentences are read where the static's account certified them.
pub(super) fn peel_at<'e>(effects: &'e [ast::Sentence], root: &str) -> Result<Peeled<'e>, Failure> {
    let (effects, repeat) = repeat_tail(effects, root)?;
    if crate::rules::reveal::top_card_pair(effects) {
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
    while let Some((index, sentence)) = printed.next() {
        if let Some((step, unless, named)) =
            paid_sentence(sentence, printed.peek().map(|(_, next)| *next))
        {
            payment = Some(Kind::Pays {
                path: format!("{root}/effects/{index}/steps/0"),
                step,
                unless,
                decider: named.then(|| format!("{root}/effects/{}/condition/who", index + 1)),
            });
            continue;
        }
        let core_index = sentences.len();
        let ast::Sentence {
            condition,
            condition_kind,
            condition_position,
            steps: sentence_steps,
            otherwise: None,
            bindings,
            after_conditional: None,
        } = sentence
        else {
            return reject("sentence_shape");
        };
        let mut steps = Vec::with_capacity(sentence_steps.len());
        let peeled_wraps = wraps.len();
        for (j, step) in sentence_steps.iter().enumerate() {
            peel_step(
                step,
                &format!("{root}/effects/{index}/steps/{j}"),
                core_index,
                &mut steps,
                &mut wraps,
                &prefixes,
            )?;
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
            )?;
            wraps[may].end = steps.len();
        }
        // CR 603.12: a reflexive trigger here is the body of the payment
        // it follows. Otherwise "When you do" reads the action of the
        // one-step sentence printed just before it, whose result says
        // whether it was performed; any other preceding action rejects.
        let paid = matches!(payment, Some(Kind::Pays { .. }));
        if !paid
            && sentence
                .steps
                .iter()
                .any(|step| matches!(step, ast::Effect::CreateReflexiveTrigger(_)))
        {
            let producer = index
                .checked_sub(1)
                .filter(|_| reflexive_reader(sentence))
                .filter(|before| sole_action(&effects[*before]));
            let Some(before) = producer else {
                return Err(unsupported(
                    "effects.steps",
                    "verb:create-reflexive-trigger:preceding_action",
                ));
            };
            crate::references::performed_reflexive(
                format!("{root}/effects/{index}/steps/0"),
                format!("{root}/effects/{before}/steps/0"),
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
            let mut core = core_sentence(steps, bindings.clone())?;
            core.condition = condition.clone();
            core.condition_kind = *condition_kind;
            sentences.push(core);
            continue;
        }
        voted = condition.is_none() && matches!(sentence_steps.last(), Some(ast::Effect::Vote(_)));
        // CR 608.2c: where the condition is printed does not change it.
        if let Some(kind) = payment.take() {
            wraps.push(Wrap {
                sentence: core_index,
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
                _ => Kind::Condition {
                    path,
                    condition,
                    unless,
                },
            };
            if steps.is_empty() {
                return reject("empty_condition");
            }
            wraps.push(Wrap {
                sentence: core_index,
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
        sentences.push(core_sentence(steps, bindings.clone())?);
    }
    let mut sentences = crate::references::Copied::new(sentences);
    for (core, j, step) in printed_steps {
        sentences.register(step, |sentences| &sentences[core].steps[j]);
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
/// CR 603.12, 118.12: "You may pay [cost]. When you do, ..." reads the same
/// decision: starting to pay an optional cost is paying it in full (CR
/// 118.3), and that payment is the event "due to" this ability. The
/// reflexive trigger is then the payment's body.
fn paid_sentence<'e>(
    sentence: &'e ast::Sentence,
    next: Option<&ast::Sentence>,
) -> Option<(PaymentStep<'e>, bool, bool)> {
    let next = next?;
    let reflexive = reflexive_reader(next);
    let (who, unless) = if reflexive {
        (None, false)
    } else {
        let (who, outcome) = decision_read(next.condition.as_deref()?)?;
        let unless = match outcome {
            ast::PlayerFilterPrecedingAction::Performed => false,
            ast::PlayerFilterPrecedingAction::NotPerformed => true,
            ast::PlayerFilterPrecedingAction::Unable => return None,
        };
        if next.condition_kind != Some(ast::SentenceConditionKind::If)
            || next.condition_position.is_some()
        {
            return None;
        }
        (who, unless)
    };
    let ast::Sentence {
        condition: None,
        condition_kind: None,
        condition_position: None,
        otherwise: None,
        bindings: None,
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
        ast::Effect::PayCost(pay)
            if pay.optional.is_some()
                && step
                    .first_unread_field(&["who", "optional", "decidedBy", "costs"])
                    .is_none() =>
        {
            PaymentStep::Pay(pay)
        }
        // CR 608.2c, 701.21a: "[Player] sacrifices a creature [of their
        // choice]. If [they] do": the sentence performs on whether the
        // mandatory sacrifice was performed.
        // CR 603.12: after a mandatory sacrifice, "when you do" reads the
        // event, not a decision; that result read is not this payment.
        ast::Effect::Sacrifice(sacrifice)
            if (sacrifice.optional.is_some() || !(unless || reflexive))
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
        _ => return None,
    };
    Some((step, unless, who.is_some()))
}

/// A sentence that is only "When you do, ...": a reflexive trigger whose
/// event is the preceding action of "you" (CR 603.12).
fn reflexive_reader(sentence: &ast::Sentence) -> bool {
    matches!(sentence, ast::Sentence {
        condition: None,
        condition_kind: None,
        condition_position: None,
        otherwise: None,
        bindings: None,
        after_conditional: None,
        steps,
    } if matches!(steps.as_slice(), [ast::Effect::CreateReflexiveTrigger(trigger)]
        if super::resolution_triggers::performed_by_you(trigger)))
}

/// A sentence that is one unconditioned action, which a following "When
/// you do" can read (CR 603.12).
fn sole_action(sentence: &ast::Sentence) -> bool {
    matches!(sentence, ast::Sentence {
        condition: None,
        condition_kind: None,
        condition_position: None,
        otherwise: None,
        bindings: None,
        after_conditional: None,
        steps,
    } if matches!(steps.as_slice(), [step]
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
                )?;
            }
            wraps[at].end = steps.len();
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
            if let Some(who) = peel_may(&mut core, path) {
                wraps.push(Wrap {
                    sentence,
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

/// The typed actions whose generic may reaches the shared resolution-control
/// check, as `(optional, decided_by)` field accesses.
macro_rules! may_fields {
    ($step:expr, $effect:ident => $fields:expr, $other:expr) => {{
        use ast::Effect as E;
        match $step {
            E::CardType($effect) => $fields,
            E::Choice($effect) => $fields,
            E::CreateToken($effect) => $fields,
            E::CreatureType($effect) => $fields,
            E::Damage($effect) => $fields,
            E::DeclareTarget($effect) => $fields,
            E::Exile($effect) => $fields,
            E::MoveZone($effect) => $fields,
            E::PutCounters($effect) => $fields,
            E::ReturnToHand($effect) => $fields,
            E::Sacrifice($effect) => $fields,
            E::Search($effect) => $fields,
            E::Shuffle($effect) => $fields,
            E::ShuffleIntoLibrary($effect) => $fields,
            E::Variant25($effect) => $fields,  // transform
            E::Variant52($effect) => $fields,  // keyword action
            E::Variant105($effect) => $fields, // tap / untap
            E::Variant111($effect) => $fields, // scry / surveil
            _ => $other,
        }
    }};
}

/// CR 608.2d: peel the generic may from the typed actions that reach the
/// shared resolution-control check. Destroy, draw, life changes, discard
/// and mill keep their own typed optional rows.
///
/// CR 115.1, 601.2c: a chooser that is a target player is announced with
/// the spell's other targets, so the peeled step keeps it for
/// [`announced_decider`] to bind before the step lowers.
fn peel_may(step: &mut ast::Effect, path: &str) -> Option<Option<String>> {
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

/// A self-replacement's printed sides, and whether its controller chooses
/// the alternative ("you may [Y] instead").
struct Instead<'e> {
    original: Vec<&'e ast::Effect>,
    alternatives: Vec<&'e ast::Effect>,
    /// CR 608.2c-d: "you may [Y] instead"; declining performs the original.
    choice: bool,
}

/// CR 614.15, 601.2b-d: a printed alternative to one instruction (one step,
/// or one sentence's steps) keeps its announcement: no new targets (the
/// parser's retained-original policy). Whether the alternative names only
/// what the original binds is decided on their kernel nodes
/// ([`Site::node`]).
///
/// CR 608.2c-d: "you may [Y] instead" is the controller's choice of Y in
/// place of a mandatory original. Another chooser rejects by name, and so
/// does a printed "you may [X]" original (Emeria Shepherd), whose decline
/// reading no slice admits yet.
fn instead(replacement: &ast::EffectSelfReplacement) -> Result<Instead<'_>, Failure> {
    let original: Vec<&ast::Effect> = match &*replacement.original {
        ast::EffectSelfReplacementOriginal::Effect(original) => vec![&**original],
        ast::EffectSelfReplacementOriginal::InstructionSequence(sequence) => {
            let [
                ast::Sentence {
                    condition: None,
                    condition_kind: None,
                    condition_position: None,
                    otherwise: None,
                    bindings: None,
                    after_conditional: None,
                    steps,
                },
            ] = sequence.sequence.as_slice()
            else {
                return reject("self_replacement_shape");
            };
            steps.iter().collect()
        }
    };
    if original.is_empty() {
        return reject("self_replacement_shape");
    }
    if original
        .iter()
        .any(|step| matches!(step, ast::Effect::AddMana(_)))
    {
        return Err(unsupported(
            "compose.mana-replacement",
            "conditional production requires a checked mana evaluator",
        ));
    }
    let ast::EffectSelfReplacement {
        optional: None,
        decided_by: None,
        starting_with: None,
        for_each: None,
        for_each_beyond: None,
        for_each_vote: None,
        duration: None,
        original: _,
        condition: _,
        instead,
        target_policy: ast::EffectSelfReplacementTargetPolicy::RetainOriginal,
        replacement_choice,
        ability_word: None,
    } = replacement
    else {
        return reject("self_replacement_shape");
    };
    let ast::EffectSelfReplacementInstead::Array(alternatives) = &**instead else {
        return reject("self_replacement_shape");
    };
    let alternatives: Vec<&ast::Effect> = alternatives.iter().collect();
    if alternatives.is_empty() {
        return reject("self_replacement_shape");
    }
    let choice = match replacement_choice.as_deref() {
        None => false,
        Some(choice) if matches!(&*choice.who, ast::PlayerRef::You(_)) => true,
        Some(_) => return reject("instead_chooser"),
    };
    // A step's printed may.
    let may = |step: &ast::Effect| may_fields!(step, effect => effect.optional.is_some(), false);
    // The parser folds "you may [Y] instead" into the choice, so a printed
    // optional alternative is a shape no wording produces.
    if alternatives.iter().any(|step| may(step)) {
        return reject("self_replacement_shape");
    }
    if original.iter().any(|step| may(step)) {
        return reject("instead_optional_original");
    }
    Ok(Instead {
        original,
        alternatives,
        choice,
    })
}

/// CR 601.2c, 608.2c, 614.15: whether every referent the account answers
/// for the alternatives of the self-replacement at `base` is one the
/// original names too, so the alternative announces and binds nothing new.
/// The source, a controller, an attached host and the trigger event's
/// object or player are fixed by the block. A target, step result, bound
/// value, linked result or announced X must be the original's own, and no
/// alternative names a result of either branch: only one of them happens,
/// and a branch of several steps numbers its own (`wrap_renumbers_reads`).
/// An evaluated selection is chosen as the alternative resolves.
fn names_only_the_originals(refs: &[RefEntry], base: &str) -> bool {
    let named = |prefix: String| {
        refs.iter()
            .filter(move |entry| resolution::entry_path(entry).starts_with(&prefix))
            .filter_map(|entry| match entry {
                RefEntry::Ref(row) => Some(row.r#ref.as_ref()),
                RefEntry::Derived(row) => Some(row.derived.of.as_ref()),
                RefEntry::Evaluated(_) => None,
            })
    };
    let original: Vec<&ResolvedRef> = named(format!("{base}/original/")).collect();
    let inside = format!("{base}/");
    named(format!("{base}/instead/")).all(|referent| match referent {
        ResolvedRef::Source(_)
        | ResolvedRef::Controller(_)
        | ResolvedRef::AttachedTo(_)
        | ResolvedRef::EventObject(_)
        | ResolvedRef::EventMembers(_)
        | ResolvedRef::EventPlayer(_) => true,
        ResolvedRef::StepResult(result) if result.step.starts_with(&inside) => false,
        ResolvedRef::Target(_)
        | ResolvedRef::StepResult(_)
        | ResolvedRef::BoundVar(_)
        | ResolvedRef::LinkedResult(_)
        | ResolvedRef::AnnouncedX(_) => original.contains(&referent),
    })
}

/// What lowering a block's peeled control needs from its block.
pub(super) struct Site<'a> {
    pub resolution: &'a resolution::Resolution,
    pub index: usize,
    /// The printed (pre-canonical) typed block: operands and instruction paths.
    pub typed: &'a ast::Ability,
    pub context: Context,
    /// The spell's one preceding optional placement declaration.
    pub optional_placement: Option<&'a str>,
    /// The block's bound-variable ids.
    pub vars: &'a VarIds,
    /// A non-modal triggered block's lowered event and functioning zone,
    /// which let a resolving "if" read the ability's own source.
    pub trigger: Option<Trigger>,
}

/// CR 113.6, 603.2: what a triggered block's lowered event proves about its
/// source.
#[derive(Clone, Copy)]
pub(super) struct Trigger {
    pub roles: crate::operands::EventRoles,
    pub zone: mtg_contracts::FunctioningZone,
}

impl Site<'_> {
    fn player(&self, path: &str) -> Result<PlayerExpr, Failure> {
        self.resolution
            .control_player(self.index, self.typed, path, self.context)?
            .ok_or_else(|| unsupported("compose.control", "unbound_player"))
    }

    fn node(
        &self,
        kind: &Kind,
        body: Node,
        siblings: &[Node],
        (moved_before, source_moved): (bool, bool),
        uses_result: &mut bool,
    ) -> Result<Node, Failure> {
        if let Kind::Instead {
            path,
            condition,
            choice,
        } = kind
        {
            let Node::Seq(nodes) = body else {
                return reject("self_replacement_instructions");
            };
            let Ok([original, replacement]) = <[Node; 2]>::try_from(nodes) else {
                return reject("self_replacement_instructions");
            };
            let actions = |node: &Node| match node {
                Node::Seq(nodes) => nodes.iter().all(|node| matches!(node, Node::Do(_))),
                node => matches!(node, Node::Do(_)),
            };
            if !actions(&original) || !actions(&replacement) {
                return reject("self_replacement_instructions");
            }
            // CR 608.2c, 614.15: the alternative acts on what the original
            // would have; the account answers what each of its references
            // names.
            let base = path
                .strip_suffix("/condition")
                .ok_or_else(|| invalid("compose.control", "self-replacement path"))?;
            if !names_only_the_originals(self.resolution.block_refs(self.index)?, base) {
                return reject("self_replacement_binding");
            }
            let own = OwnRead {
                moved_before,
                read: std::cell::Cell::new(None),
            };
            let condition = self.condition(path, condition, None, Some(&own), true)?;
            if let Some(slot) = own.read.get() {
                // CR 608.2b: an illegal target "fails to determine any such
                // information", which the read reports as false. Under a
                // negation that false would choose a branch, so no negation
                // may hold the read; and whichever branch then runs acts
                // only on that illegal target, so it does nothing.
                // https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
                if negates_target(&condition, slot, false) {
                    return reject("condition:negated_target_read");
                }
                let only = |node: &Node| match node {
                    Node::Seq(nodes) => nodes.iter().all(|node| acts_only_on(node, slot)),
                    node => acts_only_on(node, slot),
                };
                if !only(&original) || !only(&replacement) {
                    return reject("condition:target_branch_scope");
                }
            }
            if !*choice {
                return Ok(Node::If {
                    condition,
                    then: Box::new(replacement),
                    otherwise: Some(Box::new(original)),
                });
            }
            // CR 608.2c-d: "X. If C, you may Y instead" offers Y in place of
            // X when C holds: the controller chooses Y, or else X. Reading the later text into the
            // earlier (608.2c), Y is not gated on first accepting X: 614.1a
            // makes "instead" a replacement, but a self-replacement (614.15)
            // is the resolving instruction's own text, and an impossible X
            // can't be chosen (608.2d) while Y still can (Court of Bounty).
            // "Doesn't" (CR 118.12) is Declined or Unable, so an impossible
            // Y falls back to X. X is the same lowered node in both branches
            // and binds the same announced targets; only one branch runs,
            // and `self_replacement_read` keeps any later step from reading
            // either.
            // https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
            let chosen = self.optional(PlayerExpr::you(self.context), Box::new(replacement))?;
            // A hidden-card selection folds its may into the selection
            // (CR 402.3), which records no decision to fall back on.
            if !kir::records_decision(&chosen) {
                return reject("instead_choice_selection");
            }
            let declined = Node::If {
                condition: Cond::Not {
                    condition: Box::new(Cond::Decision {
                        step: 0,
                        is: kir::StepDecision::Accepted,
                    }),
                },
                then: Box::new(original.clone()),
                otherwise: None,
            };
            return Ok(Node::If {
                condition,
                then: Box::new(Node::Seq(vec![chosen, declined])),
                otherwise: Some(Box::new(original)),
            });
        }
        if let Kind::Branch = kind {
            return Ok(body);
        }
        let node = Box::new(body);
        Ok(match kind {
            Kind::Instead { .. } | Kind::Branch => unreachable!("handled before wrapping"),
            Kind::Optional { who } => {
                let chooser = match who {
                    Some(path) => self.player(path)?,
                    None => PlayerExpr::you(self.context),
                };
                return self.optional(chooser, node);
            }
            Kind::Pays {
                path,
                step,
                unless,
                decider,
            } => {
                // CR 608.2d, 118.12: the payer decides; a separately printed
                // chooser, and the reading sentence's decider, name the same
                // player.
                let payer = self.player(&format!("{path}/who"))?;
                let decided_by = match step {
                    PaymentStep::Pay(pay) => pay.decided_by.as_deref(),
                    PaymentStep::Sacrifice(sacrifice) => sacrifice.decided_by.as_deref(),
                };
                if decided_by.is_some() && self.player(&format!("{path}/decidedBy"))? != payer {
                    return reject("payment_shape");
                }
                let reader = match decider {
                    Some(path) => self.player(path)?,
                    None => PlayerExpr::you(self.context),
                };
                if reader != payer {
                    return reject("decision_player");
                }
                let payment = match step {
                    PaymentStep::Pay(pay) => {
                        self.implicit_payer(&format!("{path}/costs/0/payer"), &payer)?;
                        payment(&pay.costs, None)?
                    }
                    // CR 701.21a: the one chosen-object lowerer, for any
                    // permanent type (`costs::chosen`).
                    PaymentStep::Sacrifice(sacrifice) => {
                        let cost = super::costs::chosen::lower(&ast::Cost::Sacrifice(Box::new(
                            ast::CostSacrifice {
                                what: sacrifice.what.clone(),
                            },
                        )))
                        .map_err(|_| unsupported("compose.control", "payment_sacrifice"))?;
                        if cost.count != 1 {
                            return reject("payment_sacrifice");
                        }
                        ResolutionCost::Object {
                            cost: mtg_contracts::ObjectCost::Chosen(cost),
                        }
                    }
                };
                // CR 603.12: "when you do" after a discard reads the
                // discarded card's event, which no frozen consumer
                // witnesses yet.
                if matches!(&*node, Node::Reflexive { .. })
                    && payment
                        .chosen_object()
                        .is_some_and(|cost| cost.action == mtg_contracts::ChosenCostAction::Discard)
                {
                    return reject("reflexive:discard_payment");
                }
                if *unless {
                    Node::UnlessPays {
                        payer,
                        payment,
                        node,
                    }
                } else {
                    // A player who can perform a mandatory sacrifice must.
                    let required = matches!(step,
                        PaymentStep::Sacrifice(sacrifice) if sacrifice.optional.is_none());
                    Node::IfPays {
                        payer,
                        payment,
                        required,
                        node,
                    }
                }
            }
            // CR 118.12a: the named player's refusal applies the body.
            Kind::UnlessPays { path, condition } => Node::UnlessPays {
                payer: self.payer(path, &condition.who, &node)?,
                payment: self.condition_payment(
                    condition,
                    path.strip_suffix("/condition")
                        .and_then(crate::references::payment_x),
                )?,
                node,
            },
            Kind::Condition {
                path,
                condition,
                unless,
            } => {
                let condition = self.condition(
                    path,
                    condition,
                    Some((siblings, uses_result)),
                    None,
                    source_moved,
                )?;
                Node::If {
                    condition: if *unless {
                        Cond::Not {
                            condition: Box::new(condition),
                        }
                    } else {
                        condition
                    },
                    then: node,
                    otherwise: None,
                }
            }
        })
    }

    /// CR 118.12a, 608.2h: a printed base and its per-member surcharge
    /// form one generic price. The board count is relative to this effect,
    /// even when the instruction asks another player to pay it.
    fn condition_payment(
        &self,
        condition: &ast::ConditionPays,
        x: Option<kir::Amount>,
    ) -> Result<ResolutionCost, Failure> {
        let (base, scaled, multiplier) = match condition.cost.as_slice() {
            [ast::Cost::Mana(mana)]
                if condition.multiplier.is_some() && mana.multiplier.is_none() =>
            {
                (None, mana, condition.multiplier.as_deref())
            }
            [ast::Cost::Mana(base), ast::Cost::Mana(scaled)]
                if condition.multiplier.is_none() && base.multiplier.is_none() =>
            {
                (Some(base), scaled, scaled.multiplier.as_deref())
            }
            costs if condition.multiplier.is_none() => return payment(costs, x),
            _ => return reject("payment_shape"),
        };
        let Some(ast::Amount::Count(count)) = multiplier else {
            return reject("payment_shape");
        };
        let count = crate::operands::lower_count(count, self.context)?;
        if x.is_some()
            || !matches!(
                &count,
                kir::Amount::Count {
                    set: SetExpr::Matching {
                        zone: kir::ZoneExpr::Battlefield,
                        ..
                    }
                }
            )
        {
            return reject("payment_shape");
        }
        let factor = generic_mana(&scaled.symbols)?;
        let scaled = if factor == Quantity::from(1) {
            count
        } else {
            kir::Amount::Times {
                factor,
                of: Box::new(count),
            }
        };
        let generic = match base {
            Some(base) => kir::Amount::Sum {
                terms: vec![kir::Amount::fixed(generic_mana(&base.symbols)?), scaled],
            },
            None => scaled,
        };
        Ok(ResolutionCost::mana(kir::ManaRequirement {
            generic,
            colored: vec![],
            hybrid_mana: vec![],
        }))
    }

    /// CR 608.2d: `chooser`'s optional `node`, or the one choice of hidden
    /// cards that folds the may into its selection.
    fn optional(&self, chooser: PlayerExpr, node: Box<Node>) -> Result<Node, Failure> {
        // CR 608.2d: one named player decides; the kernel checker
        // admits who (`kir::check`, optional chooser). CR 800.4a,
        // 800.4g: a departed chooser who would search or shuffle
        // only their own library has none left, so any reassigned
        // choice performs nothing.
        if !matches!(chooser, PlayerExpr::Is { .. }) && !own_library(&node, &chooser) {
            return reject("optional_chooser");
        }
        // CR 608.2d, 402.3: "you may put/return [cards] from your
        // hand or graveyard" is the one choice of those cards, where
        // choosing none declines. A separate yes/no question would
        // tell other seats whether a hidden card matched.
        if let Node::Do(Verb::Search { player, search }) = &*node
            && search.from != kir::SelectionZone::Library
            && chooser == *player
        {
            let mut search = search.clone();
            search.optional = true;
            return Ok(Node::Do(Verb::Search {
                player: player.clone(),
                search,
            }));
        }
        // A printed "may" over a condition, alone or as a step, is not
        // offered: the kernel asks an `Optional` over an `If` without
        // reading its condition, which is only the private match's
        // question (`compose::inspection`, CR 402.3), made after this.
        if conditional_step(&node) || !kir::optional_feasible(&node) {
            return reject("optional_feasibility");
        }
        Ok(Node::Optional { chooser, node })
    }

    /// The payer the condition names; the cost's implicit payer, when the
    /// resolution records one, is the same player.
    fn payer(
        &self,
        path: &str,
        player: &ast::PlayerRef,
        node: &Node,
    ) -> Result<PlayerExpr, Failure> {
        let who = format!("{path}/who");
        let implicit = format!("{path}/cost/0/payer");
        // The printed payer is an evaluated selection of the
        // controller of a separately bound target. Keep both references
        // tied to the counter's own target (CR 118.12a, 608.2h).
        if let Node::Do(Verb::Counter {
            what: object @ Ref::Target { slot },
        }) = node
            && matches!(player, ast::PlayerRef::Controller(_))
            && self
                .resolution
                .binds_target_player_selection(self.index, &who, &implicit, *slot)?
        {
            return Ok(PlayerExpr::ControllerOf { object: *object });
        }
        let payer = self.player(&who)?;
        self.implicit_payer(&implicit, &payer)?;
        Ok(payer)
    }

    /// A cost's implicit payer, when the resolution binds one, is exactly
    /// the explicit payer; any other binding contradicts it.
    fn implicit_payer(&self, path: &str, payer: &PlayerExpr) -> Result<(), Failure> {
        if self.resolution.binds(self.index, path)?
            && self
                .resolution
                .control_player(self.index, self.typed, path, self.context)?
                .as_ref()
                != Some(payer)
        {
            return reject("payer_disagrees");
        }
        Ok(())
    }

    /// CR 608.2c: a resolving "if", lowered by the one condition lowerer
    /// ([`super::condition::lower`]) at this block's resolution site and
    /// admitted by the kernel checker's [`kir::CondSite::Resolution`].
    /// `result` is the instruction's earlier steps, where a printed count
    /// may read an earlier card result, and whether it does. `own` is an
    /// "instead" condition's, which may read its announced target now.
    fn condition(
        &self,
        path: &str,
        printed: &ast::Condition,
        result: Option<(&[Node], &mut bool)>,
        own: Option<&OwnRead>,
        source_moved: bool,
    ) -> Result<Cond, Failure> {
        let used = std::cell::Cell::new(false);
        let siblings = result.as_ref().map(|(siblings, _)| *siblings);
        let leaf = |at: &str, clause: &ast::Condition| {
            if let Some(read) = self.source_counters(clause, source_moved || siblings.is_none())? {
                return Ok(Some(read));
            }
            self.leaf(at, path, clause, siblings, &used)
        };
        let set = |filter: &ast::ObjectFilter, controller: Option<PlayerExpr>| match controller {
            Some(player) => self.controlled(player, filter),
            None => reject("count_condition"),
        };
        let resolved = |at: &str| {
            self.resolution
                .control_player(self.index, self.typed, at, self.context)
        };
        // CR 608.2h: "it" is the announced object an earlier instruction may
        // have moved; "was" reads it as it last existed. A present-tense read
        // is taken only once an earlier step moved it to a hidden zone, where
        // nothing can find the new object (CR 400.7j); after a move to a
        // public zone it may name that object, which is E1 PR 2's.
        //
        // CR 608.2c: an "instead" condition is read before either branch,
        // so "that [object]" there is the announced target as it is now,
        // provided nothing earlier in this resolution may have moved it
        // (CR 400.7). `node` checks what the read may decide (CR 608.2b).
        let object = |at: &str, what: &ast::ObjectRef, previous: bool| -> Result<Ref, Failure> {
            let named = match what {
                ast::ObjectRef::It(_) => true,
                ast::ObjectRef::That(_) => own.is_some(),
                _ => false,
            };
            if !named {
                return reject("condition:is_filter");
            }
            let slot = self
                .resolution
                .target_slot_at(self.index, at)?
                .ok_or_else(|| unsupported("compose.control", "unbound_previous_card"))?;
            if previous || siblings.is_some_and(|nodes| moved_to_hidden(nodes, slot)) {
                return Ok(Ref::Target { slot });
            }
            match own {
                None => reject("condition:object_now"),
                Some(own) if own.moved_before => reject("condition:object_moved"),
                // Each branch acts on one announced target only.
                Some(own) if own.read.get().is_some_and(|read| read != slot) => {
                    reject("condition:target_branch_scope")
                }
                Some(own) => {
                    own.read.set(Some(slot));
                    Ok(Ref::Target { slot })
                }
            }
        };
        let site = super::condition::Site {
            you: PlayerExpr::you(self.context),
            resolved: Some(&resolved),
            event_pattern: None,
            set: &set,
            amount: &|_| reject("condition:compare"),
            reject: &|what| unsupported("compose.control", format!("condition:{what}")),
            object: Some(&object),
            at: super::condition::ReadAt::Resolution,
            leaf: Some(&leaf),
            vars: self.vars,
        };
        let condition = super::condition::lower(&site, path, printed)?;
        if let Some((_, uses_result)) = result {
            *uses_result |= used.get();
        }
        Ok(condition)
    }

    /// CR 122.1, 608.2c, 608.2h: "if it has N or more [kind] counters on
    /// it", where "it" is this triggered ability's own source
    /// ([`super::condition::names_own_source`]), reads the source's counters
    /// at this point of the resolution: live while it is on the battlefield,
    /// as it last existed there once it left or phased out
    /// (`retain_source_lki`). CAP-46's card-level phase-out must keep that
    /// `retain_source_lki` call. The source must function from the
    /// battlefield, where its departure facts are kept (`source_zone`), and
    /// nothing earlier in this resolution may have moved it, since the kept
    /// facts would then not be the object "it" names (CR 400.7,
    /// `source_moved`; `may_move` decides). Unlike the trigger site,
    /// "any counter" is refused: no admitted sum over kinds exists.
    fn source_counters(
        &self,
        clause: &ast::Condition,
        source_moved: bool,
    ) -> Result<Option<Cond>, Failure> {
        let ast::Condition::IsFilter(is) = clause else {
            return Ok(None);
        };
        let (Some(trigger), Some(constraint)) =
            (self.trigger, super::condition::counter_comparison(is))
        else {
            return Ok(None);
        };
        if self.context != Context::Triggered
            || is.time.is_some()
            || !super::condition::names_own_source(&is.what, trigger.roles)
        {
            return Ok(None);
        }
        if trigger.zone != mtg_contracts::FunctioningZone::Battlefield {
            return reject("condition:source_zone");
        }
        if source_moved {
            return reject("condition:source_moved");
        }
        let (counter, cmp, value) =
            crate::operands::lower_counter_comparison(constraint, "condition")
                .map_err(|_| unsupported("compose.control", "condition:counter_comparison"))?;
        let Some(kind) = counter.filter(kir::CounterKind::admitted) else {
            return reject("condition:counter_kind");
        };
        Ok(Some(Cond::Compare {
            left: kir::Amount::CountersOn {
                object: Ref::Source,
                counter: Some(kind),
            },
            cmp,
            right: kir::Amount::fixed(value),
        }))
    }

    /// CR 400.7, 608.2h: the step of `nodes` whose result the present-tense
    /// "it" of the condition at `path` reads, if any. Four guards: the
    /// mention is bound to one object (the account's step result, or an
    /// announced target); the last step of `nodes` that may move an object
    /// is a performed exile of exactly that one object; the exile is face up
    /// (the kernel producer's result zone is exile; a face-down exile does
    /// not lower, `verb:exile:exiled_state`); and the site is this
    /// instruction's resolving condition, not a cast-time one.
    fn exiled_result(
        &self,
        path: &str,
        what: &ast::ObjectRef,
        nodes: &[Node],
    ) -> Result<Option<u32>, Failure> {
        if !matches!(what, ast::ObjectRef::It(_) | ast::ObjectRef::That(_)) {
            return Ok(None);
        }
        let at = format!("{path}/what");
        let slot = self.resolution.target_slot_at(self.index, &at)?;
        // A mention bound to a step's result must name an exile step's, and
        // that step must be the last printed one before this instruction, so
        // the last moving node below is that step's: the result of a reveal,
        // a choice or an earlier exile is not what a later exile moved.
        if slot.is_none()
            && !self
                .resolution
                .step_objects_at(self.index, &at)?
                .is_some_and(|step| {
                    self.exiles_at(step) && self.last_step_before(path).as_deref() == Some(step)
                })
        {
            return Ok(None);
        }
        let Some(last) = nodes.iter().rposition(|node| !keeps_objects(node)) else {
            return Ok(None);
        };
        let one = |amount: &kir::Amount| amount.as_fixed() == Some(&Quantity::from(1));
        let exiled = match kir::step_producer_verb(&nodes[last]) {
            Some((
                kir::Verb::ExileLibraryTop {
                    player: PlayerExpr::Is { .. },
                    amount,
                    until: None,
                },
                None,
            )) => slot.is_none() && one(amount),
            Some((
                kir::Verb::Move {
                    to: kir::Destination::Exile,
                    what,
                },
                None,
            )) => match (slot, what) {
                (
                    Some(slot),
                    SetExpr::One {
                        object: Ref::Target { slot: exiled },
                    },
                ) => *exiled == slot,
                (Some(slot), SetExpr::Targets { slots }) => slots == &[slot],
                (None, SetExpr::One { .. }) => true,
                _ => false,
            },
            _ => false,
        };
        if !exiled {
            return Ok(None);
        }
        u32::try_from(last)
            .map(Some)
            .map_err(|_| invalid("compose.control", "step index overflow"))
    }

    /// Whether the printed instruction at `step` exiles what it names.
    fn exiles_at(&self, step: &str) -> bool {
        let mut exiles = false;
        self.typed.visit_nodes(|at, node| {
            if at == step
                && let ast::AbilityNode::Effect(effect) = node
            {
                exiles |= match effect {
                    ast::Effect::Exile(_) => true,
                    ast::Effect::MoveZone(effect) => effect.to.zone == ast::Zone::Exile,
                    _ => false,
                };
            }
        });
        exiles
    }

    /// The path of the last printed step of the instructions before the one
    /// whose condition is at `path` (`…/effects/<i>/condition`).
    fn last_step_before(&self, path: &str) -> Option<String> {
        let owner = path.strip_suffix("/condition")?;
        let (prefix, index) = owner.rsplit_once("/effects/")?;
        let index: usize = index.parse().ok()?;
        let mut last: Option<((usize, usize), String)> = None;
        self.typed.visit_nodes(|at, node| {
            let ast::AbilityNode::Effect(_) = node else {
                return;
            };
            let Some((instruction, step)) = at
                .strip_prefix(prefix)
                .and_then(|rest| rest.strip_prefix("/effects/"))
                .and_then(|rest| rest.split_once("/steps/"))
            else {
                return;
            };
            if let (Ok(instruction), Ok(step)) = (instruction.parse(), step.parse()) {
                let order = (instruction, step);
                if instruction < index && last.as_ref().is_none_or(|(seen, _)| order > *seen) {
                    last = Some((order, at.to_owned()));
                }
            }
        });
        last.map(|(_, at)| at)
    }

    /// The printed conditions only a resolving instruction reads, at any
    /// level of the condition printed at `top`.
    /// CR 118.12: "if [player] does / doesn't / can't" reads the decision
    /// the one earlier decision step of this instruction recorded
    /// (`block_account::decisions_linked` ties it to the preceding
    /// sentence), and only that step's own decider may be named. "Doesn't"
    /// is any other record: declined, or unable.
    fn decision(
        &self,
        path: &str,
        top: &str,
        (who, outcome): (Option<&ast::PlayerRef>, ast::PlayerFilterPrecedingAction),
        siblings: Option<&[Node]>,
        uses_result: &std::cell::Cell<bool>,
    ) -> Result<Cond, Failure> {
        let (step, conditional) = (path == top)
            .then(|| siblings.and_then(decision_step))
            .flatten()
            .ok_or_else(|| unsupported("compose.control", "decision_step"))?;
        // CR 118.12, 608.2c: a conditional step whose condition failed made
        // no decision, so only "if [player] does" reads through it: what
        // "doesn't" or "can't" means when nothing was offered is unsettled.
        if conditional && outcome != ast::PlayerFilterPrecedingAction::Performed {
            return reject("decision:conditional_step");
        }
        let decider = match who {
            Some(_) => self.player(&format!("{path}/who"))?,
            None => PlayerExpr::you(self.context),
        };
        if siblings.and_then(|nodes| decider_of(&nodes[step as usize])) != Some(&decider) {
            return reject("decision_player");
        }
        uses_result.set(true);
        use ast::PlayerFilterPrecedingAction as O;
        let is = |is| Cond::Decision { step, is };
        Ok(match outcome {
            O::Performed => is(kir::StepDecision::Accepted),
            O::NotPerformed => Cond::Not {
                condition: Box::new(is(kir::StepDecision::Accepted)),
            },
            O::Unable => is(kir::StepDecision::Unable),
        })
    }

    fn leaf(
        &self,
        path: &str,
        top: &str,
        condition: &ast::Condition,
        siblings: Option<&[Node]>,
        uses_result: &std::cell::Cell<bool>,
    ) -> Result<Option<Cond>, Failure> {
        use ast::Condition as C;
        if let Some(read) = decision_read(condition) {
            return self
                .decision(path, top, read, siblings, uses_result)
                .map(Some);
        }
        // CR 601.2, 702.33d: this spell's committed cast: its phase and the
        // mana spent on it.
        // CR 608.2c, 707.10. The Time Spiral Remastered release notes,
        // Return to Dust entry, confirm the cast phase controls resolution
        // and leaves the second announced target intact, including on copies.
        // https://media.wizards.com/2021/downloads/TSR_Release_Notes/EN_MTGTSR_FAQ_20210118.pdf#page=70
        if self.context == Context::Spell
            && let Some(check) =
                super::turn_facts::spell_cast(condition, kir::HistoryWindow::CommittedCast)
        {
            return Ok(Some(check.query.compare(check.cmp, check.value)));
        }
        if self.context == Context::Triggered
            && matches!(condition, C::ManaSpentToCast(_))
            && let ast::Ability::Triggered(ability) = self.typed
            && let Some(check) = super::turn_facts::entry_mana(
                Some(&ability.trigger),
                self.resolution.block_refs(self.index)?,
                path,
                condition,
            )
        {
            return Ok(Some(check.query.compare(check.cmp, check.value)));
        }
        Ok(Some(match condition {
            // CR 608.2c, 701.20a, 701.20e: "if it's a [card filter]" of the
            // card an earlier inspection of this block looked at or revealed
            // reads that card while it stays where it was inspected. With no
            // card (an empty library) the condition is false.
            C::IsFilter(is)
                if path == top
                    && is.time.is_none()
                    && is.filter.cls == Some(ast::ObjectFilterCls::Card)
                    && let Some((var, _)) = crate::references::inspection(&is.what) =>
            {
                Cond::Exists {
                    set: SetExpr::Revealed {
                        var,
                        filter: crate::operands::lower_card_filter(&is.filter)?,
                        except: None,
                    },
                }
            }
            // CR 608.2h: "if it's a [card filter]" of the one object an
            // earlier step of this instruction exiled face up reads that
            // step's result: as it is in exile while it stays there, by its
            // recorded facts after it leaves. With no result (an empty
            // library) the condition is false. Only the whole condition:
            // a negation stays inside the filter ("nonland"), so "not" over
            // an empty result is never true.
            C::IsFilter(is)
                if path == top
                    && is.time.is_none()
                    && is.filter.cls == Some(ast::ObjectFilterCls::Card) =>
            {
                let Some(step) = siblings
                    .map(|nodes| self.exiled_result(path, &is.what, nodes))
                    .transpose()?
                    .flatten()
                else {
                    return Ok(None);
                };
                uses_result.set(true);
                Cond::Compare {
                    left: kir::Amount::Count {
                        set: SetExpr::Result {
                            step,
                            filter: crate::operands::lower_card_filter(&is.filter)?,
                            destination: Some(kir::ZoneExpr::Exile),
                        },
                    },
                    cmp: kir::Cmp::AtLeast,
                    right: kir::Amount::Fixed {
                        value: Quantity::from(1),
                    },
                }
            }
            // CR 608.2c: a printed count of an earlier card result reads
            // that step's objects.
            C::Count(count) if path == top && siblings.is_some() => {
                let Some((family, filter)) = crate::rules::card_result::card_result(&count.of)?
                else {
                    return reject("count_condition");
                };
                let producer =
                    crate::rules::card_result::producer(siblings.expect("guarded"), family)?;
                let step = u32::try_from(producer)
                    .map_err(|_| invalid("compose.control", "step index overflow"))?;
                let (cmp, value) = compare_fixed(&count.comparison)?;
                uses_result.set(true);
                Cond::Compare {
                    left: kir::Amount::Count {
                        set: SetExpr::Result {
                            step,
                            filter,
                            destination: None,
                        },
                    },
                    cmp,
                    right: kir::Amount::Fixed { value },
                }
            }
            // CR 702.33d: "if this spell was kicked" reads the spell's own
            // declared kicker cost.
            C::Kicked(clause)
                if self.context == Context::Spell
                    && matches!(clause.what.as_ref(), ast::ObjectRef::This(source) if source.noun == "spell")
                    && let Some(check) = turn_facts::kicked_cost(clause) =>
            {
                check.query.compare(check.cmp, check.value)
            }
            C::Variant28(_)
                if self.context == Context::Spell
                    && super::costs::this_spell_cost_paid(condition)
                    && let Some(identity) = self.optional_placement =>
            {
                kir::HistoryQuery::paid_cost(identity).compare(kir::Cmp::AtLeast, Quantity::from(1))
            }
            _ => return Ok(None),
        }))
    }

    /// The matching permanents "you" or an existential member controls.
    fn controlled(
        &self,
        player: PlayerExpr,
        filter: &ast::ObjectFilter,
    ) -> Result<SetExpr, Failure> {
        if !player.is_you()
            && !matches!(
                player,
                PlayerExpr::Is {
                    who: Ref::BoundVar { .. }
                }
            )
        {
            return reject("controller");
        }
        if filter.control.is_some() || filter.zone.is_some() {
            return reject("control_filter");
        }
        let mut pred = lower_filter(filter, self.context)?;
        pred.0.push(kir::Atom::ControlledBy { player });
        Ok(SetExpr::battlefield(pred))
    }
}

/// CR 118.12: the sibling immediately before the reader, when it records a
/// decision: one player's optional action or a resolution payment, possibly
/// under its own condition (`kir::decided_step`). An intervening instruction
/// cannot supply the dependency (as for [`paid_sentence`]). The flag says the
/// decision sits under a condition.
fn decision_step(siblings: &[Node]) -> Option<(u32, bool)> {
    let (last, _) = siblings.split_last()?;
    let (_, below) = kir::decided_step(last)?;
    Some((u32::try_from(siblings.len() - 1).ok()?, !below.is_empty()))
}

/// The one player who makes a decision step's decision: its chooser or
/// payer (CR 118.12, 608.2d).
fn decider_of(node: &Node) -> Option<&PlayerExpr> {
    let (node, _) = kir::decided_step(node)?;
    match node {
        Node::Optional { chooser, .. } => Some(chooser),
        Node::IfPays { payer, .. } | Node::UnlessPays { payer, .. } => Some(payer),
        _ => None,
    }
}

/// CR 118.12: "If [player] does / doesn't / can't": the printed decider
/// (`None` is "you") and the outcome the sentence reads. The one reading of
/// every decision condition.
pub(crate) fn decision_read(
    condition: &ast::Condition,
) -> Option<(Option<&ast::PlayerRef>, ast::PlayerFilterPrecedingAction)> {
    use ast::PlayerFilterPrecedingAction as O;
    match condition {
        ast::Condition::YouDo(_) => Some((None, O::Performed)),
        ast::Condition::YouDont(_) => Some((None, O::NotPerformed)),
        ast::Condition::PrecedingAction(read) => Some((Some(&read.who), read.outcome)),
        _ => None,
    }
}

/// A body whose every verb searches or shuffles `player`'s own library.
fn own_library(node: &Node, player: &PlayerExpr) -> bool {
    use kir::Verb;
    match node {
        Node::Seq(nodes) => nodes.iter().all(|node| own_library(node, player)),
        Node::Do(Verb::Search { player: p, search }) => {
            p == player && search.from == kir::SelectionZone::Library
        }
        Node::Do(Verb::Shuffle { player: p }) => p == player,
        _ => false,
    }
}

fn single_card(what: &ast::ObjectRef, kind: &str, class: Option<ast::ObjectFilterCls>) -> bool {
    let ast::ObjectRef::Filter(what) = what else {
        return false;
    };
    let ast::ObjectRefFilter {
        filter,
        count,
        up_to: None,
        group_constraints: None,
        random: None,
    } = what.as_ref()
    else {
        return false;
    };
    matches!(count.as_ref(), ast::Amount::Fixed(n) if n.value == 1)
        && matches!(filter.types.as_deref(), Some([name]) if name == kind)
        && filter.cls == class
        && matches!(
            present_fields(filter).as_slice(),
            ["types"] | ["types", "cls"]
        )
}

/// CR 107.3: a mana payment whose first symbol is {X}.
fn reads_x(costs: &[ast::Cost]) -> bool {
    matches!(costs, [ast::Cost::Mana(mana)] if mana.symbols.first().is_some_and(|symbol| symbol == "X"))
}

fn generic_mana(symbols: &[String]) -> Result<Quantity, Failure> {
    let mana = crate::ingest::activation_mana(symbols, "compose.control")?;
    if symbols.is_empty() || mana.x || !mana.hybrid.is_empty() || !mana.base.colored.is_empty() {
        return reject("payment:mana_symbol");
    }
    Ok(mana.base.generic)
}

/// CR 118.12a: the cost of one resolution payment. CR 107.3, 608.2h: an {X}
/// is `x`, the sentence's bound X, read when the payment is offered.
fn payment(costs: &[ast::Cost], x: Option<kir::Amount>) -> Result<ResolutionCost, Failure> {
    let [cost] = costs else {
        return reject("payment_shape");
    };
    match cost {
        ast::Cost::Mana(mana) if mana.multiplier.is_none() => {
            if mana.symbols.is_empty() {
                return reject("payment_shape");
            }
            let mana = crate::ingest::activation_mana(&mana.symbols, "compose.control")
                .map_err(|_| unsupported("compose.control", "payment:mana_symbol"))?;
            if !mana.hybrid.is_empty() {
                return reject("payment:mana_symbol");
            }
            let x = match (mana.x, x) {
                (false, None) => None,
                (true, Some(x)) => Some(x),
                _ => return reject("payment:mana_symbol"),
            };
            Ok(match x {
                None => ResolutionCost::mana(mana.base),
                Some(x) => {
                    let base = mana.base.generic;
                    ResolutionCost::mana(kir::ManaRequirement {
                        generic: if base == Quantity::from(0) {
                            x
                        } else {
                            kir::Amount::Sum {
                                terms: vec![kir::Amount::Fixed { value: base }, x],
                            }
                        },
                        colored: mana.base.colored,
                        hybrid_mana: vec![],
                    })
                }
            })
        }
        ast::Cost::PayLife(life) if life.multiplier.is_none() => Ok(ResolutionCost::PayLife {
            amount: kir::Amount::Fixed {
                value: fixed_positive_amount(&life.amount)?,
            },
        }),
        ast::Cost::Discard(discard)
            if discard.random.is_none()
                && matches!(discard.what.as_ref(), ast::CostDiscardWhat::ObjectRef(what)
                    if single_card(what, "artifact", Some(ast::ObjectFilterCls::Card))) =>
        {
            Ok(ResolutionCost::chosen(
                mtg_contracts::ChosenCostAction::Discard,
                1,
                kir::Pred(vec![kir::Atom::Type {
                    kind: CardKind::Artifact,
                }]),
            ))
        }
        _ => reject("payment_shape"),
    }
}

/// A fixed comparison: `ge`, `le` and `eq` directly, `gt`/`lt` as their
/// inclusive integer neighbour.
/// A comparison against a fixed non-negative amount, as an integer bound.
pub(super) fn compare_fixed(comparison: &ast::Comparison) -> Result<(Cmp, Quantity), Failure> {
    let ast::Amount::Fixed(fixed) = comparison.value.as_ref() else {
        return reject("comparison_shape");
    };
    let fixed = fixed.value;
    if fixed < 0 {
        return reject("comparison_shape");
    }
    let (cmp, n) = match comparison.op {
        ast::ComparisonOp::Ge => (Cmp::AtLeast, fixed),
        ast::ComparisonOp::Gt => (
            Cmp::AtLeast,
            fixed
                .checked_add(1)
                .ok_or_else(|| unsupported("compose.control", "comparison_range"))?,
        ),
        ast::ComparisonOp::Le => (Cmp::AtMost, fixed),
        ast::ComparisonOp::Lt if fixed > 0 => (Cmp::AtMost, fixed - 1),
        ast::ComparisonOp::Eq => (Cmp::Exactly, fixed),
        ast::ComparisonOp::Lt => return reject("comparison_op"),
    };
    Ok((cmp, Quantity::from(n)))
}

/// Attribute a wrapped node the kernel does not admit to this block
/// (`compose.control:kir_<error>`); definition admission repeats the check.
pub(super) fn admitted(
    peeled: &Peeled,
    instructions: &[Instruction],
    env: &kir::Env<'_>,
) -> Result<(), Failure> {
    if peeled.is_plain() {
        return Ok(());
    }
    for Instruction::Kernel { node, source_block } in instructions {
        if matches!(
            node,
            Node::Optional { .. }
                | Node::UnlessPays { .. }
                | Node::IfPays { .. }
                | Node::If { .. }
                | Node::Seq(_)
                | Node::Repeat { .. }
        ) {
            kir::check(node, env).map_err(|e| {
                unsupported(
                    "compose.control",
                    format!("kir {}", e.at_source_block(*source_block)),
                )
            })?;
        }
    }
    Ok(())
}

/// The core sentences before step `step` of sentence `sentence`.
fn prefix(
    sentences: &[ast::Sentence],
    sentence: usize,
    step: usize,
) -> crate::references::Copied<Vec<ast::Sentence>> {
    let mut out = sentences[..sentence].to_vec();
    if step > 0 {
        let mut partial = sentences[sentence].clone();
        partial.steps.truncate(step);
        out.push(partial);
    }
    crate::references::copied_sentences(sentences, out)
}

/// The block's units: each member of a top-level sequence, and each other
/// instruction. A sentence that reads an earlier step's result joins the
/// producer and itself into one sequence (`card_result::join_instructions`),
/// so a wrap measured in instructions could not reach one of its members.
fn units(instructions: &[Instruction]) -> Vec<(usize, &Node)> {
    let mut out = vec![];
    for (index, Instruction::Kernel { node, .. }) in instructions.iter().enumerate() {
        match node {
            Node::Seq(members) if !members.is_empty() => {
                out.extend(members.iter().map(|member| (index, member)))
            }
            node => out.push((index, node)),
        }
    }
    out
}

/// Nest the block's lowered instructions (`instructions[base..]`) under
/// their control. `count` lowers a prefix of the core sentences and returns
/// its instructions; each wrap's range is read, in units, from the prefixes
/// ending at its first and after its last step. A prefix must lower to the
/// block's own first units, or a later sentence regrouped them. Then fold
/// each inspection around its readers ([`super::inspection`]).
pub(super) fn apply(
    peeled: &Peeled,
    site: &Site<'_>,
    instructions: &mut Vec<Instruction>,
    base: usize,
    count: impl Fn(&[ast::Sentence]) -> Result<Vec<Instruction>, Failure>,
) -> Result<(), Failure> {
    wrap(peeled, site, instructions, base, count)?;
    super::inspection::fold(instructions, base)?;
    repeat(peeled, site, instructions, base)
}

/// CR 608.2c: "repeat this process" performs the block's instructions as one
/// body, then reads the closing sentence's condition over that pass's steps
/// (its decision or result reads name the body's members). "Once" / "N
/// times" caps the repeats; the kernel checker proves an uncapped repeat
/// ends (`kir::check`, `repeat:unbounded`).
fn repeat(
    peeled: &Peeled,
    site: &Site<'_>,
    instructions: &mut Vec<Instruction>,
    base: usize,
) -> Result<(), Failure> {
    let Some(tail) = &peeled.repeat else {
        return Ok(());
    };
    let block: Vec<Instruction> = instructions.drain(base..).collect();
    let Some(Instruction::Kernel { source_block, .. }) = block.first() else {
        return reject("empty_wrapped_range");
    };
    let source_block = *source_block;
    let mut members = Vec::with_capacity(block.len());
    for Instruction::Kernel {
        node,
        source_block: b,
    } in block
    {
        if b != source_block {
            return reject("mixed_source_blocks");
        }
        members.push(node);
    }
    if let [Node::Seq(_)] = members.as_slice()
        && let Some(Node::Seq(only)) = members.pop()
    {
        members = only;
    }
    let again = match &tail.condition {
        None => Cond::All { conditions: vec![] },
        Some((path, printed, unless)) => {
            let mut used = false;
            // CR 400.7: the body runs before each read, so any member
            // that may move an object may have moved the source.
            let moved = instructions
                .iter()
                .any(|Instruction::Kernel { node, .. }| may_move(node))
                || members.iter().any(may_move);
            let condition =
                site.condition(path, printed, Some((&members, &mut used)), None, moved)?;
            if *unless {
                Cond::Not {
                    condition: Box::new(condition),
                }
            } else {
                condition
            }
        }
    };
    instructions.push(Instruction::Kernel {
        node: Node::Repeat {
            body: Box::new(Node::Seq(members)),
            again,
            more: tail.times.map(|value| kir::Amount::Fixed {
                value: Quantity::from(value),
            }),
        },
        source_block,
    });
    Ok(())
}

fn wrap(
    peeled: &Peeled,
    site: &Site<'_>,
    instructions: &mut Vec<Instruction>,
    base: usize,
    count: impl Fn(&[ast::Sentence]) -> Result<Vec<Instruction>, Failure>,
) -> Result<(), Failure> {
    if peeled.is_plain() {
        return Ok(());
    }
    let block: Vec<Instruction> = instructions.drain(base..).collect();
    let source_block = match block.first() {
        Some(Instruction::Kernel { source_block, .. }) => *source_block,
        None => return reject("empty_wrapped_range"),
    };
    if block.iter().any(
        |Instruction::Kernel {
             source_block: b, ..
         }| *b != source_block,
    ) {
        return reject("mixed_source_blocks");
    }
    let block_units = units(&block);
    let total = block_units.len();
    // CR 400.7, 608.2c: the first unit before which an earlier instruction
    // or step may have moved an object; an "instead" condition starting
    // after it may not read its target now (`condition:object_moved`).
    let first_move = if instructions
        .iter()
        .any(|Instruction::Kernel { node, .. }| may_move(node))
    {
        0
    } else {
        block_units
            .iter()
            .position(|(_, node)| may_move(node))
            .unwrap_or(total)
    };
    let mut positions = BTreeMap::new();
    let mut position = |sentence: usize, step: usize| -> Result<usize, Failure> {
        // A boundary after a sentence's last step is the next sentence's start.
        let (sentence, step) = if step == peeled.sentences[sentence].steps.len() {
            (sentence + 1, 0)
        } else {
            (sentence, step)
        };
        if let Some(found) = positions.get(&(sentence, step)) {
            return Ok(*found);
        }
        let found = if sentence == 0 && step == 0 {
            0
        } else if sentence == peeled.sentences.len() && step == 0 {
            total
        } else {
            let prefix = count(&prefix(&peeled.sentences, sentence, step))?;
            let prefix = units(&prefix);
            if prefix.len() > total
                || prefix
                    .iter()
                    .zip(&block_units)
                    .any(|((_, a), (_, b))| a != b)
            {
                return reject("wrap_splits_instruction");
            }
            prefix.len()
        };
        positions.insert((sentence, step), found);
        Ok(found)
    };
    // Unit ranges, outermost first.
    let mut ranges = Vec::with_capacity(peeled.wraps.len());
    for (order, wrap) in peeled.wraps.iter().enumerate() {
        let (start, end) = (
            position(wrap.sentence, wrap.start)?,
            position(wrap.sentence, wrap.end)?,
        );
        if start >= end || end > total {
            return reject("empty_wrapped_range");
        }
        ranges.push((start, end, order, wrap));
    }
    ranges.sort_by_key(|(start, end, order, wrap)| {
        (*start, std::cmp::Reverse(*end), wrap.depth, *order)
    });
    // Each instruction's first unit; a range either covers whole
    // instructions or lies inside one sequence.
    let mut first = vec![total; block.len() + 1];
    for (unit, (index, _)) in block_units.iter().enumerate().rev() {
        first[*index] = unit;
    }
    for (start, end, _, wrap) in &ranges {
        let (from, to) = (block_units[*start].0, block_units[end - 1].0);
        if first[from] == *start && first[to + 1] == *end {
            continue;
        }
        let Instruction::Kernel {
            node: Node::Seq(members),
            ..
        } = &block[from]
        else {
            return reject("wrap_splits_instruction");
        };
        if from != to {
            return reject("wrap_splits_instruction");
        }
        // CR 608.2c: a wrap over several members becomes one member, which
        // would renumber every later read of a step at or after its start.
        // A member whose reads cannot be inspected has no such proof.
        let (start, end) = (start - first[from], end - first[from]);
        let from_start =
            |reads: std::collections::BTreeSet<u32>| reads.range(start as u32..).next().is_some();
        // CR 614.15: only one of the original and its alternative happens,
        // so no later step can read either's result or decision.
        if matches!(wrap.kind, Kind::Instead { .. })
            && members[end..].iter().any(|member| {
                kir::step_reads(member)
                    .is_none_or(|reads| reads.range(start as u32..end as u32).next().is_some())
            })
        {
            return reject("self_replacement_read");
        }
        if end - start > 1
            && members[start..]
                .iter()
                .any(|member| kir::step_reads(member).is_none_or(from_start))
        {
            return reject("wrap_renumbers_reads");
        }
        // A body of several members is its own `Seq`, which starts its own
        // numbering, so a member in it reading any step would be readdressed.
        // An alternative's single members are each a control body instead.
        if end - start > 1
            && !matches!(wrap.kind, Kind::Instead { .. })
            && members[start..end]
                .iter()
                .any(|member| kir::step_reads(member).is_none_or(|reads| !reads.is_empty()))
        {
            return reject("wrap_renumbers_reads");
        }
    }
    // A forest of properly nested ranges.
    #[derive(Clone)]
    struct Tree<'w> {
        start: usize,
        end: usize,
        kind: Option<&'w Kind<'w>>,
        children: Vec<Tree<'w>>,
    }
    fn insert<'w>(
        tree: &mut Tree<'w>,
        start: usize,
        end: usize,
        kind: &'w Kind,
    ) -> Result<(), Failure> {
        if let Some(last) = tree.children.last_mut()
            && start < last.end
        {
            if end > last.end {
                return reject("overlapping_control");
            }
            return insert(last, start, end, kind);
        }
        tree.children.push(Tree {
            start,
            end,
            kind: Some(kind),
            children: vec![],
        });
        Ok(())
    }
    let mut root = Tree {
        start: 0,
        end: total,
        kind: None,
        children: vec![],
    };
    for (start, end, _, wrap) in &ranges {
        insert(&mut root, *start, *end, &wrap.kind)?;
    }
    /// A wrap's node: its body is its one rendered node, or their sequence.
    fn wrap(
        child: &Tree<'_>,
        (mut body, linked): (Vec<Node>, bool),
        nodes: &[Node],
        uses_result: &mut bool,
        (site, first_move, repeat_moves): (&Site<'_>, usize, bool),
    ) -> Result<Node, Failure> {
        let body = if body.len() == 1 && !linked {
            body.remove(0)
        } else {
            Node::Seq(body)
        };
        let moved_before = first_move < child.start;
        site.node(
            child.kind.expect("wrap"),
            body,
            nodes,
            (moved_before, moved_before || repeat_moves),
            uses_result,
        )
    }
    /// Render units `tree.start..tree.end` of one sequence's `members`,
    /// whose first unit is `offset`; a wrap's siblings are that sequence's.
    fn in_sequence(
        tree: &Tree<'_>,
        members: &[Node],
        offset: usize,
        site: (&Site<'_>, usize, bool),
    ) -> Result<(Vec<Node>, bool), Failure> {
        let (mut nodes, mut uses_result) = (vec![], false);
        let mut at = tree.start;
        let mut children = tree.children.iter().peekable();
        while at < tree.end {
            if let Some(child) = children.next_if(|c| c.start == at) {
                let body = in_sequence(child, members, offset, site)?;
                let node = wrap(child, body, &nodes, &mut uses_result, site)?;
                nodes.push(node);
                at = child.end;
            } else {
                nodes.push(members[at - offset].clone());
                at += 1;
            }
        }
        Ok((nodes, uses_result))
    }
    /// Render units `tree.start..tree.end` of whole instructions. A
    /// sequence holding wraps renders them in place among its members.
    fn render(
        tree: &Tree<'_>,
        block: &[Instruction],
        units: &[(usize, &Node)],
        first: &[usize],
        site: (&Site<'_>, usize, bool),
    ) -> Result<(Vec<Node>, bool), Failure> {
        let (mut nodes, mut uses_result) = (vec![], false);
        let mut at = tree.start;
        let mut children = tree.children.iter().peekable();
        while at < tree.end {
            let index = units[at].0;
            let next = first[index + 1];
            if let Some(child) =
                children.next_if(|c| c.start == at && first[units[c.end - 1].0 + 1] == c.end)
            {
                let body = render(child, block, units, first, site)?;
                let node = wrap(child, body, &nodes, &mut uses_result, site)?;
                nodes.push(node);
                at = child.end;
                continue;
            }
            let Instruction::Kernel { node, .. } = &block[index];
            let inner: Vec<Tree<'_>> = std::iter::from_fn(|| children.next_if(|c| c.end <= next))
                .cloned()
                .collect();
            if let (false, Node::Seq(seq)) = (inner.is_empty(), node) {
                let tree = Tree {
                    start: at,
                    end: next,
                    kind: None,
                    children: inner,
                };
                nodes.push(Node::Seq(in_sequence(&tree, seq, at, site)?.0));
            } else {
                nodes.push(node.clone());
            }
            at = next;
        }
        Ok((nodes, uses_result))
    }
    // CR 400.7, 608.2c: in a repeated block a later member of one pass
    // runs before the next pass's reads.
    let repeat_moves =
        peeled.repeat.is_some() && block_units.iter().any(|(_, node)| may_move(node));
    let (mut nodes, linked) = render(
        &root,
        &block,
        &block_units,
        &first,
        (site, first_move, repeat_moves),
    )?;
    if linked {
        nodes = vec![Node::Seq(nodes)];
    }
    for node in nodes {
        instructions.push(Instruction::Kernel { node, source_block });
    }
    Ok(())
}

/// Whether `node` moves no object between zones: it is built only from
/// verbs that change players, counters, status, mana or permissions, and
/// payments of mana or life. A sacrifice or discard payment (CR 701.21,
/// 701.9), a subject choice, and any shape not listed here may move one.
pub(super) fn keeps_objects(node: &Node) -> bool {
    match node {
        Node::Do(verb) => matches!(
            verb,
            kir::Verb::GainLife { .. }
                | kir::Verb::LoseLife { .. }
                | kir::Verb::Tap { .. }
                | kir::Verb::Untap { .. }
                | kir::Verb::PutCounters { .. }
                | kir::Verb::GiveCounters { .. }
                | kir::Verb::RemoveCounters { .. }
                | kir::Verb::AddMana { .. }
                | kir::Verb::GrantPlay { .. }
                | kir::Verb::SetDesignation { .. }
        ),
        Node::Seq(nodes) => nodes.iter().all(keeps_objects),
        Node::If {
            then, otherwise, ..
        } => keeps_objects(then) && otherwise.as_deref().is_none_or(keeps_objects),
        Node::Optional { node, .. } => keeps_objects(node),
        Node::UnlessPays { payment, node, .. } | Node::IfPays { payment, node, .. } => {
            matches!(
                payment,
                ResolutionCost::Mana { .. } | ResolutionCost::PayLife { .. }
            ) && keeps_objects(node)
        }
        _ => false,
    }
}

/// An "instead" condition's read of its own announced target, now.
pub(super) struct OwnRead {
    /// Whether an earlier instruction or step may have moved an object.
    moved_before: bool,
    /// The target slot the condition reads now, if any.
    read: std::cell::Cell<Option<u32>>,
}

/// CR 400.7, 608.2c: whether performing `node` may put any object into a
/// zone, so that a later read of an announced target may not find the
/// object it named. This covers moves by explicit reference, by filter and
/// by mass, and costs paid with objects. Every verb is classified, so a new
/// verb must be decided here. Delayed and reflexive programs trigger only
/// after this resolution (CR 603.3).
fn may_move(node: &Node) -> bool {
    use kir::Verb as V;
    match node {
        Node::Do(verb) => match verb {
            V::CopySpell { .. }
            | V::ReturnFromLinkedExile
            | V::Draw { .. }
            | V::Destroy { .. }
            | V::Move { .. }
            | V::CreateTokens { .. }
            | V::Mill { .. }
            | V::ExileLibraryTop { .. }
            | V::Play { .. }
            | V::Discard { .. }
            | V::Sacrifice { .. }
            | V::Search { .. }
            | V::Counter { .. }
            | V::PartitionLibraryTop { .. } => true,
            // CR 702.26b, d: no zone change, but a later read treats a
            // phased-out permanent as though it doesn't exist.
            V::PhaseOut { .. } => true,
            // CR 704.3: damage is acted on by state-based actions, which
            // are not checked while a spell or ability resolves.
            V::RetargetSpell { .. }
            | V::SetDesignation { .. }
            | V::GainLife { .. }
            | V::LoseLife { .. }
            | V::Fight { .. }
            | V::Damage { .. }
            | V::Tap { .. }
            | V::Untap { .. }
            | V::GiveCounters { .. }
            | V::PutCounters { .. }
            | V::AddExistingCounters { .. }
            | V::RemoveCounters { .. }
            | V::GrantPlay { .. }
            | V::AddMana { .. }
            | V::AdditionalLandPlays { .. }
            | V::Attach { .. }
            | V::Continuous { .. }
            | V::RestrictCombat { .. }
            | V::InstallReplacement { .. }
            | V::InstallRule { .. }
            | V::ChangeFace { .. }
            | V::Shuffle { .. } => false,
        },
        Node::Seq(nodes) => nodes.iter().any(may_move),
        Node::If {
            then, otherwise, ..
        } => may_move(then) || otherwise.as_deref().is_some_and(may_move),
        Node::Optional { node, .. } => may_move(node),
        Node::UnlessPays { payment, node, .. } | Node::IfPays { payment, node, .. } => {
            may_move(node)
                || match payment {
                    ResolutionCost::Object { .. } => true,
                    ResolutionCost::Mana { .. }
                    | ResolutionCost::TapSource
                    | ResolutionCost::PayLife { .. }
                    | ResolutionCost::RemoveSourceCounters { .. }
                    | ResolutionCost::PlaceCounters { .. }
                    | ResolutionCost::Loyalty { .. } => false,
                }
        }
        Node::ForEach { body, .. } | Node::Inspect { body, .. } | Node::Repeat { body, .. } => {
            may_move(body)
        }
        Node::Choose { domain, body, .. } => {
            may_move(body)
                || matches!(domain, kir::ChoiceDomain::Instructions { options }
                    if options.iter().any(may_move))
        }
        Node::Delayed { .. } | Node::Reflexive { .. } => false,
    }
}

/// Whether `condition` reads announced target `slot` under a negation.
fn negates_target(condition: &Cond, slot: u32, negated: bool) -> bool {
    match condition {
        Cond::Satisfies {
            object: Ref::Target { slot: read },
            ..
        } => negated && *read == slot,
        Cond::Not { condition } => negates_target(condition, slot, !negated),
        Cond::AnyPlayer { condition, .. } => negates_target(condition, slot, negated),
        Cond::All { conditions } => conditions
            .iter()
            .any(|condition| negates_target(condition, slot, negated)),
        Cond::Satisfies { .. }
        | Cond::Compare { .. }
        | Cond::Among { .. }
        | Cond::Exists { .. }
        | Cond::Designated { .. }
        | Cond::Measured { .. }
        | Cond::Decision { .. } => false,
    }
}

/// Whether `node` is one verb acting on announced target `slot` alone, so
/// an illegal target leaves it nothing to do (CR 608.2b).
fn acts_only_on(node: &Node, slot: u32) -> bool {
    let only = |what: &SetExpr| match what {
        SetExpr::One {
            object: Ref::Target { slot: s },
        } => *s == slot,
        SetExpr::Targets { slots } => slots == &[slot],
        _ => false,
    };
    match node {
        Node::Do(
            kir::Verb::Move { what, .. }
            | kir::Verb::Destroy { what, .. }
            | kir::Verb::Tap { what }
            | kir::Verb::Untap { what },
        ) => only(what),
        _ => false,
    }
}

/// CR 400.7j: an earlier step moved announced target `slot` to its owner's
/// hand or library, a hidden zone.
fn moved_to_hidden(nodes: &[Node], slot: u32) -> bool {
    nodes.iter().any(|node| {
        matches!(
            kir::step_producer_verb(node),
            Some((
                kir::Verb::Move {
                    what,
                    to: kir::Destination::OwnerHand
                        | kir::Destination::OwnerLibraryTop
                        | kir::Destination::OwnerLibraryBottom
                        | kir::Destination::OwnerLibraryBottomRandom
                        | kir::Destination::OwnerLibraryShuffled,
                },
                _,
            )) if match what {
                SetExpr::One { object: Ref::Target { slot: s } } => *s == slot,
                SetExpr::Targets { slots } => slots == &[slot],
                _ => false,
            }
        )
    })
}

/// Whether `node`, or a step of its sequence, is a condition.
fn conditional_step(node: &Node) -> bool {
    match node {
        Node::If { .. } => true,
        Node::Seq(members) => members.iter().any(conditional_step),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::step_shape::reads_x;
    use serde_json::{Value, json};

    /// The peeled control borrows its printed sentences: a test's live as
    /// long as the test process.
    fn peel_printed(effects: &[Value]) -> Result<Peeled<'static>, Failure> {
        let typed: Vec<ast::Sentence> = effects
            .iter()
            .map(|value| ast::Sentence::deserialize(value).unwrap())
            .collect();
        peel(Vec::leak(typed))
    }

    /// `apply` over one sentence of four steps that lowers as
    /// `block` (a prefix of k steps lowers as `prefix(k)`), with a "you may"
    /// over steps `start..end`.
    fn wrap_steps(
        block: Vec<Node>,
        prefix: impl Fn(usize) -> Vec<Node>,
        start: usize,
        end: usize,
    ) -> Result<Vec<Node>, Failure> {
        wrap_kind(Kind::Optional { who: None }, block, prefix, start, end)
    }

    fn wrap_kind(
        kind: Kind,
        block: Vec<Node>,
        prefix: impl Fn(usize) -> Vec<Node>,
        start: usize,
        end: usize,
    ) -> Result<Vec<Node>, Failure> {
        let step = json!({"effect": "draw", "who": {"player": "you"},
                          "amount": {"amount": "fixed", "value": 1}});
        let steps = vec![step; 4];
        let peeled = Peeled {
            sentences: crate::references::Copied::new(vec![
                ast::Sentence::deserialize(json!({ "steps": steps })).unwrap(),
            ]),
            wraps: vec![Wrap {
                sentence: 0,
                start,
                end,
                depth: 1,
                kind,
            }],
            repeat: None,
        };
        let raw: Value = serde_json::from_str(include_str!(
            "../../../../tests/fixtures/cards/1e080c7d-102c-4d28-bcb9-62b36d400d13.json"
        ))
        .unwrap();
        let resolution = resolution::Resolution::proved(
            serde_json::from_value(json!({
                "artifactKind": "oracle-resolution", "schemaVersion": 1, "faces": [],
            }))
            .unwrap(),
        );
        let site = Site {
            resolution: &resolution,
            index: 0,
            typed: &ast::Ability::deserialize(&raw["faces"][0]["result"]["abilities"][0]).unwrap(),
            context: Context::Spell,
            optional_placement: None,
            vars: &VarIds::default(),
            trigger: None,
        };
        let kernel = |node| Instruction::Kernel {
            node,
            source_block: 0,
        };
        let mut instructions: Vec<_> = block.into_iter().map(kernel).collect();
        apply(&peeled, &site, &mut instructions, 0, |sentences| {
            Ok(prefix(sentences.iter().map(|s| s.steps.len()).sum())
                .into_iter()
                .map(kernel)
                .collect())
        })?;
        Ok(instructions
            .into_iter()
            .map(|Instruction::Kernel { node, .. }| node)
            .collect())
    }

    /// CR 608.2c: a sentence that reads an earlier step joins the block
    /// into one sequence; a wrap of some of its members renders in place.
    /// A wrap over several members is admitted only when no member at or
    /// after its start reads a step at or after it, since the wrap would
    /// renumber that read, and no wrapped member reads a step, since its
    /// `Seq` body numbers from its own start (`wrap_renumbers_reads`). A wrap across a
    /// sequence's edge, or over a prefix that lowers to other units, splits
    /// an instruction (`wrap_splits_instruction`).
    #[test]
    fn wraps_inside_a_joined_sequence_render_in_place_or_reject() {
        let you = PlayerExpr::you(Context::Spell);
        let gain = |n: i64| {
            Node::Do(kir::Verb::GainLife {
                player: you.clone(),
                amount: kir::Amount::fixed(n),
            })
        };
        let read = |step| {
            Node::Do(kir::Verb::GainLife {
                player: you.clone(),
                amount: kir::Amount::Var {
                    of: Ref::StepResult {
                        step,
                        role: kir::StepRole::Amount,
                    },
                },
            })
        };
        let optional = |node| Node::Optional {
            chooser: you.clone(),
            node: Box::new(node),
        };
        // Step 3 reads step `reads`; every prefix of two or more steps joins.
        let members = |reads| vec![gain(0), gain(1), gain(2), read(reads)];
        let joined = |reads| {
            move |k: usize| -> Vec<Node> {
                match k {
                    0 => vec![],
                    1 => vec![gain(0)],
                    k => vec![Node::Seq(members(reads)[..k].to_vec())],
                }
            }
        };
        let block = |reads| vec![Node::Seq(members(reads))];
        // One member, in place: every read keeps its step.
        assert_eq!(
            wrap_steps(block(1), joined(1), 1, 2).unwrap(),
            vec![Node::Seq(vec![
                gain(0),
                optional(gain(1)),
                gain(2),
                read(1)
            ])]
        );
        // Two members, the later read before the wrap: admitted.
        assert_eq!(
            wrap_steps(block(0), joined(0), 1, 3).unwrap(),
            vec![Node::Seq(vec![
                gain(0),
                optional(Node::Seq(vec![gain(1), gain(2)])),
                read(0)
            ])]
        );
        // Two members, a later read of a wrapped step: rejected.
        for reads in [1, 2] {
            let failure = wrap_steps(block(reads), joined(reads), 1, 3).unwrap_err();
            assert_eq!(failure.reason, "wrap_renumbers_reads", "reads {reads}");
        }
        // Two members, one of them reading a step before the wrap: its
        // `Seq` body would number that read from its own start. Rejected.
        let failure = wrap_steps(block(0), joined(0), 2, 4).unwrap_err();
        assert_eq!(failure.reason, "wrap_renumbers_reads");
        // A range across a joined sequence's edge splits it.
        let split = |k: usize| match k {
            0 => vec![],
            1 => vec![gain(0)],
            2 => vec![Node::Seq(vec![gain(0), gain(1)])],
            _ => vec![Node::Seq(vec![gain(0), gain(1)]), gain(2), read(0)][..k - 1].to_vec(),
        };
        let failure = wrap_steps(split(4), split, 1, 3).unwrap_err();
        assert_eq!(failure.reason, "wrap_splits_instruction");
        // A prefix that lowers to other units than the block's own.
        let regrouped = |k: usize| match k {
            1 => vec![gain(9)],
            k => joined(0)(k),
        };
        let failure = wrap_steps(block(0), regrouped, 1, 3).unwrap_err();
        assert_eq!(failure.reason, "wrap_splits_instruction");
    }

    /// CR 601.2c, 608.2c, 614.15: the account's answer for each of the
    /// alternative's references is a referent fixed by the block or one
    /// the original names, never a result of either branch.
    #[test]
    fn an_alternative_names_only_the_originals_referents() {
        use resolution::vocabulary::{
            LitSelection, PlayerRelation, RefEntryDerived, RefEntryDerivedDerived,
            RefEntryEvaluated, RefEntryRef, ResolvedRefSource, ResolvedRefStepResult,
            ResolvedRefTarget, StepResultRole,
        };
        let base = "/effects/0/steps/1";
        let row = |at: &str, referent: ResolvedRef| {
            RefEntry::Ref(Box::new(RefEntryRef {
                path: format!("{base}/{at}"),
                scope: None,
                r#ref: Box::new(referent),
            }))
        };
        let target = |slot| ResolvedRef::Target(Box::new(ResolvedRefTarget { slot }));
        let result = |step: &str| {
            ResolvedRef::StepResult(Box::new(ResolvedRefStepResult {
                step: step.into(),
                role: StepResultRole::Objects,
            }))
        };
        let owner = |at: &str, of| {
            RefEntry::Derived(Box::new(RefEntryDerived {
                path: format!("{base}/{at}"),
                scope: None,
                derived: Box::new(RefEntryDerivedDerived {
                    relation: PlayerRelation::Owner,
                    of: Box::new(of),
                }),
            }))
        };
        let source = || ResolvedRef::Source(Box::new(ResolvedRefSource {}));
        let earlier = "/effects/0/steps/0";
        let original = vec![
            row("original/what", target(0)),
            row("original/source", source()),
            row("original/to", result(earlier)),
        ];
        let with = |extra: Vec<RefEntry>| {
            let mut refs = original.clone();
            refs.extend(extra);
            names_only_the_originals(&refs, base)
        };
        // Dark Temper: "the creature" is the original's target.
        assert!(with(vec![row("instead/0/what", target(0))]));
        // The source, an evaluated selection and an earlier step's result
        // the original names too announce and bind nothing new.
        assert!(with(vec![
            row("instead/0/what", source()),
            RefEntry::Evaluated(Box::new(RefEntryEvaluated {
                path: format!("{base}/instead/1/what"),
                scope: None,
                evaluated: LitSelection::Selection,
            })),
            row("instead/1/to", result(earlier)),
        ]));
        // Bloodchief's Thirst: a target the original does not announce,
        // directly or as a derived owner.
        assert!(!with(vec![row("instead/0/what", target(1))]));
        assert!(!with(vec![owner("instead/0/to", target(1))]));
        // A step result the original does not read.
        assert!(!with(vec![row(
            "instead/0/what",
            result("/effects/0/steps/2")
        )]));
        // A result of either branch, even one the original reads itself.
        let mut refs = original.clone();
        refs.push(row(
            "original/1/what",
            result(&format!("{base}/original/0")),
        ));
        refs.push(row("instead/0/what", result(&format!("{base}/original/0"))));
        assert!(!names_only_the_originals(&refs, base));
        // A row of another step is not the alternative's.
        let mut refs = original.clone();
        refs.push(row("condition/what", target(1)));
        assert!(names_only_the_originals(&refs, base));
    }

    /// CR 614.15, 608.2c: since only one alternative happens, no later
    /// step reads either (`self_replacement_read`).
    #[test]
    fn instead_alternatives_are_never_read() {
        let you = PlayerExpr::you(Context::Spell);
        let gain = |player: PlayerExpr, n: i64| {
            Node::Do(kir::Verb::GainLife {
                player,
                amount: kir::Amount::fixed(n),
            })
        };
        let read = |step| {
            Node::Do(kir::Verb::GainLife {
                player: you.clone(),
                amount: kir::Amount::Var {
                    of: Ref::StepResult {
                        step,
                        role: kir::StepRole::Amount,
                    },
                },
            })
        };
        let condition: ast::Condition =
            serde_json::from_value(serde_json::json!({"condition": "your-turn"})).unwrap();
        let instead = || Kind::Instead {
            path: "/effects/0/condition".into(),
            condition: &condition,
            choice: false,
        };
        // A later step of the joined sequence reads the original or the
        // alternative.
        for step in [0, 1] {
            let members = vec![gain(you.clone(), 1), gain(you.clone(), 3), read(step)];
            let prefix = |k: usize| match k {
                0 => vec![],
                1 => vec![members[0].clone()],
                k => vec![Node::Seq(members[..k].to_vec())],
            };
            let block = vec![Node::Seq(members.clone())];
            let failure = wrap_kind(instead(), block, prefix, 0, 2).unwrap_err();
            assert_eq!(failure.reason, "self_replacement_read", "reads {step}");
        }
    }

    #[test]
    fn a_strict_comparison_at_the_integer_limit_rejects() {
        let gt = |value: i64| json!({"op": "gt", "value": {"amount": "fixed", "value": value}});
        let comparison =
            |value: serde_json::Value| compare_fixed(&ast::Comparison::deserialize(value).unwrap());
        assert_eq!(
            comparison(gt(3)).unwrap(),
            (Cmp::AtLeast, Quantity::from(4))
        );
        let failure = comparison(gt(i64::MAX)).unwrap_err();
        assert_eq!(failure.reason, "comparison_range");
    }

    #[test]
    fn dependent_clauses_read_only_their_immediate_optional_payment() {
        let pay = json!({"steps": [{
            "effect": "pay-cost", "who": {"player": "you"}, "optional": true,
            "costs": [{"cost": "mana", "symbols": ["1"]}]
        }]});
        let draw = json!({"steps": [{
            "effect": "draw", "who": {"player": "you"}, "amount": {"amount": "fixed", "value": 1}
        }]});
        let mut paid = draw.clone();
        paid["conditionKind"] = json!("if");
        paid["condition"] = json!({"condition": "you-do"});
        let mut declined = paid.clone();
        declined["condition"] = json!({"condition": "you-dont"});
        let peeled = peel_printed(&[pay.clone(), paid.clone(), pay.clone(), declined]).unwrap();
        let typed_draw = ast::Sentence::deserialize(&draw).unwrap();
        assert_eq!(*peeled.sentences, [typed_draw.clone(), typed_draw]);
        assert!(matches!(peeled.wraps.as_slice(), [first, second]
            if first.sentence == 0 && second.sentence == 1
            && matches!(&first.kind, Kind::Pays { path, unless: false, .. }
                if path == "/effects/0/steps/0")
            && matches!(&second.kind, Kind::Pays { path, unless: true, .. }
                if path == "/effects/2/steps/0")));
        let separated = peel_printed(&[pay.clone(), draw, paid.clone()]).unwrap();
        assert!(
            !separated
                .wraps
                .iter()
                .any(|w| matches!(w.kind, Kind::Pays { .. }))
        );
        let mut repeated = pay;
        repeated["steps"][0]["forEach"] = json!({"types": ["creature"]});
        let repeated = ast::Sentence::deserialize(&repeated).unwrap();
        let paid = ast::Sentence::deserialize(&paid).unwrap();
        assert!(paid_sentence(&repeated, Some(&paid)).is_none());
    }

    #[test]
    fn unless_pays_uses_one_fixed_resolution_payment_condition() {
        let mut sentence = json!({
            "conditionKind": "unless",
            "condition": {
                "condition": "pays", "who": {"player": "you"},
                "cost": [{"cost": "mana", "symbols": ["1"]}]
            },
            "steps": [{
                "effect": "draw", "who": {"player": "you"},
                "amount": {"amount": "fixed", "value": 1}
            }]
        });
        let peeled = peel_printed(std::slice::from_ref(&sentence)).unwrap();
        assert!(matches!(peeled.wraps.as_slice(), [wrap]
            if matches!(&wrap.kind, Kind::UnlessPays { path, condition }
                if path == "/effects/0/condition"
                    && matches!(payment(&condition.cost, None), Ok(ResolutionCost::Mana { cost }) if cost.colored.is_empty() && cost.hybrid_mana.is_empty()))));
        sentence["condition"]["multiplier"] = json!({"amount": "fixed", "value": 2});
        let Err(failure) = peel_printed(&[sentence]) else {
            panic!("a repeated payment needs its own lowering");
        };
        assert_eq!(
            (failure.path.as_str(), failure.reason.as_str()),
            ("compose.control", "payment_shape")
        );
    }

    /// CR 614.15, 601.2b-d: one alternative to one step peels as both
    /// steps under one wrap; "you may [Y] instead" (whose decline performs
    /// the original), or an alternative announcing its own targets, rejects.
    #[test]
    fn self_replacement_peels_each_announced_branch() {
        let step = json!({
            "effect": "self-replacement",
            "original": {
                "effect": "draw", "who": {"player": "you"},
                "amount": {"amount": "fixed", "value": 2}
            },
            "instead": [{
                "effect": "draw", "who": {"player": "you"},
                "amount": {"amount": "fixed", "value": 3}
            }],
            "condition": {
                "condition": "kicked", "what": {"ref": "this", "noun": "spell"},
                "comparison": {"op": "ge", "value": {"amount": "fixed", "value": 1}}
            },
            "targetPolicy": "retain-original"
        });
        let peel_one = |step: &Value| peel_printed(&[json!({"steps": [step]})]);
        let peeled = peel_one(&step).unwrap();
        assert!(matches!(peeled.wraps.as_slice(), [wrap]
            if (wrap.start, wrap.end) == (0, 2)
            && matches!(&wrap.kind, Kind::Instead { path, .. }
                if path == "/effects/0/steps/0/condition")));
        // CR 614.15: one sentence's steps and their printed alternative
        // steps are each one branch.
        let draw = |n: i64| {
            json!({"effect": "draw", "who": {"player": "you"},
                                   "amount": {"amount": "fixed", "value": n}})
        };
        let mut sentence = step.clone();
        sentence["original"] = json!({"sequence": [{"steps": [draw(4), draw(1)]}]});
        sentence["instead"] = json!([draw(5), draw(2)]);
        let peeled = peel_one(&sentence).unwrap();
        let wraps: Vec<_> = peeled
            .wraps
            .iter()
            .map(|wrap| (wrap.start, wrap.end, matches!(wrap.kind, Kind::Branch)))
            .collect();
        assert_eq!(wraps, [(0, 4, false), (0, 2, true), (2, 4, true)]);
        let mut targets = step.clone();
        targets["targetPolicy"] = json!("alternative-by-kicker");
        // Two sentences replaced at once are not one instruction.
        let mut sentences = sentence.clone();
        sentences["original"] = json!({"sequence": [{"steps": [draw(4)]}, {"steps": [draw(1)]}]});
        for step in [targets, sentences] {
            let Err(failure) = peel_one(&step) else {
                panic!("{step} was admitted");
            };
            assert_eq!(failure.reason, "self_replacement_shape");
        }
    }

    /// CR 608.2c-d: "X. If C, you may Y instead" is the controller's
    /// choice. Another chooser, or a printed "you may [X]" original with or
    /// without the choice, rejects by name.
    #[test]
    fn instead_choices_are_the_controllers() {
        let draw = |n: i64| {
            json!({"effect": "draw", "who": {"player": "you"},
                   "amount": {"amount": "fixed", "value": n}})
        };
        let step = json!({
            "effect": "self-replacement",
            "original": draw(1),
            "condition": {"condition": "your-turn"},
            "instead": [draw(2)],
            "targetPolicy": "retain-original",
            "replacementChoice": {"who": {"player": "you"}, "declined": "original"}
        });
        let peel_one = |step: &Value| peel_printed(&[json!({"steps": [step]})]);
        let kinds: Vec<_> = peel_one(&step)
            .unwrap()
            .wraps
            .iter()
            .map(|wrap| match &wrap.kind {
                Kind::Instead { choice, .. } => (wrap.start, wrap.end, *choice),
                other => panic!("{other:?}"),
            })
            .collect();
        assert_eq!(kinds, [(0, 2, true)]);
        // Emeria Shepherd's printed original (oracle-ast cut 6c844ef3).
        let mut may = step.clone();
        may["original"] = json!({
            "effect": "return-to-hand",
            "what": {"ref": "target", "filter": {"nonTypes": ["land"], "cls": "card",
                     "permanent": true, "zone": {"zone": "graveyard", "owner": "your"}},
                     "count": {"amount": "fixed", "value": 1}, "selectionId": "line:1:12"},
            "to": "your",
            "optional": true
        });
        let mut opponent = step.clone();
        opponent["replacementChoice"]["who"] = json!({"player": "each-opponent"});
        let mut unchosen = may.clone();
        unchosen
            .as_object_mut()
            .unwrap()
            .remove("replacementChoice");
        for (step, reason) in [
            (opponent, "instead_chooser"),
            (may, "instead_optional_original"),
            (unchosen, "instead_optional_original"),
        ] {
            let Err(failure) = peel_one(&step) else {
                panic!("{step} was admitted");
            };
            assert_eq!(failure.reason, reason);
        }
    }

    #[test]
    fn nested_groups_over_the_same_steps_keep_printed_ancestry() {
        let group = |who: &str, steps: Value| json!({"effect": "optional-group", "who": {"player": who}, "steps": steps});
        let draw = json!({"effect": "draw", "who": {"player": "you"},
                          "amount": {"amount": "fixed", "value": 1}});
        let peeled =
            peel_printed(&[json!({"steps": [group("you", json!([group("you", json!([draw]))]))]})])
                .unwrap();
        let whos: Vec<_> = peeled
            .wraps
            .iter()
            .map(|w| match &w.kind {
                Kind::Optional { who } => who.clone().unwrap(),
                other => panic!("{other:?}"),
            })
            .collect();
        // The outer group precedes the inner one over the same range, so
        // the stable nesting order encloses the inner choice in the outer.
        assert_eq!(
            whos,
            ["/effects/0/steps/0/who", "/effects/0/steps/0/steps/0/who"]
        );
        assert!(
            peeled
                .wraps
                .iter()
                .all(|w| (w.start, w.end, w.depth) == (0, 1, 1))
        );
    }

    #[test]
    fn prefixes_keep_bindings_and_clip_per_step_evidence() {
        let peeled = peel_printed(&[json!({
            "steps": [{
                "effect": "optional-group", "who": {"player": "you"}, "steps": [{
                    "effect": "tap", "optional": true, "decidedBy": {"player": "you"},
                    "what": {"ref": "target", "filter": {"types": ["creature"]},
                             "count": {"amount": "fixed", "value": 1}, "selectionId": "line:0:8"}
                }, {
                    "effect": "draw", "who": {"player": "you"}, "amount": {"amount": "x"}
                }]
            }],
            "bindings": [{"variable": "x", "value": {"amount": "fixed", "value": 1}}]
        })])
        .unwrap();
        let short = prefix(&peeled.sentences, 0, 1);
        let [short] = short.as_slice() else {
            panic!("expected one partial sentence");
        };
        let whole = &peeled.sentences[0];
        assert_eq!(short.steps, whole.steps[..1]);
        assert!(!reads_x(&short.steps[0]));
        assert!(reads_x(&whole.steps[1]));
        assert_eq!(short.bindings, whole.bindings);
        assert!(
            matches!(&peeled.wraps[1].kind, Kind::Optional { who: Some(path) }
            if path == "/effects/0/steps/0/steps/0/decidedBy")
        );
    }

    #[test]
    fn empty_and_qualified_optional_groups_reject_at_control() {
        let mut group = json!({
            "effect": "optional-group", "who": {"player": "you"}, "steps": []
        });
        for qualified in [false, true] {
            if qualified {
                group["steps"] = json!([{
                    "effect": "draw", "who": {"player": "you"},
                    "amount": {"amount": "fixed", "value": 1}
                }]);
                group["optional"] = json!(true);
            }
            let Err(failure) = peel_printed(&[json!({"steps": [group]})]) else {
                panic!("an empty or qualified group was admitted");
            };
            assert_eq!(failure.path, "compose.control");
            assert_eq!(failure.reason, "optional_group_shape");
        }
    }

    #[test]
    fn optional_bodies_are_verbs_whose_feasibility_is_decided() {
        use kir::Verb;
        let you = PlayerExpr::you(Context::Triggered);
        let draw = Node::Do(Verb::Draw {
            player: you.clone(),
            amount: kir::Amount::fixed(1),
        });
        let tap = Node::Do(Verb::Tap {
            what: SetExpr::One {
                object: kir::Ref::Target { slot: 0 },
            },
        });
        assert!(kir::optional_feasible(&draw) && kir::optional_feasible(&tap));
        assert!(kir::optional_feasible(&Node::Seq(vec![draw.clone(), tap])));
        // A group cannot wrap a private selection in a yes/no prompt.
        let mut search = kir::SearchSpec {
            group: None,
            filter: kir::Pred(vec![]),
            maximum: kir::Amount::fixed(1),
            to: kir::Destination::OwnerHand,
            reveal: false,
            from: kir::SelectionZone::Library,
            optional: false,
        };
        let choice_body = |search| {
            Node::Seq(vec![
                Node::Do(Verb::Search {
                    player: you.clone(),
                    search,
                }),
                draw.clone(),
            ])
        };
        assert!(kir::optional_feasible(&choice_body(search.clone())));
        for zone in [kir::SelectionZone::Hand, kir::SelectionZone::Graveyard] {
            search.from = zone;
            assert!(!kir::optional_feasible(&choice_body(search.clone())));
            let choice = Node::Do(Verb::Search {
                player: you.clone(),
                search: search.clone(),
            });
            assert!(!own_library(&choice, &you));
        }
        // CR 120.1, 400.7: a damage source and recipient, and the source's
        // own incarnation, are read live before the choice is offered.
        let damage = Node::Do(Verb::damage(
            kir::Ref::Source,
            kir::DamageTo::Ref {
                who: kir::Ref::Target { slot: 0 },
            },
            kir::Amount::fixed(1),
        ));
        let bounce = Node::Do(Verb::Move {
            what: SetExpr::One {
                object: kir::Ref::Source,
            },
            to: kir::Destination::OwnerHand,
        });
        assert!(kir::optional_feasible(&damage) && kir::optional_feasible(&bounce));
        // An optional sacrifice is a resolution payment (CR 118.12), and
        // nested control is not a verb.
        let sacrifice = Node::Do(Verb::Sacrifice {
            player: you.clone(),
            count: Some(kir::Amount::fixed(1)),
            what: kir::SetExpr::battlefield(kir::Pred(vec![])),
            greatest_power: false,
        });
        assert!(!kir::optional_feasible(&sacrifice));
        assert!(!kir::optional_feasible(&Node::Optional {
            chooser: you,
            node: Box::new(draw),
        }));
    }

    const ETHER_WELL: &str =
        include_str!("../../../../tests/fixtures/cards/a2b6faca-3321-45d2-a027-ff3a8ae61f10.json");

    /// Ether Well with its one block's effects edited.
    fn ether_well_with(edit: impl FnOnce(&mut Value)) -> crate::compose::tests::EditedSource {
        crate::compose::tests::edit_source(ETHER_WELL, |row| {
            let result = &mut row["faces"][0]["result"];
            edit(&mut result["abilities"][0]["effects"]);
            result["lines"][0]["ability"] = result["abilities"][0].clone();
        })
    }

    fn ether_well_compiled<'a>(
        fixture: impl Into<crate::compose::tests::Fixture<'a>>,
    ) -> CompileResult {
        crate::compose::tests::compile(crate::tests::CURRENT, fixture)
    }

    /// The spell's one instruction, which the kernel checker admitted.
    fn only_instruction(compiled: CompileResult) -> (Vec<TargetDomain>, Node) {
        let CompileResult::Lowered { definition } = compiled else {
            panic!("must lower: {compiled:?}");
        };
        let program = definition.spell.expect("spell program");
        let [Instruction::Kernel { node, .. }] = <[Instruction; 1]>::try_from(program.instructions)
            .unwrap_or_else(|rest| panic!("one instruction: {rest:?}"));
        let domains = program
            .targets
            .iter()
            .map(|target| target.domain.clone())
            .collect();
        (domains, node)
    }

    /// The rule 1 shape over target 0: `If(C) { Seq[Optional{you, Y},
    /// If(Not(Accepted)) { X }] } otherwise { X }`; returns C.
    fn chosen_instead(node: &Node, original: &Node, replacement: &Node) -> Cond {
        let Node::If {
            condition,
            then,
            otherwise: Some(otherwise),
        } = node
        else {
            panic!("an If with both branches: {node:?}");
        };
        assert_eq!(**otherwise, *original);
        let you = PlayerExpr::you(Context::Spell);
        assert_eq!(
            **then,
            Node::Seq(vec![
                Node::Optional {
                    chooser: you,
                    node: Box::new(replacement.clone()),
                },
                Node::If {
                    condition: Cond::Not {
                        condition: Box::new(Cond::Decision {
                            step: 0,
                            is: kir::StepDecision::Accepted,
                        }),
                    },
                    then: Box::new(original.clone()),
                    otherwise: None,
                },
            ])
        );
        condition.clone()
    }

    fn library(to: kir::Destination) -> Node {
        Node::Do(kir::Verb::Move {
            what: SetExpr::target(0),
            to,
        })
    }

    /// "Put target creature on top of its owner's library. If that creature
    /// is red, you may put it on the bottom of its owner's library instead."
    /// (Ether Well.) CR 608.2c: the condition is read before either branch,
    /// so "that creature" is the announced target as it is now; nothing
    /// earlier moved it. The controller may choose Y in place of X (608.2d).
    #[test]
    fn instead_condition_reads_its_own_unmoved_target_now() {
        let (targets, node) = only_instruction(ether_well_compiled(ETHER_WELL));
        assert!(matches!(
            targets.as_slice(),
            [TargetDomain::BattlefieldPermanent]
        ));
        let condition = chosen_instead(
            &node,
            &library(kir::Destination::OwnerLibraryTop),
            &library(kir::Destination::OwnerLibraryBottom),
        );
        let Cond::Satisfies {
            object: Ref::Target { slot: 0 },
            filter,
        } = condition
        else {
            panic!("a present read of target 0: {condition:?}");
        };
        assert_eq!(
            serde_json::to_value(&filter).unwrap(),
            json!([{"atom": "color", "color": "R"}])
        );
    }

    /// The read is general object facts, not a creature rule: an artifact
    /// target with a type condition lowers by the same rule.
    #[test]
    fn instead_condition_reads_a_noncreature_target_by_the_same_rule() {
        let artifact = ether_well_with(|effects| {
            let step = &mut effects[0]["steps"][0];
            step["original"]["what"]["filter"] = json!({"types": ["artifact"]});
            step["condition"]["what"]["filter"] = json!({"types": ["artifact"]});
            step["condition"]["filter"] = json!({"types": ["creature"]});
        });
        let (_, node) = only_instruction(ether_well_compiled(&artifact));
        let condition = chosen_instead(
            &node,
            &library(kir::Destination::OwnerLibraryTop),
            &library(kir::Destination::OwnerLibraryBottom),
        );
        assert!(matches!(
            condition,
            Cond::Satisfies {
                object: Ref::Target { slot: 0 },
                ..
            }
        ));
    }

    /// Neighbours, each failing one guard of the present read:
    /// * an earlier mass move by filter may have moved the target, which
    ///   would then be a new object (CR 400.7): `object_moved`;
    /// * an illegal target reads false (CR 608.2b), so "isn't red" would
    ///   choose a branch on that false read: `negated_target_read`;
    /// * a branch acting beyond the target (here on every creature) would
    ///   still do something with an illegal target: `target_branch_scope`.
    ///
    /// A printed "you may" original keeps `instead_optional_original`
    /// (`instead_choices_are_the_controllers`).
    #[test]
    fn instead_target_reads_reject_each_unproved_guard() {
        let mass = ether_well_with(|effects| {
            let earlier = json!({"steps": [{"effect": "return-to-hand",
                "what": {"ref": "all", "filter": {"types": ["creature"]}}, "to": "owner"}]});
            effects.as_array_mut().unwrap().insert(0, earlier);
        });
        let negated = ether_well_with(|effects| {
            let condition = &mut effects[0]["steps"][0]["condition"];
            *condition = json!({"condition": "not", "of": condition.clone()});
        });
        let wider = ether_well_with(|effects| {
            effects[0]["steps"][0]["instead"][0] = json!({"effect": "put-counters",
                "on": {"ref": "all", "filter": {"types": ["creature"]}},
                "counter": {"type": "+1/+1"}, "count": {"amount": "fixed", "value": 1}});
        });
        for (edited, expected) in [
            (mass, "condition:object_moved"),
            (negated, "condition:negated_target_read"),
            (wider, "condition:target_branch_scope"),
        ] {
            match ether_well_compiled(&edited) {
                CompileResult::Unsupported { reason, .. } => {
                    assert_eq!(reason, expected)
                }
                other => panic!("{expected}: {other:?}"),
            }
        }
    }

    /// Every verb is classified for the present read; an earlier step that
    /// moves nothing (a life gain, a tap) leaves the target unmoved.
    #[test]
    fn earlier_moves_are_any_zone_change() {
        let you = PlayerExpr::you(Context::Spell);
        let gain = Node::Do(kir::Verb::GainLife {
            player: you.clone(),
            amount: kir::Amount::fixed(1),
        });
        let mill = Node::Do(kir::Verb::Mill {
            player: you.clone(),
            amount: kir::Amount::fixed(1),
        });
        assert!(!may_move(&gain));
        assert!(may_move(&mill));
        assert!(may_move(&Node::Optional {
            chooser: you,
            node: Box::new(Node::Seq(vec![gain, mill])),
        }));
    }

    const DRAGSTER: &str =
        include_str!("../../../../tests/fixtures/cards/6aa96a6e-9a88-4662-aa26-b4c16c0ef650.json");

    /// Daredevil Dragster with its end-of-combat ability edited.
    fn dragster_with(edit: impl FnOnce(&mut Value)) -> crate::compose::tests::EditedSource {
        crate::compose::tests::edit_source(DRAGSTER, |row| {
            let result = &mut row["faces"][0]["result"];
            edit(&mut result["abilities"][0]);
            result["lines"][0]["ability"] = result["abilities"][0].clone();
        })
    }

    /// CR 608.2c, 608.2h: the source's counters are read only when the
    /// account proves nothing earlier in this resolution may have moved it
    /// and the kind is one admitted kind, not a sum over every kind.
    #[test]
    fn source_counter_reads_reject_each_unproved_guard() {
        let earlier_mass = dragster_with(|ability| {
            let effects = &mut ability["effects"];
            effects[0]["steps"]
                .as_array_mut()
                .unwrap()
                .push(json!({"effect": "return-to-hand",
                "what": {"ref": "all", "filter": {"types": ["artifact"]}}, "to": "owner"}));
            effects[1]["steps"].as_array_mut().unwrap().remove(0);
        });
        let kind = dragster_with(|ability| {
            ability["effects"][1]["condition"]["filter"]["counterConstraints"][0]["counter"] =
                json!({"type": "time"});
        });
        let any_kind = dragster_with(|ability| {
            ability["effects"][1]["condition"]["filter"]["counterConstraints"][0]["counter"] =
                json!("any");
        });
        let instead = dragster_with(|ability| {
            let block = &mut ability["effects"][1];
            let condition = block.as_object_mut().unwrap().remove("condition").unwrap();
            block.as_object_mut().unwrap().remove("conditionKind");
            let draw = block["steps"][1].clone();
            let sacrifice = block["steps"][0].clone();
            block["steps"] = json!([{"effect": "self-replacement", "original": draw,
                "condition": condition, "instead": [sacrifice], "targetPolicy": "retain-original"}]);
        });
        for (edited, expected) in [
            // An "instead" site has no ordered siblings to clear the source.
            (instead, "condition:source_moved"),
            (earlier_mass, "condition:source_moved"),
            // A rules counter (CR 122.1, time) has no plain kind to read;
            // the trigger site's lowering refuses it the same way.
            (kind, "condition:counter_comparison"),
            (any_kind, "condition:counter_kind"),
        ] {
            match ether_well_compiled(&edited) {
                CompileResult::Unsupported { reason, .. } => assert_eq!(reason, expected),
                other => panic!("{expected}: {other:?}"),
            }
        }
    }
}
