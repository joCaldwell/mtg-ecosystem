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
//!    filtered creature you control (CR 700.4).
//! 3. **Object and player rows**: the enters, dies, put-into-a-graveyard-
//!    from-the-battlefield, attacks, leaves, blocks, becomes-blocked and
//!    is-dealt-damage events of this permanent or one filtered object, and
//!    their alternatives, one event matched by either object (CR 603.2c,
//!    603.6c, 509.3a, 700.7); blocking pairs (CR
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
/// | `player-attacks` | `who`, `per`, `with`, `count` |
/// | `cast` | `who`, `what`, `notFrom` |
/// | `draws` | `who` |
/// | `phase` (no `firstEachTurn`) | `phase`, `whose` |
/// | `put-into-graveyard` | `what`, `from` (a zone name), `to` |
/// | `enters`, `dies`, `becomes-tapped`, `turned-face-up` | `what` |
/// | `any-of` | `events` (each read by its own form) |
pub(super) fn typed_fields(trigger: &ast::Trigger) -> Result<(), Failure> {
    use ast::Trigger as T;
    let name = trigger.tag();
    let reads = |read: &[&str]| match trigger.first_unread_field(read) {
        Some(field) => Err(trigger_field(name, field)),
        None => Ok(()),
    };
    let shaped = |what: &ast::ObjectRef, shape: Shape| {
        Subject::of(what, shape)
            .map(drop)
            .ok_or_else(|| trigger_field(name, "what"))
    };
    let object = |what: &ast::ObjectRef| shaped(what, Shape::Event);
    match trigger {
        T::DealsDamage(damage) => {
            reads(&["what", "combat", "to", "grouping"])?;
            damage
                .to
                .as_ref()
                .ok_or_else(|| trigger_field(name, "to"))?;
            shaped(&damage.what, Shape::Damage)?;
        }
        T::Attacks(attack) => {
            reads(&["what"])?;
            shaped(&attack.what, Shape::Attacker)?;
        }
        T::AttacksAndIsntBlocked(attack) => {
            reads(&["what"])?;
            shaped(&attack.what, Shape::Attacker)?;
        }
        T::IsAttacked(_) if attached_player::event(trigger) => reads(&["who"])?,
        T::PlayerAttacks(_) => reads(&["who", "per", "with", "count"])?,
        T::Cast(cast) => {
            reads(&["who", "what", "notFrom"])?;
            cast_operands(cast)?;
        }
        T::Draws(draw) => {
            reads(&["who"])?;
            selector(&draw.who).ok_or_else(|| trigger_field(name, "who"))?;
        }
        T::Variant37(_) => reads(&["phase", "whose"])?,
        T::PutIntoGraveyard(put) => {
            reads(&["what", "from", "to"])?;
            if matches!(*put.from, ast::TriggerPutIntoGraveyardFrom::ZoneRef(_)) {
                return Err(trigger_field(name, "from"));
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
        _ => return Err(trigger_field(name, "unlowered")),
    }
    Ok(())
}

/// CR 508.1m, 508.2 and 603.2c: count the matching members of one
/// completed declaration together, regardless of which players they attack.
fn attack_declaration(attack: &ast::TriggerPlayerAttacks) -> Result<EventPattern, Failure> {
    let reject = |field| trigger_field("player-attacks", field);
    if attack.per != ast::TriggerPlayerAttacksPer::Declaration {
        return Err(reject("per"));
    }
    let player = match attack.who.as_ref() {
        ast::PlayerRef::You(_) => PlayerExpr::you(Context::Triggered),
        ast::PlayerRef::APlayer(_) => PlayerExpr::EachPlayer,
        ast::PlayerRef::AnOpponent(_) => PlayerExpr::EachOpponent,
        _ => return Err(reject("who")),
    };
    let attackers = attack
        .with
        .as_deref()
        .map(crate::operands::lower_event_filter)
        .transpose()?
        .unwrap_or_default();
    let (cmp, count) = match attack.count.as_deref() {
        Some(comparison) => {
            let (cmp, value) = control::compare_fixed(comparison)?;
            let count = value
                .to_u32()
                .filter(|n| *n > 0)
                .ok_or_else(|| reject("count"))?;
            if cmp == kir::Cmp::AtMost {
                return Err(reject("count"));
            }
            (cmp, count)
        }
        None => (kir::Cmp::AtLeast, 1),
    };
    Ok(EventPattern::AttackDeclaration {
        player,
        attackers,
        cmp,
        count,
    })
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
    if let T::Cast(cast) = trigger
        && let ast::TriggerCastWhat::ObjectFilter(what) = &*cast.what
        && let Some(ast::DamageHistoryPredicateSourceTo::ObjectRef(targets)) =
            what.targets.as_deref()
    {
        let target = match targets.as_ref() {
            ast::ObjectRef::SelfObject(_) => Some(None),
            ast::ObjectRef::This(this) if card.is_self(&this.noun) => Some(None),
            other => one(other).map(Some),
        };
        if let Some(target) = target {
            let target = target.map(lower_event_filter).transpose()?;
            let mut what = what.clone();
            what.targets = None;
            let mut stripped = (**cast).clone();
            stripped.what = Box::new(ast::TriggerCastWhat::ObjectFilter(what));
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
    let name = trigger.tag();
    let held = typed_fields(trigger).is_ok();
    let only = |event: &ast::Trigger, read: &[&str]| event.first_unread_field(read).is_none();
    let unbound = || {
        unsupported(
            "abilities.trigger",
            "unsupported complete event/source/other/alternative trigger binding",
        )
    };
    let object = |what| Subject::of(what, Shape::Event);
    let shaped = |what, shape| Subject::of(what, shape).ok_or_else(|| trigger_field(name, "what"));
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
                let to_any_graveyard = matches!(
                    &*put.to,
                    ast::ZoneRef {
                        zone: ast::Zone::Graveyard,
                        position: None,
                        depth: None,
                        owner: Some(owner),
                    } if matches!(**owner, ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner::Any)
                );
                if !matches!(
                    *put.from,
                    ast::TriggerPutIntoGraveyardFrom::Zone(ast::Zone::Battlefield)
                ) || !to_any_graveyard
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
    match trigger {
        T::DealsDamage(damage) => {
            let to_any = matches!(damage.to.as_deref(), Some(ast::TriggerDealsDamageTo::Any));
            let to_opponent = matches!(
                damage.to.as_deref(),
                Some(ast::TriggerDealsDamageTo::PlayerRef(to))
                    if matches!(**to, ast::PlayerRef::AnOpponent(_))
            );
            let combat_any = damage.combat == Some(true) && damage.grouping.is_none() && to_any;
            let what = shaped(&damage.what, Shape::Damage);
            let attached = match &what {
                Ok(Subject::Equipped(noun)) if combat_any => {
                    attached_event(card, Equipped, noun, Host::CombatDamageToPlayer)
                }
                Ok(Subject::Enchanted(noun)) if combat_any => {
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
            } else if damage.combat.is_none() && damage.grouping.is_none() && to_opponent {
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
                    && to_any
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
            let what = shaped(&attack.what, Shape::Attacker);
            let attached = match &what {
                Ok(Subject::Equipped(noun)) => attached_event(card, Equipped, noun, Host::Attacks),
                Ok(Subject::Enchanted(noun)) => {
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
            let typed = shaped(&attack.what, Shape::Attacker).and_then(|what| {
                Ok(EventPattern::AttacksUnblocked {
                    attacker: lower_attack_subject(&what)?,
                })
            });
            tiers(None, typed, &none)
        }
        T::IsAttacked(_) if attached_player::event(trigger) => {
            Ok(EventPattern::AttachedPlayerAttacked)
        }
        T::PlayerAttacks(attack) => tiers(
            None,
            typed_fields(trigger).and_then(|()| attack_declaration(attack)),
            &none,
        ),
        T::Cast(cast) => tiers(None, cast_trigger(cast), &none),
        T::Draws(draw) => {
            let typed = match selector(&draw.who) {
                None => Err(trigger_field(name, "who")),
                Some(_) => match draw.who.as_ref() {
                    ast::PlayerRef::You(_) => Ok(you()),
                    ast::PlayerRef::AnOpponent(_) => Ok(PlayerExpr::EachOpponent),
                    ast::PlayerRef::APlayer(_) => Ok(PlayerExpr::EachPlayer),
                    _ => Err(unsupported("trigger.who", "unsupported drawing player")),
                }
                .map(|player| EventPattern::Draws { player, nth: None }),
            };
            tiers(None, typed, &none)
        }
        T::Variant37(phase) => {
            let step = match phase.phase {
                ast::PhaseName::Upkeep => Ok(BeginningStep::Upkeep),
                ast::PhaseName::DrawStep => Ok(BeginningStep::Draw),
                ast::PhaseName::EndStep => Ok(BeginningStep::End),
                // CR 507.1, 511.1: the beginning and end of combat steps.
                ast::PhaseName::Combat => Ok(BeginningStep::BeginningOfCombat),
                ast::PhaseName::EndOfCombat => Ok(BeginningStep::EndOfCombat),
                // CR 505.1a: the main phase before combat, and the one after
                // the turn's only combat phase.
                ast::PhaseName::PrecombatMain => Ok(BeginningStep::PrecombatMain),
                ast::PhaseName::PostcombatMain | ast::PhaseName::SecondMain => {
                    Ok(BeginningStep::PostcombatMain)
                }
                _ => Err(unsupported(
                    "abilities.trigger.phase",
                    "unsupported beginning step",
                )),
            };
            let typed = step.and_then(|step| {
                use ast::TriggerVariant37Whose::TurnOwner as Whose;
                let active = match *phase.whose {
                    Whose(ast::TurnOwner::Your) => you(),
                    Whose(ast::TurnOwner::EachPlayer) => PlayerExpr::EachPlayer,
                    Whose(ast::TurnOwner::EachOpponent) => PlayerExpr::EachOpponent,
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
            let attached = match what {
                Some(Subject::This(noun))
                    if card.is_self(noun)
                    // The typed rows own these two spellings.
                    && !matches!(noun, "creature" | "enchantment") =>
                {
                    Some(EventPattern::self_enters())
                }
                Some(what) if plain(&what, "land", ast::ObjectFilterControl::You) => {
                    Some(EventPattern::controlled_land_enters())
                }
                _ => None,
            };
            let typed = match &what {
                Some(Subject::This(noun)) if *noun == "enchantment" => {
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
            let attached = match what {
                Some(Subject::Equipped(noun)) => attached_event(card, Equipped, noun, Host::Dies),
                Some(Subject::Enchanted(noun)) => attached_event(card, Enchanted, noun, Host::Dies),
                _ => None,
            };
            let typed = match &what {
                Some(what) if plain(what, "creature", ast::ObjectFilterControl::Opponent) => {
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
                Some(Subject::This(noun)) if card.is_self(noun) => {
                    Some(EventPattern::self_becomes_tapped())
                }
                _ => None,
            };
            tiers(attached, Err(unbound()), &none)
        }
        T::Variant33(face_up) => {
            let attached = match object(&face_up.what) {
                Some(Subject::This(noun)) if card.is_self(noun) => {
                    Some(EventPattern::self_turned_face_up())
                }
                _ => None,
            };
            tiers(attached, Err(unbound()), &none)
        }
        // CR 603.2, 603.2c, 700.7: [this creature dies OR another creature
        // dies] is one death matched by either alternative, the source by
        // identity; the general row below lowers every such union.
        T::AnyOf(any) => {
            tiers(None, Err(unbound()), &|| {
                if !only(trigger, &["events"]) {
                    return Ok(None);
                }
                if let [a, b] = any.events.as_slice() {
                    // CR 702.29d: "cycles or discards" a card is one discard event, the
                    // two alternatives naming the same player and card.
                    if let (T::Cycle(cycle), T::Discards(discard)) = (a, b)
                        && a.first_unread_field(&["who", "what"])
                            == b.first_unread_field(&["who", "what"])
                        && cycle.who == discard.who
                        && discard.what.as_ref() == Some(&cycle.what)
                    {
                        return discard_event(
                            false,
                            &discard.who,
                            discard.what.as_deref(),
                            b.first_unread_field(&["who", "what"]),
                        );
                    }
                    // CR 603.2, 701.21a: one player's sacrifice of either of two objects
                    // is one event, matched by whichever alternative the permanent
                    // satisfies.
                    if let (T::Sacrifices(first), T::Sacrifices(second)) = (a, b)
                        && first.who == second.who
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
                    if let (T::Blocks(blocks), T::BecomesBlocked(blocked)) = (a, b)
                        && only(a, &["what"])
                        && only(b, &["what"])
                    {
                        return Ok(Some(EventPattern::AnyOf {
                            first: Box::new(EventPattern::Blocks {
                                blocker: subject(card, &blocks.what)?,
                            }),
                            second: Box::new(EventPattern::BecomesBlocked {
                                attacker: subject(card, &blocked.what)?,
                            }),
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
        // CR 509.3a, 509.3b: a block or a blocking pair.
        T::Blocks(blocks) => tiers(None, Err(unbound()), &|| {
            if let Some(event) = blocking(trigger)? {
                return Ok(Some(event));
            }
            if !only(trigger, &["what"]) {
                return Ok(None);
            }
            Ok(Some(EventPattern::Blocks {
                blocker: subject(card, &blocks.what)?,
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
            let mut of = targeted.of.as_ref().clone();
            let by = match of.control.take() {
                None => PlayerExpr::EachPlayer,
                Some(ast::ObjectFilterControl::You) => you(),
                Some(ast::ObjectFilterControl::Opponent) => PlayerExpr::EachOpponent,
                _ => return Ok(None),
            };
            // A filter printing exactly one class.
            let class = |filter: &ast::ObjectFilter| {
                (present_fields(filter) == ["cls"])
                    .then_some(filter.cls)
                    .flatten()
            };
            use ast::ObjectFilterCls::{Ability, Spell};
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
                _ => return Ok(None),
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
                trigger.first_unread_field(&["who", "what"]),
            )
        }),
        T::Cycle(cycle) => tiers(None, Err(unbound()), &|| {
            discard_event(
                true,
                &cycle.who,
                Some(&cycle.what),
                trigger.first_unread_field(&["who", "what"]),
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
fn creature_death(what: &Subject<'_>) -> Option<(Pred, bool)> {
    match *what {
        Subject::Filter(f, 1)
            if f.properties.is_none()
                && strings(&f.types) == ["creature"]
                && f.control == Some(ast::ObjectFilterControl::You)
                && strings(&f.non_subtypes).iter().all(|s| s == "Spirit")
                && strings(&f.non_subtypes).len() <= 1 =>
        {
            let mut atoms = vec![Atom::Type {
                kind: CardKind::Creature,
            }];
            atoms.extend(
                strings(&f.non_subtypes)
                    .iter()
                    .map(|s| Atom::NotSubtype { subtype: s.clone() }),
            );
            atoms.push(Atom::ControlledBy {
                player: PlayerExpr::you(Context::Triggered),
            });
            if f.non_token == Some(true) {
                atoms.push(Atom::NotToken);
            }
            Some((Pred(atoms), f.other == Some(true)))
        }
        _ => None,
    }
}

/// One filtered object of exactly `kind`, controlled as `control`, with
/// no "other", nontoken, excluded-subtype or property term.
fn plain(what: &Subject<'_>, kind: &str, control: ast::ObjectFilterControl) -> bool {
    matches!(*what, Subject::Filter(f, 1) if strings(&f.types) == [kind]
        && f.control == Some(control)
        && f.other != Some(true)
        && f.non_token != Some(true)
        && strings(&f.non_subtypes).is_empty()
        && f.properties.is_none())
}

/// CR 119.9: "you", "an opponent" or "a player" gains life; `only` is that
/// the trigger prints no other field.
fn gains_life(gains: &ast::TriggerGainsLife, only: bool) -> Option<EventPattern> {
    if !only {
        return None;
    }
    let player = event_player(&gains.who)?;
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
    let Some(player) = event_player(&sacrificed.who) else {
        return Ok(None);
    };
    let object = match sacrificed.what.as_ref() {
        ast::TriggerCastWhat::ObjectRef(what) => subject(card, what)?,
        ast::TriggerCastWhat::ObjectFilter(what) => lower_event_filter(&cast_object(what))?,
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
    let host = match what {
        ast::ObjectRef::Variant29(host) if host.noun == "creature" => Some(match host.r#ref {
            ast::ObjectRefVariant29Ref::Equipped => kir::AttachmentKind::Equipped,
            ast::ObjectRefVariant29Ref::Enchanted => kir::AttachmentKind::Enchanted,
        }),
        _ => None,
    };
    let source = match host {
        Some(attachment) if card.attaches_as(attachment) => Pred::attached_creature(),
        Some(_) => return Ok(None),
        None => subject(card, what)?,
    };
    let Some(other) = one(other) else {
        return Ok(None);
    };
    let mut other = lower_event_filter(other)?;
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
fn event_player(who: &ast::PlayerRef) -> Option<PlayerExpr> {
    match who {
        ast::PlayerRef::You(_) => Some(PlayerExpr::you(Context::Triggered)),
        ast::PlayerRef::AnOpponent(_) => Some(PlayerExpr::EachOpponent),
        ast::PlayerRef::APlayer(_) => Some(PlayerExpr::EachPlayer),
        _ => None,
    }
}

/// "a [filter]": exactly one object, with no quantity qualifier.
fn one(what: &ast::ObjectRef) -> Option<&ast::ObjectFilter> {
    let ast::ObjectRef::Filter(what) = what else {
        return None;
    };
    match what.as_ref() {
        ast::ObjectRefFilter {
            filter,
            count,
            up_to: None,
            group_constraints: None,
            random: None,
        } if matches!(count.as_ref(), ast::Amount::Fixed(n) if n.value == 1) => Some(filter),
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
    unread: Option<&str>,
) -> Result<Option<EventPattern>, Failure> {
    let reject = |detail: &str| {
        Err(unsupported(
            "compose.block",
            format!("trigger:discard:{detail}"),
        ))
    };
    if let Some(field) = unread {
        return reject(field);
    }
    let Some(player) = event_player(who) else {
        return reject("player");
    };
    let card = match what {
        None if !cycled => Pred::default(),
        // CR 702.29c: "when you discard (or cycle) this card" functions from
        // the graveyard the card was put into.
        Some(ast::ObjectRef::This(this)) if this.noun == "card" && player.is_you() => {
            Pred::source()
        }
        Some(ast::ObjectRef::SelfObject(_)) if player.is_you() => Pred::source(),
        Some(ast::ObjectRef::This(_) | ast::ObjectRef::SelfObject(_)) => {
            return reject("source-card");
        }
        Some(what) if let Some(filter) = one(what) => {
            // CR 108.1: the printed "card" class names the discarded object
            // itself, here and in each alternative.
            fn strip(filter: &ast::ObjectFilter) -> Option<ast::ObjectFilter> {
                let mut filter = filter.clone();
                if filter.cls.take() != Some(ast::ObjectFilterCls::Card) {
                    return None;
                }
                for child in filter.any_of.iter_mut().flatten() {
                    if child.cls.is_some() {
                        *child = strip(child).filter(|child| !present_fields(child).is_empty())?;
                    }
                }
                Some(filter)
            }
            let Some(filter) = strip(filter) else {
                return reject("filter");
            };
            lower_event_filter(&filter)?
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
    sentence: &ast::Sentence,
    block: usize,
) -> Result<Option<Instruction>, Failure> {
    if !matches!(
        pattern,
        EventPattern::Enters { .. } | EventPattern::Attacks { .. }
    ) || pattern.object() != Some(&Pred::source())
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
    clause: &ast::Condition,
    trigger: &ast::Trigger,
    pattern: &EventPattern,
) -> Result<kir::Intervening, Failure> {
    use ast::Condition as C;
    use kir::ControllerMeasure;
    let reject = || {
        unsupported(
            "abilities.condition",
            "unsupported complete intervening-if condition",
        )
    };
    let you = |who: &ast::PlayerRef| matches!(who, ast::PlayerRef::You(_));
    let entering_enchantment = matches!(trigger, ast::Trigger::Enters(enters)
        if typed_fields(trigger).is_ok()
            && matches!(Subject::of(&enters.what, Shape::Event),
                Some(Subject::This(noun)) if noun == "enchantment"));
    let steps = matches!(pattern, EventPattern::StepBegins { .. });
    let reviewed = match clause {
        C::WasCast(cast) if *pattern == EventPattern::self_enters() => match cast.as_ref() {
            ast::ConditionWasCast {
                what,
                by: Some(by),
                from: None,
                not_from: None,
                when: None,
            } if matches!(**what, ast::ObjectRef::It(_)) && you(by) => {
                Some(kir::Intervening::SourceCastByController)
            }
            _ => None,
        },
        C::Control(control) if entering_enchantment => match control.as_ref() {
            ast::ConditionControl {
                who,
                what,
                time: None,
                as_of: None,
            } if you(who) => match Subject::of(what, Shape::Event) {
                Some(Subject::Filter(filter, count)) => {
                    power_entry_draw::minimum_power(filter, count)
                        .ok()
                        .map(
                            |minimum_power| kir::Intervening::ControllerHasCreatureWithPower {
                                minimum_power,
                            },
                        )
                }
                _ => None,
            },
            _ => None,
        },
        C::CardsInHand(hand) if *pattern == EventPattern::self_dies() || steps => {
            let ast::ConditionCardsInHand { who, comparison } = hand.as_ref();
            (you(who)
                && comparison.op == ast::ComparisonOp::Eq
                && matches!(comparison.value.as_ref(), ast::Amount::Fixed(n) if n.value == 0))
            .then_some(kir::Intervening::ControllerHandEmpty)
        }
        C::Status(status) if steps => match status.as_ref() {
            ast::ConditionStatus {
                what,
                status,
                time: None,
            } if matches!(&**what, ast::ObjectRef::This(this) if matches!(
                this.noun.as_str(),
                "artifact" | "creature" | "enchantment" | "permanent"
            )) =>
            {
                match status.as_str() {
                    "tapped" => Some(kir::Intervening::SourceTapped { tapped: true }),
                    "untapped" => Some(kir::Intervening::SourceTapped { tapped: false }),
                    _ => None,
                }
            }
            _ => None,
        },
        _ => None,
    };
    if let Some(reviewed) = reviewed {
        return Ok(reviewed);
    }
    if let Some(turn_facts::Check { fact, cmp, value }) = turn_facts::lower(clause) {
        let history = kir::Intervening::TurnHistory { fact, cmp, value };
        return history
            .admits(pattern)
            .then_some(history)
            .ok_or_else(reject);
    }
    // A filter printing only `types`, exactly `[kind]`.
    let only_type = |filter: &ast::ObjectFilter, kind: &str| {
        present_fields(filter) == ["types"] && filter.types.as_deref() == Some(&[kind.to_owned()])
    };
    // A filter of `kind` permanents "you" control.
    let yours = |filter: &ast::ObjectFilter, kind: &str| {
        present_fields(filter) == ["types", "control"]
            && filter.types.as_deref() == Some(&[kind.to_owned()])
            && filter.control == Some(ast::ObjectFilterControl::You)
    };
    match &clause {
        // CR 903.3: "if you control your commander".
        C::Control(control)
            if matches!(control.as_ref(), ast::ConditionControl {
                who,
                what,
                time: None,
                as_of: None,
            } if you(who) && matches!(&**what, ast::ObjectRef::Commander(commander)
                if you(&commander.owner)
                    && matches!(commander.count.as_ref(), ast::Amount::Fixed(n) if n.value == 1))) =>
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
        // CR 102.2-102.3: "if an opponent (that player) controls more lands
        // (creatures) than you".
        C::ControlCount(count) => {
            let ast::ConditionControlCount {
                who,
                of,
                comparison,
            } = count.as_ref();
            let actor = match who.as_ref() {
                ast::PlayerRef::AnOpponent(_) => Some(kir::ComparedPlayer::Opponents { var: 0 }),
                ast::PlayerRef::ThatPlayer(_) => Some(kir::ComparedPlayer::Event(match pattern {
                    EventPattern::StepBegins { .. } => kir::EventPlayerRole::ActivePlayer,
                    _ => kir::EventPlayerRole::ControllerOfEventObject,
                })),
                _ => None,
            };
            for (printed, kind) in [("land", CardKind::Land), ("creature", CardKind::Creature)] {
                let Some(actor) = actor.clone() else {
                    break;
                };
                let candidate = kir::Intervening::BoardCountComparison(kir::BoardCountComparison {
                    filter: kir::Pred(vec![kir::Atom::Type { kind }]),
                    player: actor,
                });
                if comparison.op == ast::ComparisonOp::Gt
                    && only_type(of, printed)
                    && matches!(comparison.value.as_ref(), ast::Amount::Count(mine)
                        if yours(&mine.of, printed))
                    && candidate.admits(pattern)
                {
                    return Ok(candidate);
                }
            }
        }
        // CR 208.1, 603.4: "if creatures you control have total power N or
        // greater".
        C::Compare(compare)
            if matches!(compare.value.as_ref(), ast::Amount::AttributeSum(sum)
                if sum.attribute == ast::ObjectFilterImplicitComparisonAttribute::Power
                    && matches!(sum.among.as_ref(), ast::ObjectRef::Each(each)
                        if yours(&each.filter, "creature"))) =>
        {
            let (cmp, value) = control::compare_fixed(&compare.comparison).map_err(|_| reject())?;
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
        _ => {}
    }
    // CR 603.4, 109.5: compare the number of matching permanents "you"
    // control, including a check that there are zero. The filter may say
    // "other" (CR 201.5).
    let board = || -> Result<kir::Intervening, Failure> {
        let (absent, clause) = match clause {
            C::Not(not) => (true, not.of.as_ref()),
            clause => (false, clause),
        };
        let (filter, cmp, value) = match clause {
            C::Control(control) => {
                let ast::ConditionControl {
                    who,
                    what,
                    time: None,
                    as_of: None,
                } = control.as_ref()
                else {
                    return Err(reject());
                };
                let (true, Some(filter)) = (you(who), one(what)) else {
                    return Err(reject());
                };
                if absent {
                    (filter, Cmp::Exactly, Quantity::zero())
                } else {
                    (filter, Cmp::AtLeast, Quantity::from(1))
                }
            }
            C::ControlCount(count) if !absent => {
                let ast::ConditionControlCount {
                    who,
                    of,
                    comparison,
                } = count.as_ref();
                if !you(who) {
                    return Err(reject());
                }
                let (cmp, value) = control::compare_fixed(comparison)?;
                (of.as_ref(), cmp, value)
            }
            _ => return Err(reject()),
        };
        // CR 202.3, 603.4: compare with the entire set, including the
        // controller's own permanents. Ties qualify; an empty own set does
        // not.
        if !absent
            && matches!(clause, C::Control(_))
            && present_fields(filter) == ["types", "properties"]
            && let Some([kind]) = filter.types.as_deref()
            && let Some([property]) = filter.properties.as_deref()
            && property.property == ast::PropertyConstraintProperty::ManaValue
            && property.comparison.op == ast::ComparisonOp::Eq
            && matches!(property.comparison.value.as_ref(), ast::Amount::AttributeExtremum(most)
                if most.extremum == ast::AmountAttributeExtremumExtremum::Maximum
                    && most.attribute == ast::ObjectFilterImplicitComparisonAttribute::ManaValue
                    && only_type(&most.among, kind))
        {
            let candidate = kir::Intervening::ControlsGreatestManaValue {
                kind: card_kind(kind, "abilities.condition")?,
            };
            return kir::Intervening::of(&candidate.condition()).map_err(|_| reject());
        }
        if filter.control.is_some() || filter.zone.is_some() {
            return Err(reject());
        }
        let mut pred = lower_event_filter(filter)?;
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
    let (measure, comparison) = match &clause {
        C::LifeTotal(life) if you(&life.who) => (ControllerMeasure::Life, &life.comparison),
        C::CardsInHand(hand) if you(&hand.who) => (ControllerMeasure::HandCount, &hand.comparison),
        // CR 404: cards in "your" own graveyard.
        C::Count(count) => {
            let ast::ConditionCount { of, comparison } = count.as_ref();
            let graveyard = of.zone.as_ref().is_some_and(|zone| {
                matches!(zone.as_ref(), ast::ZoneRef {
                    zone: ast::Zone::Graveyard,
                    position: None,
                    depth: None,
                    owner: Some(owner),
                } if matches!(owner.as_ref(),
                    ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner::Your)
                    || matches!(owner.as_ref(),
                        ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner::PlayerRef(who)
                            if you(who)))
            });
            if of.cls != Some(ast::ObjectFilterCls::Card) || !graveyard {
                return Err(reject());
            }
            let filter = match present_fields(of).as_slice() {
                ["cls", "zone"] => Pred::default(),
                ["cls", "permanent", "zone"] => ControllerMeasure::permanent_cards(),
                ["types", "cls", "zone"] => match of.types.as_deref() {
                    Some([kind]) => Pred(vec![Atom::Type {
                        kind: card_kind(kind, "abilities.condition")?,
                    }]),
                    _ => return Err(reject()),
                },
                _ => return Err(reject()),
            };
            (ControllerMeasure::GraveyardCount(filter), comparison)
        }
        _ => return board(),
    };
    let (cmp, value) = control::compare_fixed(comparison).map_err(|_| reject())?;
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
