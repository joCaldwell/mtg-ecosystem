//! Combat damage assignment rules, trample/joint distributions, lethal checks, and allocation.

use std::collections::{BTreeMap, BTreeSet};

use mtg_contracts::kir::{CombatRule, DamageAssignment};
use mtg_contracts::{KeywordAbility, Quantity};

use crate::engine::{
    Candidate, CombatDistribution, CombatLethal, Frame, ObjectId, Rules, RulesTxn, candidate_index,
};

use super::rules::Asked;
use super::{Attacker, DamageOccurrence, DamageRecipient};

impl RulesTxn {
    // CR 101.1, 510.1a: the static rule changes the assignment amount.
    // https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
    #[inline]
    pub(super) fn combat_damage_amount(&self, source: ObjectId) -> Result<Quantity, String> {
        combat_damage_amount(self, source)
    }

    #[inline]
    pub(in crate::engine) fn assigns_with_toughness(
        &self,
        source: ObjectId,
    ) -> Result<bool, String> {
        assigns_with_toughness(self, source)
    }

    #[inline]
    pub(super) fn recipients(&self, source: ObjectId) -> Vec<ObjectId> {
        recipients(self, source)
    }

    #[inline]
    pub(super) fn needs_damage_split(&self, source: ObjectId, recipients: usize) -> bool {
        needs_damage_split(self, source, recipients)
    }

    // CR 510.1e, 702.19b: variable damage from separate attackers may
    // jointly satisfy a trample gate when they share a blocker.
    #[inline]
    pub(super) fn joint_damage_groups(
        &self,
        source: ObjectId,
        candidates: &mut Vec<Candidate<Rules>>,
    ) -> Result<Option<crate::engine::Shape<Rules>>, String> {
        joint_damage_groups(self, source, candidates)
    }

    #[inline]
    fn validate_split(
        &self,
        source: ObjectId,
        assignments: &[(ObjectId, Quantity)],
        defender: Option<(DamageRecipient, &Quantity)>,
    ) -> Result<(), String> {
        validate_split(self, source, assignments, defender)
    }

    /// CR510.4/702.7b/702.4b: actual first/double strike determines the extra step.
    #[inline]
    pub(in crate::engine) fn first_strikers(&self) -> Result<BTreeSet<ObjectId>, String> {
        first_strikers(self)
    }

    #[inline]
    fn assigns_in_damage_step(&self, object: ObjectId) -> Result<bool, String> {
        assigns_in_damage_step(self, object)
    }

    #[inline]
    pub(super) fn combat_defender(&self, attack: &Attacker) -> Option<DamageRecipient> {
        combat_defender(self, attack)
    }

    #[inline]
    pub(super) fn trample_defender(&self, source: ObjectId) -> Option<DamageRecipient> {
        trample_defender(self, source)
    }

    #[inline]
    pub(crate) fn lethal_requirement(
        &self,
        source: ObjectId,
        blocker: ObjectId,
    ) -> Result<Quantity, String> {
        lethal_requirement(self, source, blocker)
    }

    #[inline]
    fn blocker_damage_remaining(
        &self,
        source: ObjectId,
        blocker: ObjectId,
        include_choices: bool,
    ) -> Result<Quantity, String> {
        blocker_damage_remaining(self, source, blocker, include_choices)
    }

    #[inline]
    pub(super) fn store_damage_allocation(
        &mut self,
        source: ObjectId,
        allocations: Vec<(&Candidate<Rules>, Quantity)>,
    ) -> Result<(), String> {
        store_damage_allocation(self, source, allocations)
    }

    #[inline]
    pub(super) fn assign_damage(&mut self) -> Result<(), String> {
        assign_damage(self)
    }
}

fn combat_damage_amount(txn: &RulesTxn, source: ObjectId) -> Result<Quantity, String> {
    if assigns(txn, source, DamageAssignment::Nothing)? {
        return Ok(Quantity::zero());
    }
    let facts = txn.characteristics(source)?;
    let assigned = if txn.assigns_with_toughness(source)? {
        facts.toughness
    } else {
        facts.power
    };
    Ok(assigned
        .ok_or("missing combat damage characteristic")?
        .max(Quantity::zero()))
}
fn assigns_with_toughness(txn: &RulesTxn, source: ObjectId) -> Result<bool, String> {
    assigns(txn, source, DamageAssignment::WithToughness)
}
fn assigns(txn: &RulesTxn, source: ObjectId, wanted: DamageAssignment) -> Result<bool, String> {
    let live = txn.combat_rules(None, Asked::Damage)?;
    let on = txn.combat_rules_on(&live, source, None)?;
    Ok(on
        .iter()
        .flat_map(|live| &live.rules)
        .any(|rule| matches!(rule, CombatRule::Assign { damage } if *damage == wanted)))
}
/// CR 609.4, 510.1a–c: only a blocked attacker assigning damage has this choice,
/// and only while the answer can change what it is dealt to.
fn offers_unblocked(txn: &RulesTxn, attack: &Attacker) -> Result<bool, String> {
    let source = attack.attacker;
    Ok(attack.blocked
        && unblocked_choice(txn, source).is_none()
        && txn.assigns_in_damage_step(source)?
        && assigns(txn, source, DamageAssignment::AsThoughUnblocked)?
        && !assigns_only_to_defender(txn, attack)
        && txn.combat_damage_amount(source)? > Quantity::zero())
}
/// CR 510.1c, 702.19d-e: whether a blocked attacker's damage all goes where it
/// would unblocked: with no blocker left, or blocked by what it attacks alone.
fn assigns_only_to_defender(txn: &RulesTxn, attack: &Attacker) -> bool {
    let defender = txn.combat_defender(attack);
    match (
        attack.blockers.as_slice(),
        txn.trample_defender(attack.attacker),
    ) {
        ([], assigned) => assigned == defender,
        (&[object], None) => defender == Some(DamageRecipient::Permanent { object }),
        _ => false,
    }
}
/// A damage choice may instead be a distribution, including one for a blocker.
pub(super) fn is_unblocked_offer(txn: &RulesTxn, source: ObjectId) -> Result<bool, String> {
    match txn.state.rules.combat.iter().find(|a| a.attacker == source) {
        Some(attack) => offers_unblocked(txn, attack),
        None => Ok(false),
    }
}
/// The attacker's answer, if already given in this damage step.
fn unblocked_choice(txn: &RulesTxn, source: ObjectId) -> Option<bool> {
    let choices = &txn.state.rules.assign_as_unblocked;
    choices
        .binary_search_by_key(&source, |&(id, _)| id)
        .ok()
        .map(|i| choices[i].1)
}
fn recipients(txn: &RulesTxn, source: ObjectId) -> Vec<ObjectId> {
    let combat = &txn.state.rules.combat;
    if let Some(attack) = combat.iter().find(|a| a.attacker == source) {
        return attack.blockers.clone();
    }
    combat
        .iter()
        .filter(|a| a.blockers.contains(&source))
        .map(|a| a.attacker)
        .collect()
}
fn needs_damage_split(txn: &RulesTxn, source: ObjectId, recipients: usize) -> bool {
    unblocked_choice(txn, source) != Some(true)
        && (recipients > 1 || (recipients == 1 && txn.trample_defender(source).is_some()))
}
fn joint_damage_groups(
    txn: &RulesTxn,
    source: ObjectId,
    candidates: &mut Vec<Candidate<Rules>>,
) -> Result<Option<crate::engine::Shape<Rules>>, String> {
    let attacks = &txn.state.rules.combat;
    let mut variable = Vec::new();
    for attack in attacks {
        if txn.assigns_in_damage_step(attack.attacker)?
            && txn.needs_damage_split(attack.attacker, attack.blockers.len())
        {
            let total = txn.combat_damage_amount(attack.attacker)?;
            if total > Quantity::zero() {
                variable.push((attack, total));
            }
        }
    }
    if !variable.iter().any(|(a, _)| a.attacker == source)
        || !variable.iter().any(|(a, _)| {
            txn.trample_defender(a.attacker).is_some()
                && variable.iter().any(|(b, _)| {
                    let onto = txn.trample_defender(b.attacker);
                    a.attacker != b.attacker
                        && a.blockers.iter().any(|&object| {
                            b.blockers.contains(&object)
                                || onto == Some(DamageRecipient::Permanent { object })
                        })
                })
        })
    {
        return Ok(None);
    }
    let mut groups = Vec::new();
    let mut blocker_buckets = BTreeMap::<ObjectId, (Vec<u32>, Vec<u32>)>::new();
    let mut debtors = Vec::new();
    let mut bucket = 0u32;
    for (attack, total) in variable {
        let source = candidate_index(
            candidates,
            Candidate::Object {
                object: attack.attacker,
            },
        );
        let mut blockers = attack.blockers.clone();
        blockers.sort_by_key(|b| txn.current(*b).ok().and_then(|o| o.keyword_timestamp));
        let deathtouch = txn.has_keyword(attack.attacker, KeywordAbility::Deathtouch)?;
        let mut recipients = Vec::new();
        for blocker in blockers {
            recipients.push(candidate_index(
                candidates,
                Candidate::Object { object: blocker },
            ));
            let (damage, lethal) = blocker_buckets.entry(blocker).or_default();
            damage.push(bucket);
            if deathtouch {
                lethal.push(bucket);
            }
            bucket += 1;
        }
        let mut player_bucket = None;
        if let Some(defender) = txn.trample_defender(attack.attacker) {
            let candidate = match defender {
                DamageRecipient::Player { player } => Candidate::Player { player },
                DamageRecipient::Permanent { object } => Candidate::Object { object },
            };
            recipients.push(candidate_index(candidates, candidate));
            if let DamageRecipient::Permanent { object } = defender {
                let (damage, lethal) = blocker_buckets.entry(object).or_default();
                damage.push(bucket);
                if deathtouch {
                    lethal.push(bucket);
                }
            }
            player_bucket = Some(bucket);
            bucket += 1;
        }
        debtors.push((player_bucket, attack));
        groups.push(CombatDistribution {
            source,
            total,
            recipients,
        });
    }
    let (mut lethal, mut others) = (Vec::new(), Vec::new());
    for (player_bucket, attack) in debtors {
        for &blocker in &attack.blockers {
            let remaining = txn.blocker_damage_remaining(attack.attacker, blocker, false)?;
            // Keep already-met gates so the default can still find the defender.
            let (damage_buckets, deathtouch_buckets) = blocker_buckets[&blocker].clone();
            let gates = match player_bucket {
                Some(_) => &mut lethal,
                None => &mut others,
            };
            gates.push(CombatLethal {
                player_bucket: player_bucket.unwrap_or(u32::MAX),
                damage_buckets,
                deathtouch_buckets,
                remaining,
            });
        }
    }
    Ok(Some(crate::engine::Shape::combat_distribution(
        groups, lethal, &others,
    )))
}
fn validate_split(
    txn: &RulesTxn,
    source: ObjectId,
    assignments: &[(ObjectId, Quantity)],
    defender: Option<(DamageRecipient, &Quantity)>,
) -> Result<(), String> {
    let recipients = txn.recipients(source);
    let mut seen = BTreeSet::new();
    let mut sum = Quantity::zero();
    for (o, n) in assignments {
        if !seen.insert(*o) || !recipients.contains(o) || n.is_negative() {
            return Err("invalid damage recipient or quantity".into());
        }
        sum.add(n);
    }
    if let Some((p, amount)) = defender {
        if txn.trample_defender(source) != Some(p) || amount.is_negative() {
            return Err("invalid trample defender or quantity".into());
        }
        sum.add(amount);
        // CR702.19b/702.2c: ignore prevention/replacement; account for
        // marked damage and other assignments in this same step.
        if *amount > Quantity::zero() {
            for (o, n) in assignments {
                if *n < txn.lethal_requirement(source, *o)? {
                    return Err("trample damage to defender before lethal to every blocker".into());
                }
            }
        }
    }
    // CR510.1c/e: no order; validate the entire source distribution.
    // https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
    if seen.len() != recipients.len() || sum != txn.combat_damage_amount(source)? {
        return Err("incomplete damage distribution".into());
    }
    Ok(())
}
fn first_strikers(txn: &RulesTxn) -> Result<BTreeSet<ObjectId>, String> {
    let mut strikers = BTreeSet::new();
    for object in txn
        .state
        .rules
        .combat
        .iter()
        .map(|a| a.attacker)
        .chain(txn.state.rules.blocking_creatures.iter().copied())
    {
        let keywords = txn.current_keywords(object)?;
        if keywords.contains(&KeywordAbility::FirstStrike)
            || keywords.contains(&KeywordAbility::DoubleStrike)
        {
            strikers.insert(object);
        }
    }
    Ok(strikers)
}
fn assigns_in_damage_step(txn: &RulesTxn, object: ObjectId) -> Result<bool, String> {
    Ok(
        if txn.state.rules.turn.step == crate::engine::TurnStep::FirstStrikeDamage {
            txn.state.rules.first_strike_participants.contains(&object)
        } else {
            !txn.state.rules.first_strike_participants.contains(&object)
                || txn.has_keyword(object, KeywordAbility::DoubleStrike)?
        },
    )
}
fn combat_defender(txn: &RulesTxn, attack: &Attacker) -> Option<DamageRecipient> {
    if attack.defender_removed {
        return None;
    }
    if let Some(object) = attack.planeswalker {
        (txn.is_battlefield_planeswalker(object)
            && txn
                .current(object)
                .is_ok_and(|target| target.controller == attack.defender))
        .then_some(DamageRecipient::Permanent { object })
    } else {
        txn.is_live(attack.defender)
            .then_some(DamageRecipient::Player {
                player: attack.defender,
            })
    }
}
/// CR 510.1c, 702.19b: damage on an attacked planeswalker that also blocks is
/// a blocker's, so trample adds no recipient there.
fn trample_defender(txn: &RulesTxn, source: ObjectId) -> Option<DamageRecipient> {
    txn.state
        .rules
        .combat
        .iter()
        .find(|a| a.attacker == source)
        .filter(|a| !a.planeswalker.is_some_and(|pw| a.blockers.contains(&pw)))
        .filter(|_| txn.has_keyword(source, KeywordAbility::Trample) == Ok(true))
        .and_then(|a| txn.combat_defender(a))
}
/// CR 510.1b, 702.19d: all its damage goes to what it attacks: it is unblocked,
/// assigns as though it were, or tramples with no blocker left.
fn damages_defender_only(txn: &RulesTxn, attack: &Attacker) -> bool {
    !attack.blocked
        || unblocked_choice(txn, attack.attacker) == Some(true)
        || (attack.blockers.is_empty() && txn.trample_defender(attack.attacker).is_some())
}
/// CR 702.19b: its one blocker takes all its damage, whatever else is assigned.
fn only_blocker_takes_all(
    txn: &RulesTxn,
    attack: &Attacker,
    amount: &Quantity,
) -> Result<bool, String> {
    let &[blocker] = attack.blockers.as_slice() else {
        return Ok(false);
    };
    Ok(*amount <= txn.lethal_requirement(attack.attacker, blocker)?
        && txn
            .joint_damage_groups(attack.attacker, &mut vec![])?
            .is_none())
}
fn lethal_requirement(
    txn: &RulesTxn,
    source: ObjectId,
    blocker: ObjectId,
) -> Result<Quantity, String> {
    let remaining = txn.blocker_damage_remaining(source, blocker, true)?;
    Ok(if txn.has_keyword(source, KeywordAbility::Deathtouch)? {
        remaining.min(Quantity::from(1))
    } else {
        remaining
    })
}
fn blocker_damage_remaining(
    txn: &RulesTxn,
    source: ObjectId,
    blocker: ObjectId,
    include_choices: bool,
) -> Result<Quantity, String> {
    let mut remaining = txn
        .characteristics(blocker)?
        .toughness
        .ok_or("missing blocker toughness")?;
    remaining.subtract(&txn.current(blocker)?.marked_damage);
    // CR 702.19b: account for other assignments in this damage step.
    // Joint offers leave variable assignments for their combined gates.
    // An attacker may also attack the blocker, a planeswalker.
    let recipient = DamageRecipient::Permanent { object: blocker };
    let combat = &txn.state.rules.combat;
    for a in combat.iter().filter(|a| a.attacker != source) {
        let blocked = a.blockers.contains(&blocker);
        let attacks = txn.combat_defender(a) == Some(recipient);
        if !(blocked || attacks) || !txn.assigns_in_damage_step(a.attacker)? {
            continue;
        }
        let amount = if damages_defender_only(txn, a) {
            if attacks {
                txn.combat_damage_amount(a.attacker)?
            } else {
                Quantity::zero()
            }
        } else if !blocked {
            let choices = &txn.state.rules.defender_damage_choices;
            choices
                .get(&a.attacker)
                .filter(|(to, _)| include_choices && *to == recipient)
                .map(|(_, n)| n.clone())
                .unwrap_or_default()
        } else if include_choices
            && let Some(choice) = txn.state.rules.damage_choices.get(&a.attacker)
        {
            choice
                .iter()
                .find(|(o, _)| *o == blocker)
                .map(|(_, n)| n.clone())
                .unwrap_or_default()
        } else if a.blockers.len() == 1 && txn.trample_defender(a.attacker).is_none() {
            txn.combat_damage_amount(a.attacker)?
        } else {
            Quantity::zero()
        };
        if amount > Quantity::zero() && txn.has_keyword(a.attacker, KeywordAbility::Deathtouch)? {
            return Ok(Quantity::zero());
        }
        remaining.subtract(&amount);
    }
    Ok(remaining.max(Quantity::zero()))
}
fn store_damage_allocation(
    txn: &mut RulesTxn,
    source: ObjectId,
    allocations: Vec<(&Candidate<Rules>, Quantity)>,
) -> Result<(), String> {
    let mut assignments = vec![];
    txn.rules_mut().defender_damage_choices.remove(&source);
    for (candidate, amount) in allocations {
        match candidate {
            Candidate::Player { player } => {
                txn.rules_mut().defender_damage_choices.insert(
                    source,
                    (DamageRecipient::Player { player: *player }, amount),
                );
            }
            Candidate::Object { object }
                if txn.trample_defender(source)
                    == Some(DamageRecipient::Permanent { object: *object }) =>
            {
                txn.rules_mut().defender_damage_choices.insert(
                    source,
                    (DamageRecipient::Permanent { object: *object }, amount),
                );
            }
            Candidate::Object { object } => assignments.push((*object, amount)),
            _ => return Err("invalid damage recipient".into()),
        }
    }
    txn.rules_mut().damage_choices.insert(source, assignments);
    Ok(())
}
fn assign_damage(txn: &mut RulesTxn) -> Result<(), String> {
    // CR 510.1e, 702.19b: settle these choices in attack order before
    // calculating lethal for any split that shares a blocker.
    for attack in &txn.state.rules.combat {
        if offers_unblocked(txn, attack)? {
            txn.rules_mut().frame = Frame::DamageChoice {
                source: attack.attacker,
            };
            return Ok(());
        }
    }
    let mut damage = vec![];
    let mut seen = BTreeSet::new();
    for a in txn.state.rules.combat.clone() {
        let amount = txn.combat_damage_amount(a.attacker)?;
        let controller = txn.current(a.attacker)?.controller;
        if txn.assigns_in_damage_step(a.attacker)? && amount > Quantity::zero() {
            if damages_defender_only(txn, &a) {
                if let Some(recipient) = txn.combat_defender(&a) {
                    damage.push(DamageOccurrence {
                        source: a.attacker,
                        controller,
                        recipient,
                        amount,
                    });
                }
            } else if txn.needs_damage_split(a.attacker, a.blockers.len())
                && !only_blocker_takes_all(txn, &a, &amount)?
            {
                let choice = txn.state.rules.damage_choices.get(&a.attacker).filter(|v| {
                    txn.validate_split(
                        a.attacker,
                        v,
                        txn.state
                            .rules
                            .defender_damage_choices
                            .get(&a.attacker)
                            .map(|(p, n)| (*p, n)),
                    )
                    .is_ok()
                });
                let Some(choice) = choice else {
                    txn.rules_mut().damage_choices.remove(&a.attacker);
                    txn.rules_mut().frame = Frame::DamageChoice { source: a.attacker };
                    return Ok(());
                };
                if let Some((recipient, amount)) =
                    txn.state.rules.defender_damage_choices.get(&a.attacker)
                    && *amount > Quantity::zero()
                {
                    damage.push(DamageOccurrence {
                        source: a.attacker,
                        controller,
                        recipient: *recipient,
                        amount: amount.clone(),
                    });
                }
                for (object, amount) in choice {
                    if *amount > Quantity::zero() {
                        damage.push(DamageOccurrence {
                            source: a.attacker,
                            controller,
                            recipient: DamageRecipient::Permanent { object: *object },
                            amount: amount.clone(),
                        });
                    }
                }
            } else if let Some(object) = a.blockers.first() {
                damage.push(DamageOccurrence {
                    source: a.attacker,
                    controller,
                    recipient: DamageRecipient::Permanent { object: *object },
                    amount,
                });
            }
        }
    }
    // CR 510.1: finish the attacker's assignments before asking any
    // defending player about their blockers' damage.
    let mut blockers: Vec<_> = txn
        .state
        .rules
        .combat
        .iter()
        .flat_map(|a| a.blockers.iter().copied())
        .filter(|blocker| seen.insert(*blocker))
        .collect();
    blockers.sort_by_key(|blocker| {
        txn.current(*blocker).map_or((u8::MAX, None), |object| {
            (txn.apnap_rank(object.controller), object.keyword_timestamp)
        })
    });
    for blocker in blockers {
        if !txn.assigns_in_damage_step(blocker)? {
            continue;
        }
        let amount = txn.combat_damage_amount(blocker)?;
        if amount == Quantity::zero() {
            continue;
        }
        let controller = txn.current(blocker)?.controller;
        let recipients = txn.recipients(blocker);
        let allocation = if let [attacker] = recipients.as_slice() {
            vec![(*attacker, amount)]
        } else if let Some(choice) = txn
            .state
            .rules
            .damage_choices
            .get(&blocker)
            .filter(|choice| txn.validate_split(blocker, choice, None).is_ok())
        {
            choice.clone()
        } else {
            txn.rules_mut().damage_choices.remove(&blocker);
            txn.rules_mut().frame = Frame::DamageChoice { source: blocker };
            return Ok(());
        };
        damage.extend(
            allocation
                .into_iter()
                .filter(|(_, amount)| *amount > Quantity::zero())
                .map(|(object, amount)| DamageOccurrence {
                    source: blocker,
                    controller,
                    recipient: DamageRecipient::Permanent { object },
                    amount,
                }),
        );
    }
    if !damage.is_empty() {
        return txn.prepare_combat_damage(damage);
    }
    txn.clear_damage_choices();
    txn.grant_turn_priority()
}
