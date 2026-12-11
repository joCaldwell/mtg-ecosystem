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
    // CR 601.2c, 707.10: one player per per-player pick, each once, in turn
    // order from the controller whose set it is (an ability copy keeps the
    // original's). A departed player's pick stays (CR 800.4a). A spell copy
    // copies the original's targets (CR 707.10, 707.10c), but its controller is
    // whoever put it on the stack (CR 707.10), and the original caster is not
    // saved. So only the length, distinctness and seat range are checked for a
    // copy, not the set or the order.
    match program.variable_target_count() {
        Some(mtg_contracts::kir::VariableTargetCount::PerPlayer { players }) => {
            if entry.target_players.len() != entry.targets.len() {
                return Ok(false);
            }
            let anchor = entry.copy_of.unwrap_or(entry.controller);
            let spell_copy = txn.is_spell_copy(entry);
            let mut last = None;
            for &player in &entry.target_players {
                let rank = match staples::per_player_rank(anchor, players, player)? {
                    Some(rank) => rank,
                    None if spell_copy => player.0,
                    None => return Ok(false),
                };
                if player.0 >= 4 || (!spell_copy && last.is_some_and(|last| last >= rank)) {
                    return Ok(false);
                }
                last = Some(rank);
            }
            if entry.target_players.iter().collect::<BTreeSet<_>>().len() != count {
                return Ok(false);
            }
        }
        Some(_) | None if !entry.target_players.is_empty() => return Ok(false),
        Some(_) | None => {}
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
