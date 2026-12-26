//! Combat declaration, unblocked attacker, and blocking trigger witness collection.
use crate::engine::triggers::{AttackDestination, DeclaredAttacker, TriggerEventWitness};
use crate::engine::{CardKind, EventId, ObjectId, OccurrenceResult, PlayerId, RulesTxn, Zone};
use std::collections::{BTreeMap, BTreeSet};

/// CR 509.3a-d,f, 509.4: becoming a blocker, forming a pair and becoming
/// blocked are independent transitions, each counted once in a settlement.
#[derive(Default)]
pub struct BlockingChanges {
    pub blockers: BTreeSet<ObjectId>,
    pub pairs: BTreeSet<(ObjectId, ObjectId)>,
    pub attackers: BTreeSet<ObjectId>,
}

impl BlockingChanges {
    pub fn collect(
        &mut self,
        after: &RulesTxn,
        before: &RulesTxn,
        occurrence: &OccurrenceResult,
        witnesses: &mut Vec<TriggerEventWitness>,
    ) -> Result<(), String> {
        for &(blocker, attacker) in &occurrence.actual.blocks {
            let was = before
                .state
                .rules
                .combat
                .iter()
                .find(|a| a.attacker == attacker);
            let Some(now) = after
                .state
                .rules
                .combat
                .iter()
                .find(|a| a.attacker == attacker && a.blocked && a.blockers.contains(&blocker))
            else {
                return Err("unestablished blocking pair".into());
            };
            if was.is_some_and(|a| a.blockers.contains(&blocker))
                || !self.pairs.insert((blocker, attacker))
            {
                continue;
            }
            // A new incarnation entering blocking never "blocks". An effect
            // assigning an existing creature uses its pre-event status.
            let entering = occurrence
                .actual
                .moves()
                .any(|m| m.successor == blocker && m.destination == Zone::Battlefield);
            let b = Box::new(if entering { after } else { before }.object_before(blocker)?);
            let a = Box::new(before.object_before(attacker)?);
            // CR 509.3f: creatures of one block, each as it was declared.
            let declared = |ids: &mut dyn Iterator<Item = ObjectId>| {
                ids.filter(|id| before.current(*id).is_ok())
                    .map(|id| before.object_before(id))
                    .collect::<Result<Vec<_>, _>>()
            };
            if !entering {
                witnesses.push(TriggerEventWitness::BlockedCreature {
                    controller_at_match: b.controller,
                    blocker: b.clone(),
                    attacker: a.clone(),
                });
            }
            witnesses.push(TriggerEventWitness::BlockedByCreature {
                controller_at_match: a.controller,
                attacker: a.clone(),
                blocker: b.clone(),
            });
            if !entering
                && !before.state.rules.blocking_creatures.contains(&blocker)
                && self.blockers.insert(blocker)
            {
                let combat = &after.state.rules.combat;
                witnesses.push(TriggerEventWitness::Blocked {
                    controller_at_match: b.controller,
                    attackers: declared(
                        &mut (combat.iter())
                            .filter(|a| a.blockers.contains(&blocker))
                            .map(|a| a.attacker),
                    )?,
                    blocker: b,
                });
            }
            if was.is_some_and(|old| !old.blocked) && self.attackers.insert(attacker) {
                witnesses.push(TriggerEventWitness::BecameBlocked {
                    controller_at_match: a.controller,
                    blockers: declared(&mut now.blockers.iter().copied())?,
                    attacker: a,
                    defender: now.defender,
                });
            }
        }
        Ok(())
    }
}

/// CR 508.1f-m/508.2a-b/508.3a/508.4, 603.2c/g: only the completed, validated
/// declaration is an attack event. Each member shares the real batch occurrence
/// but freezes its own exact attacker/defender. Taps, combat flags and entry
/// attacking never fabricate occurrences. Capture pre-event attacker facts, not
/// mutable later combat membership.
/// https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
pub(super) fn collect_attack_declaration<'a>(
    txn: &RulesTxn,
    before: &RulesTxn,
    occurrence: &OccurrenceResult,
    taps: &mut std::iter::Peekable<impl Iterator<Item = (ObjectId, bool, &'a EventId)>>,
    tap_observed: bool,
) -> Result<Vec<TriggerEventWitness>, String> {
    let active = before
        .state
        .rules
        .active
        .ok_or("attack declaration has no active player")?;
    let mut witnesses = Vec::new();
    let mut declared = Vec::with_capacity(occurrence.actual.attacks.len());
    let mut by_defender: BTreeMap<_, Vec<_>> = BTreeMap::new();
    // CR 508.1k, 508.1m, 506.5, 702.149a, 702.105a:
    // only the actual attackers count. Power and life read
    // the completed declaration, after its costs and taps.
    let life = |p: PlayerId| &txn.state.rules.players[p.0 as usize].life;
    let most_life = txn.apnap_players().into_iter().map(life).max();
    for (attacker, defender, planeswalker) in &occurrence.actual.attacks {
        let current = txn.object_before(*attacker)?;
        if current.controller != active || !current.characteristics.has_type(CardKind::Creature) {
            continue;
        }
        // CR 508.1b, 508.3a, 508.5, 506.4c: keep the
        // announced destination even if payment removed the
        // planeswalker from combat before the declaration settled.
        let destination = match planeswalker {
            Some(object) => AttackDestination::Planeswalker {
                object: *object,
                controller: *defender,
            },
            None => AttackDestination::Player {
                player: *defender,
                marks: txn.player(*defender).marks.clone(),
                most_life: txn.is_live(*defender) && most_life == Some(life(*defender)),
            },
        };
        let row = DeclaredAttacker {
            attacker: current,
            defender: destination.clone(),
        };
        by_defender
            .entry(destination.key())
            .or_default()
            .push(row.clone());
        declared.push(row);
    }
    let greatest_power = declared
        .iter()
        .filter_map(|row| row.attacker.characteristics.power.as_ref())
        .max();
    for row in &declared {
        let attacker = row.attacker.object;
        // Consume only the declaration's CR 508.1f taps.
        if taps
            .next_if(|&(object, untapped, _)| object == attacker && !untapped)
            .is_some()
            && tap_observed
            && let Some(tap) = txn.tap_witness(attacker, false)?
        {
            witnesses.push(tap);
        }
        witnesses.push(TriggerEventWitness::CreatureAttacked {
            attacker: Box::new(before.object_before(attacker)?),
            defender: row.defender.clone(),
            alone: declared.len() == 1,
            alone_there: matches!(row.defender, AttackDestination::Player { .. })
                && (declared
                    .iter()
                    .filter(|other| other.defender == row.defender))
                .count()
                    == 1,
            outpowered: row
                .attacker
                .characteristics
                .power
                .as_ref()
                .is_some_and(|own| greatest_power.is_some_and(|greatest| greatest > own)),
        });
    }
    for attackers in by_defender.into_values() {
        witnesses.push(TriggerEventWitness::AttackDeclared {
            player: active,
            attackers,
            per_defender: true,
            unblocked: false,
        });
    }
    if !declared.is_empty() {
        witnesses.push(TriggerEventWitness::AttackDeclared {
            player: active,
            attackers: declared,
            per_defender: false,
            unblocked: false,
        });
    }
    Ok(witnesses)
}

/// CR 509.1h, 509.3g, 802.4: one declaration for each actual defending player.
/// A previously blocked attacker stays blocked. Those that attack one player
/// or one planeswalker are also one event (CR 603.2c).
pub(super) fn collect_unblocked_attackers(
    txn: &RulesTxn,
    player: PlayerId,
) -> Result<Vec<TriggerEventWitness>, String> {
    let mut witnesses = vec![];
    let mut by_defender: BTreeMap<_, Vec<_>> = BTreeMap::new();
    for attack in &txn.state.rules.combat {
        if attack.defender != player || attack.blocked {
            continue;
        }
        let attacker = txn.object_before(attack.attacker)?;
        let defender = match attack.planeswalker {
            Some(object) => AttackDestination::Planeswalker {
                object,
                controller: player,
            },
            None => AttackDestination::Player {
                player,
                most_life: false,
                marks: txn.player(player).marks.clone(),
            },
        };
        by_defender
            .entry(defender.key())
            .or_default()
            .push(DeclaredAttacker {
                attacker: attacker.clone(),
                defender: defender.clone(),
            });
        witnesses.push(TriggerEventWitness::AttackerUnblocked {
            defender,
            controller_at_match: attacker.controller,
            attacker: Box::new(attacker),
        });
    }
    for attackers in by_defender.into_values() {
        witnesses.push(TriggerEventWitness::AttackDeclared {
            player: attackers[0].attacker.controller,
            attackers,
            per_defender: true,
            unblocked: true,
        });
    }
    Ok(witnesses)
}
