//! CR 603.2c, 603.2g and 700.1: group matching actual members, after
//! prevention and replacement, by the key specified in the event pattern.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
//!
//! Restore contract for a `Grouped` witness (`valid_grouped_match` and the
//! `Batch` arm of `valid_trigger_occurrence`): members are non-empty, within
//! the damage limit and strictly increasing; the trigger's event is the first
//! member's occurrence; every member is that occurrence or a leaf of the same
//! parent node in the same batch, the only shape one simultaneous publication
//! has; no two members describe the same entrant or damage hit; each member
//! matches a branch of the pattern, and recipient grouping names its player.
//! Source grouping requires all hits to agree on the full source appearance
//! projected into the event binding.
//! Restore proves only that the saved members are a shape one publication
//! could produce, not that they are its complete matching set, that the first
//! is its first matching member, or that a shared parent was simultaneous
//! rather than ordered (none of which rules state retains). Replay
//! authenticates those, as it authenticates every committed fact an
//! ungrouped witness names.
use super::invariants::Referents;
use super::*;
use kir::EventGroupBy;

/// CR 603.6c, 603.10a, 400.7e: use the observer's view of a departure
/// in the graveyard before the move, or of an arrival there afterwards.
/// Keep the same card evidence for individual and grouped matches.
pub(super) fn move_witness(
    observers: &RulesTxn,
    pattern: &EventPattern,
    witness: &TriggerEventWitness,
    players: PlayerView,
    identity: &impl Fn(&Ref) -> Option<ObjectId>,
) -> Result<Option<TriggerEventWitness>, String> {
    let (
        EventPattern::Moves {
            object,
            from,
            not_from,
            to,
        },
        TriggerEventWitness::ZoneChange {
            member,
            change,
            part,
            ..
        },
        Some(arrival),
    ) = (pattern, witness, witness.arrival())
    else {
        return Ok(None);
    };
    if !cast_zone_holds(*from, *not_from, change.from, players.you)
        || to.is_some_and(|zone| {
            !history_query::zone_matches(zone, Some(arrival.destination), players.you)
        })
    {
        return Ok(None);
    }
    let moved = if pattern.looks_back() {
        arrival.previous
    } else {
        arrival.successor
    };
    let card = if object.reads_characteristics() {
        if !observers.current(moved).is_ok_and(|c| {
            holds(
                object,
                Some(&observers.object_facts(c)),
                players,
                moved,
                identity,
            )
        }) {
            return Ok(None);
        }
        Some(Box::new(observers.object_before(moved)?))
    } else if identity_holds(object, moved, identity) {
        None
    } else {
        return Ok(None);
    };
    Ok(Some(TriggerEventWitness::ZoneChange {
        member: member.clone(),
        change: change.clone(),
        card,
        part: *part,
    }))
}

/// CR 603.6c, 603.10a, 700.4: whether `pattern` sees `leaving` die or leave,
/// as it last existed on the battlefield.
pub(super) fn departure_holds(
    observers: &RulesTxn,
    pattern: &EventPattern,
    witness: &TriggerEventWitness,
    leaving: Option<&Object>,
    players: PlayerView,
    identity: &impl Fn(&Ref) -> Option<ObjectId>,
) -> bool {
    let object = match pattern {
        EventPattern::Dies { object } if witness.dies() => object,
        EventPattern::LeavesBattlefield {
            object,
            without_dying,
            to,
        } if witness.leaves_to(*to, players.you) && !(*without_dying && witness.dies()) => object,
        _ => return false,
    };
    leaving.is_some_and(|leaving| {
        let facts = observers.object_facts(leaving);
        holds(object, Some(&facts), players, leaving.id, identity)
    })
}

/// CR 119.2-3, 119.9: whether `pattern` sees `player` gain or lose life.
pub(super) fn life_holds(
    pattern: &EventPattern,
    player: PlayerId,
    gain: bool,
    players: PlayerView,
) -> bool {
    match pattern {
        EventPattern::GainsLife { player: who } => gain && player_in(who, Some(player), players),
        EventPattern::LosesLife { player: who } => !gain && player_in(who, Some(player), players),
        _ => false,
    }
}

pub(super) fn damage_holds(
    pattern: &EventPattern,
    kind: DamageKind,
    damage: &ActualDamage,
    (source, target): (Frozen<'_>, Option<Frozen<'_>>),
    players: PlayerView,
    identity: &impl Fn(&Ref) -> Option<ObjectId>,
) -> bool {
    let EventPattern::DealsDamage {
        source: pred,
        dealer,
        kind: watched,
        recipient,
        permanent_recipient,
    } = pattern
    else {
        return false;
    };
    damage.amount > Quantity::zero()
        && watched.admits(kind == DamageKind::Combat)
        && recipient.as_ref().is_none_or(|recipient| {
            matches!(damage.recipient, DamageRecipient::Player { player }
                if player_in(recipient, Some(player), players))
        })
        && permanent_recipient.as_ref().is_none_or(|pred| {
            let DamageRecipient::Permanent { object } = damage.recipient else {
                return false;
            };
            target.is_some_and(|target| {
                target.facts.object == object
                    && target.facts.zone == Zone::Battlefield
                    && holds(pred, Some(&target), players, object, identity)
            })
        })
        && match dealer {
            kir::DamageDealer::Permanent => source.facts.zone == Zone::Battlefield,
            kir::DamageDealer::Spell => source.facts.zone == Zone::Stack,
            kir::DamageDealer::Source => true,
        }
        && holds(pred, Some(&source), players, damage.source.object, identity)
}

impl RulesTxn {
    #[inline]
    pub(super) fn grouped_match(
        &self,
        context: &ActualTriggerContext<'_>,
        witness: &TriggerEventWitness,
        pattern: &EventPattern,
        by: EventGroupBy,
        controller: PlayerView,
        identity: &impl Fn(&Ref) -> Option<ObjectId>,
    ) -> Result<Option<TriggerEventWitness>, String> {
        grouped_match(self, context, witness, pattern, by, controller, identity)
    }

    #[inline]
    pub(super) fn valid_grouped_match(
        &self,
        source: Referents<'_>,
        controller: PlayerView,
        definition: &TriggeredAbility,
        event: &EventPattern,
        player: Option<PlayerId>,
        members: &[GroupMember],
    ) -> Result<bool, String> {
        valid_grouped_match(self, source, controller, definition, event, player, members)
    }

    #[inline]
    fn grouped_member(
        &self,
        member: &Actual,
        pattern: &EventPattern,
        by: EventGroupBy,
        controller: PlayerView,
        identity: &impl Fn(&Ref) -> Option<ObjectId>,
    ) -> Result<Option<TriggerEventWitness>, String> {
        grouped_member(self, member, pattern, by, controller, identity)
    }

    #[inline]
    fn grouped_primitive(
        &self,
        member: &Actual,
        pattern: &EventPattern,
        by: EventGroupBy,
        controller: PlayerView,
        identity: &impl Fn(&Ref) -> Option<ObjectId>,
    ) -> Result<Option<TriggerEventWitness>, String> {
        grouped_primitive(self, member, pattern, by, controller, identity)
    }

    #[inline]
    pub(in crate::engine) fn settled_damage_source(
        &self,
        damage: &ActualDamage,
        resolving_source: Option<&ObjectBefore>,
    ) -> Result<Option<Box<ObjectBefore>>, String> {
        settled_damage_source(self, damage, resolving_source)
    }

    #[inline]
    pub(in crate::engine) fn frozen_event_fact<'a>(
        &'a self,
        facts: &'a ObjectBefore,
    ) -> Frozen<'a> {
        frozen_event_fact(self, facts)
    }
}

fn grouped_match(
    txn: &RulesTxn,
    context: &ActualTriggerContext<'_>,
    witness: &TriggerEventWitness,
    pattern: &EventPattern,
    by: EventGroupBy,
    players: PlayerView,
    identity: &impl Fn(&Ref) -> Option<ObjectId>,
) -> Result<Option<TriggerEventWitness>, String> {
    // CR 122.6: counters something enters with are a change of their own.
    let id = match (witness, &context.member) {
        (TriggerEventWitness::CounterChanged { member, .. }, _) => member,
        (_, Some(WitnessMember::Actual(id))) => id,
        _ => return Ok(None),
    };
    let seed = context
        .members
        .iter()
        .find(|member| member.id == *id)
        .ok_or("missing grouped event member")?;
    let player = (by == EventGroupBy::Recipient)
        .then(|| damage_player(seed))
        .flatten();
    let source = (by == EventGroupBy::Source)
        .then(|| damage_source(seed))
        .flatten();
    if (by == EventGroupBy::Recipient && player.is_none())
        || (by == EventGroupBy::Source && source.is_none())
    {
        return Ok(None);
    }
    // CR 120.9, 603.2c, 510.2: one occurrence per source, even when its
    // simultaneous damage hits multiple players or permanents. See the
    // Hidetsugu Consumes All // Vessel of the All-Consuming entry:
    // https://magic.wizards.com/en/news/feature/kamigawa-neon-dynasty-release-notes-2022-02-09
    // A group is only emitted from its first matching member. The group
    // boundary comes from settlement, so ordered siblings are independent.
    if txn
        .grouped_member(seed, pattern, by, players, identity)?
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
        same_group
            && player.is_none_or(|player| damage_player(member) == Some(player))
            && source.is_none_or(|source| damage_source(member) == Some(source))
    }) {
        if let Some(witness) = txn.grouped_member(member, pattern, by, players, identity)? {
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
fn valid_grouped_match(
    txn: &RulesTxn,
    source: Referents<'_>,
    players: PlayerView,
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
    if members.len() > txn.damage_limit()
        || player.is_some() != (*by == EventGroupBy::Recipient)
        || members.windows(2).any(|pair| pair[0].id >= pair[1].id)
    {
        return Ok(false);
    }
    // CR 603.2c: one publication, per the module's restore contract.
    fn parent(id: &EventId) -> Option<&[u32]> {
        id.occurrence.path.split_last().map(|(_, parent)| parent)
    }
    let mut seen = BTreeSet::new();
    for member in members {
        if (member.id.occurrence != first.id.occurrence
            && (member.id.occurrence.batch != first.id.occurrence.batch
                || parent(&member.id).is_none()
                || parent(&member.id) != parent(&first.id)))
            || !member_key(&member.witness).is_some_and(|key| seen.insert(key))
            || player.is_some_and(|player| {
                member
                    .witness
                    .player_for_role(kir::EventPlayerRole::DamagedPlayer, None)
                    != Some(player)
            })
            || matches!(&member.witness, TriggerEventWitness::ZoneChange { member: id, .. }
                    if *id != member.id)
            || !pattern.alternatives().any(|branch| {
                txn.validate_trigger_branch(
                    source,
                    players,
                    None,
                    (definition, branch, (&member.witness, &BTreeSet::new())),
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
    txn: &RulesTxn,
    member: &Actual,
    pattern: &EventPattern,
    by: EventGroupBy,
    players: PlayerView,
    identity: &impl Fn(&Ref) -> Option<ObjectId>,
) -> Result<Option<TriggerEventWitness>, String> {
    for branch in pattern.alternatives() {
        if let Some(witness) = txn.grouped_primitive(member, branch, by, players, identity)? {
            return Ok(Some(witness));
        }
    }
    Ok(None)
}
fn grouped_primitive(
    txn: &RulesTxn,
    member: &Actual,
    pattern: &EventPattern,
    by: EventGroupBy,
    players: PlayerView,
    identity: &impl Fn(&Ref) -> Option<ObjectId>,
) -> Result<Option<TriggerEventWitness>, String> {
    match pattern {
        EventPattern::Moves { .. } => {
            let Some(whole) = RulesTxn::actual_witness(member) else {
                return Ok(None);
            };
            for witness in [whole.clone()].into_iter().chain(whole.parts()) {
                let matched = move_witness(txn, pattern, &witness, players, identity)?;
                if matched.is_some() {
                    return Ok(matched);
                }
            }
            Ok(None)
        }
        EventPattern::Dies { .. } | EventPattern::LeavesBattlefield { .. } => {
            let whole = RulesTxn::actual_witness(member).filter(TriggerEventWitness::leaves);
            let leaving = (whole.as_ref().and_then(TriggerEventWitness::subject))
                .and_then(|id| txn.current(id).ok())
                .filter(|object| object.present_on_battlefield());
            Ok(whole
                .filter(|whole| departure_holds(txn, pattern, whole, leaving, players, identity)))
        }
        EventPattern::Enters {
            object: pred,
            from: None,
            created,
        } => {
            let Some(subject) = member.entrant() else {
                return Ok(None);
            };
            let witness = RulesTxn::actual_witness(member).ok_or("missing grouped entry")?;
            if !witness.entry_from_holds(None, *created, players.you) {
                return Ok(None);
            }
            if !pred.reads_characteristics() {
                return Ok(identity_holds(pred, subject, identity).then_some(witness));
            }
            let entrant = txn.object_before(subject)?;
            // CR 603.6a: as on the ungrouped path and at restore, the
            // entrant is read where it entered.
            let matched = entrant.zone == Zone::Battlefield
                && holds(
                    pred,
                    Some(&txn.frozen_event_fact(&entrant)),
                    players,
                    subject,
                    identity,
                );
            matched
                .then(|| entry_witness(&entrant, &witness))
                .transpose()
        }
        // CR 603.10, 701.9a: the discarded card where it was put.
        EventPattern::Discards {
            player,
            card: pred,
            cycled: false,
            cause: None,
        } => {
            let Some(Facet::ZoneAction(ZoneAction::Discard {
                player: discarding,
                cycled,
            })) = member.facet(FacetKind::ZoneAction)
            else {
                return Ok(None);
            };
            let movement = member.zone_change().ok_or("missing discard movement")?;
            if !player_in(player, Some(*discarding), players) {
                return Ok(None);
            }
            let card = if pred.reads_characteristics() {
                let facts = txn.object_before(movement.successor)?;
                let frozen = txn.frozen_event_fact(&facts);
                if !holds(pred, Some(&frozen), players, movement.successor, identity) {
                    return Ok(None);
                }
                Some(Box::new(facts))
            } else if identity_holds(pred, movement.successor, identity) {
                None
            } else {
                return Ok(None);
            };
            Ok(Some(TriggerEventWitness::Discarded {
                player: *discarding,
                movement: movement.clone(),
                controller_at_match: players.you,
                cycled: *cycled,
                x: None,
                cause: None,
                card,
                member: member.id.clone(),
            }))
        }
        EventPattern::DealsDamage { source: pred, .. } => {
            let Some(Facet::Damage {
                transaction,
                kind,
                hit,
                resolving_source,
                ..
            }) = member.facet(FacetKind::Damage)
            else {
                return Ok(None);
            };
            // CR 603.10, 608.2h: a group that supplies its dealer keeps the
            // same appearance whether the matching branch needed it or not.
            let appearance = if by == EventGroupBy::Source || pred.reads_characteristics() {
                txn.settled_damage_source(hit, resolving_source.as_deref())?
            } else {
                None
            };
            let frozen = txn.frozen_event_fact(appearance.as_deref().unwrap_or(&hit.source));
            Ok(
                damage_holds(pattern, *kind, hit, (frozen, None), players, identity).then(|| {
                    TriggerEventWitness::DamageDealt {
                        kind: *kind,
                        transaction: *transaction,
                        damage: hit.clone(),
                        match_source: appearance,
                        match_recipient: None,
                    }
                }),
            )
        }
        // CR 122.6, 603.2c: each kind on each holder is one change.
        EventPattern::CountersChanged { .. } => {
            let Some(change) = member.counters() else {
                return Ok(None);
            };
            let CounterHolder::Object { object, .. } = change.holder else {
                return Ok(None);
            };
            if !txn.current(object).is_ok_and(Object::holds_counters) {
                return Ok(None);
            }
            let holder = txn.object_before(object)?;
            Ok(counter_pattern_holds(
                pattern,
                change,
                &txn.frozen_event_fact(&holder),
                players,
                identity,
            )
            .then(|| TriggerEventWitness::CounterChanged {
                member: member.id.clone(),
                change: Box::new(change.clone()),
                holder: Box::new(holder),
                ordinal: None,
            }))
        }
        _ => Err("event pattern has no grouped member projection".into()),
    }
}
fn settled_damage_source(
    txn: &RulesTxn,
    damage: &ActualDamage,
    resolving_source: Option<&ObjectBefore>,
) -> Result<Option<Box<ObjectBefore>>, String> {
    // CR 603.10: read the current battlefield appearance after damage.
    // CR 113.7a, 608.2h: if a resolving instruction's dealer has left or
    // phased out (CR 702.26b), the damage-time receipt carries its last
    // battlefield appearance.
    let source = damage.source.object;
    match txn.current(source) {
        Ok(object) if object.present_on_battlefield() => {
            txn.object_before(source).map(Box::new).map(Some)
        }
        Ok(object) if object.phased_out.is_some() => Ok(resolving_source.cloned().map(Box::new)),
        Ok(_) => Ok(None),
        Err(_) => Ok(resolving_source.cloned().map(Box::new)),
    }
}
fn frozen_event_fact<'a>(txn: &'a RulesTxn, facts: &'a ObjectBefore) -> Frozen<'a> {
    Frozen {
        mana_value: None,
        game: txn,
        facts,
        token: txn.is_token_card(facts.components()),
        live: txn.is_live(facts.controller),
        commander: txn.commander_of(facts.components()),
    }
}

/// What one grouped member describes: each entrant and each damage hit is
/// one actual member, so a repeat is not a member of the occurrence.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum MemberKey {
    Entrant(ObjectId),
    Hit(DamageTransactionId, DamageId),
    Counters(ObjectId, kir::CounterKind),
}

fn member_key(witness: &TriggerEventWitness) -> Option<MemberKey> {
    match witness {
        TriggerEventWitness::Entered { entrant, .. } => Some(MemberKey::Entrant(entrant.object)),
        TriggerEventWitness::ZoneChange { change, part, .. } => {
            Some(MemberKey::Entrant(part.unwrap_or(change.successor)))
        }
        TriggerEventWitness::TokenEntered { object } => Some(MemberKey::Entrant(*object)),
        TriggerEventWitness::Discarded { movement, .. } => {
            Some(MemberKey::Entrant(movement.successor))
        }
        TriggerEventWitness::DamageDealt {
            transaction,
            damage,
            ..
        } => Some(MemberKey::Hit(*transaction, damage.id)),
        TriggerEventWitness::CounterChanged { change, holder, .. } => {
            Some(MemberKey::Counters(holder.object, change.counter.clone()))
        }
        _ => None,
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

fn damage_source(member: &Actual) -> Option<ObjectId> {
    match member.facet(FacetKind::Damage)? {
        Facet::Damage { hit, .. } => Some(hit.source.object),
        _ => None,
    }
}

pub(super) fn witnessed_damage_source(witness: &TriggerEventWitness) -> Option<ObjectId> {
    match witness {
        TriggerEventWitness::DamageDealt { damage, .. } => Some(damage.source.object),
        _ => None,
    }
}
