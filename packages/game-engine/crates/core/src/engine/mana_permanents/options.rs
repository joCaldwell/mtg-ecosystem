//! CR 605.3a, 106.6, 734.1: a mana source's abilities as one payment offer
//! describes them, read from each ability's costs, production and riders.
use super::*;
use mtg_contracts::kir::{DamageHit, DamageTo};
use mtg_view::{ManaEffect, ManaOption};

/// Most outputs one option lists, and most mana in one output; past either
/// the color is asked as the ability resolves.
const MAX_OUTPUTS: usize = 16;
const MAX_OUTPUT_MANA: usize = 16;

impl RulesTxn {
    /// The abilities `player` may pick on `source`, in the source's pick
    /// order: the `ManaAbility` pick, or the intrinsic color pick.
    pub(in crate::engine) fn mana_option_identities(
        &self,
        player: PlayerId,
        source: ObjectId,
    ) -> Result<Vec<ManaAbilityIdentity<ObjectId, crate::EffectKey>>, String> {
        if !self.is_permanent_mana(source)? {
            return Ok(self
                .intrinsic_choice_colors(player, source)?
                .into_iter()
                .map(|color| ManaAbilityIdentity::Intrinsic { color })
                .collect());
        }
        if self.mana_ability_selection(source)? {
            self.ordered_mana_choices(player, source)
        } else {
            Ok(vec![self.only_mana_slot(source)?.identity()])
        }
    }

    /// CR 605.3a: the `ManaAbility` pick's choices, grants in offer order.
    pub(in crate::engine) fn ordered_mana_choices(
        &self,
        player: PlayerId,
        source: ObjectId,
    ) -> Result<Vec<ManaAbilityIdentity<ObjectId, crate::EffectKey>>, String> {
        let mut choices = self.mixed_mana_choices(player, source)?;
        ability_layers::order_grant_offers(self, &mut choices, |ability| match ability {
            ManaAbilityIdentity::Granted { grant } => {
                let grantor = grant.grantor();
                Some((
                    *grant,
                    grantor.and_then(|g| self.object_handle_id(player, *g).ok()),
                ))
            }
            ManaAbilityIdentity::Intrinsic { .. } | ManaAbilityIdentity::Printed { .. } => None,
        });
        Ok(choices)
    }

    /// Each option `PayAnswer::Activate.option` may name on `source`; empty
    /// when the abilities can't be read.
    pub(in crate::engine) fn mana_options(
        &self,
        player: PlayerId,
        source: ObjectId,
    ) -> Vec<ManaOption> {
        let Ok(identities) = self.mana_option_identities(player, source) else {
            return vec![];
        };
        identities
            .into_iter()
            .map(|identity| self.mana_option(player, source, identity))
            .collect::<Result<_, _>>()
            .unwrap_or_default()
    }

    pub(super) fn mana_option(
        &self,
        player: PlayerId,
        source: ObjectId,
        identity: ManaAbilityIdentity<ObjectId, crate::EffectKey>,
    ) -> Result<ManaOption, String> {
        let slot = match identity {
            ManaAbilityIdentity::Intrinsic { color } => {
                return Ok(ManaOption {
                    outputs: vec![vec![color]],
                    restricted: false,
                    cost: None,
                    effects: vec![],
                    reversible: true,
                });
            }
            ManaAbilityIdentity::Printed { index } => ManaSlot::Printed(index),
            ManaAbilityIdentity::Granted { grant } => ManaSlot::Granted(grant),
        };
        let ability = self.mana_ability_at(source, slot)?;
        let mut effects = vec![];
        let costs = &ability.costs;
        if let Some(life) = costs.life() {
            effects.push(ManaEffect::Life {
                amount: Some(life.clone()),
            });
        }
        if costs.has_source_object_cost(ChosenCostAction::Sacrifice) {
            effects.push(ManaEffect::Sacrifice { source: true });
        }
        let chosen = costs.chosen().map(|cost| cost.action);
        match chosen {
            Some(ChosenCostAction::Sacrifice) => {
                effects.push(ManaEffect::Sacrifice { source: false })
            }
            Some(ChosenCostAction::Tap) => effects.push(ManaEffect::TapOther),
            Some(_) => effects.push(ManaEffect::Other),
            None => {}
        }
        // CR 107.4e: a hybrid announcement, or a cost beyond tapping,
        // mana, life and sacrifice, is a further choice or resource.
        if !ability.hybrid_mana.is_empty()
            || costs.0.iter().any(|term| match term {
                CostTerm::RemovePlayerCounters { .. }
                | CostTerm::RemoveSourceCounters { .. }
                | CostTerm::PlaceCounters { .. }
                | CostTerm::Loyalty { .. } => true,
                CostTerm::Object {
                    cost: ObjectCost::Source { action },
                } => *action != ChosenCostAction::Sacrifice,
                _ => false,
            })
        {
            effects.push(ManaEffect::Other);
        }
        for rider in &ability.riders {
            effects.push(rider_effect(rider));
        }
        effects.dedup();
        Ok(ManaOption {
            outputs: self.mana_outputs(player, source, &ability)?,
            restricted: ability.spend_restriction.is_some(),
            cost: self.mana_ability_quote(player, source, &ability)?,
            // CR 734.1: what `keeps_payment` keeps whole.
            reversible: costs.life().is_none()
                && ability.riders.is_empty()
                && chosen != Some(ChosenCostAction::Sacrifice),
            effects,
        })
    }

    /// The mana each choice adds, in the order the color pick lists it.
    fn mana_outputs(
        &self,
        player: PlayerId,
        source: ObjectId,
        ability: &ManaAbility,
    ) -> Result<Vec<Vec<Color>>, String> {
        let repeat = |symbols: &[Color], amount: &Quantity| -> Option<Vec<Color>> {
            let n = amount.to_usize()?;
            (symbols.len() * n <= MAX_OUTPUT_MANA).then(|| symbols.repeat(n))
        };
        let outputs =
            match self.active_mana_production(player, Some(source), &ability.production)? {
                ManaProduction::Fixed { symbols } => vec![symbols.clone()],
                production @ ManaProduction::Repeated { symbols, count } => {
                    if production.counter_removal_color().is_some() {
                        return Ok(vec![]);
                    }
                    let amount = self.immediate_mana_count(player, Some(source), count)?;
                    let Some(output) = repeat(symbols, &amount) else {
                        return Ok(vec![]);
                    };
                    vec![output]
                }
                ManaProduction::Bundles { options } => options.clone(),
                ManaProduction::ChooseDevotion {} => return Ok(vec![]),
                production => {
                    let amount = match production {
                        ManaProduction::Choose { amount, .. } => amount.clone(),
                        _ => Quantity::from(1),
                    };
                    let mut outputs = vec![];
                    for color in self.mana_colors(player, production, Some(source))? {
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
}

/// CR 605.1a: an admitted rider (`kir::mana_rider`) deals fixed damage to
/// its controller or gains them life.
fn rider_effect(node: &Node) -> ManaEffect {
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
