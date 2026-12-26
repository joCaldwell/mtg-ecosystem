//! Layer-6 ability rows, granted abilities, granted activated abilities, and object/spell triggered abilities.

use super::borrowed;
use super::grants::{grant_origin, granted_triggered};
use super::{AbilityRow, GrantKey, HeldTrigger, StaticSource};
use crate::engine::{
    ActivatedAbility, CardId, Color, EffectKey, EffectiveTriggerAbility, FaceDown, KeywordAbility,
    ObjectId, ResolvedChange, ResolvedEffectKind, RulesTxn, SpellGift, StackInstance, Zone, cast,
    copiable_identity, history_query, spell_gifts, triggers,
};
use crate::query::GrantedRef;
use mtg_contracts::kir::{AbilityTest, Change, Layer, SpellRuleGift, StaticRule};

pub(super) fn granted_activated_abilities(
    txn: &RulesTxn,
    object: ObjectId,
) -> Result<Vec<(GrantKey, &ActivatedAbility)>, String> {
    Ok(txn
        .granted_abilities(object, None)?
        .into_iter()
        .filter_map(|(grant, ability)| match ability {
            GrantedRef::Activated(ability) => Some((grant, ability)),
            _ => None,
        })
        .collect())
}
pub(super) fn object_triggered_abilities(
    txn: &RulesTxn,
    object: ObjectId,
) -> Result<Vec<HeldTrigger<'_>>, String> {
    let mut abilities = vec![];
    let definition = txn.copiable_definition(object)?;
    if !definition.triggered.is_empty() && !txn.printed_abilities_lost(object)? {
        let values = txn.copiable_values(copiable_identity::CopiableView::Live(object))?;
        for (index, definition) in definition.triggered.iter().enumerate() {
            let index = u32::try_from(index).map_err(|_| "trigger ability index limit")?;
            let (ability, key) = match FaceDown::ability_origin(txn, txn.current(object)?, index)? {
                Some((origin, index)) => {
                    (EffectiveTriggerAbility::FaceDown { origin, index }, None)
                }
                None => {
                    let (key, index) =
                        values.origin(copiable_identity::AbilityList::Triggered, index)?;
                    (EffectiveTriggerAbility::Intrinsic { index }, Some(key))
                }
            };
            abilities.push(HeldTrigger {
                ability,
                key,
                definition,
            });
        }
    }
    // CR 707.9a, 613.1a: copied abilities exist independently of layer-6 grants.
    if let Ok(holder) = txn.current(object) {
        for &origin in txn.gained_abilities(holder) {
            match origin.resolve(txn)? {
                copiable_identity::Gained::Activated(_) => {}
                copiable_identity::Gained::Triggered(definition) => {
                    if !txn.printed_abilities_lost(object)? {
                        abilities.push(HeldTrigger {
                            ability: EffectiveTriggerAbility::Gained { gained: origin },
                            key: Some(origin.key),
                            definition,
                        });
                    }
                }
            }
        }
    }
    let mut granted = vec![];
    let summary = txn.static_summary();
    if summary.unresolved || summary.grant_ability || !txn.state.rules.effects.is_empty() {
        for (grant, ability) in txn.granted_abilities(object, None)? {
            if let GrantedRef::Triggered(ability) = ability {
                granted.push((grant_origin(txn, grant)?, ability));
            }
        }
    }
    if txn.current(object).is_ok_and(|o| o.zone == Zone::Stack) {
        for (grant, ability) in spell_granted_triggers(txn, object)? {
            granted.push((grant_origin(txn, grant)?, ability));
        }
        for grant in effect_granted_triggers(txn, object)? {
            let (key, grant) = grant_origin(txn, grant)?;
            let ability = granted_triggered(txn.face_definition(key)?, grant)?;
            granted.push(((key, grant), ability));
        }
    }
    if !granted.is_empty() {
        let holder = txn
            .copiable_values(copiable_identity::CopiableView::Live(object))?
            .key()
            .ok();
        abilities.extend(
            granted
                .into_iter()
                .map(|((key, grant), definition)| HeldTrigger {
                    ability: EffectiveTriggerAbility::Granted { grant, key },
                    key: holder,
                    definition,
                }),
        );
    }
    Ok(abilities)
}

/// The spell entry that put `object` on the stack by casting it, and its
/// cast record. A copy was never cast (CR 707.10), so it has none.
fn cast_spell_entry(
    txn: &RulesTxn,
    object: ObjectId,
) -> Result<Option<(&StackInstance, &history_query::HistoryCastFacts)>, String> {
    if txn.current(object)?.zone != Zone::Stack {
        return Ok(None);
    }
    let Some(entry) = txn
        .state
        .rules
        .stack
        .iter()
        .find(|entry| entry.kind.is_spell() && entry.source == Some(object))
    else {
        return Ok(None);
    };
    Ok(txn
        .state
        .rules
        .history
        .cast(entry.id)
        .map(|cast| (entry, cast)))
}

/// CR 113.10, 611.2a, 601.2i: the cast triggers live resolved effects give
/// a spell on the stack: each standing rule whose caster cast it from its
/// zone, and each `next` rule this spell spent (CR 611.2f). CR 702.85a: the
/// ability triggers only on its own spell's cast, so a spell cast before
/// the effect began never fires it.
fn effect_granted_triggers(txn: &RulesTxn, object: ObjectId) -> Result<Vec<GrantKey>, String> {
    let Some((entry, cast)) = cast_spell_entry(txn, object)? else {
        return Ok(vec![]);
    };
    let caster = entry.controller;
    let facts = txn.object_before(object)?;
    Ok(txn
        .state
        .rules
        .effects
        .iter()
        .filter_map(|e| match &e.kind {
            ResolvedEffectKind::SpellRule {
                caster: granted,
                spells,
                from,
                next,
                gives,
                spent_by,
            } => {
                let &SpellGift::Trigger { step } = gives else {
                    return None;
                };
                let applies = if *next {
                    *spent_by == Some(entry.id)
                } else {
                    *granted == caster
                        && from.is_none_or(|zone| {
                            history_query::zone_matches(zone, Some(cast.from), caster)
                        })
                        && triggers::cast_facts_hold(
                            txn,
                            spells,
                            entry.id,
                            &facts,
                            caster.into(),
                            true,
                            &|_| None,
                        )
                };
                applies.then_some(GrantKey::Effect {
                    effect: EffectKey::Resolved { id: e.id },
                    step,
                    change: 0,
                })
            }
            _ => None,
        })
        .collect())
}

/// CR 113.10, 601.2i, 611.3a: the cast triggers battlefield statics give
/// a spell on the stack, read against the cast that put it there: its
/// caster, the zone it was cast from, and its characteristics and mana
/// value (with X, CR 202.3e) as it became cast. A copy was never cast
/// (CR 707.10), so it records no cast and has none.
fn spell_granted_triggers(
    txn: &RulesTxn,
    object: ObjectId,
) -> Result<Vec<(GrantKey, &mtg_contracts::TriggeredAbility)>, String> {
    let summary = txn.static_summary();
    if !summary.unresolved && !summary.spell_ability {
        return Ok(vec![]);
    }
    let Some((entry, cast)) = cast_spell_entry(txn, object)? else {
        return Ok(vec![]);
    };
    let caster = entry.controller;
    let facts = txn.object_before(object)?;
    let mut grants = vec![];
    for (source, key, effect) in txn.battlefield_statics_keyed(None)? {
        let Some(StaticRule::SpellAbility(grant)) =
            txn.unpack_static_rule(source, effect, |r| matches!(r, StaticRule::SpellAbility(_)))?
        else {
            continue;
        };
        let Some(ability) = grant.gives.trigger() else {
            continue;
        };
        let grantor = key.grant(0)?;
        let given = if let SpellRuleGift::Option(_) = &grant.gives {
            // CR 702.78a, 702.78b: it comes with the cost this very gift
            // offered, which the spell records.
            let (face, origin) = grant_origin(txn, grantor)?;
            (entry.declaration.chosen().iter()).any(|row| {
                matches!(&row.option, cast::OptionRef::Granted(given)
                    if given.is_from(origin, face))
            })
        } else {
            txn.static_player(&grant.caster, txn.seats(source), caster)
                && grant
                    .from
                    .is_none_or(|zone| history_query::zone_matches(zone, Some(cast.from), caster))
                && triggers::cast_facts_hold(
                    txn,
                    &grant.spells,
                    entry.id,
                    &facts,
                    source.controller.into(),
                    txn.is_live(caster),
                    &|_| None,
                )
                && spell_gifts::nth_cast(txn, grant, entry.id, caster, source.controller)?
        };
        if given {
            grants.push((grantor, ability));
        }
    }
    Ok(grants)
}

pub(super) fn granted_abilities<'a>(
    txn: &'a RulesTxn,
    object: ObjectId,
    sources: Option<&'a [CardId]>,
) -> Result<Vec<(GrantKey, GrantedRef<'a>)>, String> {
    debug_assert!(sources.is_none_or(|s| s == txn.static_source_index()));
    if txn
        .current(object)
        .is_ok_and(|o| o.exiled_face_down.is_some())
    {
        return Ok(vec![]);
    }
    let summary = txn.static_summary();
    if !summary.unresolved
        && !summary.grant_ability
        && !txn.state.rules.effects.iter().any(|e| {
            matches!(&e.kind, ResolvedEffectKind::Continuous { changes, .. }
                if changes.iter().any(|c| matches!(c, ResolvedChange::GrantAbility { .. })))
        })
    {
        return Ok(vec![]);
    }
    // CR 613.7: a later removal of every ability, static or resolved,
    // takes an earlier grant (the order is `ability_rows`'s).
    let mut granted = vec![];
    for row in txn.ability_rows(object, sources)?.0 {
        match row {
            AbilityRow::GrantAbility(grant, ability) => granted.push((grant, ability)),
            AbilityRow::RemoveAll => granted.clear(),
            _ => {}
        }
    }
    Ok(granted)
}

// (timestamp, static before resolved, APNAP rank, static source, its
// removals before its grants); resolved effects in creation order.
type AbilityPlace = (u64, u8, u8, Option<StaticSource>, bool);

fn collect_static_ability_rows<'a>(
    txn: &'a RulesTxn,
    object: ObjectId,
    sources: Option<&'a [CardId]>,
    rows: &mut Vec<(AbilityPlace, AbilityRow<'a>)>,
    forbidden: &mut Vec<KeywordAbility>,
) -> Result<(), String> {
    let summary = txn.static_summary();
    if summary.unresolved || summary.layer_ability {
        for (timestamp, key, change_index, change) in
            txn.static_changes_keyed(object, Layer::Ability, sources)?
        {
            // CR 613.7m: simultaneous sources go in APNAP order, one
            // controller's in object-table order as in every other layer.
            let rank = txn.source_rank(key.source);
            let removing = (timestamp, 0, rank, Some(key.source), false);
            let granting = (timestamp, 0, rank, Some(key.source), true);
            match change {
                Change::AddKeywords { keywords } => {
                    rows.push((granting, AbilityRow::Grant(keywords)))
                }
                // CR 607.2d, 702.16a: a chosen quality is the one the source
                // keeps.
                Change::QualityProtection { qualities } => {
                    let told = if qualities
                        .iter()
                        .any(mtg_contracts::kir::Pred::reads_kept_answer)
                    {
                        let kept = txn.kept(txn.current(key.source.object()?)?);
                        let told = |q: &mtg_contracts::kir::Pred| {
                            q.with_kept(&|link| kept.value(link).cloned())
                        };
                        qualities.iter().map(told).collect::<Vec<_>>().into()
                    } else {
                        qualities.as_slice().into()
                    };
                    rows.push((granting, AbilityRow::Qualities(told)))
                }
                Change::PlayerProtection { player } => {
                    let link = player.answer_link().ok_or("protection from a player")?;
                    let source = txn.current(key.source.object()?)?;
                    if let Some(player) = txn.kept(source).player(link) {
                        rows.push((granting, AbilityRow::FromPlayer(player)))
                    }
                }
                Change::ColorProtection { colors } => {
                    let outside;
                    let colors = if matches!(
                        colors,
                        mtg_contracts::kir::ColorsValue::OutsideCommanderIdentity {}
                    ) {
                        // CR 109.4c, 109.5: "your" follows the static source.
                        let controller = match key.source {
                            StaticSource::Object(id) => txn.current(id)?.controller,
                            StaticSource::Emblem(timestamp) => txn.emblem(timestamp)?.owner,
                        };
                        let Some(identity) = crate::query::commander_colors(
                            txn.state.rules.commanders.records.values(),
                            controller,
                        ) else {
                            continue;
                        };
                        outside = [Color::W, Color::U, Color::B, Color::R, Color::G]
                            .into_iter()
                            .filter(|c| !identity.contains(c))
                            .collect::<Vec<_>>();
                        outside.as_slice()
                    } else if let mtg_contracts::kir::ColorsValue::Listed { colors } = colors {
                        colors
                    } else {
                        let kept = txn.kept(txn.current(key.source.object()?)?);
                        crate::engine::effects::characteristics::static_colors(kept, colors)?
                            .unwrap_or_default()
                    };
                    for color in colors {
                        let keyword =
                            mtg_contracts::fixed_color_protection::keyword_for_color(*color)
                                .ok_or("protection colour")?;
                        rows.push((granting, AbilityRow::GrantName(*keyword)));
                    }
                }
                Change::GrantAbility { ability } => rows.push((
                    granting,
                    AbilityRow::GrantAbility(key.grant(change_index)?, ability.into()),
                )),
                Change::AbilitiesOf { of } => {
                    let borrowed = borrowed::abilities_of(txn, key, change_index, of)?;
                    rows.extend(borrowed.into_iter().map(|(grant, ability)| {
                        let row = AbilityRow::GrantAbility(grant, ability);
                        (granting, row)
                    }));
                }
                Change::RemoveKeywords { keywords } => {
                    rows.push((removing, AbilityRow::Remove(keywords)))
                }
                Change::RemoveAllAbilities => rows.push((removing, AbilityRow::RemoveAll)),
                Change::ForbidKeywords { keywords } => forbidden.extend(keywords.iter().copied()),
                _ => {}
            }
        }
    }
    Ok(())
}

fn collect_resolved_ability_rows<'a>(
    txn: &'a RulesTxn,
    object: ObjectId,
    rows: &mut Vec<(AbilityPlace, AbilityRow<'a>)>,
    forbidden: &mut Vec<KeywordAbility>,
) -> Result<(), String> {
    // CR 611.2c/613.1f/400.7: resolved effects affect only the captured
    // incarnation; source departure does not end an already resolved
    // EOT grant. In change order, so "loses all abilities and gains
    // flying" keeps its own grant (CR 613.7).
    for (effect, index, change) in txn.resolved_effect_changes(object) {
        let order = (effect.timestamp, 1, 0, None, false);
        match change {
            ResolvedChange::QualityProtection { qualities } => {
                rows.push((order, AbilityRow::Qualities(qualities.into())))
            }
            ResolvedChange::AddKeywords { keywords } => {
                rows.push((order, AbilityRow::Grant(keywords)))
            }
            ResolvedChange::RemoveKeywords { keywords } => {
                rows.push((order, AbilityRow::Remove(keywords)))
            }
            // CR 113.11: a prohibition applies even to later grants and counters.
            ResolvedChange::ForbidKeywords { keywords } => {
                forbidden.extend(keywords.iter().copied())
            }
            ResolvedChange::RemoveAllAbilities => rows.push((order, AbilityRow::RemoveAll)),
            // CR 611.2c: the effect's grant, read from its face.
            ResolvedChange::GrantAbility { step } => {
                let grant = GrantKey::Effect {
                    effect: EffectKey::Resolved { id: effect.id },
                    step: *step,
                    change: index,
                };
                let face =
                    txn.face_definition(effect.origin.face_key().ok_or("missing grant face")?)?;
                rows.push((
                    order,
                    AbilityRow::GrantAbility(grant, crate::query::granted_ability(face, &grant)?),
                ));
            }
            _ => {}
        }
    }
    Ok(())
}

/// CR 701.60c: a suspected creature can't block, unless it lost the ability
/// that says so.
pub(in crate::engine) fn suspected_cant_block(
    txn: &RulesTxn,
    object: ObjectId,
) -> Result<bool, String> {
    if txn.current(object)?.suspected_at.is_none() {
        return Ok(false);
    }
    let rows = txn.ability_rows(object, None)?.0;
    let last = rows.iter().rev().find_map(|row| match row {
        AbilityRow::CantBlock => Some(true),
        AbilityRow::RemoveAll => Some(false),
        _ => None,
    });
    Ok(last == Some(true))
}
pub(super) fn ability_rows<'a>(
    txn: &'a RulesTxn,
    object: ObjectId,
    sources: Option<&'a [CardId]>,
) -> Result<(Vec<AbilityRow<'a>>, Vec<KeywordAbility>), String> {
    debug_assert!(sources.is_none_or(|s| s == txn.static_source_index()));
    let mut rows: Vec<(AbilityPlace, AbilityRow<'a>)> = vec![];
    let mut forbidden: Vec<KeywordAbility> = vec![];
    collect_static_ability_rows(txn, object, sources, &mut rows, &mut forbidden)?;
    let current = txn.current(object).ok();
    // CR 122.1b, 613.1f, 613.7c: a keyword counter grants its keyword in
    // layer 6 at the timestamp its kind last received.
    for stack in current.iter().flat_map(|o| &o.counters) {
        if let mtg_contracts::kir::CounterKind::Keyword { keyword } = &stack.kind {
            rows.push((
                (stack.timestamp, 1, 0, None, false),
                AbilityRow::GrantName(*keyword),
            ));
        }
    }
    if let Some(time) = current.and_then(|o| o.suspected_at) {
        let menace = AbilityRow::GrantName(KeywordAbility::Menace);
        for row in [menace, AbilityRow::CantBlock] {
            rows.push(((time, 1, 0, None, false), row));
        }
    }
    // CR 611.2c, 702.109a: haste a spell grants on completion applies for
    // as long as it remains that object, from the moment it entered.
    if let Some(o) = current
        && o.id == object
        && o.zone == Zone::Battlefield
        && o.entry_haste
    {
        let timestamp = o
            .battlefield_entry_timestamp
            .ok_or("missing haste grant timestamp")?;
        let haste = AbilityRow::GrantName(KeywordAbility::Haste);
        rows.push(((timestamp, 1, 0, None, false), haste));
    }
    collect_resolved_ability_rows(txn, object, &mut rows, &mut forbidden)?;
    rows.sort_by_key(|(order, _)| *order);
    // CR 613.7a, 613.8a: a granted static ability of the holder's own exists
    // only if no removal takes the grant, so it applies after each of them,
    // at the later of the holder's timestamp and the grant's.
    let mut held = vec![];
    for (place, row) in &rows {
        match row {
            AbilityRow::GrantAbility(_, GrantedRef::Static(ability)) => {
                held.extend(ability.held_keywords().map(|held| (*place, held)))
            }
            AbilityRow::RemoveAll => held.clear(),
            _ => {}
        }
    }
    if !held.is_empty()
        && let Some(o) = current.filter(|o| o.present_on_battlefield())
    {
        let source = StaticSource::Object(object);
        let timestamp = o.keyword_timestamp.ok_or("missing holder timestamp")?;
        let own = (timestamp, 0, txn.source_rank(source), Some(source), true);
        for (place, (keywords, condition)) in held {
            if txn.condition_holds(
                o,
                Some(condition),
                crate::engine::effects::ReadAt::Below(Layer::Ability),
            )? {
                rows.push((place.max(own), AbilityRow::Grant(keywords)));
            }
        }
        rows.sort_by_key(|(order, _)| *order);
    }
    Ok((rows.into_iter().map(|(_, row)| row).collect(), forbidden))
}

/// CR 605.1, 602.1: whether `object` has an ability of this kind, printed on
/// it, given by an effect, or a land's own (CR 305.6).
pub(super) fn has_ability(
    txn: &RulesTxn,
    object: ObjectId,
    ability: AbilityTest,
) -> Result<bool, String> {
    let definition = txn.copiable_definition(object)?;
    let kept = !txn.printed_abilities_lost(object)?;
    let mana = || -> Result<_, String> { txn.current_mana_abilities(object) };
    let own = |fits: &dyn Fn(&ActivatedAbility) -> bool| -> Result<bool, String> {
        if kept && definition.activated.iter().any(fits) {
            return Ok(true);
        }
        for key in txn.gained_abilities(txn.current(object)?).iter() {
            if matches!(key.resolve(txn)?, copiable_identity::Gained::Activated(ability) if kept && fits(ability))
            {
                return Ok(true);
            }
        }
        Ok((txn.granted_activated_abilities(object)?.iter()).any(|(_, ability)| fits(ability)))
    };
    let taps_land = || Ok::<_, String>(!txn.intrinsic_mana_colors(object)?.is_empty());
    Ok(match ability {
        AbilityTest::Nonmana => own(&|_| true)?,
        AbilityTest::TapCost => {
            own(&|ability| ability.cost().terms.taps_source())?
                || (mana()?.iter()).any(|(_, ability)| ability.taps_source())
                || taps_land()?
        }
        AbilityTest::Mana => {
            !mana()?.is_empty()
                || taps_land()?
                || (txn.object_triggered_abilities(object)?.iter())
                    .any(|held| (held.definition.immediate_mana_output()).is_some())
        }
    })
}
