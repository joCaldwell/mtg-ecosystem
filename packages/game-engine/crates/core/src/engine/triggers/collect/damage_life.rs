//! Damage, prevention, permanent-damaged, and life-gain trigger witness collection.
use crate::engine::triggers::TriggerEventWitness;
use crate::engine::{
    Actual, DamageGroup, DamageKind, DamageRecipient, DamageSettlement, EffectKey, Facet,
    FacetKind, ObjectId, PlayerId, Quantity, RulesTxn,
};

/// CR 615.13: what each prevention effect prevented of the damage this event
/// would have dealt to each player, however many sources would deal it. Damage
/// whose recipient left is neither dealt nor prevented.
pub(super) fn prevented_damage(
    group: &DamageGroup,
    settled: &DamageSettlement,
) -> impl Iterator<Item = TriggerEventWitness> {
    let mut prevented: Vec<(EffectKey, PlayerId, Quantity)> = vec![];
    for (hit, recipient, application) in group.received() {
        let DamageRecipient::Player { player } = recipient else {
            continue;
        };
        if settled.cancelled.contains(&hit.id) || application.prevented <= Quantity::zero() {
            continue;
        }
        let same = |row: &&mut (EffectKey, PlayerId, Quantity)| {
            (row.0, row.1) == (application.effect, player)
        };
        match prevented.iter_mut().find(same) {
            Some((_, _, amount)) => amount.add(&application.prevented),
            None => prevented.push((application.effect, player, application.prevented.clone())),
        }
    }
    let rows = prevented.into_iter().zip(0..);
    rows.map(
        |((_, player, amount), ordinal)| TriggerEventWitness::DamagePrevented {
            player,
            amount,
            ordinal,
            controller_at_match: player,
        },
    )
}

pub(super) fn collect_damage_dealt(
    txn: &RulesTxn,
    members: &[Actual],
    witnesses: &mut Vec<TriggerEventWitness>,
) -> Result<(), String> {
    for member in members {
        // CR 120.4b, 120.8, 510.2, 603.2g, 615.6: only positive
        // published hits witness damage dealt by a source.
        // Witness collection queues triggers without changing the
        // battlefield appearance already visible after this occurrence.
        if let Some(Facet::Damage {
            transaction,
            kind,
            hit,
            resolving_source,
            ..
        }) = member.facet(FacetKind::Damage)
            && hit.amount > Quantity::zero()
        {
            witnesses.push(TriggerEventWitness::DamageDealt {
                kind: *kind,
                transaction: *transaction,
                damage: hit.clone(),
                match_source: txn.settled_damage_source(hit, resolving_source.as_deref())?,
                match_recipient: None,
            });
        }
    }
    Ok(())
}

pub(super) fn collect_life_changes(members: &[Actual], witnesses: &mut Vec<TriggerEventWitness>) {
    // CR 119.9, 120.3f: each source's positive life gain is its own
    // life-gain event; lifelink gains arrive grouped by source. CR 120.3a,
    // 510.2: the damage one player is dealt at once is one loss.
    for member in members {
        let Some(Facet::Life(change)) = member.facet(FacetKind::Life) else {
            continue;
        };
        if change.current != change.previous {
            witnesses.push(TriggerEventWitness::LifeChanged {
                player: change.player,
                gain: change.current > change.previous,
                amount: change.amount(),
                controller_at_match: change.player,
                member: member.id.clone(),
            });
        }
    }
}

pub(super) fn collect_permanent_damaged(
    before: &RulesTxn,
    members: &[Actual],
    witnesses: &mut Vec<TriggerEventWitness>,
) -> Result<(), String> {
    // CR 120.3, 603.2c: each permanent dealt positive damage by this
    // simultaneous event, once however many sources dealt it.
    let damaged = members.iter().filter_map(|member| {
        let Some(Facet::Damage { kind, hit, .. }) = member.facet(FacetKind::Damage) else {
            return None;
        };
        match hit.recipient {
            DamageRecipient::Permanent { object } => Some((*kind, object, &hit.amount)),
            DamageRecipient::Player { .. } => None,
        }
    });
    let mut totals: Vec<(DamageKind, ObjectId, Quantity)> = Vec::new();
    for (kind, object, amount) in damaged {
        match totals.iter_mut().find(|(_, seen, _)| *seen == object) {
            Some((_, _, total)) => total.add(amount),
            None => totals.push((kind, object, amount.clone())),
        }
    }
    for (kind, object, amount) in totals {
        if before
            .current(object)
            .is_ok_and(|o| o.present_on_battlefield())
        {
            let facts = before.object_before(object)?;
            witnesses.push(TriggerEventWitness::PermanentDamaged {
                kind,
                controller_at_match: facts.controller,
                recipient: Box::new(facts),
                amount,
            });
        }
    }
    Ok(())
}
