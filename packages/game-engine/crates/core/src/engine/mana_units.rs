//! CR 106.4, 106.6, 601.2h (2026-11-06). The rules engine's bounds on a
//! mana pool.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;

// A pool with more kinds of mana than this is an engine limit. A kind is a
// color, a rule, a lifetime and a set of source marks, whatever its amount.
pub(super) const MAX_MANA_KINDS: usize = 512;

/// Kinds whose rules a pool can hold, and not too many.
pub(super) fn valid(units: &ManaUnits) -> bool {
    units.len() <= MAX_MANA_KINDS
        && (units.iter().filter_map(|unit| unit.kind.rule.as_ref())).all(|rule| rule.valid_bucket())
}
