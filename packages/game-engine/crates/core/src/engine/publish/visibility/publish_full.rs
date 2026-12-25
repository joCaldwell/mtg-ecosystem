//! Complete per-viewer publication and incremental core/row cache reuse.
use super::*;

impl RulesTxn {
    /// The complete projection: every handle, decision token and view row is
    /// derived again from the current rules. This is the definition that the
    /// incremental path in `publish.rs` must equal. `reference` selects the
    /// plain row-by-row view construction that debug builds compare with.
    #[inline]
    pub(in crate::engine::publish) fn publish_full(
        &mut self,
        decider: Option<&Decider>,
        reference: bool,
    ) -> Result<ProjectionCache, String> {
        publish_full(self, decider, reference)
    }
}

fn sync_ability_handles(
    k: &mut Knowledge,
    viewer: u8,
    abilities: &[StackId],
) -> Result<(), String> {
    if abilities.is_empty() {
        k.ability_handles.clear();
    } else {
        k.ability_handles.retain(|id, _| abilities.contains(id));
        for &id in abilities {
            if !k.ability_handles.contains_key(&id) {
                let handle = HandleId::new(viewer, k.next_ability_handle, k.namespace.as_deref());
                k.next_ability_handle = k
                    .next_ability_handle
                    .checked_add(1)
                    .ok_or("ability handle resource limit")?;
                k.ability_handles.insert(id, handle);
            }
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn sync_viewer_full(
    txn: &mut RulesTxn,
    v: u8,
    viewer: PlayerId,
    projection: &ProjectionIndex,
    cores: &ObjectCores,
    tops: &[LibraryTop],
    abilities: &[StackId],
    departed: &[PaidPermanent],
    effects: &[EffectKey],
    key: Option<(u64, u8)>,
    reference: bool,
) -> Result<Option<(usize, bool)>, String> {
    let searches = txn.search_library_viewer() == Some(viewer);
    let inspects = txn.inspection_viewer(viewer);
    let looked_prefix = txn
        .active_private_library_prefix()
        .filter(|(chooser, _)| *chooser == viewer)
        .map(|(_, pool)| pool);
    // A continuing look shares the full scan with resolving looks.
    // Stored views require card order for binary search.
    let mut visible = tops_for(tops, viewer).peekable();
    let has_tops = visible.peek().is_some();
    let base_vis_only = !reference
        && !has_tops
        && looked_prefix.is_none()
        && !searches
        && !inspects
        && frame_clean(&txn.state.rules.frame)
        && stack_clean(&txn.state.rules);
    let current: Vec<_> = if base_vis_only {
        projection
            .outside_libraries
            .iter()
            .filter_map(|card| txn.state.rules.objects.get(card))
            .filter(|o| match o.zone {
                Zone::Hand { owner } => owner == viewer,
                Zone::Library { .. } => false,
                _ => true,
            })
            .collect()
    } else if reference
        || has_tops
        || looked_prefix.is_some()
        || searches
        || inspects
        || matches!(
            txn.state.rules.frame,
            Frame::ResolutionChoice { .. }
                | Frame::SettleBatch { .. }
                | Frame::BattlefieldEntry { .. }
        )
    {
        txn.state
            .rules
            .objects
            .values()
            .filter(|o| txn.visible_to(viewer, o))
            .collect()
    } else {
        projection
            .outside_libraries
            .iter()
            .filter_map(|card| txn.state.rules.objects.get(card))
            .filter(|o| txn.visible_to(viewer, o))
            .collect()
    };
    let in_current = |id: ObjectId| -> bool {
        current
            .binary_search_by_key(&id.card, |object| object.id.card)
            .is_ok_and(|pos| current[pos].id == id)
    };
    let kept = |id: ObjectId| in_current(id) || departed.iter().any(|row| row.object == id);
    let previous_handles = &txn.state.knowledge.visibility[v as usize].handles;
    let has_extra_order = has_tops
        || looked_prefix.is_some()
        || searches
        || inspects
        || txn.visible_inspected_cards(viewer).next().is_some();
    let (looked, looked_set, disclosed, disclosed_set) = if has_extra_order {
        // CR 701.20, 701.22, 701.25: the viewer sees the prefix in
        // its bound order. Use that order even if the current library
        // order has changed since the inspection.
        let mut looked_set = BTreeSet::new();
        let looked = looked_prefix
            .into_iter()
            .flatten()
            .copied()
            .chain(visible)
            .chain(
                txn.visible_inspected_cards(viewer)
                    .filter(|id| matches!(txn.zone(*id), Some(Zone::Library { .. }))),
            )
            .filter(|id| {
                in_current(*id)
                    && previous_handles.handle_for(*id).is_none()
                    && looked_set.insert(*id)
            })
            .collect::<Vec<_>>();
        // CR 402.3, 701.20, 701.23: inspected hands and searched library
        // cards have identities but no disclosed order. A looked-at prefix
        // and a player-chosen order are separate from these groups.
        let unordered = current.iter().copied().filter(|object| {
            (inspects
                && matches!(object.zone, Zone::Hand { .. })
                && txn.inspection_visible(viewer, object.id)
                || searches
                    && matches!(object.zone, Zone::Library { .. })
                    && txn.search_library_visible(viewer, object.id))
                && previous_handles.handle_for(object.id).is_none()
                && !looked_set.contains(&object.id)
        });
        let disclosed =
            actuals::unordered_visibility_order(txn, unordered.map(|object| object.id))?;
        let disclosed_set = disclosed.iter().copied().collect::<BTreeSet<_>>();
        (looked, looked_set, disclosed, disclosed_set)
    } else {
        (Vec::new(), BTreeSet::new(), Vec::new(), BTreeSet::new())
    };
    let handles_before = txn.state.knowledge.visibility[v as usize]
        .handles
        .entries
        .clone();
    {
        let k_ro = &txn.state.knowledge.visibility[v as usize];
        let need_handle_retain = !k_ro.handles.entries.values().all(|&id| kept(id));
        let need_handle_insert = has_extra_order
            || departed
                .iter()
                .any(|row| k_ro.handles.handle_for(row.object).is_none())
            || current
                .iter()
                .any(|object| k_ro.handles.handle_for(object.id).is_none());
        let need_ability_update = if abilities.is_empty() {
            !k_ro.ability_handles.is_empty()
        } else {
            k_ro.ability_handles.len() != abilities.len()
                || abilities
                    .iter()
                    .any(|id| !k_ro.ability_handles.contains_key(id))
        };
        if need_handle_retain
            || need_handle_insert
            || need_ability_update
            || k_ro.decision_key() != key
        {
            // Written in place: the table is copied only if a fork
            // still shares it.
            let k = &mut *txn.state.knowledge.visibility[v as usize];
            if need_handle_retain {
                k.handles.retain_objects_with(kept);
            }
            if need_ability_update {
                sync_ability_handles(k, v, abilities)?;
            }
            // Allocate from visible rows only; hidden IDs never enter a handle.
            // Initial/global card order is internal, but hidden rows do not
            // consume viewer counters. Equal permitted histories retain equal
            // counters even when hidden cards/IDs differ.
            if need_handle_insert {
                for row in departed {
                    let handle = row.handles[v as usize]
                        .clone()
                        .ok_or("missing handle of a departed permanent")?;
                    k.handles.insert(handle, row.object);
                }
                if !has_extra_order {
                    for object in &current {
                        let id = object.id;
                        if k.handles.handle_for(id).is_none() {
                            let handle = HandleId::new(v, k.next_handle, k.namespace.as_deref());
                            k.next_handle = k
                                .next_handle
                                .checked_add(1)
                                .ok_or("visibility handle resource limit")?;
                            k.handles.insert(handle, id);
                        }
                    }
                } else {
                    // Allocate each disclosure group together. The physical slots
                    // occupied by its cards must not govern the aliases of other rows.
                    let ids = current
                        .iter()
                        .map(|object| object.id)
                        .filter(|id| !disclosed_set.contains(id) && !looked_set.contains(id))
                        .chain(disclosed)
                        .chain(looked);
                    for id in ids {
                        if k.handles.handle_for(id).is_none() {
                            let handle = HandleId::new(v, k.next_handle, k.namespace.as_deref());
                            k.next_handle = k
                                .next_handle
                                .checked_add(1)
                                .ok_or("visibility handle resource limit")?;
                            k.handles.insert(handle, id);
                        }
                    }
                }
            }
            k.set_decision_key(v as usize, key)?;
        }
    }
    let same_handles = Arc::ptr_eq(
        &txn.state.knowledge.visibility[v as usize].handles.entries,
        &handles_before,
    );
    #[cfg(debug_assertions)]
    if reference {
        let view = txn.permitted_view(viewer, projection, cores, effects, &current)?;
        txn.state.knowledge.visibility[v as usize].record_public_view(view)?;
        return Ok(None);
    }
    #[cfg(not(debug_assertions))]
    let _ = (cores, effects, reference);
    Ok(Some((current.len(), same_handles)))
}

fn publish_full(
    _txn: &mut RulesTxn,
    decider: Option<&Decider>,
    reference: bool,
) -> Result<ProjectionCache, String> {
    let previous = _txn.published.clone();
    let rules = &_txn.state.rules;
    let mut global_effects_changed = false;
    let mut effect_dirty = BTreeSet::new();
    let raw_dirty = previous
        .as_ref()
        .map(|old| rules.objects.changed_cards(&old.rules.objects));
    let mut dirty = previous.as_ref().zip(raw_dirty.as_ref()).map(|(old, raw)| {
        compute_dirty_cards(
            rules,
            old,
            raw,
            &mut effect_dirty,
            &mut global_effects_changed,
        )
    });
    let same_definitions = previous.as_ref().is_some_and(|old| {
        Arc::ptr_eq(&rules.cards, &old.rules.cards) && Arc::ptr_eq(&rules.tokens, &old.rules.tokens)
    });
    let projection = match previous.as_ref().zip(dirty.as_ref()) {
        Some((old, dirty)) if same_definitions => _txn.update_projection_index(old, dirty),
        _ => Arc::new(_txn.projection_index()),
    };
    if _txn.prospective_entry.is_none() {
        let _ = _txn
            .state
            .rules
            .static_source_cache()
            .set(Arc::from(projection.static_sources.as_slice()));
    }
    let summary = _txn.static_summary();
    let tops = visible_tops(_txn)?;
    let has_visible_tops = !tops.is_empty();
    let rules = &_txn.state.rules;
    let turn_changed = previous
        .as_ref()
        .is_none_or(|old| rules.turn.number != old.rules.turn.number);
    let mut pt_dependent_others = false;
    let clean = previous.as_ref().is_some_and(|old| {
        compute_board_clean(
            rules,
            old,
            &projection,
            &summary,
            dirty.as_ref(),
            &effect_dirty,
            same_definitions,
            global_effects_changed,
            &mut pt_dependent_others,
        )
    });
    if clean && let (Some(old), Some(dirty)) = (previous.as_ref(), dirty.as_mut()) {
        let mut extra = Vec::new();
        if !old.cache.index.attachments.is_empty() {
            for card in dirty.iter() {
                if let Some(old_obj) = old.rules.objects.get(card)
                    && let Some(attached) = old.cache.index.attachments.get(&old_obj.id)
                {
                    extra.extend(attached.iter().map(|id| id.card));
                }
            }
        }
        if !pt_dependent_others {
            extra.extend(projection.self_dynamic_sources.iter().copied());
            extra.extend(old.cache.index.self_dynamic_sources.iter().copied());
            let include_library_cdas =
                has_visible_tops || old.cache.has_visible_tops || !frame_clean(&rules.frame);
            for card in projection
                .cda_cards
                .iter()
                .chain(old.cache.index.cda_cards.iter())
            {
                if include_library_cdas
                    || projection.outside_libraries.binary_search(card).is_ok()
                    || old
                        .cache
                        .index
                        .outside_libraries
                        .binary_search(card)
                        .is_ok()
                {
                    extra.push(*card);
                }
            }
        }
        dirty.extend(extra);
    }
    let clean_except = clean.then_some(()).and(dirty.as_ref());
    let layer_epoch = previous.as_ref().map_or(0, |old| {
        if clean_except.is_some() {
            old.cache.layer_epoch
        } else {
            old.cache.layer_epoch.wrapping_add(1)
        }
    });
    let cached = reuse_object_cores(
        _txn,
        previous.as_ref(),
        &projection,
        &summary,
        dirty.as_ref(),
        clean_except,
        same_definitions,
        layer_epoch,
    );
    let cores = ObjectCores::new(cached);
    let reuse_viewer = _txn.seating().seats(|v| {
        previous
            .as_ref()
            .is_some_and(|old| old.same_viewer(v, &_txn.state))
    });
    let effects = _txn.refresh_effect_handles()?;
    let abilities: Vec<_> = _txn
        .state
        .rules
        .stack
        .iter()
        .map(|entry| entry.id)
        .collect();
    let revision = _txn.state.rules.revision;
    let live_turn_order = _txn.live_players();
    let commanders_unchanged = previous.as_ref().is_some_and(|old| {
        same_definitions && Shared::same(&_txn.state.rules.commanders, &old.rules.commanders)
    });
    let player_clean_global =
        compute_player_clean(&_txn.state.rules, previous.as_ref(), &projection, &summary);
    // CR 701.44c, 701.50b: members of an open order question that have left
    // keep the handles their cost recorded until it closes. Those name the
    // old permanents, never the cards' new objects.
    let departed: Vec<_> = _txn.departed_offers()?.into_iter().cloned().collect();
    let fast_visibility_base = !reference
        && !has_visible_tops
        && frame_clean(&_txn.state.rules.frame)
        && stack_clean(&_txn.state.rules)
        && previous.as_ref().is_some_and(|old| {
            same_definitions
                && !old.cache.has_visible_tops
                && frame_clean(&old.rules.frame)
                && stack_clean(&old.rules)
        });
    let base_visible = |viewer: PlayerId, zone: Zone| match zone {
        Zone::Hand { owner } => owner == viewer,
        Zone::Library { .. } => false,
        _ => true,
    };
    for viewer in _txn.seating().all() {
        let v = viewer.0;
        let can_incremental_handles = fast_visibility_base
            && reuse_viewer[v as usize]
            && _txn.state.knowledge.visibility[v as usize]
                .last_view
                .is_some()
            && previous.is_some()
            && raw_dirty.is_some();
        let viewer_visibility_unchanged = can_incremental_handles
            && previous
                .as_ref()
                .zip(raw_dirty.as_ref())
                .is_some_and(|(old, raw_dirty)| {
                    raw_dirty.iter().all(|card| {
                        let old_vis = old
                            .rules
                            .objects
                            .get(card)
                            .filter(|o| base_visible(viewer, o.zone))
                            .map(|o| o.id);
                        let new_vis = _txn
                            .state
                            .rules
                            .objects
                            .get(card)
                            .filter(|o| base_visible(viewer, o.zone))
                            .map(|o| o.id);
                        old_vis == new_vis
                    })
                });
        let key = decider
            .as_ref()
            .filter(|decider| decider.player == viewer)
            .map(|decider| (revision, decider.reason.code()));
        let (visible_len, same_handles) = if viewer_visibility_unchanged {
            let k_ro = &_txn.state.knowledge.visibility[v as usize];
            let need_ability_update = if abilities.is_empty() {
                !k_ro.ability_handles.is_empty()
            } else {
                k_ro.ability_handles.len() != abilities.len()
                    || abilities
                        .iter()
                        .any(|id| !k_ro.ability_handles.contains_key(id))
            };
            if need_ability_update || k_ro.decision_key() != key {
                let k = &mut *_txn.state.knowledge.visibility[v as usize];
                if need_ability_update {
                    sync_ability_handles(k, v, &abilities)?;
                }
                k.set_decision_key(v as usize, key)?;
            }
            (
                _txn.state.knowledge.visibility[v as usize]
                    .handles
                    .entries
                    .len(),
                true,
            )
        } else if can_incremental_handles
            && _txn.state.knowledge.visibility[v as usize]
                .handles
                .is_bijective()
            && let (Some(old), Some(raw_dirty)) = (previous.as_ref(), raw_dirty.as_ref())
        {
            let handles_before = _txn.state.knowledge.visibility[v as usize]
                .handles
                .entries
                .clone();
            let k = &mut *_txn.state.knowledge.visibility[v as usize];
            let need_ability_update = if abilities.is_empty() {
                !k.ability_handles.is_empty()
            } else {
                k.ability_handles.len() != abilities.len()
                    || abilities
                        .iter()
                        .any(|id| !k.ability_handles.contains_key(id))
            };
            if need_ability_update {
                sync_ability_handles(k, v, &abilities)?;
            }
            let new_objects = &_txn.state.rules.objects;
            let old_objects = &old.rules.objects;
            let mut to_insert = Vec::new();
            for card in raw_dirty {
                let old_vis = old_objects
                    .get(card)
                    .filter(|o| base_visible(viewer, o.zone))
                    .map(|o| o.id);
                let new_vis = new_objects
                    .get(card)
                    .filter(|o| base_visible(viewer, o.zone))
                    .map(|o| o.id);
                if old_vis != new_vis {
                    if let Some(old_id) = old_vis {
                        k.handles.remove_object(old_id);
                    }
                    if let Some(new_id) = new_vis {
                        to_insert.push(new_id);
                    }
                }
            }
            // `raw_dirty` is a BTreeSet<CardId>, so `to_insert` is already in
            // ascending `CardId` order matching `sync_viewer_full`.
            for id in to_insert {
                if k.handles.handle_for(id).is_none() {
                    let handle = HandleId::new(v, k.next_handle, k.namespace.as_deref());
                    k.next_handle = k
                        .next_handle
                        .checked_add(1)
                        .ok_or("visibility handle resource limit")?;
                    k.handles.insert(handle, id);
                }
            }
            if k.decision_key() != key {
                k.set_decision_key(v as usize, key)?;
            }
            let same_handles = Arc::ptr_eq(&k.handles.entries, &handles_before);
            (k.handles.entries.len(), same_handles)
        } else {
            let Some(synced) = sync_viewer_full(
                _txn,
                v,
                viewer,
                &projection,
                &cores,
                &tops,
                &abilities,
                &departed,
                &effects,
                key,
                reference,
            )?
            else {
                continue;
            };
            synced
        };
        let view = _txn.stored_view(
            viewer,
            (&projection, &cores),
            &effects,
            visible_len,
            ViewReuse {
                clean_except: clean_except.filter(|_| reuse_viewer[v as usize]),
                turn_changed,
                same_handles,
                reuse_commanders: commanders_unchanged && reuse_viewer[v as usize],
                player_clean: if reuse_viewer[v as usize] {
                    player_clean_global
                } else {
                    _txn.seating().seats(|_| false)
                },
                live_turn_order: &live_turn_order,
            },
            decider,
        )?;
        let same_as_last = _txn.state.knowledge.visibility[v as usize]
            .last_view
            .as_ref()
            .is_some_and(|previous| *previous == view);
        if !same_as_last {
            _txn.state.knowledge.visibility[v as usize].record_view(view)?;
        }
    }
    Ok(ProjectionCache {
        layer_epoch,
        index: projection,
        static_summary: summary,
        cores: cores.into_inner(),
        has_visible_tops,
    })
}
