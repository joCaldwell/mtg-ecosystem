//! Player projection, view headers, permitted views and stored-view row reuse.
use super::*;

impl RulesTxn {
    // Unindexed reference projection, kept for the frozen query oracle.
    #[cfg(feature = "testkit")]
    #[inline]
    pub(crate) fn visible_player(&self, player: PlayerId) -> Result<VisiblePlayer, String> {
        visible_player(self, player)
    }

    /// Project a seat using the viewing player's handles.
    #[inline]
    pub(in crate::engine) fn visible_player_indexed(
        &self,
        viewer: PlayerId,
        player: PlayerId,
        index: &ProjectionIndex,
    ) -> Result<VisiblePlayer, String> {
        visible_player_indexed(self, viewer, player, index)
    }

    #[inline]
    pub(crate) fn blank_view(&self, viewer: PlayerId) -> Result<PermittedView, String> {
        blank_view(self, viewer)
    }

    #[inline]
    fn view_header<O: for<'a> From<&'a HandleId<b'o'>>>(
        &self,
        viewer: PlayerId,
        decider: Option<&Decider>,
    ) -> Result<PermittedView<O>, String> {
        view_header::<O>(self, viewer, decider)
    }

    #[inline]
    pub(in crate::engine::publish) fn view_choosing<O: for<'a> From<&'a HandleId<b'o'>>>(
        &self,
        viewer: PlayerId,
        decider: Option<&Decider>,
    ) -> Option<VisibleChoosing<O>> {
        view_choosing::<O>(self, viewer, decider)
    }

    #[inline]
    pub(in crate::engine) fn order_view_objects(view: &mut PermittedView) {
        order_view_objects(view)
    }

    /// The reference projection of one viewer's view: every row projected in
    /// table order, then ordered. Debug builds publish it for the complete
    /// projection that every publication is compared with.
    #[cfg(debug_assertions)]
    #[inline]
    pub(super) fn permitted_view(
        &self,
        viewer: PlayerId,
        index: &ProjectionIndex,
        cores: &ObjectCores,
        effects: &[EffectKey],
        visible: &[&Object],
    ) -> Result<PermittedView, String> {
        permitted_view(self, viewer, index, cores, effects, visible)
    }

    /// One viewer's view, built as it is stored. Rows are projected in handle
    /// order, which is the order a view lists them in, and each row that
    /// equals the previous view's row shares its allocation. The result
    /// equals `permitted_view` converted and shared with its predecessor.
    #[inline]
    pub(super) fn stored_view(
        &self,
        viewer: PlayerId,
        arg1: (&ProjectionIndex, &ObjectCores),
        effects: &[EffectKey],
        visible_len: usize,
        reuse: ViewReuse<'_>,
        decider: Option<&Decider>,
    ) -> Result<StoredPermittedView, String> {
        stored_view(self, viewer, arg1, effects, visible_len, reuse, decider)
    }
}

#[cfg(feature = "testkit")]
fn visible_player(txn: &RulesTxn, player: PlayerId) -> Result<VisiblePlayer, String> {
    project_player(txn, player, player, None)
}

fn visible_player_indexed(
    txn: &RulesTxn,
    viewer: PlayerId,
    player: PlayerId,
    index: &ProjectionIndex,
) -> Result<VisiblePlayer, String> {
    project_player(txn, viewer, player, Some(index))
}

fn project_player<O: for<'a> From<&'a HandleId<b'o'>>>(
    txn: &RulesTxn,
    viewer: PlayerId,
    player: PlayerId,
    index: Option<&ProjectionIndex>,
) -> Result<VisiblePlayer<O>, String> {
    let p = txn
        .state
        .rules
        .players
        .get(player.0 as usize)
        .ok_or("invalid viewer")?;
    let count = |zone| {
        txn.state
            .rules
            .objects
            .values()
            .filter(|o| {
                o.zone == zone
                    && !(matches!(zone, Zone::Library { .. })
                        && txn.state.rules.tokens.contains_key(&o.id.card))
            })
            .count()
    };
    let (hand_count, library_count) = match index {
        Some(index) => (
            index.hand_counts[player.0 as usize],
            index.library_counts[player.0 as usize],
        ),
        None => (
            count(Zone::Hand { owner: player }),
            count(Zone::Library { owner: player }),
        ),
    };
    let checked_count =
        |count| u32::try_from(count).map_err(|_| "zone count resource limit".to_string());
    let sources = index.map(|index| index.static_sources.as_slice());
    let unspent = emptying::Unspent::of(txn, player, false)?;
    Ok(VisiblePlayer {
        marks: p.marks.clone(),
        temptations: p.temptations.clone(),
        dungeon: p.dungeon,
        completed: p.completed.clone(),
        counters: p.counters.clone(),
        exile: vec![],
        graveyard: txn
            .graveyard(player)
            .iter()
            .map(|&id| txn.object_handle_id(viewer, id).map(O::from))
            .collect::<Result<_, _>>()?,
        library_shuffles: txn
            .state
            .rules
            .match_state
            .as_ref()
            .and_then(|m| m.library_shuffles.get(player.0 as usize))
            .copied()
            .unwrap_or_default(),
        player,
        status: p.status,
        lost: p.last_known.as_ref().and_then(|last| last.lost),
        lost_to_oracle_id: (p.last_known.as_ref()).and_then(|last| last.lost_to_oracle_id.clone()),
        life: p.life.clone(),
        mana: (p.mana.iter())
            .map(|unit| VisibleMana {
                emptying: unspent.loses(&unit.kind),
                ..effects::display::format_mana(unit, viewer, player)
            })
            .collect(),
        hand_count: checked_count(hand_count)?,
        library_count: checked_count(library_count)?,
        cant_lose_life: txn
            .player_restrictions_with_sources(player, sources)?
            .contains(&mtg_contracts::kir::Deed::LoseLife),
        keywords: txn
            .player_keywords(player, sources)?
            .into_iter()
            .map(|keyword| keyword.name().to_owned())
            .collect(),
    })
}

fn blank_view(txn: &RulesTxn, viewer: PlayerId) -> Result<PermittedView, String> {
    let decider = txn.state.rules.frame.decider(txn)?;
    txn.view_header(viewer, decider.as_ref())
}

/// CR 101.4, 608.2d: an open APNAP choice among public objects, shown only
/// while chooser and member are live and every announced pick is a current
/// object the viewer can see; else the seat that owes a decision whose
/// existence is public, choosing for themselves. An unseen pick drops the
/// whole kernel answer, so `fate` is present only with picks. `paying` is
/// read from the frame alone, the same in both answers.
fn view_choosing<O: for<'a> From<&'a HandleId<b'o'>>>(
    txn: &RulesTxn,
    viewer: PlayerId,
    decider: Option<&Decider>,
) -> Option<VisibleChoosing<O>> {
    let rules = &txn.state.rules;
    let paying = rules.frame.pays_cost(&rules.frames);
    let kernel = || {
        let Frame::Kernel { task } = &txn.state.rules.frame else {
            return None;
        };
        let choice = task.public_choice(txn.node_at(task).ok()?.0)?;
        let (chooser, member) = (choice.chooser, choice.member);
        (txn.is_live(chooser) && txn.is_live(member)).then_some(())?;
        let picks = choice
            .picks
            .iter()
            .map(|&(p, o)| {
                let seen =
                    txn.is_live(p) && txn.current(o).is_ok_and(|ob| txn.visible_to(viewer, ob));
                seen.then_some(())?;
                Some((p, O::from(txn.object_handle_id(viewer, o).ok()?)))
            })
            .collect::<Option<Vec<_>>>()?;
        Some(VisibleChoosing {
            chooser,
            member,
            fate: choice.fate.filter(|_| !picks.is_empty()).map(Into::into),
            answers: choice.answers,
            named: choice.named,
            picks,
            paying,
        })
    };
    kernel().or_else(|| {
        let decider = decider.filter(|_| txn.state.rules.frame.announces_decider())?;
        let picks = (txn.paying().into_iter())
            .flat_map(|payment| payment.public_picks(txn))
            .filter_map(|(p, o)| Some((p, O::from(txn.object_handle_id(viewer, o).ok()?))))
            .collect();
        Some(VisibleChoosing {
            chooser: decider.player,
            member: decider.player,
            answers: vec![],
            named: vec![],
            picks,
            fate: None,
            paying,
        })
    })
}

fn view_header<O: for<'a> From<&'a HandleId<b'o'>>>(
    txn: &RulesTxn,
    viewer: PlayerId,
    decider: Option<&Decider>,
) -> Result<PermittedView<O>, String> {
    view_header_with(txn, viewer, decider, txn.live_players(), true)
}

fn view_header_with<O: for<'a> From<&'a HandleId<b'o'>>>(
    txn: &RulesTxn,
    viewer: PlayerId,
    decider: Option<&Decider>,
    live_turn_order: Vec<PlayerId>,
    include_commanders: bool,
) -> Result<PermittedView<O>, String> {
    if !txn.seating().has(viewer) {
        return Err("invalid viewer".into());
    }
    Ok(PermittedView {
        known_searched_hand: txn.known_hand_rows(viewer)?,
        known_library_positions: txn.known_library_positions(viewer)?,
        revealed_face_down: txn.state.knowledge.visibility[viewer.0 as usize]
            .revealed_face_down
            .clone(),
        choosing: txn.view_choosing(viewer, decider),
        setup: txn.visible_setup(),
        effects: vec![],
        random_outcomes: txn.random_outcomes(viewer)?,
        votes: txn.votes(viewer),
        emblems: txn
            .state
            .rules
            .emblems
            .iter()
            .filter(|e| !matches!(e.source, emblems::EmblemSource::Dungeon(_)))
            .map(|emblem| emblems::visible(txn, emblem))
            .collect::<Result<_, String>>()?,
        links: visible_links(txn, viewer)?,
        combat: txn
            .state
            .rules
            .combat
            .iter()
            .map(|a| {
                Ok(VisibleAttacker {
                    attacker: txn.object_handle_id(viewer, a.attacker).map(O::from)?,
                    defender: a.defender,
                    defender_removed: a.defender_removed
                        || a.planeswalker
                            .is_some_and(|target| !txn.is_battlefield_planeswalker(target)),
                    planeswalker: a
                        .planeswalker
                        .filter(|target| {
                            !a.defender_removed && txn.is_battlefield_planeswalker(*target)
                        })
                        .map(|target| txn.object_handle_id(viewer, target).map(O::from))
                        .transpose()?,
                    blocked: a.blocked,
                    blockers: a
                        .blockers
                        .iter()
                        .map(|b| txn.object_handle_id(viewer, *b).map(O::from))
                        .collect::<Result<_, _>>()?,
                })
            })
            .collect::<Result<_, String>>()?,
        viewer,
        active: txn.state.rules.active,
        turn_owner: txn.state.rules.turn_owner,
        turn: turns::order::visible_turn(txn)?,
        live_turn_order,
        commanders: if include_commanders {
            txn.state
                .rules
                .commanders
                .records
                .iter()
                .enumerate()
                .map(|(index, (card, history))| {
                    Ok(VisibleCommander {
                        designation: format!("v{}-c{index}", viewer.0),
                        oracle_id: txn.state.rules.cards[card].oracle_id.clone(),
                        next_tax: txn.state.rules.commanders.tax(*card, history.owner)?,
                        history: history.clone(),
                    })
                })
                .collect::<Result<_, String>>()?
        } else {
            vec![]
        },
        passed: txn.state.rules.passes.to_vec(),
        priority: matches!(txn.state.rules.frame, Frame::Priority)
            .then_some(txn.state.rules.priority),
        players: vec![],
        objects: vec![],
        stack: vec![],
    })
}

fn order_view_objects(view: &mut PermittedView) {
    // CR 406.3: this index groups exiled cards by owner without giving
    // their positions in the physical object table.
    for player in &mut view.players {
        player.exile.sort();
    }
    view.objects.sort_by(|a, b| a.handle.cmp(&b.handle));
}

#[cfg(debug_assertions)]
fn permitted_view(
    txn: &RulesTxn,
    viewer: PlayerId,
    index: &ProjectionIndex,
    cores: &ObjectCores,
    effects: &[EffectKey],
    visible: &[&Object],
) -> Result<PermittedView, String> {
    let mut view = txn.blank_view(viewer)?;
    view.effects = txn.visible_effects_from(viewer, effects)?;
    for player in txn.seating().all() {
        view.players
            .push(project_player(txn, viewer, player, Some(index))?);
    }
    for object in visible {
        let object: VisibleObject =
            txn.project_visible_object(viewer, object, Some(index), Some(cores))?;
        if object.zone == Zone::Exile {
            view.players[object.owner.0 as usize]
                .exile
                .push(object.handle.clone());
        }
        view.objects.push(object);
    }
    for index in 0..txn.state.rules.stack.len() {
        view.stack.push(txn.visible_stack(viewer, index)?);
    }
    RulesTxn::order_view_objects(&mut view);
    Ok(view)
}

/// True when `row` caches no foreign object or effect handles (any `H` other
/// than `row.handle`, or any `E`). Exhaustive over `VisibleObject` so any new
/// handle field must be classified before it can bypass CR 400.7 invalidation.
fn row_has_no_foreign_handles(row: &VisibleObject<HandleId<b'o'>, HandleId<b'e'>>) -> bool {
    let VisibleObject {
        attached_to,
        attachments,
        granted_abilities,
        handle: _,
        faces: _,
        face_down: _,
        face_down_abilities: _,
        exile_permission: _,
        phased_out: _,
        choices: _,
        entered_this_turn: _,
        mana_ability_used: _,
        limited_abilities: _,
        attached_player: _,
        keywords: _,
        protection_qualities: _,
        keyword_changes: _,
        printed_abilities_lost: _,
        basic_land_types_set: _,
        statics: _,
        gained_abilities: _,
        copy_exceptions: _,
        restrictions: _,
        activation_bans: _,
        token: _,
        mana_text: _,
        plus_one_counters: _,
        loyalty_counters: _,
        loyalty_used_this_turn: _,
        permission_used_this_turn: _,
        counters: _,
        characteristics: _,
        names: _,
        marked_damage: _,
        attack_ready: _,
        oracle_id: _,
        copied_oracle_id: _,
        merged: _,
        owner: _,
        controller: _,
        zone: _,
        marks: _,
        tapped: _,
    } = row;
    attached_to.is_none() && attachments.is_empty() && granted_abilities.is_empty()
}

pub(super) struct ViewReuse<'a> {
    pub(super) clean_except: Option<&'a BTreeSet<CardId>>,
    pub(super) turn_changed: bool,
    pub(super) same_handles: bool,
    pub(super) reuse_commanders: bool,
    pub(super) player_clean: Seats<bool>,
    pub(super) live_turn_order: &'a [PlayerId],
}

fn try_fast_stored_objects(
    txn: &RulesTxn,
    viewer: PlayerId,
    knowledge: &Knowledge,
    last: &StoredPermittedView,
    (index, cores): (&ProjectionIndex, &ObjectCores),
    dirty: &BTreeSet<CardId>,
) -> Result<Option<stored_history::StoredObjects>, String> {
    if dirty.is_empty() {
        return Ok(Some(stored_history::StoredObjects::Reused(
            last.objects.clone(),
        )));
    }
    let mut patches: Vec<(usize, stored_history::StoredObject)> = Vec::new();
    for &card in dirty {
        let Some(object) = txn.state.rules.objects.get(&card) else {
            continue;
        };
        let Some(handle) = knowledge.handles.handle_for(object.id) else {
            continue;
        };
        let Ok(pos) = last.objects.binary_search_by(|row| row.handle.cmp(handle)) else {
            return Ok(None);
        };
        let old_row = &last.objects[pos];
        let updated = project_or_reuse_stored_object(txn, viewer, object, index, cores, old_row)?;
        if !Arc::ptr_eq(&updated.0, &old_row.0) {
            if (old_row.zone == Zone::Exile) != (updated.zone == Zone::Exile)
                || (updated.zone == Zone::Exile && old_row.owner != updated.owner)
            {
                return Ok(None);
            }
            patches.push((pos, updated));
        }
    }
    if patches.is_empty() {
        Ok(Some(stored_history::StoredObjects::Reused(
            last.objects.clone(),
        )))
    } else {
        let mut objects = last.objects.rows.clone();
        let incremental_charge = last.objects.cached_charge().map(|mut total| {
            for (pos, row) in &patches {
                total = total
                    .saturating_sub(objects[*pos].charge())
                    .saturating_add(row.charge());
            }
            total
        });
        for (pos, row) in patches {
            objects[pos] = row;
        }
        Ok(Some(match incremental_charge {
            Some(charge) => stored_history::StoredObjects::FreshWithCharge(objects, charge),
            None => stored_history::StoredObjects::Fresh(objects),
        }))
    }
}

fn stored_view(
    txn: &RulesTxn,
    viewer: PlayerId,
    (index, cores): (&ProjectionIndex, &ObjectCores),
    effects: &[EffectKey],
    visible_len: usize,
    reuse: ViewReuse<'_>,
    decider: Option<&Decider>,
) -> Result<StoredPermittedView, String> {
    let knowledge = txn
        .state
        .knowledge
        .visibility
        .get(viewer.0 as usize)
        .ok_or("invalid viewer")?;
    let last_view = knowledge
        .last_view
        .as_ref()
        .filter(|last| last.viewer == viewer);
    let reuse_commanders = reuse.reuse_commanders && last_view.is_some();
    let mut header = view_header_with(
        txn,
        viewer,
        decider,
        reuse.live_turn_order.to_vec(),
        !reuse_commanders,
    )?;
    let commanders = if let Some(last) = last_view.filter(|_| reuse_commanders) {
        stored_history::StoredCommanders::Reused(last.commanders.clone())
    } else {
        stored_history::StoredCommanders::Fresh(std::mem::take(&mut header.commanders))
    };
    let effects = txn.visible_effects_from(viewer, effects)?;
    let fast_objects = if let Some(dirty) = reuse.clean_except
        && !reuse.turn_changed
        && reuse.same_handles
        && let Some(last) = last_view
        && last.objects.len() == visible_len
        && last.objects.len() == knowledge.handles.entries.len()
        && last.players.len() == txn.seating().len()
        && dirty.len() * 2 <= last.objects.len().max(1)
    {
        try_fast_stored_objects(txn, viewer, knowledge, last, (index, cores), dirty)?
    } else {
        None
    };
    let (players, objects) = if let Some(objects) = fast_objects {
        let last = last_view.expect("fast_objects requires last_view");
        let players = if reuse.player_clean.iter().all(|&clean| clean) {
            stored_history::StoredPlayers::Reused(last.players.clone())
        } else {
            let mut stored = Vec::with_capacity(txn.seating().len());
            let mut all_reused = true;
            for seat in 0..txn.seating().len() {
                let old_row = &last.players[seat];
                if reuse.player_clean[seat] {
                    stored.push(old_row.clone());
                } else {
                    let mut projected =
                        project_player(txn, viewer, PlayerId(seat as u8), Some(index))?;
                    projected.exile = old_row.exile.clone();
                    if old_row.0.value == projected {
                        stored.push(old_row.clone());
                    } else {
                        all_reused = false;
                        stored.push(stored_history::StoredPlayer::new(projected));
                    }
                }
            }
            if all_reused {
                stored_history::StoredPlayers::Reused(last.players.clone())
            } else if let Some(mut total) = last.players.cached_charge() {
                for (old_row, new_row) in last.players.iter().zip(&stored) {
                    if !Arc::ptr_eq(&old_row.0, &new_row.0) {
                        total = total
                            .saturating_sub(old_row.charge())
                            .saturating_add(new_row.charge());
                    }
                }
                stored_history::StoredPlayers::FreshWithCharge(stored, total)
            } else {
                stored_history::StoredPlayers::Fresh(stored)
            }
        };
        (players, objects)
    } else {
        let mut raw_players = Vec::with_capacity(txn.seating().len());
        for player in txn.seating().all() {
            raw_players.push(project_player(txn, viewer, player, Some(index))?);
        }
        // The handle map is ordered by handle and names every visible
        // object, so walking it yields the rows already in view order.
        let mut objects = Vec::with_capacity(visible_len);
        let mut previous = last_view
            .into_iter()
            .flat_map(|view| view.objects.iter())
            .peekable();
        let turn_number = txn.state.rules.turn.number;
        for (handle, id) in knowledge.handles.entries.iter() {
            let Some(object) = txn
                .state
                .rules
                .objects
                .get(&id.card)
                .filter(|object| object.id == *id)
            else {
                continue;
            };
            while previous.peek().is_some_and(|row| row.handle < *handle) {
                previous.next();
            }
            let old = previous.next_if(|row| row.handle == *handle);
            let row = match old {
                Some(row)
                    if reuse
                        .clean_except
                        .is_some_and(|dirty| !dirty.contains(&id.card))
                        && (!reuse.turn_changed
                            || (!row.entered_this_turn
                                && !row.loyalty_used_this_turn
                                && object.battlefield_entry_turn != Some(turn_number)
                                && object.loyalty_used_turn != Some(turn_number)))
                        && row_has_no_foreign_handles(row)
                        && object.attached_to.is_none()
                        && !index.attachments.contains_key(id)
                        && object.exiled_face_down.is_none()
                        && object.face_down.is_none() =>
                {
                    row.clone()
                }
                Some(row) => {
                    project_or_reuse_stored_object(txn, viewer, object, index, cores, row)?
                }
                None => {
                    let projected: VisibleObject<HandleId<b'o'>, HandleId<b'e'>> =
                        txn.project_visible_object(viewer, object, Some(index), Some(cores))?;
                    stored_history::StoredObject::new(projected)
                }
            };
            if row.zone == Zone::Exile {
                raw_players
                    .get_mut(row.owner.0 as usize)
                    .ok_or("invalid exile owner")?
                    .exile
                    .push(handle.clone());
            }
            objects.push(row);
        }
        if objects.len() != visible_len {
            return Err("object is not visible to this viewer".into());
        }
        let players = match last_view {
            Some(last)
                if last.players.len() == raw_players.len()
                    && last
                        .players
                        .iter()
                        .zip(&raw_players)
                        .all(|(old, new)| old.0.value == *new) =>
            {
                stored_history::StoredPlayers::Reused(last.players.clone())
            }
            Some(last) => {
                let mut stored = Vec::with_capacity(raw_players.len());
                for (seat, player) in raw_players.into_iter().enumerate() {
                    match last.players.get(seat) {
                        Some(old) if old.0.value == player => stored.push(old.clone()),
                        _ => stored.push(stored_history::StoredPlayer::new(player)),
                    }
                }
                stored_history::StoredPlayers::Fresh(stored)
            }
            None => stored_history::StoredPlayers::Fresh(
                raw_players
                    .into_iter()
                    .map(stored_history::StoredPlayer::new)
                    .collect(),
            ),
        };
        (players, stored_history::StoredObjects::Fresh(objects))
    };
    let mut stack = Vec::with_capacity(txn.state.rules.stack.len());
    for index in 0..txn.state.rules.stack.len() {
        stack.push(txn.project_stack_entry(viewer, index)?);
    }
    Ok(StoredPermittedView::from_rows(
        header, effects, commanders, players, objects, stack, last_view,
    ))
}

/// CR 406.3, 708.5. A look never changes the public association or its text.
fn visible_links<O: for<'a> From<&'a HandleId<b'o'>>>(
    txn: &RulesTxn,
    viewer: PlayerId,
) -> Result<Vec<mtg_view::VisibleLink<O>>, String> {
    use crate::engine::linked_returns::LinkRow;
    use mtg_contracts::kir::{Atom, LinkKind};
    use mtg_view::{LinkLine, VisibleAbilityLine, VisibleLink, VisibleLinkKind as Kind};
    let mut links = Vec::new();
    for link in &txn.state.rules.linked_exile {
        let (kind, from, to) = match link {
            LinkRow::On {
                kind, card, host, ..
            } => (
                match kind {
                    LinkKind::Encoded => Kind::Encoded,
                    LinkKind::Haunting => Kind::Haunting,
                    LinkKind::Paired => continue,
                },
                txn.linked_object(*card, Zone::Exile),
                txn.linked_permanent(*host),
            ),
            LinkRow::Player { .. } => continue,
            LinkRow::Pair { a, b, .. } => (
                Kind::Paired,
                txn.linked_permanent(*a),
                txn.linked_permanent(*b),
            ),
            LinkRow::Exile {
                card,
                until_leaves,
                group,
                ..
            } => (
                if *until_leaves {
                    Kind::ExiledUntilItLeaves
                } else {
                    Kind::ExiledWith
                },
                txn.linked_object(*card, Zone::Exile),
                txn.linked_permanent(group.source),
            ),
        };
        let (Some(a), Some(b)) = (from, to) else {
            continue;
        };
        if !txn.visible_to(viewer, a) || !txn.visible_to(viewer, b) {
            continue;
        }
        let (Ok(mut from), Ok(mut to)) = (
            txn.object_handle_id(viewer, a.id),
            txn.object_handle_id(viewer, b.id),
        ) else {
            continue;
        };
        let mut lines = BTreeMap::new();
        if kind==Kind::Encoded && a.exiled_face_down.is_none() && b.face_down.is_none() && b.present_on_battlefield()
            && txn.granted_abilities(b.id,None)?.iter().any(|(key,_)|matches!(key,ability_layers::GrantKey::Static{grantor,..} if *grantor==a.id)){
            lines.insert((from,0),VisibleAbilityLine(mtg_contracts::kir::ENCODED_TRIGGER.into()));
        }
        if kind == Kind::Paired {
            if a.face_down.is_none() && b.face_down.is_none() {
                for held in txn.held_statics(None)? {
                    let Some(id) = held.maker.id() else { continue };
                    if id != a.id && id != b.id {
                        continue;
                    }
                    let Some(scope) = held.lasting().and_then(|e| e.hold.scope.filter()) else {
                        continue;
                    };
                    if !scope.0.iter().any(|atom| {
                        matches!(
                            atom,
                            Atom::Related {
                                kind: LinkKind::Paired,
                                ..
                            }
                        )
                    }) {
                        continue;
                    }
                    let origin = txn.static_origin(held.key)?;
                    let Some(index) = origin.at.index() else {
                        continue;
                    };
                    let Some(labels) = txn.face_definition(origin.key)?.source_labels.as_ref()
                    else {
                        continue;
                    };
                    if let Some(&block) = labels.statics.get(index as usize)
                        && let Some(text) = labels.blocks.get(block as usize)
                    {
                        let by = if id == a.id {
                            from
                        } else if id == b.id {
                            to
                        } else {
                            continue;
                        };
                        lines.insert((by, block), VisibleAbilityLine(text.clone()));
                    }
                }
            }
            if from > to {
                std::mem::swap(&mut from, &mut to);
            }
        }
        links.push((kind, from, to, lines));
    }
    links.sort_by_key(|(kind, from, to, _)| (*kind, *from, *to));
    Ok(links
        .into_iter()
        .map(|(kind, from, to, lines)| VisibleLink {
            kind,
            from: O::from(from),
            to: O::from(to),
            gives: lines
                .into_iter()
                .map(|((by, _), text)| LinkLine {
                    by: O::from(by),
                    text,
                })
                .collect(),
        })
        .collect())
}
