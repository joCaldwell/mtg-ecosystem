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
//!    115.1); copies of a spell (CR 707.10); draws (CR 121.2); the beginning of a step or main phase (CR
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
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
//!
//! - `actions`: casts, phases, tap/mana/crew, status/transform, counters, targets, activates, sacrifices, keyword actions.
//! - `combat`: attacks, attack declarations, blocks, and blocking pairs.
//! - `damage_life`: deals damage, is dealt damage, damage prevented, and life gain.
//! - `intervening`: gated trigger conditions ("while ...") and intervening "if" clauses.
//! - `zones`: enters, dies, leaves, token creation, graveyard moves, discard, cycle, and mill.

mod actions;
mod combat;
mod damage_life;
mod intervening;
mod zones;

use super::*;
use ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner as GraveyardOwner;

pub(super) use actions::beginning;
pub(super) use combat::attack_player;
pub(super) use damage_life::damage_to_opponent;
pub(super) use intervening::intervening;
use intervening::{gate_reject, gated};
pub(super) use zones::{leave_destination, put_into_exile};

/// CR 603.2: the trigger forms the typed rows read, and the fields each
/// reads. A trigger outside them, or printing a field its form does not
/// read (a controller, occurrence, phase or cause qualifier), takes no
/// typed row and rejects at that field unless an object or player row
/// holds it, so no row ever drops a printed qualifier.
///
/// | Trigger | Fields read |
/// | --- | --- |
/// | `attacks` | `what`, `whom`, at most one of `alone`, `grouping`, `alongside` |
/// | `attacks-and-isnt-blocked` | `what` |
/// | `player-attacks` | `who`, `per`, `with`, `count`, `whom`, `whomPermanents`, `whomGrouping` |
/// | `you-attack` | (none) |
/// | `cast` | `who`, `what`, `from`, `notFrom` |
/// | `copy` | `who`, `what` |
/// | `plays` | `who`, `what`, `from`, `notFrom` |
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
        T::Attacks(attack) if attack.grouping.is_some() => {
            reads(&["what", "grouping", "groupSize", "whom"])?;
            combat::grouped_attackers(&attack.what)?;
        }
        T::Attacks(attack) if attack.alongside.is_some() => {
            reads(&["what", "alongside"])?;
            if !crate::references::names_source(&attack.what) {
                return Err(trigger_field(name, "what"));
            }
        }
        T::Attacks(attack) => {
            reads(&["what", "alone", "whom"])?;
            shaped(&attack.what, Shape::Attacker)?;
        }
        T::AttacksAndIsntBlocked(attack) => {
            reads(&["what", "grouping", "whom"])?;
            match attack.grouping {
                Some(_) => drop(combat::grouped_attackers(&attack.what)?),
                None => shaped(&attack.what, Shape::Attacker)?,
            }
        }
        T::IsAttacked(_) => reads(&["who"])?,
        T::YouAttack(_) => reads(&[])?,
        T::PlayerAttacks(_) => reads(&[
            "who",
            "per",
            "with",
            "count",
            "whom",
            "whomPermanents",
            "whomGrouping",
        ])?,
        T::Copy(copy) => {
            reads(&["who", "what"])?;
            selector(&copy.who).ok_or_else(|| trigger_field(name, "who"))?;
        }
        T::Cast(cast) => {
            reads(&["who", "what", "from", "notFrom"])?;
            cast_operands(cast)?;
        }
        T::Plays(plays) => {
            reads(&["who", "what", "from", "notFrom"])?;
            selector(&plays.who).ok_or_else(|| trigger_field(name, "who"))?;
        }
        T::Draws(draw) => {
            reads(&["who"])?;
            player_match(&draw.who).ok_or_else(|| trigger_field(name, "who"))?;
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
        T::PutIntoZone(put) => {
            reads(&["what", "from", "to"])?;
            leave_destination(put).ok_or_else(|| trigger_field(name, "to"))?;
            object(&put.what)?;
        }
        T::Dies(dies) => {
            reads(&["what"])?;
            object(&dies.what)?;
        }
        T::BecomesClassLevel(change) => {
            reads(&["what", "level"])?;
            if !crate::references::names_source(&change.what) {
                return Err(trigger_field(name, "what"));
            }
        }
        T::BecomesStatus(change) => {
            reads(&["what", "status"])?;
            object(&change.what)?;
        }
        T::Variant34(action) => {
            reads(&["what"])?;
            object(&action.what)?;
        }
        T::Exerts(exert) => {
            reads(&["who", "what"])?;
            object(&exert.what)?;
        }
        T::Variant25(tapped) => {
            reads(&["what"])?;
            object(&tapped.what)?;
        }
        T::Variant33(change) => {
            reads(&["what"])?;
            object(&change.what)?;
        }
        T::Transforms(change) => {
            reads(&["what", "into"])?;
            object(&change.what)?;
        }
        T::AnyOf(_) => reads(&["events"])?,
        T::UnlocksDoor(_) => reads(&["who", "door"])?,
        _ => return Err(trigger_field(name, "unlowered")),
    }
    Ok(())
}

/// The kind of an object event an alternative names (CR 603.2).
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Enters(Option<kir::HistoryZone>),
    Dies,
    Attacks,
    Leaves,
    LeavesWithoutDying,
    /// CR 603.6c: "is put into [zone] from the battlefield".
    LeavesTo(kir::HistoryZone),
    Blocks,
}

impl Kind {
    fn event(self, object: Pred) -> EventPattern {
        match self {
            Self::Enters(from) => EventPattern::Enters {
                object,
                from,
                created: false,
            },
            Self::Dies => EventPattern::Dies { object },
            Self::Attacks => EventPattern::Attacks {
                attacker: object,
                defender: None,
            },
            Self::Leaves => EventPattern::LeavesBattlefield {
                object,
                without_dying: false,
                to: None,
            },
            Self::LeavesWithoutDying => EventPattern::LeavesBattlefield {
                object,
                without_dying: true,
                to: None,
            },
            Self::LeavesTo(zone) => EventPattern::LeavesBattlefield {
                object,
                without_dying: false,
                to: Some(zone),
            },
            Self::Blocks => EventPattern::Blocks {
                blocker: object,
                attackers: None,
            },
        }
    }
}

fn only(event: &ast::Trigger, read: &[&str]) -> bool {
    event.first_unread_field(read).is_none()
}

fn unbound() -> Failure {
    unsupported(
        "abilities.trigger",
        "unsupported complete event/source/other/alternative trigger binding",
    )
}

/// The three tiers, in order.
fn tiers(
    trigger: &ast::Trigger,
    attached: Option<EventPattern>,
    typed: Result<EventPattern, Failure>,
    general: impl FnOnce() -> Result<Option<EventPattern>, Failure>,
) -> Result<EventPattern, Failure> {
    if typed_fields(trigger).is_ok()
        && let Some(event) = attached
    {
        return Ok(event);
    }
    let typed = typed_fields(trigger).and(typed);
    if typed.is_ok() {
        return typed;
    }
    general()?.map_or(typed, Ok)
}

/// CR 603.2c, 603.6c, 509.3a: one alternative of an any-of event, read
/// as the object event the alternatives share.
fn alternative(card: &Card<'_>, event: &ast::Trigger) -> Result<Option<(Kind, Pred)>, Failure> {
    use ast::Trigger as T;
    let mut status = None;
    let mut owner = None;
    let (kind, what) = match event {
        T::Enters(enters)
            if only(event, &["what", "from", "tapped", "untapped"])
                && !(enters.tapped.is_some() && enters.untapped.is_some()) =>
        {
            // CR 110.5b, 603.6a: "enters tapped" and "enters untapped"
            // read the entrant's status in the facts its entry is
            // matched on, so a later tap or untap changes neither.
            status = enters
                .tapped
                .map(|_| Atom::Tapped)
                .or(enters.untapped.map(|_| Atom::Untapped));
            let from = match enters.from.as_deref() {
                None => None,
                Some(zone) => {
                    let Some(origin) = rules::cast_origin(zone).filter(|z| z.is_entry_origin())
                    else {
                        return Ok(None);
                    };
                    Some(origin)
                }
            };
            (Kind::Enters(from), &enters.what)
        }
        T::Dies(died) if only(event, &["what"]) => (Kind::Dies, &died.what),
        T::Attacks(attack) if only(event, &["what"]) => (Kind::Attacks, &attack.what),
        // CR 702.134c observes a mentor ability resolving.
        T::Recipient(recipient) if recipient.trigger == ast::TriggerRecipientTrigger::Mentors => {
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
        T::PutIntoZone(put) if only(event, &["what", "from", "to"]) => {
            let Some(zone) = leave_destination(put) else {
                return Ok(None);
            };
            (Kind::LeavesTo(zone), &put.what)
        }
        T::PutIntoGraveyard(put) if only(event, &["what", "from", "to"]) => {
            let ast::ZoneRef {
                zone: ast::Zone::Graveyard,
                position: None,
                depth: None,
                owner: Some(whose),
            } = &*put.to
            else {
                return Ok(None);
            };
            if !matches!(
                *put.from,
                ast::TriggerPutIntoGraveyardFrom::Zone(ast::Zone::Battlefield)
            ) {
                return Ok(None);
            }
            if !matches!(**whose, GraveyardOwner::Any) {
                let Some(atom) = zones::graveyard_owner(whose) else {
                    return Ok(None);
                };
                owner = Some(atom);
            }
            (Kind::Dies, &put.what)
        }
        _ => return Ok(None),
    };
    let mut object = subject(card, what)?;
    object.0.extend(status);
    object.0.extend(owner);
    Ok(Some((kind, object)))
}

fn single(card: &Card<'_>, event: &ast::Trigger) -> Result<Option<EventPattern>, Failure> {
    Ok(alternative(card, event)?.map(|(kind, object)| kind.event(object)))
}

/// CR 603.2c: account for and lower each printed branch using the same
/// event rules as a standalone trigger.
fn any_of(
    card: &Card<'_>,
    trigger: &ast::Trigger,
    any: &ast::TriggerAnyOf,
) -> Result<EventPattern, Failure> {
    use ast::Trigger as T;
    tiers(trigger, None, Err(unbound()), || {
        if !only(trigger, &["events"]) || any.events.len() < 2 {
            return Ok(None);
        }
        // An entry status beside another event is not read yet.
        for (index, event) in any.events.iter().enumerate() {
            if let T::Enters(enters) = event
                && (enters.tapped.is_some() || enters.untapped.is_some())
            {
                let field = if enters.tapped.is_some() {
                    "tapped"
                } else {
                    "untapped"
                };
                let mut failure = trigger_field(event.tag(), field);
                failure.path = format!("abilities.trigger.events[{index}].{}", failure.path);
                return Err(failure);
            }
        }
        // Same-kind object alternatives are one predicate, preserving a
        // scalar subject and the exact role of that primitive event.
        let object_alternatives = any
            .events
            .iter()
            .map(|event| alternative(card, event))
            .collect::<Result<Option<Vec<_>>, _>>()?;
        if let Some(parts) = object_alternatives {
            let kind = parts[0].0;
            if parts.iter().all(|(candidate, _)| *candidate == kind) {
                let alternatives = parts.into_iter().map(|(_, pred)| pred).collect();
                return Ok(Some(kind.event(Pred(vec![Atom::AnyOf { alternatives }]))));
            }
        }
        // CR 603.2c: a gated branch beside an ungated sibling can't be
        // one trigger with one condition of its occurrence, so the
        // sibling would inherit the gate.
        let mut branches = any.events.iter().enumerate().map(|(index, event)| {
            match event {
                T::EventGated(_) => Err(gate_reject("branch")),
                _ => pattern(card, event).map(|(event, _)| event),
            }
            .map_err(|mut failure| {
                failure.path = format!("abilities.trigger.events[{index}].{}", failure.path);
                failure
            })
        });
        let first = branches.next().expect("at least two alternatives")?;
        branches
            .try_fold(first, |first, second| Ok(event_alternative(first, second?)))
            .map(Some)
    })
}

/// The one event a printed trigger names (CR 603.2), by the tiers in the
/// module documentation, and the condition of its occurrence when the event
/// is printed with "while" ([`gated`]). `trigger` holds no explicit null
/// ([`decode`]).
pub(super) fn pattern(
    card: &Card<'_>,
    trigger: &ast::Trigger,
) -> Result<(EventPattern, Option<kir::Cond>), Failure> {
    use ast::Trigger as T;
    // CR 603.2: "[event] while [condition]" is one event with its condition.
    if let T::EventGated(event) = trigger {
        let (event, gate) = gated(card, event)?;
        return Ok((event, Some(gate)));
    }
    // CR 715.2b: a Saga's final chapter is not an event these rows read.
    if let T::FinalChapterAbility(_) = trigger {
        return Err(unsupported(
            "compose.block",
            "trigger:final-chapter-ability",
        ));
    }
    // CR 701.54a: "you choose a creature as your Ring-bearer" is the Ring
    // tempting you, when that action actually chose a creature.
    if let T::Variant51(t) = trigger
        && t.trigger == ast::TriggerVariant51Trigger::ChoosesRingBearer
        && trigger.first_unread_field(&["who"]).is_none()
        && matches!(t.who.as_ref(), ast::PlayerRef::You(_))
    {
        return Ok((
            EventPattern::KeywordAction {
                subject: kir::ActionSubject::Player(PlayerExpr::you(Context::Triggered)),
                action: kir::KeywordAction::Tempt,
            },
            Some(kir::Cond::Satisfies {
                object: kir::Ref::EventObject {
                    role: kir::EventObjectRole::Chosen,
                },
                filter: Pred(vec![kir::Atom::Type {
                    kind: CardKind::Creature,
                }]),
            }),
        ));
    }
    let name = trigger.tag();
    let you = || PlayerExpr::you(Context::Triggered);
    let none = || Ok(None);
    match trigger {
        T::Cast(cast) => actions::cast(trigger, cast),
        T::Recipient(t) if card_crews(t) => actions::crews(card, trigger, t),
        T::TapsForMana(tapped) => actions::taps_for_mana(card, trigger, tapped),
        T::AddsManaFromAbility(added) => actions::adds_mana(trigger, added),
        T::CounterChange(change) => actions::counter_change(card, trigger, change),
        T::DealsDamage(damage) => damage_life::deals_damage(card, trigger, damage),
        T::Attacks(attack) => combat::attacks(card, trigger, attack),
        T::AttacksAndIsntBlocked(attack) => combat::attacks_unblocked(card, trigger, attack),
        T::IsAttacked(attack) => tiers(trigger, None, combat::attacked(attack), none),
        T::PlayerAttacks(attack) => tiers(
            trigger,
            None,
            typed_fields(trigger).and_then(|()| combat::attack_declaration(attack)),
            none,
        ),
        // CR 508.3d: "whenever you attack" is one declaration of one or
        // more attackers by the ability's controller.
        T::YouAttack(_) => tiers(
            trigger,
            None,
            Ok(EventPattern::AttackDeclaration {
                player: you(),
                attackers: Pred::default(),
                including: None,
                cmp: kir::Cmp::AtLeast,
                count: 1,
                defender: None,
                per_defender: false,
                unblocked: false,
            }),
            none,
        ),
        T::Copy(copy) => tiers(trigger, None, copy_trigger(copy), none),
        T::Plays(plays) => tiers(trigger, None, plays_trigger(plays), none),
        T::Draws(draw) => {
            let typed = player_match(&draw.who)
                .map(|player| EventPattern::Draws { player })
                .ok_or_else(|| trigger_field(name, "who"));
            tiers(trigger, None, typed, none)
        }
        T::Variant37(phase) => actions::phase_begins(card, trigger, phase),
        T::PutIntoGraveyard(put) => zones::put_into_graveyard(card, trigger, put),
        T::PutIntoZone(put) => zones::put_into_zone(card, trigger, put),
        T::LeavesZone(leaves) => zones::leaves_zone(trigger, leaves),
        T::Enters(enters) => zones::enters(card, trigger, enters),
        T::CreatesToken(created) => zones::creates_token(card, trigger, created),
        T::Dies(died) => zones::dies(card, trigger, died),
        T::Variant25(change) => actions::tap_change(card, trigger, change),
        T::BecomesClassLevel(change) => actions::becomes_class_level(trigger, change),
        T::BecomesStatus(change) if change.status == ast::TriggerBecomesStatusStatus::Monstrous => {
            actions::becomes_monstrous(trigger, change)
        }
        T::UnlocksDoor(unlock) => actions::unlocks_door(card, trigger, unlock),
        T::Variant33(change) => actions::turned_face_up_or_mutates(card, trigger, change),
        T::Transforms(change) => actions::transforms(card, trigger, change),
        T::AnyOf(any) => any_of(card, trigger, any),
        T::Leaves(leaves) => zones::leaves(card, trigger, leaves),
        T::Blocks(blocks) => combat::blocks(card, trigger, blocks),
        T::BecomesBlocked(blocked) => combat::becomes_blocked(card, trigger, blocked),
        T::IsDealtDamage(damaged) => damage_life::is_dealt_damage(card, trigger, damaged),
        T::BecomesTarget(targeted) => actions::becomes_target(card, trigger, targeted),
        T::Activate(activated) => actions::activates(trigger, activated),
        T::DamageToPlayerPrevented(prevented) => {
            damage_life::damage_to_player_prevented(trigger, prevented)
        }
        T::PlayerDealtDamage(damaged) => damage_life::player_dealt_damage(trigger, damaged),
        T::GainsLife(gains) => damage_life::life_changes(trigger, &gains.who, |player| {
            EventPattern::GainsLife { player }
        }),
        T::LosesLife(loses) => damage_life::life_changes(trigger, &loses.who, |player| {
            EventPattern::LosesLife { player }
        }),
        T::Sacrifices(sacrificed) => actions::sacrifices(card, trigger, sacrificed),
        T::Discards(discard) => zones::discards(trigger, discard),
        T::Cycle(cycle) => zones::cycles(trigger, cycle),
        // CR 705.2: the player who called the flip is its sole winner or loser.
        T::CoinFlip(flip) => actions::coin_flip(trigger, flip),
        // CR 732.1a: "night becomes day".
        T::DayNightChanges(change) => tiers(trigger, None, Err(unbound()), || {
            if !only(trigger, &["to"]) {
                return Ok(None);
            }
            let to = crate::operands::day_night(change.to);
            Ok(Some(EventPattern::DayNightChanged { to }))
        }),
        T::Mills(mill) => zones::mills(trigger, mill),
        T::Variant34(done) => actions::keyword_action_object(card, trigger, done),
        T::Exerts(exert) => actions::exerts(card, trigger, exert),
        T::Exploits(exploit) => actions::exploits(card, trigger, exploit),
        T::PlayerBecomesTarget(targeted) => actions::player_becomes_target(trigger, targeted),
        T::BecomesAttached(event) => {
            actions::attachment(card, trigger, (&event.what, &event.to), false)
        }
        T::BecomesUnattached(event) => {
            actions::attachment(card, trigger, (&event.what, &event.from), true)
        }
        T::Expends(expends) => actions::expends(trigger, expends),
        T::Recipient(_) => tiers(trigger, None, Err(unbound()), || single(card, trigger)),
        _ if let Some((action, who)) = actions::player_action(trigger) => {
            actions::acts(trigger, action, who)
        }
        _ => tiers(trigger, None, Err(unbound()), none),
    }
    .map(|event| (event, None))
}

/// CR 702.122b, 702.171c: a creature tapped to crew or saddle.
pub(super) fn card_crews(trigger: &ast::TriggerRecipient) -> bool {
    use ast::TriggerRecipientTrigger as T;
    matches!(trigger.trigger, T::Crews | T::Saddles)
}

/// The player an action's event names, if this is an event of one we read.
pub(super) fn acting_player(trigger: &ast::Trigger) -> Option<&ast::PlayerRef> {
    match trigger {
        ast::Trigger::Expends(expends) => Some(&expends.who),
        _ => actions::player_action(trigger).map(|(_, who)| who),
    }
}

fn event_alternative(first: EventPattern, second: EventPattern) -> EventPattern {
    match (first, second) {
        (
            EventPattern::Grouped { pattern: first, by },
            EventPattern::Grouped {
                pattern: second,
                by: other,
            },
        ) if by == other => EventPattern::Grouped {
            pattern: Box::new(event_alternative(*first, *second)),
            by,
        },
        (first, second) => EventPattern::AnyOf {
            first: Box::new(first),
            second: Box::new(second),
        },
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
    if let Ok((pattern, _)) = pattern(card, trigger) {
        for zone in pattern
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

/// The event actor or recipient (CR 109.5, 102.3, 303.4m).
fn player_match(who: &ast::PlayerRef) -> Option<PlayerExpr> {
    match who {
        ast::PlayerRef::EnchantedPlayer(_) => Some(PlayerExpr::Is {
            who: kir::Ref::AttachedPlayer,
        }),
        ast::PlayerRef::You(_) => Some(PlayerExpr::you(Context::Triggered)),
        ast::PlayerRef::AnOpponent(_) => Some(PlayerExpr::opponents(Context::Triggered)),
        ast::PlayerRef::APlayer(_) => Some(PlayerExpr::EachPlayer),
        // CR 102.2–3: each other player is an opponent in this game's
        // free-for-all seating.
        who if another_player(who) => Some(PlayerExpr::opponents(Context::Triggered)),
        other => crate::operands::chosen_player(other, true),
    }
}

/// "Another player": any player but you.
pub(super) fn another_player(who: &ast::PlayerRef) -> bool {
    matches!(who, ast::PlayerRef::Filtered(who)
        if who.random.is_none()
            && matches!(*who.base, ast::PlayerRef::APlayer(_))
            && crate::operands::player_filter_fields(&who.filter) == ["otherThan"]
            && matches!(who.filter.other_than.as_deref(), Some(ast::PlayerRef::You(_))))
}

/// CR 603.2c: “one or more” observes one simultaneous publication.
fn group_if_needed(pattern: EventPattern, grouped: bool) -> EventPattern {
    if grouped {
        EventPattern::Grouped {
            pattern: Box::new(pattern),
            by: kir::EventGroupBy::Event,
        }
    } else {
        pattern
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
            crate::operands::lower_linked_event_filter(&f.filter)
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
