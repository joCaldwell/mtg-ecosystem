//! Resolution-created abilities (CR 400.7j, 603.7, 603.12).
//! Delayed step triggers lower a one-shot body through the shared verb lowerer,
//! or move the objects the immediately preceding creation made (CR 603.7c).
//! A reflexive trigger after a resolution payment is that payment's body
//! (`control::peel`); one after an optional exile reads the exile's result.
//! Departure-trigger returns require a captured object and are rejected until
//! that capture and its event can be expressed in the ordinary delayed path.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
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
    effect: &ast::EffectCreateDelayedTrigger,
    context: Context,
    source_block: u32,
    enclosing: &SpellProgram,
    watched_target: Option<u32>,
) -> Result<Instruction, Failure> {
    let reject = delayed_reject;
    let event = match effect.duration.as_deref() {
        None => delayed_step(effect, context)?,
        Some(ast::Duration::ThisTurn(_)) => {
            if effect.occurrence != ast::EffectCreateDelayedTriggerOccurrence::Each
                || effect.next_only.is_some()
            {
                return Err(reject("occurrence"));
            }
            DelayedEvent::target_dies_this_turn(watched_target.ok_or_else(|| reject("duration"))?)
        }
        Some(_) => return Err(reject("duration")),
    };
    let [sentence] = effect.effects.as_slice() else {
        return Err(reject("effects"));
    };
    let child = sole_step(sentence).ok_or_else(|| reject("effects"))?;
    let mut scope = Scope::default();
    let capture_from = if event.this_turn {
        scope.event = crate::operands::EventRoles::of(&event.pattern);
        scope.spell_source = context == Context::Spell;
        None
    } else if let ast::Effect::MoveZone(movement) = child {
        // CR 400.7j, 603.7c: the owner return names the actual exile of
        // the immediately preceding announced target.
        let producer = crate::references::objects_result_instruction(&movement.what)
            .filter(|index| index.checked_add(1) == Some(enclosing.instructions.len()))
            .and_then(|index| {
                let instruction = &enclosing.instructions[index];
                (instruction.source_block() == source_block
                    && instruction
                        .battlefield_exile_target(&enclosing.targets)
                        .is_some())
                .then_some(index)
            });
        if event != DelayedEvent::step(BeginningStep::End, PlayerExpr::EachPlayer, false)
            || !crate::references::moved_result_owner(&movement.what)
        {
            return Err(reject("unproved_capture"));
        }
        Some(
            u32::try_from(producer.ok_or_else(|| reject("unproved_capture"))?)
                .map_err(|_| reject("unproved_capture"))?,
        )
    } else {
        created_result(child, enclosing, context)?
    };
    scope.captured_result = capture_from;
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
    Ok(Instruction::Kernel {
        node: Node::Delayed {
            event,
            capture_from,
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

fn delayed_step(
    effect: &ast::EffectCreateDelayedTrigger,
    context: Context,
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
        _ => Err(reject("trigger")),
    }
}

/// The instruction whose created objects the delayed `step` acts on: the
/// account resolves its object to the result of the step lowered to the
/// enclosing program's last instruction, a token creation (CR 111.1, 608.2c).
fn created_result(
    step: &ast::Effect,
    enclosing: &SpellProgram,
    context: Context,
) -> Result<Option<u32>, Failure> {
    let what = match step {
        ast::Effect::Exile(step) => &step.what,
        ast::Effect::ReturnToHand(step) => &step.what,
        ast::Effect::Sacrifice(step) => &step.what,
        _ => return Ok(None),
    };
    let Some(producer) = crate::references::objects_result_instruction(what) else {
        return Ok(None);
    };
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

/// CR 603.12: "you may exile it. When you do, ..." reads the exile's actual
/// result, not a payment decision, so the whole body lowers here.
pub(super) fn reflexive_after_exile<'a>(
    effects: &'a [ast::Sentence],
    site: &control::Site<'_>,
    line: &str,
) -> Result<Option<TriggerBody<'a>>, Failure> {
    let [before, after] = effects else {
        return Ok(None);
    };
    let (
        Some(action @ ast::Effect::Exile(exile)),
        Some(trigger_step @ ast::Effect::CreateReflexiveTrigger(trigger)),
    ) = (sole_step(before), sole_step(after))
    else {
        return Ok(None);
    };
    reads_only(trigger_step, &["event", "effects"])?;
    if !performed_by_you(trigger) {
        return Err(reject("preceding_action"));
    }
    let [sentence] = trigger.effects.as_slice() else {
        return Err(reject("body"));
    };
    sole_step(sentence).ok_or_else(|| reject("body"))?;
    let segments = site.resolution.segments(site.index)?;
    if !certified_sentence(&segments, line, "/effects/1")
        .is_some_and(|text| text.starts_with("When you do, "))
    {
        return Err(reject("printed_preceding_action"));
    }
    reads_only(action, &["what", "optional"])?;
    if exile.optional.is_none()
        || !matches!(exile.what.as_ref(), ast::ObjectRef::It(_))
        || certified_sentence(&segments, line, "/effects/0") != Some("you may exile it.")
    {
        return Err(reject("optional_exile"));
    }
    Ok(Some(TriggerBody::ReflexiveAfterOptionalMove(sentence)))
}

/// "When you do": the event is the preceding action of "you".
pub(crate) fn performed_by_you(trigger: &ast::EffectCreateReflexiveTrigger) -> bool {
    matches!(trigger.event.as_ref(), ast::EffectCreateReflexiveTriggerEvent::PrecedingAction(action)
        if action.performed && matches!(action.who.as_ref(), ast::PlayerRef::You(_)))
}

/// CR 603.12: "When you do, ..." after a resolution payment. `control::peel`
/// wraps this step in that payment's `IfPays`, whose decision to pay is the
/// event (CR 118.12). The body is its own ability with its own targets and
/// scope, whose source is the creating ability's source (CR 603.7, 603.7e).
pub(crate) fn paid_reflexive(
    trigger: &ast::EffectCreateReflexiveTrigger,
    context: Context,
    source_block: u32,
) -> Result<Instruction, Failure> {
    // CR 603.7d: a spell's reflexive trigger has the spell as its source,
    // which core's resolution triggers do not prove.
    if context == Context::Spell {
        return Err(reject("spell_source"));
    }
    if !performed_by_you(trigger) {
        return Err(reject("preceding_action"));
    }
    if trigger.effects.is_empty() {
        return Err(reject("body"));
    }
    for sentence in &trigger.effects {
        direct_sentence(sentence)?;
    }
    let mut program = SpellProgram::instructions(SpellTiming::Instant);
    append_spell_effects(
        &mut program,
        &trigger.effects,
        source_block as usize,
        &mut BTreeMap::new(),
        Scope::default(),
        Context::Triggered,
        // CR 603.7, 603.12: the created trigger is its own ability.
        &VarIds::default(),
    )?;
    Ok(Instruction::Kernel {
        node: Node::Reflexive {
            when: kir::ReflexiveWhen::Paid,
            program: Box::new(program),
        },
        source_block,
    })
}

pub(super) fn lower_exile_reflexive(
    sentence: &ast::Sentence,
    condition: &TriggerCondition,
    source_block: u32,
) -> Result<Instruction, Failure> {
    if *condition.pattern() != EventPattern::self_dies() {
        return Err(reject("death_of_source"));
    }
    let [ast::Effect::ReturnToHand(step)] = sentence.steps.as_slice() else {
        return Err(reject("exile_followup"));
    };
    if step.to != ast::EffectReturnToHandTo::Your {
        return Err(reject("exile_followup_recipient"));
    }
    direct_sentence(sentence)?;
    let mut program = SpellProgram::instructions(SpellTiming::Instant);
    append_spell_effects(
        &mut program,
        std::slice::from_ref(sentence),
        source_block as usize,
        &mut BTreeMap::new(),
        Scope::default(),
        Context::Triggered,
        // CR 603.7, 603.12: the created trigger is its own ability.
        &VarIds::default(),
    )?;
    Ok(Instruction::Kernel {
        node: Node::Seq(vec![
            Node::Optional {
                chooser: PlayerExpr::you(Context::Triggered),
                node: Box::new(Node::Do(kir::Verb::Move {
                    what: kir::SetExpr::One {
                        object: kir::Ref::EventObject {
                            role: kir::EventObjectRole::ZoneChangeSuccessor,
                        },
                    },
                    to: kir::Destination::Exile,
                })),
            },
            Node::Reflexive {
                when: kir::ReflexiveWhen::Moved {
                    step: 0,
                    to: kir::ResultZone::Exile,
                },
                program: Box::new(program),
            },
        ]),
        source_block,
    })
}

fn sole_step(sentence: &ast::Sentence) -> Option<&ast::Effect> {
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

fn certified_sentence<'a>(
    segments: &[(Vec<String>, usize, usize)],
    line: &'a str,
    field: &str,
) -> Option<&'a str> {
    segments.iter().find_map(|(fields, start, end)| {
        (fields == &[field])
            .then(|| line.get(*start..*end))
            .flatten()
    })
}
