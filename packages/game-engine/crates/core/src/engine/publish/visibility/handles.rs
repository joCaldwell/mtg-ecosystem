//! Per-viewer object, stack, trigger handle issuance and token validation.
use super::*;

impl RulesTxn {
    #[inline]
    pub(crate) fn capture_trigger_source_handles(
        &mut self,
        object: ObjectId,
    ) -> Result<Vec<publish::StoredObjectHandle>, String> {
        capture_trigger_source_handles(self, object)
    }

    #[inline]
    pub(in crate::engine) fn reserve_object_handle(
        &mut self,
        viewer: PlayerId,
        object: ObjectId,
    ) -> Result<publish::StoredObjectHandle, String> {
        reserve_object_handle(self, viewer, object)
    }

    #[inline]
    pub(crate) fn resolve_trigger_handle(
        &self,
        viewer: PlayerId,
        handle: &TriggerHandle,
    ) -> Result<TriggerId, String> {
        resolve_trigger_handle(self, viewer, handle)
    }

    #[inline]
    pub(in crate::engine) fn trigger_handle(
        &self,
        viewer: PlayerId,
        id: TriggerId,
    ) -> Option<&TriggerHandle> {
        trigger_handle(self, viewer, id)
    }

    #[inline]
    pub(in crate::engine) fn disclosed_trigger_object(
        &self,
        viewer: PlayerId,
        object: ObjectId,
    ) -> Option<&StoredObjectHandle> {
        disclosed_trigger_object(self, viewer, object)
    }

    #[inline]
    pub(in crate::engine) fn published_trigger_stack(
        &self,
        viewer: PlayerId,
        id: StackId,
    ) -> Option<&HandleId<b's'>> {
        published_trigger_stack(self, viewer, id)
    }

    #[inline]
    pub(in crate::engine::publish) fn publish_trigger_options(
        &mut self,
        decider: Option<&Decider>,
    ) -> Result<(), String> {
        publish_trigger_options(self, decider)
    }

    #[inline]
    pub(crate) fn player_entity(
        &self,
        viewer: PlayerId,
        target: TargetEntity,
    ) -> Result<PlayerTargetEntity, String> {
        player_entity(self, viewer, target)
    }

    #[inline]
    pub(crate) fn stack_handle_for(
        &self,
        viewer: PlayerId,
        id: StackId,
    ) -> Result<StackHandle, String> {
        stack_handle_for(self, viewer, id)
    }

    #[inline]
    pub(in crate::engine) fn stack_handle_id(
        &self,
        viewer: PlayerId,
        id: StackId,
    ) -> Result<&HandleId<b's'>, String> {
        stack_handle_id(self, viewer, id)
    }

    /// Keep only aliases already issued for this incarnation. CR 734.1:
    /// an exact reversal restores the old object and its disclosed identity.
    #[inline]
    pub fn issued_object_handles(
        &self,
        object: ObjectId,
    ) -> Seats<Option<publish::StoredObjectHandle>> {
        issued_object_handles(self, object)
    }

    #[inline]
    pub(in crate::engine) fn check_issued_object_handles(
        &self,
        object: ObjectId,
        handles: &Seats<Option<publish::StoredObjectHandle>>,
    ) -> Result<(), String> {
        check_issued_object_handles(self, object, handles)
    }

    #[inline]
    pub fn restore_issued_object_handles(
        &mut self,
        object: ObjectId,
        handles: &Seats<Option<publish::StoredObjectHandle>>,
    ) -> Result<(), String> {
        restore_issued_object_handles(self, object, handles)
    }

    #[inline]
    pub fn object_handle_id(
        &self,
        viewer: PlayerId,
        id: ObjectId,
    ) -> Result<&HandleId<b'o'>, String> {
        object_handle_id_impl(self, viewer, id)
    }

    #[inline]
    pub(crate) fn handle_for(
        &self,
        viewer: PlayerId,
        id: ObjectId,
    ) -> Result<ObjectHandle, String> {
        handle_for(self, viewer, id)
    }

    #[inline]
    pub(crate) fn resolve_handle(
        &self,
        viewer: PlayerId,
        handle: &ObjectHandle,
    ) -> Result<ObjectId, String> {
        resolve_handle(self, viewer, handle)
    }

    #[inline]
    pub(crate) fn validate_player_token(
        &self,
        viewer: PlayerId,
        token: &DecisionToken,
    ) -> Result<(), String> {
        validate_player_token(self, viewer, token)
    }
}

impl RulesTxn {
    /// Whether `handles` has one for each seat and each of `members`, a
    /// member's together.
    pub(in crate::engine) fn handles_fit<H>(&self, handles: &[H], members: usize) -> bool {
        handles.len() == self.seating().len() * members
    }
}
impl ResolvedEffect {
    /// `viewer`'s handle for the effect's member `index`.
    pub(in crate::engine) fn member_handle(
        &self,
        seating: Seating,
        index: usize,
        viewer: PlayerId,
    ) -> Option<&StoredObjectHandle> {
        let mut each = self.target_handles.chunks_exact(seating.len());
        each.nth(index)?.get(usize::from(viewer.0))
    }
}
fn issued_object_handles(
    txn: &RulesTxn,
    object: ObjectId,
) -> Seats<Option<publish::StoredObjectHandle>> {
    txn.seating()
        .seats(|seat| txn.object_handle_id(seat, object).ok().cloned())
}
fn check_issued_object_handles(
    txn: &RulesTxn,
    object: ObjectId,
    handles: &Seats<Option<publish::StoredObjectHandle>>,
) -> Result<(), String> {
    for (seat, (knowledge, handle)) in (txn.state.knowledge.visibility).zip(handles).enumerate() {
        let Some(handle) = handle else { continue };
        if !handle.issued_before(
            seat as u8,
            knowledge.next_handle,
            knowledge.namespace.as_deref(),
        ) || knowledge
            .handles
            .entries
            .get(handle)
            .is_some_and(|&id| id != object)
            || knowledge
                .handles
                .handle_for(object)
                .is_some_and(|current| current != handle)
        {
            return Err("invalid retired mana sacrifice alias".into());
        }
    }
    Ok(())
}
fn restore_issued_object_handles(
    txn: &mut RulesTxn,
    object: ObjectId,
    handles: &Seats<Option<publish::StoredObjectHandle>>,
) -> Result<(), String> {
    txn.check_issued_object_handles(object, handles)?;
    for (viewer, handle) in handles.by_seat() {
        if let Some(handle) = handle {
            let knowledge = &mut txn.state.knowledge.visibility[viewer];
            knowledge.handles.insert(handle.clone(), object);
        }
    }
    Ok(())
}
fn object_handle_id_impl(
    txn: &RulesTxn,
    viewer: PlayerId,
    id: ObjectId,
) -> Result<&HandleId<b'o'>, String> {
    object_handle_id(txn, viewer, id)
}

fn trigger_handle(txn: &RulesTxn, viewer: PlayerId, id: TriggerId) -> Option<&TriggerHandle> {
    txn.state.knowledge.visibility[usize::from(viewer.0)]
        .trigger_handles
        .get(&id)
}

/// CR 400.2, 400.7: capture only aliases disclosed for this incarnation.
pub(in crate::engine) fn disclosed_object_handles(
    txn: &RulesTxn,
    object: ObjectId,
) -> Seats<Option<StoredObjectHandle>> {
    txn.seating()
        .seats(|seat| disclosed_trigger_object(txn, seat, object).cloned())
}

fn disclosed_trigger_object(
    txn: &RulesTxn,
    viewer: PlayerId,
    object: ObjectId,
) -> Option<&StoredObjectHandle> {
    let knowledge = &txn.state.knowledge.visibility[usize::from(viewer.0)];
    let handle = knowledge.handles.handle_for(object)?;
    let live = txn
        .current(object)
        .is_ok_and(|object| txn.visible_to(viewer, object));
    let was_sent = || {
        knowledge
            .last_view
            .as_ref()
            .is_some_and(|view| view.objects.iter().any(|row| row.handle == *handle))
    };
    // CR 400.7: an alias reserved for a never-disclosed object is
    // not a permitted former reference.
    (live || was_sent()).then_some(handle)
}

fn published_trigger_stack(
    txn: &RulesTxn,
    viewer: PlayerId,
    id: StackId,
) -> Option<&HandleId<b's'>> {
    // The map is populated only when the publisher sends an invocation.
    // Until the next publish it can retain a departed invocation's alias.
    txn.state.knowledge.visibility[usize::from(viewer.0)]
        .ability_handles
        .get(&id)
}

fn publish_trigger_options(txn: &mut RulesTxn, decider: Option<&Decider>) -> Result<(), String> {
    txn.fill_trigger_order_reads();
    reserve_trigger_options(txn, decider)
}

fn capture_trigger_source_handles(
    txn: &mut RulesTxn,
    object: ObjectId,
) -> Result<Vec<publish::StoredObjectHandle>, String> {
    (txn.seating().all())
        .map(|viewer| txn.reserve_object_handle(viewer, object))
        .collect()
}

fn reserve_object_handle(
    txn: &mut RulesTxn,
    viewer: PlayerId,
    object: ObjectId,
) -> Result<publish::StoredObjectHandle, String> {
    let k = &mut txn.state.knowledge.visibility[usize::from(viewer.0)];
    if let Some(handle) = k.handles.handle_for(object) {
        return Ok(handle.clone());
    }
    let handle = HandleId::new(viewer.0, k.next_handle, k.namespace.as_deref());
    k.next_handle = k.next_handle.checked_add(1).ok_or("object handle limit")?;
    k.handles.insert(handle.clone(), object);
    Ok(handle)
}

fn resolve_trigger_handle(
    txn: &RulesTxn,
    viewer: PlayerId,
    handle: &TriggerHandle,
) -> Result<TriggerId, String> {
    txn.state
        .knowledge
        .visibility
        .get(viewer.0 as usize)
        .and_then(|k| {
            k.trigger_handles
                .iter()
                .find(|(_, h)| *h == handle)
                .map(|(id, _)| *id)
        })
        .ok_or_else(|| "invalid trigger handle".into())
}

fn player_entity(
    txn: &RulesTxn,
    viewer: PlayerId,
    target: TargetEntity,
) -> Result<PlayerTargetEntity, String> {
    match target {
        TargetEntity::Player { player } => Ok(PlayerTargetEntity::Player { player }),
        TargetEntity::Object { object } => Ok(PlayerTargetEntity::Object {
            object: txn.handle_for(viewer, object)?,
        }),
    }
}

fn stack_handle_for(txn: &RulesTxn, viewer: PlayerId, id: StackId) -> Result<StackHandle, String> {
    txn.stack_handle_id(viewer, id).map(StackHandle::from)
}
fn stack_handle_id(
    txn: &RulesTxn,
    viewer: PlayerId,
    id: StackId,
) -> Result<&HandleId<b's'>, String> {
    if !txn.state.rules.stack.iter().any(|entry| entry.id == id) {
        return Err("stale stack identity".into());
    }
    txn.state
        .knowledge
        .visibility
        .get(viewer.0 as usize)
        .and_then(|knowledge| knowledge.ability_handles.get(&id))
        .ok_or_else(|| "stack object is not visible".into())
}

fn object_handle_id(
    txn: &RulesTxn,
    viewer: PlayerId,
    id: ObjectId,
) -> Result<&HandleId<b'o'>, String> {
    txn.state
        .knowledge
        .visibility
        .get(viewer.0 as usize)
        .and_then(|k| k.handles.handle_for(id))
        .ok_or_else(|| "object is not visible to this viewer".into())
}
fn handle_for(txn: &RulesTxn, viewer: PlayerId, id: ObjectId) -> Result<ObjectHandle, String> {
    txn.object_handle_id(viewer, id).map(ObjectHandle::from)
}

fn reserve_trigger_options(txn: &mut RulesTxn, decider: Option<&Decider>) -> Result<(), String> {
    if txn.state.rules.pending_triggers.is_empty()
        && !decider.is_some_and(|decider| decider.reason == Reason::OrderTriggers)
        && txn
            .state
            .knowledge
            .visibility
            .iter()
            .all(|k| k.trigger_handles.is_empty())
    {
        return Ok(());
    }
    let pending = txn
        .state
        .rules
        .pending_triggers
        .iter()
        .map(|trigger| trigger.id)
        .collect::<BTreeSet<_>>();
    let offered = decider
        .filter(|decider| decider.reason == Reason::OrderTriggers)
        .map(|decider| (decider.player, txn.trigger_order_options(decider.player)));
    for k in &mut txn.state.knowledge.visibility {
        if k.trigger_handles.keys().any(|id| !pending.contains(id)) {
            k.trigger_handles.retain(|id, _| pending.contains(id));
        }
    }
    if let Some((viewer, options)) = offered {
        let k = &mut txn.state.knowledge.visibility[usize::from(viewer.0)];
        for id in options {
            if !k.trigger_handles.contains_key(&id) {
                let handle = TriggerHandle(scoped(
                    &k.namespace,
                    format!("v{}-t{}", viewer.0, k.next_trigger_handle),
                ));
                k.next_trigger_handle = k
                    .next_trigger_handle
                    .checked_add(1)
                    .ok_or("trigger handle limit")?;
                k.trigger_handles.insert(id, handle);
            }
        }
    }
    Ok(())
}

fn resolve_handle(
    txn: &RulesTxn,
    viewer: PlayerId,
    handle: &ObjectHandle,
) -> Result<ObjectId, String> {
    let id = *txn
        .state
        .knowledge
        .visibility
        .get(viewer.0 as usize)
        .and_then(|k| k.handles.get(&handle.0))
        .ok_or("invalid player response")?;
    let object = txn.current(id).map_err(|_| "invalid player response")?;
    if !txn.visible_to(viewer, object) {
        return Err("invalid player response".into());
    }
    Ok(id)
}
fn validate_player_token(
    txn: &RulesTxn,
    viewer: PlayerId,
    token: &DecisionToken,
) -> Result<(), String> {
    if txn.state.rules.pending.is_some()
        || !txn.state.rules.pending_concessions.is_empty()
        || txn
            .state
            .knowledge
            .visibility
            .get(viewer.0 as usize)
            .and_then(|k| k.decision_token.as_ref())
            != Some(token)
    {
        return Err("stale or foreign decision token".into());
    }
    Ok(())
}
