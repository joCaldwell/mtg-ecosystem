//! CR 609.4a, 613.1f, 702.122. A total-power tap cost. Only a keyword's own
//! cost reads statics that change what a creature contributes to it. Use the
//! same signed value for offers, payment and verification. Historical checks
//! use only tap-time inputs.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use copiable_identity::ValuesKey;
use history_query::{HistoryFact, HistoryId};
use mtg_contracts::{
    KeywordAbility, StaticEffect,
    kir::{ContributionValue, Rule, Stat},
};

#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Suppression {
    text_removed: bool,
    resolved: Vec<EffectId>,
    statics: Vec<(u64, ability_layers::StaticKey)>,
}
impl Suppression {
    fn capture(txn: &RulesTxn, id: ObjectId) -> Result<Self, String> {
        Ok(Self {
            text_removed: txn.land_type_setters(None) && txn.type_layer(id)?.rules_text_removed,
            resolved: txn
                .resolved_effect_changes(id)
                .filter_map(|(e, _, c)| {
                    matches!(c, ResolvedChange::RemoveAllAbilities).then_some(e.id)
                })
                .collect(),
            statics: txn.removals_on(&txn.alive_removals(None)?, id)?,
        })
    }
}

#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::engine) struct Contribution {
    pub activation: StackId,
    pub member: EventId,
    suppression: Suppression,
    indices: Vec<u32>,
    value: Quantity,
}

fn evaluate(
    txn: &RulesTxn,
    before: &ObjectBefore,
    label: Option<KeywordAbility>,
    suppression: &Suppression,
) -> Result<(Quantity, Vec<u32>), String> {
    let mut value = before
        .characteristics
        .power
        .clone()
        .ok_or("missing contributor power")?;
    let mut indices = vec![];
    if before.face_down.is_some()
        || suppression.text_removed
        || !suppression.resolved.is_empty()
        || !suppression.statics.is_empty()
    {
        return Ok((value, indices));
    }
    let mut toughness = false;
    for (i, ability) in txn
        .fact_definition(before)?
        .static_abilities
        .iter()
        .enumerate()
    {
        let StaticEffect::Rule {
            rule: Rule::CostContribution { contribution },
            ..
        } = &ability.effect
        else {
            continue;
        };
        if !label.is_some_and(|label| contribution.abilities.contains(&label)) {
            continue;
        }
        match &contribution.value {
            ContributionValue::PowerPlus { amount } if !toughness => value.add(amount),
            ContributionValue::Toughness if indices.is_empty() || toughness => {
                value = before
                    .characteristics
                    .toughness
                    .clone()
                    .ok_or("missing contributor toughness")?;
                toughness = true;
            }
            _ => return Err("mixed contribution bases".into()),
        }
        indices.push(u32::try_from(i).map_err(|_| "too many contribution statics")?);
    }
    Ok((value, indices))
}

pub(super) fn power(
    txn: &RulesTxn,
    id: ObjectId,
    label: Option<KeywordAbility>,
) -> Result<Quantity, String> {
    Ok(evaluate(
        txn,
        &txn.object_before(id)?,
        label,
        &Suppression::capture(txn, id)?,
    )?
    .0)
}

pub(in crate::engine) fn bind(
    txn: &RulesTxn,
    before: &ObjectBefore,
    label: Option<KeywordAbility>,
    activation: StackId,
    member: EventId,
) -> Result<Contribution, String> {
    let suppression = Suppression::capture(txn, before.object)?;
    let (value, indices) = evaluate(txn, before, label, &suppression)?;
    Ok(Contribution {
        activation,
        member,
        suppression,
        indices,
        value,
    })
}

#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TotalPowerPayment {
    source: ObjectBefore,
    key: ValuesKey,
    ability: ability_layers::ActivatedKey,
    grantor: Option<ValuesKey>,
    /// The paid ability's keyword. An ability without one counts plain power.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    label: Option<KeywordAbility>,
    minimum: u32,
    members: Vec<PaidObject>,
}

/// The total power the activation taps creatures for.
fn tapped_power(program: &mtg_contracts::ActivatedAbility) -> Option<u32> {
    match program.cost().terms.things()?.total()? {
        (Stat::Power, least) => Some(least),
        _ => None,
    }
}

pub(in crate::engine) fn record(
    txn: &RulesTxn,
    entry: &StackInstance,
    ability: ability_layers::ActivatedKey,
) -> Result<Option<Box<TotalPowerPayment>>, String> {
    let program = txn.entry_activated(entry)?;
    let Some(minimum) = tapped_power(program) else {
        return Ok(None);
    };
    let payment = TotalPowerPayment {
        source: entry
            .source_facts
            .clone()
            .ok_or("missing activation source")?,
        key: entry.program_key()?,
        ability,
        grantor: entry.kind.grantor_key(),
        label: program.keyword,
        minimum,
        members: (txn.copied_payment(entry)?.into_iter())
            .map(PaidObject::without_display)
            .collect(),
    };
    if !payment.valid(txn, entry.id, entry.controller)? {
        return Err("invalid total power payment".into());
    }
    Ok(Some(Box::new(payment)))
}
fn evidence(object: &PaidObject) -> Option<&Contribution> {
    match &object.outcome {
        CostOutcome::Tapped { contribution, .. } => contribution.as_deref(),
        _ => None,
    }
}

impl TotalPowerPayment {
    pub(in crate::engine) fn valid(
        &self,
        txn: &RulesTxn,
        id: StackId,
        payer: PlayerId,
    ) -> Result<bool, String> {
        // CR 113.7a: `key` is the program's values: for a printed ability,
        // the source's own or the card's it was gained or borrowed from
        // (CR 607.2a, 707.9a); the grantor's for a granted one (CR 113.10a).
        let program = match (self.ability, self.grantor) {
            (ActivatedAbilityIdentity::Printed { index }, None) => txn
                .face_definition(self.key)?
                .activated
                .get(index as usize)
                .ok_or("missing contribution ability")?,
            (ActivatedAbilityIdentity::Granted { grant }, Some(key)) if key == self.key => {
                ability_layers::granted_activated(txn.face_definition(key)?, grant)?
            }
            (ActivatedAbilityIdentity::Exception { at }, None) => {
                copiable_identity::exception_activation(txn, self.key, at)?
            }
            _ => return Ok(false),
        };
        txn.validate_fact_identity(&self.source)?;
        if self.source.zone != Zone::Battlefield
            || self.source.controller != payer
            || program.keyword != self.label
            || program.cost().terms.len() != 1
            || tapped_power(program) != Some(self.minimum)
        {
            return Ok(false);
        }
        let mut total = Quantity::zero();
        let mut seen = BTreeSet::new();
        let mut batch = None;
        for (i, paid) in self.members.iter().enumerate() {
            let Some(proof) = evidence(paid) else {
                return Ok(false);
            };
            let before = &paid.before;
            let occurrence = &proof.member.occurrence;
            txn.validate_fact_identity(before)?;
            if proof.activation != id
                || proof.member.member != 0
                || occurrence.batch >= txn.state.rules.next_batch_id
                || *batch.get_or_insert(occurrence.batch) != occurrence.batch
                || occurrence.path != [0, u32::try_from(i).map_err(|_| "payment length")?]
                || before.object == self.source.object
                || !seen.insert(before.object.card)
                || before.controller != payer
                || before.zone != Zone::Battlefield
                || before.phased_out.is_some()
                || before.tapped
                || !before.characteristics.has_type(CardKind::Creature)
                || matches!(
                    paid.outcome,
                    CostOutcome::Tapped {
                        later_untapped: true,
                        ..
                    }
                )
            {
                return Ok(false);
            }
            let (value, indices) = evaluate(txn, before, self.label, &proof.suppression)?;
            if value != proof.value || indices != proof.indices {
                return Ok(false);
            }
            total.add(&value);
        }
        Ok(total >= Quantity::from(i64::from(self.minimum)))
    }
}

fn retained(txn: &RulesTxn, id: StackId, payer: PlayerId) -> Option<&TotalPowerPayment> {
    txn.state
        .rules
        .history
        .records
        .iter()
        .find_map(|r| match &r.fact {
            HistoryFact::Activated { payment, .. }
                if r.id == HistoryId::Activation(id) && r.player == payer =>
            {
                payment.as_deref()
            }
            _ => None,
        })
}

/// CR 707.10. Compare immutable facts separately from subsequent untaps.
pub(super) fn validate_receipt(
    txn: &RulesTxn,
    entry: &StackInstance,
    minimum: u32,
    chosen: &[PaidObject],
) -> Result<bool, String> {
    let Some(first) = chosen.first().and_then(evidence) else {
        return Ok(false);
    };
    let payer = entry.copy_of.unwrap_or(entry.controller);
    let Some(payment) = retained(txn, first.activation, payer) else {
        return Ok(false);
    };
    Ok((entry.copy_of.is_some() || first.activation == entry.id)
        // CR 113.7a, 608.2h. The stack updates last known characteristics
        // on departure. Only the source incarnation is fixed at activation.
        && entry.source == Some(payment.source.object)
        && entry.program_key()? == payment.key
        && entry.kind.activated() == Some(payment.ability)
        && entry.kind.grantor_key() == payment.grantor
        && payment.minimum == minimum
        && chosen.len() == payment.members.len()
        && chosen
            .iter()
            .zip(&payment.members)
            .all(|(a, b)| a.before == b.before && evidence(a) == evidence(b)))
}

/// CR 702.122b. At publication the activation has not yet finished. Use
/// the authorized tap member now and join the completed ledger on restore.
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TapWitness {
    activation: StackId,
    pub(in crate::engine) member: EventId,
    pub(in crate::engine) keyword: KeywordAbility,
    pub(in crate::engine) source: ObjectBefore,
}
impl Contribution {
    pub(in crate::engine) fn witness(
        &self,
        txn: &RulesTxn,
        member: &EventId,
    ) -> Result<Option<TapWitness>, String> {
        if member != &self.member {
            return Err("wrong tap member".into());
        }
        let entry = txn.entry(self.activation)?;
        // Only a keyword's payment is an event of its own ("crews").
        let Some(keyword) = txn.entry_activated(entry)?.keyword else {
            return Ok(None);
        };
        Ok(Some(TapWitness {
            activation: self.activation,
            member: member.clone(),
            keyword,
            source: txn.object_before(entry.source_id()?)?,
        }))
    }
}
impl TapWitness {
    pub(in crate::engine) fn valid(
        &self,
        txn: &RulesTxn,
        id: &OccurrenceId,
        object: &ObjectBefore,
    ) -> bool {
        self.member.occurrence == *id
            && retained(txn, self.activation, object.controller).is_some_and(|payment| {
                payment.source.object == self.source.object
                    && payment.label == Some(self.keyword)
                    && payment.members.iter().any(|paid| {
                        paid.before.object == object.object
                            && evidence(paid).is_some_and(|proof| proof.member == self.member)
                    })
            })
    }
}
