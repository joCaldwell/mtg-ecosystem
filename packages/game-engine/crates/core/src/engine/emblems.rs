//! CR 114: emblems are noncard objects. Their abilities function in the
//! command zone.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use copiable_identity::ValuesKey;
use mtg_contracts::kir::{PlayerExpr, StaticEffect, Verb};
use mtg_contracts::{StaticAbility, TriggeredAbility};

/// CR 114.1-114.5: an emblem in the command zone, owned and controlled by
/// `owner` (CR 109.4c). Its abilities are those of the grant step `step`
/// of the face `face` (`Definition::grant_steps`), a
/// `kir::Verb::CreateEmblem`. Its timestamp (CR 613.7a) names it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Emblem {
    pub(super) owner: PlayerId,
    pub(super) timestamp: u64,
    pub(super) face: ValuesKey,
    pub(super) step: u32,
}

impl RulesTxn {
    /// CR 114.2: each live player `player` denotes gets an emblem with the
    /// abilities of the resolving `verb`.
    #[inline]
    pub(super) fn create_emblems(
        &mut self,
        frame: &Resolving,
        player: &PlayerExpr,
        verb: &Verb,
    ) -> Result<(), String> {
        create_emblems(self, frame, player, verb)
    }

    /// The triggered and static abilities of `emblem` (CR 114.3).
    #[inline]
    pub(super) fn emblem_abilities(
        &self,
        emblem: &Emblem,
    ) -> Result<(&[TriggeredAbility], &[StaticAbility]), String> {
        emblem_abilities(self, emblem)
    }

    /// CR 114.4: each emblem's static abilities with their keys, in
    /// creation order.
    #[inline]
    pub(super) fn emblem_statics(
        &self,
    ) -> Result<Vec<(&Emblem, ability_layers::StaticKey, &StaticEffect)>, String> {
        emblem_statics(self)
    }

    /// CR 114.4: the `index`th triggered ability of the emblem `timestamp`
    /// names.
    #[inline]
    pub(super) fn emblem_trigger(
        &self,
        timestamp: u64,
        index: u32,
    ) -> Result<&TriggeredAbility, String> {
        emblem_trigger(self, timestamp, index)
    }

    /// The printed line of the ability that created `emblem`.
    #[inline]
    pub(super) fn emblem_line(&self, emblem: &Emblem) -> Result<&str, String> {
        emblem_line(self, emblem)
    }

    /// CR 114.4: the triggered abilities of `emblem`, as an object's are
    /// listed (`object_triggered_abilities`).
    #[inline]
    pub(super) fn emblem_triggered_abilities(
        &self,
        emblem: &Emblem,
    ) -> Result<Vec<(triggers::EffectiveTriggerAbility, &TriggeredAbility)>, String> {
        emblem_triggered_abilities(self, emblem)
    }

    /// CR 114.2: the emblem named by `timestamp`.
    #[inline]
    pub(super) fn emblem(&self, timestamp: u64) -> Result<&Emblem, String> {
        emblem(self, timestamp)
    }

    /// Restore: each emblem's owner is live, its timestamp allocated and
    /// unique, and its grant step a `CreateEmblem`.
    #[inline]
    pub(super) fn validate_emblems_state(&self) -> Result<(), String> {
        validate_emblems_state(self)
    }
}

fn emblem_statics(
    txn: &RulesTxn,
) -> Result<Vec<(&Emblem, ability_layers::StaticKey, &StaticEffect)>, String> {
    let mut statics = vec![];
    for emblem in &txn.state.rules.emblems {
        for (index, ability) in (0u32..).zip(txn.emblem_abilities(emblem)?.1) {
            let source = ability_layers::StaticSource::Emblem(emblem.timestamp);
            statics.push((
                emblem,
                ability_layers::StaticKey { source, index },
                &ability.effect,
            ));
        }
    }
    Ok(statics)
}

fn emblem_trigger(txn: &RulesTxn, timestamp: u64, index: u32) -> Result<&TriggeredAbility, String> {
    txn.emblem_abilities(txn.emblem(timestamp)?)?
        .0
        .get(index as usize)
        .ok_or_else(|| "missing emblem trigger".into())
}

fn emblem_line<'txn>(txn: &'txn RulesTxn, emblem: &Emblem) -> Result<&'txn str, String> {
    let definition = txn.face_definition(emblem.face)?;
    let (block, _) = *definition
        .grant_steps()
        .get(emblem.step as usize)
        .ok_or("emblem names no emblem step")?;
    let Some(labels) = &definition.source_labels else {
        return Ok(&definition.name);
    };
    labels
        .blocks
        .get(block as usize)
        .map(String::as_str)
        .ok_or_else(|| "emblem line has no label".into())
}

fn emblem_triggered_abilities<'txn>(
    txn: &'txn RulesTxn,
    emblem: &Emblem,
) -> Result<Vec<(triggers::EffectiveTriggerAbility, &'txn TriggeredAbility)>, String> {
    Ok((0u32..)
        .zip(txn.emblem_abilities(emblem)?.0)
        .map(|(index, ability)| {
            let emblem = emblem.timestamp;
            (
                triggers::EffectiveTriggerAbility::Emblem { emblem, index },
                ability,
            )
        })
        .collect())
}

fn emblem(txn: &RulesTxn, timestamp: u64) -> Result<&Emblem, String> {
    txn.state
        .rules
        .emblems
        .iter()
        .find(|emblem| emblem.timestamp == timestamp)
        .ok_or_else(|| "missing emblem".into())
}

fn create_emblems(
    txn: &mut RulesTxn,
    frame: &Resolving,
    player: &PlayerExpr,
    verb: &Verb,
) -> Result<(), String> {
    let face = txn.grant_face(frame.stack_id)?;
    let step = txn.grant_step(frame.stack_id, |step| step == verb)?;
    for owner in txn.kernel_players(frame, player)? {
        if !txn.is_live(owner) {
            continue;
        }
        let timestamp = txn.allocate_timestamp(None)?;
        txn.rules_mut().emblems.push(Emblem {
            owner,
            timestamp,
            face,
            step,
        });
    }
    Ok(())
}

fn emblem_abilities<'a>(
    txn: &'a RulesTxn,
    emblem: &Emblem,
) -> Result<(&'a [TriggeredAbility], &'a [StaticAbility]), String> {
    match txn
        .face_definition(emblem.face)?
        .grant_steps()
        .get(emblem.step as usize)
    {
        Some((
            _,
            Verb::CreateEmblem {
                triggered, statics, ..
            },
        )) => Ok((triggered, statics)),
        _ => Err("emblem names no emblem step".into()),
    }
}

fn validate_emblems_state(txn: &RulesTxn) -> Result<(), String> {
    let mut previous = 0;
    for emblem in &txn.state.rules.emblems {
        if !txn.is_live(emblem.owner)
            || !txn.state.rules.timestamps.contains(emblem.timestamp)
            || emblem.timestamp <= previous
        {
            return Err("invalid emblem".into());
        }
        txn.emblem_abilities(emblem)?;
        previous = emblem.timestamp;
    }
    Ok(())
}
