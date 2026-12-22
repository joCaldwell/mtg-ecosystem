//! CR 604.1, 611.3a, 614.1: the static replacements of destruction, counted
//! events and tokens. Moves (`movement`) and damage (`damage_rules`) read
//! theirs at the proposed event.
use super::*;
use mtg_contracts::kir::{Replacement, StaticRule};

/// One functioning static replacement, and who controls its source.
#[derive(Clone, Copy)]
pub(in crate::engine) struct LiveReplacement<'a> {
    pub(in crate::engine) key: ReplacementKey,
    pub(in crate::engine) source: ObjectId,
    pub(in crate::engine) ability: u32,
    pub(in crate::engine) controller: PlayerId,
    pub(in crate::engine) replacement: &'a Replacement,
}

/// The functioning battlefield replacements of the events `watches` selects,
/// in instance order. Their rules have no condition.
pub(in crate::engine) fn live_replacements<'t>(
    txn: &'t RulesTxn,
    watches: impl Fn(&ReplacedEvent) -> bool,
) -> Result<Vec<LiveReplacement<'t>>, String> {
    let watched = |ability: &'t StaticAbility| match &ability.effect {
        StaticEffect::Rule {
            rule: StaticRule::Replacement { replacement },
            condition: None,
        } if ability.functioning_zone == FunctioningZone::Battlefield
            && watches(&replacement.event) =>
        {
            Some(replacement)
        }
        _ => None,
    };
    let mut rules = vec![];
    for holder in txn.battlefield_static_sources(None) {
        let abilities = &txn.copiable_definition(holder.id)?.static_abilities;
        if !abilities.iter().any(|ability| watched(ability).is_some())
            || txn.printed_abilities_lost(holder.id)?
        {
            continue;
        }
        for (index, ability) in abilities.iter().enumerate() {
            if let Some(replacement) = watched(ability) {
                let ability = u32::try_from(index).map_err(|_| "static ability index")?;
                rules.push(LiveReplacement {
                    key: ReplacementKey::static_ability(holder.id, ability),
                    source: holder.id,
                    ability,
                    controller: holder.controller,
                    replacement,
                });
            }
        }
    }
    rules.sort_by_key(|rule| rule.key);
    Ok(rules)
}
