//! Layer-6 ability rows, granted abilities, granted activated abilities, and object/spell triggered abilities.

use super::borrowed;
use super::grants::{grant_origin, granted_triggered};
use super::{AbilityRow, GrantEffect, GrantKey, HeldStatic, HeldTrigger, StaticSource};
use crate::engine::effects::{Facts, Holder, ReadAt, StaticChange};
use crate::engine::{
    ActivatedAbility, CardId, Color, EffectiveTriggerAbility, FaceDown, KeywordAbility, ObjectId,
    ResolvedChange, RulesTxn, StackInstance, Zone, cast, copiable_identity, history_query,
    spell_gifts, triggers,
};
use crate::query::GrantedRef;
use mtg_contracts::kir::{
    AbilityTest, Change, Keeps, Layer, ProtectionFrom, Rule, SpellCasts, SpellRuleGift,
};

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
    if summary.unresolved || summary.gives_triggers {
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
    if txn.state.rules.effects.is_empty() {
        return Ok(vec![]);
    }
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
        .filter_map(|e| {
            let (rule, bound) = e.spell_rule()?;
            if !matches!(rule.gives, SpellRuleGift::Trigger { .. }) {
                return None;
            }
            let applies = if rule.casts == SpellCasts::Next {
                e.spent_by() == Some(entry.id)
            } else {
                bound.players.contains(&caster)
                    && spell_gifts::cast_as(txn, rule, entry.id, &facts, (caster, cast.from))
            };
            applies.then_some(GrantKey::Effect {
                effect: GrantEffect::Resolved { id: e.id },
                step: bound.step?,
                change: 0,
                inner: None,
            })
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
    for held in txn.static_rules(None, |r| matches!(r, Rule::SpellAbility(_)))? {
        let Rule::SpellAbility(grant) = held.rule else {
            continue;
        };
        let Some(ability) = grant.gives.trigger() else {
            continue;
        };
        let grantor = held.key.grant(txn, 0)?;
        let you = held.maker.you();
        let given = if let SpellRuleGift::Option(_) = &grant.gives {
            // CR 702.78a, 702.78b: it comes with the cost this very gift
            // offered, which the spell records.
            let (face, origin) = grant_origin(txn, grantor)?;
            (entry.declaration.chosen().iter()).any(|row| {
                matches!(&row.option, cast::OptionRef::Granted(given)
                    if given.is_from(origin, face))
            })
        } else {
            txn.static_player(&grant.caster, txn.seats(held.maker), caster)
                && grant
                    .from
                    .is_none_or(|zone| history_query::zone_matches(zone, Some(cast.from), caster))
                && triggers::cast_facts_hold(
                    txn,
                    &grant.spells,
                    entry.id,
                    &facts,
                    you.into(),
                    txn.is_live(caster),
                    &|_| None,
                )
                && spell_gifts::nth_cast(txn, grant, entry.id, caster, you)?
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
    let summary = txn.static_summary();
    if !summary.unresolved
        && !summary.gives_activated
        && !summary.gives_triggers
        && !summary.gives_statics
    {
        return Ok(vec![]);
    }
    if txn
        .current_opt(object)
        .is_some_and(|o| o.exiled_face_down.is_some())
    {
        return Ok(vec![]);
    }
    // CR 613.7: a later removal of every ability, static or resolved,
    // takes an earlier grant (the order is `ability_rows`'s).
    borrowed::grants(txn, object, txn.ability_rows(object, sources)?.0)
}

/// (timestamp, static before resolved, APNAP rank, static source, its
/// removals before its grants); resolved effects in creation order.
pub(super) type AbilityPlace = (u64, u8, u8, Option<StaticSource>, bool);
/// Layer-6 changes in the order they apply, and the keywords forbidden.
pub(super) type Rows<'a> = (Vec<(AbilityPlace, AbilityRow<'a>)>, Vec<KeywordAbility>);

fn static_rows<'a>(
    txn: &'a RulesTxn,
    changes: impl IntoIterator<Item = StaticChange<'a>>,
    (rows, forbidden): &mut Rows<'a>,
) -> Result<(), String> {
    for made in changes {
        let (held, change) = (made.held, made.change);
        // CR 613.7m: simultaneous sources go in APNAP order, one
        // controller's in object-table order as in every other layer.
        let place = |grants| {
            let source = held.maker.source();
            (made.time, 0, held.maker.rank(), Some(source), grants)
        };
        let (removing, granting) = (place(false), place(true));
        match change {
            Change::AddKeywords { keywords } => rows.push((granting, AbilityRow::Grant(keywords))),
            // CR 607.2d, 702.16a: a chosen quality is the one the source
            // keeps.
            Change::Protection { from, keeps } => {
                let qualities = match from {
                    ProtectionFrom::Qualities(qualities) => {
                        if qualities
                            .iter()
                            .any(mtg_contracts::kir::Pred::reads_kept_answer)
                        {
                            let kept = txn.kept(held.maker);
                            qualities
                                .iter()
                                .map(|q| q.with_kept(&|link| kept.value(link).cloned()))
                                .collect::<Vec<_>>()
                                .into()
                        } else {
                            qualities.as_slice().into()
                        }
                    }
                    ProtectionFrom::Everything => {
                        rows.push((
                            granting,
                            AbilityRow::GrantName(KeywordAbility::ProtectionFromEverything),
                        ));
                        continue;
                    }
                    ProtectionFrom::Player(player) => {
                        let link = player.answer_link().ok_or("protection from a player")?;
                        if let Some(player) = txn.kept(held.maker).player(link) {
                            rows.push((granting, AbilityRow::FromPlayer(player)))
                        }
                        continue;
                    }
                    other => {
                        let colors = match other {
                            ProtectionFrom::OutsideCommanderIdentity => {
                                let Some(identity) = crate::query::commander_colors(
                                    txn.state.rules.commanders.records.values(),
                                    held.maker.you(),
                                ) else {
                                    continue;
                                };
                                [Color::W, Color::U, Color::B, Color::R, Color::G]
                                    .into_iter()
                                    .filter(|c| !identity.contains(c))
                                    .collect::<Vec<_>>()
                            }
                            ProtectionFrom::ChosenColors(of) => {
                                let kept = txn.kept(held.maker);
                                let Some(mtg_contracts::kir::PickedValue::Colors { colors }) =
                                    of.answer_link().and_then(|link| kept.value(link))
                                else {
                                    continue;
                                };
                                colors.clone()
                            }
                            _ => unreachable!(),
                        };
                        colors
                            .into_iter()
                            .map(|color| {
                                mtg_contracts::kir::Pred(vec![mtg_contracts::kir::Atom::Color {
                                    color,
                                }])
                            })
                            .collect::<Vec<_>>()
                            .into()
                    }
                };
                rows.push((
                    granting,
                    AbilityRow::Protection {
                        qualities,
                        keeps: *keeps,
                        source: held.key.source.object(),
                    },
                ))
            }
            Change::GrantAbility { ability } => rows.push((
                granting,
                AbilityRow::GrantAbility(held.key.grant(txn, made.index)?, ability.into()),
            )),
            Change::AbilitiesOf { of } => {
                rows.push((granting, AbilityRow::Borrow(held.key, made.index, of)))
            }
            Change::RemoveKeywords { keywords } => {
                rows.push((removing, AbilityRow::Remove(keywords)))
            }
            Change::RemoveAllAbilities => rows.push((removing, AbilityRow::RemoveAll)),
            Change::ForbidKeywords { keywords } => forbidden.extend(keywords.iter().copied()),
            _ => {}
        }
    }
    Ok(())
}

fn collect_resolved_ability_rows<'a>(
    txn: &'a RulesTxn,
    object: ObjectId,
    (rows, forbidden): &mut Rows<'a>,
) -> Result<(), String> {
    // CR 611.2c/613.1f/400.7: resolved effects affect only the captured
    // incarnation; source departure does not end an already resolved
    // EOT grant. In change order, so "loses all abilities and gains
    // flying" keeps its own grant (CR 613.7).
    for (effect, index, change) in txn.resolved_effect_changes(object) {
        let order = (effect.timestamp, 1, 0, None, false);
        match change {
            ResolvedChange::Protection { qualities } => rows.push((
                order,
                AbilityRow::Protection {
                    qualities: qualities.into(),
                    keeps: Keeps::Nothing,
                    source: None,
                },
            )),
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
                    effect: GrantEffect::Resolved { id: effect.id },
                    step: *step,
                    change: index,
                    inner: None,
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

/// The layer-6 changes to `object` that no given static ability makes and
/// that wait for no other: a permanent's own statics and an emblem's, its
/// counters and resolved effects.
pub(super) fn first_rows<'a>(
    txn: &'a RulesTxn,
    object: ObjectId,
    sources: Option<&'a [CardId]>,
) -> Result<Rows<'a>, String> {
    let own = txn.own_statics(sources, true).filter(|held| !held.waits());
    rows_with(txn, object, sources, own)
}

fn rows_with<'a>(
    txn: &'a RulesTxn,
    object: ObjectId,
    sources: Option<&'a [CardId]>,
    statics: impl Iterator<Item = HeldStatic<'a>>,
) -> Result<Rows<'a>, String> {
    let mut found: Rows<'a> = Default::default();
    let summary = txn.static_summary();
    if summary.unresolved || summary.layer_ability {
        let changes = txn.changes_of(statics, object, Layer::Ability, sources)?;
        static_rows(txn, changes, &mut found)?;
    }
    let rows = &mut found.0;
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
    // CR 611.2c, 614.1c, 702.109a: what it entered with, or its spell's
    // completion gave it, lasts as long as it remains that object.
    if let Some(o) = current
        && o.id == object
        && o.zone == Zone::Battlefield
        && !o.entered_with.is_empty()
    {
        let timestamp = o
            .battlefield_entry_timestamp
            .ok_or("missing entry keyword timestamp")?;
        let given = o
            .entered_with
            .iter()
            .map(|name| AbilityRow::GrantName(*name));
        rows.extend(given.map(|row| ((timestamp, 1, 0, None, false), row)));
    }
    collect_resolved_ability_rows(txn, object, &mut found)?;
    found.0.sort_by_key(|(order, _)| *order);
    Ok(found)
}

/// Every layer-6 change to `object`. CR 613.7a, 613.8b: those of statics
/// given in this layer go by the time they were given; then those whose
/// recipients depend on abilities, by time.
pub(super) fn all_rows<'a>(
    txn: &'a RulesTxn,
    object: ObjectId,
    sources: Option<&'a [CardId]>,
) -> Result<Rows<'a>, String> {
    debug_assert!(sources.is_none_or(|s| s == txn.static_source_index()));
    let summary = txn.static_summary();
    if !summary.gives_statics && !summary.waiting {
        return rows_with(txn, object, sources, txn.own_statics(sources, true));
    }
    let own = txn.own_statics(sources, true).filter(|held| !held.waits());
    let early = txn.early_statics()?.into_iter();
    let mut found = rows_with(txn, object, sources, own.chain(early))?;
    let Ok(target) = txn.current(object) else {
        return Ok(found);
    };
    let mut waiting: Vec<_> = (txn.own_statics(sources, false))
        .filter(HeldStatic::waits)
        .collect();
    waiting.sort_by_key(|held| (held.time, held.maker.rank()));
    for held in waiting {
        if waiting_reaches(txn, &held, target, &found, sources)? {
            static_rows(txn, StaticChange::all(held, Layer::Ability), &mut found)?;
        }
    }
    Ok(found)
}

/// Whether `held`, whose filter reads abilities, takes `target` once `rows`
/// have applied.
fn waiting_reaches(
    txn: &RulesTxn,
    held: &HeldStatic<'_>,
    target: &crate::engine::Object,
    rows: &Rows<'_>,
    sources: Option<&[CardId]>,
) -> Result<bool, String> {
    let at = ReadAt::Below(Layer::Ability);
    let Some(lasting) = held.lasting() else {
        return Ok(false);
    };
    let Some(filter) = lasting.hold.scope.filter() else {
        return Ok(false);
    };
    if !target.present_on_battlefield()
        || !txn.condition_holds(held.maker, lasting.hold.condition.as_ref(), at)?
    {
        return Ok(false);
    }
    let alive = txn.alive_removals(sources)?;
    let setters = txn.land_type_setters(sources);
    if !txn.static_exists(held, Some(Layer::Ability), &alive, setters)? {
        return Ok(false);
    }
    let told = crate::engine::attachments::folded_abilities::<KeywordAbility>(
        txn,
        target.id,
        sources,
        rows.0.iter().map(|(_, row)| row),
        &rows.1,
    )?;
    let facts: Facts<'_> = txn
        .facts_at(at, target, mtg_contracts::kir::Needs::default(), sources)?
        .having(told.keywords);
    txn.static_predicate(&filter, Holder::of(txn, held.maker), &facts)
}

pub(super) fn ability_rows<'a>(
    txn: &'a RulesTxn,
    object: ObjectId,
    sources: Option<&'a [CardId]>,
) -> Result<(Vec<AbilityRow<'a>>, Vec<KeywordAbility>), String> {
    let (rows, forbidden) = all_rows(txn, object, sources)?;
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
