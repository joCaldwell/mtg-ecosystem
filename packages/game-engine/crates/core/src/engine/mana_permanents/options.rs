//! CR 605.3a, 106.6, 734.1: a mana source's abilities as one payment offer
//! describes them, read from each ability's costs, production and riders.
use super::*;
use crate::engine::effects::display::format_restricted_mana;
use crate::engine::payments::ManaUse;
use crate::engine::triggers::mana_origin;
use mtg_contracts::kir::{DamageHit, DamageTo};
use mtg_contracts::mana_spend::{ManaUnitRule, RestrictedMana};
use mtg_view::{ManaEffect, ManaOption};

/// Most outputs one option lists, and most mana in one output; past either
/// the color is asked as the ability resolves.
const MAX_OUTPUTS: usize = 16;
const MAX_OUTPUT_MANA: usize = 16;

impl RulesTxn {
    /// The abilities `player` may pick on `source`, in the source's pick
    /// order: the `ManaAbility` pick, or the intrinsic color pick.
    #[inline]
    pub(in crate::engine) fn mana_option_identities(
        &self,
        player: PlayerId,
        source: ObjectId,
    ) -> Result<Vec<ManaAbilityIdentity<ObjectId, crate::EffectKey>>, String> {
        mana_option_identities(self, player, source)
    }

    /// CR 605.3a: the `ManaAbility` pick's choices, grants in offer order.
    #[inline]
    pub(in crate::engine) fn ordered_mana_choices(
        &self,
        player: PlayerId,
        source: ObjectId,
    ) -> Result<Vec<ManaAbilityIdentity<ObjectId, crate::EffectKey>>, String> {
        ordered_mana_choices(self, player, source)
    }

    /// Each option `PayAnswer::Activate.option` may name on `source`; empty
    /// when the abilities can't be read. `use_on` is the purchase paid.
    #[inline]
    pub(in crate::engine) fn mana_options(
        &self,
        player: PlayerId,
        source: ObjectId,
        use_on: Option<&ManaUse>,
    ) -> Vec<ManaOption> {
        mana_options(self, player, source, use_on)
    }

    #[inline]
    pub(super) fn mana_option(
        &self,
        player: PlayerId,
        source: ObjectId,
        identity: ManaAbilityIdentity<ObjectId, crate::EffectKey>,
        use_on: Option<&ManaUse>,
    ) -> Result<ManaOption, String> {
        mana_option(self, player, source, identity, use_on)
    }

    /// The mana each choice adds, in the order the color pick lists it.
    #[inline]
    fn mana_outputs(
        &self,
        player: PlayerId,
        source: ObjectId,
        ability: &ManaAbility,
    ) -> Result<Vec<Vec<Color>>, String> {
        mana_outputs(self, player, source, ability)
    }
}

fn mana_option_identities(
    txn: &RulesTxn,
    player: PlayerId,
    source: ObjectId,
) -> Result<Vec<ManaAbilityIdentity<ObjectId, crate::EffectKey>>, String> {
    if !txn.is_permanent_mana(source)? {
        return Ok(txn
            .intrinsic_choice_colors(player, source)?
            .into_iter()
            .map(|color| ManaAbilityIdentity::Intrinsic { color })
            .collect());
    }
    if txn.mana_ability_selection(source)? {
        txn.ordered_mana_choices(player, source)
    } else {
        Ok(vec![txn.only_mana_slot(source)?.identity()])
    }
}
fn ordered_mana_choices(
    txn: &RulesTxn,
    player: PlayerId,
    source: ObjectId,
) -> Result<Vec<ManaAbilityIdentity<ObjectId, crate::EffectKey>>, String> {
    let mut choices = txn.mixed_mana_choices(player, source)?;
    ability_layers::order_grant_offers(txn, &mut choices, |ability| match ability {
        ManaAbilityIdentity::Granted { grant } => {
            let grantor = grant.grantor();
            Some((
                *grant,
                grantor.and_then(|g| txn.object_handle_id(player, *g).ok()),
            ))
        }
        ManaAbilityIdentity::Intrinsic { .. } | ManaAbilityIdentity::Printed { .. } => None,
    });
    Ok(choices)
}
fn mana_options(
    txn: &RulesTxn,
    player: PlayerId,
    source: ObjectId,
    use_on: Option<&ManaUse>,
) -> Vec<ManaOption> {
    let Ok(identities) = txn.mana_option_identities(player, source) else {
        return vec![];
    };
    identities
        .into_iter()
        .map(|identity| txn.mana_option(player, source, identity, use_on))
        .collect::<Result<_, _>>()
        .unwrap_or_default()
}
fn mana_option(
    txn: &RulesTxn,
    player: PlayerId,
    source: ObjectId,
    identity: ManaAbilityIdentity<ObjectId, crate::EffectKey>,
    use_on: Option<&ManaUse>,
) -> Result<ManaOption, String> {
    let slot = match identity {
        ManaAbilityIdentity::Intrinsic { color } => {
            return Ok(ManaOption {
                outputs: vec![vec![color]],
                restricted: false,
                eligible: false,
                buckets: Default::default(),
                cost: None,
                hybrid: vec![],
                effects: vec![],
                reversible: true,
            });
        }
        ManaAbilityIdentity::Printed { index } => ManaSlot::Printed(index),
        ManaAbilityIdentity::Granted { grant } => ManaSlot::Granted(grant),
    };
    let ability = txn.mana_ability_at(source, slot)?;
    let mut effects = vec![];
    let costs = &ability.costs;
    if let Some(life) = costs.life() {
        effects.push(ManaEffect::Life {
            amount: Some(life.clone()),
        });
    }
    let sacrificed = costs.has_source_object_cost(ChosenCostAction::Sacrifice);
    if sacrificed {
        effects.push(ManaEffect::Sacrifice { source: true });
    }
    let chosen = costs.chosen().map(|cost| cost.action);
    match chosen {
        Some(ChosenCostAction::Sacrifice) => effects.push(ManaEffect::Sacrifice { source: false }),
        Some(ChosenCostAction::Tap) => effects.push(ManaEffect::TapOther),
        Some(_) => effects.push(ManaEffect::Other),
        None => {}
    }
    // A cost beyond tapping, mana, hybrid mana, life, sacrifice and a fixed
    // number of the source's counters is a further choice or resource. Each
    // term `moves_no_counter` refuses is named or `Other`, which keeps
    // `tap_stable`'s counter arm sound for Auto.
    let removes_fixed = |term: &CostTerm| matches!(term, CostTerm::RemoveSourceCounters { cost } if cost.amount.fixed().is_some());
    if costs.0.iter().any(removes_fixed) {
        effects.push(ManaEffect::RemoveCounters);
    }
    if costs.0.iter().any(|term| match term {
        CostTerm::RemoveSourceCounters { .. } => !removes_fixed(term),
        CostTerm::RemovePlayerCounters { .. }
        | CostTerm::PlaceCounters { .. }
        | CostTerm::RemoveChosenCounters { .. }
        | CostTerm::Loyalty { .. } => true,
        CostTerm::Object {
            cost: ObjectCost::Source { action },
        } => *action != ChosenCostAction::Sacrifice,
        CostTerm::Mana { .. }
        | CostTerm::TapSource
        | CostTerm::PayLife { .. }
        | CostTerm::Object {
            cost: ObjectCost::Chosen(_),
        } => false,
    }) {
        effects.push(ManaEffect::Other);
    }
    for rider in &ability.riders {
        effects.push(rider_effect(rider));
    }
    effects.dedup();
    let outputs = txn.mana_outputs(player, source, &ability)?;
    let eligible = spend_eligible(txn, source, &ability, use_on)?;
    Ok(ManaOption {
        buckets: match &ability.spend_restriction {
            Some(rule) if eligible => bucket_keys(txn, player, source, rule, &outputs)?,
            _ => Default::default(),
        },
        outputs,
        restricted: ability.spend_restriction.is_some(),
        eligible,
        cost: txn.mana_ability_quote(player, source, &ability)?,
        hybrid: ability.hybrid_mana.clone(),
        // CR 734.1: what `keeps_payment` keeps whole.
        reversible: costs.life().is_none()
            && ability.riders.is_empty()
            && chosen != Some(ChosenCostAction::Sacrifice)
            && !(sacrificed && !txn.current(source)?.merged.is_empty()),
        effects,
    })
}
fn mana_outputs(
    txn: &RulesTxn,
    player: PlayerId,
    source: ObjectId,
    ability: &ManaAbility,
) -> Result<Vec<Vec<Color>>, String> {
    let repeat = |symbols: &[Color], amount: &Quantity| -> Option<Vec<Color>> {
        let n = amount.to_usize()?;
        (symbols.len() * n <= MAX_OUTPUT_MANA).then(|| symbols.repeat(n))
    };
    let outputs = match txn
        .active_mana_production(player, Some(source), &ability.production)?
        .as_ref()
    {
        ManaProduction::Fixed { symbols } => vec![symbols.clone()],
        production @ ManaProduction::Repeated { symbols, count } => {
            if production.counter_removal_colors().is_some() {
                return Ok(vec![]);
            }
            let amount = txn.immediate_mana_count(player, Some(source), count)?;
            let Some(output) = repeat(symbols, &amount) else {
                return Ok(vec![]);
            };
            vec![output]
        }
        ManaProduction::Bundles { options } => options.clone(),
        // CR 106.1a: each split of an immediate count is one output.
        production @ ManaProduction::Combination { colors, count } => {
            if production.counter_removal_colors().is_some() {
                return Ok(vec![]);
            }
            let amount = match count.as_fixed() {
                Some(amount) => amount.clone(),
                None => txn.immediate_mana_count(player, Some(source), count)?,
            };
            match ManaProduction::combinations(colors, &amount, MAX_OUTPUTS) {
                Some(outputs) if amount <= Quantity::from(MAX_OUTPUT_MANA as i64) => outputs,
                _ => return Ok(vec![]),
            }
        }
        ManaProduction::ChooseDevotion {} => return Ok(vec![]),
        production => {
            let amount = match production {
                ManaProduction::Choose { .. } if production.counter_removal_colors().is_some() => {
                    return Ok(vec![]);
                }
                ManaProduction::Choose { amount, .. } => match amount.as_fixed() {
                    Some(amount) => amount.clone(),
                    None => txn.immediate_mana_count(player, Some(source), amount)?,
                },
                _ => Quantity::from(1),
            };
            let mut outputs = vec![];
            for color in txn.mana_colors(player, production, Some(source))? {
                let Some(output) = repeat(&[color], &amount) else {
                    return Ok(vec![]);
                };
                outputs.push(output);
            }
            outputs
        }
    };
    Ok(
        if outputs.len() > MAX_OUTPUTS || outputs.iter().any(|o| o.len() > MAX_OUTPUT_MANA) {
            vec![]
        } else {
            outputs
        },
    )
}

/// CR 605.1a: an admitted rider (`kir::mana_rider`) deals fixed damage to
/// its controller or gains them life.
pub(in crate::engine) fn rider_effect(node: &Node) -> ManaEffect {
    match node {
        Node::Do(Verb::Damage { hits, .. }) => match hits.as_slice() {
            [DamageHit { to, amount }] if matches!(to.as_slice(), [DamageTo::Ref { .. }]) => {
                ManaEffect::Damage {
                    amount: amount.as_fixed().cloned(),
                }
            }
            _ => ManaEffect::Other,
        },
        _ => ManaEffect::Other,
    }
}

/// By color, the key the pool will show for the mana `rule` binds as `source`
/// makes it (CR 106.6, 603.7e).
fn bucket_keys(
    txn: &RulesTxn,
    player: PlayerId,
    source: ObjectId,
    rule: &ManaUnitRule,
    outputs: &[Vec<Color>],
) -> Result<BTreeMap<Color, String>, String> {
    let colors: BTreeSet<Color> = outputs.iter().flatten().copied().collect();
    if colors.is_empty() {
        return Ok(BTreeMap::new());
    }
    let restriction = bound_spend_rule(txn, source, rule)?.bind_origin(mana_origin(source));
    let mut unit = RestrictedMana {
        restriction,
        color: Color::C,
        amount: 1.into(),
    };
    Ok((colors.into_iter())
        .map(|color| {
            unit.color = color;
            (color, format_restricted_mana(&unit, player, player).key)
        })
        .collect())
}

/// Whether `use_on` may spend the restricted mana `ability` adds (CR 106.6);
/// the mana carries the source's chosen creature type (CR 607.2d).
fn spend_eligible(
    txn: &RulesTxn,
    source: ObjectId,
    ability: &ManaAbility,
    use_on: Option<&ManaUse>,
) -> Result<bool, String> {
    let (Some(rule), Some(use_on)) = (&ability.spend_restriction, use_on) else {
        return Ok(false);
    };
    Ok(use_on.permits(&bound_spend_rule(txn, source, rule)?))
}

/// CR 607.2d: bind a prospective unit just as production will bind it.
pub(in crate::engine) fn bound_spend_rule(
    txn: &RulesTxn,
    source: ObjectId,
    rule: &ManaUnitRule,
) -> Result<ManaUnitRule, String> {
    let kind = match txn.current(source)?.entry_selection {
        Some(EntrySelection::CreatureType { kind }) => Some(kind),
        _ => None,
    };
    Ok(rule.clone().bind_creature_type(kind))
}
