//! Per-viewer object projection, reuse checks and battlefield arrival ordering.
use super::*;

impl RulesTxn {
    // Unindexed reference projection, kept for the frozen query oracle.
    #[cfg(feature = "testkit")]
    #[inline]
    pub(crate) fn visible_object(
        &self,
        viewer: PlayerId,
        object: &Object,
    ) -> Result<Option<VisibleObject>, String> {
        visible_object(self, viewer, object)
    }

    /// `visible_object`, with an index of this unchanged state.
    #[inline]
    pub(in crate::engine) fn visible_object_indexed(
        &self,
        viewer: PlayerId,
        object: &Object,
        index: &ProjectionIndex,
    ) -> Result<Option<VisibleObject>, String> {
        visible_object_indexed(self, viewer, object, index)
    }

    #[inline]
    pub(super) fn project_visible_object<H, E>(
        &self,
        viewer: PlayerId,
        object: &Object,
        index: Option<&ProjectionIndex>,
        cores: Option<&ObjectCores>,
    ) -> Result<VisibleObject<H, E>, String>
    where
        H: Clone + Ord + for<'a> From<&'a HandleId<b'o'>>,
        E: for<'a> From<&'a HandleId<b'e'>>,
    {
        project_visible_object_with_handles(self, viewer, object, index, cores)
    }
}

#[cfg(feature = "testkit")]
fn visible_object(
    txn: &RulesTxn,
    viewer: PlayerId,
    object: &Object,
) -> Result<Option<VisibleObject>, String> {
    if !txn.visible_to(viewer, object) {
        return Ok(None);
    }
    txn.project_visible_object(viewer, object, None, None)
        .map(Some)
}

fn visible_object_indexed(
    txn: &RulesTxn,
    viewer: PlayerId,
    object: &Object,
    index: &ProjectionIndex,
) -> Result<Option<VisibleObject>, String> {
    if !txn.visible_to(viewer, object) {
        return Ok(None);
    }
    txn.project_visible_object(viewer, object, Some(index), None)
        .map(Some)
}

#[derive(Clone, Eq, PartialEq, Ord, PartialOrd, Serialize)]
enum ArrivalHandle {
    Own,
    Known(HandleId<b'o'>),
    Peer(usize),
}

/// CR 400.2, 400.7: new public incarnations from one hidden wave.
/// Compute each seat's order using the same object projection the seat
/// receives. Refine peer references by their row classes before issuing
/// any of the handles the order is meant to choose.
pub(in crate::engine) fn reserve_battlefield_arrivals(
    txn: &mut RulesTxn,
    arrivals: &[ObjectId],
) -> Result<(), String> {
    let index = txn.projection_index();
    let cores = ObjectCores::default();
    for viewer in txn.seating().all() {
        let mut peers = arrivals
            .iter()
            .copied()
            .filter(|id| txn.object_handle_id(viewer, *id).is_err())
            .map(|id| (id, 0))
            .collect::<BTreeMap<_, _>>();
        while !peers.is_empty() {
            let mut ranked = peers
                .iter()
                .map(|(&id, &rank)| {
                    let handle = |linked| {
                        if linked == id {
                            Ok(ArrivalHandle::Own)
                        } else if let Some(&rank) = peers.get(&linked) {
                            Ok(ArrivalHandle::Peer(rank))
                        } else {
                            txn.object_handle_id(viewer, linked)
                                .cloned()
                                .map(ArrivalHandle::Known)
                        }
                    };
                    let row = project_visible_object(
                        txn,
                        viewer,
                        txn.current(id)?,
                        Some(&index),
                        Some(&cores),
                        (handle, |key: GrantEffect| {
                            txn.effect_handle_id(viewer, &key.into()).cloned()
                        }),
                    )?;
                    let key = mtg_contracts::compact_json_vec(&row)?;
                    Ok(((rank, key), id))
                })
                .collect::<Result<Vec<_>, String>>()?;
            ranked.sort_by(|(a, _), (b, _)| a.cmp(b));
            let mut rank = 0;
            for index in 0..ranked.len() {
                if index > 0 && ranked[index - 1].0 != ranked[index].0 {
                    rank += 1;
                }
                peers.insert(ranked[index].1, rank);
            }
            // Refinement can only split classes. Stable classes leave only
            // equal rows and equal public peer descriptions in this wave.
            if rank == ranked.last().expect("nonempty wave").0.0 {
                for (_, id) in ranked {
                    txn.reserve_object_handle(viewer, id)?;
                }
                break;
            }
        }
    }
    Ok(())
}

fn project_visible_object_with_handles<H, E>(
    txn: &RulesTxn,
    viewer: PlayerId,
    object: &Object,
    index: Option<&ProjectionIndex>,
    cores: Option<&ObjectCores>,
) -> Result<VisibleObject<H, E>, String>
where
    H: Clone + Ord + for<'a> From<&'a HandleId<b'o'>>,
    E: for<'a> From<&'a HandleId<b'e'>>,
{
    project_visible_object(
        txn,
        viewer,
        object,
        index,
        cores,
        (
            |id| txn.object_handle_id(viewer, id).map(H::from),
            |key: GrantEffect| txn.effect_handle_id(viewer, &key.into()).map(E::from),
        ),
    )
}

/// Checks whether an existing `StoredObject` (already matching `handle`) equals
/// the current projection of `object` without allocating a new `VisibleObject`.
/// Falls back to constructing a fresh `StoredObject` only when any field differs.
pub(super) fn project_or_reuse_stored_object(
    txn: &RulesTxn,
    viewer: PlayerId,
    object: &Object,
    index: &ProjectionIndex,
    cores: &ObjectCores,
    old: &stored_history::StoredObject,
) -> Result<stored_history::StoredObject, String> {
    if object.exiled_face_down.is_some() {
        let projected: VisibleObject<HandleId<b'o'>, HandleId<b'e'>> =
            txn.project_visible_object(viewer, object, Some(index), Some(cores))?;
        return Ok(if **old == projected {
            old.clone()
        } else {
            stored_history::StoredObject::new(projected)
        });
    }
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
    } = &old.0.value;
    let turn_number = txn.state.rules.turn.number;
    let object_fields_match = *controller == object.controller
        && *zone == object.zone
        && *tapped == object.tapped
        && *attack_ready == object.attack_ready
        && *face_down == object.face_down.is_some()
        && *phased_out == object.phased_out.is_some()
        && *entered_this_turn == (object.battlefield_entry_turn == Some(turn_number))
        && *loyalty_used_this_turn == (object.loyalty_used_turn == Some(turn_number))
        && *permission_used_this_turn == cast_uses::used_up(txn, object)
        && *marked_damage == object.marked_damage
        && *plus_one_counters == object.plus_one_counters
        && *loyalty_counters == object.loyalty_counters
        && *choices == txn.kept(object).visible(viewer)
        && *attached_player == object.attached_to.and_then(AttachmentHost::player)
        && *exile_permission == visible_exile_permission(object)
        && counters.len() == object.counters.len()
        && counters
            .iter()
            .zip(&object.counters)
            .all(|(a, b)| a.kind == b.kind.name() && a.count == b.count);
    if !object_fields_match {
        let projected: VisibleObject<HandleId<b'o'>, HandleId<b'e'>> =
            txn.project_visible_object(viewer, object, Some(index), Some(cores))?;
        return Ok(stored_history::StoredObject::new(projected));
    }
    let physical = txn
        .state
        .rules
        .cards
        .get(&object.id.card)
        .ok_or("missing object definition")?;
    let shown = object_core::shown_oracle_id(txn, object)?;
    let core = cached_object_core(txn, object, Some(index), Some(cores))?;
    let identified = txn.object_identity_visible(viewer, object);
    let expected_oracle_id = if identified { shown } else { "" };
    let fast_fields_match = *owner == physical.owner
        && *oracle_id == expected_oracle_id
        && *merged == object_core::visible_components(txn, viewer, object)?
        && *mana_ability_used == core.mana_ability_used
        && *limited_abilities == core.limited_abilities
        && !core
            .granted
            .iter()
            .any(|(_, grant)| grant.limited.is_some())
        && *keywords == core.keywords
        && *face_down_abilities == core.face_down_abilities
        && *protection_qualities == core.protection_qualities
        && *keyword_changes == core.keyword_changes
        && *printed_abilities_lost == core.printed_abilities_lost
        && *basic_land_types_set == core.basic_land_types_set
        && *statics == static_rows::visible(txn, viewer, object, &core.statics)
        && *restrictions == core.restrictions
        && *activation_bans == core.activation_bans
        && *token == object_core::shown_token(object, core.token.clone(), identified)
        && *mana_text == core.mana_text
        && *marks == core.marks
        && characteristics.as_ref() == Some(&core.characteristics)
        && (if identified {
            *faces == core.faces
                && names.as_deref() == Some(core.names.as_slice())
                && *copied_oracle_id == core.copied_oracle_id
                && *gained_abilities == core.gained
                && *copy_exceptions == core.copy_exceptions
        } else {
            faces.is_none()
                && names.as_deref() == Some(&[][..])
                && copied_oracle_id.is_none()
                && gained_abilities.is_empty()
                && copy_exceptions.is_none()
        });
    if fast_fields_match {
        let attached_to_matches = match object
            .attached_to
            .and_then(AttachmentHost::object)
            .filter(|t| txn.current(*t).is_ok())
        {
            None => attached_to.is_none(),
            Some(host_id) => attached_to.as_ref() == Some(txn.object_handle_id(viewer, host_id)?),
        };
        let attachments_match = match index.attachments.get(&object.id) {
            None => attachments.is_empty(),
            Some(ids) if ids.len() != attachments.len() => false,
            Some(ids) => {
                let mut handles = Vec::with_capacity(ids.len());
                for &id in ids {
                    handles.push(txn.object_handle_id(viewer, id)?.clone());
                }
                handles.sort_unstable();
                *attachments == handles
            }
        };
        let exiled_by_matches =
            if object.zone == Zone::Exile && object.face_down.is_none() && identified {
                match txn.exile_link_source(object.id) {
                    None => exiled_by.is_none() && !exiled_until_it_leaves,
                    Some((src, until)) => {
                        exiled_by.as_ref() == Some(txn.object_handle_id(viewer, src)?)
                            && *exiled_until_it_leaves == until
                    }
                }
            } else {
                exiled_by.is_none() && !exiled_until_it_leaves
            };
        let granted_match = if core.granted.is_empty() {
            granted_abilities.is_empty()
        } else {
            granted_abilities.len() == core.granted.len() && {
                let handle = |id| txn.object_handle_id(viewer, id).cloned();
                let effect_handle =
                    |key: GrantEffect| txn.effect_handle_id(viewer, &key.into()).cloned();
                let mut offered = core
                    .granted
                    .iter()
                    .map(|(grant, meta)| {
                        let id = grant.try_map_handles(handle, effect_handle)?;
                        Ok((*grant, id, meta))
                    })
                    .collect::<Result<Vec<_>, String>>()?;
                ability_layers::order_grant_offers(txn, &mut offered, |(grant, id, _)| {
                    Some((*grant, id.grantor().cloned()))
                });
                granted_abilities
                    .iter()
                    .zip(offered)
                    .all(|(existing, (_, id, meta))| {
                        let mtg_view::VisibleGrantedAbility {
                            id: existing_id,
                            kind,
                            text,
                            grantor_oracle_id,
                            grantor_face,
                            mana_reads_pt,
                            mana_tap_trigger,
                        } = existing;
                        *existing_id == id
                            && *kind == meta.kind
                            && *text == meta.text
                            && *grantor_oracle_id == meta.grantor_oracle_id
                            && *grantor_face == meta.grantor_face
                            && *mana_reads_pt == meta.mana_reads_pt
                            && *mana_tap_trigger == meta.mana_tap_trigger
                    })
            }
        };
        if attached_to_matches && attachments_match && exiled_by_matches && granted_match {
            return Ok(old.clone());
        }
    }
    let projected: VisibleObject<HandleId<b'o'>, HandleId<b'e'>> =
        txn.project_visible_object(viewer, object, Some(index), Some(cores))?;
    Ok(if **old == projected {
        old.clone()
    } else {
        stored_history::StoredObject::new(projected)
    })
}

fn project_exiled_face_down<H, E>(
    txn: &RulesTxn,
    viewer: PlayerId,
    object: &Object,
    physical: &Card,
    handle: &impl Fn(ObjectId) -> Result<H, String>,
) -> Result<VisibleObject<H, E>, String> {
    let identified = txn.object_identity_visible(viewer, object);
    // CR 607.2a, 610.3, 406.3: the permanent it is linked to is public.
    let link = txn.exile_link_source(object.id);
    Ok(VisibleObject {
        choices: vec![],
        entered_this_turn: false,
        faces: if identified {
            txn.visible_faces(object)?
        } else {
            None
        },
        face_down: true,
        exile_permission: visible_exile_permission(object),
        exiled_by: link.map(|(source, _)| handle(source)).transpose()?,
        exiled_until_it_leaves: link.is_some_and(|(_, until)| until),
        oracle_id: if identified {
            physical.oracle_id.clone()
        } else {
            String::new()
        },
        copied_oracle_id: None,
        merged: vec![],
        handle: handle(object.id)?,
        owner: physical.owner,
        controller: object.controller,
        zone: object.zone,
        characteristics: None,
        // CR 406.3a, 702.75a, 702.143a: a card exiled face down has no name.
        names: Some(vec![]),
        mana_ability_used: None,
        limited_abilities: vec![],
        token: None,
        mana_text: None,
        keywords: vec![],
        face_down_abilities: vec![],
        protection_qualities: vec![],
        keyword_changes: None,
        printed_abilities_lost: false,
        basic_land_types_set: false,
        granted_abilities: vec![],
        statics: vec![],
        gained_abilities: vec![],
        copy_exceptions: None,
        restrictions: vec![],
        activation_bans: vec![],
        attachments: vec![],
        attached_to: None,
        attached_player: None,
        marked_damage: Quantity::zero(),
        plus_one_counters: Quantity::zero(),
        loyalty_counters: Quantity::zero(),
        loyalty_used_this_turn: false,
        permission_used_this_turn: false,
        counters: vec![],
        attack_ready: false,
        marks: Default::default(),
        tapped: false,
        phased_out: false,
    })
}

fn project_visible_object<H: Clone + Ord, E>(
    txn: &RulesTxn,
    viewer: PlayerId,
    object: &Object,
    index: Option<&ProjectionIndex>,
    cores: Option<&ObjectCores>,
    (handle, effect_handle): (
        impl Fn(ObjectId) -> Result<H, String>,
        impl Fn(GrantEffect) -> Result<E, String>,
    ),
) -> Result<VisibleObject<H, E>, String> {
    let physical = txn
        .state
        .rules
        .cards
        .get(&object.id.card)
        .ok_or("missing object definition")?;
    if object.exiled_face_down.is_some() {
        return project_exiled_face_down(txn, viewer, object, physical, &handle);
    }
    let attached_to = object
        .attached_to
        .and_then(AttachmentHost::object)
        .filter(|t| txn.current(*t).is_ok())
        .map(&handle)
        .transpose()?;
    let mut attachments: Vec<_> = match index {
        Some(index) if index.attachments.is_empty() => Vec::new(),
        Some(index) => index
            .attachments
            .get(&object.id)
            .into_iter()
            .flatten()
            .map(|id| handle(*id))
            .collect::<Result<_, _>>()?,
        None => txn
            .state
            .rules
            .objects
            .values()
            .filter(|o| {
                o.zone == Zone::Battlefield
                    && o.attached_to == Some(AttachmentHost::Object(object.id))
            })
            .map(|o| handle(o.id))
            .collect::<Result<_, _>>()?,
    };
    attachments.sort_unstable();
    // Same position as the unshared projection: after this viewer's
    // attachment handles and before its own handle.
    let ObjectCore {
        faces,
        keywords,
        face_down_abilities,
        protection_qualities,
        keyword_changes,
        printed_abilities_lost,
        basic_land_types_set,
        granted,
        statics,
        restrictions,
        activation_bans,
        token,
        mana_text,
        copied_oracle_id,
        copy_exceptions,
        gained,
        limited_abilities,
        mana_ability_used,
        characteristics,
        names,
        marks,
    } = match cores {
        Some(cores) => {
            let mut cores = cores.borrow_mut();
            if let Some(core) = cores.get(&object.id) {
                core.as_ref().clone()
            } else {
                let core = txn.object_core(object, index)?;
                Arc::make_mut(&mut cores).insert(object.id, Arc::new(core.clone()));
                core
            }
        }
        None => txn.object_core(object, index)?,
    };
    let mut offered = granted
        .into_iter()
        .map(|(grant, meta)| {
            let id = grant.try_map_handles(&handle, &effect_handle)?;
            Ok((grant, id, meta))
        })
        .collect::<Result<Vec<_>, String>>()?;
    ability_layers::order_grant_offers(txn, &mut offered, |(grant, id, _)| {
        Some((*grant, id.grantor().cloned()))
    });
    let identified = txn.object_identity_visible(viewer, object);
    // CR 602.5c: indices must follow the order in this viewer's list.
    let mut limited_abilities = limited_abilities;
    limited_abilities.extend((0..).zip(&offered).filter_map(|(index, (_, _, grant))| {
        let (once, used) = grant.limited?;
        Some(mtg_view::VisibleLimitedAbility {
            ability: mtg_view::LimitedAbilityId::Granted { index },
            text: grant.text.clone(),
            once,
            used,
        })
    }));
    // CR 607.2a, 610.3, 406.3: a face-up exiled card names the permanent it is
    // linked to; a face-down or unidentified row leaks nothing.
    let link = (object.zone == Zone::Exile && object.face_down.is_none() && identified)
        .then(|| txn.exile_link_source(object.id))
        .flatten();
    Ok(VisibleObject {
        choices: txn.kept(object).visible(viewer),
        faces: faces.filter(|_| identified),
        face_down: object.face_down.is_some(),
        exiled_by: link.map(|(source, _)| handle(source)).transpose()?,
        exiled_until_it_leaves: link.is_some_and(|(_, until)| until),
        exile_permission: visible_exile_permission(object),
        phased_out: object.phased_out.is_some(),
        entered_this_turn: object.battlefield_entry_turn == Some(txn.state.rules.turn.number),
        attached_to,
        attached_player: object.attached_to.and_then(AttachmentHost::player),
        attachments,
        keywords,
        face_down_abilities,
        protection_qualities,
        keyword_changes,
        printed_abilities_lost,
        basic_land_types_set,
        granted_abilities: offered
            .into_iter()
            .map(|(_, id, meta)| mtg_view::VisibleGrantedAbility {
                id,
                kind: meta.kind,
                text: meta.text,
                grantor_oracle_id: meta.grantor_oracle_id,
                grantor_face: meta.grantor_face,
                mana_reads_pt: meta.mana_reads_pt,
                mana_tap_trigger: meta.mana_tap_trigger,
            })
            .collect(),
        statics: static_rows::visible(txn, viewer, object, &statics),
        restrictions,
        activation_bans,
        token: object_core::shown_token(object, token, identified),
        mana_text,
        // CR 708.2a: the printed card a copy shows goes with identity, like
        // `oracle_id` and `faces`.
        copied_oracle_id: copied_oracle_id.filter(|_| identified),
        merged: object_core::visible_components(txn, viewer, object)?,
        gained_abilities: gained.into_iter().filter(|_| identified).collect(),
        copy_exceptions: copy_exceptions.filter(|_| identified),
        limited_abilities: limited_abilities
            .into_iter()
            .filter(|_| identified)
            .collect(),
        mana_ability_used,
        plus_one_counters: object.plus_one_counters.clone(),
        loyalty_counters: object.loyalty_counters.clone(),
        loyalty_used_this_turn: object.loyalty_used_turn == Some(txn.state.rules.turn.number),
        permission_used_this_turn: cast_uses::used_up(txn, object),
        counters: object
            .counters
            .iter()
            .map(|stack| mtg_view::VisibleCounter {
                kind: stack.kind.name(),
                count: stack.count.clone(),
            })
            .collect(),
        characteristics: Some(characteristics),
        // CR 201.2, 708.5: names are published with identity. An
        // unidentified object is face down and has none (CR 708.2a).
        names: Some(if identified { names } else { vec![] }),
        marked_damage: object.marked_damage.clone(),
        attack_ready: object.attack_ready,
        handle: handle(object.id)?,
        oracle_id: if identified {
            object_core::shown_oracle_id(txn, object)?.to_owned()
        } else {
            String::new()
        },
        owner: physical.owner,
        controller: object.controller,
        zone: object.zone,
        marks,
        tapped: object.tapped,
    })
}
