//! Tap-damage prediction for mana-production triggers.
use crate::engine::triggers::{TriggerEventWitness, mana_producer_holds};
use crate::engine::{
    AttachmentHost, Color, FunctioningZone, Instruction, ManaEffect, Object, ObjectId, PlayerId,
    Quantity, RulesTxn, StackKind, mana_permanents,
};
use crate::query::{PlayerView, player_in};
use mtg_contracts::kir::{self, EventObjectRole, EventPattern, Ref};

/// Whom the damage of a `tap_hit` is dealt to.
#[derive(Clone, Copy)]
enum TapStruck {
    Activator,
    You,
    /// The tapped permanent's controller.
    Controller,
}

/// Whom a trigger on a tap hits, when it has no condition, limit or choice
/// and only deals one fixed amount. No static makes it trigger again
/// (`kir::check_additional_trigger_cause`).
fn tap_hit(ability: &mtg_contracts::TriggeredAbility) -> Option<(TapStruck, &Quantity)> {
    let condition = &ability.condition;
    let plain = condition.intervening_if().is_none()
        && condition.match_if().is_none()
        && condition.turn().is_none()
        && !condition.once_each_turn()
        && !condition.action_once_each_turn()
        && ability.functioning_zone == FunctioningZone::Battlefield
        && ability.program.targets.is_empty()
        && (condition.event_alternatives())
            .all(|e| matches!(e, EventPattern::BecomesTapped { .. }));
    let [
        Instruction::Kernel {
            node: kir::Node::Do(kir::Verb::Damage { source, hits }),
            ..
        },
    ] = ability.program.instructions.as_slice()
    else {
        return None;
    };
    let ([kir::DamageHit { to, amount }], Ref::Source) = (hits.as_slice(), source) else {
        return None;
    };
    let struck = match to.as_slice() {
        [
            kir::DamageTo::Ref {
                who:
                    Ref::EventPlayer {
                        role: kir::EventPlayerRole::ActivatingPlayer,
                    },
            },
        ] => TapStruck::Activator,
        [
            kir::DamageTo::Ref {
                who:
                    Ref::Controller {
                        role: kir::ControllerRole::AbilityController,
                    },
            },
        ] => TapStruck::You,
        [
            kir::DamageTo::Players {
                players:
                    kir::PlayerExpr::ControllerOf {
                        object:
                            Ref::EventObject {
                                role: EventObjectRole::Subject,
                            },
                    },
            },
        ] => TapStruck::Controller,
        _ => return None,
    };
    plain.then_some((struck, amount.as_fixed()?))
}

/// CR 603.2, 106.12a: the damage battlefield triggers surely deal `player`,
/// who taps `source` for one of `outputs` (unknown when empty).
pub(in crate::engine) fn tap_damage(
    txn: &RulesTxn,
    player: PlayerId,
    source: ObjectId,
    outputs: &[Vec<Color>],
) -> Result<Vec<(ObjectId, Option<Quantity>)>, String> {
    let rules = &txn.state.rules;
    let holders = rules.tap_damage_cache().get_or_init(|| {
        let hurts = |object: &&Object| {
            object.present_on_battlefield()
                && (txn.object_triggered_abilities(object.id))
                    .is_ok_and(|held| held.iter().any(|held| tap_hit(held.definition).is_some()))
        };
        let holders = rules.objects.values().filter(hurts);
        holders.map(|object| object.id).collect()
    });
    let mut found = vec![];
    if holders.is_empty() {
        return Ok(found);
    }
    let mut facts = txn.object_before(source)?;
    facts.tapped = true;
    for &holder in holders.iter() {
        let object = txn.current(holder)?;
        let players = PlayerView {
            you: object.controller,
            enchanted_player: object.attached_to.and_then(AttachmentHost::player),
        };
        let identity = |r: &Ref| match r {
            Ref::Source => Some(holder),
            Ref::AttachedTo => object.attached_to.and_then(AttachmentHost::object),
            _ => None,
        };
        let chosen = (object.entry_selection.as_ref()).and_then(|entry| entry.event_choice());
        let fires = |event: &EventPattern| match event.with_source_choice(chosen.as_ref()) {
            EventPattern::BecomesTapped {
                object: pred,
                activator,
                produced,
                payment: None,
                untapped: false,
            } => {
                let facts = txn.frozen_event_fact(&facts);
                (activator.as_ref()).is_none_or(|who| player_in(who, Some(player), players))
                    && (outputs.is_empty()
                        || produced
                            .is_none_or(|kind| kind.among(outputs.iter().flatten().copied())))
                    && mana_producer_holds(txn, Some(holder), &pred, facts, players, &identity)
            }
            _ => false,
        };
        for held in txn.object_triggered_abilities(holder)? {
            let Some((who, amount)) = tap_hit(held.definition) else {
                continue;
            };
            let hurts = match who {
                TapStruck::Activator => true,
                TapStruck::You => object.controller == player,
                TapStruck::Controller => facts.controller == player,
            };
            if hurts && held.definition.condition.event_alternatives().any(fires) {
                found.push((holder, Some(amount.clone())));
            }
        }
    }
    Ok(found)
}

/// CR 603.3: the damage that taps already made will deal `player`, by
/// triggers with a `tap_hit` that wait or are on the stack.
pub(in crate::engine) fn tap_damage_due(
    txn: &RulesTxn,
    player: PlayerId,
) -> Result<Option<ManaEffect>, String> {
    let rules = &txn.state.rules;
    let waiting = (rules.pending_triggers.iter())
        .map(|t| (t.source, t.source_key, t.ability, t.controller, &t.witness));
    let stacked = rules.stack.iter().filter_map(|entry| match &entry.kind {
        StackKind::Triggered {
            ability, witness, ..
        } => Some((
            entry.source,
            entry.source_key,
            *ability,
            entry.controller,
            witness,
        )),
        _ => None,
    });
    let mut hits = vec![];
    for (source, key, ability, controller, witness) in waiting.chain(stacked) {
        // Delayed and rule triggers have no definition to read, and never
        // carry these witnesses.
        let (
            Some(source),
            TriggerEventWitness::ManaProduced { .. }
            | TriggerEventWitness::Tapped {
                untapped: false, ..
            },
        ) = (source, witness)
        else {
            continue;
        };
        let ability = txn.effective_trigger(key, ability)?;
        let Some((who, amount)) = tap_hit(&ability) else {
            continue;
        };
        let hurt = match who {
            TapStruck::Activator => {
                witness.player_for_role(kir::EventPlayerRole::ActivatingPlayer, None)
            }
            TapStruck::You => Some(controller),
            // CR 608.2h: as it is now, or as it was tapped.
            TapStruck::Controller => {
                let (id, was) = match witness {
                    TriggerEventWitness::Tapped { object, .. } => (object.object, Some(object)),
                    TriggerEventWitness::ManaProduced { production, .. } => {
                        (production.source, production.producer_at_tap.as_ref())
                    }
                    _ => continue,
                };
                let now = txn.current_opt(id).map(|object| object.controller);
                now.or(was.map(|was| was.controller))
            }
        };
        if hurt == Some(player) {
            // CR 113.7a: the damage rules can't be read for a departed source.
            let known = txn.current_opt(source).is_some() || txn.static_damage_keys()?.is_empty();
            hits.push((source, known.then(|| amount.clone())));
        }
    }
    mana_permanents::damage_effect(txn, player, hits)
}
