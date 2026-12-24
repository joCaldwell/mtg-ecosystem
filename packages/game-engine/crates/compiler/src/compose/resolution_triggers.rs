//! Resolution-created abilities (CR 400.7j, 603.7, 603.12).
//! Each lowers its text through the shared verb lowerer and takes what that
//! reads of its creator (`takes`, CR 603.7c).
//! Turn watches follow a targeted permanent dying or the next matching cast.
//! A reflexive trigger after a resolution payment is that payment's body
//! (`control::peel`); one after an action reads that action's result.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::takes::{Creator, Source, Takes};
use super::*;
use crate::rules::card_result::{ResultFamily, ThisWay, this_way};
use kir::{DelayedEvent, NamedTurn, Node, PlayerExpr};
use mtg_contracts::BeginningStep;
use std::rc::Rc;

fn reject(field: &str) -> Failure {
    unsupported(
        "effects.steps",
        format!("verb:create-reflexive-trigger:{field}"),
    )
}

/// Register a delayed ability with its own scope (CR 603.7a, 603.7e).
pub(crate) fn delayed(
    cx: &mut crate::rules::StepCx<'_>,
    effect: &ast::EffectCreateDelayedTrigger,
    watched_target: Option<u32>,
) -> Result<Instruction, Failure> {
    let reject = delayed_reject;
    let context = cx.context;
    let event = match effect.duration.as_deref() {
        None => delayed_step(effect, context, false, cx.program.instructions.last())?,
        Some(ast::Duration::ThisTurn(_)) => {
            // CR 603.7b, d–e: "next" consumes the watch once even with
            // a duration. A repeating cast watch has no representation.
            if let ast::Trigger::Cast(cast) = effect.trigger.as_ref() {
                if effect.occurrence != ast::EffectCreateDelayedTriggerOccurrence::Next
                    || effect.next_only.is_none()
                {
                    return Err(reject("occurrence"));
                }
                if !matches!(cast.who.as_ref(), ast::PlayerRef::You(_))
                    || effect
                        .trigger
                        .first_unread_field(&["who", "what", "from", "notFrom"])
                        .is_some()
                {
                    return Err(reject("trigger"));
                }
                DelayedEvent {
                    pattern: crate::rules::cast_trigger(cast, context)?,
                    turn: Some(NamedTurn::This),
                }
            } else {
                if effect.occurrence != ast::EffectCreateDelayedTriggerOccurrence::Each
                    || effect.next_only.is_some()
                {
                    return Err(reject("occurrence"));
                }
                DelayedEvent::target_dies_this_turn(
                    watched_target.ok_or_else(|| reject("duration"))?,
                )
            }
        }
        Some(_) => return Err(reject("duration")),
    };
    let creator = (event.turn != Some(NamedTurn::This)).then(|| Rc::new(Creator::of(cx)));
    let at = (context, cx.source_block);
    let (program, taken) = delayed_body(effect, &event, at, creator)?;
    let take = takes(cx, taken);
    Ok(delayed_node(event, take, program, cx.source_block))
}

/// The entries a created trigger reads, as its creator names them.
fn takes(cx: &mut crate::rules::StepCx<'_>, taken: Vec<(u32, Source)>) -> Vec<kir::Take> {
    let entry = |(id, from)| {
        let from = match from {
            Source::Step(index) => {
                let id = crate::rules::card_result::keep(cx, index);
                let of = kir::Past::Kept { id };
                kir::TakeFrom::Past { of }
            }
            Source::Event(role) => kir::TakeFrom::Event { role },
            Source::Target(kir::TargetUse { slot, member }) => {
                kir::TakeFrom::Target { slot, member }
            }
            Source::Successor => kir::TakeFrom::SourceSuccessor,
        };
        kir::Take { id, from }
    };
    taken.into_iter().map(entry).collect()
}

/// CR 103.6b: the delayed trigger an opening-hand reveal creates. It is
/// created before the first turn begins, so the next such step is the
/// first one of the game (CR 603.7b). Its controller is the revealer.
pub(crate) fn opening_hand(
    effect: &ast::EffectCreateDelayedTrigger,
    source_block: u32,
) -> Result<Instruction, Failure> {
    if effect.duration.is_some() {
        return Err(delayed_reject("duration"));
    }
    let context = Context::Triggered;
    let event = delayed_step(effect, context, true, None)?;
    let (program, _) = delayed_body(effect, &event, (context, source_block), None)?;
    Ok(delayed_node(event, vec![], program, source_block))
}

/// A delayed trigger's own text and the entries it takes of `creator`.
fn delayed_body(
    effect: &ast::EffectCreateDelayedTrigger,
    event: &DelayedEvent,
    (context, source_block): (Context, u32),
    creator: Option<Rc<Creator>>,
) -> Result<(SpellProgram, Vec<(u32, Source)>), Failure> {
    if effect.effects.is_empty() {
        return Err(delayed_reject("effects"));
    }
    direct_sentences(&effect.effects)?;
    let mut scope = Scope {
        spell_source: context == Context::Spell,
        ..Scope::default()
    };
    if event.turn == Some(NamedTurn::This) {
        scope.event = crate::operands::EventRoles::of(&event.pattern);
    }
    // A death watch takes the target it watches, which its text never reads.
    let watched = event.watched_target().map(Source::Target);
    created_body(&effect.effects, source_block, scope, watched, creator)
}

/// A created trigger's own text, an ability with its own targets and names
/// (CR 603.7, 603.12), and the entries it reads of `creator`.
fn created_body(
    effects: &[ast::Sentence],
    source_block: u32,
    scope: Scope,
    watched: Option<Source>,
    creator: Option<Rc<Creator>>,
) -> Result<(SpellProgram, Vec<(u32, Source)>), Failure> {
    let mut known = Vec::from_iter(watched);
    // The text is lowered again once its entries are known, so that their
    // names come before its own.
    loop {
        let vars = VarIds::taking(Takes::new(creator.clone(), &known));
        let mut program = SpellProgram::instructions(SpellTiming::Instant);
        crate::references::own_program(|| {
            append_spell_effects(
                &mut program,
                effects,
                source_block as usize,
                &mut BTreeMap::new(),
                scope,
                Context::Triggered,
                &vars,
            )
        })?;
        let reads = |id: u32| {
            names::nodes(&program.instructions).any(|node| {
                kir::past_reads(node).is_none_or(|reads| reads.contains(&kir::Past::Kept { id }))
            })
        };
        let mut taken = vars.takes.entries();
        taken.retain(|(id, from)| Some(*from) == watched || reads(*id));
        if taken.iter().map(|(_, from)| from).eq(&known) {
            return Ok((program, taken));
        }
        known = taken.into_iter().map(|(_, from)| from).collect();
    }
}

fn delayed_node(
    event: DelayedEvent,
    take: Vec<kir::Take>,
    program: SpellProgram,
    source_block: u32,
) -> Instruction {
    Instruction::Kernel {
        node: Node::Delayed {
            event,
            take,
            program: Box::new(program),
        },
        source_block,
    }
}

fn delayed_reject(field: &str) -> Failure {
    unsupported(
        "effects.steps",
        format!("verb:create-delayed-trigger:{field}"),
    )
}

/// `opening_hand`: the trigger is created before the first turn, so it may
/// name the game's first turn (CR 103.6b); no other creator can.
fn delayed_step(
    effect: &ast::EffectCreateDelayedTrigger,
    context: Context,
    opening_hand: bool,
    previous: Option<&Instruction>,
) -> Result<DelayedEvent, Failure> {
    use ast::{PhaseName, Trigger, TriggerAnyOfInPhasePhase, TriggerVariant37Whose, TurnOwner};
    let reject = delayed_reject;
    let trigger = effect.trigger.as_ref();
    if matches!(trigger, Trigger::Leaves(_)) {
        return Err(reject("departure_capture"));
    }
    if effect.occurrence != ast::EffectCreateDelayedTriggerOccurrence::Next {
        return Err(reject("occurrence"));
    }
    // CR 511.2, 603.7b: "at end of combat" names the first such step
    // to begin after registration, without a printed "next".
    if effect.next_only.is_none()
        && !matches!(trigger, Trigger::Variant37(phase) if phase.phase == PhaseName::EndOfCombat)
    {
        return Err(reject("nextOnly"));
    }
    match trigger {
        Trigger::Variant37(phase) if trigger.first_unread_field(&["phase", "whose"]).is_none() => {
            let step = match phase.phase {
                PhaseName::EndStep => BeginningStep::End,
                PhaseName::Upkeep => BeginningStep::Upkeep,
                PhaseName::EndOfCombat => BeginningStep::EndOfCombat,
                _ => return Err(reject("trigger")),
            };
            let active = match phase.whose.as_ref() {
                TriggerVariant37Whose::TurnOwner(TurnOwner::EachPlayer) => PlayerExpr::EachPlayer,
                TriggerVariant37Whose::TurnOwner(TurnOwner::Your) => PlayerExpr::you(context),
                _ => return Err(reject("trigger")),
            };
            // The admitted end-of-combat wording has no player filter.
            if step == BeginningStep::EndOfCombat && active != PlayerExpr::EachPlayer {
                return Err(reject("trigger"));
            }
            Ok(DelayedEvent::step(step, active, None))
        }
        Trigger::PhaseInTurn(phase)
            if trigger.first_unread_field(&["phase", "turn"]).is_none()
                && phase.phase == TriggerAnyOfInPhasePhase::Upkeep
                && matches!(phase.turn.as_ref(), ast::TurnRef::Next(next) if next.whose.is_none()) =>
        {
            Ok(DelayedEvent::step(
                BeginningStep::Upkeep,
                PlayerExpr::EachPlayer,
                Some(NamedTurn::Next),
            ))
        }
        // "That turn" is the turn the step before it added.
        Trigger::PhaseInTurn(phase)
            if trigger.first_unread_field(&["phase", "turn"]).is_none()
                && phase.phase == TriggerAnyOfInPhasePhase::EndStep
                && matches!(phase.turn.as_ref(), ast::TurnRef::That(_)) =>
        {
            if !previous.is_some_and(Instruction::adds_own_turn) {
                return Err(reject("turn:that"));
            }
            Ok(DelayedEvent::step(
                BeginningStep::End,
                PlayerExpr::EachPlayer,
                Some(NamedTurn::That),
            ))
        }
        Trigger::PhaseInTurn(phase) if matches!(phase.turn.as_ref(), ast::TurnRef::First(_)) => {
            let ast::TurnRef::First(first) = phase.turn.as_ref() else {
                unreachable!("matched above");
            };
            if !opening_hand {
                return Err(reject("turn:first"));
            }
            if trigger.first_unread_field(&["phase", "turn"]).is_some() {
                return Err(reject("trigger"));
            }
            let step = match phase.phase {
                TriggerAnyOfInPhasePhase::Upkeep => BeginningStep::Upkeep,
                TriggerAnyOfInPhasePhase::PrecombatMain => BeginningStep::PrecombatMain,
                _ => return Err(reject("trigger")),
            };
            // "The first upkeep" is the game's; "your first" is the
            // revealer's, the next such step of their turn.
            let active = match first.whose.as_deref() {
                None => PlayerExpr::EachPlayer,
                Some(ast::PlayerRef::You(_)) => PlayerExpr::you(context),
                Some(_) => return Err(reject("trigger")),
            };
            Ok(DelayedEvent::step(step, active, None))
        }
        _ => Err(reject("trigger")),
    }
}

/// "When you do": the event is the preceding action of "you".
pub(crate) fn performed_by_you(trigger: &ast::EffectCreateReflexiveTrigger) -> bool {
    matches!(trigger.event.as_ref(), ast::EffectCreateReflexiveTriggerEvent::PrecedingAction(action)
        if action.performed && matches!(action.who.as_ref(), ast::PlayerRef::You(_)))
}

/// CR 603.12: "When you do, ...". After a resolution payment,
/// `control::peel` wraps this step in that payment's `IfPays`, whose
/// decision to pay is the event (CR 118.12). After the one action of the
/// sentence before it, the event is that action's result, which this step
/// reads ([`performed_step`]). The body is
/// its own ability with its own targets and scope, whose source is the
/// creating ability's source (CR 603.7, 603.7e).
pub(crate) fn reflexive(
    cx: &mut crate::rules::StepCx<'_>,
    trigger: &ast::EffectCreateReflexiveTrigger,
) -> Result<Instruction, Failure> {
    let (you, this_way) = reflexive_event(trigger)?;
    let when = match crate::references::performed_producer(you) {
        Some((_, at)) => {
            let of = performed_step(cx, at)?;
            let filter = match this_way {
                Some(way) => performed_card(cx, &way, of)?,
                None => kir::Pred::default(),
            };
            kir::ReflexiveWhen::Did { of, filter }
        }
        None if this_way.is_some() => return Err(reject("preceding_action")),
        None => kir::ReflexiveWhen::Paid,
    };
    for sentence in &trigger.effects {
        direct_sentence(sentence)?;
    }
    // CR 603.12, 608.2h: a paid sacrifice is the body's event; the block
    // account names its permanent only after one, and the checker binds it
    // only under that payment.
    let mut scope = Scope {
        spell_source: cx.context == Context::Spell,
        ..Scope::default()
    };
    if when == kir::ReflexiveWhen::Paid {
        scope.event = crate::operands::EventRoles::of(&kir::EventPattern::Sacrifices {
            player: PlayerExpr::you(cx.context),
            object: kir::Pred::default(),
        });
    }
    let creator = Rc::new(Creator::of(cx));
    let (program, taken) = created_body(
        &trigger.effects,
        cx.source_block,
        scope,
        None,
        Some(creator),
    )?;
    let take = takes(cx, taken);
    Ok(Instruction::Kernel {
        node: Node::Reflexive {
            when,
            take,
            program: Box::new(program),
        },
        source_block: cx.source_block,
    })
}

/// "When you discard a nonland card this way": what of the preceding action
/// the event is about.
pub(crate) fn discarded_this_way(
    trigger: &ast::EffectCreateReflexiveTrigger,
) -> Option<(&ast::PlayerRef, ThisWay<'_>)> {
    let ast::EffectCreateReflexiveTriggerEvent::EventResult(result) = trigger.event.as_ref() else {
        return None;
    };
    let one = result.comparison.op == ast::ComparisonOp::Ge
        && crate::operands::fixed_positive_amount(&result.comparison.value)
            .is_ok_and(|n| n == mtg_contracts::Quantity::from(1));
    let way = this_way(&result.of).ok()??;
    let who = way.who?;
    (one && way.family == ResultFamily::Discard && matches!(who, ast::PlayerRef::You(_)))
        .then_some((who, way))
}

/// The "you" whose preceding action a reflexive trigger reads, and the
/// card it says of it, once its body is admitted.
fn reflexive_event(
    trigger: &ast::EffectCreateReflexiveTrigger,
) -> Result<(&ast::PlayerRef, Option<ThisWay<'_>>), Failure> {
    let event = match trigger.event.as_ref() {
        ast::EffectCreateReflexiveTriggerEvent::PrecedingAction(action)
            if performed_by_you(trigger) =>
        {
            Some((&*action.who, None))
        }
        _ => discarded_this_way(trigger).map(|(who, way)| (who, Some(way))),
    };
    let event = event.ok_or_else(|| reject("preceding_action"))?;
    if trigger.effects.is_empty() {
        return Err(reject("body"));
    }
    Ok(event)
}

/// CR 603.12a: what `way` says of the one card the step kept as `of`
/// discarded.
fn performed_card(
    cx: &crate::rules::StepCx<'_>,
    way: &ThisWay<'_>,
    of: kir::Past,
) -> Result<kir::Pred, Failure> {
    let Some(Instruction::Kernel { node, .. }) = cx.program.instructions.last() else {
        return Err(reject("producer"));
    };
    let one = matches!(kir::performed_producer(node.unnamed()), Ok(kir::Verb::Discard {
        amount: Some(amount),
        ..
    }) if amount.as_fixed() == Some(&mtg_contracts::Quantity::from(1)));
    if !one {
        return Err(reject("several_cards"));
    }
    let you = Some(PlayerExpr::you(cx.context));
    match way.members(node, of, you, cx.context, false)? {
        kir::SetExpr::Past { filter, .. } => Ok(filter),
        _ => Err(reject("producer")),
    }
}

/// CR 603.12, 608.2c: the producing action lowered to `at`, the block's
/// last instruction, and is the controller's own admitted action
/// ([`kir::performed_producer`]). A "may" the peel left for that action
/// wraps only it later (`control::apply`); the checker then proves the
/// chooser.
fn performed_step(
    cx: &mut crate::rules::StepCx<'_>,
    at: Option<usize>,
) -> Result<kir::Past, Failure> {
    let instructions = &cx.program.instructions;
    let Some(from) = at.filter(|at| at + 1 == instructions.len()) else {
        return Err(reject("producer"));
    };
    let Instruction::Kernel { node, source_block } = &instructions[from];
    if from < cx.floor.instructions || *source_block != cx.source_block {
        return Err(reject("producer"));
    }
    kir::performed_producer(node.unnamed()).map_err(|rejection| {
        reject(match rejection {
            kir::PerformedRejection::Producer => "producer",
            kir::PerformedRejection::Verb => "performed_verb",
            kir::PerformedRejection::Actor => "actor",
        })
    })?;
    let id = crate::rules::card_result::keep(cx, from);
    Ok(kir::Past::Kept { id })
}

pub(super) fn sole_step(sentence: &ast::Sentence) -> Option<&ast::Effect> {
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
    Some(step)
}
