//! The event of a printed trigger (CR 603.2): one [`pattern`] for what an
//! ability watches, with what each event asks as it happens, and one
//! [`intervening`] for its "if" (CR 603.4). Every printed event is one
//! [`ast::Happened`], lowered by [`happening`]; the event never depends on
//! the effects.
//!
//! CR 603.6a: an entering object is matched on the resulting battlefield.
//! CR 700.4, 603.10a: "dies" and "is put into a graveyard from the
//! battlefield" are one event, matched on the prior battlefield.
//! CR 508.3a: an attacking creature is matched as it is declared.
//! CR 201.5: "this" and the card's name are the source; "other" excludes it.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt

mod happening;
mod intervening;

use super::*;
use crate::operands::{Printed, Thing};
use mtg_contracts::kir::{EventAct, Happening};

pub(super) use happening::attack_player;
pub(crate) use happening::{act, dies, filter, leaves_to, object, things};
pub(super) use intervening::intervening;

/// The one event a printed trigger names. `each`: "one or more" is read of
/// each, which a limit to one a turn makes the same ([`trigger_limit`]).
pub(super) fn pattern(
    card: &Card<'_>,
    trigger: &ast::Trigger,
    each: bool,
) -> Result<EventPattern, Failure> {
    let mut events = vec![];
    let printed = printed(trigger);
    // CR 201.5: "when this enters and whenever it attacks".
    let mut own = None;
    for one in &printed {
        match one {
            ast::Trigger::Event(one) => {
                let other = one.of.other.as_deref();
                // Whom a creature attacks is one answer, not two events.
                let others = match other {
                    Some(other) if other.role != ast::HappenedOtherRole::Defender => {
                        things(Some(&other.thing))
                    }
                    _ => vec![None],
                };
                for mut what in things(one.of.what.as_deref()) {
                    match what.and_then(object) {
                        Some(ast::ObjectRef::It(_)) if own.is_some() => what = own,
                        Some(it) if happening::names_own_card(it) => own = what,
                        _ => {}
                    }
                    for &other in &others {
                        for event in happening::happening(card, &one.of, [what, other], each)? {
                            events.push(asked(event, &one.of)?);
                        }
                    }
                }
            }
            ast::Trigger::Phase(phase) => events.push(phase_begins(card, phase)?),
            // CR 603.8: a state trigger names no event.
            ast::Trigger::State(_) | ast::Trigger::AnyOf(_) => {
                return Err(trigger_field("state", "unlowered"));
            }
        }
    }
    one_event(events).ok_or_else(|| unsupported("abilities.trigger", "trigger without an event"))
}

/// CR 603.2: `one` with what its words ask as it happens: "while", and which
/// of its kind it is.
fn asked(mut one: Happening, said: &ast::Happened) -> Result<Happening, Failure> {
    one.rank = rank(&one, said)?;
    let mut asks = Vec::from_iter(one.when.take().map(|when| *when));
    if let Some(clause) = &said.while_true {
        asks.push(intervening::circumstance(&one, clause)?);
    }
    // CR 701.54a: "you choose a creature as your Ring-bearer" is the Ring
    // tempting you, when that action actually chose a creature.
    if said.act == ast::HappenedAct::ChoosesRingBearer {
        asks.push(kir::Cond::Satisfies {
            object: kir::Ref::EventObject {
                role: kir::EventObjectRole::Chosen,
            },
            filter: Pred(vec![kir::Atom::Type {
                kind: CardKind::Creature,
            }]),
        });
    }
    Ok(match asks.len() {
        0 => one,
        1 => one.when(asks.remove(0)),
        _ => one.when(kir::Cond::All { conditions: asks }),
    })
}

/// Each event `trigger` prints, a list's in order.
fn printed(trigger: &ast::Trigger) -> Vec<&ast::Trigger> {
    match trigger {
        ast::Trigger::AnyOf(any) => any.events.iter().flat_map(printed).collect(),
        one => vec![one],
    }
}

/// CR 603.2c: events that differ only in what they happen to are one, of any
/// of those things.
fn one_event(mut events: Vec<Happening>) -> Option<EventPattern> {
    events.dedup();
    let alike = |one: &Happening| {
        one.what.is_some()
            && one.clone().what(Pred::default()) == events[0].clone().what(Pred::default())
    };
    if events.len() > 1 && events.iter().all(alike) {
        let alternatives = events.iter().map(|one| one.thing().clone()).collect();
        let what = Pred(vec![Atom::AnyOf { alternatives }]);
        return Some(events.swap_remove(0).what(what).into());
    }
    events
        .into_iter()
        .map(EventPattern::from)
        .reduce(event_alternative)
}

/// "Your Nth [filtered] spell or card each turn", "other than your first",
/// which is the second or any later one, and "except the first one they draw
/// in each of their draw steps" ([`Happening::ranked`]).
fn rank(one: &Happening, said: &ast::Happened) -> Result<Option<kir::Rank>, Failure> {
    fn reject<T>(detail: &str) -> Result<T, Failure> {
        Err(trigger_field("rank", detail))
    }
    let (nth, or_later, per_player, in_draw_step) = match (&said.ordinal, &said.not_ordinal) {
        (None, None) => return Ok(None),
        (Some(nth), None) if nth.among.is_none() => (nth.nth, false, nth.per.is_some(), false),
        (None, Some(first)) if first.nth == 1 => {
            (2, true, first.per.is_some(), first.each.is_some())
        }
        _ => return reject("ordinal"),
    };
    let everyone = one.who == Some(PlayerExpr::EachPlayer);
    let you = one.who.as_ref().is_some_and(PlayerExpr::is_you);
    // "The Nth spell of a turn" includes every caster. Per-player wording
    // names the event player, even when a different seat observes.
    let anyone = everyone && !per_player && !in_draw_step && one.act != EventAct::BecomesTarget;
    // Whoever targets it, it becomes a target.
    let counted = one.act == EventAct::BecomesTarget
        || if anyone {
            one.act == EventAct::Casts
        } else {
            one.who.is_none() || you || per_player || in_draw_step
        };
    if !counted {
        return reject("player");
    }
    Ok(Some(kir::Rank {
        nth: u32::try_from(nth).or_else(|_| reject("ordinal"))?,
        or_later,
        anyone,
        in_draw_step,
    }))
}

fn event_alternative(first: EventPattern, second: EventPattern) -> EventPattern {
    EventPattern::AnyOf {
        first: Box::new(first),
        second: Box::new(second),
    }
}

/// CR 603.8: the body of a state trigger, which names no event and so no
/// [`pattern`]; `None` for every event trigger.
pub(super) fn state(trigger: &ast::Trigger) -> Option<&ast::TriggerState> {
    match trigger {
        ast::Trigger::State(state) => Some(state),
        _ => None,
    }
}

/// CR 113.6, 113.6k: the zones the alternatives of `trigger` function from,
/// in printed order. "When you cast this spell and whenever this creature
/// attacks" functions on the stack for the first event and on the battlefield
/// for the second, so it lowers to one ability per zone ([`in_zone`]).
pub(super) fn zones(card: &Card<'_>, trigger: &ast::Trigger) -> Vec<FunctioningZone> {
    let mut zones = vec![];
    // An event no row reads rejects where the ability lowers it.
    if let Ok(event) = pattern(card, trigger, false) {
        for zone in event
            .alternatives()
            .filter_map(EventPattern::functioning_zone)
        {
            if !zones.contains(&zone) {
                zones.push(zone);
            }
        }
    }
    zones
}

/// The alternatives of `pattern` that function from `zone` ([`zones`]).
pub(super) fn in_zone(pattern: &EventPattern, zone: FunctioningZone) -> Option<EventPattern> {
    pattern
        .alternatives()
        .filter(|event| event.functioning_zone() == Some(zone))
        .cloned()
        .reduce(event_alternative)
}

/// The step or phase a printed name begins.
pub(super) fn beginning(phase: ast::PhaseName) -> Option<BeginningStep> {
    Some(match phase {
        ast::PhaseName::Upkeep => BeginningStep::Upkeep,
        ast::PhaseName::DrawStep => BeginningStep::Draw,
        ast::PhaseName::EndStep => BeginningStep::End,
        ast::PhaseName::Cleanup => BeginningStep::Cleanup,
        // CR 507.1, 511.1: the beginning and end of combat steps.
        ast::PhaseName::Combat => BeginningStep::BeginningOfCombat,
        ast::PhaseName::EndOfCombat => BeginningStep::EndOfCombat,
        // CR 505.1a: the main phase before combat, and every main
        // phase after it. CR 505.1b: the turn's second main phase.
        ast::PhaseName::PrecombatMain => BeginningStep::PrecombatMain,
        ast::PhaseName::PostcombatMain => BeginningStep::PostcombatMain,
        ast::PhaseName::SecondMain => BeginningStep::SecondMain,
        ast::PhaseName::Main => BeginningStep::Main,
        _ => return None,
    })
}

/// CR 500.1, 505.1a: the beginning of a step or main phase, in whose turn.
fn phase_begins(card: &Card<'_>, phase: &ast::TriggerPhase) -> Result<Happening, Failure> {
    use ast::{HappenedWhenWhose as Whose, PlayerRef, TurnOwner};
    let ast::TriggerPhase {
        phase: step,
        whose: _,
        turn: None,
        that: None,
        first_each_turn: None,
    } = phase
    else {
        return Err(trigger_field("phase", "turn"));
    };
    let step = beginning(*step)
        .ok_or_else(|| unsupported("abilities.trigger.phase", "unsupported beginning step"))?;
    let whose = || trigger_field("phase", "whose");
    let active = match phase.whose.as_deref() {
        Some(Whose::PlayerRef(who))
            if matches!(
                **who,
                PlayerRef::EnchantedPlayer(_) | PlayerRef::ChosenPlayer(_)
            ) =>
        {
            crate::operands::event_player(who).ok_or_else(whose)?
        }
        // CR 303.4b: "the upkeep of enchanted creature's controller".
        Some(Whose::PlayerRef(who)) if let Some(host) = host_of(who) => {
            attached_host(card, host)?;
            PlayerExpr::ControllerOf {
                object: kir::Ref::AttachedTo,
            }
        }
        Some(Whose::TurnOwner(TurnOwner::Your)) => PlayerExpr::you(Context::Triggered),
        Some(Whose::TurnOwner(TurnOwner::EachPlayer)) => PlayerExpr::EachPlayer,
        Some(Whose::TurnOwner(TurnOwner::EachOpponent)) => {
            PlayerExpr::opponents(Context::Triggered)
        }
        _ => return Err(whose()),
    };
    match EventPattern::step(step, active) {
        EventPattern::Happens(begins) => Ok(begins),
        _ => Err(whose()),
    }
}

/// The host whose controller `who` is.
pub(super) fn host_of(who: &ast::PlayerRef) -> Option<&ast::ObjectRefVariant29> {
    match who {
        ast::PlayerRef::Controller(who) => match &*who.of {
            ast::ObjectRef::Variant29(host) => Some(host),
            _ => None,
        },
        _ => None,
    }
}

/// The object an event names: the source (by "this" noun or by name), the
/// object it is attached to (CR 301.5, 303.4) or one filtered object.
fn subject(card: &Card<'_>, what: &ast::ObjectRef) -> Result<Pred, Failure> {
    match what {
        ast::ObjectRef::Variant29(host) => attached_host(card, host),
        ast::ObjectRef::This(_) if crate::references::names_source(what) => Ok(Pred::source()),
        ast::ObjectRef::SelfObject(_) => Ok(Pred::source()),
        ast::ObjectRef::Commander(commander)
            if matches!(&*commander.count, ast::Amount::Fixed(n) if n.value == 1)
                && matches!(&*commander.owner, ast::PlayerRef::You(_)) =>
        {
            Ok(Pred(vec![Atom::CommanderOf {
                player: PlayerExpr::you(Context::Triggered),
            }]))
        }
        ast::ObjectRef::Filter(f)
            if f.up_to.is_none()
                && f.group_constraints.is_none()
                && f.random.is_none()
                && matches!(&*f.count, ast::Amount::Fixed(n) if n.value == 1) =>
        {
            Printed::event().describe(&f.filter, Thing::Permanent)
        }
        other => Err(unsupported(
            "trigger.what",
            format!("event object {}", variant(other)),
        )),
    }
}

/// CR 608.2h: a standalone pump on the invocation's exact event source, the
/// object of an enters or attacks event.
pub(super) fn object_effect(
    pattern: &EventPattern,
    sentence: &ast::Sentence,
    block: usize,
) -> Result<Option<Instruction>, Failure> {
    let own = |act| pattern.is_own(act) && pattern.together().is_none();
    let entered = own(EventAct::Enters) || own(EventAct::IsCreated);
    if !(entered || own(EventAct::Attacks))
        || !sentence.bindings.as_ref().is_none_or(Vec::is_empty)
        || sentence.condition.is_some()
        || sentence.condition_kind.is_some()
    {
        return Ok(None);
    }
    let [pump @ ast::Effect::Pump(pumped)] = sentence.steps.as_slice() else {
        return Ok(None);
    };
    // CR 514.2: "until end of turn".
    let (Some(ast::Duration::EndOfTurn(_)), None, ast::ObjectRef::It(_)) = (
        pumped.duration.as_deref(),
        pump.first_unread_field(&["what", "power", "toughness", "duration"]),
        pumped.what.as_ref(),
    ) else {
        return Ok(None);
    };
    let (Ok(power), Ok(toughness)) = (signed_fixed(&pumped.power), signed_fixed(&pumped.toughness))
    else {
        return Ok(None);
    };
    Ok(Some(Instruction::pump(
        kir::SetExpr::source(),
        power,
        toughness,
        source_block(block)?,
    )))
}
