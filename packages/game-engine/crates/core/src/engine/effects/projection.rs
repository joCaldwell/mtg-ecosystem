use super::*;
use mtg_contracts::kir::{Fixed, Lasting};

impl RulesTxn {
    /// Returns the live keys it published handles for. They depend on rules
    /// state alone, so one publication reuses them for every viewer.
    #[inline]
    pub(crate) fn refresh_effect_handles(&mut self) -> Result<Vec<EffectKey>, String> {
        refresh_effect_handles(self)
    }

    /// Each viewer's handle for the live effect `key`, reserving one a
    /// viewer lacks, as a stack item records it when announced.
    #[inline]
    pub(in crate::engine) fn capture_effect_handles(
        &mut self,
        key: EffectKey,
    ) -> Result<Vec<publish::HandleId<b'e'>>, String> {
        capture_effect_handles(self, key)
    }

    #[inline]
    pub(crate) fn effect_handle(
        &self,
        viewer: PlayerId,
        key: &EffectKey,
    ) -> Result<EffectHandle, String> {
        effect_handle(self, viewer, key)
    }

    #[inline]
    pub(in crate::engine) fn effect_handle_id(
        &self,
        viewer: PlayerId,
        key: &EffectKey,
    ) -> Result<&publish::HandleId<b'e'>, String> {
        effect_handle_id(self, viewer, key)
    }

    #[inline]
    pub(in crate::engine) fn effect_origin_view<
        O: for<'a> From<&'a publish::StoredObjectHandle>,
    >(
        &self,
        viewer: PlayerId,
        key: &EffectKey,
    ) -> Result<VisibleEffectSource<O>, String> {
        effect_origin_view::<O>(self, viewer, key)
    }

    /// CR 707.2, 708.2a, 708.5: the printed card a copy effect's `values`
    /// name to `viewer`; none from face-down values, nor while `target` is
    /// face down to them.
    #[inline]
    pub(in crate::engine) fn copied_name(
        &self,
        viewer: PlayerId,
        target: ObjectId,
        values: &CopiedValues,
    ) -> Result<Option<String>, String> {
        copied_name(self, viewer, target, values)
    }

    /// CR 111.4: the name of the token those values came from, which has no
    /// printed card, on the same terms.
    #[inline]
    pub(in crate::engine) fn copied_token_name(
        &self,
        viewer: PlayerId,
        target: ObjectId,
        values: &CopiedValues,
    ) -> Option<&str> {
        copied_token_name(self, viewer, target, values)
    }

    #[inline]
    pub(crate) fn visible_effect(
        &self,
        viewer: PlayerId,
        key: &EffectKey,
    ) -> Result<VisibleEffect, String> {
        visible_effect(self, viewer, key)
    }

    #[inline]
    pub(super) fn project_effect<
        H: for<'a> From<&'a publish::HandleId<b'e'>>,
        O: Clone + PartialEq + for<'a> From<&'a publish::StoredObjectHandle>,
    >(
        &self,
        viewer: PlayerId,
        key: &EffectKey,
    ) -> Result<VisibleEffect<H, O>, String> {
        project_effect::<H, O>(self, viewer, key)
    }

    #[cfg(feature = "testkit")]
    #[inline]
    pub(crate) fn visible_effects(&self, viewer: PlayerId) -> Result<Vec<VisibleEffect>, String> {
        visible_effects(self, viewer)
    }

    /// `keys` are `published_effect_keys()` of this unchanged rules state.
    #[inline]
    pub(in crate::engine) fn visible_effects_from<
        H: for<'a> From<&'a publish::HandleId<b'e'>>,
        O: Clone + PartialEq + for<'a> From<&'a publish::StoredObjectHandle>,
    >(
        &self,
        viewer: PlayerId,
        keys: &[EffectKey],
    ) -> Result<Vec<VisibleEffect<H, O>>, String> {
        visible_effects_from::<H, O>(self, viewer, keys)
    }

    #[inline]
    pub(crate) fn visible_damage_effect_candidate(
        &self,
        viewer: PlayerId,
        pair: &DamageEffectCandidate,
    ) -> Result<VisibleDamageEffectCandidate, String> {
        visible_damage_effect_candidate(self, viewer, pair)
    }

    /// The live effect a viewer's effect handle names.
    #[inline]
    pub(crate) fn resolve_effect_handle(
        &self,
        viewer: PlayerId,
        effect: &EffectHandle,
    ) -> Result<EffectKey, String> {
        resolve_effect_handle(self, viewer, effect)
    }

    #[inline]
    pub(crate) fn resolve_damage_effect_pair(
        &self,
        viewer: PlayerId,
        effect: &EffectHandle,
        damage: &DamageHandle,
    ) -> Result<(EffectKey, DamageId), String> {
        resolve_damage_effect_pair(self, viewer, effect, damage)
    }
}

fn refresh_effect_handles(txn: &mut RulesTxn) -> Result<Vec<EffectKey>, String> {
    let keys = txn.published_effect_keys();
    // A printed keyword is already on the public creature. Only a pending
    // damage occurrence needs a command handle for the affected controller.
    // CR 114.4: an emblem that gives abilities names them, to everyone.
    let gives = |emblem: &&emblems::Emblem| {
        let abilities = txn.emblem_abilities(emblem);
        abilities.is_ok_and(|(_, statics)| statics.iter().any(|a| !a.quotes().is_empty()))
    };
    let giving: Vec<_> = (txn.state.rules.emblems.iter().filter(gives))
        .map(|emblem| EffectKey::from(emblem.grant()))
        .collect();
    let mut intrinsic = txn.seating().seats(|_| giving.clone());
    if let Ok(tx) = txn.pending_damage() {
        let statics = txn.static_damage_keys()?;
        for d in &tx.entries {
            let Some(controller) = txn.recipient_chooser(&d.recipient)? else {
                continue;
            };
            if d.amount <= Quantity::zero() {
                continue;
            }
            let handles = intrinsic
                .get_mut(controller.0 as usize)
                .ok_or("invalid protection controller")?;
            for key in txn
                .intrinsic_protection_keys(&d.recipient)?
                .into_iter()
                .chain(statics.iter().cloned())
            {
                let candidate = DamageEffectCandidate {
                    effect: key,
                    damage: d.id,
                };
                if !handles.contains(&key) && txn.damage_application(tx, &candidate)?.is_some() {
                    handles.push(key);
                }
            }
        }
    }
    // CR 122.1c, 616.1, 701.19b: a pending choice names static abilities and
    // the shield counter's effect, which have no resolved row, to its chooser.
    if let Frame::ReplacementOrder { order } = &txn.state.rules.frame
        && let Some(request) = &order.request
    {
        let handles = intrinsic
            .get_mut(request.chooser.0 as usize)
            .ok_or("invalid replacement chooser")?;
        for key in request.choice.offered_effects() {
            if !keys.contains(&key) && !handles.contains(&key) {
                handles.push(key);
            }
        }
    }
    let damages = txn
        .pending_damage()
        .ok()
        .map(|tx| tx.entries.iter().map(|d| (tx.id, d.id)).collect::<Vec<_>>())
        .unwrap_or_default();
    for (v, intrinsic) in intrinsic.iter().enumerate() {
        let k_ro = &txn.state.knowledge.visibility[v];
        let need_effect_retain = k_ro
            .effect_handles
            .iter()
            .any(|(key, _)| !keys.contains(key) && !intrinsic.contains(key));
        let need_damage_retain = k_ro
            .damage_handles
            .iter()
            .any(|(key, _)| !damages.contains(key));
        let need_effect_insert = keys
            .iter()
            .chain(intrinsic)
            .any(|key| !k_ro.effect_handles.iter().any(|(id, _)| id == key));
        let need_damage_insert = damages
            .iter()
            .any(|key| !k_ro.damage_handles.iter().any(|(id, _)| id == key));
        if !(need_effect_retain || need_damage_retain || need_effect_insert || need_damage_insert) {
            continue;
        }
        let k = &mut txn.state.knowledge.visibility[v];
        if need_effect_retain {
            k.effect_handles
                .retain(|(key, _)| keys.contains(key) || intrinsic.contains(key));
        }
        if need_damage_retain {
            k.damage_handles.retain(|(key, _)| damages.contains(key));
        }
        if need_effect_insert {
            for key in keys.iter().chain(intrinsic) {
                if !k.effect_handles.iter().any(|(id, _)| id == key) {
                    let handle = publish::HandleId::new(
                        v as u8,
                        k.next_effect_handle,
                        k.namespace.as_deref(),
                    );
                    k.next_effect_handle = k
                        .next_effect_handle
                        .checked_add(1)
                        .ok_or("effect handle limit")?;
                    k.effect_handles.push((*key, handle));
                }
            }
        }
        if need_damage_insert {
            for key in &damages {
                if !k.damage_handles.iter().any(|(id, _)| id == key) {
                    let handle = DamageHandle(k.scoped(format!("v{v}-d{}", k.next_damage_handle)));
                    k.next_damage_handle = k
                        .next_damage_handle
                        .checked_add(1)
                        .ok_or("damage handle limit")?;
                    k.damage_handles.push((*key, handle));
                }
            }
        }
    }
    Ok(keys)
}

fn capture_effect_handles(
    txn: &mut RulesTxn,
    key: EffectKey,
) -> Result<Vec<publish::HandleId<b'e'>>, String> {
    let mut handles = Vec::with_capacity(txn.seating().len());
    for (v, k) in txn.state.knowledge.visibility.iter_mut().enumerate() {
        if let Some((_, handle)) = k.effect_handles.iter().find(|(id, _)| *id == key) {
            handles.push(handle.clone());
            continue;
        }
        let handle = publish::HandleId::new(v as u8, k.next_effect_handle, k.namespace.as_deref());
        k.next_effect_handle = k
            .next_effect_handle
            .checked_add(1)
            .ok_or("effect handle limit")?;
        k.effect_handles.push((key, handle.clone()));
        handles.push(handle);
    }
    Ok(handles)
}

fn effect_handle(
    txn: &RulesTxn,
    viewer: PlayerId,
    key: &EffectKey,
) -> Result<EffectHandle, String> {
    txn.effect_handle_id(viewer, key).map(EffectHandle::from)
}

fn effect_handle_id<'txn>(
    txn: &'txn RulesTxn,
    viewer: PlayerId,
    key: &EffectKey,
) -> Result<&'txn publish::HandleId<b'e'>, String> {
    txn.state
        .knowledge
        .visibility
        .get(viewer.0 as usize)
        .and_then(|k| {
            k.effect_handles
                .iter()
                .find(|(id, _)| id == key)
                .map(|(_, h)| h)
        })
        .ok_or_else(|| "unknown visible effect".into())
}

fn effect_origin_view<O: for<'a> From<&'a publish::StoredObjectHandle>>(
    txn: &RulesTxn,
    viewer: PlayerId,
    key: &EffectKey,
) -> Result<VisibleEffectSource<O>, String> {
    let (source, controller, announced, printed, own) = match key {
        EffectKey::IntrinsicProtectionFromEverything { source }
        | EffectKey::IntrinsicProtectionFromColor { source, .. }
        | EffectKey::IntrinsicProtectionFromQuality { source, .. }
        | EffectKey::IntrinsicProtectionFromPlayer { source, .. }
        | EffectKey::ShieldCounter { object: source }
        | EffectKey::StaticAbility {
            ability:
                StaticKey {
                    source: StaticSource::Object(source),
                    ..
                },
        } => (
            *source,
            txn.current(*source)?.controller,
            txn.object_handle_id(viewer, *source).map(O::from)?,
            None,
            Default::default(),
        ),
        EffectKey::Resolved { id } => {
            let (e, _) = txn.effect_row(*id).ok_or("missing visible effect")?;
            // CR 708.2: a face-down source is not named.
            let (Some(source), Some(key)) = (e.origin.source, e.origin.source_key.face()) else {
                let crate::engine::emblems::ProgramKey::Emblem { grant, index } =
                    e.origin.source_key
                else {
                    return Err("missing effect source".into());
                };
                return Ok(VisibleEffectSource {
                    source: None,
                    oracle_id: String::new(),
                    source_oracle_id: None,
                    source_name: Some(txn.emblem_line(&grant, index)?.into()),
                    controller: e.origin.controller,
                });
            };
            let face_up = !txn.is_face_down(source);
            let printed = e.origin.granted.is_none() && e.origin.face.is_none() && face_up;
            (
                source,
                e.origin.controller,
                e.origin
                    .source_handles
                    .get(viewer.0 as usize)
                    .ok_or("missing effect source reference")?
                    .into(),
                // CR 113.7a, 707.2: the card whose printed ability made the
                // effect, whatever the source has become a copy of since; a
                // printed activated ability's stack row names the same card. A
                // granted ability's program is another card's, so its source
                // keeps its own name.
                match printed {
                    true => txn.key_oracle_id(key)?,
                    false => None,
                },
                match e.origin.own_key {
                    Some(own) if face_up => publish::visibility::key_source(txn, own)?,
                    None if printed => publish::visibility::AbilitySource {
                        source_oracle_id: None,
                        ..publish::visibility::key_source(txn, key)?
                    },
                    _ => Default::default(),
                },
            )
        }
        // CR 114.5: an emblem is no card; the one that made it names it.
        EffectKey::Emblem { timestamp }
        | EffectKey::StaticAbility {
            ability:
                StaticKey {
                    source: StaticSource::Emblem(timestamp),
                    ..
                },
        } => {
            let emblem = txn.emblem(*timestamp)?;
            let (key, _) = (emblem.source.granted()).ok_or("a rules emblem has no effect")?;
            return Ok(VisibleEffectSource {
                source: None,
                oracle_id: (txn.key_oracle_id(key)?).ok_or("an emblem without a card")?,
                source_oracle_id: None,
                source_name: None,
                controller: emblem.owner,
            });
        }
        EffectKey::Delayed { .. } => return Err("a delayed trigger has no effect origin".into()),
    };
    Ok(VisibleEffectSource {
        source: Some(VisibleTarget {
            legal: None,
            announced,
            current: txn.object_handle_id(viewer, source).map(O::from).ok(),
        }),
        // CR 708.2a, 708.5, 708.9: otherwise the stack view's answer for the
        // source. A face-down source names no card until it is turned face up
        // or leaves the battlefield.
        oracle_id: match printed {
            Some(printed) => printed,
            None => txn.visible_ability_oracle_id(source)?.into(),
        },
        source_oracle_id: own.source_oracle_id,
        source_name: own.name,
        controller,
    })
}

fn copied_name(
    txn: &RulesTxn,
    viewer: PlayerId,
    target: ObjectId,
    values: &CopiedValues,
) -> Result<Option<String>, String> {
    if !copy_identified(txn, viewer, target) {
        return Ok(None);
    }
    values.oracle_id(txn)
}

fn copied_token_name<'txn>(
    txn: &'txn RulesTxn,
    viewer: PlayerId,
    target: ObjectId,
    values: &CopiedValues,
) -> Option<&'txn str> {
    let card = values
        .top_card()
        .filter(|_| copy_identified(txn, viewer, target))?;
    let token = txn.state.rules.tokens.get(&card)?;
    let name = token.generated_definition().ok()?.name.as_str();
    (!name.is_empty()).then_some(name)
}

/// CR 708.5: whether `viewer` can tell what `target`, now a copy, is.
fn copy_identified(txn: &RulesTxn, viewer: PlayerId, target: ObjectId) -> bool {
    txn.current(target)
        .map_or(true, |object| txn.object_identity_visible(viewer, object))
}

fn visible_effect(
    txn: &RulesTxn,
    viewer: PlayerId,
    key: &EffectKey,
) -> Result<VisibleEffect, String> {
    txn.project_effect(viewer, key)
}

fn project_effect<
    H: for<'a> From<&'a publish::HandleId<b'e'>>,
    O: Clone + PartialEq + for<'a> From<&'a publish::StoredObjectHandle>,
>(
    txn: &RulesTxn,
    viewer: PlayerId,
    key: &EffectKey,
) -> Result<VisibleEffect<H, O>, String> {
    let handle = H::from(txn.effect_handle_id(viewer, key)?);
    if let EffectKey::Delayed { creator, cursor } = *key {
        let (controller, source, event, (waits, row_turn), members) =
            txn.delayed_trigger_row(ResolutionTriggerKey { creator, cursor })?;
        let visible_members: Vec<(ObjectId, O)> = members
            .into_iter()
            .filter_map(|member| {
                txn.object_handle_id(viewer, member)
                    .ok()
                    .map(|id| (member, O::from(id)))
            })
            .collect();
        let source_handle = source.and_then(|s| txn.object_handle_id(viewer, s).map(O::from).ok());
        let oracle_id = source
            .map(|s| txn.visible_ability_oracle_id(s).map(str::to_owned))
            .transpose()?;
        let text = txn
            .trigger_source_label(
                None,
                EffectiveTriggerAbility::Followup { creator, cursor },
                false,
            )
            .map(Into::into);
        return Ok(display::build_delayed_effect(
            txn,
            viewer,
            handle,
            controller,
            source,
            source_handle,
            oracle_id,
            text,
            (event, waits),
            row_turn,
            &visible_members,
        ));
    }
    let origin = txn.effect_origin_view(viewer, key)?;
    let EffectKey::Resolved { id } = key else {
        return Err("intrinsic prevention is visible on the damage occurrence".into());
    };
    let (e, pending) = txn.effect_row(*id).ok_or("missing effect row")?;
    let source_obj = e.origin.source.filter(|&s| txn.current(s).is_ok());
    let target_view = |object: ObjectId| -> Result<(Option<ObjectId>, O), String> {
        match txn.object_handle_id(viewer, object) {
            Ok(id) => Ok((Some(object), O::from(id))),
            Err(_) => {
                let announced = e
                    .member_handle(txn.seating(), 0, viewer)
                    .ok_or("missing historical effect target")?;
                Ok((None, O::from(announced)))
            }
        }
    };
    let set_views = |targets: &[ObjectId]| -> Result<Vec<(usize, Option<ObjectId>, O)>, String> {
        let mut members = targets
            .iter()
            .enumerate()
            .map(|(i, &object)| {
                let announced = e
                    .member_handle(txn.seating(), i, viewer)
                    .ok_or("missing set historical handle")?;
                Ok((i, announced, object))
            })
            .collect::<Result<Vec<_>, String>>()?;
        let announced_set = |node: &Node| {
            let node = match node {
                Node::Choose {
                    domain: mtg_contracts::kir::ChoiceDomain::Value { .. },
                    body,
                    ..
                } => &**body,
                node => node,
            };
            matches!(
                node,
                Node::Do(Verb::Continuous(Lasting {
                    hold: Fixed {
                        what: SetExpr::Targets { .. },
                        ..
                    },
                    ..
                }))
            )
        };
        let in_slot_order = matches!(&e.kind, ResolvedEffectKind::Continuous { .. })
            && e.origin.path.is_empty()
            && members.len() > 1
            && txn.origin_programs(&e.origin)?.iter().any(|program| {
                matches!(
                    program.instructions.get(e.origin.cursor as usize),
                    Some(Instruction::Kernel { source_block, node })
                        if *source_block == e.origin.source_block && announced_set(node)
                )
            });
        if !in_slot_order {
            members.sort_unstable_by_key(|(_, announced, _)| *announced);
        }
        Ok(members
            .into_iter()
            .map(
                |(i, announced, object)| match txn.object_handle_id(viewer, object) {
                    Ok(id) => (i, Some(object), O::from(id)),
                    Err(_) => (i, None, O::from(announced)),
                },
            )
            .collect())
    };
    display::build_resolved_effect(
        txn,
        viewer,
        handle,
        origin,
        source_obj,
        e,
        pending,
        &target_view,
        &set_views,
    )
}

#[cfg(feature = "testkit")]
fn visible_effects(txn: &RulesTxn, viewer: PlayerId) -> Result<Vec<VisibleEffect>, String> {
    txn.visible_effects_from(viewer, &txn.published_effect_keys())
}

fn visible_effects_from<
    H: for<'a> From<&'a publish::HandleId<b'e'>>,
    O: Clone + PartialEq + for<'a> From<&'a publish::StoredObjectHandle>,
>(
    txn: &RulesTxn,
    viewer: PlayerId,
    keys: &[EffectKey],
) -> Result<Vec<VisibleEffect<H, O>>, String> {
    keys.iter()
        .map(|key| txn.project_effect(viewer, key))
        .collect()
}

fn visible_damage_effect_candidate(
    txn: &RulesTxn,
    viewer: PlayerId,
    pair: &DamageEffectCandidate,
) -> Result<VisibleDamageEffectCandidate, String> {
    let tx = txn.pending_damage()?;
    let mut hits = damage::chosen_hits(txn, tx, pair)?.into_iter();
    let mut a = hits
        .next()
        .ok_or("offered damage effect no longer applies")?;
    for hit in hits {
        a.before.add(&hit.before);
        a.after.add(&hit.after);
    }
    let d = tx
        .entries
        .iter()
        .find(|d| d.id == pair.damage)
        .ok_or("missing damage occurrence")?;
    let kind = match pair.effect {
        EffectKey::IntrinsicProtectionFromEverything { .. } => {
            DamageEffectKind::ProtectionFromEverything
        }
        EffectKey::IntrinsicProtectionFromColor { .. } => DamageEffectKind::ProtectionFromColor,
        EffectKey::IntrinsicProtectionFromQuality { .. }
        | EffectKey::IntrinsicProtectionFromPlayer { .. } => {
            DamageEffectKind::ProtectionFromQuality
        }
        EffectKey::ShieldCounter { .. } => DamageEffectKind::ShieldCounter,
        EffectKey::Delayed { .. } | EffectKey::Emblem { .. } => {
            return Err("non-damage effect in choice".into());
        }
        EffectKey::StaticAbility { ability } => {
            match txn.live_damage_rule(ability)?.map(|(_, r)| &r.change) {
                Some(EventChange::Amount { .. }) => DamageEffectKind::ModifyDamage,
                Some(EventChange::Redirect { .. }) => DamageEffectKind::RedirectDamage,
                Some(_) => DamageEffectKind::PreventDamage,
                None => DamageEffectKind::ProtectionFromQuality,
            }
        }
        EffectKey::Resolved { id } => match &txn
            .state
            .rules
            .effects
            .iter()
            .find(|e| e.id == id)
            .ok_or("missing applicable effect")?
            .kind
        {
            ResolvedEffectKind::Replacement { replacement, .. }
                if matches!(
                    replacement.event,
                    mtg_contracts::kir::ReplacedEvent::Damage(_)
                ) =>
            {
                match replacement.change {
                    EventChange::Redirect { .. } => DamageEffectKind::RedirectDamage,
                    _ => DamageEffectKind::PreventDamage,
                }
            }

            ResolvedEffectKind::Rule { .. } => DamageEffectKind::ProtectionFromEverything,
            _ => return Err("non-damage effect in choice".into()),
        },
    };
    let origin = txn.effect_origin_view(viewer, &pair.effect)?;

    let label = match pair.effect {
        EffectKey::IntrinsicProtectionFromQuality { .. } => a
            .qualification
            .as_deref()
            .and_then(|q| mtg_contracts::kir::nouns::quality(q.quality.as_ref()?))
            .map(|name| format!("Protection from {name}")),
        EffectKey::IntrinsicProtectionFromColor { color, .. } => {
            fixed_color_protection::color_name(color).map(|name| format!("Protection from {name}"))
        }
        EffectKey::IntrinsicProtectionFromPlayer { .. } => {
            Some("Protection from the chosen player".into())
        }
        EffectKey::ShieldCounter { .. } => Some("Shield counter".into()),
        _ => txn
            .effect_decision_context(viewer, &pair.effect)
            .and_then(|c| c.instruction.map(|i| i.text)),
    };
    // Handles can survive a zone change. A badge needs a live incarnation,
    // while the name of a departed source comes from its damage-time face.
    let current = txn
        .current(d.source.object)
        .ok()
        .and_then(|_| txn.handle_for(viewer, d.source.object).ok());
    let last_known_name = if current.is_none() {
        let facts = txn.damage_source_appearance(d)?;
        let prior = facts.restored_object();
        if !txn.visible_to(viewer, &prior) || facts.exiled_face_down.is_some() {
            None
        } else if facts.face_down.is_some() && matches!(facts.zone, Zone::Battlefield | Zone::Stack)
        {
            // CR 708.9: a face-down spell or permanent is revealed when leaving.
            txn.physical_definition(facts.object.card)
                .ok()
                .map(|d| d.name.clone())
        } else {
            txn.fact_definition(&facts)
                .ok()
                .map(|d| rooms::label(txn, facts.object, &d.name))
        }
    } else {
        None
    };
    Ok(VisibleDamageEffectCandidate {
        label,
        effect: txn.effect_handle(viewer, &pair.effect)?,
        damage: txn
            .state
            .knowledge
            .visibility
            .get(viewer.0 as usize)
            .and_then(|k| {
                k.damage_handles
                    .iter()
                    .find(|(id, _)| *id == (tx.id, pair.damage))
                    .map(|(_, h)| h.clone())
            })
            .ok_or("missing damage handle")?,
        kind,
        effect_source: origin.source.ok_or("missing effect source")?,
        effect_controller: origin.controller,
        damage_source: VisibleTarget {
            legal: None,
            announced: d
                .source_handles
                .get(viewer.0 as usize)
                .ok_or("missing damage source reference")?
                .into(),
            current,
        },
        last_known_name,
        // A physical card ID could identify a face-down damage source (CR 708.5).
        source_ordinal: None,
        amount_before: a.before.clone(),
        amount_after: a.after,
        recipient_after: match a.recipient_after {
            Some(DamageRecipient::Permanent { object }) => {
                let handle = txn.handle_for(viewer, object)?;
                Some(VisibleTarget {
                    legal: None,
                    announced: handle.clone(),
                    current: Some(handle),
                })
            }
            _ => None,
        },
    })
}

fn resolve_effect_handle(
    txn: &RulesTxn,
    viewer: PlayerId,
    effect: &EffectHandle,
) -> Result<EffectKey, String> {
    let handle = publish::HandleId::parse(&effect.0);
    txn.state
        .knowledge
        .visibility
        .get(viewer.0 as usize)
        .and_then(|k| k.effect_handles.iter().find(|(_, h)| *h == handle))
        .map(|(key, _)| *key)
        .ok_or_else(|| "invalid effect handle".into())
}

fn resolve_damage_effect_pair(
    txn: &RulesTxn,
    viewer: PlayerId,
    effect: &EffectHandle,
    damage: &DamageHandle,
) -> Result<(EffectKey, DamageId), String> {
    let k = txn
        .state
        .knowledge
        .visibility
        .get(viewer.0 as usize)
        .ok_or("invalid viewer")?;
    let handle = publish::HandleId::parse(&effect.0);
    let effect = k
        .effect_handles
        .iter()
        .find(|(_, h)| *h == handle)
        .map(|(k, _)| *k)
        .ok_or("invalid effect handle")?;
    let tx = txn.pending_damage()?;
    let damage = k
        .damage_handles
        .iter()
        .find(|((id, _), h)| *id == tx.id && h == damage)
        .map(|((_, d), _)| *d)
        .ok_or("invalid damage handle")?;
    Ok((effect, damage))
}
