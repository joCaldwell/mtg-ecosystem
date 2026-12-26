//! The event of a printed trigger (CR 603.2): one [`pattern`] for what an
//! ability watches, what else it asks as that happens ([`Watched`]), and one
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

/// An event a trigger watches, and what it asks as it happens.
pub(super) struct Watched {
    pub event: EventPattern,
    /// CR 603.2: "while", read once.
    pub gate: Option<kir::Cond>,
    /// "Your second spell each turn".
    pub ordinal: Option<kir::Cond>,
}

impl Watched {
    /// The event, if it asks nothing else.
    pub fn alone(self) -> Option<EventPattern> {
        (self.gate.is_none() && self.ordinal.is_none()).then_some(self.event)
    }
}

/// The one event a printed trigger names. `each`: "one or more" is read of
/// each, which a limit to one a turn makes the same ([`trigger_limit`]).
pub(super) fn pattern(
    card: &Card<'_>,
    trigger: &ast::Trigger,
    each: bool,
) -> Result<Watched, Failure> {
    let mut events = vec![];
    let printed = printed(trigger);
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
                for what in things(one.of.what.as_deref()) {
                    for &other in &others {
                        events.extend(happening::happening(card, &one.of, [what, other], each)?);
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
    let event = one_event(events)
        .ok_or_else(|| unsupported("abilities.trigger", "trigger without an event"))?;
    // CR 603.2c: what only one of two events asks can't be asked of the
    // ability, which would ask it of both.
    let first = said(printed[0]);
    let asks = |of: Option<&ast::Happened>| {
        of.map(|of| {
            (
                of.while_true.clone(),
                of.ordinal.clone(),
                of.not_ordinal.clone(),
            )
        })
        .filter(|asks| *asks != (None, None, None))
    };
    if printed.iter().any(|one| asks(said(one)) != asks(first)) {
        return Err(intervening::gate_reject("branch"));
    }
    let gate = (first.and_then(|first| first.while_true.as_deref()))
        .map(|clause| intervening::gate(&event, clause))
        .transpose()?;
    // CR 701.54a: "you choose a creature as your Ring-bearer" is the Ring
    // tempting you, when that action actually chose a creature.
    let chose = first.is_some_and(|first| first.act == ast::HappenedAct::ChoosesRingBearer);
    let gate = gate.or_else(|| {
        chose.then(|| kir::Cond::Satisfies {
            object: kir::Ref::EventObject {
                role: kir::EventObjectRole::Chosen,
            },
            filter: Pred(vec![kir::Atom::Type {
                kind: CardKind::Creature,
            }]),
        })
    });
    let ordinal = first
        .map(|first| ordinal(&event, first))
        .transpose()?
        .flatten();
    if gate.is_some() && ordinal.is_some() {
        return Err(unsupported(
            "compose.block",
            "trigger:occurrence:event_gated",
        ));
    }
    Ok(Watched {
        event,
        gate,
        ordinal,
    })
}

/// Each event `trigger` prints, a list's in order.
fn printed(trigger: &ast::Trigger) -> Vec<&ast::Trigger> {
    match trigger {
        ast::Trigger::AnyOf(any) => any.events.iter().flat_map(printed).collect(),
        one => vec![one],
    }
}

fn said(trigger: &ast::Trigger) -> Option<&ast::Happened> {
    match trigger {
        ast::Trigger::Event(one) => Some(&one.of),
        _ => None,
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

/// "Your Nth [filtered] spell or card each turn" and "other than your first",
/// which is the second or any later one, counted among what the event itself
/// says ([`kir::HistoryQuery::event_prefix`]).
fn ordinal(pattern: &EventPattern, said: &ast::Happened) -> Result<Option<kir::Cond>, Failure> {
    use kir::HistoryPlayer::{Any, Controller, EventPlayer, Opponents};
    let reject =
        |detail: &str| unsupported("compose.block", format!("trigger:occurrence:{detail}"));
    let (nth, per_player, cmp) = match (&said.ordinal, &said.not_ordinal) {
        (None, None) => return Ok(None),
        (Some(nth), None) if nth.among.is_none() && (1..=4).contains(&nth.nth) => {
            (nth.nth, nth.per.is_some(), kir::Cmp::Exactly)
        }
        (None, Some(first)) if first.each.is_none() && first.nth == 1 => {
            (2, first.per.is_some(), kir::Cmp::AtLeast)
        }
        _ => return Err(reject("ordinal")),
    };
    let player = (pattern.happening())
        .filter(|one| one.together.is_none())
        .filter(|one| {
            one.act.is_action()
                || matches!(
                    one.act,
                    EventAct::Casts
                        | EventAct::Draws
                        | EventAct::GainsLife
                        | EventAct::LosesLife
                        | EventAct::Discards
                )
        })
        .and_then(|one| one.who.as_ref());
    // "The Nth spell of a turn" includes every caster. Per-player wording
    // names the event player, even when a different seat observes.
    let selections = match player {
        Some(_) if per_player => vec![EventPlayer],
        Some(PlayerExpr::EachPlayer) if pattern.is(EventAct::Casts) => vec![Any],
        Some(p) if p.is_you() => vec![EventPlayer],
        Some(_) => return Err(reject("player")),
        // The event itself says whose are counted.
        None => vec![Any, Controller, Opponents],
    };
    (selections.into_iter())
        .find_map(|player| kir::HistoryQuery::event_prefix(pattern, player))
        .map(|query| query.compare(cmp, nth.into()))
        .filter(|ordinal| kir::HistoryQuery::is_ordinal(pattern, ordinal))
        .ok_or_else(|| reject(pattern.reporting_key()))
        .map(Some)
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
    if let Ok(Watched { event, .. }) = pattern(card, trigger, false) {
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
