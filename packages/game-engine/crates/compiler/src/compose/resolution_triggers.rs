//! Resolution-created abilities (CR 400.7j, 603.7, 603.12).
//! Delayed step triggers lower a one-shot body through the shared verb lowerer,
//! or move the objects the immediately preceding creation made (CR 603.7c).
//! Turn watches follow a targeted permanent dying or the next matching cast.
//! A reflexive trigger after a resolution payment is that payment's body
//! (`control::peel`); one after an action reads that action's result.
//! Departure-trigger returns require a captured object and are rejected until
//! that capture and its event can be expressed in the ordinary delayed path.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use kir::{DelayedEvent, NamedTurn, Node, PlayerExpr};
use mtg_contracts::BeginningStep;

fn reject(field: &str) -> Failure {
    unsupported(
        "effects.steps",
        format!("verb:create-reflexive-trigger:{field}"),
    )
}

/// Register a delayed ability with its own scope (CR 603.7a, 603.7e).
pub(crate) fn delayed(
    effect: &ast::EffectCreateDelayedTrigger,
    context: Context,
    source_block: u32,
    enclosing: &SpellProgram,
    watched_target: Option<u32>,
    enclosing_roles: crate::operands::EventRoles,
) -> Result<Instruction, Failure> {
    let reject = delayed_reject;
    let event = match effect.duration.as_deref() {
        None => delayed_step(effect, context, false, enclosing.instructions.last())?,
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
    delayed_on(
        effect,
        event,
        context,
        source_block,
        enclosing,
        enclosing_roles,
    )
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
    delayed_on(
        effect,
        event,
        context,
        source_block,
        &SpellProgram::instructions(SpellTiming::Instant),
        crate::operands::EventRoles::default(),
    )
}

/// CR 400.7e: the "it" or "that card" a death left, returned to a hand or
/// the battlefield.
fn died_card(child: &ast::Effect) -> Option<&ast::ObjectRef> {
    let what = match child {
        ast::Effect::ReturnToHand(step) if step.from.is_none() => step.what.as_ref(),
        ast::Effect::MoveZone(movement) => movement.what.as_ref(),
        _ => return None,
    };
    (match what {
        ast::ObjectRef::It(_) => true,
        ast::ObjectRef::That(that) => that.filter.cls == Some(ast::ObjectFilterCls::Card),
        _ => false,
    } && crate::references::object(what).and_then(|entry| entry.event_object_role())
        == Some(kir::EventObjectRole::Died))
    .then_some(what)
}

fn delayed_on(
    effect: &ast::EffectCreateDelayedTrigger,
    event: DelayedEvent,
    context: Context,
    source_block: u32,
    enclosing: &SpellProgram,
    enclosing_roles: crate::operands::EventRoles,
) -> Result<Instruction, Failure> {
    let reject = delayed_reject;
    let this_turn = event.turn == Some(NamedTurn::This);
    let [sentence] = effect.effects.as_slice() else {
        return Err(reject("effects"));
    };
    let child = sole_step(sentence).ok_or_else(|| reject("effects"))?;
    let mut scope = Scope::default();
    let capture_from = if this_turn {
        scope.event = crate::operands::EventRoles::of(&event.pattern);
        scope.spell_source = context == Context::Spell;
        None
    } else if died_card(child).is_some() {
        // The card a death left is captured below, from the event.
        None
    } else if let ast::Effect::MoveZone(movement) = child {
        // CR 400.7j, 603.7c: the owner return names the actual exiles of
        // the immediately preceding battlefield exile.
        let producer = crate::references::objects_result_instruction(&movement.what)
            .filter(|index| index.checked_add(1) == Some(enclosing.instructions.len()))
            .and_then(|index| {
                let instruction = &enclosing.instructions[index];
                (instruction.source_block() == source_block
                    && instruction.battlefield_exile_set(&enclosing.targets))
                .then_some(index)
            });
        if event != DelayedEvent::step(BeginningStep::End, PlayerExpr::EachPlayer, None)
            || !crate::references::moved_result_owner(&movement.what)
        {
            return Err(reject("unproved_capture"));
        }
        Some(
            u32::try_from(producer.ok_or_else(|| reject("unproved_capture"))?)
                .map_err(|_| reject("unproved_capture"))?,
        )
    } else {
        captured_result(child, enclosing, context, source_block)?
    };
    scope.captured_result = capture_from;
    let capture_operand = match child {
        ast::Effect::Destroy(destroy) => Some(destroy.what.as_ref()),
        ast::Effect::GainControl(control) => Some(control.what.as_ref()),
        ast::Effect::Damage(damage) => match damage.to.as_ref() {
            ast::DamageTarget::Object(to) => Some(to.r#ref.as_ref()),
            _ => None,
        },
        _ => None,
    };
    if !this_turn
        && let Some(role) = capture_operand
            .and_then(crate::references::object)
            .and_then(|entry| entry.event_object_role())
    {
        if context != Context::Triggered || !enclosing_roles.supplies_battlefield_object(role) {
            return Err(reject("unproved_event_capture"));
        }
        scope.captured_event_object = Some(role);
    }
    // CR 400.7e, 603.7c: "return it / that card" (to its owner's hand or
    // to the battlefield) after a death names the card the permanent
    // became, in the zone the trigger saw.
    if !this_turn && died_card(child).is_some() {
        if context != Context::Triggered
            || !enclosing_roles.supplies_object(kir::EventObjectRole::ZoneChangeSuccessor)
        {
            return Err(reject("unproved_event_capture"));
        }
        scope.captured_event_object = Some(kir::EventObjectRole::ZoneChangeSuccessor);
    }
    let capture_event_object = scope.captured_event_object;
    // CR 603.7c: otherwise the body may name the creator's sole
    // announced target, which registration captures.
    let candidate = match enclosing.targets.as_slice() {
        [target] if !this_turn && capture_from.is_none() && capture_event_object.is_none() => {
            crate::references::slot_of_selection(&target.selection_id)
                .map(|slot| (target.slot, slot))
        }
        _ => None,
    };
    scope.captured_target = candidate.map(|(_, slot)| slot);
    let mut program = SpellProgram::instructions(SpellTiming::Instant);
    direct_sentence(sentence)?;
    let body = std::slice::from_ref(sentence);
    append_spell_effects(
        &mut program,
        body,
        source_block as usize,
        &mut BTreeMap::new(),
        scope,
        Context::Triggered,
        // CR 603.7, 603.12: the created trigger is its own ability.
        &VarIds::default(),
    )?;
    let reads_capture = program.instructions.iter().any(|instruction| {
        matches!(instruction, Instruction::Kernel { node, .. } if kir::reads_capture(node))
    });
    // A death watch captures the target it watches.
    let capture_target = event
        .watched_target()
        .or_else(|| candidate.filter(|_| reads_capture).map(|(slot, _)| slot));
    Ok(Instruction::Kernel {
        node: Node::Delayed {
            event,
            capture_from,
            capture_event_object,
            capture_target,
            program: Box::new(program),
        },
        source_block,
    })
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

/// CR 111.1, 400.7j, 603.7c: the account names an earlier battlefield
/// move or the immediately preceding creation by this controller.
fn captured_result(
    step: &ast::Effect,
    enclosing: &SpellProgram,
    context: Context,
    source_block: u32,
) -> Result<Option<u32>, Failure> {
    let what = match step {
        ast::Effect::Exile(step) => &step.what,
        ast::Effect::ReturnToHand(step) => &step.what,
        ast::Effect::Sacrifice(step) => &step.what,
        _ => return Ok(None),
    };
    let Some(producer) = crate::references::capture_instruction(what) else {
        return Ok(None);
    };
    if enclosing
        .instructions
        .get(producer..)
        .is_some_and(|range| Instruction::captures_battlefield_move(range, source_block))
    {
        return Ok(u32::try_from(producer).ok());
    }
    if producer.checked_add(1) != Some(enclosing.instructions.len()) {
        return Ok(None);
    }
    let Instruction::Kernel {
        node: Node::Do(kir::Verb::CreateTokens { controller, .. }),
        ..
    } = &enclosing.instructions[producer]
    else {
        return Ok(None);
    };
    if *controller != kir::PlayerExpr::you(context) {
        return Err(unsupported(
            "effects.steps",
            "verb:create-delayed-trigger:capture_creator",
        ));
    }
    Ok(u32::try_from(producer).ok())
}

/// "When you do": the event is the preceding action of "you".
pub(crate) fn performed_by_you(trigger: &ast::EffectCreateReflexiveTrigger) -> bool {
    matches!(trigger.event.as_ref(), ast::EffectCreateReflexiveTriggerEvent::PrecedingAction(action)
        if action.performed && matches!(action.who.as_ref(), ast::PlayerRef::You(_)))
}

/// CR 603.12: "When you do, ...". After a resolution payment,
/// `control::peel` wraps this step in that payment's `IfPays`, whose
/// decision to pay is the event (CR 118.12). After the one action of the
/// sentence before it, the event is that action's result: this step joins
/// the action's instruction and reads it ([`performed_step`]). The body is
/// its own ability with its own targets and scope, whose source is the
/// creating ability's source (CR 603.7, 603.7e).
pub(crate) fn reflexive(
    cx: &mut crate::rules::StepCx<'_>,
    trigger: &ast::EffectCreateReflexiveTrigger,
) -> Result<Instruction, Failure> {
    let you = reflexive_actor(trigger, cx.context)?;
    let when = match crate::references::performed_producer(you) {
        Some((_, at)) => kir::ReflexiveWhen::Performed {
            step: performed_step(cx, at)?,
        },
        None => kir::ReflexiveWhen::Paid,
    };
    for sentence in &trigger.effects {
        direct_sentence(sentence)?;
    }
    let mut program = SpellProgram::instructions(SpellTiming::Instant);
    // CR 603.12, 608.2h: a paid sacrifice is the body's event; the block
    // account names its permanent only after one, and the checker binds it
    // only under that payment.
    let mut scope = Scope::default();
    if when == kir::ReflexiveWhen::Paid {
        scope.event = crate::operands::EventRoles::of(&kir::EventPattern::Sacrifices {
            player: PlayerExpr::you(cx.context),
            object: kir::Pred::default(),
        });
    }
    append_spell_effects(
        &mut program,
        &trigger.effects,
        cx.source_block as usize,
        &mut BTreeMap::new(),
        scope,
        Context::Triggered,
        // CR 603.7, 603.12: the created trigger is its own ability.
        &VarIds::default(),
    )?;
    Ok(Instruction::Kernel {
        node: Node::Reflexive {
            when,
            program: Box::new(program),
        },
        source_block: cx.source_block,
    })
}

/// The "you" whose preceding action a reflexive trigger in `context`
/// reads, once its source and body are admitted.
pub(crate) fn reflexive_actor(
    trigger: &ast::EffectCreateReflexiveTrigger,
    context: Context,
) -> Result<&ast::PlayerRef, Failure> {
    // CR 603.7d: a spell's reflexive trigger has the spell as its source,
    // which core's resolution triggers do not prove.
    if context == Context::Spell {
        return Err(reject("spell_source"));
    }
    let ast::EffectCreateReflexiveTriggerEvent::PrecedingAction(action) = trigger.event.as_ref()
    else {
        return Err(reject("preceding_action"));
    };
    if !performed_by_you(trigger) {
        return Err(reject("preceding_action"));
    }
    if trigger.effects.is_empty() {
        return Err(reject("body"));
    }
    Ok(&action.who)
}

/// CR 603.12, 608.2c: the producing action lowered to `at`, the block's
/// last instruction, and is the controller's own admitted action
/// ([`kir::performed_producer`]). The trigger joins it in one sequence,
/// where the action is step 0. A "may" the peel left for that action wraps
/// only that member later (`control::apply`); the checker then proves the
/// chooser.
fn performed_step(cx: &mut crate::rules::StepCx<'_>, at: Option<usize>) -> Result<u32, Failure> {
    let instructions = &cx.program.instructions;
    let Some(from) = at.filter(|at| at + 1 == instructions.len()) else {
        return Err(reject("producer"));
    };
    let Instruction::Kernel { node, source_block } = &instructions[from];
    if from < cx.floor.instructions || *source_block != cx.source_block || cx.result_from.is_some()
    {
        return Err(reject("producer"));
    }
    kir::performed_producer(node).map_err(|rejection| {
        reject(match rejection {
            kir::PerformedRejection::Producer => "producer",
            kir::PerformedRejection::Verb => "performed_verb",
            kir::PerformedRejection::Actor => "actor",
        })
    })?;
    cx.result_from = Some(from);
    Ok(0)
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
