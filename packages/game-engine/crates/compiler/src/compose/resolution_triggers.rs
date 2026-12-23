//! Resolution-created abilities (CR 400.7j, 603.7, 603.12).
//! Each lowers its text through the shared verb lowerer and takes what that
//! reads of its creator (`takes`, CR 603.7c).
//! A trigger that waits for an event reads it as a printed one does
//! ([`events::pattern`]); an object it names again is its first entry.
//! A reflexive trigger after a resolution payment is that payment's body
//! (`control::peel`); one after an action reads that action's result.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::takes::{Creator, Source, Takes};
use super::*;
use kir::{EventPattern, NamedTurn, Node, PlayerExpr, Until, WaitTimes, Waits};
use mtg_contracts::{BeginningStep, TriggerCondition, TriggeredAbility};
use std::rc::Rc;

fn reject(field: &str) -> Failure {
    unsupported(
        "effects.steps",
        format!("verb:create-reflexive-trigger:{field}"),
    )
}

/// Whether a created trigger waits for a step to begin, which has no object.
pub(super) fn waits_for_step(trigger: &ast::Trigger) -> bool {
    matches!(
        trigger,
        ast::Trigger::Variant37(_) | ast::Trigger::PhaseInTurn(_)
    )
}

/// CR 603.7c: `trigger` with each object it names again, one the creating
/// ability knows, replaced by one printed of that noun, or of `noun`.
/// `None` when it names none.
pub(super) fn unwatched(
    trigger: &ast::Trigger,
    noun: Option<&serde_json::Value>,
) -> Option<ast::Trigger> {
    let mut value = serde_json::to_value(trigger).ok()?;
    let mut any = false;
    watched_objects(&mut value, "", &mut |_, what| {
        let printed = noun.cloned().unwrap_or_else(|| {
            let mut filter = what["filter"].take();
            if let Some(filter) = filter.as_object_mut() {
                filter.retain(|field, _| matches!(field.as_str(), "types" | "subtypes" | "cls"));
            }
            filter
        });
        let printed = match printed {
            serde_json::Value::Object(fields) if !fields.is_empty() => fields.into(),
            _ => serde_json::json!({"cls": "permanent"}),
        };
        *what = serde_json::json!({
            "ref": "filter",
            "filter": printed,
            "count": {"amount": "fixed", "value": 1},
        });
        any = true;
    });
    any.then(|| serde_json::from_value(value).ok()).flatten()
}

/// The paths in `trigger` of the objects [`unwatched`] replaces.
pub(super) fn watched_paths(trigger: &ast::Trigger) -> Vec<String> {
    let mut paths = vec![];
    if let Ok(mut value) = serde_json::to_value(trigger) {
        watched_objects(&mut value, "", &mut |at, _| paths.push(at.to_owned()));
    }
    paths
}

fn watched_objects(
    trigger: &mut serde_json::Value,
    at: &str,
    visit: &mut impl FnMut(&str, &mut serde_json::Value),
) {
    if let Some(events) = trigger.get_mut("events").and_then(|e| e.as_array_mut()) {
        for (index, event) in events.iter_mut().enumerate() {
            watched_objects(event, &format!("{at}/events/{index}"), visit);
        }
    } else if let Some(what) = trigger.get_mut("what")
        && matches!(what["ref"].as_str(), Some("that" | "it" | "target"))
    {
        visit(&format!("{at}/what"), what);
    }
}

/// The objects of `trigger`, that of `step`, the creating ability knows.
pub(crate) fn watched_refs<'a>(
    step: &'a ast::Effect,
    trigger: &ast::Trigger,
) -> Vec<&'a ast::ObjectRef> {
    let paths = watched_paths(trigger);
    let mut refs = vec![];
    step.visit_operands(|at, node| {
        if let ast::AbilityNode::Object(object) = node
            && let Some(at) = at.strip_prefix("/trigger")
            && paths.iter().any(|path| path == at)
        {
            refs.push(object);
        }
    });
    refs
}

/// The object a created trigger's event names again (CR 603.7c).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Watched {
    /// The creating ability's source, which every trigger can name.
    Source,
    Taken(Source),
}

/// Register a delayed ability with its own scope (CR 603.7a, 603.7e).
/// `until`: its printed duration, `watched`: the object its event names.
pub(crate) fn delayed(
    cx: &mut crate::rules::StepCx<'_>,
    effect: &ast::EffectCreateDelayedTrigger,
    until: Option<Until>,
    watched: Option<Watched>,
) -> Result<Instruction, Failure> {
    let (event, waits) = if waits_for_step(&effect.trigger) {
        if until.is_some() {
            return Err(delayed_reject("duration"));
        }
        delayed_step(effect, false, cx.program.instructions.last())?
    } else {
        delayed_event(effect, until, watched)?
    };
    let intervening = (effect.condition.as_deref())
        .map(|clause| events::intervening(clause, &event, None))
        .transpose()?;
    let creator = Rc::new(Creator::of(cx));
    let at = (cx.context, cx.source_block);
    let taken = watched.and_then(|watched| match watched {
        Watched::Source => None,
        Watched::Taken(from) => Some(from),
    });
    let (program, taken) = delayed_body(effect, &event, at, taken, Some(creator))?;
    let take = takes(cx, taken);
    let mut ability = TriggeredAbility::created(event, program);
    ability.condition = match ability.condition {
        TriggerCondition::Event { pattern, .. } => TriggerCondition::on_if(pattern, intervening),
        state => state,
    };
    Ok(delayed_node(ability, waits, take, cx.source_block))
}

/// The event of a created trigger that waits for anything but a step, and
/// how long it does (CR 603.7b): once if it says "next", or if it waits for
/// one object to leave; else each time within its duration.
fn delayed_event(
    effect: &ast::EffectCreateDelayedTrigger,
    until: Option<Until>,
    watched: Option<Watched>,
) -> Result<(EventPattern, Waits), Failure> {
    // A created trigger sits on no card, so it reads none.
    let card = Card {
        kind: CardKind::Instant,
        additional_types: &[],
        subtypes: &[],
        bestows: false,
        door: None,
    };
    let printed = watched.and_then(|_| {
        unwatched(
            &effect.trigger,
            Some(&serde_json::json!({"types": ["creature"]})),
        )
    });
    let (mut event, None) = events::pattern(&card, printed.as_ref().unwrap_or(&effect.trigger))?
    else {
        return Err(delayed_reject("while"));
    };
    if let Some(watched) = watched {
        let object = match watched {
            Watched::Source => kir::Ref::Source,
            // The watched object is the first entry the trigger takes.
            Watched::Taken(_) => kir::Ref::kept(0, kir::StepRole::Objects),
        };
        event.each_subject(&mut |subject| *subject = kir::Pred(vec![kir::Atom::Is { object }]));
    }
    let next = effect.occurrence == ast::EffectCreateDelayedTriggerOccurrence::Next;
    if next && effect.next_only.is_none() {
        return Err(delayed_reject("nextOnly"));
    }
    let times = if next || watched.is_some() && event.looks_back() {
        WaitTimes::Next
    } else if until.is_some() {
        WaitTimes::Each
    } else {
        return Err(delayed_reject("duration"));
    };
    let turn = None;
    Ok((event, Waits { times, until, turn }))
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
            Source::Target(slot) => kir::TakeFrom::Target { slot },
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
    let (event, waits) = delayed_step(effect, true, None)?;
    let at = (Context::Triggered, source_block);
    let (program, _) = delayed_body(effect, &event, at, None, None)?;
    let ability = TriggeredAbility::created(event, program);
    Ok(delayed_node(ability, waits, vec![], source_block))
}

/// A delayed trigger's own text and the entries it takes of `creator`.
fn delayed_body(
    effect: &ast::EffectCreateDelayedTrigger,
    event: &EventPattern,
    (context, source_block): (Context, u32),
    watched: Option<Source>,
    creator: Option<Rc<Creator>>,
) -> Result<(SpellProgram, Vec<(u32, Source)>), Failure> {
    if effect.effects.is_empty() {
        return Err(delayed_reject("effects"));
    }
    direct_sentences(&effect.effects)?;
    let scope = Scope {
        spell_source: context == Context::Spell,
        ..crate::rules::trigger_scope(&TriggerCondition::on(event.clone()))
    };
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
    ability: TriggeredAbility,
    waits: Waits,
    take: Vec<kir::Take>,
    source_block: u32,
) -> Instruction {
    Instruction::Kernel {
        node: Node::Delayed {
            ability: Box::new(ability),
            waits,
            take,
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
    opening_hand: bool,
    previous: Option<&Instruction>,
) -> Result<(EventPattern, Waits), Failure> {
    use ast::{PhaseName, Trigger, TriggerAnyOfInPhasePhase, TriggerVariant37Whose, TurnOwner};
    let reject = delayed_reject;
    let step = |step, active, turn| {
        let event = EventPattern::StepBegins { step, active };
        let waits = Waits::next();
        (event, Waits { turn, ..waits })
    };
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
            let begins = match phase.phase {
                PhaseName::EndStep => BeginningStep::End,
                PhaseName::Upkeep => BeginningStep::Upkeep,
                PhaseName::EndOfCombat => BeginningStep::EndOfCombat,
                _ => return Err(reject("trigger")),
            };
            let active = match phase.whose.as_ref() {
                TriggerVariant37Whose::TurnOwner(TurnOwner::EachPlayer) => PlayerExpr::EachPlayer,
                TriggerVariant37Whose::TurnOwner(TurnOwner::Your) => {
                    PlayerExpr::you(Context::Triggered)
                }
                _ => return Err(reject("trigger")),
            };
            // The admitted end-of-combat wording has no player filter.
            if begins == BeginningStep::EndOfCombat && active != PlayerExpr::EachPlayer {
                return Err(reject("trigger"));
            }
            Ok(step(begins, active, None))
        }
        Trigger::PhaseInTurn(phase)
            if trigger.first_unread_field(&["phase", "turn"]).is_none()
                && phase.phase == TriggerAnyOfInPhasePhase::Upkeep
                && matches!(phase.turn.as_ref(), ast::TurnRef::Next(next) if next.whose.is_none()) =>
        {
            Ok(step(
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
            Ok(step(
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
            let begins = match phase.phase {
                TriggerAnyOfInPhasePhase::Upkeep => BeginningStep::Upkeep,
                TriggerAnyOfInPhasePhase::PrecombatMain => BeginningStep::PrecombatMain,
                _ => return Err(reject("trigger")),
            };
            // "The first upkeep" is the game's; "your first" is the
            // revealer's, the next such step of their turn.
            let active = match first.whose.as_deref() {
                None => PlayerExpr::EachPlayer,
                Some(ast::PlayerRef::You(_)) => PlayerExpr::you(Context::Triggered),
                Some(_) => return Err(reject("trigger")),
            };
            Ok(step(begins, active, None))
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
    let you = reflexive_actor(trigger)?;
    let when = match crate::references::performed_producer(you) {
        Some((_, at)) => kir::ReflexiveWhen::Did {
            of: performed_step(cx, at)?,
        },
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

/// The "you" whose preceding action a reflexive trigger reads, once its body
/// is admitted.
fn reflexive_actor(
    trigger: &ast::EffectCreateReflexiveTrigger,
) -> Result<&ast::PlayerRef, Failure> {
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
