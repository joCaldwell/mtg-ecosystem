//! CR 603.2c, 603.2g and 700.1: group matching actual members, after
//! prevention and replacement, by the key specified in the event pattern.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;
use kir::EventGroupBy;

pub(super) fn damage_holds(
    pattern: &EventPattern,
    kind: DamageKind,
    damage: &ActualDamage,
    source: Option<Frozen<'_>>,
    controller: PlayerId,
    identity: &impl Fn(&Ref) -> Option<ObjectId>,
) -> bool {
    let EventPattern::DealsDamage {
        source: pred,
        combat,
        recipient,
    } = pattern
    else {
        return false;
    };
    damage.amount > Quantity::zero()
        && (!*combat || kind == DamageKind::Combat)
        && matches!(damage.recipient, DamageRecipient::Player { player }
            if player_in(recipient, Some(player), controller))
        // CR 609.7: identity tests still work if the source left the
        // battlefield. Characteristics read its actual battlefield appearance.
        && if pred.reads_characteristics() {
            source.is_some_and(|source| {
                source.facts.object == damage.source.object
                    && source.facts.zone == Zone::Battlefield
                    && holds(pred, Some(&source), controller, damage.source.object, identity)
            })
        } else {
            identity_holds(pred, damage.source.object, identity)
        }
}

impl RulesTxn {
    pub(super) fn grouped_match(
        &self,
        context: &ActualTriggerContext<'_>,
        pattern: &EventPattern,
        by: EventGroupBy,
        controller: PlayerId,
        identity: &impl Fn(&Ref) -> Option<ObjectId>,
    ) -> Result<Option<TriggerEventWitness>, String> {
        let Some(WitnessMember::Actual(id)) = &context.member else {
            return Ok(None);
        };
        let seed = context
            .members
            .iter()
            .find(|member| member.id == *id)
            .ok_or("missing grouped event member")?;
        let player = match by {
            EventGroupBy::Event => None,
            EventGroupBy::Recipient => match damage_player(seed) {
                Some(player) => Some(player),
                None => return Ok(None),
            },
        };
        // A group is only emitted from its first matching member. The group
        // boundary comes from settlement, so ordered siblings are independent.
        if self
            .grouped_member(seed, pattern, controller, identity)?
            .is_none()
        {
            return Ok(None);
        }
        let mut matching = Vec::new();
        for member in context.all.iter().flatten().filter(|member| {
            let same_group = match &seed.group {
                Some(group) => member.group.as_ref() == Some(group),
                None => member.group.is_none() && member.id.occurrence == seed.id.occurrence,
            };
            same_group && player.is_none_or(|player| damage_player(member) == Some(player))
        }) {
            if let Some(witness) = self.grouped_member(member, pattern, controller, identity)? {
                if matching.is_empty() && member.id != seed.id {
                    return Ok(None);
                }
                matching.push(GroupMember {
                    id: member.id.clone(),
                    witness,
                });
            }
        }
        Ok(Some(TriggerEventWitness::Grouped {
            player,
            members: matching,
        }))
    }

    pub(super) fn valid_grouped_match(
        &self,
        source: ObjectId,
        controller: PlayerId,
        definition: &TriggeredAbility,
        event: &EventPattern,
        player: Option<PlayerId>,
        members: &[GroupMember],
    ) -> Result<bool, String> {
        let EventPattern::Grouped { pattern, by } = event else {
            return Ok(false);
        };
        let Some(first) = members.first() else {
            return Ok(false);
        };
        if members.len() > self.damage_limit()
            || player.is_some() != (*by == EventGroupBy::Recipient)
            || members.windows(2).any(|pair| pair[0].id >= pair[1].id)
        {
            return Ok(false);
        }
        for member in members {
            if member.id.occurrence.batch != first.id.occurrence.batch
                || player.is_some_and(|player| member.witness.binding_player() != Some(player))
                || matches!(&member.witness, TriggerEventWitness::ZoneChange { member: id, .. }
                    if *id != member.id)
                || !pattern.alternatives().any(|branch| {
                    self.validate_trigger_branch(
                        source,
                        controller,
                        None,
                        (definition, branch, (&member.witness, false)),
                    )
                    .is_ok()
                })
            {
                return Ok(false);
            }
        }
        Ok(true)
    }

    fn grouped_member(
        &self,
        member: &Actual,
        pattern: &EventPattern,
        controller: PlayerId,
        identity: &impl Fn(&Ref) -> Option<ObjectId>,
    ) -> Result<Option<TriggerEventWitness>, String> {
        for branch in pattern.alternatives() {
            if let Some(witness) = self.grouped_primitive(member, branch, controller, identity)? {
                return Ok(Some(witness));
            }
        }
        Ok(None)
    }

    fn grouped_primitive(
        &self,
        member: &Actual,
        pattern: &EventPattern,
        controller: PlayerId,
        identity: &impl Fn(&Ref) -> Option<ObjectId>,
    ) -> Result<Option<TriggerEventWitness>, String> {
        match pattern {
            EventPattern::Enters { object: pred } => {
                let Some(subject) = member.entrant() else {
                    return Ok(None);
                };
                let witness = Self::actual_witness(member).ok_or("missing grouped entry")?;
                if !pred.reads_characteristics() {
                    return Ok(identity_holds(pred, subject, identity).then_some(witness));
                }
                let entrant = self.object_before(subject)?;
                let matched = holds(
                    pred,
                    Some(&self.frozen_event_fact(&entrant)),
                    controller,
                    subject,
                    identity,
                );
                matched
                    .then(|| entry_witness(&entrant, &witness))
                    .transpose()
            }
            EventPattern::DealsDamage { source: pred, .. } => {
                let Some(Facet::Damage {
                    transaction,
                    kind,
                    hit,
                    ..
                }) = member.facet(FacetKind::Damage)
                else {
                    return Ok(None);
                };
                let appearance = if pred.reads_characteristics() {
                    self.settled_damage_source(hit)?
                } else {
                    None
                };
                let frozen = appearance
                    .as_deref()
                    .map(|facts| self.frozen_event_fact(facts));
                Ok(
                    damage_holds(pattern, *kind, hit, frozen, controller, identity).then(|| {
                        TriggerEventWitness::DamageDealt {
                            kind: *kind,
                            transaction: *transaction,
                            damage: hit.clone(),
                            match_source: appearance,
                        }
                    }),
                )
            }
            _ => Err("event pattern has no grouped member projection".into()),
        }
    }

    pub(super) fn settled_damage_source(
        &self,
        damage: &ActualDamage,
    ) -> Result<Option<Box<ObjectBefore>>, String> {
        let source = damage.source.object;
        self.current(source)
            .is_ok_and(Object::present_on_battlefield)
            .then(|| self.object_before(source).map(Box::new))
            .transpose()
    }

    pub(super) fn frozen_event_fact<'a>(&self, facts: &'a ObjectBefore) -> Frozen<'a> {
        Frozen {
            facts,
            token: self.state.rules.tokens.contains_key(&facts.object.card),
            live: self.is_live(facts.controller),
        }
    }
}

fn damage_player(member: &Actual) -> Option<PlayerId> {
    let Some(Facet::Damage { hit, .. }) = member.facet(FacetKind::Damage) else {
        return None;
    };
    match hit.recipient {
        DamageRecipient::Player { player } => Some(player),
        DamageRecipient::Permanent { .. } => None,
    }
}
