//! Battlefield static enumeration, rule condition gating, and per-layer continuous changes.
use mtg_contracts::FunctioningZone;
use mtg_contracts::kir::{
    Change, Cond, Lasting, Layer, Open, Scope, StaticEffect, StaticRule, ZoneExpr,
};

use crate::engine::effects::StaticChange;
use crate::engine::{Binder, CardId, Object, ObjectId, RulesTxn, Zone, ability_layers};

use super::{Holder, ReadAt};

impl RulesTxn {
    /// CR 604.1, 611.3a: the battlefield static rules `wanted` takes whose
    /// conditions hold, reusing a prebuilt static-source index when given.
    #[inline]
    pub(in crate::engine) fn static_declaration_rules_with_sources<'a>(
        &'a self,
        sources: Option<&'a [CardId]>,
        wanted: fn(&StaticRule) -> bool,
    ) -> Result<Vec<(&'a Object, &'a StaticRule)>, String> {
        live_battlefield_rules(self, sources, wanted)
    }

    /// The battlefield statics that exist after ability removal (CR 305.7,
    /// 613.6, 613.8a); a rule or a layer-7 effect needs its source's
    /// abilities after layer 6.
    #[inline]
    pub(in crate::engine) fn battlefield_statics<'a>(
        &'a self,
        sources: Option<&'a [CardId]>,
    ) -> Result<Vec<(&'a Object, &'a StaticEffect)>, String> {
        battlefield_statics(self, sources)
    }

    /// [`Self::battlefield_statics`] naming each static ability.
    #[inline]
    pub(in crate::engine) fn battlefield_statics_keyed<'a>(
        &'a self,
        sources: Option<&'a [CardId]>,
    ) -> Result<Vec<(&'a Object, ability_layers::StaticKey, &'a StaticEffect)>, String> {
        battlefield_statics_keyed(self, sources)
    }

    #[inline]
    pub(in crate::engine) fn static_abilities_in<'a>(
        &'a self,
        source: &'a Object,
        zone: FunctioningZone,
    ) -> Result<impl Iterator<Item = &'a StaticEffect> + 'a, String> {
        static_abilities_in(self, source, zone)
    }

    #[inline]
    pub(in crate::engine) fn unpack_static_rule<'a>(
        &self,
        source: &Object,
        effect: &'a StaticEffect,
        wanted: fn(&StaticRule) -> bool,
    ) -> Result<Option<&'a StaticRule>, String> {
        unpack_static_rule(self, source, effect, wanted)
    }

    /// CR 604.1, 611.3a: a static rule with no condition, or whose
    /// condition holds on the current game as the rule applies.
    #[inline]
    pub(in crate::engine) fn rule_holds(
        &self,
        source: &Object,
        condition: Option<&Cond>,
    ) -> Result<bool, String> {
        rule_holds(self, source, condition)
    }

    /// CR 604.1: a static with no condition, or whose condition holds at `at`.
    #[inline]
    pub(in crate::engine) fn condition_holds(
        &self,
        source: &Object,
        condition: Option<&Cond>,
        at: ReadAt<'_>,
    ) -> Result<bool, String> {
        condition_holds(self, source, condition, at)
    }

    /// CR 613.6: whether a printed effect whose first layer is `first`, and
    /// is not layer 4, reaches `target`.
    #[inline]
    pub(in crate::engine) fn scope_reaches(
        &self,
        scope: &Scope,
        source: &Object,
        target: &Object,
        first: Layer,
        sources: Option<&[CardId]>,
    ) -> Result<bool, String> {
        scope_reaches(self, scope, source, target, first, sources)
    }

    /// The live rules of `statics`, keeping their order. Only a rule
    /// `wanted` admits has its condition read.
    #[inline]
    pub(in crate::engine) fn live_static_rules<'a>(
        &self,
        statics: impl IntoIterator<Item = (&'a Object, &'a StaticEffect)>,
        wanted: fn(&StaticRule) -> bool,
    ) -> Result<Vec<(&'a Object, &'a StaticRule)>, String> {
        live_static_rules(self, statics, wanted)
    }

    /// The layer's applicable static changes with the object whose static
    /// ability generates each, in timestamp order (CR 613.7a).
    #[inline]
    pub(in crate::engine) fn static_changes_by_source<'a>(
        &'a self,
        target: ObjectId,
        layer: Layer,
        sources: Option<&'a [CardId]>,
    ) -> Result<Vec<StaticChange<'a, ability_layers::StaticSource>>, String> {
        static_changes_by_source(self, target, layer, sources)
    }

    /// [`Self::static_changes_by_source`] naming each generating ability
    /// and the change's index among that ability's changes.
    #[inline]
    pub(in crate::engine) fn static_changes_keyed<'a>(
        &'a self,
        target: ObjectId,
        layer: Layer,
        sources: Option<&'a [CardId]>,
    ) -> Result<Vec<(u64, ability_layers::StaticKey, u32, &'a Change)>, String> {
        static_changes_keyed(self, target, layer, sources)
    }

    /// Each matching change with the variable its static binds to the
    /// recipient while the change is read (CR 611.3a, `Scope::member`).
    #[inline]
    pub(in crate::engine::effects) fn static_changes_bound<'a>(
        &'a self,
        target: ObjectId,
        layer: Layer,
        sources: Option<&'a [CardId]>,
    ) -> Result<Vec<StaticChange<'a, (ability_layers::StaticKey, u32)>>, String> {
        static_changes_bound(self, target, layer, sources)
    }
}

fn battlefield_statics<'a>(
    txn: &'a RulesTxn,
    sources: Option<&'a [CardId]>,
) -> Result<Vec<(&'a Object, &'a StaticEffect)>, String> {
    Ok(battlefield_statics_keyed(txn, sources)?
        .into_iter()
        .map(|(source, _, effect)| (source, effect))
        .collect())
}

fn battlefield_statics_keyed<'a>(
    txn: &'a RulesTxn,
    sources: Option<&'a [CardId]>,
) -> Result<Vec<(&'a Object, ability_layers::StaticKey, &'a StaticEffect)>, String> {
    let setters = txn.land_type_setters(sources);
    let alive = txn.alive_removals(sources)?;
    let screen = setters || !alive.is_empty();
    let mut statics = Vec::new();
    for (source, key, effect) in txn.indexed_battlefield_statics(sources) {
        if screen {
            let first = match effect {
                StaticEffect::Continuous(Lasting { changes, .. }) => {
                    changes.iter().map(Change::layer).min()
                }
                _ => None,
            };
            if !txn.static_exists(source, key, first, &alive, setters)? {
                continue;
            }
        }
        statics.push((source, key, effect));
    }
    Ok(statics)
}

fn static_abilities_in<'a>(
    txn: &'a RulesTxn,
    source: &'a Object,
    zone: FunctioningZone,
) -> Result<impl Iterator<Item = &'a StaticEffect> + 'a, String> {
    Ok(txn
        .copiable_definition(source.id)?
        .static_abilities
        .iter()
        .filter(move |ability| ability.functioning_zone == zone)
        .map(|ability| &ability.effect))
}

fn unpack_static_rule<'a>(
    txn: &RulesTxn,
    source: &Object,
    effect: &'a StaticEffect,
    wanted: fn(&StaticRule) -> bool,
) -> Result<Option<&'a StaticRule>, String> {
    Ok(match effect {
        StaticEffect::Rule { rule, condition }
            if wanted(rule) && txn.rule_holds(source, condition.as_ref())? =>
        {
            Some(rule)
        }
        _ => None,
    })
}

pub(in crate::engine) fn live_battlefield_rules<'a>(
    txn: &'a RulesTxn,
    sources: Option<&'a [CardId]>,
    wanted: fn(&StaticRule) -> bool,
) -> Result<Vec<(&'a Object, &'a StaticRule)>, String> {
    if !txn
        .indexed_battlefield_statics(sources)
        .any(|(_, _, effect)| matches!(effect, StaticEffect::Rule { rule, .. } if wanted(rule)))
    {
        return Ok(Vec::new());
    }
    txn.live_static_rules(txn.battlefield_statics(sources)?, wanted)
}

fn rule_holds(txn: &RulesTxn, source: &Object, condition: Option<&Cond>) -> Result<bool, String> {
    let Some(condition) = condition else {
        return Ok(true);
    };
    txn.evaluate_condition(
        &Binder::sourced(
            source.static_player(),
            matches!(source.zone, Zone::Battlefield | Zone::Graveyard { .. }).then_some(source.id),
        ),
        condition,
    )
}

fn condition_holds(
    txn: &RulesTxn,
    source: &Object,
    condition: Option<&Cond>,
    at: ReadAt<'_>,
) -> Result<bool, String> {
    condition.map_or(Ok(true), |c| txn.static_condition(source, c, at))
}

fn scope_reaches(
    txn: &RulesTxn,
    scope: &Scope,
    source: &Object,
    target: &Object,
    first: Layer,
    sources: Option<&[CardId]>,
) -> Result<bool, String> {
    let Scope::Matching { filter, .. } = scope else {
        return Ok(source.id == target.id);
    };
    let at = ReadAt::Below(first);
    Ok(!super::enters_apart(txn, source, target)
        && txn.described_at(filter, Holder::of(txn, source), target, at, sources)?)
}

fn live_static_rules<'a>(
    txn: &RulesTxn,
    statics: impl IntoIterator<Item = (&'a Object, &'a StaticEffect)>,
    wanted: fn(&StaticRule) -> bool,
) -> Result<Vec<(&'a Object, &'a StaticRule)>, String> {
    let mut rules = vec![];
    for (source, effect) in statics {
        if let Some(rule) = txn.unpack_static_rule(source, effect, wanted)? {
            rules.push((source, rule));
        }
    }
    Ok(rules)
}

fn static_changes_by_source<'a>(
    txn: &'a RulesTxn,
    target: ObjectId,
    layer: Layer,
    sources: Option<&'a [CardId]>,
) -> Result<Vec<StaticChange<'a, ability_layers::StaticSource>>, String> {
    Ok(txn
        .static_changes_bound(target, layer, sources)?
        .into_iter()
        .map(|(time, (key, _), change, member)| (time, key.source, change, member))
        .collect())
}

fn static_changes_keyed<'a>(
    txn: &'a RulesTxn,
    target: ObjectId,
    layer: Layer,
    sources: Option<&'a [CardId]>,
) -> Result<Vec<(u64, ability_layers::StaticKey, u32, &'a Change)>, String> {
    Ok(txn
        .static_changes_bound(target, layer, sources)?
        .into_iter()
        .map(|(time, (key, index), change, _)| (time, key, index, change))
        .collect())
}

fn static_changes_bound<'a>(
    txn: &'a RulesTxn,
    target: ObjectId,
    layer: Layer,
    sources: Option<&'a [CardId]>,
) -> Result<Vec<StaticChange<'a, (ability_layers::StaticKey, u32)>>, String> {
    debug_assert!(sources.is_none_or(|s| s == txn.static_source_index()));
    let summary = txn.static_summary();
    if !summary.unresolved {
        let has_layer = match layer {
            Layer::Control => summary.layer_control,
            Layer::Type => summary.layer_type,
            Layer::Color => summary.layer_color,
            Layer::Ability => summary.layer_ability,
            Layer::PowerToughnessSet => summary.layer_pt_set,
            Layer::PowerToughnessModify => summary.layer_pt_mod,
            Layer::Copy | Layer::Text => true,
        };
        if !has_layer {
            return Ok(Vec::new());
        }
    }
    let Ok(target) = txn.current(target) else {
        return Ok(Vec::new());
    };
    // CR 611.3a: off the battlefield only a static whose scope names the
    // object's zone reaches it (`Scope::zone`), or one of its own that
    // functions in its graveyard (CR 702.178b), which has a timestamp there.
    if !target.present_on_battlefield()
        && target.keyword_timestamp.is_none()
        && !txn.global_types()?.zoned
    {
        return Ok(Vec::new());
    }
    let setters = txn.land_type_setters(sources);
    let alive = if layer >= Layer::Ability {
        txn.alive_removals(sources)?
    } else {
        vec![]
    };
    let mut type_layer = None;
    let mut matching = Vec::new();
    for (source, key, effect) in txn.indexed_statics(sources, layer == Layer::Ability) {
        let StaticEffect::Continuous(lasting) = effect else {
            continue;
        };
        let Lasting {
            hold: Open {
                scope: affects,
                condition,
            },
            changes,
        } = lasting;
        if !changes.iter().any(|c| c.layer() == layer)
            || !affects
                .zone()
                .is_none_or(|zone| crate::engine::layers::types::zone_reaches(zone, target))
            || affects.zone().is_none()
                && !target.present_on_battlefield()
                && source.id != target.id
        {
            continue;
        }
        // CR 613.6: the first layer fixes membership across the effect.
        let first = changes
            .iter()
            .map(Change::layer)
            .min()
            .expect("checked static changes");
        let member = match first {
            // Layer 2 is derived by `derived_controllers`; KIR admits a
            // control change only as a static's sole change.
            Layer::Control => return Err("layer-2 static change read by layer".into()),
            // CR 613.8: layer 4 orders its effects by dependency.
            Layer::Type => {
                if type_layer.is_none() {
                    type_layer = Some(txn.type_layer(target.id)?);
                }
                type_layer
                    .as_ref()
                    .is_some_and(|t| t.applied.contains(&key))
            }
            _ => {
                txn.scope_reaches(affects, source, target, first, sources)?
                    && txn.condition_holds(source, condition.as_ref(), ReadAt::Below(first))?
                    && txn.static_exists(source, key, Some(first), &alive, setters)?
            }
        };
        if member {
            // CR 613.3: a characteristic-defining ability applies first.
            let timestamp = match lasting.defines() {
                true => 0,
                false => source
                    .keyword_timestamp
                    .ok_or("missing continuous source timestamp")?,
            };
            matching.extend(
                (0u32..)
                    .zip(changes)
                    .filter(|(_, c)| c.layer() == layer)
                    .map(|(index, change)| (timestamp, (key, index), change, affects.member())),
            );
        }
    }
    emblem_static_changes(txn, target, layer, sources, &mut matching)?;
    matching.sort_by_key(|(timestamp, (key, _), _, _)| (*timestamp, txn.source_rank(key.source)));
    Ok(matching)
}

fn emblem_static_changes<'a>(
    txn: &'a RulesTxn,
    target: &Object,
    layer: Layer,
    sources: Option<&'a [CardId]>,
    matching: &mut Vec<StaticChange<'a, (ability_layers::StaticKey, u32)>>,
) -> Result<(), String> {
    // CR 114.4: an emblem's static applies to battlefield permanents with
    // no condition, and nothing removes it (`kir::emblem_static_supported`).
    for (emblem, key, effect) in txn.emblem_statics()? {
        // Player rules are read by player_keywords, outside the layers.
        if matches!(effect, StaticEffect::Rule { .. }) {
            continue;
        }
        let StaticEffect::Continuous(Lasting {
            hold:
                Open {
                    scope:
                        affects @ Scope::Matching {
                            filter,
                            zone: ZoneExpr::Battlefield,
                            ..
                        },
                    condition: None,
                },
            changes,
        }) = effect
        else {
            return Err("emblem static outside its admitted form".into());
        };
        // The layer-4 application was settled with the other type changes.
        if changes.iter().all(|c| c.layer() == Layer::Type) {
            continue;
        }
        // Remaining membership is read on layers 1-5 (CR 613.6).
        if changes.iter().any(|c| c.layer() < Layer::Ability) {
            return Err("emblem static outside its admitted form".into());
        }
        if !target.present_on_battlefield() || !changes.iter().any(|c| c.layer() == layer) {
            continue;
        }
        let first = changes.iter().map(Change::layer).min();
        let at = ReadAt::Below(first.expect("checked static changes"));
        let holder = Holder::resolved(emblem.owner);
        if txn.described_at(filter, holder, target, at, sources)? {
            matching.extend(
                (0u32..)
                    .zip(changes)
                    .filter(|(_, c)| c.layer() == layer)
                    .map(|(index, change)| {
                        (emblem.timestamp, (key, index), change, affects.member())
                    }),
            );
        }
    }
    Ok(())
}
