//! CR 601.2i: how often each player has used a static ability that lets them
//! cast a limited number of spells each turn: a play permission, or an
//! alternative cost it gives. A use is counted as the cast completes.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use casting::PlayPermissionId;
use copiable_identity::ValuesKey;
use mtg_contracts::kir::{SpellRuleGift, StaticEffect, StaticRule, TurnUseLimit};

/// The ability, named as the face `key` lists it (CR 113.7a), so the count
/// outlives its permanent.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LimitedAbility {
    pub(super) source: ObjectId,
    pub(super) key: ValuesKey,
    pub(super) ability: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CastUse {
    #[serde(rename = "of")]
    pub(super) limited: LimitedAbility,
    pub(super) count: u32,
}

/// The limit a static ability states.
fn stated_limit(effect: &StaticEffect) -> Option<TurnUseLimit> {
    let StaticEffect::Rule { rule, .. } = effect else {
        return None;
    };
    match rule {
        StaticRule::PlayPermission { use_limit, .. } => *use_limit,
        StaticRule::SpellAbility(grant) => match &grant.gives {
            SpellRuleGift::Option(given) => given.limit,
            _ => None,
        },
        _ => None,
    }
}

impl LimitedAbility {
    pub(super) fn limit(&self, txn: &RulesTxn) -> Option<TurnUseLimit> {
        let face = txn.face_definition(self.key).ok()?;
        stated_limit(&(face.static_abilities.get(self.ability as usize)?).effect)
    }

    /// The limited ability behind a play permission.
    pub(super) fn of_permission(txn: &RulesTxn, id: &PlayPermissionId) -> Option<Self> {
        let PlayPermissionId::Static { source, key, .. } = id else {
            return None;
        };
        let face = txn.face_definition(*key).ok()?;
        (0..).zip(&face.static_abilities).find_map(|(ability, s)| {
            let permits = matches!(
                &s.effect,
                StaticEffect::Rule {
                    rule: StaticRule::PlayPermission { .. },
                    ..
                }
            );
            (permits && stated_limit(&s.effect).is_some()).then_some(Self {
                source: *source,
                key: *key,
                ability,
            })
        })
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

fn uses(txn: &RulesTxn, player: PlayerId, ability: &LimitedAbility) -> u32 {
    (txn.state.rules.cast_uses[player.0 as usize].iter())
        .find(|used| used.limited == *ability)
        .map_or(0, |used| used.count)
}

/// Every limited ability this cast uses: its permission's, and that of the
/// alternative cost a permanent gave it.
fn spent_by(txn: &RulesTxn, entry: &StackInstance) -> Vec<LimitedAbility> {
    let permission = entry.permission();
    let given = (entry.declaration.chosen().iter()).filter_map(|row| match &row.option {
        cast::OptionRef::Granted(given) => given.limited(),
        cast::OptionRef::Printed(_) => None,
    });
    (permission
        .and_then(|id| LimitedAbility::of_permission(txn, id))
        .into_iter())
    .chain(given)
    .filter(|ability| ability.limit(txn).is_some())
    .collect()
}

pub(super) fn spend(txn: &mut RulesTxn, entry: &StackInstance) -> Result<(), String> {
    for ability in spent_by(txn, entry) {
        if !ability.open(txn, entry.controller) {
            return Err("cast permission use limit reached".into());
        }
        let rows = &mut txn.rules_mut().cast_uses[entry.controller.0 as usize];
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
    }
    Ok(())
}

/// The save check: each count is within its limit, and all of a player's
/// within twice their `casts` this turn, since one cast can use two.
pub(super) fn valid(txn: &RulesTxn, seat: usize, casts: usize) -> bool {
    let rows = &txn.state.rules.cast_uses[seat];
    rows.windows(2)
        .all(|pair| pair[0].limited < pair[1].limited)
        && rows.iter().map(|used| u64::from(used.count)).sum::<u64>() <= 2 * casts as u64
        && rows.iter().all(|used| {
            used.limited.limit(txn).is_some_and(|limit| {
                (1..=limit.maximum).contains(&used.count)
                    && (!limit.only_your_turn || seat == txn.state.rules.turn_owner.0 as usize)
            })
        })
}
