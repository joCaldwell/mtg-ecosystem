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
    if let Some(variable) = program.variable_target_count() {
        use mtg_contracts::kir::VariableTargetCount::*;
        // A trigger's X is its entering object's history read (CR 107.3m);
        // a missing record is an invariant breach, not "no X".
        let x = txn.announced_x(entry)?;
        let announced = x.as_ref().and_then(Quantity::to_u32);
        return Ok(entry.targets.iter().collect::<BTreeSet<_>>().len() == count
            && match variable {
                Any => true,
                ExactlyX => announced.is_some_and(|x| count == x as usize),
                UpToX => x.is_some() && announced.is_none_or(|x| count <= x as usize),
            });
    }
    if !(program.minimum_target_count()..=program.targets.len()).contains(&count) {
        return Ok(false);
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
