//! CR 615.5: a prevention effect's follow-up ("you gain life equal to the
//! damage prevented this way", "put a +1/+1 counter on it for each 1 damage
//! prevented this way") happens immediately after the damage event it
//! prevented damage in, before anything else, as one commit per effect in
//! timestamp order. The checker closes each body to gain life and counter
//! placements of the amount prevented (`kir::prevention_follow_up_valid`),
//! which commute, so no ordering choice exists.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use mtg_contracts::kir::{
    CounterPart, EventChange, Node, Ref, ReplacedEvent, Replacement, SetExpr, Verb,
};

/// One effect's follow-up for one damage event, read before the event
/// consumes its shields.
pub(super) struct FollowUp {
    order: (u64, u8, EffectKey),
    player: PlayerId,
    source: ObjectId,
    /// The object `EventObject(Damaged)` or `Source` names.
    recipient: Option<ObjectId>,
    prevented: Quantity,
    body: Box<Node>,
}

impl RulesTxn {
    #[inline]
    pub(super) fn prevention_follow_ups(
        &self,
        group: &effects::DamageGroup,
    ) -> Result<Vec<FollowUp>, String> {
        prevention_follow_ups(self, group)
    }

    #[inline]
    pub(super) fn run_prevention_follow_ups(
        &mut self,
        follow_ups: Vec<FollowUp>,
    ) -> Result<(), String> {
        run_prevention_follow_ups(self, follow_ups)
    }
}

fn prevention_follow_ups(
    txn: &RulesTxn,
    group: &effects::DamageGroup,
) -> Result<Vec<FollowUp>, String> {
    let mut totals: BTreeMap<EffectKey, Quantity> = BTreeMap::new();
    for a in group
        .applications
        .iter()
        .filter(|a| a.prevented > Quantity::zero())
    {
        totals.entry(a.effect).or_default().add(&a.prevented);
    }
    let mut follow_ups = Vec::new();
    for (key, prevented) in totals {
        let follow_up = match key {
            EffectKey::Resolved { id } => {
                let effect = txn
                    .state
                    .rules
                    .effects
                    .iter()
                    .find(|e| e.id == id)
                    .ok_or("missing applied prevention effect")?;
                let ResolvedEffectKind::Replacement {
                    replacement, bound, ..
                } = &effect.kind
                else {
                    continue;
                };
                let (ReplacedEvent::Damage(event), Some(body)) =
                    (&replacement.event, &replacement.then)
                else {
                    continue;
                };
                let recipient = match damage_rules::bound_recipient(event, bound) {
                    Some(TargetEntity::Object { object }) => Some(object),
                    _ => None,
                };
                FollowUp {
                    order: (effect.timestamp, 0, key),
                    player: effect.origin.controller,
                    source: effect.origin.source,
                    recipient,
                    prevented,
                    body: body.clone(),
                }
            }
            EffectKey::StaticAbility { source, ability } => {
                let Some((
                    holder,
                    Replacement {
                        change: EventChange::Prevent { .. },
                        then: Some(body),
                        ..
                    },
                )) = txn.live_damage_rule(source, ability)?
                else {
                    continue;
                };
                FollowUp {
                    order: (
                        holder.keyword_timestamp.unwrap_or(0),
                        holder.keyword_rank,
                        key,
                    ),
                    player: holder.controller,
                    source: holder.id,
                    recipient: Some(holder.id),
                    prevented,
                    body: body.clone(),
                }
            }
            _ => continue,
        };
        follow_ups.push(follow_up);
    }
    follow_ups.sort_by_key(|a| a.order);
    Ok(follow_ups)
}

fn run_prevention_follow_ups(txn: &mut RulesTxn, follow_ups: Vec<FollowUp>) -> Result<(), String> {
    for follow_up in follow_ups {
        let cause = BatchCause::PreventionFollowUp {
            player: follow_up.player,
            source: follow_up.source,
        };
        let steps = match &*follow_up.body {
            Node::Seq(steps) => steps.as_slice(),
            node => std::slice::from_ref(node),
        };
        for step in steps {
            let event = match step {
                // CR 800.4a: a player who has left gains no life.
                Node::Do(Verb::GainLife { .. }) if txn.is_live(follow_up.player) => {
                    ProposedEvent::GainLife {
                        player: follow_up.player,
                        amount: follow_up.prevented.clone(),
                    }
                }
                Node::Do(Verb::GainLife { .. }) => continue,
                Node::Do(Verb::PutCounters { parts }) => {
                    let [
                        CounterPart {
                            on:
                                SetExpr::One {
                                    object: Ref::Source | Ref::EventObject { .. },
                                },
                            counter,
                            ..
                        },
                    ] = parts.as_slice()
                    else {
                        return Err("unaudited prevention follow-up".into());
                    };
                    let object = follow_up
                        .recipient
                        .ok_or("prevention follow-up has no recipient")?;
                    // CR 400.7: a recipient that left the battlefield is a
                    // new object, which gets no counters.
                    if !txn
                        .current(object)
                        .is_ok_and(|o| o.zone == Zone::Battlefield && o.holds_counters())
                    {
                        continue;
                    }
                    ProposedEvent::PutCounters {
                        object,
                        counters: vec![CounterAmount {
                            counter: counter.clone(),
                            amount: follow_up.prevented.clone(),
                        }],
                    }
                }
                _ => return Err("unaudited prevention follow-up".into()),
            };
            txn.commit(event, cause.clone())?;
        }
    }
    Ok(())
}
