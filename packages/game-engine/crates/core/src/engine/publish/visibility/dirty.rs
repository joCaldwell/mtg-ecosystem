//! Dirty-card tracking, board cleanliness and core cache reuse for publication.
use super::*;

fn mark_effect_dirty(
    effect: &ResolvedEffect,
    dirty: &mut BTreeSet<CardId>,
    effect_dirty: &mut BTreeSet<CardId>,
) -> bool {
    match &effect.kind {
        ResolvedEffectKind::Continuous { targets, .. } => {
            for id in targets {
                dirty.insert(id.card);
                effect_dirty.insert(id.card);
            }
            false
        }
        // CR 707.2, 613.2a: a copy effect changes layer-1 copiable values and
        // can add, remove, or replace any static ability on the recipient.
        ResolvedEffectKind::Copy { targets, .. } => {
            for id in targets {
                dirty.insert(id.card);
                effect_dirty.insert(id.card);
            }
            true
        }
        ResolvedEffectKind::ActivationProhibition { target, .. }
        | ResolvedEffectKind::Combat {
            affects: mtg_contracts::kir::CombatScope::Target { target },
            ..
        } => {
            dirty.insert(target.card);
            effect_dirty.insert(target.card);
            false
        }
        ResolvedEffectKind::Combat {
            affects: mtg_contracts::kir::CombatScope::Matching { .. },
            ..
        }
        | ResolvedEffectKind::PlayerRestriction { .. }
        | ResolvedEffectKind::PlayerKeywords { .. }
        | ResolvedEffectKind::MaximumHandSize { .. }
        | ResolvedEffectKind::SpellRule { .. } => true,
        ResolvedEffectKind::Replacement { .. }
        | ResolvedEffectKind::AdditionalLandPlays { .. }
        | ResolvedEffectKind::DamageCantBePrevented { .. }
        | ResolvedEffectKind::UntapSkip { .. }
        | ResolvedEffectKind::CantBeReplaced { .. }
        | ResolvedEffectKind::Permit { .. } => false,
    }
}

pub(super) fn frame_clean(f: &Frame) -> bool {
    if let Frame::Paying { payment } = f {
        return payment.for_.resume().is_none();
    }
    !matches!(
        f,
        Frame::Kernel { .. }
            | Frame::ReplacementOrder { .. }
            | Frame::BattlefieldEntry { .. }
            | Frame::ResolutionChoice { .. }
            | Frame::SettleBatch { .. }
    )
}

pub(super) fn stack_clean(r: &RulesTables) -> bool {
    r.detached.is_empty()
        && r.stack.iter().all(|e| {
            !(matches!(e.kind, StackKind::Activated { .. })
                && (e.source_facts.as_ref())
                    .is_some_and(|fact| matches!(fact.zone, Zone::Hand { .. })))
                && !e
                    .declaration
                    .paid
                    .iter()
                    .any(chosen_cost::PaidObject::is_revealed)
        })
}

pub(super) fn compute_dirty_cards(
    rules: &RulesTables,
    old: &Published,
    raw: &BTreeSet<CardId>,
    effect_dirty: &mut BTreeSet<CardId>,
    global_effects_changed: &mut bool,
) -> BTreeSet<CardId> {
    let mut dirty = raw.clone();
    // CR 701.40b: a manifested permanent's identity is shown while its
    // mana cost is paid to turn it face up.
    dirty.extend(
        [rules, &old.rules]
            .into_iter()
            .filter_map(|rules| face_down::turning_face_up(rules).map(|id| id.card)),
    );
    if rules.mana_ability_uses != old.rules.mana_ability_uses {
        for entry in rules
            .mana_ability_uses
            .symmetric_difference(&old.rules.mana_ability_uses)
        {
            dirty.insert(entry.source.card);
        }
    }
    if rules.activation_uses != old.rules.activation_uses {
        let changed = (rules.activation_uses).symmetric_difference(&old.rules.activation_uses);
        dirty.extend(changed.map(|used| used.source.card));
    }
    // CR 607.2d: a mode chosen this turn can be chosen again in the next.
    if rules.turn.number != old.rules.turn.number {
        let keeps = rules.objects.iter().filter(|(_, o)| o.keeps_modes());
        dirty.extend(keeps.map(|(card, _)| card));
    }
    if rules.cast_uses != old.rules.cast_uses {
        let uses = [&rules.cast_uses, &old.rules.cast_uses];
        dirty.extend(
            (uses.into_iter().flatten().flatten())
                .filter_map(|used| Some(used.limited.source.object()?.card)),
        );
    }
    // CR 702.103b: the options chosen for a spell can make it another card type.
    if !Shared::same(&rules.stack, &old.rules.stack) {
        let spells = (rules.stack.iter()).filter(|entry| entry.kind == StackKind::Spell);
        dirty.extend(spells.filter_map(|entry| {
            let before = old.rules.stack.iter().find(|old| old.id == entry.id);
            let same =
                before.is_some_and(|old| old.declaration.options == entry.declaration.options);
            entry.source.filter(|_| !same).map(|spell| spell.card)
        }));
    }
    // CR 708.2: a ban on a permanent names its source only while that is face up.
    for effect in rules.effects.iter() {
        if let ResolvedEffectKind::ActivationProhibition { target, .. } = &effect.kind
            && raw.contains(&effect.origin.source.card)
        {
            dirty.insert(target.card);
        }
    }
    // CR 613.2a / 611.2c: a resolved effect that begins or ends marks its
    // targeted objects in `effect_dirty` so any static source whose derived
    // layers changed invalidates the layer/row cache; copy, spell-rule, and
    // global prohibition/restriction effects invalidate globally.
    if !Shared::same(&rules.effects, &old.rules.effects) {
        for effect in rules.effects.iter() {
            if !old.rules.effects.contains(effect) {
                *global_effects_changed |= mark_effect_dirty(effect, &mut dirty, effect_dirty);
            }
        }
        for effect in old.rules.effects.iter() {
            if !rules.effects.contains(effect) {
                *global_effects_changed |= mark_effect_dirty(effect, &mut dirty, effect_dirty);
            }
        }
    }
    dirty
}

// Current keywords and face-down abilities share the object core, effect dirty
// set and layer epoch (including turn-up, ability loss and copy changes).
// Dependencies of project_visible_object, its derived characteristics and
// ability restrictions: physical definitions, emblems, global effects,
// finished state, player live status, linked exile, and for board-dependent
// statics (conditions, dynamic amounts, layer-2 control, or P/T-filtered
// statics paired with CDAs/self-dynamic P/T) also stack, turn, active,
// life, combat, and dirty cards. A change of a player's marks also
// invalidates self-only bonuses on otherwise clean permanents.
// Reusing a viewer row without re-checking handles also requires unchanged
// viewer knowledge, the same issued handle, no cached foreign handles
// (CR 400.7), no active attachment or exile link, and no face-down card
// (see stored_view).
#[allow(clippy::too_many_arguments)]
pub(super) fn compute_board_clean(
    rules: &RulesTables,
    old: &Published,
    projection: &ProjectionIndex,
    summary: &state::StaticSummary,
    dirty: Option<&BTreeSet<CardId>>,
    effect_dirty: &BTreeSet<CardId>,
    same_definitions: bool,
    global_effects_changed: bool,
    pt_dependent_others: &mut bool,
) -> bool {
    let mut matching_combat_reads_pt = false;
    let mut matching_combat_reads_board = false;
    for effect in rules.effects.iter().chain(old.rules.effects.iter()) {
        if let ResolvedEffectKind::Combat {
            affects: mtg_contracts::kir::CombatScope::Matching { filter, .. },
            ..
        } = &effect.kind
        {
            let needs = filter.needs();
            matching_combat_reads_pt |= needs.stats;
            matching_combat_reads_board |= needs.board;
        }
    }
    *pt_dependent_others =
        summary.reads_pt || old.cache.static_summary.reads_pt || matching_combat_reads_pt;
    let has_cda_or_self_dyn = !old.cache.index.cda_cards.is_empty()
        || !projection.cda_cards.is_empty()
        || !old.cache.index.self_dynamic_sources.is_empty()
        || !projection.self_dynamic_sources.is_empty();
    let has_board_dep_statics = !rules.emblems.is_empty()
        || summary.unresolved
        || summary.board_dependent_core_statics
        || old.cache.static_summary.unresolved
        || old.cache.static_summary.board_dependent_core_statics
        || matching_combat_reads_board
        || (*pt_dependent_others && has_cda_or_self_dyn);
    let combat_dep_statics = summary.combat_dependent_core_statics
        || old.cache.static_summary.combat_dependent_core_statics
        || rules.effects.iter().any(|effect| {
            matches!(
                effect.kind,
                ResolvedEffectKind::Combat {
                    affects: mtg_contracts::kir::CombatScope::Matching { .. },
                    ..
                }
            )
        });
    let board_clean = if has_board_dep_statics {
        Shared::same(&rules.stack, &old.rules.stack)
            && rules.turn.number == old.rules.turn.number
            && rules.active == old.rules.active
            && rules.day_night == old.rules.day_night
            && rules
                .players
                .iter()
                .zip(old.rules.players.iter())
                .all(|(new, old)| {
                    new.life == old.life && new.counters == old.counters && new.marks == old.marks
                })
            && rules.combat == old.rules.combat
            && rules.blocking_creatures == old.rules.blocking_creatures
            && dirty.is_some_and(BTreeSet::is_empty)
    } else {
        (!combat_dep_statics
            || (rules.combat == old.rules.combat
                && rules.blocking_creatures == old.rules.blocking_creatures))
            && dirty.is_some_and(|dirty| {
                dirty.iter().all(|card| {
                    let affects_other_statics = old
                        .cache
                        .index
                        .core_static_sources
                        .binary_search(card)
                        .is_ok()
                        || projection.core_static_sources.binary_search(card).is_ok();
                    let static_ok = !affects_other_statics
                        || (!effect_dirty.contains(card)
                            && old
                                .rules
                                .objects
                                .get(card)
                                .zip(rules.objects.get(card))
                                .is_some_and(|(o, n)| static_source_unchanged_for_others(o, n)));
                    static_ok
                        && old
                            .rules
                            .objects
                            .get(card)
                            .is_none_or(|o| o.attached_to.is_none())
                        && rules
                            .objects
                            .get(card)
                            .is_none_or(|o| o.attached_to.is_none())
                })
            })
    };
    same_definitions
        && same_marks(rules, &old.rules)
        && rules.emblems == old.rules.emblems
        && !global_effects_changed
        && matches!(rules.frame, Frame::Finished { .. })
            == matches!(old.rules.frame, Frame::Finished { .. })
        && rules
            .players
            .iter()
            .zip(old.rules.players.iter())
            .all(|(new, old)| new.status == old.status)
        && rules.linked_exile == old.rules.linked_exile
        && board_clean
}

#[allow(clippy::too_many_arguments)]
pub(super) fn reuse_object_cores(
    txn: &RulesTxn,
    previous: Option<&Arc<Published>>,
    projection: &ProjectionIndex,
    summary: &state::StaticSummary,
    dirty: Option<&BTreeSet<CardId>>,
    clean_except: Option<&BTreeSet<CardId>>,
    same_definitions: bool,
    layer_epoch: u64,
) -> Arc<BTreeMap<ObjectId, Arc<ObjectCore>>> {
    let rules = &txn.state.rules;
    let Some(old) = previous else {
        return Arc::default();
    };
    if old.cache.layer_epoch == layer_epoch {
        let mut c = old.cache.cores.clone();
        if let Some(dirty) = clean_except
            && !dirty.is_empty()
        {
            Arc::make_mut(&mut c).retain(|id, _| !dirty.contains(&id.card));
        }
        c
    } else if same_definitions
        && rules.emblems.is_empty()
        && old.rules.emblems.is_empty()
        && Shared::same(&rules.effects, &old.rules.effects)
        && rules.effects.is_empty()
        && !summary.unresolved
        && !summary.zoned_continuous
        && !summary.spell_ability
        && !old.cache.static_summary.unresolved
        && !old.cache.static_summary.zoned_continuous
        && !old.cache.static_summary.spell_ability
        && let Some(dirty) = dirty
    {
        // Non-battlefield, non-stack cards without zone-spanning CDAs are
        // unaffected by battlefield layers, combat, or turn transitions.
        let mut c = old.cache.cores.clone();
        Arc::make_mut(&mut c).retain(|id, _| {
            !dirty.contains(&id.card)
                && !rules.tokens.contains_key(&id.card)
                && projection.cda_cards.binary_search(&id.card).is_err()
                && old.cache.index.cda_cards.binary_search(&id.card).is_err()
                && rules.objects.get(&id.card).is_some_and(|o| {
                    o.id == *id
                        && matches!(
                            o.zone,
                            Zone::Hand { .. }
                                | Zone::Graveyard { .. }
                                | Zone::Exile
                                | Zone::Command { .. }
                        )
                })
                && txn.physical_definition(id.card).is_ok_and(|def| {
                    // CR 702.178b: nor one with an ability it gives itself there.
                    std::iter::once(def)
                        .chain(def.back_face.as_deref())
                        .all(|face| {
                            !(face.static_abilities.iter())
                                .any(|a| a.functioning_zone == FunctioningZone::Any)
                                && !ability_layers::graveyard_grantor(face)
                        })
                })
        });
        c
    } else {
        Arc::default()
    }
}

pub(super) fn compute_player_clean(
    rules: &RulesTables,
    previous: Option<&Arc<Published>>,
    projection: &ProjectionIndex,
    summary: &state::StaticSummary,
) -> Seats<bool> {
    let none = rules.graveyards.map_ref(|_| false);
    let Some(old) = previous else {
        return none;
    };
    let players_base_clean = same_marks(rules, &old.rules)
        && rules.turn.step == old.rules.turn.step
        && Shared::same(&rules.effects, &old.rules.effects)
        && !summary.unresolved
        && !summary.player_restrictions
        && !summary.player_keywords
        && !old.cache.static_summary.unresolved
        && !old.cache.static_summary.player_restrictions
        && !old.cache.static_summary.player_keywords;
    if !players_base_clean {
        return none;
    }
    let same_players = Shared::same(&rules.players, &old.rules.players);
    let same_graveyards = Shared::same(&rules.graveyards, &old.rules.graveyards);
    rules.graveyards.seating().seats(|player| {
        let seat = usize::from(player.0);
        (same_players || rules.players.get(seat) == old.rules.players.get(seat))
            && (same_graveyards || rules.graveyards[seat] == old.rules.graveyards[seat])
            && projection.hand_counts[seat] == old.cache.index.hand_counts[seat]
            && projection.library_counts[seat] == old.cache.index.library_counts[seat]
            && rules
                .match_state
                .as_ref()
                .and_then(|m| m.library_shuffles.get(seat))
                == old
                    .rules
                    .match_state
                    .as_ref()
                    .and_then(|m| m.library_shuffles.get(seat))
    })
}

fn same_marks(rules: &RulesTables, old: &RulesTables) -> bool {
    (rules.players.iter())
        .zip(old.players.iter())
        .all(|(new, old)| new.marks == old.marks)
}
