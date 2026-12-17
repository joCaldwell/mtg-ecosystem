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
//! Pinned Comprehensive Rules 2026-11-06:
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use kir::{Cmp, Cond, Node, Ref, ResolutionCost};
use resolution::vocabulary::{RefEntry, ResolvedRef};

mod group_may;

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

    /// CR 608.2d, 118.12: no repeat, and only choice and payment wraps
    /// ("you may", "unless [a player] pays", "you may [cost]. If you do"):
    /// what a spell's mode admits.
    pub(super) fn choices_only(&self) -> bool {
        self.repeat.is_none()
            && self.wraps.iter().all(|wrap| {
                matches!(
                    wrap.kind,
                    Kind::Optional { .. } | Kind::Pays { .. } | Kind::UnlessPays { .. }
                )
            })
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
    if crate::rules::reveal::top_card_pair(effects) || crate::rules::reveal::until_asks(effects) {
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
        if let Some((step, unless, named)) =
            paid_sentence(sentence, printed.peek().map(|(_, next)| *next))
        {
            // CR 107.3f: an X only the payment prints is the payer's
            // choice, which the "If you do" sentence reads.
            if pays_x(sentence, printed.peek().map(|(_, next)| *next)) {
                crate::references::payment_binds_x(
                    format!("{root}/effects/{}", index + 1),
                    format!("{root}/effects/{index}/steps/0"),
                );
            }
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

/// CR 603.12, 701.21a: `sentence` is "[you] may sacrifice [an object]"
/// whose payment the reflexive `next` reads; that body's "that [object]"
/// is the sacrificed permanent (CR 608.2h).
pub(crate) fn reflexive_sacrifice(sentence: &ast::Sentence, next: &ast::Sentence) -> bool {
    reflexive_reader(next)
        && matches!(
            paid_sentence(sentence, Some(next)),
            Some((PaymentStep::Sacrifice(_), false, _))
        )
}

/// CR 107.3f: `sentence` is an optional mana payment printing {X} that
/// the "If you do" sentence `next` reads.
pub(super) fn pays_x(sentence: &ast::Sentence, next: Option<&ast::Sentence>) -> bool {
    matches!(paid_sentence(sentence, next), Some((PaymentStep::Pay(pay), false, _))
        if reads_x(&pay.costs) && next.is_some_and(|next| !reflexive_reader(next)))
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
            // CR 608.2c: "you may play [it] ... if [condition]" is checked
            // as the instruction is performed, as a printed "if" sentence is.
            if let (ast::Effect::PlayCard(play), ast::Effect::PlayCard(printed)) = (&mut core, step)
                && let Some(condition) = printed.instruction.condition.as_deref()
            {
                play.instruction.condition = None;
                wraps.push(Wrap {
                    sentence,
                    start,
                    end: start + 1,
                    depth: 2,
                    kind: Kind::Condition {
                        path: format!("{path}/instruction/condition"),
                        condition,
                        unless: false,
                    },
                });
            }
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
            E::Attach($effect) => $fields,
            E::CardType($effect) => $fields,
            E::Choice($effect) => $fields,
            E::CopyCard($effect) => $fields,
            E::CreateToken($effect) => $fields,
            E::CreatureType($effect) => $fields,
            E::Damage($effect) => $fields,
            E::DeclareTarget($effect) => $fields,
            E::DistributeCounters($effect) => $fields,
            E::Exile($effect) => $fields,
            E::GainAbilities($effect) => $fields,
            E::MoveCounters($effect) => $fields,
            E::MoveZone($effect) => $fields,
            E::PutCounters($effect) => $fields,
            E::RemoveCounters($effect) => $fields,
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

/// CR 608.2d: a typed action's printed "may" and its chooser: `Some(None)`
/// is decided by the action's own subject.
pub(crate) fn may_decider(step: &ast::Effect) -> Option<Option<&ast::PlayerRef>> {
    let (optional, chooser) =
        may_fields!(step, effect => (&effect.optional, effect.decided_by.as_deref()), return None);
    optional.as_ref()?;
    Some(chooser)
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

/// CR 614.15: "twice that much ... instead" scales the original
/// instruction before damage. Its source, target selection and every
/// other qualifier must be identical.
pub(crate) fn doubled_damage(replacement: &ast::EffectSelfReplacement) -> Option<&ast::Effect> {
    let sides = instead(replacement).ok()?;
    let ([original @ ast::Effect::Damage(first)], [ast::Effect::Damage(second)]) =
        (sides.original.as_slice(), sides.alternatives.as_slice())
    else {
        return None;
    };
    if sides.choice
        || !matches!(second.amount.as_ref(), ast::Amount::Twice(n)
        if matches!(n.of.as_ref(), ast::Amount::ThatMuch(_)))
    {
        return None;
    }
    let mut retained = (**second).clone();
    retained.amount = first.amount.clone();
    (retained == **first).then_some(*original)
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
        // CR 207.2c: an ability word has no rules meaning.
        ability_word: _,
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

/// The referent an account row answers with.
fn referent(entry: &RefEntry) -> Option<&ResolvedRef> {
    match entry {
        RefEntry::Ref(row) => Some(&row.r#ref),
        RefEntry::Derived(row) => Some(&row.derived.of),
        RefEntry::Evaluated(_) => None,
    }
}

/// CR 608.2c, 614.15: whether a row whose path `from` accepts names the
/// result of a step inside `half`.
fn names_result_of(refs: &[RefEntry], half: &str, from: impl Fn(&str) -> bool) -> bool {
    refs.iter().any(|entry| {
        from(resolution::entry_path(entry))
            && matches!(referent(entry), Some(ResolvedRef::StepResult(result))
                if result.step.starts_with(half))
    })
}

/// CR 601.2c, 608.2c, 614.15: whether every referent the account answers
/// for the alternatives of the self-replacement at `base` is one the
/// original names too, so the alternative announces and binds nothing new.
/// The source, a controller, an attached host and the trigger event's
/// object or player are fixed by the block. A target, step result, bound
/// value, linked result or announced X must be the original's own, except a
/// value the alternative itself binds ("each opponent and each creature they
/// control"). No alternative names a result of the original or the
/// condition: only one branch happens. It may name its own ("search ..., put
/// them onto the battlefield") when `reads_no_step`: none of its lowered
/// instructions still reads a step by index, which a branch numbers for
/// itself (`wrap_renumbers_reads`). An evaluated selection is chosen as the
/// alternative resolves.
fn names_only_the_originals(refs: &[RefEntry], base: &str, reads_no_step: bool) -> bool {
    let named = |prefix: String| {
        refs.iter()
            .filter(move |entry| resolution::entry_path(entry).starts_with(&prefix))
            .filter_map(referent)
    };
    let original: Vec<&ResolvedRef> = named(format!("{base}/original/")).collect();
    let (inside, own) = (format!("{base}/"), format!("{base}/instead/"));
    named(own.clone()).all(|referent| match referent {
        ResolvedRef::Source(_)
        | ResolvedRef::Controller(_)
        | ResolvedRef::AttachedTo(_)
        | ResolvedRef::EventObject(_)
        | ResolvedRef::EventMembers(_)
        | ResolvedRef::SourceSuccessor(_)
        | ResolvedRef::EventPlayer(_) => true,
        ResolvedRef::StepResult(result) if result.step.starts_with(&inside) => {
            reads_no_step && result.step.starts_with(&own)
        }
        ResolvedRef::BoundVar(var) if var.id.starts_with(&own) => true,
        ResolvedRef::Target(_)
        | ResolvedRef::SpellTarget(_)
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
        targets: &[TargetSpec],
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
            // Unknown reads are not proof of none.
            let reads_no_step =
                |half: &Node| kir::step_reads(half).is_some_and(|reads| reads.is_empty());
            let refs = self.resolution.block_refs(self.index)?;
            let first = format!("{base}/original/");
            if !names_only_the_originals(refs, base, reads_no_step(&replacement))
                || names_result_of(refs, &first, |at| at.starts_with(&first))
                    && !reads_no_step(&original)
            {
                return reject("self_replacement_binding");
            }
            // Only one half happens, so nothing after it can name either's
            // result.
            let whole = format!("{base}/");
            if names_result_of(refs, &whole, |at| !at.starts_with(&whole)) {
                return reject("self_replacement_read");
            }
            let own = OwnRead {
                moved_before,
                read: std::cell::Cell::new(None),
            };
            let condition = self.condition(
                path,
                condition,
                None,
                Some(&own),
                (true, !moved_before, false),
            )?;
            if let Some(slot) = own.read.get() {
                // CR 608.2b: an illegal target "fails to determine any such
                // information", which the read reports as false. Under a
                // negation that false would choose a branch, so no negation
                // may hold the read; and whichever branch then runs acts
                // only on that illegal target, so it does nothing.
                // https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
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
            // https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
            return Ok(Node::If {
                condition,
                then: Box::new(optional_or(
                    PlayerExpr::you(self.context),
                    replacement,
                    original.clone(),
                )?),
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
                if let Some(path) = who
                    && let Some(group) = group_may::chooser(self, path)
                {
                    return group_may::lower(self.vars, group, *node);
                }
                let chooser = match who {
                    Some(path) => self.player(path)?,
                    None => PlayerExpr::you(self.context),
                };
                return optional(chooser, node);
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
                let x = crate::references::payment_x_var(path);
                let payment = match step {
                    PaymentStep::Pay(pay) => {
                        self.implicit_payer(
                            &format!("{path}/who"),
                            &format!("{path}/costs/0/payer"),
                            &payer,
                        )?;
                        if x.is_none() && reads_x(&pay.costs) {
                            return reject("payment:x_unread");
                        }
                        payment(
                            &pay.costs,
                            x.map(|id| kir::Amount::Var {
                                of: kir::Ref::BoundVar { id },
                            }),
                        )?
                    }
                    PaymentStep::Sacrifice(sacrifice) => payment(
                        &[ast::Cost::Sacrifice(Box::new(ast::CostSacrifice {
                            what: sacrifice.what.clone(),
                        }))],
                        None,
                    )?,
                };
                // CR 603.12: "when you do" reads the paid object's event; only
                // a sacrifice's event has a frozen consumer yet.
                if matches!(&*node, Node::Reflexive { .. })
                    && payment.chosen_object().is_some_and(|cost| {
                        cost.action != mtg_contracts::ChosenCostAction::Sacrifice
                    })
                {
                    return reject("reflexive:object_payment");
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
                        x,
                        node,
                    }
                }
            }
            // CR 118.12a: the named player's refusal applies the body.
            Kind::UnlessPays { path, condition } => {
                let payer = self.payer(path, &condition.who, &node, targets)?;
                let payment = self.condition_payment(
                    condition,
                    path.strip_suffix("/condition")
                        .and_then(crate::references::payment_x),
                )?;
                with_decider(self.vars, payer, |payer| Node::UnlessPays {
                    payer,
                    payment,
                    node,
                })
            }
            Kind::Condition {
                path,
                condition,
                unless,
            } => {
                // CR 608.2b-c: "if it's ... attach ... to it" reads
                // the same announced permanent the action would affect.
                let action = match &*node {
                    Node::Optional { node, .. } => &**node,
                    action => action,
                };
                let own = action.attachment_operands().map(|_| OwnRead {
                    moved_before: moved_before || source_moved,
                    read: std::cell::Cell::new(None),
                });
                let condition = self.condition(
                    path,
                    condition,
                    Some((siblings, uses_result)),
                    own.as_ref(),
                    (source_moved, !moved_before, *unless),
                )?;
                if let Some(slot) = own.and_then(|own| own.read.get())
                    && (*unless
                        || negates_target(&condition, slot, false)
                        || !matches!(action.attachment_operands(), Some((_, Ref::Target { slot: host })) if host == slot))
                {
                    return reject("condition:target_branch_scope");
                }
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
            contains_x: false,
        }))
    }

    /// The payer the condition names; the cost's implicit payer, when the
    /// resolution records one, is the same player.
    fn payer(
        &self,
        path: &str,
        player: &ast::PlayerRef,
        node: &Node,
        targets: &[TargetSpec],
    ) -> Result<PlayerExpr, Failure> {
        let who = format!("{path}/who");
        let implicit = format!("{path}/cost/0/payer");
        let payer = self.player(&who)?;
        self.implicit_payer(&who, &implicit, &payer)?;
        // CR 700.2d: the account numbers a mode's target past earlier
        // occurrences. Translate only the counter's own target.
        if let PlayerExpr::ControllerOf {
            object: Ref::Target { slot: account },
        } = payer
            && matches!(player, ast::PlayerRef::Controller(_))
            && let Node::Do(Verb::Counter {
                what: object @ Ref::Target { slot },
            }) = node
        {
            if targets
                .get(*slot as usize)
                .and_then(|target| crate::references::slot_of_selection(&target.selection_id))
                != Some(i64::from(account))
            {
                return reject("payer_disagrees");
            }
            return Ok(PlayerExpr::ControllerOf { object: *object });
        }
        Ok(payer)
    }

    /// A cost's implicit payer, when the resolution binds one, is exactly
    /// the explicit payer at `who`: the same reference repeated (CR
    /// 118.12a), or a binding that resolves to that player; any other
    /// binding contradicts it.
    fn implicit_payer(&self, who: &str, path: &str, payer: &PlayerExpr) -> Result<(), Failure> {
        if self.resolution.binds(self.index, path)?
            && !self.resolution.repeats_ref(self.index, who, path)?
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
    /// `unmoved`: no earlier unit may have moved anything; `unless`: the
    /// site applies its body when the condition is false.
    fn condition(
        &self,
        path: &str,
        printed: &ast::Condition,
        result: Option<(&[Node], &mut bool)>,
        own: Option<&OwnRead>,
        (source_moved, unmoved, unless): (bool, bool, bool),
    ) -> Result<Cond, Failure> {
        let used = std::cell::Cell::new(false);
        let now_read = std::cell::Cell::new(None::<u32>);
        let siblings = result.as_ref().map(|(siblings, _)| *siblings);
        let leaf = |at: &str, clause: &ast::Condition| {
            if let Some(read) =
                self.source_comparison(clause, source_moved || siblings.is_none())?
            {
                return Ok(Some(read));
            }
            self.leaf(at, path, clause, siblings, &used)
        };
        let set = |filter: &ast::ObjectFilter, controller: Option<PlayerExpr>| match controller {
            Some(player) => self.controlled(player, filter),
            None if matches!(
                filter.zone.as_deref(),
                Some(ast::ZoneRef {
                    zone: ast::Zone::Graveyard,
                    ..
                })
            ) =>
            {
                let kir::Amount::Count { set } = crate::operands::lower_count_with(
                    filter,
                    self.context,
                    None,
                    crate::operands::lower_card_filter,
                )?
                else {
                    return reject("count_condition");
                };
                Ok(set)
            }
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
            if let Some(found) = self.mention_now(at, own, source_moved, unmoved && !previous)?
                && (!previous || matches!(found, Ref::EventObject { .. }))
            {
                if let Ref::Target { slot } = found {
                    now_read.set(Some(slot));
                }
                return Ok(found);
            }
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
            // CR 107.3a, 608.2c: "if X is N or more" reads the announced X
            // the block account bound at the compared value.
            amount: &|at, value| match value {
                ast::Amount::X(_) => {
                    match super::turn_facts::reference(self.resolution.block_refs(self.index)?, at)
                    {
                        Some(ResolvedRef::AnnouncedX(_)) => Ok(kir::Amount::announced_x()),
                        _ => reject("condition:compare_x_binding"),
                    }
                }
                _ => reject("condition:compare"),
            },
            reject: &|what| unsupported("compose.control", format!("condition:{what}")),
            object: Some(&object),
            at: super::condition::ReadAt::Resolution,
            leaf: Some(&leaf),
            vars: self.vars,
        };
        let condition = super::condition::lower(&site, path, printed)?;
        // CR 608.2b: an illegal target reads false; under a negation,
        // printed or an "unless", that false would choose the branch.
        if let Some(slot) = now_read.get()
            && negates_target(&condition, slot, unless)
        {
            return reject("condition:negated_target_read");
        }
        if let Some((_, uses_result)) = result {
            *uses_result |= used.get();
        }
        Ok(condition)
    }

    /// CR 608.2h: the object a resolving condition's mention names, read as
    /// it is now. An announced target only while no
    /// earlier instruction may have moved anything (CR 400.7); the source's
    /// host and a trigger's event object through their 608.2h readers; the
    /// source only while it has not moved. `None` leaves the mention to the
    /// existing reads.
    fn mention_now(
        &self,
        at: &str,
        own: Option<&OwnRead>,
        source_moved: bool,
        unmoved: bool,
    ) -> Result<Option<Ref>, Failure> {
        let refs = self.resolution.block_refs(self.index)?;
        Ok(match super::turn_facts::reference(refs, at) {
            Some(ResolvedRef::Target(_)) if own.is_none() && unmoved => self
                .resolution
                .target_slot_at(self.index, at)?
                .map(|slot| Ref::Target { slot }),
            Some(ResolvedRef::AttachedTo(_)) if self.context != Context::Spell && unmoved => {
                Some(Ref::AttachedTo)
            }
            Some(ResolvedRef::EventObject(row)) => self.trigger.and_then(|trigger| {
                resolution::object_role(&row.role)
                    .filter(|&role| trigger.roles.supplies_object(role))
                    .map(|role| Ref::EventObject { role })
            }),
            Some(ResolvedRef::Source(_))
                if !source_moved
                    && self
                        .trigger
                        .is_some_and(|t| t.zone == mtg_contracts::FunctioningZone::Battlefield) =>
            {
                Some(Ref::Source)
            }
            _ => None,
        })
    }

    /// CR 113.7a, 122.1, 608.2c/h: read this triggered source's power or
    /// counters now, using retained facts after departure or phasing. A
    /// move by this effect could change the referent (CR 400.7).
    fn source_comparison(
        &self,
        clause: &ast::Condition,
        source_moved: bool,
    ) -> Result<Option<Cond>, Failure> {
        let Some(trigger) = self.trigger else {
            return Ok(None);
        };
        let own = |what: &ast::ObjectRef| {
            self.context == Context::Triggered
                && super::condition::names_own_source(what, trigger.roles)
        };
        let power = |comparison: &ast::Comparison| -> Result<_, Failure> {
            let (cmp, n) = compare_fixed(comparison)?;
            // CR 107.1b: StatOf clamps negative values to zero, which
            // preserves comparison against a positive lower bound.
            if cmp != Cmp::AtLeast || n <= Quantity::zero() {
                return reject("condition:source_power");
            }
            Ok((
                kir::Amount::StatOf {
                    object: Ref::Source,
                    stat: kir::Stat::Power,
                },
                cmp,
                n,
            ))
        };
        let (left, cmp, value) = match clause {
            ast::Condition::IsFilter(is) if is.time.is_none() && own(&is.what) => {
                if let Some(constraint) = super::condition::counter_comparison(is) {
                    let (counter, cmp, value) =
                        crate::operands::lower_counter_comparison(constraint, "condition")
                            .map_err(|_| {
                                unsupported("compose.control", "condition:counter_comparison")
                            })?;
                    let Some(kind) = counter.filter(kir::CounterKind::admitted) else {
                        return reject("condition:counter_kind");
                    };
                    (
                        kir::Amount::CountersOn {
                            object: Ref::Source,
                            counter: Some(kind),
                        },
                        cmp,
                        value,
                    )
                } else if let Some([property]) = is.filter.properties.as_deref()
                    && property.property == ast::PropertyConstraintProperty::Power
                    && crate::operands::present_fields(&is.filter) == ["properties"]
                {
                    power(&property.comparison)?
                } else {
                    return Ok(None);
                }
            }
            ast::Condition::Compare(test)
                if let ast::Amount::Attribute(attribute) = test.value.as_ref()
                    && attribute.attribute == ast::PropertyConstraintProperty::Power
                    && own(&attribute.of) =>
            {
                power(&test.comparison)?
            }
            _ => return Ok(None),
        };
        if trigger.zone != mtg_contracts::FunctioningZone::Battlefield {
            return reject("condition:source_zone");
        }
        if source_moved {
            return reject("condition:source_moved");
        }
        Ok(Some(Cond::Compare {
            left,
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
                    to: kir::Destination::Exile { .. },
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
            && let Some((_, query)) = super::turn_facts::paid_cost_read(condition)
            && let ast::Ability::Triggered(ability) = self.typed
            && matches!(&*ability.trigger, ast::Trigger::Enters(_))
            && let refs = self.resolution.block_refs(self.index)?
            && super::turn_facts::names_own_entry(refs, path)
        {
            return Ok(Some(query.compare(kir::Cmp::AtLeast, Quantity::from(1))));
        }
        if self.context == Context::Triggered
            && matches!(condition, C::ManaSpentToCast(_))
            && let ast::Ability::Triggered(ability) = self.typed
            && let refs = self.resolution.block_refs(self.index)?
            && let Some(check) =
                super::turn_facts::entry_mana(Some(&ability.trigger), refs, path, condition)
                    .or_else(|| super::turn_facts::event_mana(refs, path, condition))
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
                        filter: if self.context == Context::Triggered {
                            crate::operands::lower_linked_card_filter(&is.filter)?
                        } else {
                            crate::operands::lower_card_filter(&is.filter)?
                        },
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
            C::Count(count)
                if path == top
                    && siblings.is_some()
                    && matches!(
                        count.of.relation.as_deref(),
                        Some(ast::ObjectRelation::EventResult(_))
                    ) =>
            {
                let Some((family, filter)) =
                    crate::rules::card_result::card_result(&count.of, self.context)?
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
            // CR 601.2a, 707.10: "if this spell was [not] cast from Z" reads
            // the spell's own committed cast; a copy was not cast, so it
            // reads false both ways. Only the whole condition: a printed
            // "not" over it would read true for a copy.
            C::WasCast(cast)
                if path == top
                    && self.context == Context::Spell
                    && matches!(cast.what.as_ref(), ast::ObjectRef::This(source) if source.noun == "spell")
                    && cast.by.is_none()
                    && cast.when.is_none()
                    && let Some((zone, negated)) =
                        match (cast.from.as_deref(), cast.not_from.as_deref()) {
                            (Some(zone), None) => rules::cast_origin(zone).map(|z| (z, false)),
                            (None, Some(zone)) => rules::cast_origin(zone).map(|z| (z, true)),
                            _ => None,
                        } =>
            {
                let read =
                    |query: kir::HistoryQuery| query.compare(Cmp::AtLeast, Quantity::from(1));
                let from = read(kir::HistoryQuery::own_cast_from(zone));
                if negated {
                    Cond::All {
                        conditions: vec![
                            read(kir::HistoryQuery::own_cast()),
                            Cond::Not {
                                condition: Box::new(from),
                            },
                        ],
                    }
                } else {
                    from
                }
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

/// CR 107.3: a mana payment whose first symbol is {X}.
fn reads_x(costs: &[ast::Cost]) -> bool {
    matches!(costs, [ast::Cost::Mana(mana)] if mana.symbols.first().is_some_and(|symbol| symbol == "X"))
}

fn generic_mana(symbols: &[String]) -> Result<Quantity, Failure> {
    let mana = crate::ingest::activation_mana(symbols, "compose.control")?;
    if symbols.is_empty() || mana.x > 0 || !mana.hybrid.is_empty() || !mana.base.colored.is_empty()
    {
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
                (0, None) => None,
                (1, Some(x)) => Some(x),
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
                        contains_x: true,
                    })
                }
            })
        }
        ast::Cost::Energy(pay) if x.is_none() => super::costs::energy(pay),
        ast::Cost::PayLife(life) if life.multiplier.is_none() => Ok(ResolutionCost::PayLife {
            amount: kir::Amount::Fixed {
                value: fixed_positive_amount(&life.amount)?,
            },
        }),
        // CR 118.12a: one chosen object, through the activation-cost
        // lowerer for every action it knows.
        ast::Cost::Sacrifice(_)
        | ast::Cost::Discard(_)
        | ast::Cost::Return(_)
        | ast::Cost::TapObjects(_)
        | ast::Cost::Exile(_)
        | ast::Cost::Reveal(_)
            if x.is_none() =>
        {
            match super::costs::chosen::lower(cost) {
                Ok(cost) if cost.fixed_count() == Some(1) => Ok(ResolutionCost::Object {
                    cost: mtg_contracts::ObjectCost::Chosen(cost),
                }),
                _ => reject("payment_shape"),
            }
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

/// The counted operand that the discourse proved a later reference names.
pub(super) fn counted_operand(
    refs: &[crate::resolution::RefEntry],
) -> Result<Option<&str>, Failure> {
    use crate::resolution::{RefEntry, ResolvedRef, StepResultRole};
    let mut path = None;
    for entry in refs {
        if let RefEntry::Ref(row) = entry
            && let ResolvedRef::StepResult(result) = &*row.r#ref
            && result.role == StepResultRole::Group
            && path
                .replace(result.step.as_str())
                .is_some_and(|old| old != result.step)
        {
            return reject("multiple_counted_sets");
        }
    }
    Ok(path)
}

/// CR 608.2h: place the snapshot immediately before the count. The
/// original count and every dependent action now read the same pool.
pub(super) fn bind_counted(
    instructions: &mut Vec<Instruction>,
    base: usize,
    path: &str,
    var: u32,
) -> Result<(), Failure> {
    let Some(index) = crate::references::instruction_enclosing(path).filter(|i| *i >= base) else {
        return reject("missing_counted_instruction");
    };
    let Some(Instruction::Kernel { node, source_block }) = instructions.get_mut(index) else {
        return reject("missing_counted_instruction");
    };
    let source_block = *source_block;
    let amount = match node {
        Node::Do(Verb::Draw { amount, .. }) if path.ends_with("/forEach") => amount,
        // A roll encloses its whole table, so it binds locally.
        Node::BindObjects { var: id, .. } if *id == var => return Ok(()),
        _ => return reject("counted_producer"),
    };
    let kir::Amount::Count { set } = amount else {
        return reject("counted_amount");
    };
    let set = std::mem::replace(
        set,
        SetExpr::Pool {
            pool: Ref::BoundVar { id: var },
        },
    );
    let mut actions: Vec<_> = instructions
        .drain(index..)
        .map(|Instruction::Kernel { node, .. }| node)
        .collect();
    let body = if actions.len() == 1 {
        actions.remove(0)
    } else {
        Node::Seq(actions)
    };
    instructions.push(Instruction::Kernel {
        source_block,
        node: Node::BindObjects {
            var,
            set,
            body: Box::new(body),
        },
    });
    Ok(())
}

/// CR 207.2c, 608.2c: the condition guards only the new paragraph.
/// Keep both source blocks in the account, and label the joint sequence
/// with its first instruction's block.
pub(super) fn join_capture(
    refs: &[crate::resolution::RefEntry],
    instructions: &mut Vec<Instruction>,
    base: usize,
) -> Result<usize, Failure> {
    use crate::resolution::{RefEntry, ResolvedRef, StepResultRole};
    if !refs.iter().any(|entry| matches!(entry, RefEntry::Ref(row)
        if matches!(&*row.r#ref, ResolvedRef::LinkedResult(link) if link.role == StepResultRole::Group))) {
        return Ok(base);
    }
    if base != 1
        || instructions.len() != 2
        || !matches!(
            &instructions[1],
            Instruction::Kernel {
                node: Node::If {
                    otherwise: None,
                    ..
                },
                ..
            }
        )
    {
        return reject("capture_scope");
    }
    let source_block = instructions[0].source_block();
    let nodes = instructions
        .drain(..)
        .map(|Instruction::Kernel { node, .. }| node)
        .collect();
    instructions.push(Instruction::Kernel {
        node: Node::Seq(nodes),
        source_block,
    });
    Ok(0)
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
    (instructions, targets): (&mut Vec<Instruction>, &[TargetSpec]),
    base: usize,
    count: impl Fn(&[ast::Sentence]) -> Result<Vec<Instruction>, Failure>,
) -> Result<(), Failure> {
    wrap(peeled, (site, targets), instructions, base, count)?;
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
            let condition = site.condition(
                path,
                printed,
                Some((&members, &mut used)),
                None,
                (moved, !moved, *unless),
            )?;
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
    (site, targets): (&Site<'_>, &[TargetSpec]),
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
    // CR 400.7, 608.2c: first boundary after a possible move. An
    // instruction before this block already affects boundary zero.
    let first_move = |could_move: fn(&Node) -> bool| {
        if instructions
            .iter()
            .any(|Instruction::Kernel { node, .. }| could_move(node))
        {
            0
        } else {
            block_units
                .iter()
                .position(|(_, node)| could_move(node))
                .map_or(total, |i| i + 1)
        }
    };
    #[derive(Clone, Copy)]
    struct Moves {
        first: usize,
        source: usize,
        repeated: bool,
    }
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
        (site, targets, moves): (&Site<'_>, &[TargetSpec], Moves),
    ) -> Result<Node, Failure> {
        let body = if body.len() == 1 && !linked {
            body.remove(0)
        } else {
            Node::Seq(body)
        };
        let moved_before = moves.first <= child.start;
        site.node(
            child.kind.expect("wrap"),
            body,
            nodes,
            (moved_before, moves.source <= child.start || moves.repeated),
            uses_result,
            targets,
        )
    }
    /// Render units `tree.start..tree.end` of one sequence's `members`,
    /// whose first unit is `offset`; a wrap's siblings are that sequence's.
    fn in_sequence(
        tree: &Tree<'_>,
        members: &[Node],
        offset: usize,
        site: (&Site<'_>, &[TargetSpec], Moves),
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
        site: (&Site<'_>, &[TargetSpec], Moves),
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
    let moves = Moves {
        first: first_move(may_move),
        // CR 121.1, 608.2h: a draw moves a library card, never the
        // battlefield source whose power or counters this condition reads.
        source: first_move(|node| !matches!(node, Node::Do(Verb::Draw { .. })) && may_move(node)),
        repeated: peeled.repeat.is_some() && block_units.iter().any(|(_, node)| may_move(node)),
    };
    let (mut nodes, linked) = render(&root, &block, &block_units, &first, (site, targets, moves))?;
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
                ResolutionCost::Mana { .. }
                    | ResolutionCost::PayLife { .. }
                    | ResolutionCost::RemovePlayerCounters { .. }
            ) && keeps_objects(node)
        }
        _ => false,
    }
}

/// A condition reading the announced target its branch acts on, now.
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
    node.any_along(kir::Edges::RESOLUTION, &mut |node| match node {
        Node::Do(verb) => match verb {
            V::CopyStackObject { .. }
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
            // CR 800.4a: a player who loses the game leaves it with every
            // object they own.
            V::GameResult { .. } => true,
            // CR 707.12: a card copy is a new object; no object moves.
            V::CopyCard { .. } => false,
            // CR 114.1: an emblem is created in the command zone; no object
            // moves.
            V::CreateEmblem { .. } => false,
            // CR 704.3: damage is acted on by state-based actions, which
            // are not checked while a spell or ability resolves.
            V::RetargetStackObject { .. }
            | V::AddPhases { .. }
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
            | V::DesignateObjects { .. }
            | V::TransferCounters { .. }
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
        Node::UnlessPays { payment, .. } | Node::IfPays { payment, .. } => match payment {
            ResolutionCost::Object { .. } => true,
            ResolutionCost::Mana { .. }
            | ResolutionCost::TapSource
            | ResolutionCost::PayLife { .. }
            | ResolutionCost::RemovePlayerCounters { .. }
            | ResolutionCost::RemoveSourceCounters { .. }
            | ResolutionCost::PlaceCounters { .. }
            | ResolutionCost::RemoveChosenCounters { .. }
            | ResolutionCost::Loyalty { .. } => false,
        },
        _ => false,
    })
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

/// CR 118.12: the fallback runs on either a decline or an impossible choice.
pub(super) fn optional_or(
    chooser: PlayerExpr,
    action: Node,
    fallback: Node,
) -> Result<Node, Failure> {
    let chosen = optional(chooser, Box::new(action))?;
    // A hidden-card selection can fold its may into the selection (CR 402.3).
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
        then: Box::new(fallback),
        otherwise: None,
    };
    Ok(Node::Seq(vec![chosen, declined]))
}

/// CR 608.2h, 605.3a: measure the event object's controller once,
/// before asking or activating mana abilities. The task saves the member.
pub(crate) fn with_decider(
    vars: &VarIds,
    player: PlayerExpr,
    body: impl FnOnce(PlayerExpr) -> Node,
) -> Node {
    if !matches!(
        player,
        PlayerExpr::ControllerOf {
            object: Ref::EventObject { .. }
        }
    ) {
        return body(player);
    }
    let member = vars.bind();
    let var = member.id();
    Node::ForEach {
        var,
        over: kir::Domain::Players { players: player },
        body: Box::new(body(PlayerExpr::Is {
            who: Ref::BoundVar { id: var },
        })),
    }
}

/// CR 608.2d: `chooser`'s optional `node`, or the one choice of hidden
/// cards that folds the may into its selection. The one rule for a printed
/// "may": peeled sentence control and the card moves it doesn't reach.
pub(crate) fn optional(chooser: PlayerExpr, node: Box<Node>) -> Result<Node, Failure> {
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
    // CR 608.2d: "you may put a card from among the milled cards" is the
    // one choice of those cards; choosing none declines. This is the only
    // "may" fold for it: selection::milled sets 0 only for "up to".
    if let Node::Choose {
        var,
        chooser: kir::ChoiceBy::Decision { player },
        domain:
            kir::ChoiceDomain::Objects {
                set:
                    set @ SetExpr::LiveResult {
                        zone: kir::ResultZone::MillDestination,
                        ..
                    },
                maximum,
                ..
            },
        body,
    } = &*node
        && *player == chooser
    {
        return Ok(Node::Choose {
            var: *var,
            chooser: kir::ChoiceBy::Decision {
                player: player.clone(),
            },
            domain: kir::ChoiceDomain::Objects {
                set: set.clone(),
                minimum: kir::Amount::fixed(0),
                maximum: maximum.clone(),
            },
            body: body.clone(),
        });
    }
    // A printed "may" over a condition, alone or as a step, is not
    // offered: the kernel asks an `Optional` over an `If` without
    // reading its condition, which is only the private match's
    // question (`compose::inspection`, CR 402.3), made after this.
    if conditional_step(&node) || !kir::optional_feasible(&node) {
        return reject("optional_feasibility");
    }
    Ok(Node::Optional {
        chooser,
        up_to: false,
        node,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compose::tests::{card_fixture, compile};
    use serde_json::{Value, json};

    fn peel_printed(effects: &[Value]) -> Result<Peeled<'static>, Failure> {
        peel(Vec::leak(
            effects
                .iter()
                .map(|v| ast::decode_sentence_value(v.clone()).unwrap())
                .collect(),
        ))
    }

    fn wrap_steps(
        block: Vec<Node>,
        prefix: impl Fn(usize) -> Vec<Node>,
        start: usize,
        end: usize,
    ) -> Result<Vec<Node>, Failure> {
        let step =
            json!({"effect":"draw","who":{"player":"you"},"amount":{"amount":"fixed","value":1}});
        let peeled = Peeled {
            sentences: crate::references::Copied::new(vec![
                ast::decode_sentence_value(json!({"steps": vec![step; 4]})).unwrap(),
            ]),
            wraps: vec![Wrap {
                sentence: 0,
                start,
                end,
                depth: 1,
                kind: Kind::Optional { who: None },
            }],
            repeat: None,
        };
        let res = resolution::Resolution::proved(
            serde_json::from_str(
                r#"{"artifactKind":"oracle-resolution","schemaVersion":1,"faces":[]}"#,
            )
            .unwrap(),
        );
        let typed = ast::decode_ability_value(json!({"kind":"spell","effects":[]})).unwrap();
        let site = Site {
            resolution: &res,
            index: 0,
            typed: &typed,
            context: Context::Spell,
            optional_placement: None,
            vars: &VarIds::default(),
            trigger: None,
        };
        let k = |node| Instruction::Kernel {
            node,
            source_block: 0,
        };
        let mut insts: Vec<_> = block.into_iter().map(k).collect();
        apply(&peeled, &site, (&mut insts, &[]), 0, |ss| {
            Ok(prefix(ss.iter().map(|s| s.steps.len()).sum())
                .into_iter()
                .map(k)
                .collect())
        })?;
        Ok(insts
            .into_iter()
            .map(|Instruction::Kernel { node, .. }| node)
            .collect())
    }

    #[test]
    fn wraps_peel_referents_feasibility_and_instead_target_read() {
        let you = PlayerExpr::you(Context::Spell);
        let gain = |n| {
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
        let opt = |n| Node::Optional {
            chooser: you.clone(),
            up_to: false,
            node: Box::new(n),
        };
        let mems = |r| vec![gain(0), gain(1), gain(2), read(r)];
        let joined = |r| {
            move |k| match k {
                0 => vec![],
                1 => vec![gain(0)],
                k => vec![Node::Seq(mems(r)[..k].to_vec())],
            }
        };
        let blk = |r| vec![Node::Seq(mems(r))];

        assert!(
            wrap_steps(blk(1), joined(1), 1, 2).unwrap()
                == vec![Node::Seq(vec![gain(0), opt(gain(1)), gain(2), read(1)])]
        );
        assert!(
            wrap_steps(blk(0), joined(0), 1, 3).unwrap()
                == vec![Node::Seq(vec![
                    gain(0),
                    opt(Node::Seq(vec![gain(1), gain(2)])),
                    read(0)
                ])]
        );
        for (r, s, e) in [(1, 1, 3), (2, 1, 3), (0, 2, 4)] {
            assert!(
                wrap_steps(blk(r), joined(r), s, e).unwrap_err().reason == "wrap_renumbers_reads"
            );
        }
        let split = |k| match k {
            0 => vec![],
            1 => vec![gain(0)],
            2 => vec![Node::Seq(vec![gain(0), gain(1)])],
            _ => vec![Node::Seq(vec![gain(0), gain(1)]), gain(2), read(0)][..k - 1].to_vec(),
        };
        assert!(wrap_steps(split(4), split, 1, 3).unwrap_err().reason == "wrap_splits_instruction");
        assert!(
            wrap_steps(
                blk(0),
                |k| if k == 1 { vec![gain(9)] } else { joined(0)(k) },
                1,
                3
            )
            .unwrap_err()
            .reason
                == "wrap_splits_instruction"
        );

        let base = "/effects/0/steps/1";
        let orig = r#"{"path":"$B/original/what","ref":{"ref":"target","slot":0}},{"path":"$B/original/source","ref":{"ref":"source"}},{"path":"$B/original/to","ref":{"ref":"step-result","step":"/effects/0/steps/0","role":"objects"}}"#;
        for row in [
            r#"1|{"path":"$B/instead/0/what","ref":{"ref":"target","slot":0}}"#,
            r#"1|{"path":"$B/instead/0/what","ref":{"ref":"source"}},{"path":"$B/instead/1/what","evaluated":"selection"},{"path":"$B/instead/1/to","ref":{"ref":"step-result","step":"/effects/0/steps/0","role":"objects"}}"#,
            r#"1|{"path":"$B/condition/what","ref":{"ref":"target","slot":1}}"#,
            r#"1|{"path":"$B/instead/0/to/refs/1/controlledBy","ref":{"ref":"bound-var","id":"$B/instead/0/to/refs/0"}}"#,
            r#"0|{"path":"$B/instead/0/what","ref":{"ref":"target","slot":1}}"#,
            r#"0|{"path":"$B/instead/0/to","derived":{"relation":"owner","of":{"ref":"target","slot":1}}}"#,
            r#"0|{"path":"$B/instead/0/what","ref":{"ref":"step-result","step":"/effects/0/steps/2","role":"objects"}}"#,
            r#"0|{"path":"$B/original/1/what","ref":{"ref":"step-result","step":"$B/original/0","role":"objects"}},{"path":"$B/instead/0/what","ref":{"ref":"step-result","step":"$B/original/0","role":"objects"}}"#,
        ] {
            let (ok, ex) = row.split_once('|').unwrap();
            let rs: Vec<RefEntry> =
                serde_json::from_str(&format!("[{orig},{ex}]").replace("$B", base)).unwrap();
            assert!(
                names_only_the_originals(&rs, base, true) == (ok == "1"),
                "{ex}"
            );
        }

        let mut s = json!({"conditionKind":"unless","condition":{"condition":"pays","who":{"player":"you"},"cost":[{"cost":"mana","symbols":["1"]}]},"steps":[{"effect":"draw","who":{"player":"you"},"amount":{"amount":"fixed","value":1}}]});
        let p = peel_printed(std::slice::from_ref(&s)).unwrap();
        assert!(
            matches!(p.wraps.as_slice(), [w] if matches!(&w.kind, Kind::UnlessPays { path, condition } if path == "/effects/0/condition" && matches!(payment(&condition.cost, None), Ok(ResolutionCost::Mana { cost }) if cost.colored.is_empty() && cost.hybrid_mana.is_empty())))
        );
        s["condition"]["multiplier"] = json!({"amount":"fixed","value":2});
        let f = peel_printed(&[s]).err().unwrap();
        assert!((f.path.as_str(), f.reason.as_str()) == ("compose.control", "payment_shape"));

        let draw = |n| json!({"effect":"draw","who":{"player":"you"},"amount":{"amount":"fixed","value":n}});
        let step = json!({"effect":"self-replacement","original":draw(2),"instead":[draw(3)],"condition":{"condition":"kicked","what":{"ref":"this","noun":"spell"},"comparison":{"op":"ge","value":{"amount":"fixed","value":1}}},"targetPolicy":"retain-original"});
        let peel1 = |st: &Value| peel_printed(&[json!({"steps": [st]})]);
        assert!(
            matches!(peel1(&step).unwrap().wraps.as_slice(), [w] if (w.start, w.end) == (0, 2) && matches!(&w.kind, Kind::Instead { path, .. } if path == "/effects/0/steps/0/condition"))
        );
        let mut seq = step.clone();
        (seq["original"], seq["instead"]) = (
            json!({"sequence":[{"steps":[draw(4), draw(1)]}]}),
            json!([draw(5), draw(2)]),
        );
        let ws: Vec<_> = peel1(&seq)
            .unwrap()
            .wraps
            .iter()
            .map(|w| (w.start, w.end, matches!(w.kind, Kind::Branch)))
            .collect();
        assert!(ws == [(0, 4, false), (0, 2, true), (2, 4, true)]);
        let (mut bad_t, mut bad_s) = (step, seq);
        bad_t["targetPolicy"] = json!("alternative-by-kicker");
        bad_s["original"] = json!({"sequence":[{"steps":[draw(4)]},{"steps":[draw(1)]}]});
        assert!(
            [bad_t, bad_s]
                .iter()
                .all(|b| peel1(b).err().unwrap().reason == "self_replacement_shape")
        );

        use kir::Verb;
        let ty = PlayerExpr::you(Context::Triggered);
        let dr = Node::Do(Verb::Draw {
            player: ty.clone(),
            amount: kir::Amount::fixed(1),
        });
        let tap = Node::Do(Verb::Tap {
            what: SetExpr::target(0),
        });
        let srch = |from| {
            Node::Do(Verb::Search {
                player: ty.clone(),
                search: kir::SearchSpec {
                    group: None,
                    filter: kir::Pred(vec![]),
                    maximum: kir::Amount::fixed(1),
                    to: kir::Destination::OwnerHand,
                    reveal: false,
                    from,
                    optional: false,
                },
            })
        };
        let feas = kir::optional_feasible;
        assert!(
            feas(&dr)
                && feas(&tap)
                && feas(&Node::Seq(vec![dr.clone(), tap]))
                && feas(&Node::Seq(vec![
                    srch(kir::SelectionZone::Library),
                    dr.clone()
                ]))
        );
        for z in [kir::SelectionZone::Hand, kir::SelectionZone::Graveyard] {
            let ch = srch(z);
            assert!(!feas(&Node::Seq(vec![ch.clone(), dr.clone()])) && !own_library(&ch, &ty));
        }
        assert!(feas(&Node::Do(Verb::damage(
            Ref::Source,
            kir::DamageTo::Ref {
                who: Ref::Target { slot: 0 }
            },
            kir::Amount::fixed(1)
        ))));
        assert!(feas(&Node::Do(Verb::Move {
            what: SetExpr::One {
                object: Ref::Source
            },
            to: kir::Destination::OwnerHand
        })));
        assert!(!feas(&Node::Do(Verb::Sacrifice {
            player: ty.clone(),
            count: Some(kir::Amount::fixed(1)),
            what: SetExpr::battlefield(kir::Pred(vec![])),
        })));
        assert!(!feas(&Node::Optional {
            chooser: ty,
            up_to: false,
            node: Box::new(dr)
        }));

        let CompileResult::Lowered { definition } = compile(
            crate::tests::CURRENT,
            card_fixture!("a2b6faca-3321-45d2-a027-ff3a8ae61f10"),
        ) else {
            panic!()
        };
        let sp = definition.spell.unwrap();
        let js = serde_json::to_string(&sp.instructions[0]).unwrap();
        assert!(
            sp.targets.len() == 1 && sp.targets[0].domain == TargetDomain::BattlefieldPermanent
        );
        assert!(
            [
                r#""atom":"color","color":"R""#,
                r#""owner_library_top""#,
                r#""owner_library_bottom""#,
                r#""optional""#,
                r#""accepted""#
            ]
            .iter()
            .all(|n| js.contains(n))
        );
    }
}
