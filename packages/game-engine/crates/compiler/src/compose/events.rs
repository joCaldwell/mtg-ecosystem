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
use super::*;
use crate::operands::one_filter as one;
use ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner as GraveyardOwner;

/// CR 603.2: the trigger forms the typed rows read, and the fields each
/// reads. A trigger outside them, or printing a field its form does not
/// read (a controller, occurrence, phase or cause qualifier), takes no
/// typed row and rejects at that field unless an object or player row
/// holds it, so no row ever drops a printed qualifier.
///
/// | Trigger | Fields read |
/// | --- | --- |
/// | `deals-damage` | `what`, `combat`, `to` (required), `grouping` |
/// | `attacks` | `what`, at most one of `whom`, `alone`, `grouping`, `alongside` |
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
        T::DealsDamage(damage) => {
            reads(&["what", "combat", "to", "grouping"])?;
            damage
                .to
                .as_ref()
                .ok_or_else(|| trigger_field(name, "to"))?;
            shaped(&damage.what, Shape::Damage)?;
        }
        T::Attacks(attack) if attack.grouping.is_some() => {
            reads(&["what", "grouping"])?;
            grouped_attackers(&attack.what)?;
        }
        T::Attacks(attack) if attack.alongside.is_some() => {
            reads(&["what", "alongside"])?;
            if !crate::references::names_source(&attack.what) {
                return Err(trigger_field(name, "what"));
            }
        }
        T::Attacks(attack) => {
            if attack.alone == Some(true) {
                reads(&["what", "alone"])?;
            } else {
                reads(&["what", "whom"])?;
            }
            shaped(&attack.what, Shape::Attacker)?;
        }
        T::AttacksAndIsntBlocked(attack) => {
            reads(&["what"])?;
            shaped(&attack.what, Shape::Attacker)?;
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

/// CR 508.3a–e: the player test for a directly attacked seat.
pub(super) fn attack_player(whom: &ast::PlayerRef) -> Option<kir::AttackPlayerTest> {
    use ast::PlayerRef as P;
    use kir::AttackPlayerTest as Test;
    let players = |who| Test::Player { who };
    match whom {
        P::Filtered(who) if who.random.is_none() && matches!(*who.base, P::APlayer(_)) => {
            match crate::operands::player_filter_fields(&who.filter).as_slice() {
                ["lifeTotal"]
                    if matches!(who.filter.life_total.as_deref(),
                    Some(ast::Comparison { op: ast::ComparisonOp::Eq, value })
                        if matches!(value.as_ref(), ast::Amount::LifeTotalExtremum(x)
                            if x.extremum == ast::AmountAttributeExtremumExtremum::Maximum
                            && matches!(*x.among, P::EachPlayer(_)))) =>
                {
                    Some(Test::MostLife)
                }
                _ => player_match(whom).map(players),
            }
        }
        _ => player_match(whom).map(players),
    }
}

fn attack_planeswalker(
    what: &ast::ObjectRef,
    trigger: &str,
    field: &str,
) -> Result<PlayerExpr, Failure> {
    attacked_planeswalker(what, &PlayerExpr::you(Context::Triggered), |suffix| {
        trigger_field(trigger, &format!("{field}{suffix}"))
    })
}

fn creature_attack_defender(
    whom: &[ast::AmountCounterCountOn],
) -> Result<kir::AttackDefenderTest, Failure> {
    use ast::AmountCounterCountOn as Destination;
    let reject = || trigger_field("attacks", "whom");
    let mut result = kir::AttackDefenderTest::default();
    if whom.is_empty() {
        return Err(reject());
    }
    for entry in whom {
        match entry {
            Destination::PlayerRef(who) if result.player.is_none() => {
                result.player = Some(attack_player(who).ok_or_else(reject)?);
            }
            Destination::ObjectRef(what) if result.planeswalker_controller.is_none() => {
                result.planeswalker_controller =
                    Some(attack_planeswalker(what, "attacks", "whom")?);
            }
            _ => return Err(reject()),
        }
    }
    Ok(result)
}

fn attacked(attack: &ast::TriggerIsAttacked) -> Result<EventPattern, Failure> {
    let player = attack_player(&attack.who).ok_or_else(|| trigger_field("is-attacked", "who"))?;
    Ok(EventPattern::AttackDeclaration {
        player: PlayerExpr::EachPlayer,
        attackers: Pred::default(),
        including: None,
        cmp: kir::Cmp::AtLeast,
        count: 1,
        defender: Some(kir::AttackDefenderTest {
            player: Some(player),
            planeswalker_controller: None,
        }),
        per_defender: true,
    })
}

/// CR 508.1k/m, 603.2c: one or more matching members of the entire
/// declaration. The singular count belongs to the member filter.
fn grouped_attackers(what: &ast::ObjectRef) -> Result<&ast::ObjectFilter, Failure> {
    if let ast::ObjectRef::Filter(subject) = what
        && let ast::ObjectRefFilter {
            filter,
            count,
            up_to: None,
            group_constraints: None,
            random: None,
        } = subject.as_ref()
        && crate::operands::fixed_count(count) == Some(1)
        && (filter.types.is_some() || filter.subtypes.is_some())
        && crate::operands::present_fields(filter)
            .iter()
            .all(|field| matches!(*field, "types" | "subtypes" | "control" | "non_token"))
    {
        return Ok(filter);
    }
    Err(trigger_field("attacks", "what"))
}

/// CR 508.3c–e and 603.2c: count matching members of a completed declaration,
/// together or by exact destination as printed. The singular attacker form
/// can instead fire independently for each matching attacker.
fn attack_declaration(attack: &ast::TriggerPlayerAttacks) -> Result<EventPattern, Failure> {
    let trigger = "player-attacks";
    let reject = |field| trigger_field(trigger, field);
    let player = player_match(&attack.who).ok_or_else(|| reject("who"))?;
    let mut attackers = attack
        .with
        .as_deref()
        .map(crate::operands::lower_event_filter)
        .transpose()?
        .unwrap_or_default();
    let direct = attack
        .whom
        .as_deref()
        .map(|whom| attack_player(whom).ok_or_else(|| reject("whom")))
        .transpose()?;
    let planeswalker = attack
        .whom_permanents
        .as_deref()
        .map(|what| attack_planeswalker(what, trigger, "whomPermanents"))
        .transpose()?;
    let defender =
        (direct.is_some() || planeswalker.is_some()).then_some(kir::AttackDefenderTest {
            player: direct,
            planeswalker_controller: planeswalker,
        });
    if attack.per == ast::TriggerPlayerAttacksPer::Attacker {
        if attack.count.is_some() {
            return Err(reject("count"));
        }
        if attack.whom_grouping.is_some() {
            return Err(reject("whomGrouping"));
        }
        if attack.with.is_none() {
            return Err(reject("with"));
        }
        if player != PlayerExpr::EachPlayer {
            attackers.0.push(Atom::ControlledBy { player });
        }
        return Ok(EventPattern::Attacks {
            attacker: attackers,
            defender,
        });
    }
    if defender.is_none() && attack.whom_grouping.is_some() {
        return Err(reject("whomGrouping"));
    }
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
        including: None,
        cmp,
        count,
        per_defender: defender.is_some() && attack.whom_grouping.is_none(),
        defender,
    })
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
            Self::Blocks => EventPattern::Blocks { blocker: object },
        }
    }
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
            ast::ObjectRef::This(_) if crate::references::names_source(targets) => Some(None),
            other => one(other).map(Some),
        };
        if let Some(target) = target {
            let target = target.map(lower_event_filter).transpose()?;
            let mut what = what.clone();
            what.targets = None;
            let mut stripped = (**cast).clone();
            stripped.what = Box::new(ast::TriggerCastWhat::ObjectFilter(what));
            let (mut event, _) = pattern(card, &T::Cast(Box::new(stripped)))?;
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
            return Ok((event, None));
        }
    }
    // CR 702.122b. The recipient is the source of the paid ability.
    if let T::Recipient(t) = trigger
        && t.trigger == ast::TriggerRecipientTrigger::Crews
    {
        if let Some(field) = trigger.first_unread_field(&["what", "recipient"]) {
            return Err(trigger_field("crews", field));
        }
        let source = lower_event_filter(
            one(&t.recipient).ok_or_else(|| trigger_field("crews", "recipient"))?,
        )?;
        return Ok((
            EventPattern::BecomesTapped {
                object: subject(card, &t.what)?,
                activator: None,
                produced: None,
                any_ability: false,
                untapped: false,
                payment: Some(mtg_contracts::kir::TapPayment {
                    keyword: mtg_contracts::ActivationKeyword::Crew,
                    source,
                }),
            },
            None,
        ));
    }
    if let T::TapsForMana(tapped) = trigger {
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
                Some(kir::ProducedType::SourceChosen {})
            }
            _ => return Err(fail("producingChosenColor")),
        };
        let object = match tapped.what.as_ref() {
            what if crate::references::names_source(what) => Pred::source(),
            ast::ObjectRef::Variant29(host) => attached_host(card, host)?,
            what => {
                let printed = one(what).ok_or_else(|| fail("what"))?;
                let mut plain = printed.clone();
                let relation = shared_value(printed, &mut plain, |operand| {
                    if super::linked_exile::read(operand) {
                        Ok(SetExpr::LinkedExile {
                            filter: kir::Pred::default(),
                        })
                    } else {
                        Err(fail("characteristicRelations"))
                    }
                })?;
                let mut pred = lower_event_filter(&plain)?;
                pred.0.extend(relation);
                pred
            }
        };
        let activator = match tapped.who.as_deref() {
            Some(who) => player_match(who).ok_or_else(|| fail("who"))?,
            None => PlayerExpr::EachPlayer,
        };
        return Ok((
            EventPattern::BecomesTapped {
                object,
                activator: Some(activator),
                produced,
                any_ability: false,
                payment: None,
                untapped: false,
            },
            None,
        ));
    }
    // CR 605.1b: "Whenever a land's ability causes you to add one or more
    // mana of the chosen color".
    if let T::AddsManaFromAbility(added) = trigger {
        let fail = |field| trigger_field("adds-mana-from-ability", field);
        if let Some(field) =
            trigger.first_unread_field(&["who", "abilitySource", "color", "quantity"])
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
        return Ok((
            EventPattern::BecomesTapped {
                object: lower_event_filter(source)?,
                activator: Some(player_match(&added.who).ok_or_else(|| fail("who"))?),
                produced: Some(kir::ProducedType::SourceChosen {}),
                any_ability: true,
                payment: None,
                untapped: false,
            },
            None,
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
                    let Some(atom) = graveyard_owner(whose) else {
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
    };
    let single = |event: &ast::Trigger| -> Result<Option<EventPattern>, Failure> {
        Ok(alternative(event)?.map(|(kind, object)| kind.event(object)))
    };
    match trigger {
        T::CounterChange(change) => tiers(None, Err(unbound()), &|| {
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
            let CounterChangeRecipient::CounterChangeSingleRecipient(recipient) = &*change.on
            else {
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
                Some(ast::PlayerRef::You(_)) => Some(you()),
                Some(ast::PlayerRef::AnOpponent(_)) => {
                    Some(PlayerExpr::opponents(Context::Triggered))
                }
                _ => return Err(trigger_field(name, "by")),
            };
            Ok(Some(EventPattern::CountersPlaced {
                object,
                counter,
                placer,
                per_counter,
            }))
        }),
        T::DealsDamage(damage)
            if (damage.grouping.is_some() || damage.recipients.is_some())
                && only(trigger, &["what", "combat", "to", "grouping", "recipients"])
                && damage.combat != Some(false) =>
        {
            grouped_damage(
                card,
                damage,
                if damage.recipients.is_some() {
                    kir::EventGroupBy::Event
                } else {
                    kir::EventGroupBy::Recipient
                },
            )
        }
        T::DealsDamage(damage)
            if damage.to.is_none()
                && damage.combat != Some(false)
                && only(trigger, &["what", "combat"]) =>
        {
            grouped_damage(card, damage, kir::EventGroupBy::Source)
        }
        T::DealsDamage(damage)
            if only(trigger, &["what", "combat", "to"])
                && damage.combat != Some(false)
                && matches!(
                    damage.to.as_deref(),
                    Some(ast::TriggerDealsDamageTo::ObjectRef(_))
                ) =>
        {
            let Some(ast::TriggerDealsDamageTo::ObjectRef(to)) = damage.to.as_deref() else {
                unreachable!("object recipient checked");
            };
            let to = one(to).ok_or_else(|| trigger_field("deals-damage", "to"))?;
            let source = subject(card, &damage.what)?;
            let combat = damage.combat == Some(true);
            // CR 120.3, 603.2c: "a player or planeswalker" is either recipient;
            // each damaged recipient is its own occurrence. Other `or_player`
            // filters (battle, extra fields) keep their refusal below.
            let mut walker = to.clone();
            walker.or_player = None;
            if to.or_player == Some(true)
                && crate::operands::present_fields(&walker) == ["types"]
                && matches!(walker.types.as_deref(), Some([kind]) if kind == "planeswalker")
            {
                let damage = |recipient, permanent_recipient| EventPattern::DealsDamage {
                    source: source.clone(),
                    combat,
                    recipient,
                    permanent_recipient,
                };
                let first = Box::new(damage(Some(PlayerExpr::EachPlayer), None));
                let second = Box::new(damage(None, Some(lower_event_filter(&walker)?)));
                return Ok((EventPattern::AnyOf { first, second }, None));
            }
            Ok(EventPattern::DealsDamage {
                source,
                combat,
                recipient: None,
                permanent_recipient: Some(lower_event_filter(to)?),
            })
        }
        T::DealsDamage(damage) => {
            if let Some(ast::TriggerDealsDamageTo::PlayerRef(player)) = damage.to.as_deref()
                && matches!(**player, ast::PlayerRef::EnchantedPlayer(_))
                && only(trigger, &["what", "combat", "to"])
                && damage.combat != Some(false)
            {
                let recipient = player_match(player).ok_or_else(|| trigger_field(name, "to"))?;
                let event = EventPattern::DealsDamage {
                    source: subject(card, &damage.what)?,
                    combat: damage.combat == Some(true),
                    recipient: Some(recipient),
                    permanent_recipient: None,
                };
                return Ok((event, None));
            }
            let to_any = matches!(damage.to.as_deref(), Some(ast::TriggerDealsDamageTo::Any));
            let to_opponent = damage_to_opponent(damage);
            let to_one_player = to_any && damage.grouping.is_none() && damage.recipients.is_none();
            let combat_any = damage.combat == Some(true) && to_one_player;
            let what = shaped(&damage.what, Shape::Damage);
            // CR 120.3a, 603.2: a source dealing damage to a player
            // supplies that player and the recorded damage amount.
            let source_damage =
                damage.combat.is_none() && to_one_player && matches!(what, Ok(Subject::Source));
            let typed = if combat_any || source_damage || to_opponent {
                what.and_then(|what| {
                    Ok(EventPattern::DealsDamage {
                        source: lower_damage_subject(card, &what, to_opponent && damage.combat == Some(true))?,
                        combat: damage.combat == Some(true),
                        recipient: Some(if to_opponent {
                            PlayerExpr::opponents(Context::Triggered)
                        } else {
                            PlayerExpr::EachPlayer
                        }),
                        permanent_recipient: None,
                    })
                })
            } else {
                Err(unbound())
            };
            tiers(None, typed, &|| {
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
                    recipient: Some(PlayerExpr::EachPlayer),
                    permanent_recipient: None,
                }))
            })
        }
        // CR 508.3a, 603.2c: one declaration across all destinations.
        // An explicitly required source is separate from the other attackers.
        T::Attacks(attack) if attack.grouping.is_some() || attack.alongside.is_some() => {
            typed_fields(trigger)?;
            let (filter, count, including) = if let Some(others) = &attack.alongside {
                let reject = || trigger_field(name, "alongside");
                let mut shape = (*others.filter).clone();
                if shape.other.take() != Some(true)
                    || !Shape::Attacker.holds(&shape)
                    || others.count.op != ast::ComparisonOp::Ge
                {
                    return Err(reject());
                }
                let (_, value) = control::compare_fixed(&others.count)?;
                let count = value.to_u32().filter(|n| *n > 0).ok_or_else(reject)?;
                (others.filter.as_ref(), count, Some(Pred::source()))
            } else {
                (grouped_attackers(&attack.what)?, 1, None)
            };
            Ok(EventPattern::AttackDeclaration {
                player: PlayerExpr::EachPlayer,
                attackers: lower_event_filter(filter)?,
                including,
                cmp: kir::Cmp::AtLeast,
                count,
                defender: None,
                per_defender: false,
            })
        }
        // CR 506.5, 508.3a: only one attacker in the whole declaration.
        // A qualified attack must never fall back to an ordinary attack.
        T::Attacks(attack) if attack.alone.is_some() => {
            typed_fields(trigger)?;
            let what = shaped(&attack.what, Shape::Attacker)?;
            let attacker = lower_attack_subject(card, &what)?;
            if !matches!(attacker.0.as_slice(), [Atom::Type { kind: CardKind::Creature }, Atom::ControlledBy { player }] if player.is_you()) {
                return Err(trigger_field(name, "what"));
            }
            Ok(EventPattern::AttacksAlone { attacker })
        }
        T::Attacks(attack) => {
            let what = shaped(&attack.what, Shape::Attacker);
            let defender = attack
                .whom
                .as_deref()
                .map(creature_attack_defender)
                .transpose()?;
            let typed = what.and_then(|what| {
                Ok(EventPattern::Attacks {
                    attacker: lower_attack_subject(card, &what)?,
                    defender,
                })
            });
            tiers(None, typed, &|| single(trigger))
        }
        T::AttacksAndIsntBlocked(attack) => {
            let typed = shaped(&attack.what, Shape::Attacker).and_then(|what| {
                Ok(EventPattern::AttacksUnblocked {
                    attacker: lower_attack_subject(card, &what)?,
                })
            });
            tiers(None, typed, &none)
        }
        T::IsAttacked(attack) => tiers(None, attacked(attack), &none),
        T::PlayerAttacks(attack) => tiers(
            None,
            typed_fields(trigger).and_then(|()| attack_declaration(attack)),
            &none,
        ),
        // CR 508.3d: "whenever you attack" is one declaration of one or
        // more attackers by the ability's controller.
        T::YouAttack(_) => tiers(
            None,
            Ok(EventPattern::AttackDeclaration {
                player: you(),
                attackers: Pred::default(),
                including: None,
                cmp: kir::Cmp::AtLeast,
                count: 1,
                defender: None,
                per_defender: false,
            }),
            &none,
        ),
        T::Cast(cast) => tiers(None, cast_trigger(cast, Context::Triggered), &none),
        T::Copy(copy) => tiers(None, copy_trigger(copy), &none),
        T::Plays(plays) => tiers(None, plays_trigger(plays), &none),
        T::Draws(draw) => {
            let typed = player_match(&draw.who).map(|player| EventPattern::Draws { player }).ok_or_else(|| trigger_field(name, "who"));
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
                // CR 505.1a: the main phase before combat, and every main
                // phase after it. CR 505.1b: the turn's second main phase.
                ast::PhaseName::PrecombatMain => Ok(BeginningStep::PrecombatMain),
                ast::PhaseName::PostcombatMain => Ok(BeginningStep::PostcombatMain),
                ast::PhaseName::SecondMain => Ok(BeginningStep::SecondMain),
                _ => Err(unsupported(
                    "abilities.trigger.phase",
                    "unsupported beginning step",
                )),
            };
            let typed = step.and_then(|step| {
                use ast::TriggerVariant37Whose::TurnOwner as Whose;
                let active = match *phase.whose {
                    ast::TriggerVariant37Whose::PlayerRef(ref who) if matches!(**who, ast::PlayerRef::EnchantedPlayer(_)) =>
                        player_match(who).ok_or_else(|| trigger_field(name, "whose"))?,
                    Whose(ast::TurnOwner::Your) => you(),
                    Whose(ast::TurnOwner::EachPlayer) => PlayerExpr::EachPlayer,
                    Whose(ast::TurnOwner::EachOpponent) => {
                        PlayerExpr::opponents(Context::Triggered)
                    }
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
        // CR 603.6c: "from anywhere" uses the destination even when the
        // card came from the battlefield. An explicit exclusion narrows it.
        T::PutIntoGraveyard(put)
            if put.not_from.is_some()
                || matches!(*put.from, ast::TriggerPutIntoGraveyardFrom::Anywhere) =>
        {
            tiers(None, Err(unbound()), &|| {
                let not_from = match put.not_from.as_deref() {
                    None => None,
                    Some(ast::ZoneRef {
                        zone: ast::Zone::Battlefield,
                        position: None,
                        depth: None,
                        owner: None,
                    }) => Some(kir::HistoryZone::Battlefield),
                    _ => return moves_reject("notFrom"),
                };
                if !matches!(*put.from, ast::TriggerPutIntoGraveyardFrom::Anywhere) {
                    return moves_reject("from");
                }
                let unread = trigger.first_unread_field(&["what", "from", "to", "notFrom", "grouping"]);
                let mut object = moved_card(&put.what, unread)?;
                // "Your graveyard" is a zone the move itself names.
                let mut destination = put.to.as_ref().clone();
                if matches!(destination.owner.as_deref(), Some(GraveyardOwner::AnOpponent)) {
                    object.0.extend(destination.owner.take().as_deref().and_then(graveyard_owner));
                }
                let Some(to) = rules::cast_origin(&destination).filter(|to| to.is_graveyard()) else {
                    return moves_reject("to");
                };
                if put.grouping.is_some() && not_from.is_some() {
                    return moves_reject("notFrom");
                }
                Ok(Some(group_if_needed(EventPattern::Moves {
                    object,
                    from: None,
                    not_from,
                    to: Some(to),
                }, put.grouping.is_some())))
            })
        }
        T::PutIntoGraveyard(_) => tiers(None, Err(unbound()), &|| single(trigger)),
        T::PutIntoZone(_) => tiers(None, Err(unbound()), &|| single(trigger)),
        // CR 603.10a: "a card leaves your graveyard".
        T::LeavesZone(leaves) => tiers(None, Err(unbound()), &|| {
            let from = rules::cast_origin(&leaves.from).filter(|from| from.is_graveyard());
            if from.is_none() {
                return moves_reject("from");
            }
            let unread = trigger.first_unread_field(&["what", "from", "grouping"]);
            Ok(Some(group_if_needed(EventPattern::Moves {
                object: moved_card(&leaves.what, unread)?,
                from,
                not_from: None,
                to: None,
            }, leaves.grouping.is_some())))
        }),
        T::Enters(enters) if enters.grouping.is_some() && only(trigger, &["what", "grouping"]) => {
            Ok(group_if_needed(EventPattern::Enters {
                from: None,
                object: subject(card, &enters.what)?,
                created: false,
            }, true))
        }
        // CR 111.2, 701.7a: the creator owns each token it creates, and the
        // token enters at once, so "you create a [filtered] token" is the
        // creation of a token you own (never a resolving spell copy, CR
        // 111.13); "one or more" groups one create event (608.2f).
        T::CreatesToken(created) => tiers(None, Err(unbound()), &|| {
            let reject = |detail: &str| {
                Err(unsupported(
                    "compose.block",
                    format!("trigger:creates-token:{detail}"),
                ))
            };
            if let Some(field) = trigger.first_unread_field(&["who", "what", "grouping"]) {
                return reject(field);
            }
            if !matches!(created.who.as_ref(), ast::PlayerRef::You(_)) {
                return reject("who");
            }
            if !matches!(created.what.as_ref(), ast::ObjectRef::Filter(_)) {
                return reject("what");
            }
            let mut object = subject(card, &created.what)?;
            if !object.0.contains(&Atom::Token) {
                object.0.push(Atom::Token);
            }
            object.0.push(Atom::OwnedBy { player: you() });
            Ok(Some(group_if_needed(
                EventPattern::Enters {
                    from: None,
                    object,
                    created: true,
                },
                created.grouping.is_some(),
            )))
        }),
        T::Enters(enters) => {
            let what = object(&enters.what);
            let attached = match what {
                Some(what) if plain(&what, "land", ast::ObjectFilterControl::You) => {
                    Some(EventPattern::controlled_land_enters())
                }
                _ => None,
            };
            let typed = match &what {
                Some(Subject::Source) => Ok(EventPattern::self_enters()),
                Some(what) if is_other_creature(what) => Ok(EventPattern::other_creature_enters()),
                _ => Err(unbound()),
            };
            tiers(attached, typed, &|| single(trigger))
        }
        T::Dies(died) => {
            let what = object(&died.what);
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
                Some(Subject::Source) => Ok(EventPattern::self_dies()),
                Some(Subject::Host(host)) => {
                    attached_host(card, host).map(|object| EventPattern::Dies { object })
                }
                _ => Err(unbound()),
            };
            tiers(None, typed, &|| single(trigger))
        }
        // CR 701.26a-b: a permanent's tap status changes in either direction.
        T::Variant25(change) => {
            let untapped = change.trigger == ast::TriggerVariant25Trigger::BecomesUntapped;
            let attached = match object(&change.what) {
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
            tiers(attached, Err(unbound()), &|| {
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
        T::BecomesClassLevel(change) => tiers(
            None,
            Ok(EventPattern::BecomesStatus {
                object: Pred::source(),
                status: kir::ObjectStatus::ClassLevel(class::level(change.level)?),
            }),
            &none,
        ),
        T::BecomesStatus(change) if change.status == ast::TriggerBecomesStatusStatus::Monstrous => {
            tiers(None, Err(unbound()), &|| {
                if !only(trigger, &["what", "status"])
                    || !matches!(object(&change.what), Some(Subject::Source))
                {
                    return Ok(None);
                }
                Ok(Some(EventPattern::BecomesStatus {
                    object: Pred::source(),
                    status: kir::ObjectStatus::Designated(kir::ObjectDesignation::Monstrous),
                }))
            })
        }
        // CR 709.5h: "When you unlock this door": this half gets its unlocked
        // designation, as the Room enters or later.
        T::UnlocksDoor(unlock) => match card.door {
            Some(half) if matches!(unlock.who.as_ref(), ast::PlayerRef::You(_)) => {
                Ok(EventPattern::BecomesStatus {
                    object: Pred::source(),
                    status: kir::ObjectStatus::Designated(kir::ObjectDesignation::Unlocked {
                        half,
                    }),
                })
            }
            _ => Err(trigger_field(name, "who")),
        },
        T::Variant33(change) => {
            let status = match change.trigger {
                ast::TriggerVariant33Trigger::TurnedFaceUp => kir::ObjectStatus::FaceUp,
                // CR 702.140d: this creature is what a mutating spell merged with.
                ast::TriggerVariant33Trigger::Mutates => kir::ObjectStatus::Mutated,
            };
            let attached = match object(&change.what) {
                Some(Subject::Source) => Some(EventPattern::BecomesStatus {
                    object: Pred::source(),
                    status,
                }),
                _ => None,
            };
            tiers(attached, Err(unbound()), &|| {
                if status != kir::ObjectStatus::FaceUp || !only(trigger, &["what"]) {
                    return Ok(None);
                }
                Ok(Some(EventPattern::BecomesStatus {
                    object: subject(card, &change.what)?,
                    status,
                }))
            })
        }
        // CR 701.27f: tested right after the permanent turned over, so the
        // face an ability names as its own is up whenever it can trigger.
        T::Transforms(change) => tiers(None, Err(unbound()), &|| {
            if !only(trigger, &["what", "into"]) {
                return Ok(None);
            }
            let mut object = subject(card, &change.what)?;
            match change.into.as_deref() {
                Some(ast::TriggerTransformsInto::Filter(into)) => object
                    .0
                    .extend(crate::operands::lower_linked_event_filter(&into.filter)?.0),
                Some(ast::TriggerTransformsInto::Face(_)) if object != Pred::source() => {
                    return Err(trigger_field(name, "into"));
                }
                _ => {}
            }
            Ok(Some(EventPattern::BecomesStatus {
                object,
                status: kir::ObjectStatus::Transformed,
            }))
        }),
        // CR 603.2c: account for and lower each printed branch using the same
        // event rules as a standalone trigger.
        T::AnyOf(any) => tiers(None, Err(unbound()), &|| {
            if !only(trigger, &["events"]) || any.events.len() < 2 {
                return Ok(None);
            }
            // An entry status beside another event is not read yet.
            for (index, event) in any.events.iter().enumerate() {
                if let T::Enters(enters) = event
                    && (enters.tapped.is_some() || enters.untapped.is_some())
                {
                    let field = if enters.tapped.is_some() { "tapped" } else { "untapped" };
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
                .map(alternative)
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
        }),
        // CR 603.6c: this object leaves the battlefield, optionally without
        // dying.
        T::Leaves(leaves) => tiers(None, Err(unbound()), &|| {
            if !only(trigger, &["what", "withoutDying"]) {
                return Ok(None);
            }
            Ok(Some(EventPattern::LeavesBattlefield {
                object: subject(card, &leaves.what)?,
                without_dying: leaves.without_dying.is_some(),
                to: None,
            }))
        }),
        // CR 509.3a, 509.3b: a block or a blocking pair.
        T::Blocks(blocks) => tiers(None, Err(unbound()), &|| {
            lower_blocks(card, trigger, blocks)
        }),
        T::BecomesBlocked(blocked) => tiers(None, Err(unbound()), &|| {
            if let Some(other) = &blocked.by
                && only(trigger, &["what", "by"])
            {
                return Ok(blocking_pair(card, &blocked.what, other)?.map(
                    |(attacker, blocker)| EventPattern::BlockingPair {
                        subject: kir::BlockingSubject::Attacker,
                        attacker,
                        blocker,
                    },
                ));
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
                Some(ast::ObjectFilterControl::Opponent) => {
                    PlayerExpr::opponents(Context::Triggered)
                }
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
        // CR 602.2, 605.1a: a player activates an ability of a filtered
        // source. A source "on the battlefield", a permanent (CR 110.1) or
        // a typed source with no zone and no "card" or "source" (CR 109.2)
        // is matched there; otherwise every zone matches.
        T::Activate(activated) => tiers(None, Err(unbound()), &|| {
            if let Some(field) = trigger.first_unread_field(&["who", "what"]) {
                return activate_reject(field);
            }
            let Some(player) = player_match(&activated.who) else {
                return activate_reject("who");
            };
            let what = &activated.what;
            if what.cls != Some(ast::ObjectFilterCls::Ability)
                || present_fields(what)
                    .iter()
                    .any(|field| !["cls", "ability_source", "mana_ability"].contains(field))
            {
                return activate_reject("what");
            }
            // A mana ability is a mana activation (CR 605.1a), which this
            // event never sees, so the trigger must print "isn't a mana ability".
            if what.mana_ability != Some(false) {
                return activate_reject("mana_ability");
            }
            let Some(mut source) = what.ability_source.as_deref().and_then(one).cloned() else {
                return activate_reject("source");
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
                source: lower_event_filter(&source)?,
                from,
            }))
        }),
        // CR 615.13: damage that would be dealt to a player is prevented.
        T::DamageToPlayerPrevented(prevented) => tiers(None, Err(unbound()), &|| {
            if !only(trigger, &["who"]) {
                return Ok(None);
            }
            Ok(player_match(&prevented.who).map(|player| EventPattern::DamagePrevented {
                source: None,
                recipient: Some(player),
                permanent_recipient: None,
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
        // CR 705.2: the player who called the flip is its sole winner or loser.
        T::Variant59(t) if t.trigger == ast::TriggerVariant59Trigger::RingTempts
            && only(trigger,&["who"]) && matches!(t.who.as_ref(),ast::PlayerRef::You(_)) =>
            Ok(EventPattern::KeywordAction { subject: kir::ActionSubject::Player(you()), action:kir::KeywordAction::Tempt }),
        T::CoinFlip(flip) => tiers(None, Err(unbound()), &|| {
            if let Some(field) = trigger.first_unread_field(&["who", "result"]) {
                return Err(trigger_field(name, field));
            }
            let won = flip.result == ast::TriggerCoinFlipResult::Win;
            Ok(Some(match flip.who.as_ref() {
                ast::PlayerRef::You(_) => EventPattern::CoinFlip { player: you(), won },
                ast::PlayerRef::APlayer(_) => EventPattern::CoinFlip {
                    player: PlayerExpr::EachPlayer,
                    won,
                },
                _ => return Err(trigger_field(name, "who")),
            }))
        }),
        // CR 732.1a: "night becomes day".
        T::DayNightChanges(change) => tiers(None, Err(unbound()), &|| {
            if !only(trigger, &["to"]) {
                return Ok(None);
            }
            let to = crate::operands::day_night(change.to);
            Ok(Some(EventPattern::DayNightChanged { to }))
        }),
        // CR 701.17a, 603.2c: "[player] mills one or more [cards]".
        T::Mills(mill) => tiers(None, Err(unbound()), &|| {
            let reject = |detail: &str| {
                Err(unsupported(
                    "compose.block",
                    format!("trigger:mills:{detail}"),
                ))
            };
            if let Some(field) = trigger.first_unread_field(&["who", "what", "grouping"]) {
                return reject(field);
            }
            if mill.grouping.is_none() {
                return reject("per_card");
            }
            let Some(player) = mill.who.as_deref().and_then(player_match) else {
                return reject("player");
            };
            let Some(filter) = one(&mill.what).and_then(card_filter) else {
                return reject("what");
            };
            Ok(Some(EventPattern::Mills {
                player,
                card: lower_event_filter(&filter)?,
            }))
        }),
        T::Variant34(done) => tiers(None, Err(unbound()), &|| {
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
        }),
        // CR 701.43a, c: only its controller exerts a permanent.
        T::Exerts(exert) => tiers(None, Err(unbound()), &|| {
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
        }),
        // CR 701.25c-d: "[player] surveils".
        T::Variant50(surveil) if surveil.trigger == ast::TriggerVariant50Trigger::Surveils => {
            tiers(None, Err(unbound()), &|| {
                if let Some(field) = trigger.first_unread_field(&["who"]) {
                    return Err(trigger_field(name, field));
                }
                let player =
                    player_match(&surveil.who).ok_or_else(|| trigger_field(name, "who"))?;
                Ok(Some(EventPattern::KeywordAction {
                    subject: kir::ActionSubject::Player(player),
                    action: kir::KeywordAction::Surveil,
                }))
            })
        }
        T::Recipient(_) => tiers(None, Err(unbound()), &|| single(trigger)),
        _ => tiers(None, Err(unbound()), &none),
    }
    .map(|event| (event, None))
}

/// CR 120.3, 603.2: a single occurrence against one opponent binds the
/// damaged player independently of the damage amount.
pub(super) fn damage_to_opponent(damage: &ast::TriggerDealsDamage) -> bool {
    damage.combat != Some(false)
        && damage.grouping.is_none()
        && damage.recipients.is_none()
        && matches!(damage.to.as_deref(), Some(ast::TriggerDealsDamageTo::PlayerRef(to))
            if matches!(**to, ast::PlayerRef::AnOpponent(_)))
}

fn grouped_damage(
    card: &Card<'_>,
    damage: &ast::TriggerDealsDamage,
    by: kir::EventGroupBy,
) -> Result<EventPattern, Failure> {
    let recipient = match damage.to.as_deref() {
        Some(ast::TriggerDealsDamageTo::Any) => Some(PlayerExpr::EachPlayer),
        Some(ast::TriggerDealsDamageTo::PlayerRef(player)) => player_match(player),
        Some(ast::TriggerDealsDamageTo::ObjectRef(_)) => {
            return Err(trigger_field("deals-damage", "grouped_permanent_recipient"));
        }
        None => None,
    };
    if recipient.is_none() && by != kir::EventGroupBy::Source {
        return Err(trigger_field("deals-damage", "to"));
    }
    Ok(EventPattern::Grouped {
        pattern: Box::new(EventPattern::DealsDamage {
            source: subject(card, &damage.what)?,
            combat: damage.combat == Some(true),
            recipient,
            permanent_recipient: None,
        }),
        by,
    })
}

fn lower_blocks(
    card: &Card<'_>,
    trigger: &ast::Trigger,
    blocks: &ast::TriggerBlocks,
) -> Result<Option<EventPattern>, Failure> {
    if let Some(other) = &blocks.blocking
        && trigger.first_unread_field(&["what", "blocking"]).is_none()
    {
        return Ok(
            blocking_pair(card, &blocks.what, other)?.map(|(blocker, attacker)| {
                EventPattern::BlockingPair {
                    subject: kir::BlockingSubject::Blocker,
                    attacker,
                    blocker,
                }
            }),
        );
    }
    if trigger.first_unread_field(&["what"]).is_some() {
        return Ok(None);
    }
    Ok(Some(EventPattern::Blocks {
        blocker: subject(card, &blocks.what)?,
    }))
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
    let player = player_match(&gains.who)?;
    Some(EventPattern::GainsLife { player })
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
    let Some(player) = player_match(&sacrificed.who) else {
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
    what: &ast::ObjectRef,
    other: &ast::ObjectRef,
) -> Result<Option<(Pred, Pred)>, Failure> {
    let source = subject(card, what)?;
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
    Ok(Some((source, other)))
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
        _ => None,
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

fn activate_reject<T>(detail: &str) -> Result<T, Failure> {
    Err(unsupported(
        "compose.block",
        format!("trigger:activate:{detail}"),
    ))
}

/// CR 400.3: "your graveyard" or "an opponent's graveyard" is the card's
/// owner's, whoever controlled the permanent.
fn graveyard_owner(whose: &GraveyardOwner) -> Option<Atom> {
    let player = match whose {
        GraveyardOwner::Your => PlayerExpr::you(Context::Triggered),
        GraveyardOwner::AnOpponent => PlayerExpr::opponents(Context::Triggered),
        _ => return None,
    };
    Some(Atom::OwnedBy { player })
}

fn moves_reject<T>(detail: &str) -> Result<T, Failure> {
    Err(unsupported(
        "compose.block",
        format!("trigger:moves:{detail}"),
    ))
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

/// CR 108.2, 111.6–8, 704.5d–e: a token or copy can reach a graveyard
/// before state-based actions. Only a card matches, in every alternative.
fn moved_card(what: &ast::ObjectRef, unread: Option<&str>) -> Result<kir::Pred, Failure> {
    if let Some(field) = unread {
        return moves_reject(field);
    }
    let Some(filter) = one(what).and_then(card_filter) else {
        return moves_reject("what");
    };
    // Preserve the card class consumed by card_filter across the whole predicate.
    let mut object = lower_event_filter(&filter)?;
    object.0.push(Atom::NotToken);
    Ok(object)
}

/// CR 701.9a, 702.29a: "[player] discards [a filtered card]" (`cycled`
/// false) or "[player] cycles [a card]", one event per card; `unread` is the
/// first printed field besides the player and card. The card is matched
/// where it was put (CR 603.10); "another" excludes this permanent, which a
/// battlefield ability's discarded card never is. "This card" functions from
/// the zone the card was put into (CR 702.29c); any other source card
/// rejects by name, as do a cause, a grouping and the remaining qualifiers.
/// CR 108.1: the printed "card" class names the moved object itself, here
/// and in each alternative.
fn card_filter(filter: &ast::ObjectFilter) -> Option<ast::ObjectFilter> {
    let mut filter = filter.clone();
    if filter.cls.take() != Some(ast::ObjectFilterCls::Card) {
        return None;
    }
    for child in filter.any_of.iter_mut().flatten() {
        if child.cls.is_some() {
            *child = card_filter(child).filter(|child| !present_fields(child).is_empty())?;
        }
    }
    Some(filter)
}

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
    let Some(player) = player_match(who) else {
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
            let Some(filter) = card_filter(filter) else {
                return reject("filter");
            };
            // CR 113.10: an exclusion in a grant needs the holder's scope.
            if filter.other.is_some() && crate::references::in_quoted() {
                return reject("quoted_other");
            }
            lower_event_filter(&filter)?
        }
        _ => return reject("what"),
    };
    Ok(Some(EventPattern::Discards {
        player,
        card,
        cycled,
    }))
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
    Ok(Some(Instruction::pump(
        kir::SetExpr::source(),
        signed_fixed(&pumped.power)?,
        signed_fixed(&pumped.toughness)?,
        source_block(block)?,
    )))
}

fn gate_reject(detail: &str) -> Failure {
    unsupported("compose.block", format!("trigger:event_gated:{detail}"))
}

/// CR 603.2: "[event] while [condition]" is one trigger event: the
/// ability triggers only if the condition holds as the event occurs, and the
/// condition is never checked again (unlike an intervening "if", CR 603.4).
/// It lowers to the event's pattern ([`pattern`]) and its `match_if`,
/// through the intervening "if" lowering ([`intervening`]) and admitted by
/// [`kir::check_trigger_gate`]: one reader, at the event. Each class it
/// doesn't admit rejects by name:
///
/// - `modifier`: a qualifier on the gated event;
/// - `subject_status:saddled` (CR 702.171b);
/// - `nested`: a gate inside another gate;
/// - `look_back`: a death, sacrifice or other leaves-the-battlefield event,
///   alone or in a "one or more" group, whose gate would be read before the
///   event (CR 603.10a);
/// - `cast`: the cast of a spell other than this one (CR 601.2i);
/// - `designation`, `source_state` and `predicate`: a player designation
///   such as the monarch (CR 726), the source's own status, counters or
///   zone, or any other condition the reader can't read at this event.
fn gated(
    card: &Card<'_>,
    gated: &ast::TriggerEventGated,
) -> Result<(EventPattern, kir::Cond), Failure> {
    if gated.caused_by.is_some()
        || gated.controller.is_some()
        || gated.group_size.is_some()
        || gated.grouping.is_some()
        || gated.in_phase.is_some()
        || gated.not_occurrence.is_some()
        || gated.during.is_some()
        || gated.occurrence.is_some()
    {
        return Err(gate_reject("modifier"));
    }
    let clause = match &*gated.gate {
        ast::TriggerEventGate::Condition(gate) => &*gate.condition,
        ast::TriggerEventGate::SubjectStatus(_) => {
            return Err(gate_reject("subject_status:saddled"));
        }
    };
    let (pattern, inner) = pattern(card, &gated.event)?;
    if inner.is_some() {
        return Err(gate_reject("nested"));
    }
    if pattern.looks_back() {
        return Err(gate_reject("look_back"));
    }
    if pattern.observes_cast() && !pattern.casts_source() {
        return Err(gate_reject("cast"));
    }
    let source = |what: &ast::ObjectRef| {
        matches!(
            what,
            ast::ObjectRef::SelfObject(_) | ast::ObjectRef::This(_) | ast::ObjectRef::It(_)
        )
    };
    let class = match clause {
        ast::Condition::Designation(_) => "designation",
        ast::Condition::IsFilter(state) if source(&state.what) => "source_state",
        ast::Condition::Status(state) if source(&state.what) => "source_state",
        _ => "predicate",
    };
    let cond = intervening(clause, &pattern, None).map_err(|_| gate_reject(class))?;
    kir::check_trigger_gate(&pattern, &cond).map_err(|_| gate_reject(class))?;
    Ok((pattern, cond))
}

/// CR 603.4: the intervening "if" clause of a trigger whose event is
/// `pattern` ([`condition::lower`]), admitted against that event. CR 109.5:
/// "you" is the frozen ability controller; "that player" is the event's
/// player. A graveyard count reads only cards in that player's own
/// graveyard (CR 404).
pub(super) fn intervening(
    clause: &ast::Condition,
    pattern: &EventPattern,
    leaf: Option<&condition::LeafAt<'_>>,
) -> Result<kir::Cond, Failure> {
    let reject = |what: &str| {
        // CR 707.10: a copy keeps its additional costs but has no cast row.
        let what = if what == "kicked" && *pattern == EventPattern::self_enters() {
            "kicked:own_entry"
        } else {
            what
        };
        unsupported("abilities.condition", format!("intervening_if:{what}"))
    };
    let you = PlayerExpr::you(Context::Triggered);
    let set = |filter: &ast::ObjectFilter, controller: Option<PlayerExpr>| {
        condition::public_set(filter, &you, controller, || reject("counted_set"))
    };
    let event_role = condition::event_role;
    let roles = crate::operands::EventRoles::of(pattern);
    let source = |what: &ast::ObjectRef| condition::names_own_source(what, roles);
    // CR 603.4, 603.10a, 608.2h: present tense can read the battlefield
    // source, including an event pronoun proved to name that source in every
    // alternative, or the permanent the event binds. Past tense can read the
    // accounted object's departure facts.
    let object = |_: &str, what: &ast::ObjectRef, previous: bool| {
        if previous {
            return event_role(what)
                .map(|role| kir::Ref::EventObject { role })
                .ok_or_else(|| reject("is_filter:event_object"));
        }
        if !source(what) {
            return event_role(what)
                .filter(|&role| pattern.supplies_battlefield_object(role))
                .map(|role| kir::Ref::EventObject { role })
                .ok_or_else(|| reject("is_filter"));
        }
        if pattern.functioning_zone() != Some(mtg_contracts::FunctioningZone::Battlefield) {
            return Err(reject("source_zone"));
        }
        Ok(kir::Ref::Source)
    };
    let trigger_leaf = |path: &str, clause: &ast::Condition| {
        if let Some(leaf) = leaf
            && let Some(cond) = leaf(path, clause)?
        {
            return Ok(Some(cond));
        }
        // CR 122.1–2, 603.4: a standalone counter comparison measures the
        // object this condition binds, including its past appearance.
        if let ast::Condition::IsFilter(is) = clause
            && let Some(constraint) = condition::counter_comparison(is)
        {
            let object = object(&format!("{path}/what"), &is.what, is.time.is_some())?;
            let (counter, cmp, value) =
                crate::operands::lower_counter_comparison(constraint, "intervening_if")
                    .map_err(|_| reject("counter_comparison"))?;
            return Ok(Some(kir::Cond::Compare {
                left: kir::Amount::CountersOn { object, counter },
                cmp,
                right: kir::Amount::fixed(value),
            }));
        }
        // CR 108.2, 111.1: the card-filter lowerer assumes a card. A
        // departing permanent can also be a token, so it cannot use that
        // lowerer to test whether it was a card.
        if let ast::Condition::IsFilter(is) = clause
            && is.time.is_some()
            && is.filter.cls == Some(ast::ObjectFilterCls::Card)
        {
            return Err(reject("is_filter:departure_card"));
        }
        // CR 603.4, 603.10a, 608.2h: negate the characteristic of
        // the bound object, never the existence of the object itself.
        if let ast::Condition::Not(negated) = clause
            && let ast::Condition::IsFilter(is) = negated.of.as_ref()
            && is.filter.cls != Some(ast::ObjectFilterCls::Card)
            && (is.time.is_some() && is.filter.with_ability.is_some()
                || is.time.is_none() && source(&is.what))
        {
            let filter = crate::operands::lower_object_filter(&is.filter, you.clone())?;
            let atom = match (is.time.is_some(), filter.0.as_slice()) {
                (false, [kir::Atom::Type { kind }]) => kir::Atom::NotType { kind: *kind },
                (true, [kir::Atom::Keyword { keyword }]) => {
                    kir::Atom::NotKeyword { keyword: *keyword }
                }
                _ => return Ok(None),
            };
            return Ok(Some(kir::Cond::Satisfies {
                object: object(&format!("{path}/of/what"), &is.what, is.time.is_some())?,
                filter: kir::Pred(vec![atom]),
            }));
        }
        Ok(None)
    };
    let site = condition::Site {
        you: you.clone(),
        resolved: None,
        event_pattern: Some(pattern),
        set: &set,
        amount: &|_, _| Err(reject("amount")),
        reject: &reject,
        object: Some(&object),
        at: condition::ReadAt::Source,
        leaf: Some(&trigger_leaf),
        vars: &VarIds::default(),
    };
    condition::lower_checked(
        &site,
        "/condition",
        clause,
        kir::CondSite::Trigger { pattern },
    )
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

/// CR 603.6c, 109.2: "[a permanent] is put into exile [from the
/// battlefield]": the destination of a leaves-the-battlefield event, exile
/// only. Without "from", the subject must be a permanent: no "card" class
/// and no zone in its filter.
pub(super) fn leave_destination(put: &ast::TriggerPutIntoZone) -> Option<kir::HistoryZone> {
    use ast::ObjectFilterZoneChangeHistoryFrom as From;
    let permanent = match put.what.as_ref() {
        ast::ObjectRef::Filter(f) => f.filter.cls.is_none() && f.filter.zone.is_none(),
        _ => true,
    };
    let from_battlefield = match put.from.as_deref() {
        Some(From::ZoneRef(zone)) => {
            zone.zone == ast::Zone::Battlefield && zone.owner.is_none() && zone.position.is_none()
        }
        Some(From::Anywhere) => false,
        None => permanent,
    };
    if !from_battlefield || put.from_any_of.is_some() {
        return None;
    }
    crate::rules::cast_origin(&put.to).filter(|zone| *zone == kir::HistoryZone::Exile)
}
