//! Resolution-created abilities (CR 400.7j, 603.7, 603.12).
//! Delayed step triggers lower a one-shot body through the shared verb lowerer,
//! or move the objects the immediately preceding creation made (CR 603.7c).
//! Reflexive triggers bind one optional fixed mana payment to its own program.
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

/// Register a one-shot ability with its own scope (CR 603.7a, 603.7e).
pub(crate) fn delayed(
    effect: &ast::EffectCreateDelayedTrigger,
    context: Context,
    source_block: u32,
    enclosing: &SpellProgram,
) -> Result<Instruction, Failure> {
    let reject = |field| {
        unsupported(
            "effects.steps",
            format!("verb:create-delayed-trigger:{field}"),
        )
    };
    if matches!(effect.trigger.as_ref(), ast::Trigger::Leaves(_)) {
        return Err(reject("departure_capture"));
    }
    if effect.occurrence != ast::EffectCreateDelayedTriggerOccurrence::Next {
        return Err(reject("occurrence"));
    }
    use ast::{PhaseName, Trigger, TriggerAnyOfInPhasePhase, TriggerVariant37Whose, TurnOwner};
    let trigger = effect.trigger.as_ref();
    let event = match trigger {
        Trigger::Variant37(phase) if trigger.first_unread_field(&["phase", "whose"]).is_none() => {
            // CR 511.2, 603.7b: "at end of combat" names the first such
            // step to begin after registration, without a printed "next".
            if effect.next_only.is_none() && phase.phase != PhaseName::EndOfCombat {
                return Err(reject("nextOnly"));
            }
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
            // Preserve the admitted clock expressions. In particular,
            // the end-of-combat occurrence can belong to any player's turn.
            if step == BeginningStep::EndOfCombat && active != PlayerExpr::EachPlayer {
                return Err(reject("trigger"));
            }
            DelayedEvent::step(step, active, false)
        }
        Trigger::PhaseInTurn(phase)
            if trigger.first_unread_field(&["phase", "turn"]).is_none()
                && phase.phase == TriggerAnyOfInPhasePhase::Upkeep
                && matches!(phase.turn.as_ref(), ast::TurnRef::Next(next) if next.whose.is_none()) =>
        {
            if effect.next_only.is_none() {
                return Err(reject("nextOnly"));
            }
            DelayedEvent::step(BeginningStep::Upkeep, PlayerExpr::EachPlayer, true)
        }
        _ => return Err(reject("trigger")),
    };
    let [sentence] = effect.effects.as_slice() else {
        return Err(reject("effects"));
    };
    let child = sole_step(sentence).ok_or_else(|| reject("effects"))?;
    let capture_from = if let ast::Effect::MoveZone(movement) = child {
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
    let mut program = SpellProgram::instructions(SpellTiming::Instant);
    direct_sentence(sentence)?;
    let body = std::slice::from_ref(sentence);
    append_spell_effects(
        &mut program,
        body,
        source_block as usize,
        &mut BTreeMap::new(),
        Scope {
            captured_result: capture_from,
            ..Scope::default()
        },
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

pub(super) fn reflexive<'a>(
    effects: &'a [ast::Sentence],
    site: &control::Site<'_>,
    line: &str,
) -> Result<Option<TriggerBody<'a>>, Failure> {
    if !effects
        .iter()
        .flat_map(|sentence| &sentence.steps)
        .any(|step| matches!(step, ast::Effect::CreateReflexiveTrigger(_)))
    {
        return Ok(None);
    }
    let [before, after] = effects else {
        return Err(reject("payment_then_trigger"));
    };
    let (Some(action), Some(trigger_step @ ast::Effect::CreateReflexiveTrigger(trigger))) =
        (sole_step(before), sole_step(after))
    else {
        return Err(reject("preceding_action"));
    };
    reads_only(trigger_step, &["event", "effects"])?;
    if !matches!(trigger.event.as_ref(), ast::EffectCreateReflexiveTriggerEvent::PrecedingAction(action)
        if action.performed && matches!(action.who.as_ref(), ast::PlayerRef::You(_)))
    {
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
    let printed_action = certified_sentence(&segments, line, "/effects/0");
    if let ast::Effect::Exile(exile) = action {
        reads_only(action, &["what", "optional"])?;
        if exile.optional.is_none()
            || !matches!(exile.what.as_ref(), ast::ObjectRef::It(_))
            || printed_action != Some("you may exile it.")
        {
            return Err(reject("optional_exile"));
        }
        return Ok(Some(TriggerBody::ReflexiveAfterOptionalMove(sentence)));
    }
    let ast::Effect::PayCost(pay) = action else {
        return Err(reject("preceding_action"));
    };
    reads_only(action, &["who", "costs", "optional"])?;
    let [ast::Cost::Mana(cost)] = pay.costs.as_slice() else {
        return Err(reject("fixed_mana"));
    };
    if pay.optional.is_none()
        || !matches!(pay.who.as_ref(), ast::PlayerRef::You(_))
        || cost.multiplier.is_some()
    {
        return Err(reject("payment_then_trigger"));
    }
    let mana = ingest::activation_mana(&cost.symbols, "effects.steps.costs")?;
    if mana.x || !mana.hybrid.is_empty() {
        return Err(reject("fixed_mana"));
    }
    let printed_cost: String = cost
        .symbols
        .iter()
        .map(|symbol| format!("{{{symbol}}}"))
        .collect();
    if !printed_action
        .is_some_and(|text| text.eq_ignore_ascii_case(&format!("you may pay {printed_cost}.")))
    {
        return Err(reject("printed_payment_then_trigger"));
    }
    Ok(Some(TriggerBody::Reflexive(mana.base, sentence)))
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

pub(super) fn lower_reflexive(
    payment: ManaCost,
    sentence: &ast::Sentence,
    condition: &TriggerCondition,
    source_block: u32,
) -> Result<Instruction, Failure> {
    let original = sentence;
    let mut sentence = sentence.clone();
    if let [ast::Effect::Damage(damage)] = sentence.steps.as_mut_slice()
        && matches!(damage.source.as_ref(), ast::ObjectRef::It(_))
    {
        let pattern = condition.pattern();
        if *pattern != EventPattern::self_enters()
            && *pattern != EventPattern::self_dies()
            && !matches!(pattern, EventPattern::Dies { object } if *object == Pred::source())
            && !matches!(pattern, EventPattern::Attacks { attacker, defender: None } if *attacker == Pred::source())
        {
            return Err(reject("damage_source"));
        }
        // CR 603.12, 608.2h: "it" names the parent event's source, which
        // is also this independent ability's source.
        *damage.source = ast::ObjectRef::SelfObject(Box::new(ast::ObjectRefSelfObject {}));
    }
    let sentence =
        crate::references::copied_sentences(std::slice::from_ref(original), vec![sentence]);
    let sentence = &sentence[0];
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
        node: Node::Reflexive {
            when: kir::ReflexiveWhen::PaidMana { payment },
            program: Box::new(program),
        },
        source_block,
    })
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
