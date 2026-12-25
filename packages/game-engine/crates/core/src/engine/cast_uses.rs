//! CR 601.2i: how often each player has used a static ability that lets them
//! cast a limited number of spells each turn (a play permission, or an
//! alternative cost it gives), and how often a lasting permission was used.
//! A use is counted as the cast completes, or as the land played with it
//! enters (CR 305.1).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use casting::PlayPermissionId;
use copiable_identity::ValuesKey;
use mtg_contracts::kir::{SpellRuleGift, StaticEffect, StaticRule, Uses};

/// A static ability, named as the face `key` lists it (CR 113.7a), so a count
/// of its uses outlives its permanent.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StaticPlace {
    pub(super) source: ObjectId,
    pub(super) key: ValuesKey,
    pub(super) ability: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CastUse {
    #[serde(rename = "of")]
    pub(super) limited: StaticPlace,
    pub(super) count: u32,
}

/// How often each turn a static ability may be used.
#[derive(Clone, Copy)]
pub(super) struct TurnLimit {
    maximum: u32,
    only_your_turn: bool,
}

fn stated_limit(effect: &StaticEffect) -> Option<TurnLimit> {
    let StaticEffect::Rule { rule, .. } = effect else {
        return None;
    };
    let uses = match rule {
        StaticRule::Permit(permit) => &permit.uses,
        StaticRule::SpellAbility(grant) => match &grant.gives {
            SpellRuleGift::Option(given) => &given.limit,
            _ => return None,
        },
        _ => return None,
    };
    let (maximum, only_your_turn) = uses.as_ref()?.turn_limit()?;
    Some(TurnLimit {
        maximum,
        only_your_turn,
    })
}

impl StaticPlace {
    pub(super) fn limit(&self, txn: &RulesTxn) -> Option<TurnLimit> {
        let face = txn.face_definition(self.key).ok()?;
        stated_limit(&(face.static_abilities.get(self.ability as usize)?).effect)
    }

    /// The ability behind a play permission.
    pub(super) fn of_permission(id: &PlayPermissionId) -> Option<Self> {
        match id {
            PlayPermissionId::Static {
                source,
                key,
                ability,
                ..
            } => Some(Self {
                source: *source,
                key: *key,
                ability: *ability,
            }),
            _ => None,
        }
    }

    pub(super) fn used_by(&self, txn: &RulesTxn, player: PlayerId) -> bool {
        uses(txn, player, self) > 0
    }

    /// Whether `player` may use it for one more cast now.
    pub(super) fn open(&self, txn: &RulesTxn, player: PlayerId) -> bool {
        self.limit(txn).is_none_or(|limit| {
            uses(txn, player, self) < limit.maximum
                && (!limit.only_your_turn || txn.state.rules.turn_owner == player)
        })
    }
}

/// The plays a lasting permission says how many it allows of, and those made.
fn counted(txn: &RulesTxn, id: EffectId) -> Option<(&Uses, &[Vec<CardKind>])> {
    let effect = (txn.state.rules.effects.iter()).find(|effect| effect.id == id)?;
    match &effect.kind {
        ResolvedEffectKind::Permit { permit, used, .. } => Some((permit.uses.as_ref()?, used)),
        _ => None,
    }
}

/// Whether every play this lasting permission allows is made.
pub(super) fn used_whole(effect: &ResolvedEffect) -> bool {
    matches!(&effect.kind, ResolvedEffectKind::Permit { permit, used, .. }
    if (permit.uses.as_ref()).filter(|uses| !uses.each_type).is_some_and(|uses| {
        (uses.whole_limit()).is_some_and(|most| used.len() >= most as usize)
    }))
}

/// Whether a permission with `uses` allows all of `plays`. CR 205.2b: with a
/// use for each type, each spell takes one of its own; which one is settled
/// only as far as later ones need.
pub(super) fn allows(uses: &Uses, plays: &[Vec<CardKind>]) -> bool {
    fn apart(spells: &[Vec<CardKind>], taken: &mut Vec<CardKind>) -> bool {
        let Some((spell, rest)) = spells.split_first() else {
            return true;
        };
        spell.iter().any(|kind| {
            if taken.contains(kind) {
                return false;
            }
            taken.push(*kind);
            let rest = apart(rest, taken);
            taken.pop();
            rest
        })
    }
    match (uses.each_type, uses.whole_limit()) {
        (true, _) => apart(plays, &mut vec![]),
        (false, most) => most.is_some_and(|most| plays.len() <= most as usize),
    }
}

/// Whether `player` may use this limited permission for one more play now, of
/// a card with these types if it has a use for each.
pub(super) fn open(
    txn: &RulesTxn,
    player: PlayerId,
    id: &PlayPermissionId,
    types: Vec<CardKind>,
) -> bool {
    match id {
        PlayPermissionId::Resolved(id) => counted(txn, *id).is_none_or(|(uses, used)| {
            let mut plays = used.to_vec();
            plays.push(types);
            allows(uses, &plays)
        }),
        id => StaticPlace::of_permission(id).is_none_or(|ability| ability.open(txn, player)),
    }
}

/// Whether a use of this limited permission is on record.
pub(super) fn used(txn: &RulesTxn, player: PlayerId, id: &PlayPermissionId) -> bool {
    match id {
        PlayPermissionId::Resolved(id) => {
            counted(txn, *id).is_none_or(|(_, used)| !used.is_empty())
        }
        id => StaticPlace::of_permission(id).is_none_or(|ability| ability.used_by(txn, player)),
    }
}

fn uses(txn: &RulesTxn, player: PlayerId, ability: &StaticPlace) -> u32 {
    (txn.state.rules.cast_uses[player.0 as usize].iter())
        .find(|used| used.limited == *ability)
        .map_or(0, |used| used.count)
}

/// Whether `permanent`'s controller has used up a limited ability of it.
pub(super) fn used_up(txn: &RulesTxn, permanent: &Object) -> bool {
    (txn.state.rules.cast_uses[permanent.controller.0 as usize].iter()).any(|used| {
        used.limited.source == permanent.id
            && (used.limited.limit(txn)).is_some_and(|limit| used.count >= limit.maximum)
    })
}

/// Counts the uses a completed cast makes: of its permission, and of the
/// alternative cost a permanent gave it.
pub(super) fn spend(txn: &mut RulesTxn, entry: &StackInstance) -> Result<(), String> {
    if let Some(id) = entry.permission() {
        spend_permission(txn, entry.controller, id, entry.source_id()?)?;
    }
    for row in entry.declaration.chosen() {
        if let cast::OptionRef::Granted(given) = &row.option
            && let Some(ability) = given.limited()
        {
            spend_one(txn, entry.controller, ability)?;
        }
    }
    Ok(())
}

/// Counts one play under the permission `id`, if it states a limit.
pub(super) fn spend_permission(
    txn: &mut RulesTxn,
    player: PlayerId,
    id: &PlayPermissionId,
    played: ObjectId,
) -> Result<(), String> {
    if let Some(ability) = StaticPlace::of_permission(id) {
        return spend_one(txn, player, ability);
    }
    let PlayPermissionId::Resolved(effect) = *id else {
        return Ok(());
    };
    let types = match counted(txn, effect) {
        None => return Ok(()),
        Some((uses, _)) if uses.each_type => nonland_types(&*txn.color_layer(played)?),
        Some(_) => vec![],
    };
    if !open(txn, player, id, types.clone()) {
        return Err("cast permission use limit reached".into());
    }
    for row in &mut txn.rules_mut().effects {
        if row.id == effect
            && let ResolvedEffectKind::Permit { used, .. } = &mut row.kind
        {
            used.push(types.clone());
        }
    }
    Ok(())
}

pub(super) fn nonland_types(spell: &Characteristics) -> Vec<CardKind> {
    CardKind::nonland()
        .filter(|kind| spell.has_type(*kind))
        .collect()
}

/// Counts one use of `ability`, if it states a limit.
fn spend_one(txn: &mut RulesTxn, player: PlayerId, ability: StaticPlace) -> Result<(), String> {
    if ability.limit(txn).is_none() {
        return Ok(());
    }
    if !ability.open(txn, player) {
        return Err("cast permission use limit reached".into());
    }
    let rows = &mut txn.rules_mut().cast_uses[player.0 as usize];
    match rows.binary_search_by(|used| used.limited.cmp(&ability)) {
        Ok(index) => rows[index].count += 1,
        Err(index) => rows.insert(
            index,
            CastUse {
                limited: ability,
                count: 1,
            },
        ),
    }
    Ok(())
}

/// The save check: each count is within its limit, and all of a player's
/// within twice their `casts` this turn, since one cast can use two, and
/// their land plays.
pub(super) fn valid(txn: &RulesTxn, seat: usize, casts: usize) -> bool {
    let rows = &txn.state.rules.cast_uses[seat];
    let turn = &txn.state.rules.turn;
    let lands = match seat == txn.state.rules.turn_owner.0 as usize {
        true => u64::from(turn.lands_played),
        false => 0,
    };
    rows.windows(2)
        .all(|pair| pair[0].limited < pair[1].limited)
        && rows.iter().map(|used| u64::from(used.count)).sum::<u64>() <= 2 * casts as u64 + lands
        && rows.iter().all(|used| {
            used.limited.limit(txn).is_some_and(|limit| {
                (1..=limit.maximum).contains(&used.count)
                    && (!limit.only_your_turn || seat == txn.state.rules.turn_owner.0 as usize)
            })
        })
}
