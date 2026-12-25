//! Action, phase, status, counter, target, activation, and sacrifice trigger patterns.

use crate::operands::{Printed, Thing};
use mtg_contracts::kir;

use super::{host_of, only, subject, tiers, unbound};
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
    Ok(EventPattern::BecomesTapped {
        object: subject(card, &t.what)?,
        activator: None,
        produced: None,
        any_ability: false,
        untapped: false,
        payment: Some(mtg_contracts::kir::TapPayment { keyword, source }),
    })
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
    Ok(EventPattern::BecomesTapped {
        object,
        activator: Some(activator),
        produced,
        any_ability: false,
        payment: None,
        untapped: false,
    })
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
    Ok(EventPattern::BecomesTapped {
        object: Printed::event().describe(source, Thing::Permanent)?,
        activator: Some(crate::operands::event_player(&added.who).ok_or_else(|| fail("who"))?),
        produced: Some(chosen_mana().ok_or_else(|| fail("quantity"))?),
        any_ability: true,
        payment: None,
        untapped: false,
    })
}

pub(super) fn counter_change(
    card: &Card<'_>,
    trigger: &ast::Trigger,
    change: &ast::TriggerCounterChange,
) -> Result<EventPattern, Failure> {
    let name = trigger.tag();
    let you = PlayerExpr::you(Context::Triggered);
    tiers(trigger, None, Err(unbound()), || {
        use ast::{CounterChangeMatch, CounterChangeRecipient, CounterChangeSingleRecipient};
        use ast::{
            ObjectFilterCounterConstraintsItemCounter as PrintedCounter,
            TriggerCounterChangeDirection as Direction,
        };
        let shape = (change.direction, change.r#match.as_ref());
        let per_counter = matches!(shape, (Direction::Put, CounterChangeMatch::Each(_)));
        let placement = per_counter
            || matches!(
                shape,
                (Direction::Put, CounterChangeMatch::OneOrMore(m))
                    if m.recipients == ast::CounterChangeMatchOneOrMoreRecipients::Each
            );
        if per_counter && change.by.is_some() {
            return Err(trigger_field(name, "by"));
        }
        if !only(trigger, &["direction", "counter", "on", "match", "by"])
            || change.by.is_some() && !placement
        {
            return Ok(None);
        }
        let crossing = match shape {
            _ if placement => None,
            (Direction::Put, CounterChangeMatch::CrossesUpward(m)) => Some((
                u32::try_from(m.threshold)
                    .ok()
                    .filter(|&threshold| threshold > 0)
                    .ok_or_else(|| trigger_field(name, "match.threshold"))?,
                true,
            )),
            (Direction::Remove, CounterChangeMatch::LastRemoved(_)) => Some((1, false)),
            _ => return Err(trigger_field(name, "match")),
        };
        let CounterChangeRecipient::CounterChangeSingleRecipient(recipient) = &*change.on else {
            return Err(trigger_field(name, "on"));
        };
        let CounterChangeSingleRecipient::Object(object) = &**recipient else {
            return Err(trigger_field(name, "on"));
        };
        let counter = match &*change.counter {
            PrintedCounter::CounterSpec(counter) => Some(
                crate::operands::object_counter_kind(&counter.r#type)
                    .map_err(|_| trigger_field(name, "counter"))?,
            ),
            PrintedCounter::Any if placement && !per_counter => None,
            _ => return Err(trigger_field(name, "counter")),
        };
        let object = subject(card, &object.what)?;
        if let Some((threshold, increasing)) = crossing {
            return Ok(Some(EventPattern::CounterThreshold {
                object,
                counter: counter.ok_or_else(|| trigger_field(name, "counter"))?,
                threshold,
                increasing,
            }));
        }
        let placer = match change.by.as_deref() {
            None => None,
            Some(ast::PlayerRef::You(_)) => Some(you),
            Some(ast::PlayerRef::AnOpponent(_)) => Some(PlayerExpr::opponents(Context::Triggered)),
            _ => return Err(trigger_field(name, "by")),
        };
        Ok(Some(EventPattern::CountersPlaced {
            object,
            counter,
            placer,
            per_counter,
        }))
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
        Ok(EventPattern::StepBegins { step, active })
    });
    tiers(trigger, None, typed, || Ok(None))
}

/// CR 701.26a-b: a permanent's tap status changes in either direction.
pub(super) fn tap_change(
    card: &Card<'_>,
    trigger: &ast::Trigger,
    change: &ast::TriggerVariant25,
) -> Result<EventPattern, Failure> {
    let untapped = change.trigger == ast::TriggerVariant25Trigger::BecomesUntapped;
    let attached = match Subject::of(&change.what) {
        Some(Subject::Source) => Some(EventPattern::BecomesTapped {
            object: Pred::source(),
            activator: None,
            produced: None,
            any_ability: false,
            payment: None,
            untapped,
        }),
        _ => None,
    };
    tiers(trigger, attached, Err(unbound()), || {
        if !only(trigger, &["what"]) {
            return Ok(None);
        }
        Ok(Some(EventPattern::BecomesTapped {
            object: subject(card, &change.what)?,
            activator: None,
            produced: None,
            any_ability: false,
            payment: None,
            untapped,
        }))
    })
}

/// CR 603.2, 701.37b, 709.5h, 717.2a, 726.1: what a trigger says something
/// or someone became. `None` for an event that marks nothing.
pub(super) fn mark_gained(
    card: &Card<'_>,
    trigger: &ast::Trigger,
) -> Option<Result<EventPattern, Failure>> {
    use ast::Trigger as T;
    use kir::{ActionSubject, MarkIs, MarkName, SplitHalf};
    let name = trigger.tag();
    let gained = |read: &[&str], subject: ActionSubject, mark, is, by| {
        if let Some(field) = trigger.first_unread_field(read) {
            return Err(trigger_field(name, field));
        }
        Ok(EventPattern::MarkGained {
            subject,
            name: mark,
            is,
            by,
        })
    };
    let source = || ActionSubject::Object(Pred::source());
    Some(match trigger {
        T::BecomesClassLevel(change) if crate::references::names_source(&change.what) => {
            gated::level(change.level).and_then(|level| {
                let is = MarkIs::Number {
                    cmp: kir::Cmp::Exactly,
                    number: level.into(),
                };
                gained(
                    &["what", "level"],
                    source(),
                    MarkName::Level,
                    Some(is),
                    None,
                )
            })
        }
        T::BecomesStatus(change) if let Some(mark) = became(change.status) => {
            subject(card, &change.what).and_then(|object| {
                let what = ActionSubject::Object(object);
                gained(&["what", "status"], what, mark, None, None)
            })
        }
        // "When you unlock this door": this half, as the Room enters or later.
        T::UnlocksDoor(unlock) => match (card.door, crate::operands::event_player(&unlock.who)) {
            (Some(half), Some(who)) => gained(
                &["who", "door"],
                source(),
                MarkName::Unlocked,
                Some(MarkIs::Half(half)),
                Some(who),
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
                let room = ActionSubject::Object(room);
                gained(&["who", "what"], room, MarkName::Unlocked, None, Some(who))
            }),
        T::Variant59(change) if change.trigger == ast::TriggerVariant59Trigger::BecomesMonarch => {
            match crate::operands::event_player(&change.who) {
                Some(who) => {
                    let who = ActionSubject::Player(who);
                    gained(&["who"], who, MarkName::Monarch, None, None)
                }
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
    let status = match change.trigger {
        ast::TriggerVariant33Trigger::TurnedFaceUp => kir::ObjectStatus::FaceUp,
        // CR 702.140d: this creature is what a mutating spell merged with.
        ast::TriggerVariant33Trigger::Mutates => kir::ObjectStatus::Mutated,
    };
    let attached = match Subject::of(&change.what) {
        Some(Subject::Source) => Some(EventPattern::BecomesStatus {
            object: Pred::source(),
            status,
        }),
        _ => None,
    };
    tiers(trigger, attached, Err(unbound()), || {
        if status != kir::ObjectStatus::FaceUp || !only(trigger, &["what"]) {
            return Ok(None);
        }
        Ok(Some(EventPattern::BecomesStatus {
            object: subject(card, &change.what)?,
            status,
        }))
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
        Ok(Some(EventPattern::BecomesStatus {
            object,
            status: kir::ObjectStatus::Transformed,
        }))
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
        Ok(Some(EventPattern::BecomesTarget {
            player: None,
            object: subject(card, &targeted.what)?,
            by,
            kind,
            spell,
        }))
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
    Ok(EventPattern::BecomesTarget {
        player: Some(player),
        object: Pred::default(),
        by,
        kind,
        spell,
    })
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
    Ok(EventPattern::AttachmentChanges {
        attachment: subject(card, what)?,
        host: subject(card, host)?,
        detached,
    })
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
    Ok(EventPattern::Expends {
        player: crate::operands::event_player(&expends.who)
            .ok_or_else(|| trigger_field(name, "who"))?,
        amount: u32::try_from(expends.amount).map_err(|_| trigger_field(name, "amount"))?,
    })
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
        let mut source = match what.ability_source.as_deref() {
            None if sort.is_some() => {
                return Ok(Some(EventPattern::Activates {
                    player,
                    source: Pred::default(),
                    from: None,
                    sort,
                }));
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
        Ok(Some(EventPattern::Activates {
            player,
            source: Printed::event().describe(
                &source,
                match from {
                    Some(_) => Thing::Permanent,
                    None => Thing::Source,
                },
            )?,
            from,
            sort,
        }))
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
        Ok(Some(EventPattern::Sacrifices {
            player,
            object,
            during: None,
        }))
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
        let won = flip.result == ast::TriggerCoinFlipResult::Win;
        Ok(Some(match flip.who.as_ref() {
            ast::PlayerRef::You(_) => EventPattern::CoinFlip { player: you, won },
            ast::PlayerRef::APlayer(_) => EventPattern::CoinFlip {
                player: PlayerExpr::EachPlayer,
                won,
            },
            _ => return Err(trigger_field(name, "who")),
        }))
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
        let action = match done.trigger {
            ast::TriggerVariant34Trigger::Explores => kir::KeywordAction::Explore,
            ast::TriggerVariant34Trigger::Connives => kir::KeywordAction::Connive,
            _ => return Ok(None),
        };
        Ok(Some(EventPattern::KeywordAction {
            subject: kir::ActionSubject::Object(subject(card, &done.what)?),
            action,
        }))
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
        Ok(Some(EventPattern::Sacrifices {
            player: PlayerExpr::EachPlayer,
            object: subject(card, &exploit.exploited)?,
            during: Some(Box::new(kir::ActionBy {
                action: kir::KeywordAction::Exploit,
                by: subject(card, &exploit.what)?,
            })),
        }))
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
        Ok(Some(EventPattern::KeywordAction {
            subject: kir::ActionSubject::Object(exerted),
            action: kir::KeywordAction::Exert,
        }))
    })
}

/// The action "[player] scries" and the like name.
pub(super) fn player_action(
    trigger: &ast::Trigger,
) -> Option<(kir::KeywordAction, &ast::PlayerRef)> {
    use ast::{Trigger as T, TriggerVariant50Trigger as Looks, TriggerVariant59Trigger as Does};
    use kir::KeywordAction as Action;
    Some(match trigger {
        T::Variant50(t) => {
            let action = match t.trigger {
                Looks::Scries => Action::Scry,
                Looks::Surveils => Action::Surveil,
            };
            (action, &t.who)
        }
        T::Variant59(t) => {
            let action = match t.trigger {
                Does::RingTempts => Action::Tempt,
                Does::Proliferates => Action::Proliferate,
                Does::SearchesLibrary => Action::Search,
                Does::ShufflesLibrary => Action::Shuffle,
                Does::Investigates
                | Does::CompletesDungeon
                | Does::LosesGame
                | Does::BecomesMonarch
                | Does::CollectsEvidence
                | Does::Forages => return None,
            };
            (action, &t.who)
        }
        T::CommitsCrime(t) => (Action::CommitCrime, &t.who),
        T::Clashes(t) if t.won.is_some() => (Action::WinClash, &t.who),
        _ => return None,
    })
}

/// CR 603.2: "[player] scries", "[player] commits a crime".
pub(super) fn acts(
    trigger: &ast::Trigger,
    action: kir::KeywordAction,
    who: &ast::PlayerRef,
) -> Result<EventPattern, Failure> {
    let name = trigger.tag();
    let read: &[&str] = match action {
        kir::KeywordAction::WinClash => &["who", "won"],
        _ => &["who"],
    };
    if let Some(field) = trigger.first_unread_field(read) {
        return Err(trigger_field(name, field));
    }
    let player = crate::operands::event_player(who).ok_or_else(|| trigger_field(name, "who"))?;
    // CR 701.54a: each player's own Ring tempts them.
    if action == kir::KeywordAction::Tempt && !player.is_you() {
        return Err(trigger_field(name, "who"));
    }
    Ok(EventPattern::KeywordAction {
        subject: kir::ActionSubject::Player(player),
        action,
    })
}

/// CR 106.12a, 607.2d: "mana of the chosen color", the one the source keeps.
fn chosen_mana() -> Option<kir::ProducedType> {
    crate::operands::chosen_color(true).map(|of| kir::ProducedType::Chosen { of })
}
