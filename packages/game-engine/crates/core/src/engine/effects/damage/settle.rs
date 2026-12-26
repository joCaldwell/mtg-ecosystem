//! Damage settlement, life loss/gain results, and damage-driven counter placements.
use std::collections::{BTreeMap, BTreeSet};

use mtg_contracts::{Keyword, KeywordAbility, kir::CounterKind};

use crate::engine::counter_placement::SettledCounterPlacement;
use crate::engine::{
    ActualDamage, CardId, CommanderDamageResult, CounterAmount, DamageGroup, DamageId, DamageKind,
    DamagePlacement, DamageRecipient, DamageResult, DamageSettlement, EventFacts, LifelinkGain,
    ObjectBefore, ObjectId, PlayerId, PreEventFacts, PreparedDamage, Quantity, RulesTxn,
    TargetEntity, Zone,
};

impl RulesTxn {
    #[inline]
    pub(in crate::engine) fn write_damage(
        &mut self,
        tx: &DamageGroup,
        before: &PreEventFacts,
    ) -> Result<EventFacts, String> {
        write_damage(self, tx, before)
    }
}

#[derive(Default)]
struct DamageTotals {
    total: Quantity,
    ordinary: Quantity,
    creature: bool,
}

struct CounterGroup {
    chooser: PlayerId,
    witness: DamagePlacement,
    amount: Quantity,
}

fn validate_damage_source_appearance(
    txn: &RulesTxn,
    d: &PreparedDamage,
    appearance: &ObjectBefore,
) -> Result<(), String> {
    txn.validate_fact_identity(appearance)?;
    if appearance.object != d.source.object
        || appearance.owner != d.source.owner
        || appearance.default_controller != d.source.default_controller
        || appearance.zone != d.source.zone
        || !txn.seating().has(appearance.controller)
        || !txn.seating().has(appearance.default_controller)
        || appearance.marked_damage.is_negative()
        || txn
            .state
            .rules
            .cards
            .get(&appearance.object.card)
            .is_none_or(|card| card.owner != appearance.owner)
    {
        return Err("invalid damage-time source appearance".into());
    }
    Ok(())
}

fn write_damage(
    txn: &mut RulesTxn,
    tx: &DamageGroup,
    before: &PreEventFacts,
) -> Result<EventFacts, String> {
    let mut hits = vec![];
    let mut cancelled = vec![];
    let mut totals: BTreeMap<DamageRecipient, DamageTotals> = BTreeMap::new();
    let mut commanders: BTreeMap<(CardId, PlayerId), Quantity> = BTreeMap::new();
    let mut counter_groups = BTreeMap::new();
    let mut gains: BTreeMap<(ObjectId, PlayerId), Quantity> = BTreeMap::new();
    let mut deathtouch = BTreeSet::new();
    for d in &tx.entries {
        if d.amount.is_negative() || d.original_amount <= Quantity::zero() {
            return Err("invalid final damage quantity".into());
        }
        let Some(chooser) = txn.recipient_chooser(&d.recipient)? else {
            cancelled.push(d.id);
            continue;
        };
        let Some(ref joined) = tx.combined(d, None) else {
            continue;
        };
        let d = joined.as_ref();

        // CR 608.2h, 702.2e, 702.15c, 702.80b, 702.90d: all damage
        // keywords and the placer use the same current or last-known source.
        let appearance = before
            .damage_sources
            .get(d.id.0 as usize)
            .ok_or("missing damage-time source appearance")?;
        validate_damage_source_appearance(txn, d, appearance)?;

        let mut infect = false;
        let mut wither = false;
        let mut has_lifelink = false;
        let mut has_deathtouch = false;
        for keyword in &appearance.keywords {
            match keyword.name {
                KeywordAbility::Infect => infect = true,
                KeywordAbility::Wither => wither = true,
                KeywordAbility::Lifelink => has_lifelink = true,
                KeywordAbility::Deathtouch => has_deathtouch = true,
                _ => {}
            }
        }

        let total = match totals.entry(d.recipient) {
            std::collections::btree_map::Entry::Occupied(entry) => entry.into_mut(),
            std::collections::btree_map::Entry::Vacant(entry) => entry.insert(DamageTotals {
                creature: match d.recipient {
                    DamageRecipient::Permanent { object } => txn.is_battlefield_creature(object)?,
                    DamageRecipient::Player { .. } => false,
                },
                ..Default::default()
            }),
        };
        total.total.add(&d.amount);

        // CR 120.3a–f: choose the life/mark/counter result for each hit.
        // Loyalty, lifelink, deathtouch and commander damage read the full hit.
        let toxic = Keyword::total(&appearance.keywords, KeywordAbility::Toxic);
        let places_counters = match d.recipient {
            DamageRecipient::Player { player } => {
                if tx.kind == DamageKind::Combat {
                    for card in txn.commander_cards(d.source.components()) {
                        commanders.entry((card, player)).or_default().add(&d.amount);
                    }
                }
                infect
            }
            DamageRecipient::Permanent { object } => {
                if total.creature && has_deathtouch {
                    deathtouch.insert(object);
                }
                total.creature && (wither || infect)
            }
        };
        // CR 120.3g, 702.164c: combat damage to a player also gives poison
        // counters equal to the source's total toxic value, once.
        let to_player = matches!(d.recipient, DamageRecipient::Player { .. });
        let poisons = tx.kind == DamageKind::Combat && to_player && toxic > Quantity::zero();
        for (placed, by_toxic) in [(places_counters, false), (poisons, true)] {
            if !placed {
                continue;
            }
            let group = counter_groups
                .entry((d.recipient, d.source.object, by_toxic))
                .or_insert_with(|| CounterGroup {
                    chooser,
                    witness: DamagePlacement {
                        hits: vec![],
                        placer: appearance.controller,
                        toxic: by_toxic,
                    },
                    amount: Quantity::zero(),
                });
            if group.witness.placer != appearance.controller {
                return Err("inconsistent damage-time source controller".into());
            }
            group.witness.hits.push(d.id);
            if by_toxic {
                group.amount = toxic.clone();
            } else {
                group.amount.add(&d.amount);
            }
        }
        if !places_counters {
            total.ordinary.add(&d.amount);
        }
        if has_lifelink && txn.is_live(appearance.controller) {
            gains
                .entry((d.source.object, appearance.controller))
                .or_default()
                .add(&d.amount);
        }
        hits.push(ActualDamage {
            id: d.id,
            source: d.source.clone(),
            controller: d.controller,
            recipient: d.recipient,
            amount: d.amount.clone(),
            excess: Quantity::zero(),
        });
    }
    let mut unread: BTreeMap<ObjectId, &Quantity> = (totals.iter())
        .filter_map(|(recipient, dealt)| match recipient {
            DamageRecipient::Permanent { object } => Some((*object, &dealt.total)),
            DamageRecipient::Player { .. } => None,
        })
        .collect();
    for hit in hits.iter_mut().rev() {
        if let DamageRecipient::Permanent { object } = hit.recipient
            && let Some(dealt) = unread.remove(&object)
        {
            hit.excess = excess_damage(txn, object, dealt, deathtouch.contains(&object))?;
        }
    }

    apply_damage_settlement(
        txn,
        tx,
        totals,
        commanders,
        counter_groups,
        gains,
        deathtouch,
        hits,
        cancelled,
    )
}

/// CR 120.10: how much of the damage `object` is dealt at once is more than
/// lethal, or more than its loyalty; the greatest where it is both kinds. One
/// from a source with deathtouch is lethal (CR 120.4a, 702.2c).
fn excess_damage(
    txn: &RulesTxn,
    object: ObjectId,
    dealt: &Quantity,
    deathtouch: bool,
) -> Result<Quantity, String> {
    let mut excess = Quantity::zero();
    let row = txn.current(object)?;
    let mut beyond = |lethal: Quantity| {
        let mut over = dealt.clone();
        over.subtract(&lethal.max(Quantity::zero()));
        excess = std::mem::take(&mut excess).max(over);
    };
    if txn.is_battlefield_creature(object)? {
        let toughness = txn.characteristics(object)?.toughness;
        let mut lethal = toughness.ok_or("missing damaged toughness")?;
        lethal.subtract(&row.marked_damage);
        beyond(if deathtouch {
            lethal.min(1.into())
        } else {
            lethal
        });
    }
    if txn.is_battlefield_planeswalker(object) {
        beyond(row.loyalty_counters.clone());
    }
    Ok(excess)
}

#[allow(clippy::too_many_arguments)]
fn apply_damage_settlement(
    txn: &mut RulesTxn,
    tx: &DamageGroup,
    totals: BTreeMap<DamageRecipient, DamageTotals>,
    commanders: BTreeMap<(CardId, PlayerId), Quantity>,
    counter_groups: BTreeMap<(DamageRecipient, ObjectId, bool), CounterGroup>,
    gains: BTreeMap<(ObjectId, PlayerId), Quantity>,
    deathtouch: BTreeSet<ObjectId>,
    hits: Vec<ActualDamage>,
    cancelled: Vec<DamageId>,
) -> Result<EventFacts, String> {
    // CR 120.4c: replacements for results share the state before any result.
    let prior = txn.fork();
    let rank: BTreeMap<_, _> = prior
        .apnap_seats()
        .enumerate()
        .map(|(i, p)| (p, i))
        .collect();
    let placements = settle_damage_placements(txn, &prior, counter_groups, &rank)?;
    // CR 120.3a, 616.1: each player's damage is one loss of life. Ask about
    // simultaneous losses in APNAP order.
    let mut losses: Vec<_> = (totals.iter())
        .filter_map(|(recipient, total)| match recipient {
            DamageRecipient::Player { player } => Some((*player, total.ordinary.clone())),
            DamageRecipient::Permanent { .. } => None,
        })
        .collect();
    losses.sort_by_key(|(player, _)| rank[player]);
    let mut lost = BTreeMap::new();
    for (player, amount) in losses {
        let settled = txn.defer_replacement(prior.replace_life_loss(player, &amount))?;
        lost.insert(player, txn.apply_life_loss(settled)?);
    }
    let mut results = vec![];
    for (recipient, total) in totals {
        match recipient {
            DamageRecipient::Player { player } => {
                let change = lost.remove(&player).ok_or("missing life loss")?;
                results.push(DamageResult {
                    recipient,
                    previous: change.previous,
                    current: change.current,
                });
            }
            DamageRecipient::Permanent { object } => {
                if let Some(result) = txn.apply_permanent_damage(
                    object,
                    prior
                        .is_battlefield_planeswalker(object)
                        .then_some(&total.total),
                    total.creature.then_some(&total.ordinary),
                )? {
                    results.push(result);
                }
            }
        }
    }

    // CR 120.4, 400.7: damage from a departed source cannot mark
    // the permanent its card may have become since.
    for hit in &hits {
        if let Some(source) = txn.rules_mut().objects.get_mut(&hit.source.object.card)
            && source.id == hit.source.object
            && source.zone == Zone::Battlefield
        {
            source.dealt_damage = true;
        }
    }
    for object in deathtouch {
        txn.rules_mut()
            .objects
            .get_mut(&object.card)
            .ok_or("missing deathtouch recipient")?
            .deathtouch_damage = true;
    }
    // CR 702.15e: one life gain per source, including a source that hits
    // several recipients at the same time.
    let mut life_gains = vec![];
    // CR 101.4, 616.1: ask simultaneous gain choices in APNAP
    // order, retaining source order within one player's gains.
    let mut gains: Vec<_> = gains.into_iter().collect();
    gains.sort_by_key(|((_, player), _)| rank[player]);
    for ((source, player), amount) in gains {
        let application = prior.replace_life_gain(player, Some(source), &amount);
        let application = txn.defer_replacement(application)?;
        let change = txn.apply_life_gain(application)?;
        life_gains.push(LifelinkGain {
            source,
            player,
            amount: change.amount(),
            previous: change.previous,
            current: change.current,
        });
    }
    // Freeze the balances for the native trace. Publication writes the
    // commander ledger from the same positive combat damage members.
    let mut commander_damage = vec![];
    for ((commander, recipient), amount) in commanders {
        let previous = txn
            .state
            .rules
            .commanders
            .history(commander)
            .and_then(|h| h.combat_damage.get(&recipient))
            .cloned()
            .unwrap_or_default();
        let mut current = previous.clone();
        current.add(&amount);
        commander_damage.push(CommanderDamageResult {
            commander,
            recipient,
            amount,
            previous,
            current,
        });
    }
    txn.consume_prevention_shields(tx)?;
    Ok(EventFacts {
        damage: Some(DamageSettlement {
            transaction: tx.id,
            hits,
            results,
            commander_damage,
            cancelled,
            life_gains,
            placements,
        }),
        ..Default::default()
    })
}

fn settle_damage_placements(
    txn: &mut RulesTxn,
    prior: &RulesTxn,
    groups: BTreeMap<(DamageRecipient, ObjectId, bool), CounterGroup>,
    rank: &BTreeMap<PlayerId, usize>,
) -> Result<Vec<DamagePlacement>, String> {
    // CR 616.1: ask affected controllers in APNAP order. For one chooser,
    // visit individual sources in order, even across different holders.
    let mut groups: Vec<_> = groups.into_iter().collect();
    groups.sort_by_key(|((recipient, source, toxic), group)| {
        (rank[&group.chooser], *source, *recipient, *toxic)
    });

    let mut permanents = BTreeMap::<ObjectId, Vec<_>>::new();
    let mut placements = Vec::with_capacity(groups.len());
    for ((recipient, source, _), group) in groups {
        match recipient {
            DamageRecipient::Permanent { object } => {
                let counter = CounterAmount {
                    counter: CounterKind::MinusOneMinusOne,
                    amount: group.amount,
                };
                // CR 120.4c, 614.16: damage itself produces the placement.
                // A replacement can then make effect-only rules eligible.
                let application = prior.counter_placement_application(
                    TargetEntity::Object { object },
                    &counter,
                    false,
                    Some(group.witness.placer),
                    Some(source),
                );
                let application = txn.defer_replacement(application)?;
                permanents
                    .entry(object)
                    .or_default()
                    .push((group.witness, application));
            }
            DamageRecipient::Player { player } => {
                let counter = CounterAmount {
                    counter: recipient.damage_counter(),
                    amount: group.amount,
                };
                let application = prior.counter_placement_application(
                    TargetEntity::Player { player },
                    &counter,
                    false,
                    Some(group.witness.placer),
                    Some(source),
                );
                let application = txn.defer_replacement(application)?;
                txn.settle_player_counter_placement(application)?;
                placements.push(group.witness);
            }
        }
    }
    for (object, mut group) in permanents {
        // Stable ordering keeps exact-source applications in order for
        // placements by the same player on this holder.
        group.sort_by_key(|(placement, _)| placement.placer);
        let rows = group
            .into_iter()
            .map(|(placement, application)| {
                let placer = Some(placement.placer);
                placements.push(placement);
                SettledCounterPlacement {
                    placer,
                    application,
                }
            })
            .collect();
        txn.settle_counter_placement(object, rows, Some(prior))?;
    }
    Ok(placements)
}
