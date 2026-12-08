//! CR 601.2c-d and 608.2b. The selected objects fix the unique division of
//! two counters: two on one creature, or one each on two distinct creatures.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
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
        Some(_) => txn.announced_x(entry)?.as_ref().and_then(Quantity::to_u32),
        None => None,
    };
    if !program
        .target_count_bounds(u32::MAX, announced)
        .is_some_and(|(min, max)| (min as usize..=max as usize).contains(&count))
    {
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
