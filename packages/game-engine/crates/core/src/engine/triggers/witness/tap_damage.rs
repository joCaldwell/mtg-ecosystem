//! Tap-damage prediction for mana-production triggers.
use crate::engine::triggers::{TriggerEventWitness, mana_producer_holds};
use crate::engine::{
    AttachmentHost, Color, CondCtx, FunctioningZone, Instruction, ManaEffect, Object, ObjectId,
    PlayerId, Quantity, RulesTxn, StackKind, mana_permanents,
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

/// The one fixed amount of damage that a trigger on a tap deals.
struct TapHit<'a> {
    who: TapStruck,
    amount: &'a Quantity,
    /// Dealt by the tapped permanent, not by the trigger's source.
    by_tapped: bool,
}

/// What a trigger on a tap deals, when it has no limit or choice and does
/// nothing else but add mana. No static makes it trigger again
/// (`kir::check_additional_trigger_cause`).
fn tap_hit(ability: &mtg_contracts::TriggeredAbility) -> Option<TapHit<'_>> {
    let condition = &ability.condition;
    let plain = condition.match_if().is_none()
        && condition.turn().is_none()
        && !condition.once_each_turn()
        && !condition.action_once_each_turn()
        && ability.functioning_zone == FunctioningZone::Battlefield
        && ability.program.targets.is_empty()
        && (condition.event_alternatives())
            .all(|e| matches!(e, EventPattern::BecomesTapped { .. }));
    let steps = match ability.immediate_steps() {
        [] => ability.program.instructions.as_slice(),
        steps => steps,
    };
    let [
        Instruction::Kernel {
            node: kir::Node::Do(kir::Verb::Damage { source, hits }),
            ..
        },
    ] = steps
    else {
        return None;
    };
    let [kir::DamageHit { to, amount }] = hits.as_slice() else {
        return None;
    };
    let by_tapped = match source {
        Ref::Source => false,
        Ref::EventObject {
            role: EventObjectRole::Subject | EventObjectRole::ManaProducer,
        } => true,
        _ => return None,
    };
    let who = match to.as_slice() {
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
                                role: EventObjectRole::Subject | EventObjectRole::ManaProducer,
                            },
                    },
            },
        ] => TapStruck::Controller,
        _ => return None,
    };
    let amount = amount.as_fixed()?;
    plain.then_some(TapHit {
        who,
        amount,
        by_tapped,
    })
}

/// What triggers do as a player taps a permanent for mana.
#[derive(Default)]
pub(in crate::engine) struct TapEffects {
    /// The damage they surely deal that player, by its source.
    pub hits: Vec<(ObjectId, Option<Quantity>)>,
    /// One does more than add mana before the tap could be taken back
    /// (CR 605.4a, 734.1).
    pub keeps: bool,
}

/// CR 603.2, 106.12a: what battlefield triggers do to `player`, who taps
/// `source` for one of `outputs` (unknown when empty).
pub(in crate::engine) fn tap_effects(
    txn: &RulesTxn,
    player: PlayerId,
    source: ObjectId,
    outputs: &[Vec<Color>],
) -> Result<TapEffects, String> {
    let rules = &txn.state.rules;
    let holders = rules.tap_damage_cache().get_or_init(|| {
        let acts = |ability| tap_hit(ability).is_some() || !ability.immediate_steps().is_empty();
        let acts_here = |object: &&Object| {
            object.present_on_battlefield()
                && (txn.object_triggered_abilities(object.id))
                    .is_ok_and(|held| held.iter().any(|held| acts(held.definition)))
        };
        let holders = rules.objects.values().filter(acts_here);
        holders.map(|object| object.id).collect()
    });
    let mut found = TapEffects::default();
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
                any_ability: _,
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
            let ability = held.definition;
            let hit = tap_hit(ability);
            if hit.is_none() && ability.immediate_steps().is_empty()
                || !ability.condition.event_alternatives().any(fires)
            {
                continue;
            }
            // CR 603.4: whether its condition holds; none when that can't be told.
            let holds = match ability.condition.intervening_if() {
                Some(condition) => {
                    let ctx = CondCtx::Activation {
                        player: object.controller,
                        source: Some(holder),
                        spell: None,
                    };
                    txn.evaluate_condition(&ctx, condition).ok()
                }
                None => Some(true),
            };
            found.keeps |= !ability.immediate_steps().is_empty() && holds != Some(false);
            let Some(TapHit {
                who,
                amount,
                by_tapped,
            }) = hit.filter(|_| holds != Some(false))
            else {
                continue;
            };
            let hurts = match who {
                TapStruck::Activator => true,
                TapStruck::You => object.controller == player,
                TapStruck::Controller => facts.controller == player,
            };
            if hurts {
                let by = if by_tapped { source } else { holder };
                found.hits.push((by, holds.map(|_| amount.clone())));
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
        // CR 603.4, 608.2h: what a condition reads can change until then, and
        // so can the permanent that deals the damage.
        let conditional = ability.condition.intervening_if().is_some();
        let Some(TapHit { who, amount, .. }) =
            tap_hit(&ability).filter(|hit| !conditional && !hit.by_tapped)
        else {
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
                        (production.source, production.producer.as_ref())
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
