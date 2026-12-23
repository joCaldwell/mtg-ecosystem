//! Resolution-created abilities (CR 400.7j, 603.7, 603.12).
//! Delayed step triggers lower a one-shot body through the shared verb lowerer,
//! or move the objects the immediately preceding creation made (CR 603.7c).
//! Turn watches follow a targeted permanent dying or the next matching cast.
//! A reflexive trigger after a resolution payment is that payment's body
//! (`control::peel`); one after an action reads that action's result.
//! Departure-trigger returns are rejected until the object they take and its
//! event can be expressed in the ordinary delayed path.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use kir::{DelayedEvent, Node, PlayerExpr};
use mtg_contracts::BeginningStep;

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
        None => delayed_step(effect, context, false)?,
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
                    next_turn_only: false,
                    this_turn: true,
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
    if event.this_turn {
        return delayed_on(effect, event, context, cx.source_block, None);
    }
    let from = taken_from(cx, effect, &event)?;
    delayed_on(effect, event, context, cx.source_block, from)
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
    let event = delayed_step(effect, context, true)?;
    delayed_on(effect, event, context, source_block, None)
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

/// CR 603.7c: what the body's operand names of its creator: an earlier
/// step's objects, the event's object, or else the sole announced target.
fn taken_from(
    cx: &mut crate::rules::StepCx<'_>,
    effect: &ast::EffectCreateDelayedTrigger,
    event: &DelayedEvent,
) -> Result<Option<(TakenFrom, kir::TakeFrom)>, Failure> {
    let reject = delayed_reject;
    let child = delayed_step_of(effect)?;
    let role = if died_card(child).is_some() {
        // CR 400.7e, 603.7c: "return it / that card" (to its owner's hand or
        // to the battlefield) after a death names the card the permanent
        // became, in the zone the trigger saw.
        let role = kir::EventObjectRole::ZoneChangeSuccessor;
        if !cx.event.supplies_object(role) {
            return Err(reject("unproved_event_object"));
        }
        Some(role)
    } else {
        let operand = match child {
            ast::Effect::Destroy(destroy) => Some(destroy.what.as_ref()),
            ast::Effect::GainControl(control) => Some(control.what.as_ref()),
            ast::Effect::Damage(damage) => match damage.to.as_ref() {
                ast::DamageTarget::Object(to) => Some(to.r#ref.as_ref()),
                _ => None,
            },
            _ => None,
        };
        let role = operand
            .and_then(crate::references::object)
            .and_then(|entry| entry.event_object_role());
        if role.is_some_and(|role| !cx.event.supplies_battlefield_object(role)) {
            return Err(reject("unproved_event_object"));
        }
        role
    };
    if let Some(role) = role {
        if cx.context != Context::Triggered {
            return Err(reject("unproved_event_object"));
        }
        return Ok(Some((
            TakenFrom::Event(role),
            kir::TakeFrom::Event { role },
        )));
    }
    if let Some(producer) = taken_step(child, event, cx.program, cx.context, cx.source_block)? {
        let id = crate::rules::card_result::keep(cx, producer);
        return Ok(Some((
            TakenFrom::Instruction(producer),
            kir::TakeFrom::Past {
                of: kir::Past::Kept { id },
            },
        )));
    }
    Ok(match cx.program.targets.as_slice() {
        [target] => crate::references::slot_of_selection(&target.selection_id).map(|slot| {
            (
                TakenFrom::Target(slot),
                kir::TakeFrom::Target { slot: target.slot },
            )
        }),
        _ => None,
    })
}

fn delayed_step_of(effect: &ast::EffectCreateDelayedTrigger) -> Result<&ast::Effect, Failure> {
    let [sentence] = effect.effects.as_slice() else {
        return Err(delayed_reject("effects"));
    };
    sole_step(sentence).ok_or_else(|| delayed_reject("effects"))
}

fn delayed_on(
    effect: &ast::EffectCreateDelayedTrigger,
    event: DelayedEvent,
    context: Context,
    source_block: u32,
    from: Option<(TakenFrom, kir::TakeFrom)>,
) -> Result<Instruction, Failure> {
    delayed_step_of(effect)?;
    // CR 603.7, 603.12: the created trigger is its own ability, whose names
    // start after the entry it takes.
    let vars = VarIds::default();
    // A death watch takes the target it watches, which its text never reads.
    let watched = (event.watched_target()).map(|slot| kir::TakeFrom::Target { slot });
    let id = (from.is_some() || watched.is_some()).then(|| vars.names.next());
    let mut scope = Scope::default();
    if event.this_turn {
        scope.event = crate::operands::EventRoles::of(&event.pattern);
        scope.spell_source = context == Context::Spell;
    }
    scope.taken = (from.zip(id)).map(|((from, _), id)| Taken { id, from });
    let mut program = SpellProgram::instructions(SpellTiming::Instant);
    for sentence in &effect.effects {
        direct_sentence(sentence)?;
    }
    crate::references::own_program(|| {
        append_spell_effects(
            &mut program,
            &effect.effects,
            source_block as usize,
            &mut BTreeMap::new(),
            scope,
            Context::Triggered,
            &vars,
        )
    })?;
    let reads = |id: u32| {
        names::nodes(&program.instructions).any(|node| {
            kir::past_reads(node).is_some_and(|reads| reads.contains(&kir::Past::Kept { id }))
        })
    };
    let take = match (id, from) {
        // The sole target is a guess until the text names it.
        (Some(id), Some((TakenFrom::Target(_), _))) if !reads(id) => None,
        (Some(id), Some((_, from))) => Some(kir::Take { id, from }),
        (Some(id), None) => watched.map(|from| kir::Take { id, from }),
        (None, _) => None,
    };
    Ok(Instruction::Kernel {
        node: Node::Delayed {
            event,
            take: take.into_iter().collect(),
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
            Ok(DelayedEvent::step(step, active, false))
        }
        Trigger::PhaseInTurn(phase)
            if trigger.first_unread_field(&["phase", "turn"]).is_none()
                && phase.phase == TriggerAnyOfInPhasePhase::Upkeep
                && matches!(phase.turn.as_ref(), ast::TurnRef::Next(next) if next.whose.is_none()) =>
        {
            Ok(DelayedEvent::step(
                BeginningStep::Upkeep,
                PlayerExpr::EachPlayer,
                true,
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
            Ok(DelayedEvent::step(step, active, false))
        }
        _ => Err(reject("trigger")),
    }
}

/// CR 111.1, 400.7j, 603.7c: the instruction whose objects the account names:
/// an earlier battlefield move, or the immediately preceding exile or
/// creation by this controller.
fn taken_step(
    step: &ast::Effect,
    event: &DelayedEvent,
    enclosing: &SpellProgram,
    context: Context,
    source_block: u32,
) -> Result<Option<usize>, Failure> {
    let reject = delayed_reject;
    let instructions = enclosing.instructions.as_slice();
    let preceding = |producer: usize| producer + 1 == instructions.len();
    let what = match step {
        // CR 400.7j, 603.7c: the owner return names the actual exiles of
        // the immediately preceding battlefield exile.
        ast::Effect::MoveZone(movement) => {
            let producer = crate::references::objects_result_instruction(&movement.what)
                .filter(|&index| preceding(index))
                .filter(|&index| {
                    let instruction = &instructions[index];
                    instruction.source_block() == source_block
                        && instruction.battlefield_exile_set(&enclosing.targets)
                });
            if *event != DelayedEvent::step(BeginningStep::End, PlayerExpr::EachPlayer, false)
                || !crate::references::moved_result_owner(&movement.what)
            {
                return Err(reject("unproved_step"));
            }
            return producer.map(Some).ok_or_else(|| reject("unproved_step"));
        }
        ast::Effect::Exile(step) => &step.what,
        ast::Effect::ReturnToHand(step) => &step.what,
        ast::Effect::Sacrifice(step) => &step.what,
        _ => return Ok(None),
    };
    let Some(producer) = crate::references::objects_result_instruction(what) else {
        return Ok(None);
    };
    if instructions
        .get(producer..)
        .is_some_and(|range| Instruction::captures_battlefield_move(range, source_block))
    {
        return Ok(Some(producer));
    }
    if !preceding(producer) {
        return Ok(None);
    }
    let Some(kir::Verb::CreateTokens { controller, .. }) = instructions[producer].verb() else {
        return Ok(None);
    };
    if *controller != kir::PlayerExpr::you(context) {
        return Err(reject("step_creator"));
    }
    Ok(Some(producer))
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
    let you = reflexive_actor(trigger, cx.context)?;
    let when = match crate::references::performed_producer(you) {
        Some((_, at)) => kir::ReflexiveWhen::Did {
            of: performed_step(cx, at)?,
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
    crate::references::own_program(|| {
        append_spell_effects(
            &mut program,
            &trigger.effects,
            cx.source_block as usize,
            &mut BTreeMap::new(),
            scope,
            Context::Triggered,
            // CR 603.7, 603.12: the created trigger is its own ability.
            &VarIds::default(),
        )
    })?;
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
