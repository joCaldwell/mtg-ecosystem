//! Combat decision requests, step dispatch, departure revalidation, and combat-state invariants.

use std::collections::{BTreeMap, BTreeSet};

use mtg_contracts::Quantity;
use mtg_contracts::kir::Declaration;

use crate::engine::{
    Answer, BatchCause, Bucket, Candidate, Decision, EventGroup, Flag, Frame, Gate, Phase,
    ProposedEvent, Reason, Rules, RulesTxn, Shape, Zone,
};

use super::damage::is_unblocked_offer;
use super::{DamageRecipient, declare};

impl RulesTxn {
    #[inline]
    pub(in crate::engine) fn combat_request(&self) -> Result<Option<Decision<Rules>>, String> {
        combat_request(self)
    }

    #[inline]
    pub(crate) fn combat_step(&mut self, frame: Frame) -> Result<(), String> {
        combat_step(self, frame)
    }

    #[inline]
    pub(in crate::engine) fn revalidate_combat_departure(&mut self) -> Result<(), String> {
        revalidate_combat_departure(self)
    }

    #[inline]
    pub(in crate::engine) fn validate_combat_state(&self) -> Result<(), String> {
        validate_combat_state(self)
    }
}

fn combat_request(txn: &RulesTxn) -> Result<Option<Decision<Rules>>, String> {
    let Some(player) = txn.combat_decision_player() else {
        return Ok(None);
    };
    let mut candidates = vec![];
    Ok(Some(match txn.state.rules.frame {
        Frame::Attackers => declare::request(txn, player, Declaration::Attack)?,
        Frame::Blockers { .. } => declare::request(txn, player, Declaration::Block)?,
        Frame::DamageChoice { source } => {
            if is_unblocked_offer(txn, source)? {
                return Ok(Some(txn.optional_effect_decision(player, Some(source))));
            }
            if let Some(shape) = txn.joint_damage_groups(source, &mut candidates)? {
                return Ok(Some(
                    txn.decision(
                        player,
                        Reason::CombatDamage {
                            source,
                            power: txn
                                .characteristics(source)?
                                .power
                                .ok_or("missing creature power")?
                                .max(Quantity::zero()),
                        },
                        candidates,
                        shape,
                    ),
                ));
            }
            let total = txn.combat_damage_amount(source)?;
            let recipients = txn.recipients(source);
            let mut gates = vec![];
            candidates.extend(
                recipients
                    .iter()
                    .map(|object| Candidate::Object { object: *object }),
            );
            if let Some(defender) = txn.trample_defender(source) {
                let requires = recipients
                    .into_iter()
                    .enumerate()
                    .map(|(i, o)| Ok((i as u32, txn.lethal_requirement(source, o)?)))
                    .collect::<Result<Vec<_>, String>>()?;
                gates.push(Gate {
                    bucket: candidates.len() as u32,
                    requires,
                });
                candidates.push(match defender {
                    DamageRecipient::Player { player } => Candidate::Player { player },
                    DamageRecipient::Permanent { object } => Candidate::Object { object },
                });
            }
            let buckets = (0..candidates.len() as u32)
                .map(|candidate| Bucket {
                    candidate,
                    min: 0.into(),
                    max: total.clone(),
                })
                .collect();
            txn.decision(
                player,
                Reason::CombatDamage {
                    source,
                    power: txn
                        .characteristics(source)?
                        .power
                        .ok_or("missing creature power")?
                        .max(Quantity::zero()),
                },
                candidates,
                Shape::distribution(total, buckets, gates),
            )
        }
        Frame::Discard { count, .. } => {
            txn.pick_objects(player, Reason::Discard, txn.hand(player), count)
        }
        _ => return Ok(None),
    }))
}
fn combat_step(txn: &mut RulesTxn, frame: Frame) -> Result<(), String> {
    match frame {
        Frame::Attackers | Frame::Blockers { .. } => {
            let input = txn
                .rules_mut()
                .pending
                .take()
                .ok_or("missing combat declaration")?;
            txn.begin_declaration(input)?;
        }
        Frame::DamageChoice { source } => {
            let input = txn
                .rules_mut()
                .pending
                .take()
                .ok_or("missing damage assignment")?;

            if input.decision.reason == Reason::OptionalEffect {
                let choices = &mut txn.rules_mut().assign_as_unblocked;
                let Err(index) = choices.binary_search_by_key(&source, |&(id, _)| id) else {
                    return Err("duplicate damage assignment choice".into());
                };
                choices.insert(index, (source, input.flag(Flag::Accept)?));
            } else if let (Shape::CombatDistribute { groups, .. }, Answer::Distribute { amounts }) =
                (&input.decision.shape, &input.answer)
            {
                let mut amounts = amounts.iter();
                for group in groups {
                    let Candidate::Object { object: source } =
                        input.decision.candidate(group.source)?
                    else {
                        return Err("invalid damage source".into());
                    };
                    let allocations = group
                        .recipients
                        .iter()
                        .map(|&i| {
                            Ok((
                                input.decision.candidate(i)?,
                                amounts.next().ok_or("missing damage allocation")?.clone(),
                            ))
                        })
                        .collect::<Result<Vec<_>, String>>()?;
                    txn.store_damage_allocation(*source, allocations)?;
                }
            } else {
                txn.store_damage_allocation(source, input.allocations()?)?;
            }
            txn.rules_mut().frame = Frame::Damage;
            txn.assign_damage()?;
        }
        Frame::Damage => txn.assign_damage()?,
        Frame::Discard { player, .. } => {
            let input = txn.rules_mut().pending.take().ok_or("missing discard")?;

            let objects = input.objects()?;
            txn.commit_batch(
                BatchCause::Cleanup,
                EventGroup::Simultaneous {
                    occurrences: objects
                        .into_iter()
                        .map(|object| ProposedEvent::DiscardCard { object, player })
                        .collect(),
                },
            )?;
            txn.rules_mut().frame = Frame::CleanupClear;
        }
        Frame::CleanupClear => {
            txn.commit(ProposedEvent::CleanupEffects, BatchCause::Cleanup)?;
            txn.schedule_stabilization(Frame::Transition, true);
        }
        Frame::Stabilize {
            resume,
            cleanup,
            changed,
        } => txn.stabilization_wave(txn.saved_frame(resume)?.clone(), cleanup, changed)?,
        _ => return Err("invalid combat continuation".into()),
    }
    Ok(())
}
fn revalidate_combat_departure(txn: &mut RulesTxn) -> Result<(), String> {
    match &txn.state.rules.frame {
        Frame::Attackers if txn.state.rules.active.is_none() => txn.grant_turn_priority()?,
        Frame::Blockers { remaining } => {
            let remaining = remaining
                .iter()
                .copied()
                .filter(|p| txn.is_live(*p))
                .collect::<Vec<_>>();
            if remaining.is_empty() {
                txn.grant_turn_priority()?;
            } else {
                txn.rules_mut().frame = Frame::Blockers { remaining };
            }
        }
        Frame::DamageChoice { source }
            if txn.current(*source).is_err()
                || (!is_unblocked_offer(txn, *source)?
                    && !txn.needs_damage_split(*source, txn.recipients(*source).len())) =>
        {
            txn.rules_mut().pending = None;
            txn.rules_mut().frame = Frame::Damage;
        }
        Frame::Discard { player, .. } if !txn.is_live(*player) => {
            txn.rules_mut().pending = None;
            txn.rules_mut().frame = Frame::CleanupClear;
        }
        _ => {}
    }
    if txn
        .state
        .rules
        .pending
        .as_ref()
        .is_some_and(|p| txn.validate_pending(p).is_err())
    {
        txn.rules_mut().pending = None;
    }
    Ok(())
}
fn validate_combat_state(txn: &RulesTxn) -> Result<(), String> {
    let answers = &txn.state.rules.assign_as_unblocked;
    if answers.windows(2).any(|pair| pair[0].0 >= pair[1].0)
        || answers.iter().any(|(id, _)| {
            !txn.state
                .rules
                .combat
                .iter()
                .any(|a| a.attacker == *id && a.blocked)
        })
    {
        return Err("combat damage choice invariant".into());
    }
    // CR 508.6, 702.121a: this is the historical set of players attacked
    // directly by declared attackers, in seat order. Neither attackers
    // removed later nor tokens created attacking change that set.
    let defenders = &txn.state.rules.combat_defenders;
    if (!defenders.is_empty()
        && (!txn.state.rules.combat_declared || txn.state.rules.turn.step.phase() != Phase::Combat))
        || defenders.windows(2).any(|pair| pair[0] >= pair[1])
        || defenders.iter().any(|p| {
            !txn.state.rules.original_seating.contains(p) || Some(*p) == txn.state.rules.active
        })
    {
        return Err("declared combat defender invariant".into());
    }
    // CR509.1g/506.4: an orphan blocker may have no damage link, but every
    // retained member is the exact creature still in combat. Declaration
    // provenance (including coherent extra members) is proved by replay.
    let mut creatures = BTreeMap::new();
    for object in txn.state.rules.blocking_creatures.iter() {
        creatures.insert(*object, txn.is_battlefield_creature(*object)?);
    }
    if txn.state.rules.blocking_creatures.iter().any(|object| {
        !creatures[object]
            || !txn
                .current(*object)
                .is_ok_and(|o| txn.is_live(o.controller))
            || txn.state.rules.combat.iter().any(|a| a.attacker == *object)
    }) || txn.state.rules.combat.iter().any(|a| {
        a.blockers
            .iter()
            .any(|b| !txn.state.rules.blocking_creatures.contains(b))
    }) || (txn.state.rules.turn.step.phase() != Phase::Combat
        && !txn.state.rules.blocking_creatures.is_empty())
    {
        return Err("blocking creature membership invariant".into());
    }
    for (p, library) in &txn.state.rules.libraries {
        let actual = txn
            .state
            .rules
            .objects
            .values()
            .filter(|o| o.zone == (Zone::Library { owner: *p }))
            .map(|o| o.id.card)
            .collect::<BTreeSet<_>>();
        if library.iter().copied().collect::<BTreeSet<_>>() != actual
            || actual.len() != library.len()
        {
            return Err("library order membership invariant".into());
        }
    }
    if txn
        .state
        .rules
        .objects
        .values()
        .any(|o| o.marked_damage.is_negative())
    {
        return Err("negative damage".into());
    }
    Ok(())
}
