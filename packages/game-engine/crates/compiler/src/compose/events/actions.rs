//! Action, phase, status, counter, target, activation, and sacrifice trigger patterns.

use crate::operands::{Printed, Thing};
use mtg_contracts::kir::{self, Detail, EventAct, EventCause};

use super::{group_if_needed, host_of, only, subject, tiers, unbound};
use crate::ast;
use crate::compose::{
    Atom, BeginningStep, Card, Context, EventPattern, Failure, PlayerExpr, Pred, Subject,
    attached_host, cast_object, cast_trigger, gated, present_fields, trigger_field, unsupported,
};
use crate::operands::one_filter as one;

pub(super) fn cast(
    trigger: &ast::Trigger,
    cast: &ast::TriggerCast,
) -> Result<EventPattern, Failure> {
    tiers(
        trigger,
        None,
        cast_trigger(cast, Context::Triggered),
        || Ok(None),
    )
}

/// CR 702.122b. The recipient is the source of the paid ability.
pub(super) fn crews(
    card: &Card<'_>,
    trigger: &ast::Trigger,
    t: &ast::TriggerRecipient,
) -> Result<EventPattern, Failure> {
    use ast::TriggerRecipientTrigger as T;
    use mtg_contracts::KeywordAbility;
    let name = trigger.tag();
    let keyword = match t.trigger {
        T::Crews => KeywordAbility::Crew,
        T::Saddles => KeywordAbility::Saddle,
        T::Enlists | T::Mentors => return Err(trigger_field(name, "unlowered")),
    };
    if let Some(field) = trigger.first_unread_field(&["what", "recipient"]) {
        return Err(trigger_field(name, field));
    }
    let source = one(&t.recipient).ok_or_else(|| trigger_field(name, "recipient"))?;
    let source = Printed::event().describe(source, Thing::Permanent)?;
    Ok((EventAct::BecomesTapped.of(subject(card, &t.what)?))
        .other(source)
        .detail(Detail::Tap {
            produced: None,
            any_ability: false,
            paid: Some(keyword),
        })
        .into())
}

pub(super) fn taps_for_mana(
    card: &Card<'_>,
    trigger: &ast::Trigger,
    tapped: &ast::TriggerTapsForMana,
) -> Result<EventPattern, Failure> {
    let fail = |field| trigger_field("taps-for-mana", field);
    if let Some(field) =
        trigger.first_unread_field(&["what", "who", "producing", "producingChosenColor"])
    {
        return Err(fail(field));
    }
    // CR 106.12a: "for {C}", "for mana of the chosen color".
    let produced = match (tapped.producing, &tapped.producing_chosen_color) {
        (None, None) => None,
        (Some(symbol), None) => Some(kir::ProducedType::Is {
            color: crate::rules::activations::mana_symbol(symbol.as_str())?,
        }),
        (None, Some(chosen)) if chosen.which == ast::ObjectFilterChosenColorWhich::Chosen => {
            Some(chosen_mana().ok_or_else(|| fail("producingChosenColor"))?)
        }
        _ => return Err(fail("producingChosenColor")),
    };
    let object = match tapped.what.as_ref() {
        what if crate::references::names_source(what) => Pred::source(),
        ast::ObjectRef::Variant29(host) => attached_host(card, host)?,
        what => {
            let printed = one(what).ok_or_else(|| fail("what"))?;
            Printed::event().describe(printed, Thing::Permanent)?
        }
    };
    let activator = match tapped.who.as_deref() {
        Some(who) => crate::operands::event_player(who).ok_or_else(|| fail("who"))?,
        None => PlayerExpr::EachPlayer,
    };
    let event = EventAct::TapsForMana.of(object).who(activator);
    Ok(match produced {
        None => event,
        produced => event.detail(Detail::Tap {
            produced,
            any_ability: false,
            paid: None,
        }),
    }
    .into())
}

/// CR 605.1b: "Whenever a land's ability causes you to add one or more mana
/// of the chosen color".
pub(super) fn adds_mana(
    trigger: &ast::Trigger,
    added: &ast::TriggerAddsManaFromAbility,
) -> Result<EventPattern, Failure> {
    let fail = |field| trigger_field("adds-mana-from-ability", field);
    if let Some(field) = trigger.first_unread_field(&["who", "abilitySource", "color", "quantity"])
    {
        return Err(fail(field));
    }
    if added.color.which != ast::ObjectFilterChosenColorWhich::Chosen
        || added.quantity.op != ast::ComparisonOp::Ge
        || !matches!(&*added.quantity.value, ast::Amount::Fixed(n) if n.value == 1)
    {
        return Err(fail("quantity"));
    }
    let source = one(&added.ability_source).ok_or_else(|| fail("abilitySource"))?;
    let source = Printed::event().describe(source, Thing::Permanent)?;
    let who = crate::operands::event_player(&added.who).ok_or_else(|| fail("who"))?;
    Ok((EventAct::TapsForMana.of(source).who(who))
        .detail(Detail::Tap {
            produced: Some(chosen_mana().ok_or_else(|| fail("quantity"))?),
            any_ability: true,
            paid: None,
        })
        .into())
}

pub(super) fn counter_change(
    card: &Card<'_>,
    trigger: &ast::Trigger,
    change: &ast::TriggerCounterChange,
) -> Result<EventPattern, Failure> {
    use ast::ObjectFilterCounterConstraintsItemCounter as Printed;
    use ast::{CounterChangeMatch as Match, CounterChangeRecipient, CounterChangeSingleRecipient};
    use kir::{CounterPick, Much};
    let name = trigger.tag();
    let fail = |field| trigger_field(name, field);
    tiers(trigger, None, Err(unbound()), || {
        if !only(trigger, &["direction", "counter", "on", "match", "by"]) {
            return Ok(None);
        }
        let removed = change.direction == ast::TriggerCounterChangeDirection::Remove;
        let reaches = match change.r#match.as_ref() {
            Match::Each(_) | Match::OneOrMore(_) => None,
            Match::CrossesUpward(m) if !removed => {
                Some(u32::try_from(m.threshold).map_err(|_| fail("match.threshold"))?)
            }
            Match::LastRemoved(_) if removed => Some(1),
            _ => return Err(fail("match")),
        };
        let CounterChangeRecipient::CounterChangeSingleRecipient(recipient) = &*change.on else {
            return Err(fail("on"));
        };
        let CounterChangeSingleRecipient::Object(object) = &**recipient else {
            return Err(fail("on"));
        };
        let counter = match &*change.counter {
            Printed::CounterSpec(counter) => CounterPick::Named(
                crate::operands::object_counter_kind(&counter.r#type)
                    .map_err(|_| fail("counter"))?,
            ),
            Printed::Any => CounterPick::Any,
        };
        let by = match change.by.as_deref() {
            None => None,
            Some(ast::PlayerRef::You(_)) => Some(PlayerExpr::you(Context::Triggered)),
            Some(ast::PlayerRef::AnOpponent(_)) => Some(PlayerExpr::opponents(Context::Triggered)),
            _ => return Err(fail("by")),
        };
        // CR 603.2c: "one or more" recipients share one occurrence.
        let shared = matches!(change.r#match.as_ref(), Match::OneOrMore(m)
            if m.recipients != ast::CounterChangeMatchOneOrMoreRecipients::Each);
        let holder = match &*object.what {
            ast::ObjectRef::Each(each) if shared => {
                crate::operands::Printed::event().describe(&each.filter, Thing::Permanent)?
            }
            what => subject(card, what)?,
        };
        let act = match removed {
            true => EventAct::CountersRemoved,
            false => EventAct::CountersPut,
        };
        let event = kir::Happening {
            who: by,
            much: reaches.map(|count| Much::Reaches { count }),
            ..act.of(holder)
        };
        let each = matches!(change.r#match.as_ref(), Match::Each(_));
        let counted = event.detail(Detail::Counter {
            which: counter,
            each,
        });
        Ok(Some(group_if_needed(counted, shared)))
    })
}

/// The step or phase a printed name begins.
pub(in crate::compose) fn beginning(phase: ast::PhaseName) -> Option<BeginningStep> {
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

pub(super) fn phase_begins(
    card: &Card<'_>,
    trigger: &ast::Trigger,
    phase: &ast::TriggerVariant37,
) -> Result<EventPattern, Failure> {
    let name = trigger.tag();
    let step = beginning(phase.phase)
        .ok_or_else(|| unsupported("abilities.trigger.phase", "unsupported beginning step"));
    let typed = step.and_then(|step| {
        use ast::TriggerVariant37Whose::TurnOwner as Whose;
        let active = match *phase.whose {
            ast::TriggerVariant37Whose::PlayerRef(ref who)
                if matches!(
                    **who,
                    ast::PlayerRef::EnchantedPlayer(_) | ast::PlayerRef::ChosenPlayer(_)
                ) =>
            {
                crate::operands::event_player(who).ok_or_else(|| trigger_field(name, "whose"))?
            }
            // CR 303.4b: "the upkeep of enchanted creature's controller".
            ast::TriggerVariant37Whose::PlayerRef(ref who) if let Some(host) = host_of(who) => {
                attached_host(card, host)?;
                PlayerExpr::ControllerOf {
                    object: kir::Ref::AttachedTo,
                }
            }
            Whose(ast::TurnOwner::Your) => PlayerExpr::you(Context::Triggered),
            Whose(ast::TurnOwner::EachPlayer) => PlayerExpr::EachPlayer,
            Whose(ast::TurnOwner::EachOpponent) => PlayerExpr::opponents(Context::Triggered),
            _ => {
                return Err(unsupported(
                    "abilities.trigger.whose",
                    "unsupported turn relation",
                ));
            }
        };
        Ok(EventPattern::step(step, active))
    });
    tiers(trigger, None, typed, || Ok(None))
}

/// CR 701.26a-b: a permanent's tap status changes in either direction.
pub(super) fn tap_change(
    card: &Card<'_>,
    trigger: &ast::Trigger,
    change: &ast::TriggerVariant25,
) -> Result<EventPattern, Failure> {
    let act = match change.trigger == ast::TriggerVariant25Trigger::BecomesUntapped {
        true => EventAct::BecomesUntapped,
        false => EventAct::BecomesTapped,
    };
    let attached =
        matches!(Subject::of(&change.what), Some(Subject::Source)).then(|| act.of_source());
    tiers(trigger, attached, Err(unbound()), || {
        if !only(trigger, &["what"]) {
            return Ok(None);
        }
        Ok(Some(act.of(subject(card, &change.what)?).into()))
    })
}

/// CR 603.2, 701.37b, 709.5h, 717.2a, 726.1: what a trigger says something
/// or someone became. `None` for an event that marks nothing.
pub(super) fn mark_gained(
    card: &Card<'_>,
    trigger: &ast::Trigger,
) -> Option<Result<EventPattern, Failure>> {
    use ast::Trigger as T;
    use kir::{Happening, MarkIs, MarkName, SplitHalf};
    let name = trigger.tag();
    let gains = EventAct::GainsMark;
    let gained = |read: &[&str], event: Happening, mark, is| {
        if let Some(field) = trigger.first_unread_field(read) {
            return Err(trigger_field(name, field));
        }
        Ok(event.detail(Detail::Mark { name: mark, is }).into())
    };
    Some(match trigger {
        T::BecomesClassLevel(change) if crate::references::names_source(&change.what) => {
            gated::level(change.level).and_then(|level| {
                let is = MarkIs::Number {
                    cmp: kir::Cmp::Exactly,
                    number: level.into(),
                };
                let event = gains.of(Pred::source());
                gained(&["what", "level"], event, MarkName::Level, Some(is))
            })
        }
        T::BecomesStatus(change) if let Some(mark) = became(change.status) => {
            subject(card, &change.what).and_then(|object| {
                gained(&["what", "status"], gains.of(object), mark, None)
            })
        }
        // "When you unlock this door": this half, as the Room enters or later.
        T::UnlocksDoor(unlock) => match (card.door, crate::operands::event_player(&unlock.who)) {
            (Some(half), Some(who)) => gained(
                &["who", "door"],
                gains.of(Pred::source()).who(who),
                MarkName::Unlocked,
                Some(MarkIs::Half(half)),
            ),
            _ => Err(trigger_field(name, "who")),
        },
        // CR 709.5i: the door just unlocked was its last locked one.
        T::FullyUnlocks(unlock) => crate::operands::event_player(&unlock.who)
            .ok_or_else(|| trigger_field(name, "who"))
            .and_then(|who| {
                let mut room = Printed::event().describe(&unlock.what, Thing::Permanent)?;
                (room.0).extend(
                    [SplitHalf::Left, SplitHalf::Right].map(|half| Atom::Marked {
                        name: MarkName::Unlocked,
                        is: Some(MarkIs::Half(half)),
                    }),
                );
                let event = gains.of(room).who(who);
                gained(&["who", "what"], event, MarkName::Unlocked, None)
            }),
        T::Variant59(change) if change.trigger == ast::TriggerVariant59Trigger::BecomesMonarch => {
            match crate::operands::event_player(&change.who) {
                Some(who) => gained(&["who"], gains.by(who), MarkName::Monarch, None),
                None => Err(trigger_field(name, "who")),
            }
        }
        _ => return None,
    })
}

/// The mark a "becomes [status]" event gives.
pub(in crate::compose) fn became(status: ast::TriggerBecomesStatusStatus) -> Option<kir::MarkName> {
    use ast::TriggerBecomesStatusStatus as S;
    match status {
        S::Monstrous => Some(kir::MarkName::Monstrous),
        S::Saddled => Some(kir::MarkName::Saddled),
        S::Renowned => Some(kir::MarkName::Renowned),
        S::Crewed | S::Plotted => None,
    }
}

pub(super) fn turned_face_up_or_mutates(
    card: &Card<'_>,
    trigger: &ast::Trigger,
    change: &ast::TriggerVariant33,
) -> Result<EventPattern, Failure> {
    let act = match change.trigger {
        ast::TriggerVariant33Trigger::TurnedFaceUp => EventAct::TurnedFaceUp,
        // CR 702.140d: this creature is what a mutating spell merged with.
        ast::TriggerVariant33Trigger::Mutates => EventAct::Mutates,
    };
    let attached =
        matches!(Subject::of(&change.what), Some(Subject::Source)).then(|| act.of_source());
    tiers(trigger, attached, Err(unbound()), || {
        if act != EventAct::TurnedFaceUp || !only(trigger, &["what"]) {
            return Ok(None);
        }
        Ok(Some(act.of(subject(card, &change.what)?).into()))
    })
}

/// CR 701.27f: tested right after the permanent turned over, so the
/// face an ability names as its own is up whenever it can trigger.
pub(super) fn transforms(
    card: &Card<'_>,
    trigger: &ast::Trigger,
    change: &ast::TriggerTransforms,
) -> Result<EventPattern, Failure> {
    let name = trigger.tag();
    tiers(trigger, None, Err(unbound()), || {
        if !only(trigger, &["what", "into"]) {
            return Ok(None);
        }
        let mut object = subject(card, &change.what)?;
        match change.into.as_deref() {
            Some(ast::TriggerTransformsInto::Filter(into)) => object
                .0
                .extend(Printed::event().describe(&into.filter, Thing::Permanent)?.0),
            Some(ast::TriggerTransformsInto::Face(_)) if object != Pred::source() => {
                return Err(trigger_field(name, "into"));
            }
            _ => {}
        }
        Ok(Some(EventAct::Transforms.of(object).into()))
    })
}

/// CR 115.1: what targets something: whose spell or ability, which of the
/// two, and what the text asks of a spell.
pub(super) fn targeting(
    of: &ast::ObjectFilter,
) -> Result<Option<(PlayerExpr, kir::TargetingKind, Pred)>, Failure> {
    use ast::ObjectFilterCls::{Ability, Spell};
    use kir::TargetingKind;
    let mut of = of.clone();
    let by = match of.control.take() {
        None => PlayerExpr::EachPlayer,
        Some(ast::ObjectFilterControl::You) => PlayerExpr::you(Context::Triggered),
        Some(ast::ObjectFilterControl::Opponent) => PlayerExpr::opponents(Context::Triggered),
        _ => return Ok(None),
    };
    // A filter printing exactly one class.
    let class = |filter: &ast::ObjectFilter| {
        (present_fields(filter) == ["cls"])
            .then_some(filter.cls)
            .flatten()
    };
    let kind = match (class(&of), of.all_of.as_deref()) {
        (Some(Spell), _) => TargetingKind::Spell,
        (Some(Ability), _) => TargetingKind::Ability,
        (None, Some([either]))
            if present_fields(&of) == ["all_of"]
                && present_fields(either) == ["any_of"]
                && either.any_of.as_deref().is_some_and(|any| {
                    matches!(any, [a, b]
                        if class(a) == Some(Spell) && class(b) == Some(Ability))
                }) =>
        {
            TargetingKind::SpellOrAbility
        }
        _ if of.cls == Some(Spell) => {
            let spell = Printed::event().describe(&of, Thing::Spell)?;
            return Ok(Some((by, TargetingKind::Spell, spell)));
        }
        _ => return Ok(None),
    };
    Ok(Some((by, kind, Pred::default())))
}

/// CR 115.1: this object becomes the target of a spell, an ability or
/// either, optionally one a given player controls.
pub(super) fn becomes_target(
    card: &Card<'_>,
    trigger: &ast::Trigger,
    targeted: &ast::TriggerBecomesTarget,
) -> Result<EventPattern, Failure> {
    tiers(trigger, None, Err(unbound()), || {
        if !only(trigger, &["what", "of"]) {
            return Ok(None);
        }
        let Some((by, kind, spell)) = targeting(&targeted.of)? else {
            return Ok(None);
        };
        let event = EventAct::BecomesTarget.of(subject(card, &targeted.what)?);
        let cause = EventCause::Targeting { kind, spell };
        Ok(Some(event.who(by).because(cause).into()))
    })
}

/// CR 115.1: a player becomes the target of a spell or ability.
pub(super) fn player_becomes_target(
    trigger: &ast::Trigger,
    targeted: &ast::TriggerPlayerBecomesTarget,
) -> Result<EventPattern, Failure> {
    let name = trigger.tag();
    if let Some(field) = trigger.first_unread_field(&["who", "of"]) {
        return Err(trigger_field(name, field));
    }
    let player =
        crate::operands::event_player(&targeted.who).ok_or_else(|| trigger_field(name, "who"))?;
    let (by, kind, spell) = targeting(&targeted.of)?.ok_or_else(|| trigger_field(name, "of"))?;
    Ok((EventAct::BecomesTarget.by(by))
        .to_player(player)
        .because(EventCause::Targeting { kind, spell })
        .into())
}

/// CR 701.3a, d: `what` becomes attached to or unattached from `host`.
pub(super) fn attachment(
    card: &Card<'_>,
    trigger: &ast::Trigger,
    (what, host): (&ast::ObjectRef, &ast::ObjectRef),
    detached: bool,
) -> Result<EventPattern, Failure> {
    if let Some(field) = trigger.first_unread_field(&["what", "to", "from"]) {
        return Err(trigger_field(trigger.tag(), field));
    }
    let act = match detached {
        true => EventAct::Unattached,
        false => EventAct::Attached,
    };
    Ok((act.of(subject(card, what)?))
        .other(subject(card, host)?)
        .into())
}

/// CR 700.14.
pub(super) fn expends(
    trigger: &ast::Trigger,
    expends: &ast::TriggerExpends,
) -> Result<EventPattern, Failure> {
    let name = trigger.tag();
    if let Some(field) = trigger.first_unread_field(&["who", "amount"]) {
        return Err(trigger_field(name, field));
    }
    let who =
        crate::operands::event_player(&expends.who).ok_or_else(|| trigger_field(name, "who"))?;
    let count = u32::try_from(expends.amount).map_err(|_| trigger_field(name, "amount"))?;
    let much = kir::Much::Reaches { count };
    Ok(EventAct::Expends.by(who).much(much).into())
}

/// CR 602.2, 605.1a: a player activates an ability of a filtered
/// source. A source "on the battlefield", a permanent (CR 110.1) or
/// a typed source with no zone and no "card" or "source" (CR 109.2)
/// is matched there; otherwise every zone matches.
pub(super) fn activates(
    trigger: &ast::Trigger,
    activated: &ast::TriggerActivate,
) -> Result<EventPattern, Failure> {
    const READ: &[&str] = &[
        "cls",
        "ability_source",
        "mana_ability",
        "loyalty_ability",
        "ability_keyword",
    ];
    tiers(trigger, None, Err(unbound()), || {
        if let Some(field) = trigger.first_unread_field(&["who", "what"]) {
            return activate_reject(field);
        }
        let Some(player) = crate::operands::event_player(&activated.who) else {
            return activate_reject("who");
        };
        let what = &activated.what;
        if what.cls != Some(ast::ObjectFilterCls::Ability)
            || present_fields(what)
                .iter()
                .any(|field| !READ.contains(field))
        {
            return activate_reject("what");
        }
        // Closed: an exhaust ability can be a mana ability, which isn't seen.
        use mtg_contracts::KeywordAbility;
        let sort = match (what.loyalty_ability, what.ability_keyword.as_deref()) {
            (None, None) => None,
            (Some(true), None) => Some(kir::AbilitySort::Loyalty),
            (None, Some("boast")) => Some(kir::AbilitySort::Keyword(KeywordAbility::Boast)),
            (None, Some("power-up")) => Some(kir::AbilitySort::Keyword(KeywordAbility::PowerUp)),
            _ => return activate_reject("sort"),
        };
        // A mana ability is a mana activation (CR 605.1a), which this
        // event never sees, so the trigger must print "isn't a mana ability"
        // or name a sort that never is one (CR 606.2).
        if what.mana_ability != sort.is_none().then_some(false) {
            return activate_reject("mana_ability");
        }
        let event = kir::Happening {
            detail: sort.map(|sort| Detail::Ability { sort }),
            ..EventAct::Activates.by(player)
        };
        let mut source = match what.ability_source.as_deref() {
            None if sort.is_some() => {
                return Ok(Some(event.into()));
            }
            source => match source.and_then(one) {
                Some(source) => source.clone(),
                None => return activate_reject("source"),
            },
        };
        let permanent = names_permanent(&source);
        let from = match source.zone.take().as_deref() {
            None if permanent => Some(kir::HistoryZone::Battlefield),
            None => None,
            Some(ast::ZoneRef {
                zone: ast::Zone::Battlefield,
                position: None,
                depth: None,
                owner: None,
            }) => Some(kir::HistoryZone::Battlefield),
            Some(_) => return activate_reject("source_zone"),
        };
        let thing = match from {
            Some(_) => Thing::Permanent,
            None => Thing::Source,
        };
        let source = Printed::event().describe(&source, thing)?;
        Ok(Some(event.other(source).from(from).into()))
    })
}

fn activate_reject<T>(detail: &str) -> Result<T, Failure> {
    Err(unsupported(
        "compose.block",
        format!("trigger:activate:{detail}"),
    ))
}

/// CR 109.2: a source description names a permanent when it names one
/// ("permanent", "token") or a card type or subtype anywhere in its tree,
/// and no part of it says "card", "spell", "source" or "ability".
fn names_permanent(filter: &ast::ObjectFilter) -> bool {
    use ast::ObjectFilterCls::{Permanent, Token};
    fn nodes<'a>(filter: &'a ast::ObjectFilter, out: &mut Vec<&'a ast::ObjectFilter>) {
        out.push(filter);
        for child in filter.all_of.iter().chain(&filter.any_of).flatten() {
            nodes(child, out);
        }
    }
    let mut all = vec![];
    nodes(filter, &mut all);
    all.iter()
        .all(|f| matches!(f.cls, None | Some(Permanent | Token)))
        && all
            .iter()
            .any(|f| f.cls.is_some() || f.types.is_some() || f.subtypes.is_some())
}

/// CR 701.21a: a player's sacrifice of one object, matched on the
/// battlefield immediately before it moved (CR 603.10a).
pub(super) fn sacrifices(
    card: &Card<'_>,
    trigger: &ast::Trigger,
    sacrificed: &ast::TriggerSacrifices,
) -> Result<EventPattern, Failure> {
    tiers(trigger, None, Err(unbound()), || {
        if !only(trigger, &["who", "what"]) {
            return Ok(None);
        }
        let Some(player) = crate::operands::event_player(&sacrificed.who) else {
            return Ok(None);
        };
        let object = match sacrificed.what.as_ref() {
            ast::TriggerCastWhat::ObjectRef(what) => subject(card, what)?,
            ast::TriggerCastWhat::ObjectFilter(what) => {
                Printed::event().describe(&cast_object(what), Thing::Permanent)?
            }
        };
        Ok(Some(EventAct::Sacrifices.of(object).who(player).into()))
    })
}

pub(super) fn coin_flip(
    trigger: &ast::Trigger,
    flip: &ast::TriggerCoinFlip,
) -> Result<EventPattern, Failure> {
    let name = trigger.tag();
    let you = PlayerExpr::you(Context::Triggered);
    tiers(trigger, None, Err(unbound()), || {
        if let Some(field) = trigger.first_unread_field(&["who", "result"]) {
            return Err(trigger_field(name, field));
        }
        let to = match flip.result == ast::TriggerCoinFlipResult::Win {
            true => kir::Turned::Won,
            false => kir::Turned::Lost,
        };
        let who = match flip.who.as_ref() {
            ast::PlayerRef::You(_) => you,
            ast::PlayerRef::APlayer(_) => PlayerExpr::EachPlayer,
            _ => return Err(trigger_field(name, "who")),
        };
        let event = EventAct::FlipsCoin.by(who);
        Ok(Some(event.detail(Detail::Turned { to }).into()))
    })
}

pub(super) fn keyword_action_object(
    card: &Card<'_>,
    trigger: &ast::Trigger,
    done: &ast::TriggerVariant34,
) -> Result<EventPattern, Failure> {
    tiers(trigger, None, Err(unbound()), || {
        if !only(trigger, &["what"]) {
            return Ok(None);
        }
        let act = match done.trigger {
            ast::TriggerVariant34Trigger::Explores => EventAct::Explores,
            ast::TriggerVariant34Trigger::Connives => EventAct::Connives,
            _ => return Ok(None),
        };
        Ok(Some(act.of(subject(card, &done.what)?).into()))
    })
}

/// CR 702.110b: the sacrifice an exploiting creature's controller makes.
pub(super) fn exploits(
    card: &Card<'_>,
    trigger: &ast::Trigger,
    exploit: &ast::TriggerExploits,
) -> Result<EventPattern, Failure> {
    tiers(trigger, None, Err(unbound()), || {
        if !only(trigger, &["what", "exploited"]) {
            return Ok(None);
        }
        let event = EventAct::Sacrifices.of(subject(card, &exploit.exploited)?);
        let cause = EventCause::During {
            act: EventAct::Exploits,
            by: subject(card, &exploit.what)?,
        };
        Ok(Some(
            (event.who(PlayerExpr::EachPlayer).because(cause)).into(),
        ))
    })
}

/// CR 701.43a, c: only its controller exerts a permanent.
pub(super) fn exerts(
    card: &Card<'_>,
    trigger: &ast::Trigger,
    exert: &ast::TriggerExerts,
) -> Result<EventPattern, Failure> {
    let name = trigger.tag();
    tiers(trigger, None, Err(unbound()), || {
        if !only(trigger, &["who", "what"]) {
            return Ok(None);
        }
        if !matches!(&*exert.who, ast::PlayerRef::You(_)) {
            return Err(trigger_field(name, "who"));
        }
        let mut exerted = subject(card, &exert.what)?;
        exerted.0.push(Atom::ControlledBy {
            player: PlayerExpr::you(Context::Triggered),
        });
        Ok(Some(EventAct::Exerts.of(exerted).into()))
    })
}

/// The action "[player] scries" and the like name.
pub(super) fn player_action(
    trigger: &ast::Trigger,
) -> Option<(EventAct, &ast::PlayerRef)> {
    use ast::{Trigger as T, TriggerVariant50Trigger as Looks, TriggerVariant59Trigger as Does};
    Some(match trigger {
        T::Variant50(t) => {
            let action = match t.trigger {
                Looks::Scries => EventAct::Scries,
                Looks::Surveils => EventAct::Surveils,
            };
            (action, &t.who)
        }
        T::Variant59(t) => {
            let action = match t.trigger {
                Does::RingTempts => EventAct::Tempts,
                Does::Proliferates => EventAct::Proliferates,
                Does::SearchesLibrary => EventAct::Searches,
                Does::ShufflesLibrary => EventAct::Shuffles,
                Does::CompletesDungeon => EventAct::CompletesDungeon,
                Does::Investigates
                | Does::LosesGame
                | Does::BecomesMonarch
                | Does::CollectsEvidence
                | Does::Forages => return None,
            };
            (action, &t.who)
        }
        T::CommitsCrime(t) => (EventAct::CommitsCrime, &t.who),
        T::Clashes(t) if t.won.is_some() => (EventAct::WinsClash, &t.who),
        _ => return None,
    })
}

/// CR 603.2: "[player] scries", "[player] commits a crime".
pub(super) fn acts(
    trigger: &ast::Trigger,
    action: EventAct,
    who: &ast::PlayerRef,
) -> Result<EventPattern, Failure> {
    let name = trigger.tag();
    let read: &[&str] = match action {
        EventAct::WinsClash => &["who", "won"],
        _ => &["who"],
    };
    if let Some(field) = trigger.first_unread_field(read) {
        return Err(trigger_field(name, field));
    }
    let player = crate::operands::event_player(who).ok_or_else(|| trigger_field(name, "who"))?;
    // CR 701.54a: each player's own Ring tempts them.
    if action == EventAct::Tempts && !player.is_you() {
        return Err(trigger_field(name, "who"));
    }
    Ok(action.by(player).into())
}

/// CR 106.12a, 607.2d: "mana of the chosen color", the one the source keeps.
fn chosen_mana() -> Option<kir::ProducedType> {
    crate::operands::chosen_color(true).map(|of| kir::ProducedType::Chosen { of })
}
