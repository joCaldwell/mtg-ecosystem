//! Incremental in-place synchronization from a stored view into a live `PermittedView`.

use std::sync::Arc;

use mtg_view::{
    EffectHandle, ObjectHandle, PermittedView, VisibleChoosing, VisibleObject, VisiblePlayer,
};

use super::{
    rows::StoredObject,
    view::{StoredPermittedView, StoredViewBody, StoredViewData},
};
use crate::engine::publish::{HandleId, StoredObjectHandle};

fn sync_visible_player_in_place(
    old: &VisiblePlayer<StoredObjectHandle>,
    new: &VisiblePlayer<StoredObjectHandle>,
    target: &mut VisiblePlayer,
) {
    let VisiblePlayer {
        temptations,
        dungeon,
        completed,
        marks,
        exile,
        graveyard,
        library_shuffles,
        counters,
        player,
        status,
        lost,
        lost_to_oracle_id,
        life,
        mana,
        hand_count,
        library_count,
        cant_lose_life,
        keywords,
    } = new;
    if old.marks != *marks {
        target.marks.clone_from(marks);
    }
    target.library_shuffles = *library_shuffles;
    target.player = *player;
    target.status = *status;
    target.lost = *lost;
    target.hand_count = *hand_count;
    target.library_count = *library_count;
    target.cant_lose_life = *cant_lose_life;
    if old.lost_to_oracle_id != *lost_to_oracle_id {
        target.lost_to_oracle_id.clone_from(lost_to_oracle_id);
    }
    target.dungeon = *dungeon;
    if old.completed != *completed {
        target.completed.clone_from(completed);
    }
    if old.temptations != *temptations {
        target.temptations.clone_from(temptations);
    }
    if old.counters != *counters {
        target.counters.clone_from(counters);
    }
    if old.life != *life {
        target.life.clone_from(life);
    }
    if old.exile != *exile {
        target.exile.clear();
        target.exile.extend(exile.iter().map(ObjectHandle::from));
    }
    if old.graveyard != *graveyard {
        target.graveyard.clear();
        target
            .graveyard
            .extend(graveyard.iter().map(ObjectHandle::from));
    }
    if old.mana != *mana {
        target.mana.clone_from(mana);
    }
    if old.keywords != *keywords {
        target.keywords.clone_from(keywords);
    }
}

fn sync_visible_object_in_place(
    old: &VisibleObject<HandleId<b'o'>, HandleId<b'e'>>,
    new: &VisibleObject<HandleId<b'o'>, HandleId<b'e'>>,
    target: &mut VisibleObject,
) {
    let VisibleObject {
        faces,
        merged,
        face_down,
        exiled_by,
        exiled_until_it_leaves,
        exile_permission,
        phased_out,
        choices,
        entered_this_turn,
        mana_ability_used,
        limited_abilities,
        attached_to,
        attached_player,
        attachments,
        keywords,
        face_down_abilities,
        protection_qualities,
        keyword_changes,
        printed_abilities_lost,
        basic_land_types_set,
        granted_abilities,
        statics,
        gained_abilities,
        copy_exceptions,
        restrictions,
        activation_bans,
        token,
        mana_text,
        plus_one_counters,
        loyalty_counters,
        loyalty_used_this_turn,
        permission_used_this_turn,
        counters,
        characteristics,
        names,
        marked_damage,
        attack_ready,
        handle: _,
        oracle_id,
        copied_oracle_id,
        owner,
        controller,
        zone,
        marks,
        tapped,
    } = new;
    target.face_down = *face_down;
    target.exiled_until_it_leaves = *exiled_until_it_leaves;
    target.exile_permission = *exile_permission;
    target.phased_out = *phased_out;
    target.printed_abilities_lost = *printed_abilities_lost;
    target.basic_land_types_set = *basic_land_types_set;
    target.entered_this_turn = *entered_this_turn;
    target.mana_ability_used = *mana_ability_used;
    target.mana_text = *mana_text;
    target.attached_player = *attached_player;
    target.loyalty_used_this_turn = *loyalty_used_this_turn;
    target.permission_used_this_turn = *permission_used_this_turn;
    target.attack_ready = *attack_ready;
    target.owner = *owner;
    target.controller = *controller;
    target.zone = *zone;
    target.tapped = *tapped;
    if old.plus_one_counters != *plus_one_counters {
        target.plus_one_counters.clone_from(plus_one_counters);
    }
    if old.loyalty_counters != *loyalty_counters {
        target.loyalty_counters.clone_from(loyalty_counters);
    }
    if old.marked_damage != *marked_damage {
        target.marked_damage.clone_from(marked_damage);
    }
    if old.faces != *faces {
        target.faces.clone_from(faces);
    }
    if old.merged != *merged {
        target.merged.clone_from(merged);
    }
    if old.exiled_by != *exiled_by {
        target.exiled_by = exiled_by.as_ref().map(ObjectHandle::from);
    }
    if old.choices != *choices {
        target.choices.clone_from(choices);
    }
    if old.attached_to != *attached_to {
        target.attached_to = attached_to.as_ref().map(ObjectHandle::from);
    }
    if old.attachments != *attachments {
        target.attachments.clear();
        target
            .attachments
            .extend(attachments.iter().map(ObjectHandle::from));
    }
    if old.keywords != *keywords {
        target.keywords.clone_from(keywords);
    }
    if old.face_down_abilities != *face_down_abilities {
        target.face_down_abilities.clone_from(face_down_abilities);
    }
    if old.protection_qualities != *protection_qualities {
        target.protection_qualities.clone_from(protection_qualities);
    }
    if old.keyword_changes != *keyword_changes {
        target.keyword_changes.clone_from(keyword_changes);
    }
    if old.granted_abilities != *granted_abilities {
        target.granted_abilities = granted_abilities
            .iter()
            .map(|g| g.map_handles_ref(|h| ObjectHandle::from(h), |h| EffectHandle::from(h)))
            .collect();
    }
    if old.statics != *statics {
        target.statics.clone_from(statics);
    }
    if old.limited_abilities != *limited_abilities {
        target.limited_abilities.clone_from(limited_abilities);
    }
    if old.gained_abilities != *gained_abilities {
        target.gained_abilities.clone_from(gained_abilities);
    }
    if old.copy_exceptions != *copy_exceptions {
        target.copy_exceptions.clone_from(copy_exceptions);
    }
    if old.restrictions != *restrictions {
        target.restrictions.clone_from(restrictions);
    }
    if old.activation_bans != *activation_bans {
        target.activation_bans.clone_from(activation_bans);
    }
    if old.token != *token {
        target.token.clone_from(token);
    }
    if old.counters != *counters {
        target.counters.clone_from(counters);
    }
    if old.characteristics != *characteristics {
        target.characteristics.clone_from(characteristics);
    }
    if old.names != *names {
        target.names.clone_from(names);
    }
    if old.oracle_id != *oracle_id {
        target.oracle_id.clone_from(oracle_id);
    }
    if old.copied_oracle_id != *copied_oracle_id {
        target.copied_oracle_id.clone_from(copied_oracle_id);
    }
    if old.marks != *marks {
        target.marks.clone_from(marks);
    }
}

fn sync_visible_objects(
    old: &[StoredObject],
    new: &[StoredObject],
    target: &mut Vec<VisibleObject>,
) {
    if target.len() != old.len() {
        target.clear();
        target.extend(new.iter().map(|r| {
            r.0.value
                .map_handles_ref(|h| ObjectHandle::from(h), |h| EffectHandle::from(h))
        }));
        return;
    }
    let common = old.len().min(new.len());
    let mut prefix = 0;
    while prefix < common && Arc::ptr_eq(&old[prefix].0, &new[prefix].0) {
        prefix += 1;
    }
    if prefix == old.len() {
        if new.len() > old.len() {
            target.reserve(new.len() - old.len());
            for row in &new[old.len()..] {
                target.push(
                    row.0
                        .value
                        .map_handles_ref(|h| ObjectHandle::from(h), |h| EffectHandle::from(h)),
                );
            }
        }
        return;
    }
    if new.len() >= old.len()
        && old[prefix..]
            .iter()
            .zip(&new[prefix..old.len()])
            .all(|(a, b)| a.handle == b.handle)
    {
        for i in prefix..old.len() {
            if !Arc::ptr_eq(&old[i].0, &new[i].0) {
                sync_visible_object_in_place(&old[i].0.value, &new[i].0.value, &mut target[i]);
            }
        }
        if new.len() > old.len() {
            target.reserve(new.len() - old.len());
            for row in &new[old.len()..] {
                target.push(
                    row.0
                        .value
                        .map_handles_ref(|h| ObjectHandle::from(h), |h| EffectHandle::from(h)),
                );
            }
        }
        return;
    }
    // Leave `target[0..prefix]` untouched in place and merge only the tail.
    let old_tail: Vec<_> = target.drain(prefix..).collect();
    let mut old_iter = old[prefix..].iter().zip(old_tail).peekable();
    if new.len() > target.capacity() {
        target.reserve(new.len() - target.len());
    }
    for new_row in &new[prefix..] {
        while old_iter
            .peek()
            .is_some_and(|(old_row, _)| old_row.handle < new_row.handle)
        {
            old_iter.next();
        }
        if let Some((old_row, mut old_vis)) =
            old_iter.next_if(|(old_row, _)| old_row.handle == new_row.handle)
        {
            if !Arc::ptr_eq(&old_row.0, &new_row.0) {
                sync_visible_object_in_place(&old_row.0.value, &new_row.0.value, &mut old_vis);
            }
            target.push(old_vis);
        } else {
            target.push(
                new_row
                    .0
                    .value
                    .map_handles_ref(|h| ObjectHandle::from(h), |h| EffectHandle::from(h)),
            );
        }
    }
}

impl StoredPermittedView {
    /// Incrementally updates `target` (which must match `previous.to_public()`)
    /// to equal `self.to_public()`, reusing unchanged rows by `Arc::ptr_eq`.
    pub(in crate::engine) fn sync_public_view(&self, previous: &Self, target: &mut PermittedView) {
        if Arc::ptr_eq(&self.data, &previous.data) {
            return;
        }
        let StoredViewData {
            choosing,
            turn,
            priority,
            passed,
            body,
            metadata_len: _,
            standalone_charge: _,
        } = self.data.as_ref();
        let old = previous.data.as_ref();
        if *choosing != old.choosing {
            target.choosing = choosing.as_ref().map(VisibleChoosing::convert);
        }
        if *turn != old.turn {
            target.turn = (**turn).clone();
        }
        target.priority = *priority;
        if *passed != old.passed {
            target.passed.clear();
            target.passed.extend_from_slice(passed);
        }
        if !Arc::ptr_eq(body, &old.body) {
            let StoredViewBody {
                known_searched_hand,
                known_library_positions,
                revealed_face_down,
                setup,
                effects,
                random_outcomes,
                votes,
                emblems,
                combat,
                viewer,
                active,
                turn_owner,
                live_turn_order,
                commanders,
                players,
                objects,
                stack,
            } = body.as_ref();
            let ob = old.body.as_ref();
            if *known_searched_hand != ob.known_searched_hand {
                target.known_searched_hand.clone_from(known_searched_hand);
            }
            if *known_library_positions != ob.known_library_positions {
                target
                    .known_library_positions
                    .clone_from(known_library_positions);
            }
            if *revealed_face_down != ob.revealed_face_down {
                target.revealed_face_down.clone_from(revealed_face_down);
            }
            if *random_outcomes != ob.random_outcomes {
                target.random_outcomes.clone_from(random_outcomes);
            }
            if *votes != ob.votes {
                target.votes.clone_from(votes);
            }
            if *emblems != ob.emblems {
                target.emblems.clone_from(emblems);
            }
            if *setup != ob.setup {
                target.setup.clone_from(setup);
            }
            if *effects != ob.effects {
                target.effects = effects
                    .iter()
                    .cloned()
                    .map(|e| e.map_handle(|h| EffectHandle::from(&h)))
                    .collect();
            }
            if *combat != ob.combat {
                target.combat = combat.iter().cloned().map(|a| a.convert()).collect();
            }
            target.viewer = *viewer;
            target.active = *active;
            target.turn_owner = *turn_owner;
            if *live_turn_order != ob.live_turn_order {
                target.live_turn_order.clone_from(live_turn_order);
            }
            if !Arc::ptr_eq(commanders, &ob.commanders) {
                target.commanders.clone_from(&commanders.rows);
            }
            if !Arc::ptr_eq(players, &ob.players) {
                if players.len() == ob.players.len() && target.players.len() == players.len() {
                    for i in 0..players.len() {
                        if !Arc::ptr_eq(&players[i].0, &ob.players[i].0) {
                            sync_visible_player_in_place(
                                &ob.players[i].0.value,
                                &players[i].0.value,
                                &mut target.players[i],
                            );
                        }
                    }
                } else {
                    let mut old_players = std::mem::take(&mut target.players).into_iter();
                    let mut next_players = Vec::with_capacity(players.len());
                    for (i, new_row) in players.iter().enumerate() {
                        let reused = old_players.next().filter(|_| {
                            ob.players
                                .get(i)
                                .is_some_and(|old_row| Arc::ptr_eq(&old_row.0, &new_row.0))
                        });
                        next_players.push(reused.unwrap_or_else(|| new_row.0.value.convert_ref()));
                    }
                    target.players = next_players;
                }
            }
            if !Arc::ptr_eq(objects, &ob.objects) {
                sync_visible_objects(&ob.objects, objects, &mut target.objects);
            }
            let same_stack = stack.len == ob.stack.len
                && match (&stack.tail, &ob.stack.tail) {
                    (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                    (None, None) => true,
                    _ => false,
                };
            if !same_stack {
                target.stack = stack.to_public();
            }
        }
        #[cfg(debug_assertions)]
        debug_assert_eq!(*target, self.to_public());
    }
}
