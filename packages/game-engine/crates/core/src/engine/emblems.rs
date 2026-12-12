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
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Emblem {
    pub(super) owner: PlayerId,
    pub(super) timestamp: u64,
    pub(super) face: ValuesKey,
    pub(super) step: u32,
}

impl triggers::EffectiveTriggerAbility {
    /// The original command-zone ability, including work it scheduled.
    pub(super) fn emblem_origin(self, txn: &RulesTxn) -> Option<(Emblem, u32)> {
        match self {
            Self::Emblem { emblem, index } => Some((emblem, index)),
            Self::Followup { creator } => {
                txn.state.rules.resolution_triggers.get(&creator)?.emblem()
            }
            _ => None,
        }
    }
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

    /// CR 114.4: an ability identified by its immutable grant and index.
    #[inline]
    pub(super) fn emblem_trigger(
        &self,
        grant: Emblem,
        index: u32,
    ) -> Result<&TriggeredAbility, String> {
        emblem_trigger(self, grant, index)
    }

    #[inline]
    pub(super) fn emblem_line(&self, emblem: &Emblem, index: u32) -> Result<&str, String> {
        emblem_line(self, emblem, index)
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

fn emblem_trigger(txn: &RulesTxn, grant: Emblem, index: u32) -> Result<&TriggeredAbility, String> {
    // CR 800.4a,d: an invocation can finish after the live grant leaves.
    // Its immutable key supplies only this ability, never a live static.
    if !txn.state.rules.timestamps.contains(grant.timestamp)
        || !txn.state.rules.original_seating.contains(&grant.owner)
        || (txn.is_live(grant.owner) && txn.emblem(grant.timestamp)? != &grant)
        || (!txn.is_live(grant.owner) && txn.emblem(grant.timestamp).is_ok())
    {
        return Err("invalid retained emblem origin".into());
    }
    txn.emblem_abilities(&grant)?
        .0
        .get(index as usize)
        .ok_or_else(|| "missing emblem trigger".into())
}

pub(super) fn text<'a>(
    txn: &'a RulesTxn,
    emblem: &Emblem,
) -> Result<Option<&'a mtg_contracts::kir::EmblemText>, String> {
    match txn
        .face_definition(emblem.face)?
        .grant_steps()
        .get(emblem.step as usize)
    {
        Some((_, Verb::CreateEmblem { printed, .. })) => Ok(printed.as_deref()),
        _ => Err("invalid emblem text origin".into()),
    }
}

/// CR 114.4: read the same event gates for public text and execution.
pub(super) fn visible(txn: &RulesTxn, emblem: &Emblem) -> Result<mtg_view::VisibleEmblem, String> {
    let printed = text(txn, emblem)?;
    let mut abilities = vec![];
    if let Some(lines) = printed {
        abilities.push(lines.continuous.clone());
        for (index, ability) in (0u32..).zip(txn.emblem_abilities(emblem)?.0) {
            if let Some(gate) = ability.condition.match_if()
                && !txn.evaluate_condition(
                    &condition::CondCtx::Rule {
                        controller: emblem.owner,
                        source: None,
                    },
                    gate,
                )?
            {
                continue;
            }
            abilities.push(txn.emblem_line(emblem, index)?.into());
        }
    } else {
        abilities.push(txn.emblem_line(emblem, 0)?.into());
    }
    Ok(mtg_view::VisibleEmblem {
        owner: emblem.owner,
        name: printed.map(|lines| lines.name.clone()),
        creator: txn.face_definition(emblem.face)?.oracle_id.clone(),
        abilities,
    })
}

fn emblem_line<'txn>(
    txn: &'txn RulesTxn,
    emblem: &Emblem,
    index: u32,
) -> Result<&'txn str, String> {
    if let Some(lines) = text(txn, emblem)? {
        return lines
            .triggered
            .get(index as usize)
            .map(String::as_str)
            .ok_or_else(|| "missing emblem text".into());
    }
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
            let emblem = *emblem;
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
        if let Verb::CreateEmblem {
            printed: Some(printed),
            ..
        } = verb
        {
            let mut exists = false;
            for grant in txn
                .state
                .rules
                .emblems
                .iter()
                .filter(|grant| grant.owner == owner)
            {
                exists |= text(txn, grant)?.is_some_and(|other| other.name == printed.name);
            }
            if exists {
                continue;
            }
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
    let mut named = BTreeSet::new();
    let mut holders = BTreeSet::new();
    for emblem in &txn.state.rules.emblems {
        if !txn.is_live(emblem.owner)
            || !txn.state.rules.timestamps.contains(emblem.timestamp)
            || emblem.timestamp <= previous
        {
            return Err("invalid emblem".into());
        }
        txn.emblem_abilities(emblem)?;
        if let Some(printed) = text(txn, emblem)? {
            if !named.insert((emblem.owner, &printed.name)) {
                return Err("duplicate named emblem".into());
            }
            if txn.state.rules.players[usize::from(emblem.owner.0)].temptations == Quantity::zero()
            {
                // CR 701.54a: the first grant exists while its mandatory
                // choice is pending, before any completion has been counted.
                let frame = txn.kernel_root()?;
                let entry = txn.entry(frame.stack_id)?;
                let Some(mtg_contracts::Instruction::Kernel { node, .. }) = txn
                    .program_for(entry)?
                    .instructions
                    .get(frame.cursor as usize)
                else {
                    return Err("missing first grant instruction".into());
                };
                let grants = node.any_verb(&mut |verb| {
                    matches!(verb, Verb::CreateEmblem { printed: Some(p), .. } if **p == *printed)
                });
                if entry.controller != emblem.owner
                    || txn.grant_face(frame.stack_id)? != emblem.face
                    || !grants
                {
                    return Err("unbound initial grant".into());
                }
            }
        }
        previous = emblem.timestamp;
    }
    let has_grant = |owner| named.iter().any(|(player, _)| *player == owner);
    for &owner in &txn.state.rules.original_seating {
        let count = &txn.state.rules.players[usize::from(owner.0)].temptations;
        if count.is_negative()
            || (txn.is_live(owner) && *count != Quantity::zero() && !has_grant(owner))
        {
            return Err("inconsistent action count and command-zone grant".into());
        }
    }
    for object in txn
        .state
        .rules
        .objects
        .values()
        .filter(|object| object.designations.ring_bearer)
    {
        if !holders.insert(object.controller) || !has_grant(object.controller) {
            return Err("invalid bearer designation".into());
        }
    }
    Ok(())
}
