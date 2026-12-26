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
use crate::rules::card_result::{Did, ThisWay, this_way};
use kir::{EventPattern, NamedTurn, Node, PlayerExpr, Until, WaitTimes, Waits};
use mtg_contracts::{BeginningStep, TriggerCondition, TriggeredAbility};
use std::collections::BTreeSet;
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
        let (event, waits) = delayed_step(effect, false, cx.program.instructions.last())?;
        (event, Waits { until, ..waits })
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
    let take = takes(cx, taken, None);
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
        name: "",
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
        // The object replaces the noun it was read as. CR 400.3: whose
        // graveyard it reaches is the event's own.
        let noun = kir::Atom::Type {
            kind: CardKind::Creature,
        };
        event.each_happening(&mut |one| {
            if let Some(what) = &mut one.what {
                what.0.retain(|atom| *atom != noun);
                what.0.insert(0, kir::Atom::Is { object });
            }
        });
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
/// `about`: the objects of the instruction it follows that it is about.
fn takes(
    cx: &mut crate::rules::StepCx<'_>,
    taken: Vec<(u32, Source)>,
    about: Option<&(usize, kir::Pred)>,
) -> Vec<kir::Take> {
    let entry = |(id, from)| {
        let mut is = kir::Pred::default();
        let from = match from {
            Source::Step(index) => {
                if let Some((_, of)) = about.filter(|(at, _)| *at == index) {
                    is = of.clone();
                }
                let id = crate::rules::card_result::keep(cx, index);
                kir::Past::Step { id }
            }
            Source::Event(role) => kir::Past::Event { role },
            Source::Target(kir::TargetUse { slot, member }) => kir::Past::Target { slot, member },
            Source::Cost(term) => kir::Past::Cost { term },
            Source::Successor => kir::Past::Next {
                of: kir::Next::Source,
            },
        };
        kir::Take { id, from, is }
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
    let onto = SpellProgram::instructions(SpellTiming::Instant);
    let (program, taken) = created_body(
        &effect.effects,
        source_block,
        scope,
        watched,
        creator,
        &[],
        (&onto, None),
    )?;
    // CR 115.1, 603.3d: in "Destroy target creature at end of combat" the
    // creating ability announces the target, not the trigger.
    if effect.targets == ast::EffectCreateDelayedTriggerTargets::EnclosingAbility
        && !program.targets.is_empty()
    {
        return Err(delayed_reject("targets"));
    }
    Ok((program, taken))
}

/// A created trigger's own text, an ability with its own targets and names
/// (CR 603.7, 603.12), and the entries it reads of `creator`. A name it
/// gives is none that `before`, the modes before it, gave. It follows
/// `onto`, the text of the modes chosen with it, whose targets and
/// instructions its pronouns don't mean (CR 700.2d). `tested` is what the
/// "if" of its one sentence asks, when its caller read that.
fn created_body(
    effects: &[ast::Sentence],
    source_block: u32,
    scope: Scope,
    watched: Option<Source>,
    creator: Option<Rc<Creator>>,
    before: &[Instruction],
    (onto, tested): (&SpellProgram, Option<&kir::Cond>),
) -> Result<(SpellProgram, Vec<(u32, Source)>), Failure> {
    let scope = Scope {
        floor: crate::operands::Floor {
            targets: onto.targets.len(),
            instructions: onto.instructions.len(),
        },
        ..scope
    };
    let mut known = Vec::from_iter(watched);
    // The text is lowered again once its entries are known, so that their
    // names come before its own.
    loop {
        let vars = VarIds::taking(Takes::new(creator.clone(), &known));
        vars.names.reserve(names::nodes(before));
        vars.names.reserve(names::nodes(&onto.instructions));
        let mut program = onto.clone();
        let paid = asks_first(effects);
        let asked = match (paid, tested) {
            (Some(_), _) => Some(1),
            (None, tested) => tested.map(|_| 0),
        };
        let printed;
        let lowered = match asked {
            Some(at) => {
                let mut plain = effects.to_vec();
                (plain[at].condition, plain[at].condition_kind) = (None, None);
                printed = crate::references::copied_sentences(effects, plain);
                &printed[..]
            }
            None => effects,
        };
        crate::references::own_program(|| {
            append_spell_effects(
                &mut program,
                lowered,
                source_block as usize,
                &mut BTreeMap::new(),
                scope,
                Context::Triggered,
                &vars,
            )
        })?;
        crate::compose::inspection::fold(&mut program.instructions, onto.instructions.len())?;
        if let Some(paid) = paid {
            decide(&mut program, onto.instructions.len(), paid, &vars)?;
        }
        if let Some(tested) = tested {
            program = tested_again(program, onto.instructions.len(), tested);
        }
        let reads = |id: u32| {
            let named = |reads: Option<BTreeSet<kir::Past>>| {
                reads.is_none_or(|reads| reads.contains(&kir::Past::Step { id }))
            };
            // CR 603.3d: "up to that many target creatures".
            let numbers = program
                .targets
                .iter()
                .filter_map(|t| t.number.computed_count());
            names::nodes(&program.instructions).any(|node| named(kir::past_reads(node)))
                || numbers.map(kir::amount_past).any(named)
        };
        let mut taken = vars.takes.entries();
        taken.retain(|(id, from)| Some(*from) == watched || reads(*id));
        if taken.iter().map(|(_, from)| from).eq(&known) {
            return Ok((program, taken));
        }
        known = taken.into_iter().map(|(_, from)| from).collect();
    }
}

/// CR 118.12, 603.7: a body that is "pay [cost]. If you don't, ..." or "If you
/// do": whether its second sentence follows the payment or its absence.
fn asks_first(effects: &[ast::Sentence]) -> Option<bool> {
    let [pay, reader] = effects else {
        return None;
    };
    if !matches!(pay.steps.as_slice(), [ast::Effect::PayCost(_)])
        || reader.condition_kind != Some(ast::SentenceConditionKind::If)
        || reader.condition_position.is_some()
        || reader.otherwise.is_some()
    {
        return None;
    }
    match control::decision_read(reader.condition.as_deref()?)? {
        (None, ast::ConditionPrecedingActionOutcome::Performed) => Some(true),
        (None, ast::ConditionPrecedingActionOutcome::NotPerformed) => Some(false),
        _ => None,
    }
}

/// The payment at `from`, then what follows it, if it was `paid` or not.
fn decide(
    program: &mut SpellProgram,
    from: usize,
    paid: bool,
    vars: &VarIds,
) -> Result<(), Failure> {
    let mut steps = program.instructions.split_off(from).into_iter();
    let (
        Some(Instruction::Kernel {
            node: pay,
            source_block,
        }),
        rest,
    ) = (
        steps.next(),
        steps.map(|Instruction::Kernel { node, .. }| node),
    )
    else {
        return Err(delayed_reject("payment"));
    };
    let mut rest: Vec<_> = rest.collect();
    let Node::Pay(pay) = pay else {
        return Err(delayed_reject("payment"));
    };
    let body = match rest.len() {
        1 => rest.remove(0),
        _ => Node::Seq(rest),
    };
    let steps = Node::paying(vars.names.next(), pay, paid, body);
    (program.instructions).extend(steps.map(|node| Instruction::Kernel { node, source_block }));
    Ok(())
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
        let event = EventPattern::step(step, active);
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
            let begins = events::beginning(phase.phase).ok_or_else(|| reject("trigger"))?;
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

/// The action a reflexive trigger's event names (CR 603.12).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Performed {
    /// "When you do": the one printed just before.
    Before,
    /// "When you [verb] a card this way", "when a card is exiled this way".
    ThisWay(Did),
}

/// The action that is the event of `trigger`, and the node of the event that
/// says so: its "you", or the thing something happened to.
pub(crate) fn performed_by_you(
    trigger: &ast::EffectCreateReflexiveTrigger,
) -> Option<(Performed, ast::AbilityNode<'_>)> {
    use ast::EffectCreateReflexiveTriggerEvent as Event;
    let (performed, who) = match trigger.event.as_ref() {
        Event::PrecedingAction(action) if action.performed => {
            (Performed::Before, Some(&*action.who))
        }
        // "When you pay this cost one or more times".
        Event::RepeatedPayment(payment) => (Performed::Before, Some(&*payment.who)),
        Event::EventResult(result)
            if matches!(&*result.comparison, ast::Comparison { op: ast::ComparisonOp::Ge, value }
                if matches!(&**value, ast::Amount::Fixed(one) if one.value == 1)) =>
        {
            use ast::ObjectRelationEventResultScope::ThisWay;
            let (did, who) = match result.of.relation.as_deref()? {
                ast::ObjectRelation::EventResult(way)
                    if way.period.is_none() && way.scope == ThisWay =>
                {
                    (Did::Event(way.event), way.who.as_deref())
                }
                ast::ObjectRelation::ZoneChange(way)
                    if way.period.is_none() && way.scope.is_some() =>
                {
                    (Did::Reached(way.to.zone), way.who.as_deref())
                }
                _ => return None,
            };
            if who.is_none() {
                return Some((
                    Performed::ThisWay(did),
                    ast::AbilityNode::Filter(&result.of),
                ));
            }
            (Performed::ThisWay(did), who)
        }
        _ => return None,
    };
    let who = who.filter(|who| matches!(who, ast::PlayerRef::You(_)))?;
    Some((performed, ast::AbilityNode::Player(who)))
}

/// CR 603.12: "When you do, ...". The event is the one action or payment of
/// the sentence before it, whose result this step reads
/// ([`performed_step`]). The body is
/// its own ability with its own targets and scope, whose source is the
/// creating ability's source (CR 603.7, 603.7e).
pub(crate) fn reflexive(
    cx: &mut crate::rules::StepCx<'_>,
    trigger: &ast::EffectCreateReflexiveTrigger,
) -> Result<Instruction, Failure> {
    let (performed, said) = reflexive_actor(trigger)?;
    let tested = reflexive_condition(cx, &trigger.effects)?;
    let paid_event;
    let about;
    let when = match (performed, crate::references::reflexive_event(said)) {
        (_, Some((_, at))) => {
            let (of, paid) = performed_step(cx, performed, at)?;
            paid_event = paid;
            let filter = match event_this_way(trigger)? {
                Some(way) => performed_objects(cx, &way, at, of)?,
                None => kir::Pred::default(),
            };
            about = at.map(|at| (at, filter.clone()));
            kir::ReflexiveWhen {
                of,
                filter,
                condition: tested.clone(),
            }
        }
        (_, None) => return Err(reject("producer")),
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
    if paid_event {
        scope.event = crate::operands::EventRoles::of(&sacrifice_event(cx)).of_payment();
    }
    scope.event = scope.event.with_players_of(cx.event);
    let creator = Rc::new(Creator::of(cx));
    let text = |effects: &[ast::Sentence], before: &[Instruction], onto: &SpellProgram| {
        let creator = Some(creator.clone());
        let tested = tested.as_ref();
        created_body(
            effects,
            cx.source_block,
            scope,
            None,
            creator,
            before,
            (onto, tested),
        )
    };
    let base = SpellProgram::instructions(SpellTiming::Instant);
    let ((program, taken), modal) = if modal::declared(&trigger.effects) {
        let (modal, taken) = modal::reflexive(&trigger.effects, cx.source_block, cx.vars, text)?;
        ((base, taken), Some(Box::new(modal)))
    } else {
        (text(&trigger.effects, &[], &base)?, None)
    };
    let take = takes(cx, taken, about.as_ref());
    Ok(Instruction::Kernel {
        node: Node::Reflexive {
            when,
            take,
            program: Box::new(program),
            modal,
        },
        source_block: cx.source_block,
    })
}

/// CR 603.12: the sacrifice you made, as the text it triggers sees it.
fn sacrifice_event(cx: &crate::rules::StepCx<'_>) -> EventPattern {
    let any = kir::EventAct::Sacrifices.of(kir::Pred::default());
    any.who(PlayerExpr::you(cx.context)).into()
}

/// CR 603.4, 603.12: the "if" printed right after "When you do", which
/// governs the whole text.
fn reflexive_condition(
    cx: &crate::rules::StepCx<'_>,
    effects: &[ast::Sentence],
) -> Result<Option<kir::Cond>, Failure> {
    let Some(clause) = effects
        .iter()
        .find_map(|sentence| sentence.condition.as_deref())
    else {
        return Ok(None);
    };
    let [only] = effects else {
        return Err(reject("condition:scope"));
    };
    if only.condition_kind != Some(ast::SentenceConditionKind::If) || cx.context == Context::Spell {
        return Err(reject("condition"));
    }
    // It reads the game and its source, and nothing of an event.
    events::intervening(clause, &sacrifice_event(cx), None).map(Some)
}

/// CR 603.4: the text from `from` on happens only if `tested` is still so.
fn tested_again(mut program: SpellProgram, from: usize, tested: &kir::Cond) -> SpellProgram {
    let steps = program.instructions.split_off(from);
    let Some(Instruction::Kernel { source_block, .. }) = steps.first() else {
        return program;
    };
    let source_block = *source_block;
    let mut steps: Vec<_> = (steps.into_iter())
        .map(|Instruction::Kernel { node, .. }| node)
        .collect();
    let then = match steps.len() {
        1 => steps.remove(0),
        _ => Node::Seq(steps),
    };
    program.instructions.push(Instruction::Kernel {
        source_block,
        node: Node::If {
            condition: tested.clone(),
            then: Box::new(then),
            otherwise: None,
        },
    });
    program
}

/// "When you discard a nonland card this way": what the event says of the
/// objects of its step.
fn event_this_way(
    trigger: &ast::EffectCreateReflexiveTrigger,
) -> Result<Option<ThisWay<'_>>, Failure> {
    use ast::EffectCreateReflexiveTriggerEvent as Event;
    match trigger.event.as_ref() {
        Event::EventResult(result) => this_way(&result.of),
        _ => Ok(None),
    }
}

/// The action a reflexive trigger reads and the "you" whose it is, once its
/// body is admitted.
fn reflexive_actor(
    trigger: &ast::EffectCreateReflexiveTrigger,
) -> Result<(Performed, ast::AbilityNode<'_>), Failure> {
    let event = performed_by_you(trigger).ok_or_else(|| reject("preceding_action"))?;
    if trigger.effects.is_empty() {
        return Err(reject("body"));
    }
    Ok(event)
}

/// CR 603.12a: what `way` says of the objects of the step at `at`, kept as
/// `of`; the trigger fires once if any of them is so.
fn performed_objects(
    cx: &crate::rules::StepCx<'_>,
    way: &ThisWay<'_>,
    at: Option<usize>,
    of: kir::Past,
) -> Result<kir::Pred, Failure> {
    let step = at.and_then(|at| cx.program.instructions.get(at));
    let Some(Instruction::Kernel { node, .. }) = step else {
        return Err(reject("producer"));
    };
    let you = Some(PlayerExpr::you(cx.context));
    match way.members(node, of, you, cx.context, false)? {
        kir::SetExpr::Past {
            of: kir::Past::Step { .. },
            filter,
            ..
        } => Ok(filter),
        _ => Err(reject("producer")),
    }
}

/// CR 603.12, 608.2c: the producing action lowered to `at`, the block's
/// last instruction unless the event names its verb, and is the controller's
/// own admitted action ([`kir::you_did`]). A "may" the peel left for that action
/// wraps only it later (`control::apply`); the checker then proves the
/// chooser.
fn performed_step(
    cx: &mut crate::rules::StepCx<'_>,
    performed: Performed,
    at: Option<usize>,
) -> Result<(kir::Past, bool), Failure> {
    let instructions = &cx.program.instructions;
    let admitted = |at: usize| match performed {
        Performed::Before => at + 1 == instructions.len(),
        Performed::ThisWay(_) => crate::rules::step_supply(instructions, at).is_some(),
    };
    let Some(from) = at.filter(|&at| admitted(at)) else {
        return Err(reject("producer"));
    };
    let Instruction::Kernel { node, source_block } = &instructions[from];
    if from < cx.floor.instructions || *source_block != cx.source_block {
        return Err(reject("producer"));
    }
    // CR 118.12: a payment is done whole or not at all.
    let paid = matches!(node.unnamed(), kir::Node::Pay(pay) if pay.who.is_you());
    let performed = match paid {
        true => Ok(()),
        false => kir::you_did(node.unnamed()).map(|_| ()),
    };
    performed.map_err(reject)?;
    let id = crate::rules::card_result::keep(cx, from);
    Ok((kir::Past::Step { id }, paid))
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
