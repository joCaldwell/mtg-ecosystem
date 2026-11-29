//! The printed trigger dispatch: one typed [`pattern`] for a triggered
//! ability's event and one [`intervening`] for its intervening "if" clause
//! (CR 603.2, 603.4). Composition decodes the trigger once ([`decode`]),
//! and lowers its effects once against the event these choose; the event
//! never depends on the effects.
//!
//! Each trigger form is tried against three tiers of rows, in order, and
//! the first that holds it wins:
//!
//! 1. **Attached and self rows**, for a trigger whose every printed field a
//!    typed row reads ([`typed_fields`]): the creature an Equipment or Aura
//!    is attached to attacks, dies or deals combat damage (CR 301.5, 303.4);
//!    this permanent, by a noun naming its own card type, enters, becomes
//!    tapped (CR 701.26a) or is turned face up (CR 702.37e, 708.8); a land
//!    you control enters (CR 603.2).
//! 2. **Typed operand rows**, for the same triggers: combat damage to any
//!    recipient and noncombat damage to an opponent (CR 120.3); attacks and
//!    attacks unblocked (CR 508.3a, 509.3c); casts (CR 601.2i), optionally
//!    of a spell that targets this permanent or one filtered permanent (CR
//!    115.1); draws (CR 121.2); the beginning of a step or main phase (CR
//!    500.1, 505.1a); the entry of this permanent or another creature (CR
//!    603.6a); the death of this creature, an opponent's creature or a
//!    filtered creature you control, and the disjoint unions of those (CR
//!    700.4).
//! 3. **Object and player rows**: the enters, dies, put-into-a-graveyard-
//!    from-the-battlefield, attacks, leaves, blocks, becomes-blocked and
//!    is-dealt-damage events of this permanent or one filtered object, and
//!    their alternatives (CR 603.2c, 603.6c, 509.3a); blocking pairs (CR
//!    509.3b, 509.3d); becoming a target (CR 115.1); gaining life (CR
//!    119.9); sacrificing (CR 701.21a); discarding and cycling (CR 701.9a,
//!    702.29a, 702.29d).
//!
//! A tier-two rejection stands unless tier three holds the trigger; a
//! trigger outside the typed forms rejects at its first unread field when
//! tier three does not hold it. Tier-three rejections are final.
//!
//! CR 603.6a: an entering object is matched on the resulting battlefield.
//! CR 700.4, 603.10a: "dies" and "is put into a graveyard from the
//! battlefield" are one event, matched on the prior battlefield.
//! CR 508.3a: an attacking creature is matched as it is declared.
//! CR 201.5: "this" and the card's name are the source; "other" excludes it.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;

/// The typed trigger `raw` prints, holding no explicit null.
pub(super) fn decode(raw: &serde_json::Value) -> Result<ast::Trigger, Failure> {
    let trigger = serde_json::from_value::<ast::Trigger>(raw.clone())
        .map_err(|error| unsupported("compose.block", error.to_string()))?;
    match crate::operands::null_field(raw, "trigger") {
        Some(field) => Err(trigger_field(&trigger.name(), &field)),
        None => Ok(trigger),
    }
}

/// CR 603.2: the trigger forms the typed rows read, and the fields each
/// reads. A trigger outside them, or printing a field its form does not
/// read (a controller, occurrence, phase or cause qualifier), takes no
/// typed row and rejects at that field unless an object or player row
/// holds it, so no row ever drops a printed qualifier.
///
/// | Trigger | Fields read |
/// | --- | --- |
/// | `deals-damage` | `what`, `combat`, `to` (required), `grouping` |
/// | `attacks`, `attacks-and-isnt-blocked` | `what` |
/// | `cast` | `who`, `what`, `notFrom` |
/// | `draws` | `who` |
/// | `phase` (no `firstEachTurn`) | `phase`, `whose` |
/// | `put-into-graveyard` | `what`, `from` (a zone name), `to` |
/// | `enters`, `dies`, `becomes-tapped`, `turned-face-up` | `what` |
/// | `any-of` | `events` (each read by its own form) |
pub(super) fn typed_fields(trigger: &ast::Trigger) -> Result<(), Failure> {
    use ast::Trigger as T;
    let name = trigger.name();
    let reads = |read: &[&str]| match trigger.unread(read) {
        Some(field) => Err(trigger_field(&name, &field)),
        None => Ok(()),
    };
    let object = |what: &ast::ObjectRef| narrow_trigger::<TriggerObject>(what, &name, "what");
    match trigger {
        T::DealsDamage(damage) => {
            reads(&["what", "combat", "to", "grouping"])?;
            damage
                .to
                .as_ref()
                .ok_or_else(|| trigger_field(&name, "to"))?;
            narrow_trigger::<SourceDamageObject>(&damage.what, &name, "what")?;
        }
        T::Attacks(attack) => {
            reads(&["what"])?;
            narrow_trigger::<SourceAttacker>(&attack.what, &name, "what")?;
        }
        T::AttacksAndIsntBlocked(attack) => {
            reads(&["what"])?;
            narrow_trigger::<SourceAttacker>(&attack.what, &name, "what")?;
        }
        T::Cast(cast) => {
            reads(&["who", "what", "notFrom"])?;
            cast_operands(cast)?;
        }
        T::Draws(draw) => {
            reads(&["who"])?;
            narrow_trigger::<PlayerSelector>(&draw.who, &name, "who")?;
        }
        T::Variant37(_) => reads(&["phase", "whose"])?,
        T::PutIntoGraveyard(put) => {
            reads(&["what", "from", "to"])?;
            if !archived(&put.from).is_string() {
                return Err(trigger_field(&name, "from"));
            }
            object(&put.what)?;
        }
        T::Enters(enters) => {
            reads(&["what"])?;
            object(&enters.what)?;
        }
        T::Dies(dies) => {
            reads(&["what"])?;
            object(&dies.what)?;
        }
        T::Variant25(tapped) if tapped.trigger == ast::TriggerVariant25Trigger::BecomesTapped => {
            reads(&["what"])?;
            object(&tapped.what)?;
        }
        T::Variant33(face_up) if face_up.trigger == ast::TriggerVariant33Trigger::TurnedFaceUp => {
            reads(&["what"])?;
            object(&face_up.what)?;
        }
        T::AnyOf(_) => reads(&["events"])?,
        _ => return Err(trigger_field(&name, "unlowered")),
    }
    Ok(())
}

/// The kind of an object event an alternative names (CR 603.2).
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Enters,
    Dies,
    Attacks,
    Leaves,
    LeavesWithoutDying,
    Blocks,
}

impl Kind {
    fn event(self, object: Pred) -> EventPattern {
        match self {
            Self::Enters => EventPattern::Enters { object },
            Self::Dies => EventPattern::Dies { object },
            Self::Attacks => EventPattern::Attacks { attacker: object },
            Self::Leaves => EventPattern::LeavesBattlefield {
                object,
                without_dying: false,
            },
            Self::LeavesWithoutDying => EventPattern::LeavesBattlefield {
                object,
                without_dying: true,
            },
            Self::Blocks => EventPattern::Blocks { blocker: object },
        }
    }
}

/// The one event a printed trigger names (CR 603.2), by the tiers in the
/// module documentation. `trigger` holds no explicit null ([`decode`]).
pub(super) fn pattern(card: &Card<'_>, trigger: &ast::Trigger) -> Result<EventPattern, Failure> {
    use ast::Trigger as T;
    use kir::AttachmentKind::{Enchanted, Equipped};
    // CR 714.2b: a Saga's final chapter is not an event these rows read.
    if let T::FinalChapterAbility(_) = trigger {
        return Err(unsupported(
            "compose.block",
            "trigger:final-chapter-ability",
        ));
    }
    // CR 115.1, 601.2c: "a spell that targets this [permanent]" or "a spell
    // that targets a [filtered permanent]" is the cast event without the
    // target clause, which then names the source or reads some permanent
    // the spell targets as it became cast.
    if let T::Cast(cast) = trigger {
        let mut what = archived(&cast.what);
        if let Some(targets) = what.get("targets").cloned() {
            let source = targets == serde_json::json!({"ref": "self"})
                || targets["ref"] == "this"
                    && targets.as_object().map(serde_json::Map::len) == Some(2)
                    && targets["noun"]
                        .as_str()
                        .is_some_and(|noun| card.is_self(noun));
            let filtered = targets["ref"] == "filter"
                && targets.as_object().map(serde_json::Map::len) == Some(3)
                && targets["count"] == serde_json::json!({"amount": "fixed", "value": 1});
            if source || filtered {
                let target = if filtered {
                    Some(lower_event_filter(&typed(
                        &targets["filter"],
                        "trigger.what",
                    )?)?)
                } else {
                    None
                };
                if let Some(fields) = what.as_object_mut() {
                    fields.remove("targets");
                }
                let mut stripped = (**cast).clone();
                stripped.what = typed(&what, "trigger.what")?;
                let mut event = pattern(card, &T::Cast(Box::new(stripped)))?;
                let EventPattern::Cast {
                    targets_source,
                    target: slot,
                    ..
                } = &mut event
                else {
                    return Err(unsupported("compose.block", "trigger:targets:event"));
                };
                match target {
                    Some(target) => *slot = target,
                    None => *targets_source = true,
                }
                return Ok(event);
            }
        }
    }
    let name = trigger.name();
    let held = typed_fields(trigger).is_ok();
    let only = |event: &ast::Trigger, read: &[&str]| event.unread(read).is_none();
    let unbound = || {
        unsupported(
            "abilities.trigger",
            "unsupported complete event/source/other/alternative trigger binding",
        )
    };
    let object = |what: &ast::ObjectRef| narrow_trigger::<TriggerObject>(what, &name, "what").ok();
    let you = || PlayerExpr::you(Context::Triggered);
    // The three tiers, in order.
    let tiers = |attached: Option<EventPattern>,
                 typed: Result<EventPattern, Failure>,
                 general: &dyn Fn() -> Result<Option<EventPattern>, Failure>|
     -> Result<EventPattern, Failure> {
        if held && let Some(event) = attached {
            return Ok(event);
        }
        let typed = typed_fields(trigger).and(typed);
        if typed.is_ok() {
            return typed;
        }
        general()?.map_or(typed, Ok)
    };
    let none = || Ok(None);
    // CR 603.2c, 603.6c, 509.3a: one alternative of an any-of event, read
    // as the object event the alternatives share.
    let alternative = |event: &ast::Trigger| -> Result<Option<(Kind, Pred)>, Failure> {
        let (kind, what) = match event {
            T::Enters(enters) if only(event, &["what"]) => (Kind::Enters, &enters.what),
            T::Dies(died) if only(event, &["what"]) => (Kind::Dies, &died.what),
            T::Attacks(attack) if only(event, &["what"]) => (Kind::Attacks, &attack.what),
            // CR 702.134c observes a mentor ability resolving.
            T::Recipient(recipient)
                if recipient.trigger == ast::TriggerRecipientTrigger::Mentors =>
            {
                return Err(unsupported("trigger", "trigger:mentors"));
            }
            T::Leaves(leaves) if leaves.without_dying.is_some() => {
                if !only(event, &["what", "withoutDying"]) {
                    return Ok(None);
                }
                (Kind::LeavesWithoutDying, &leaves.what)
            }
            T::Leaves(leaves) if only(event, &["what"]) => (Kind::Leaves, &leaves.what),
            T::Blocks(blocks) if only(event, &["what"]) => (Kind::Blocks, &blocks.what),
            T::PutIntoGraveyard(put) if only(event, &["what", "from", "to"]) => {
                if archived(&put.from) != serde_json::json!("battlefield")
                    || archived(&put.to) != serde_json::json!({"zone":"graveyard","owner":"any"})
                {
                    return Ok(None);
                }
                (Kind::Dies, &put.what)
            }
            _ => return Ok(None),
        };
        Ok(Some((kind, subject(card, what)?)))
    };
    let single = |event: &ast::Trigger| -> Result<Option<EventPattern>, Failure> {
        Ok(alternative(event)?.map(|(kind, object)| kind.event(object)))
    };
    // CR 509.3b, 509.3d: a block of, or becoming blocked by, one filtered
    // creature.
    let blocking = |event: &ast::Trigger| -> Result<Option<EventPattern>, Failure> {
        match event {
            T::Blocks(blocks) if only(event, &["what", "blocking"]) => match &blocks.blocking {
                Some(other) => blocking_pair(card, true, &blocks.what, other),
                None => Ok(None),
            },
            T::BecomesBlocked(blocked) if only(event, &["what", "by"]) => match &blocked.by {
                Some(other) => blocking_pair(card, false, &blocked.what, other),
                None => Ok(None),
            },
            _ => Ok(None),
        }
    };
    // The object a typed `dies` alternative names, when the typed rows
    // read every field it prints.
    let death = |event: &ast::Trigger| match event {
        T::Dies(died) if typed_fields(event).is_ok() => object(&died.what),
        _ => None,
    };
    match trigger {
        T::DealsDamage(damage) => {
            let to = damage.to.as_deref().map(archived);
            let combat_any = damage.combat == Some(true)
                && damage.grouping.is_none()
                && to == Some(serde_json::json!("any"));
            let what = narrow_trigger::<SourceDamageObject>(&damage.what, &name, "what");
            let attached = match &what {
                Ok(SourceDamageObject::Equipped { noun }) if combat_any => {
                    attached_event(card, Equipped, noun, Host::CombatDamageToPlayer)
                }
                Ok(SourceDamageObject::Enchanted { noun }) if combat_any => {
                    attached_event(card, Enchanted, noun, Host::CombatDamageToPlayer)
                }
                _ => None,
            };
            let typed = if combat_any {
                what.and_then(|what| {
                    Ok(EventPattern::DealsDamage {
                        source: lower_damage_subject(&what)?,
                        combat: true,
                        recipient: PlayerExpr::EachPlayer,
                    })
                })
            } else if damage.combat.is_none()
                && damage.grouping.is_none()
                && to == Some(serde_json::json!({"player":"an-opponent"}))
            {
                what.and_then(|what| {
                    Ok(EventPattern::DealsDamage {
                        source: lower_damage_subject(&what)?,
                        combat: false,
                        recipient: PlayerExpr::EachOpponent,
                    })
                })
            } else {
                Err(unbound())
            };
            tiers(attached, typed, &|| {
                // CR 120.3: one filtered object deals combat damage.
                if !(only(trigger, &["what", "combat", "to"])
                    && damage.combat == Some(true)
                    && to == Some(serde_json::json!("any"))
                    && matches!(&*damage.what, ast::ObjectRef::Filter(_)))
                {
                    return Ok(None);
                }
                Ok(Some(EventPattern::DealsDamage {
                    source: subject(card, &damage.what)?,
                    combat: true,
                    recipient: PlayerExpr::EachPlayer,
                }))
            })
        }
        T::Attacks(attack) => {
            let what = narrow_trigger::<SourceAttacker>(&attack.what, &name, "what");
            let attached = match &what {
                Ok(SourceAttacker::Equipped { noun }) => {
                    attached_event(card, Equipped, noun, Host::Attacks)
                }
                Ok(SourceAttacker::Enchanted { noun }) => {
                    attached_event(card, Enchanted, noun, Host::Attacks)
                }
                _ => None,
            };
            let typed = what.and_then(|what| {
                Ok(EventPattern::Attacks {
                    attacker: lower_attack_subject(&what)?,
                })
            });
            tiers(attached, typed, &|| single(trigger))
        }
        T::AttacksAndIsntBlocked(attack) => {
            let typed =
                narrow_trigger::<SourceAttacker>(&attack.what, &name, "what").and_then(|what| {
                    Ok(EventPattern::AttacksUnblocked {
                        attacker: lower_attack_subject(&what)?,
                    })
                });
            tiers(None, typed, &none)
        }
        T::Cast(cast) => tiers(None, cast_trigger(cast), &none),
        T::Draws(draw) => {
            let typed = narrow_trigger::<PlayerSelector>(&draw.who, &name, "who").and_then(|who| {
                let player = match (who.player.as_str(), &who.selection_id, &who.of) {
                    ("you", None, None) => you(),
                    ("an-opponent", None, None) => PlayerExpr::EachOpponent,
                    ("a-player", None, None) => PlayerExpr::EachPlayer,
                    _ => return Err(unsupported("trigger.who", "unsupported drawing player")),
                };
                Ok(EventPattern::Draws { player, nth: None })
            });
            tiers(None, typed, &none)
        }
        T::Variant37(phase) => {
            let step = match archived(&phase.phase).as_str() {
                Some("upkeep") => Ok(BeginningStep::Upkeep),
                Some("draw-step") => Ok(BeginningStep::Draw),
                Some("end-step") => Ok(BeginningStep::End),
                // CR 507.1, 511.1: the beginning and end of combat steps.
                Some("combat") => Ok(BeginningStep::BeginningOfCombat),
                Some("end-of-combat") => Ok(BeginningStep::EndOfCombat),
                // CR 505.1a: the main phase before combat, and the one after
                // the turn's only combat phase.
                Some("precombat-main") => Ok(BeginningStep::PrecombatMain),
                Some("postcombat-main" | "second-main") => Ok(BeginningStep::PostcombatMain),
                _ => Err(unsupported(
                    "abilities.trigger.phase",
                    "unsupported beginning step",
                )),
            };
            let typed = step.and_then(|step| {
                let active = match archived(&phase.whose).as_str() {
                    Some("your") => you(),
                    Some("each-player") => PlayerExpr::EachPlayer,
                    Some("each-opponent") => PlayerExpr::EachOpponent,
                    _ => {
                        return Err(unsupported(
                            "abilities.trigger.whose",
                            "unsupported turn relation",
                        ));
                    }
                };
                Ok(EventPattern::StepBegins { step, active })
            });
            tiers(None, typed, &none)
        }
        T::PutIntoGraveyard(_) => tiers(None, Err(unbound()), &|| single(trigger)),
        T::Enters(enters) => {
            let what = object(&enters.what);
            let attached = match &what {
                Some(TriggerObject::This { noun })
                    if card.is_self(noun)
                    // The typed rows own these two spellings.
                    && !matches!(noun.as_str(), "creature" | "enchantment") =>
                {
                    Some(EventPattern::self_enters())
                }
                Some(TriggerObject::Filter { filter, count })
                    if filter.types == ["land"]
                        && filter.control.as_deref() == Some("you")
                        && !filter.other
                        && !filter.non_token
                        && filter.non_subtypes.is_empty()
                        && filter.properties.is_none()
                        && fixed_one(count) =>
                {
                    Some(EventPattern::controlled_land_enters())
                }
                _ => None,
            };
            let typed = match &what {
                Some(TriggerObject::This { noun }) if noun == "enchantment" => {
                    Ok(EventPattern::self_enters())
                }
                Some(what) if is_source_creature(what) => Ok(EventPattern::self_enters()),
                Some(what) if is_other_creature(what) => Ok(EventPattern::other_creature_enters()),
                _ => Err(unbound()),
            };
            tiers(attached, typed, &|| single(trigger))
        }
        T::Dies(died) => {
            let what = object(&died.what);
            let attached = match &what {
                Some(TriggerObject::Equipped { noun }) => {
                    attached_event(card, Equipped, noun, Host::Dies)
                }
                Some(TriggerObject::Enchanted { noun }) => {
                    attached_event(card, Enchanted, noun, Host::Dies)
                }
                _ => None,
            };
            let typed = match &what {
                Some(TriggerObject::Filter { filter, count })
                    if fixed_one(count)
                        && filter.properties.is_none()
                        && filter.types == ["creature"]
                        && filter.control.as_deref() == Some("opponent")
                        && !filter.other
                        && !filter.non_token
                        && filter.non_subtypes.is_empty() =>
                {
                    Ok(EventPattern::opponent_creature_dies())
                }
                // CR 201.5: "other" excludes this exact source incarnation.
                Some(what) if let Some((mut object, other)) = creature_death(what) => {
                    if other {
                        object.0.push(Atom::IsNot {
                            object: Ref::Source,
                        });
                    }
                    Ok(EventPattern::Dies { object })
                }
                Some(what) if is_source_creature(what) => Ok(EventPattern::self_dies()),
                _ => Err(unbound()),
            };
            tiers(attached, typed, &|| single(trigger))
        }
        T::Variant25(tapped) => {
            let attached = match object(&tapped.what) {
                Some(TriggerObject::This { noun }) if card.is_self(&noun) => {
                    Some(EventPattern::self_becomes_tapped())
                }
                _ => None,
            };
            tiers(attached, Err(unbound()), &none)
        }
        T::Variant33(face_up) => {
            let attached = match object(&face_up.what) {
                Some(TriggerObject::This { noun }) if card.is_self(&noun) => {
                    Some(EventPattern::self_turned_face_up())
                }
                _ => None,
            };
            tiers(attached, Err(unbound()), &none)
        }
        T::AnyOf(any) => {
            let source_death =
                |event: &ast::Trigger| death(event).is_some_and(|w| is_source_creature(&w));
            // CR 700.4: [this creature dies OR another creature dies] is
            // every creature death, once per actual move; a union that is
            // not disjoint rejects.
            let typed = match any.events.as_slice() {
                [first, second]
                    if source_death(first)
                        && let Some(second) = death(second)
                        && let Some((object, other)) = creature_death(&second) =>
                {
                    if other && object.0.len() == 2 {
                        Ok(EventPattern::Dies { object })
                    } else {
                        Err(unsupported("trigger", "non-disjoint dies union"))
                    }
                }
                events
                    if events.len() == 2
                        && events.iter().filter(|e| source_death(e)).count() == 1
                        && events
                            .iter()
                            .filter(|e| death(e).is_some_and(|w| is_other_creature(&w)))
                            .count()
                            == 1 =>
                {
                    Ok(EventPattern::Dies {
                        object: Pred(vec![Atom::Type {
                            kind: CardKind::Creature,
                        }]),
                    })
                }
                _ => Err(unbound()),
            };
            tiers(None, typed, &|| {
                if !only(trigger, &["events"]) {
                    return Ok(None);
                }
                if let [a, b] = any.events.as_slice() {
                    // CR 702.29d: "cycles or discards" a card is one discard event, the
                    // two alternatives naming the same player and card.
                    if let (T::Cycle(cycle), T::Discards(discard)) = (a, b)
                        && archived(a).as_object().map(serde_json::Map::len)
                            == archived(b).as_object().map(serde_json::Map::len)
                        && archived(&cycle.who) == archived(&discard.who)
                        && archived(&cycle.what) == archived(&discard.what)
                    {
                        return discard_event(
                            false,
                            &discard.who,
                            discard.what.as_deref(),
                            b.unread(&["who", "what"]),
                        );
                    }
                    // CR 603.2, 701.21a: one player's sacrifice of either of two objects
                    // is one event, matched by whichever alternative the permanent
                    // satisfies.
                    if let (T::Sacrifices(first), T::Sacrifices(second)) = (a, b)
                        && archived(&first.who) == archived(&second.who)
                        && let (
                            Some(EventPattern::Sacrifices {
                                player,
                                object: first,
                            }),
                            Some(EventPattern::Sacrifices { object: second, .. }),
                        ) = (
                            sacrifices(card, first, only(a, &["who", "what"]))?,
                            sacrifices(card, second, only(b, &["who", "what"]))?,
                        )
                    {
                        return Ok(Some(EventPattern::Sacrifices {
                            player,
                            object: Pred(vec![Atom::AnyOf {
                                alternatives: vec![first, second],
                            }]),
                        }));
                    }
                    // CR 509.3b, 509.3d: both blocking pairs of this creature, once per
                    // pair.
                    if let (
                        Some(first @ EventPattern::BlocksCreature { .. }),
                        Some(second @ EventPattern::BlockedByCreature { .. }),
                    ) = (blocking(a)?, blocking(b)?)
                    {
                        return Ok(Some(EventPattern::AnyOf {
                            first: Box::new(first),
                            second: Box::new(second),
                        }));
                    }
                    // CR 119.9: the source's entry or a player's life gain.
                    let (gain, other) = match (a, b) {
                        (T::GainsLife(gains), _) => (Some((a, gains)), b),
                        (_, T::GainsLife(gains)) => (Some((b, gains)), a),
                        _ => (None, a),
                    };
                    if let Some((gain, gains)) = gain
                        && let Some((Kind::Enters, object)) = alternative(other)?
                        && object == Pred::source()
                        && let Some(EventPattern::GainsLife { player, nth: None }) =
                            gains_life(gains, only(gain, &["who"]))
                    {
                        return Ok(Some(EventPattern::AnyOf {
                            first: Box::new(EventPattern::Enters { object }),
                            second: Box::new(EventPattern::GainsLife { player, nth: None }),
                        }));
                    }
                    // CR 603.2c: one ability with two disjoint events, a cast and an
                    // entry. Neither branch shares an invocation operand with the other.
                    let (entry, cast) = match a {
                        T::Cast(_) => (b, a),
                        _ => (a, b),
                    };
                    if let Some((Kind::Enters, object)) = alternative(entry)?
                        && let T::Cast(spell) = cast
                        && typed_fields(cast).is_ok()
                    {
                        return Ok(Some(EventPattern::AnyOf {
                            first: Box::new(EventPattern::Enters { object }),
                            second: Box::new(cast_trigger(spell)?),
                        }));
                    }
                }
                if any.events.len() < 2 {
                    return Ok(None);
                }
                let mut parts = vec![];
                for event in &any.events {
                    let Some(part) = alternative(event)? else {
                        return Ok(None);
                    };
                    parts.push(part);
                }
                let kind = parts[0].0;
                if parts.iter().any(|(k, _)| *k != kind) {
                    let [(a, a_subject), (b, b_subject)] = parts.as_slice() else {
                        return Ok(None);
                    };
                    if *a_subject != Pred::source() || *b_subject != Pred::source() {
                        return Ok(None);
                    }
                    // CR 603.2c: the source's entry and its death, attack or departure,
                    // or its attack and its block; no occurrence is both.
                    let (first, other) = match (a, b) {
                        (Kind::Enters, Kind::Dies | Kind::Attacks | Kind::Leaves) => {
                            (Kind::Enters, *b)
                        }
                        (Kind::Dies | Kind::Attacks | Kind::Leaves, Kind::Enters) => {
                            (Kind::Enters, *a)
                        }
                        (Kind::Attacks, Kind::Blocks) | (Kind::Blocks, Kind::Attacks) => {
                            (Kind::Attacks, Kind::Blocks)
                        }
                        _ => return Ok(None),
                    };
                    return Ok(Some(EventPattern::AnyOf {
                        first: Box::new(first.event(Pred::source())),
                        second: Box::new(other.event(Pred::source())),
                    }));
                }
                // CR 603.2: one occurrence triggers the ability once, whichever
                // alternative its object satisfies.
                Ok(Some(kind.event(Pred(vec![Atom::AnyOf {
                    alternatives: parts.into_iter().map(|(_, p)| p).collect(),
                }]))))
            })
        }
        // CR 603.6c: this object leaves the battlefield, optionally without
        // dying.
        T::Leaves(leaves) => tiers(None, Err(unbound()), &|| {
            if !only(trigger, &["what", "withoutDying"]) {
                return Ok(None);
            }
            Ok(Some(EventPattern::LeavesBattlefield {
                object: subject(card, &leaves.what)?,
                without_dying: leaves.without_dying.is_some(),
            }))
        }),
        // CR 509.3a, 509.3c: a block, a blocking pair, or a block or becoming
        // blocked.
        T::Blocks(blocks) => tiers(None, Err(unbound()), &|| {
            if let Some(event) = blocking(trigger)? {
                return Ok(Some(event));
            }
            if !only(trigger, &["what", "orBecomesBlocked"])
                || blocks.or_becomes_blocked == Some(false)
            {
                return Ok(None);
            }
            let object = subject(card, &blocks.what)?;
            Ok(Some(match blocks.or_becomes_blocked {
                Some(true) => EventPattern::AnyOf {
                    first: Box::new(EventPattern::Blocks {
                        blocker: object.clone(),
                    }),
                    second: Box::new(EventPattern::BecomesBlocked { attacker: object }),
                },
                _ => EventPattern::Blocks { blocker: object },
            }))
        }),
        T::BecomesBlocked(blocked) => tiers(None, Err(unbound()), &|| {
            if let Some(event) = blocking(trigger)? {
                return Ok(Some(event));
            }
            if !only(trigger, &["what"]) {
                return Ok(None);
            }
            Ok(Some(EventPattern::BecomesBlocked {
                attacker: subject(card, &blocked.what)?,
            }))
        }),
        // CR 120.3: this object is dealt damage, optionally combat damage.
        T::IsDealtDamage(damaged) => tiers(None, Err(unbound()), &|| {
            if !only(trigger, &["what", "combat"]) || damaged.combat == Some(false) {
                return Ok(None);
            }
            Ok(Some(EventPattern::IsDealtDamage {
                object: subject(card, &damaged.what)?,
                combat: damaged.combat.is_some(),
            }))
        }),
        // CR 115.1: this object becomes the target of a spell, an ability or
        // either, optionally one a given player controls.
        T::BecomesTarget(targeted) => tiers(None, Err(unbound()), &|| {
            use kir::TargetingKind;
            if !only(trigger, &["what", "of"]) {
                return Ok(None);
            }
            let mut of = archived(&targeted.of);
            let Some(fields) = of.as_object_mut() else {
                return Ok(None);
            };
            let by = match fields.remove("control") {
                None => PlayerExpr::EachPlayer,
                Some(control) if control == "you" => you(),
                Some(control) if control == "opponent" => PlayerExpr::EachOpponent,
                _ => return Ok(None),
            };
            let kind = if of == serde_json::json!({"cls":"spell"}) {
                TargetingKind::Spell
            } else if of == serde_json::json!({"cls":"ability"}) {
                TargetingKind::Ability
            } else if of
                == serde_json::json!({"allOf":[{"anyOf":[{"cls":"spell"},{"cls":"ability"}]}]})
            {
                TargetingKind::SpellOrAbility
            } else {
                return Ok(None);
            };
            Ok(Some(EventPattern::BecomesTarget {
                object: subject(card, &targeted.what)?,
                by,
                kind,
            }))
        }),
        T::GainsLife(gains) => tiers(None, Err(unbound()), &|| {
            Ok(gains_life(gains, only(trigger, &["who"])))
        }),
        T::Sacrifices(sacrificed) => tiers(None, Err(unbound()), &|| {
            sacrifices(card, sacrificed, only(trigger, &["who", "what"]))
        }),
        T::Discards(discard) => tiers(None, Err(unbound()), &|| {
            discard_event(
                false,
                &discard.who,
                discard.what.as_deref(),
                trigger.unread(&["who", "what"]),
            )
        }),
        T::Cycle(cycle) => tiers(None, Err(unbound()), &|| {
            discard_event(
                true,
                &cycle.who,
                Some(&cycle.what),
                trigger.unread(&["who", "what"]),
            )
        }),
        T::Recipient(_) => tiers(None, Err(unbound()), &|| single(trigger)),
        _ => tiers(None, Err(unbound()), &none),
    }
}

/// CR 301.5, 303.4: an event of the creature the source is attached to.
enum Host {
    Attacks,
    Dies,
    CombatDamageToPlayer,
}

/// The printed host noun must match what the source attaches as.
fn attached_event(
    card: &Card<'_>,
    attachment: kir::AttachmentKind,
    noun: &str,
    host: Host,
) -> Option<EventPattern> {
    if noun != "creature" || !card.attaches_as(attachment) {
        return None;
    }
    let object = Pred::attached_creature();
    Some(match host {
        Host::Attacks => EventPattern::Attacks { attacker: object },
        Host::Dies => EventPattern::Dies { object },
        Host::CombatDamageToPlayer => EventPattern::DealsDamage {
            source: object,
            combat: true,
            recipient: PlayerExpr::EachPlayer,
        },
    })
}

/// CR 700.4, 603.10a: a filtered creature death a typed row admits: a
/// creature you control, optionally another, nontoken or non-Spirit one.
fn creature_death(what: &TriggerObject) -> Option<(Pred, bool)> {
    match what {
        TriggerObject::Filter { filter: f, count }
            if fixed_one(count)
                && f.properties.is_none()
                && f.types == ["creature"]
                && f.control.as_deref() == Some("you")
                && f.non_subtypes.iter().all(|s| s == "Spirit")
                && f.non_subtypes.len() <= 1 =>
        {
            let mut atoms = vec![Atom::Type {
                kind: CardKind::Creature,
            }];
            atoms.extend(
                f.non_subtypes
                    .iter()
                    .map(|s| Atom::NotSubtype { subtype: s.clone() }),
            );
            atoms.push(Atom::ControlledBy {
                player: PlayerExpr::you(Context::Triggered),
            });
            if f.non_token {
                atoms.push(Atom::NotToken);
            }
            Some((Pred(atoms), f.other))
        }
        _ => None,
    }
}

/// CR 119.9: "you", "an opponent" or "a player" gains life; `only` is that
/// the trigger prints no other field.
fn gains_life(gains: &ast::TriggerGainsLife, only: bool) -> Option<EventPattern> {
    if !only {
        return None;
    }
    let player = event_player(&archived(&gains.who))?;
    Some(EventPattern::GainsLife { player, nth: None })
}

/// CR 701.21a: a player's sacrifice of one object, matched on the
/// battlefield immediately before it moved (CR 603.10a); `only` is that the
/// trigger prints no other field.
fn sacrifices(
    card: &Card<'_>,
    sacrificed: &ast::TriggerSacrifices,
    only: bool,
) -> Result<Option<EventPattern>, Failure> {
    if !only {
        return Ok(None);
    }
    let Some(player) = event_player(&archived(&sacrificed.who)) else {
        return Ok(None);
    };
    let what = archived(&sacrificed.what);
    let object = if what.get("ref").is_some() {
        subject(card, &typed(&what, "trigger.what")?)?
    } else {
        lower_event_filter(&typed(&what, "trigger.what")?)?
    };
    Ok(Some(EventPattern::Sacrifices { player, object }))
}

/// CR 509.3b, 509.3d: "[this] blocks a [filtered] creature" (`blocks`) or
/// "[this] becomes blocked by a [filtered] creature": once per blocking
/// pair, each creature read as it was declared (CR 509.3f). A "one or more"
/// grouping counts the pairs together and is not lowered here.
fn blocking_pair(
    card: &Card<'_>,
    blocks: bool,
    what: &ast::ObjectRef,
    other: &ast::ObjectRef,
) -> Result<Option<EventPattern>, Failure> {
    // CR 301.5, 303.4: the creature this Equipment or Aura is attached to.
    let printed = archived(what);
    let host = [
        ("equipped", kir::AttachmentKind::Equipped),
        ("enchanted", kir::AttachmentKind::Enchanted),
    ]
    .into_iter()
    .find(|(name, _)| printed == serde_json::json!({"ref": name, "noun": "creature"}));
    let source = match host {
        Some((_, attachment)) if card.attaches_as(attachment) => Pred::attached_creature(),
        Some(_) => return Ok(None),
        None => subject(card, what)?,
    };
    let other = archived(other);
    if other["ref"] != "filter"
        || other.as_object().map(serde_json::Map::len) != Some(3)
        || other["count"] != serde_json::json!({"amount": "fixed", "value": 1})
    {
        return Ok(None);
    }
    let mut other = lower_event_filter(&typed(&other["filter"], "trigger.blocking")?)?;
    // CR 509.1a: only creatures block or attack.
    let kind = Atom::Type {
        kind: CardKind::Creature,
    };
    if !other.0.contains(&kind) {
        other.0.push(kind);
    }
    Ok(Some(if blocks {
        EventPattern::BlocksCreature {
            blocker: source,
            attacker: other,
        }
    } else {
        EventPattern::BlockedByCreature {
            attacker: source,
            blocker: other,
        }
    }))
}

/// The event player "you", "an opponent" or "a player" (CR 109.5, 102.3).
fn event_player(who: &serde_json::Value) -> Option<PlayerExpr> {
    match who {
        who if *who == serde_json::json!({"player": "you"}) => {
            Some(PlayerExpr::you(Context::Triggered))
        }
        who if *who == serde_json::json!({"player": "an-opponent"}) => {
            Some(PlayerExpr::EachOpponent)
        }
        who if *who == serde_json::json!({"player": "a-player"}) => Some(PlayerExpr::EachPlayer),
        _ => None,
    }
}

/// CR 701.9a, 702.29a: "[player] discards [a filtered card]" (`cycled`
/// false) or "[player] cycles [a card]", one event per card; `unread` is the
/// first printed field besides the player and card. The card is matched
/// where it was put (CR 603.10); "another" excludes this permanent, which a
/// battlefield ability's discarded card never is. "This card" functions from
/// the zone the card was put into (CR 702.29c); any other source card
/// rejects by name, as do a cause, a grouping and the remaining qualifiers.
fn discard_event(
    cycled: bool,
    who: &ast::PlayerRef,
    what: Option<&ast::ObjectRef>,
    unread: Option<String>,
) -> Result<Option<EventPattern>, Failure> {
    let reject = |detail: &str| {
        Err(unsupported(
            "compose.block",
            format!("trigger:discard:{detail}"),
        ))
    };
    if let Some(field) = unread {
        return reject(&field);
    }
    let Some(player) = event_player(&archived(who)) else {
        return reject("player");
    };
    let card = match what.map(archived) {
        None if !cycled => Pred::default(),
        // CR 702.29c: "when you discard (or cycle) this card" functions from
        // the graveyard the card was put into.
        Some(what)
            if (what == serde_json::json!({"ref": "this", "noun": "card"})
                || what == serde_json::json!({"ref": "self"}))
                && player.is_you() =>
        {
            Pred::source()
        }
        Some(what) if what["ref"] == "this" || what["ref"] == "self" => {
            return reject("source-card");
        }
        Some(what)
            if what["ref"] == "filter"
                && what.as_object().map(serde_json::Map::len) == Some(3)
                && what["count"] == serde_json::json!({"amount": "fixed", "value": 1}) =>
        {
            // CR 108.1: the printed "card" class names the discarded object
            // itself, here and in each alternative.
            fn strip(filter: &mut serde_json::Value) -> bool {
                let Some(fields) = filter.as_object_mut() else {
                    return false;
                };
                if fields.remove("cls") != Some(serde_json::json!("card")) {
                    return false;
                }
                match fields.get_mut("anyOf").and_then(|a| a.as_array_mut()) {
                    Some(children) => children.iter_mut().all(|child| {
                        child.get("cls").is_none()
                            || strip(child) && child.as_object().is_some_and(|c| !c.is_empty())
                    }),
                    None => true,
                }
            }
            let mut filter = what["filter"].clone();
            if !strip(&mut filter) {
                return reject("filter");
            }
            lower_event_filter(&typed(&filter, "trigger.what")?)?
        }
        _ => return reject("what"),
    };
    Ok(Some(EventPattern::Discards {
        player,
        card,
        cycled,
        nth: None,
    }))
}

/// The object an event names: the source (by "this" noun or by name) or one
/// filtered object.
fn subject(card: &Card<'_>, what: &ast::ObjectRef) -> Result<Pred, Failure> {
    match what {
        ast::ObjectRef::This(this)
            if card.is_self(&this.noun) || card.names_own_subtype(&this.noun) =>
        {
            Ok(Pred::source())
        }
        ast::ObjectRef::SelfObject(_) => Ok(Pred::source()),
        ast::ObjectRef::Filter(f)
            if f.up_to.is_none()
                && f.group_constraints.is_none()
                && f.random.is_none()
                && matches!(&*f.count, ast::Amount::Fixed(n) if n.value == 1) =>
        {
            lower_event_filter(&f.filter)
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
    sentence: &Sentence,
    block: usize,
) -> Result<Option<Instruction>, Failure> {
    if !matches!(
        pattern,
        EventPattern::Enters { .. } | EventPattern::Attacks { .. }
    ) || pattern.object() != Some(&Pred::source())
        || !sentence.bindings.is_empty()
        || sentence.condition.is_some()
        || sentence.condition_kind.is_some()
    {
        return Ok(None);
    }
    let [pump @ ast::Effect::Pump(pumped)] = sentence.steps.as_slice() else {
        return Ok(None);
    };
    let Some(duration) = pumped.duration.as_deref() else {
        return Ok(None);
    };
    let (Ok(duration), None) = (
        serde_json::from_value::<SourceDuration>(archived(duration)),
        pump.unread(&["what", "power", "toughness", "duration"]),
    ) else {
        return Ok(None);
    };
    if archived(&pumped.what) != serde_json::json!({"ref":"it"}) {
        return Ok(None);
    }
    until_end_of_turn(&duration)?;
    Ok(Some(Instruction::pump(
        kir::SetExpr::source(),
        signed_fixed(&pumped.power)?,
        signed_fixed(&pumped.toughness)?,
        source_block(block)?,
    )))
}

/// CR 603.4: the intervening "if" clause `condition` of a trigger whose
/// event is `pattern`. The source rows are each read against the events
/// they name: "if you cast it" on this permanent's entry, a powered
/// creature you control on this enchantment's entry, an empty hand on this
/// creature's death or a step, this permanent's tap status on a step. Then
/// the turn-history, commander, board-count, power-sum, life, hand and
/// graveyard comparisons, each admitted only by the events it can be read
/// against. CR 109.5: "you" is the frozen ability controller. A graveyard
/// comparison reads only cards in that player's own graveyard (CR 404).
pub(super) fn intervening(
    condition: &serde_json::Value,
    trigger: &ast::Trigger,
    pattern: &EventPattern,
) -> Result<kir::Intervening, Failure> {
    use kir::ControllerMeasure;
    let entering_enchantment = matches!(trigger, ast::Trigger::Enters(enters)
        if typed_fields(trigger).is_ok()
            && matches!(narrow_trigger::<TriggerObject>(&enters.what, "enters", "what"),
                Ok(TriggerObject::This { noun }) if noun == "enchantment"));
    let source = serde_json::from_value::<SourceCondition>(condition.clone()).ok();
    let reviewed = match &source {
        Some(SourceCondition::WasCast { what, by })
            if *pattern == EventPattern::self_enters()
                && *what == serde_json::json!({"ref":"it"})
                && by.player == "you"
                && by.of.is_none()
                && by.selection_id.is_none() =>
        {
            Some(kir::Intervening::SourceCastByController)
        }
        Some(SourceCondition::Control {
            who,
            what: TriggerObject::Filter { filter, count },
        }) if entering_enchantment && who.player == "you" => {
            power_entry_draw::minimum_power(filter, count)
                .ok()
                .map(
                    |minimum_power| kir::Intervening::ControllerHasCreatureWithPower {
                        minimum_power,
                    },
                )
        }
        Some(SourceCondition::CardsInHand { who, comparison })
            if (*pattern == EventPattern::self_dies()
                || matches!(pattern, EventPattern::StepBegins { .. }))
                && who.player == "you"
                && who.selection_id.is_none()
                && who.of.is_none()
                && comparison.op == "eq"
                && comparison.value.amount == "fixed"
                && comparison.value.value == 0 =>
        {
            Some(kir::Intervening::ControllerHandEmpty)
        }
        Some(SourceCondition::Status {
            what: TriggerObject::This { noun },
            status,
        }) if matches!(pattern, EventPattern::StepBegins { .. })
            && matches!(
                noun.as_str(),
                "artifact" | "creature" | "enchantment" | "permanent"
            ) =>
        {
            Some(kir::Intervening::SourceTapped {
                tapped: *status == TapStatus::Tapped,
            })
        }
        _ => None,
    };
    if let Some(reviewed) = reviewed {
        return Ok(reviewed);
    }
    let reject = || {
        unsupported(
            "abilities.condition",
            "unsupported complete intervening-if condition",
        )
    };
    if let Ok(clause) = typed::<ast::Condition>(condition, "intervening-if")
        && let Some(turn_facts::Check { fact, cmp, value }) = turn_facts::lower(&clause)
    {
        let history = kir::Intervening::TurnHistory { fact, cmp, value };
        return history
            .admits(pattern)
            .then_some(history)
            .ok_or_else(reject);
    }
    let shape = condition["condition"].as_str();
    let fields = condition.as_object().map(|o| o.len());
    let you = serde_json::json!({"player": "you"});
    if *condition
        == serde_json::json!({
            "condition": "control", "who": you,
            "what": {"ref": "commander", "owner": you, "count": {"amount": "fixed", "value": 1}}
        })
    {
        let player = kir::PlayerExpr::you(Context::Triggered);
        return Ok(kir::Intervening::BattlefieldCount {
            filter: kir::Pred(vec![
                kir::Atom::ControlledBy {
                    player: player.clone(),
                },
                kir::Atom::CommanderOf { player },
            ]),
            cmp: kir::Cmp::AtLeast,
            value: 1.into(),
        });
    }
    for (printed, kind) in [("land", CardKind::Land), ("creature", CardKind::Creature)] {
        for (player, actor) in [
            ("an-opponent", kir::ComparedPlayer::Opponents { var: 0 }),
            (
                "that-player",
                kir::ComparedPlayer::Event(match pattern {
                    EventPattern::StepBegins { .. } => kir::EventPlayerRole::ActivePlayer,
                    _ => kir::EventPlayerRole::ControllerOfEventObject,
                }),
            ),
        ] {
            let candidate = kir::Intervening::BoardCountComparison(kir::BoardCountComparison {
                filter: kir::Pred(vec![kir::Atom::Type { kind }]),
                player: actor,
            });
            if *condition
                == serde_json::json!({
                    "condition": "control-count", "who": {"player": player},
                    "of": {"types": [printed]}, "comparison": {
                        "op": "gt", "value": {"amount": "count", "of": {"types": [printed], "control": "you"}}
                    }
                })
                && candidate.admits(pattern)
            {
                return Ok(candidate);
            }
        }
    }
    if *condition
        == serde_json::json!({
            "condition": "compare", "comparison": &condition["comparison"],
            "value": {"amount": "attribute-sum", "attribute": "power",
                "among": {"ref": "each", "filter": {"types": ["creature"], "control": "you"}}}
        })
    {
        let (cmp, value) = control::comparison(&condition["comparison"]).map_err(|_| reject())?;
        let candidate = kir::Intervening::ControllerComparison {
            measure: ControllerMeasure::BattlefieldTotal {
                filter: kir::Pred(vec![
                    kir::Atom::Type {
                        kind: CardKind::Creature,
                    },
                    kir::Atom::ControlledBy {
                        player: kir::PlayerExpr::you(Context::Triggered),
                    },
                ]),
                stat: kir::Stat::Power,
            },
            cmp,
            value,
        };
        return candidate
            .admits(pattern)
            .then_some(candidate)
            .ok_or_else(reject);
    }
    // CR 603.4, 109.5: compare the number of matching permanents "you"
    // control, including a check that there are zero. The filter may say
    // "other" (CR 201.5).
    let board = || -> Result<kir::Intervening, Failure> {
        let absent = condition["condition"] == "not";
        let condition = if absent {
            if condition.as_object().map(|o| o.len()) != Some(2)
                || condition["of"]["condition"] != "control"
            {
                return Err(reject());
            }
            &condition["of"]
        } else {
            condition
        };
        let fields = condition.as_object().map(|o| o.len()).unwrap_or(0);
        if condition.get("who") != Some(&serde_json::json!({"player": "you"})) {
            return Err(reject());
        }
        let (filter, cmp, value) = match condition.get("condition").and_then(|c| c.as_str()) {
            Some("control") if fields == 3 => {
                let what = &condition["what"];
                if what.as_object().map(|o| o.len()) != Some(3)
                    || what["ref"] != "filter"
                    || what["count"] != serde_json::json!({"amount": "fixed", "value": 1})
                {
                    return Err(reject());
                }
                if absent {
                    (&what["filter"], Cmp::Exactly, Quantity::zero())
                } else {
                    (&what["filter"], Cmp::AtLeast, Quantity::from(1))
                }
            }
            Some("control-count") if fields == 4 => {
                let (cmp, value) = control::comparison(&condition["comparison"])?;
                (&condition["of"], cmp, value)
            }
            _ => return Err(reject()),
        };
        // CR 202.3, 603.4: compare with the entire set, including the
        // controller's own permanents. Ties qualify; an empty own set does
        // not.
        if !absent
            && condition["condition"] == "control"
            && let Some([kind]) = filter["types"].as_array().map(Vec::as_slice)
            && let Some(kind) = kind.as_str()
            && *filter
                == serde_json::json!({
                    "types":[kind],"properties":[{"property":"mana-value",
                        "comparison":{"op":"eq","value":{"amount":"attribute-extremum",
                          "extremum":"maximum","attribute":"mana-value","among":{"types":[kind]}}}}]
                })
        {
            let candidate = kir::Intervening::ControlsGreatestManaValue {
                kind: card_kind(kind, "abilities.condition")?,
            };
            return kir::Intervening::of(&candidate.condition()).map_err(|_| reject());
        }
        if filter.get("control").is_some() || filter.get("zone").is_some() {
            return Err(reject());
        }
        let filter: ast::ObjectFilter = typed(filter, "filter")?;
        let mut pred = lower_event_filter(&filter)?;
        pred.0.push(Atom::ControlledBy {
            player: PlayerExpr::you(Context::Triggered),
        });
        let intervening = kir::Intervening::BattlefieldCount {
            filter: pred,
            cmp,
            value,
        };
        // The kernel form must name exactly this clause.
        match kir::Intervening::of(&intervening.condition()) {
            Ok(found) if found == intervening => Ok(intervening),
            _ => Err(reject()),
        }
    };
    let measure = match shape {
        Some("life-total" | "cards-in-hand") if fields == Some(3) && condition["who"] == you => {
            if shape == Some("life-total") {
                ControllerMeasure::Life
            } else {
                ControllerMeasure::HandCount
            }
        }
        Some("count") if fields == Some(3) => {
            let of = &condition["of"];
            let zone = &of["zone"];
            if of["cls"] != "card"
                || zone.as_object().map(|o| o.len()) != Some(2)
                || zone["zone"] != "graveyard"
                || !(zone["owner"] == "your" || zone["owner"] == you)
            {
                return Err(reject());
            }
            let filter = match of.as_object().map(|o| o.len()) {
                Some(2) => Pred::default(),
                Some(3) if of["permanent"] == true => ControllerMeasure::permanent_cards(),
                Some(3) if let Some([kind]) = of["types"].as_array().map(Vec::as_slice) => {
                    let kind = kind.as_str().ok_or_else(reject)?;
                    Pred(vec![Atom::Type {
                        kind: card_kind(kind, "abilities.condition")?,
                    }])
                }
                _ => return Err(reject()),
            };
            ControllerMeasure::GraveyardCount(filter)
        }
        _ => return board(),
    };
    let (cmp, value) = control::comparison(&condition["comparison"]).map_err(|_| reject())?;
    let candidate = kir::Intervening::ControllerComparison {
        measure,
        cmp,
        value,
    };
    kir::Intervening::of(&candidate.condition())
        .ok()
        .filter(|intervening| intervening.admits(pattern))
        .ok_or_else(reject)
}
