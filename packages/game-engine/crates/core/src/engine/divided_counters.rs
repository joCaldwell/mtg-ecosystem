//! CR 601.2c-d and 608.2b. The selected objects fix the unique division of
//! two counters: two on one creature, or one each on two distinct creatures.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;

impl RulesTxn {
    #[inline]
    pub(super) fn announced_target_count_valid(
        &self,
        program: &SpellProgram,
        entry: &StackInstance,
    ) -> Result<bool, String> {
        announced_target_count_valid(self, program, entry)
    }
}

fn announced_target_count_valid(
    txn: &RulesTxn,
    program: &SpellProgram,
    entry: &StackInstance,
) -> Result<bool, String> {
    let count = txn.bound_target_count(entry);
    // A trigger's X is its entering object's history read (CR 107.3m); a
    // missing record is an invariant breach, not "no X".
    let announced = match program.variable_target_count() {
        Some(_) => txn.announced_x(entry)?,
        None => None,
    };
    if !program
        .target_count_bounds(u32::MAX, announced.as_ref())
        .is_some_and(|(min, max)| (min as usize..=max as usize).contains(&count))
    {
        return Ok(false);
    }
    let original = (!txn.is_spell_copy(entry)).then_some(entry.copy_of.unwrap_or(entry.controller));
    if !valid_target_players(program, count, &entry.target_players, original) {
        return Ok(false);
    }
    if program.variable_target_count().is_some() {
        return Ok(entry.targets.iter().collect::<BTreeSet<_>>().len() == count);
    }
    // CR 115.3: one counted occurrence names each object once. Independent
    // slots require distinct objects only where their announcement says so.
    Ok((program.target_group().is_none()
        || entry.targets.iter().collect::<BTreeSet<_>>().len() == count)
        && program
            .targets
            .iter()
            .zip(&entry.targets)
            .all(|(spec, object)| {
                spec.announcement.distinct_from.iter().all(|&prior| {
                    entry
                        .targets
                        .get(prior as usize)
                        .is_some_and(|prior| prior != object)
                })
            }))
}

/// CR 601.2c, 800.4a: keep one distinct seat per pick, even after departure.
/// Ability copies keep the original controller. A spell copy keeps the
/// original targets but may have a different controller (CR 707.10, 707.10c).
/// Without the original caster only seat range, length and distinctness
/// can be checked, not membership or order.
pub(super) fn valid_target_players(
    program: &SpellProgram,
    count: usize,
    picks: &[PlayerId],
    original: Option<PlayerId>,
) -> bool {
    let Some(players) = program.per_player_targets() else {
        return picks.is_empty();
    };
    if picks.len() != count || picks.len() > 4 {
        return false;
    }
    let mut last = None;
    for (i, &player) in picks.iter().enumerate() {
        if player.0 >= 4 || picks[..i].contains(&player) {
            return false;
        }
        if let Some(controller) = original {
            let Ok(Some(rank)) = staples::per_player_rank(controller, players, player) else {
                return false;
            };
            if last.is_some_and(|previous| previous >= rank) {
                return false;
            }
            last = Some(rank);
        }
    }
    true
}
