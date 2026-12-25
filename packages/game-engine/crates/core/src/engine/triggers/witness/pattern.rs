//! Trigger event-pattern matching (`pattern_holds`), milled-card lookup, and additional-trigger statics.
use super::{EventReads, EventSeen, Observer};
use crate::engine::history_query;
use crate::engine::triggers::{
    ActualTriggerContext, Frozen, TriggerEventWitness, attack_declaration_holds, cast_spell_holds,
    cast_zone_holds, combatant_holds, copy_spell_holds, counter_pattern_holds, entry_witness,
    grouping, holds, identity_holds, produced_type_holds, step_pattern_holds, tap_payment_holds,
};
use crate::engine::{Actual, DamageKind, DamageRecipient, MoveOutcome, ObjectId, RulesTxn, Zone};
use crate::query::{PlayerView, player_in};
use mtg_contracts::kir::{self, EventPattern, Pred, Ref};

/// CR 603.2: whether `pattern` sees the event as `observer` reads it, and
/// the evidence it matched. Trigger matching and an additional
/// trigger's cause (CR 603.2d) both read events through this one matcher.
pub(super) fn pattern_holds(
    seen: &EventSeen<'_>,
    reads: &mut EventReads,
    before: Option<&ActualTriggerContext<'_>>,
    pattern: &EventPattern,
    observer: &Observer<'_>,
    identity: &impl Fn(&Ref) -> Option<ObjectId>,
) -> Result<(bool, Option<TriggerEventWitness>), String> {
    let EventSeen {
        observers,
        witness,
        enters,
        subject,
        dying,
        ..
    } = *seen;
    let &Observer {
        object,
        players,
        entered_role,
    } = observer;
    let mut matched_member = None;
    let matches = match pattern {
        // CR 106.6, 603.7a: only spending the unit raises it.
        EventPattern::ManaSpent { .. } => false,
        // CR 614.6: only a replacement's own body reads it.
        EventPattern::Spared { .. } => false,
        EventPattern::CountersChanged { .. } => {
            // CR 603.2c: "one or more counters" of any kind is one
            // occurrence per recipient. Only an earlier matching placement
            // in this same occurrence can have satisfied the pattern.
            matches!(&witness, TriggerEventWitness::CounterChanged { member, change, holder, .. }
                if counter_pattern_holds(pattern, change, &observers.frozen_event_fact(holder),
                    players, &identity)
                    && !(matches!(pattern, EventPattern::CountersChanged {
                            counter: mtg_contracts::kir::CounterPick::Any,
                            occurs: mtg_contracts::kir::CounterOccurrence::Together,
                            ..
                        })
                        && before.is_some_and(|context| context.members.iter()
                            .take_while(|other| other.id != *member)
                            .filter_map(Actual::counters)
                            .any(|earlier| earlier.holder == change.holder
                                && counter_pattern_holds(pattern, earlier,
                                    &observers.frozen_event_fact(holder), players, &identity)))))
        }
        EventPattern::Enters {
            object: pred,
            from,
            created,
        } => {
            enters && witness.entry_from_holds(*from, *created, players.you) && {
                let subject = subject.ok_or("missing entrant identity")?;
                if pred.reads_characteristics() || entered_role {
                    if reads.entry_facts.is_none() {
                        reads.entry_facts = Some(observers.object_before(subject)?);
                    }
                    let entrant = reads.entry_facts.as_ref().ok_or("missing entrant facts")?;
                    let facts = observers.frozen_event_fact(entrant);
                    let found = entrant.zone == Zone::Battlefield
                        && holds(pred, Some(&facts), players, subject, &identity);
                    if found {
                        matched_member = Some(entry_witness(entrant, witness)?);
                    }
                    found
                } else {
                    holds(pred, None::<&Frozen>, players, subject, &identity)
                }
            }
        }
        EventPattern::Dies { .. } | EventPattern::LeavesBattlefield { .. } => {
            grouping::departure_holds(observers, pattern, witness, dying, players, &identity)
        }
        EventPattern::BecomesTapped {
            object: pred,
            activator: Some(activator),
            produced,
            any_ability,
            ..
        } => {
            matches!(witness, TriggerEventWitness::ManaProduced { production, .. }
                if (*any_ability || production.tapped())
                    && produced_type_holds(*produced, production))
                && player_in(
                    activator,
                    witness.player_for_role(kir::EventPlayerRole::ActivatingPlayer, None),
                    players,
                )
                && witness.bound_facts().is_some_and(|producer| {
                    holds(
                        pred,
                        Some(&observers.frozen_event_fact(producer)),
                        players,
                        producer.object,
                        &identity,
                    )
                })
        }
        EventPattern::BecomesTapped {
            object: pred,
            activator: None,
            any_ability: _,
            untapped,
            payment,
            produced: _,
        } => {
            matches!(&witness, TriggerEventWitness::Tapped { object: tapped, untapped: changed,payment:paid }
            if changed == untapped && tap_payment_holds(payment.as_ref(),paid.as_deref(),|filter,source|{
                holds(filter,Some(&observers.frozen_event_fact(source)),players,source.object,&identity)
            }) && holds(
                pred,
                Some(&observers.frozen_event_fact(tapped)),
                players,
                tapped.object,
                &identity,
            ))
        }
        EventPattern::BecomesStatus {
            object: pred,
            status: expected,
        } => {
            matches!(&witness, TriggerEventWitness::BecameStatus { object: turned, status, .. }
                if expected == status
                    && holds(pred, Some(&observers.frozen_event_fact(turned)), players,
                        turned.object, &identity))
        }
        EventPattern::MarkGained {
            subject,
            name,
            is,
            by: giver,
        } => {
            matches!(&witness, TriggerEventWitness::MarkGained { object, player, mark, by }
            if mark.gained(*name, is.as_ref())
                && giver.as_ref().is_none_or(|giver| player_in(giver, Some(*by), players))
                && match (subject, object.as_deref()) {
                    (kir::ActionSubject::Player(who), None) => player_in(who, *player, players),
                    (kir::ActionSubject::Object(pred), Some(object)) => holds(pred,
                        Some(&observers.frozen_event_fact(object)), players, object.object, &identity),
                    _ => false,
                })
        }
        // CR 702.83a: "attacks alone"; CR 702.149a: with a greater-power
        // attacker.
        EventPattern::Attacks { .. }
        | EventPattern::AttacksAlone { .. }
        | EventPattern::AttacksWithGreaterPower { .. }
        | EventPattern::Blocks { .. }
        | EventPattern::BecomesBlocked { .. } => {
            combatant_holds(pattern, witness, players, |facts, pred| {
                holds(
                    pred,
                    Some(&observers.frozen_event_fact(facts)),
                    players,
                    facts.object,
                    &identity,
                )
            })
        }
        EventPattern::AttackDeclaration { .. } => {
            attack_declaration_holds(pattern, witness, players, |attacker, pred| {
                holds(
                    pred,
                    Some(&observers.frozen_event_fact(attacker)),
                    players,
                    attacker.object,
                    &identity,
                )
            })
        }
        EventPattern::Cast { .. } => {
            matches!(&witness, TriggerEventWitness::SpellCast { cast }
                if cast_spell_holds(observers, pattern, cast, players, observers.is_live(cast.caster), &identity))
        }
        EventPattern::AttachmentChanges {
            attachment,
            host,
            detached,
        } => {
            matches!(&witness, TriggerEventWitness::AttachmentChanged {
                attachment: what,
                host: whom,
                detached: actual,
            } if detached == actual
                && holds(attachment, Some(&observers.frozen_event_fact(what)), players, what.object, &identity)
                && holds(host, Some(&observers.frozen_event_fact(whom)), players, whom.object, &identity))
        }
        EventPattern::Expends { player, amount } => {
            matches!(&witness, TriggerEventWitness::SpellCast { cast }
                if player_in(player, Some(cast.caster), players)
                    && observers.state.rules.history.expended(cast.stack_id, *amount))
        }
        // CR 707.10: a copy isn't cast; only a copy pattern sees it.
        EventPattern::Copy { copier, spell } => {
            matches!(&witness, TriggerEventWitness::SpellCopied { copy }
                if player_in(copier, Some(copy.copier), players)
                    && copy_spell_holds(observers, spell, copy, players, observers.is_live(copy.copier), &identity))
        }
        // CR 602.2: the source as announced, or last known.
        EventPattern::Activates {
            player,
            source,
            from,
            sort,
        } => {
            matches!(&witness, TriggerEventWitness::AbilityActivated { activation }
                if player_in(player, Some(activation.player), players)
                    && activation.is(*sort)
                    && from.is_none_or(|from| history_query::zone_matches(from, Some(activation.from), players.you))
                    && holds(source, Some(&observers.frozen_event_fact(&activation.source)), players, activation.source.object, &identity))
        }
        EventPattern::AttacksUnblocked { attacker: pred } => {
            matches!(&witness, TriggerEventWitness::AttackerUnblocked { attacker, .. }
                if holds(pred, Some(&observers.frozen_event_fact(attacker)), players, attacker.object, &identity))
        }
        EventPattern::Draws { player, .. } => {
            matches!(&witness, TriggerEventWitness::CardDrawn { player: drawing, .. }
                if player_in(player, Some(*drawing), players))
        }
        // CR 603.11, 607.2a: only the object the static applied to.
        EventPattern::LinkedStaticApplied { ability } => {
            matches!(&witness, TriggerEventWitness::StaticApplied { object: applied, ability: actual, .. }
                if ability == actual && object.is_some_and(|object| object.id == *applied))
        }
        EventPattern::CoinFlip { player, won } => {
            matches!(&witness, TriggerEventWitness::CoinFlip { player: flipper, won: actual, .. }
                if won == actual && player_in(player, Some(*flipper), players))
        }
        EventPattern::KeywordAction { subject, action } => {
            matches!(&witness, TriggerEventWitness::KeywordAction { player: actor, action: actual,participant, .. }
            if action == actual && match (subject,participant.as_deref()) {
                (kir::ActionSubject::Player(player),None)=>player_in(player,Some(*actor),players),
                (kir::ActionSubject::Object(pred),Some(object)) =>
                    holds(pred,Some(&observers.frozen_event_fact(object)),players,object.object,&identity),
                _=>false,
            })
        }
        EventPattern::StepBegins { .. } => step_pattern_holds(pattern, witness, players),
        EventPattern::DayNightChanged { to } => {
            matches!(witness, TriggerEventWitness::DayNightChanged { to: became } if became == to)
        }
        EventPattern::DealsDamage {
            permanent_recipient,
            ..
        } => {
            if let TriggerEventWitness::DamageDealt {
                kind,
                damage,
                match_source,
                ..
            } = &witness
            {
                if permanent_recipient.is_some()
                    && reads.damage_match_recipient.is_none()
                    && let DamageRecipient::Permanent { object } = damage.recipient
                {
                    reads.damage_match_recipient = Some(Box::new(observers.object_before(object)?));
                }
                grouping::damage_holds(
                    pattern,
                    *kind,
                    damage,
                    (
                        observers
                            .frozen_event_fact(match_source.as_deref().unwrap_or(&damage.source)),
                        reads
                            .damage_match_recipient
                            .as_deref()
                            .map(|facts| observers.frozen_event_fact(facts)),
                    ),
                    players,
                    &identity,
                )
            } else {
                false
            }
        }
        EventPattern::Grouped { pattern, by }
            if (enters
                || witness.leaves()
                || witness.involves_graveyard()
                || witness.reaches_exile()
                || matches!(
                    witness,
                    TriggerEventWitness::DamageDealt { .. }
                        | TriggerEventWitness::Discarded { .. }
                        | TriggerEventWitness::CounterChanged { .. }
                ))
                && before.is_some() =>
        {
            matched_member = observers.grouped_match(
                before.expect("committed event scope"),
                witness,
                pattern,
                *by,
                players,
                &identity,
            )?;
            matched_member.is_some()
        }
        EventPattern::Grouped { .. } => false,
        EventPattern::GainsLife { .. } | EventPattern::LosesLife { .. } => {
            matches!(witness, TriggerEventWitness::LifeChanged { player, gain, .. }
                if grouping::life_holds(pattern, *player, *gain, players))
        }
        EventPattern::DamagePrevented { recipient, .. } => {
            matches!(&witness, TriggerEventWitness::DamagePrevented { player, .. }
                if recipient.as_ref().is_some_and(|who| player_in(who, Some(*player), players)))
        }
        // CR 603.10, 702.29d: the discarded card as it is now;
        // a cycle is a discard.
        EventPattern::Discards {
            player,
            card,
            cycled,
            cause,
        } => {
            matches!(&witness, TriggerEventWitness::Discarded {
                player: discarding, movement, cycled: was_cycled, cause: causing, ..
            }
            if player_in(player, Some(*discarding), players)
                && (!*cycled || *was_cycled)
                && cause.as_ref().is_none_or(|who| player_in(who, *causing, players))
                && if card.reads_characteristics() {
                    observers.current(movement.successor).is_ok_and(|c| {
                        holds(card, Some(&observers.object_facts(c)), players,
                            movement.successor, &identity)
                    })
                } else {
                    identity_holds(card, movement.successor, &identity)
                })
        }
        // CR 701.17c: any milled card, read where it was put.
        EventPattern::Mills { player, card } => {
            matches!(&witness, TriggerEventWitness::Milled { player: milling, movements, .. }
            if player_in(player, Some(*milling), players)
                && first_milled(observers, card, movements, players, &identity).is_some())
        }
        // CR 116.2a, 305.4: the played land as the permanent it became.
        EventPattern::LandPlayed {
            player,
            land,
            from,
            not_from,
        } => {
            matches!(&witness, TriggerEventWitness::LandPlayed { player: playing, movement, .. }
            if player_in(player, Some(*playing), players)
                && cast_zone_holds(*from, *not_from, movement.from, players.you)
                && if land.reads_characteristics() {
                    observers.current(movement.successor).is_ok_and(|c| {
                        holds(land, Some(&observers.object_facts(c)), players,
                            movement.successor, &identity)
                    })
                } else {
                    identity_holds(land, movement.successor, &identity)
                })
        }
        EventPattern::Moves { .. } => {
            matched_member =
                grouping::move_witness(observers, pattern, witness, players, identity)?;
            matched_member.is_some()
        }
        // CR 603.10a: the sacrificed permanent as it last
        // existed on the battlefield.
        EventPattern::Sacrifices {
            player,
            object: pred,
            during,
        } => {
            matches!(&witness, TriggerEventWitness::Sacrificed { player: actor, object: sacrificed, during: done, .. }
                if player_in(player, Some(*actor), players)
                    && sacrificed.zone == Zone::Battlefield
                    && holds(pred, Some(&observers.frozen_event_fact(sacrificed)), players, sacrificed.object, &identity)
                    && during.as_ref().is_none_or(|during| done.as_ref().is_some_and(|done| done.action == during.action
                        && holds(&during.by, Some(&observers.frozen_event_fact(&done.by)), players, done.by.object, &identity))))
        }
        // CR 509.3b, 509.3d, 509.3f: one pair, both creatures as
        // they were declared.
        EventPattern::BlockingPair {
            subject,
            attacker: attacker_pred,
            blocker: blocker_pred,
        } => {
            let pair = match (subject, &witness) {
                (
                    kir::BlockingSubject::Blocker,
                    TriggerEventWitness::BlockedCreature {
                        blocker, attacker, ..
                    },
                )
                | (
                    kir::BlockingSubject::Attacker,
                    TriggerEventWitness::BlockedByCreature {
                        blocker, attacker, ..
                    },
                ) => Some((attacker, blocker)),
                _ => None,
            };
            pair.is_some_and(|(attacker, blocker)| {
                [(attacker_pred, attacker), (blocker_pred, blocker)]
                    .into_iter()
                    .all(|(pred, facts)| {
                        holds(
                            pred,
                            Some(&observers.frozen_event_fact(facts)),
                            players,
                            facts.object,
                            &identity,
                        )
                    })
            })
        }
        EventPattern::IsDealtDamage {
            object: pred,
            kind: watched,
        } => {
            matches!(&witness, TriggerEventWitness::PermanentDamaged { kind, recipient: facts, .. }
                if watched.admits(*kind == DamageKind::Combat)
                    && holds(pred, Some(&observers.frozen_event_fact(facts)), players, facts.object, &identity))
        }
        EventPattern::BecomesTarget { .. } | EventPattern::AnyOf { .. } => false,
    };
    Ok((matches, matched_member))
}

/// CR 701.17c: the first milled card `card` matches, found in the public
/// zone it was put into.
pub(super) fn first_milled(
    observers: &RulesTxn,
    card: &Pred,
    movements: &[MoveOutcome],
    players: PlayerView,
    identity: &impl Fn(&Ref) -> Option<ObjectId>,
) -> Option<ObjectId> {
    movements
        .iter()
        .filter(|moved| matches!(moved.destination, Zone::Graveyard { .. } | Zone::Exile))
        .map(|moved| moved.successor)
        .find(|&milled| {
            if card.reads_characteristics() {
                observers.current(milled).is_ok_and(|c| {
                    holds(
                        card,
                        Some(&observers.object_facts(c)),
                        players,
                        milled,
                        identity,
                    )
                })
            } else {
                identity_holds(card, milled, identity)
            }
        })
}
