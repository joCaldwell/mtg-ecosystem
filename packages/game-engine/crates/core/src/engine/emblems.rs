//! CR 114: emblems are noncard objects. Their abilities function in the
//! command zone.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use copiable_identity::ValuesKey;
use mtg_contracts::kir::{PlayerExpr, StaticEffect, Verb};
use mtg_contracts::{StaticAbility, TriggeredAbility};

/// CR 114.1-114.5: an emblem in the command zone, owned and controlled by
/// `owner` (CR 109.4c). Its timestamp (CR 613.7a) names it.
#[mtg_de::via_value]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Emblem {
    pub(super) owner: PlayerId,
    pub(super) timestamp: u64,
    pub(super) source: EmblemSource,
}

/// Where an emblem's abilities and text are.
#[mtg_de::via_value]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum EmblemSource {
    /// The grant step `step` of the face `face` (`Definition::grant_steps`),
    /// a `kir::Verb::CreateEmblem`.
    Granted {
        face: ValuesKey,
        step: u32,
    },
    /// CR 701.54c: The Ring, which the rules make ([`ring`]).
    Ring,
    Dungeon(mtg_contracts::dungeons::DungeonName),
}

/// CR 113.7a, 309.4c. Identify a creating program even after its
/// source leaves. A command-zone ability needs no physical card key.
#[mtg_de::via_value]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum ProgramKey {
    Face(ValuesKey),
    Emblem { grant: Emblem, index: u32 },
}
impl From<ValuesKey> for ProgramKey {
    fn from(face: ValuesKey) -> Self {
        Self::Face(face)
    }
}
impl ProgramKey {
    pub(super) fn face(self) -> Option<ValuesKey> {
        match self {
            Self::Face(key) => Some(key),
            Self::Emblem { .. } => None,
        }
    }
    pub(super) fn of(txn: &RulesTxn, entry: &StackInstance) -> Result<Self, String> {
        if let StackKind::Triggered { ability, .. } = entry.kind
            && let Some((grant, index)) = ability.emblem_origin(txn)
        {
            return Ok(Self::Emblem { grant, index });
        }
        Ok(Self::Face(entry.program_key()?))
    }
}

impl EmblemSource {
    /// The face that granted the emblem; none for The Ring.
    pub(super) fn face(self) -> Option<ValuesKey> {
        match self {
            Self::Granted { face, .. } => Some(face),
            Self::Ring | Self::Dungeon(_) => None,
        }
    }
}

impl triggers::EffectiveTriggerAbility {
    /// The original command-zone ability, including work it scheduled.
    pub(super) fn emblem_origin(self, txn: &RulesTxn) -> Option<(Emblem, u32)> {
        match self {
            Self::Emblem { emblem, index } => Some((emblem, index)),
            Self::Followup { .. } => txn.resolution_trigger_row(self.followup()?)?.emblem(),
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
    ) -> Result<Vec<ability_layers::HeldTrigger<'_>>, String> {
        emblem_triggered_abilities(self, emblem)
    }

    /// CR 114.2: the emblem named by `timestamp`.
    #[inline]
    pub(super) fn emblem(&self, timestamp: u64) -> Result<&Emblem, String> {
        emblem(self, timestamp)
    }

    /// CR 701.54a: `player` gets The Ring, unless they left or have it.
    #[inline]
    pub(super) fn grant_ring(&mut self, player: PlayerId) -> Result<(), String> {
        grant_ring(self, player)
    }

    /// Restore: each emblem's owner is live, its timestamp allocated and
    /// unique, its abilities known, and The Ring agrees with each count.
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
        || !txn.seating().has(grant.owner)
        || (txn.is_live(grant.owner)
            && match txn.emblem(grant.timestamp) {
                Ok(live) => live != &grant,
                // CR 309.5b, 113.7a: a completed dungeon may have a room on the stack.
                Err(_) => {
                    !matches!(grant.source, EmblemSource::Dungeon(name) if txn.state.rules.players[grant.owner.0 as usize].completed.contains_key(&name))
                }
            })
        || (!txn.is_live(grant.owner) && txn.emblem(grant.timestamp).is_ok())
    {
        return Err("invalid retained emblem origin".into());
    }
    if let EmblemSource::Dungeon(name) = grant.source {
        return name
            .rooms()
            .get(index as usize)
            .map(|r| &r.ability)
            .ok_or_else(|| "missing room".into());
    }
    txn.emblem_abilities(&grant)?
        .0
        .get(index as usize)
        .ok_or_else(|| "missing emblem trigger".into())
}

/// CR 114.4: read the same event gates for public text and execution.
pub(super) fn visible(txn: &RulesTxn, emblem: &Emblem) -> Result<mtg_view::VisibleEmblem, String> {
    let Some(face) = emblem.source.face() else {
        return visible_ring(txn, emblem);
    };
    Ok(mtg_view::VisibleEmblem {
        owner: emblem.owner,
        name: None,
        creator: Some(txn.face_definition(face)?.oracle_id.clone()),
        abilities: vec![txn.emblem_line(emblem, 0)?.into()],
    })
}

/// CR 701.54c: The Ring shows only the abilities its owner has earned.
fn visible_ring(txn: &RulesTxn, emblem: &Emblem) -> Result<mtg_view::VisibleEmblem, String> {
    let mut abilities = vec![ring::CONTINUOUS.into()];
    for (index, ability) in (0u32..).zip(txn.emblem_abilities(emblem)?.0) {
        let earned = Binder::sourced(emblem.owner, None);
        if let Some(gate) = ability.condition.match_if()
            && !txn.evaluate_condition(&earned, gate)?
        {
            continue;
        }
        abilities.push(txn.emblem_line(emblem, index)?.into());
    }
    Ok(mtg_view::VisibleEmblem {
        owner: emblem.owner,
        name: Some(ring::NAME.into()),
        creator: None,
        abilities,
    })
}

fn emblem_line<'txn>(
    txn: &'txn RulesTxn,
    emblem: &Emblem,
    index: u32,
) -> Result<&'txn str, String> {
    if let EmblemSource::Dungeon(name) = emblem.source {
        return name
            .rooms()
            .get(index as usize)
            .map(|r| r.text)
            .ok_or_else(|| "missing room text".into());
    }
    let EmblemSource::Granted { face, step } = emblem.source else {
        let line = ring::TRIGGERED.get(index as usize).copied();
        return line.ok_or_else(|| "missing emblem text".into());
    };
    let definition = txn.face_definition(face)?;
    let (block, _) = *definition
        .grant_steps()
        .get(step as usize)
        .ok_or("emblem names no emblem step")?;
    let Some(labels) = &definition.source_labels else {
        return Ok(&definition.name);
    };
    let quote = mtg_contracts::ClauseAt::Step { step, change: 0 };
    decision_context::block_line(labels, Some(quote), block)
        .ok_or_else(|| "emblem line has no label".into())
}

fn emblem_triggered_abilities<'txn>(
    txn: &'txn RulesTxn,
    emblem: &Emblem,
) -> Result<Vec<ability_layers::HeldTrigger<'txn>>, String> {
    let first = match emblem.source {
        EmblemSource::Dungeon(_) => u32::from(marker(txn, emblem)?.room),
        _ => 0,
    };
    Ok((first..)
        .zip(txn.emblem_abilities(emblem)?.0)
        .map(|(index, definition)| ability_layers::HeldTrigger {
            ability: triggers::EffectiveTriggerAbility::Emblem {
                emblem: *emblem,
                index,
            },
            key: None,
            definition,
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
    let face = txn.entry(frame.stack_id)?.program_key()?;
    let step = txn.grant_step(frame.stack_id, |step| step == verb)?;
    for owner in txn.kernel_players(frame, player)? {
        if !txn.is_live(owner) {
            continue;
        }
        push(txn, owner, EmblemSource::Granted { face, step })?;
    }
    Ok(())
}

pub(super) fn push(
    txn: &mut RulesTxn,
    owner: PlayerId,
    source: EmblemSource,
) -> Result<(), String> {
    let timestamp = txn.allocate_timestamp(None)?;
    txn.rules_mut().emblems.push(Emblem {
        owner,
        timestamp,
        source,
    });
    Ok(())
}

fn grant_ring(txn: &mut RulesTxn, player: PlayerId) -> Result<(), String> {
    if !txn.is_live(player) || has_ring(txn, player) {
        return Ok(());
    }
    push(txn, player, EmblemSource::Ring)
}

fn has_ring(txn: &RulesTxn, player: PlayerId) -> bool {
    let mut emblems = txn.state.rules.emblems.iter();
    emblems.any(|emblem| emblem.owner == player && emblem.source == EmblemSource::Ring)
}

fn marker(txn: &RulesTxn, emblem: &Emblem) -> Result<mtg_contracts::dungeons::Dungeon, String> {
    txn.state.rules.players[emblem.owner.0 as usize]
        .dungeon
        .filter(|d| EmblemSource::Dungeon(d.name) == emblem.source)
        .ok_or_else(|| "missing venture marker".into())
}

fn emblem_abilities<'a>(
    txn: &'a RulesTxn,
    emblem: &Emblem,
) -> Result<(&'a [TriggeredAbility], &'a [StaticAbility]), String> {
    if let EmblemSource::Dungeon(_) = emblem.source {
        let room = marker(txn, emblem)?
            .current()
            .ok_or("invalid venture marker")?;
        return Ok((std::slice::from_ref(&room.ability), &[]));
    }
    let EmblemSource::Granted { face, step } = emblem.source else {
        return Ok(ring::abilities());
    };
    match txn.face_definition(face)?.grant_steps().get(step as usize) {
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
    let rules = &txn.state.rules;
    let mut previous = 0;
    let mut visiting = BTreeSet::new();
    let mut rings = BTreeSet::new();
    for emblem in &rules.emblems {
        if !txn.is_live(emblem.owner)
            || !rules.timestamps.contains(emblem.timestamp)
            || emblem.timestamp <= previous
        {
            return Err("invalid emblem".into());
        }
        txn.emblem_abilities(emblem)?;
        if matches!(emblem.source, EmblemSource::Dungeon(_)) && !visiting.insert(emblem.owner) {
            return Err("multiple dungeons".into());
        }
        if emblem.source == EmblemSource::Ring && !rings.insert(emblem.owner) {
            return Err("a player has The Ring twice".into());
        }
        previous = emblem.timestamp;
    }
    // CR 701.54a, 701.54d: a player gets The Ring as the action starts and is
    // counted as tempted once it is done.
    let tempting = kir::unfinished_temptations(txn)?;
    for player in txn.seating().all() {
        let p = &rules.players[player.0 as usize];
        if p.dungeon.is_some() != visiting.contains(&player)
            || p.completed.values().any(|&n| n == 0)
        {
            return Err("invalid dungeon record".into());
        }
        let count = &rules.players[usize::from(player.0)].temptations;
        let earned = *count != Quantity::zero() || tempting.contains(&player);
        if count.is_negative() || (txn.is_live(player) && earned != rings.contains(&player)) {
            return Err("inconsistent temptation count and Ring".into());
        }
    }
    let mut holders = BTreeSet::new();
    let bearers = rules
        .objects
        .values()
        .filter(|o| o.marks.has(MarkName::RingBearer));
    for bearer in bearers {
        if !holders.insert(bearer.controller) || !rings.contains(&bearer.controller) {
            return Err("invalid Ring-bearer".into());
        }
    }
    Ok(())
}
