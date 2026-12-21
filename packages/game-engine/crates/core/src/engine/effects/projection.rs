use super::*;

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
        O: for<'a> From<&'a publish::StoredObjectHandle>,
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
        O: for<'a> From<&'a publish::StoredObjectHandle>,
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
    let mut intrinsic: [Vec<EffectKey>; 4] = Default::default();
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
                if !handles.contains(&key) && txn.damage_application(tx, &candidate).is_ok() {
                    handles.push(key);
                }
            }
        }
    }
    // CR 122.1c, 701.19b, 702.89a: a pending destruction choice names the
    // shield counter's effect and static rules, which have no resolved row,
    // to the affected controller.
    if let Frame::ReplacementOrder { order } = &txn.state.rules.frame
        && let Some(request) = &order.request
        && let replacement::ReplacementChoice::Destroy { offered } = &request.choice
    {
        let handles = intrinsic
            .get_mut(request.chooser.0 as usize)
            .ok_or("invalid destruction chooser")?;
        for key in offered {
            if matches!(
                key,
                EffectKey::ShieldCounter { .. } | EffectKey::StaticAbility { .. }
            ) && !handles.contains(key)
            {
                handles.push(*key);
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
    let mut handles = Vec::with_capacity(4);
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
    let (source, controller, announced, printed) = match key {
        EffectKey::IntrinsicProtectionFromEverything { source }
        | EffectKey::IntrinsicProtectionFromColor { source, .. }
        | EffectKey::IntrinsicProtectionFromQuality { source }
        | EffectKey::ShieldCounter { object: source }
        | EffectKey::StaticAbility { source, .. } => (
            *source,
            txn.current(*source)?.controller,
            txn.object_handle_id(viewer, *source).map(O::from)?,
            None,
        ),
        EffectKey::Resolved { id } => {
            let (e, _) = txn.effect_row(*id).ok_or("missing visible effect")?;
            (
                e.origin.source,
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
                if e.origin.granted.is_none()
                    && e.origin.face.is_none()
                    && !txn.is_face_down(e.origin.source)
                {
                    txn.key_oracle_id(e.origin.source_key)?
                } else {
                    None
                },
            )
        }
        EffectKey::Delayed { .. } => return Err("a delayed trigger has no effect origin".into()),
    };
    Ok(VisibleEffectSource {
        source: VisibleTarget {
            legal: None,
            announced,
            current: txn.object_handle_id(viewer, source).map(O::from).ok(),
        },
        // CR 708.2a, 708.5, 708.9: otherwise the stack view's answer for the
        // source. A face-down source names no card until it is turned face up
        // or leaves the battlefield.
        oracle_id: match printed {
            Some(printed) => printed,
            None => txn.visible_ability_oracle_id(source)?.into(),
        },
        controller,
    })
}

fn copied_name(
    txn: &RulesTxn,
    viewer: PlayerId,
    target: ObjectId,
    values: &CopiedValues,
) -> Result<Option<String>, String> {
    match txn.current(target) {
        Ok(object) if !txn.object_identity_visible(viewer, object) => Ok(None),
        _ => values.oracle_id(txn),
    }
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
    O: for<'a> From<&'a publish::StoredObjectHandle>,
>(
    txn: &RulesTxn,
    viewer: PlayerId,
    key: &EffectKey,
) -> Result<VisibleEffect<H, O>, String> {
    let handle = H::from(txn.effect_handle_id(viewer, key)?);
    if let EffectKey::Delayed { creator, cursor } = *key {
        let (controller, source, event, turn, members) =
            txn.delayed_trigger_row(ResolutionTriggerKey { creator, cursor })?;
        // CR 603.7c: the objects it will act on, as the seat's handles; one
        // the seat has no handle for is left out.
        let targets = members
            .into_iter()
            .filter_map(|member| txn.object_handle_id(viewer, member).ok())
            .map(|id| VisibleTarget {
                legal: None,
                announced: O::from(id),
                current: Some(O::from(id)),
            })
            .collect();
        return Ok(VisibleEffect::DelayedTrigger {
            handle,
            controller,
            // CR 708.2a, 708.9: the stack row's answer for the source, its
            // current handle only; a moved or emblem source shows none.
            source: source
                .and_then(|source| txn.object_handle_id(viewer, source).map(O::from).ok()),
            oracle_id: source
                .map(|source| txn.visible_ability_oracle_id(source).map(str::to_owned))
                .transpose()?,
            text: txn
                .trigger_source_label(
                    None,
                    EffectiveTriggerAbility::Followup { creator, cursor },
                    false,
                )
                .map(Into::into),
            event: event.clone(),
            turn,
            targets,
        });
    }
    let origin = txn.effect_origin_view(viewer, key)?;
    let EffectKey::Resolved { id } = key else {
        return Err("intrinsic prevention is visible on the damage occurrence".into());
    };
    let (e, pending) = txn.effect_row(*id).ok_or("missing effect row")?;
    let duration = {
        let turn = e.duration.turn;
        let player = e.origin.controller;
        match &e.duration.until {
            Until::EndOfTurn => VisibleDuration::EndOfTurn { turn },
            Until::EndOfCombat => VisibleDuration::EndOfCombat { turn },
            Until::ControllerNextTurn => VisibleDuration::UntilTurnOf { player },
            Until::EndOfControllerNextTurn => VisibleDuration::ThroughTurnOf { player, turn },
            Until::ControllerNextStep { step } => VisibleDuration::UntilStepOf {
                player,
                step: *step,
            },
            Until::AsLongAs { cond } => VisibleDuration::AsLongAs {
                cond: cond.clone(),
                pending,
            },
            Until::Indefinite => VisibleDuration::Indefinite {},
        }
    };
    let target_view = |object| -> Result<VisibleTarget<O>, String> {
        Ok(VisibleTarget {
            legal: None,
            announced: e
                .target_handles
                .get(viewer.0 as usize)
                .ok_or("missing historical effect target")?
                .into(),
            current: txn.object_handle_id(viewer, object).map(O::from).ok(),
        })
    };
    // Each member's view with its index in `targets`, so per-member data
    // follows the member into this seat's order.
    let set_views = |targets: &[ObjectId]| -> Result<Vec<(usize, VisibleTarget<O>)>, String> {
        let mut members = targets
            .iter()
            .enumerate()
            .map(|(i, &object)| {
                let announced = e
                    .target_handles
                    .get(i * 4 + viewer.0 as usize)
                    .ok_or("missing set historical handle")?;
                Ok((i, announced, object))
            })
            .collect::<Result<Vec<_>, String>>()?;
        // CR 115.1d, 608.2b: the direct executor visits announced members
        // in order and drops illegal targets in place, whether from several
        // slots or a variable occurrence's one. An unordered capture has no
        // such order. Its historical handle keeps each member in place for
        // this seat even after its current incarnation leaves.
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
                Node::Do(Verb::Continuous {
                    what: SetExpr::Targets { .. },
                    ..
                })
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
            .map(|(i, announced, object)| {
                (
                    i,
                    VisibleTarget {
                        legal: None,
                        announced: announced.into(),
                        current: txn.object_handle_id(viewer, object).map(O::from).ok(),
                    },
                )
            })
            .collect())
    };
    Ok(match &e.kind {
        ResolvedEffectKind::Continuous {
            targets, changes, ..
        } => {
            let (order, targets): (Vec<usize>, Vec<_>) = set_views(targets)?.into_iter().unzip();
            // CR 611.2c: one delta per member, in this seat's member order.
            let changes = changes
                .iter()
                .map(|change| match change {
                    ResolvedChange::PowerToughness { deltas } => {
                        Ok(ResolvedChange::PowerToughness {
                            deltas: order
                                .iter()
                                .map(|&i| deltas.get(i).cloned().ok_or("missing member delta"))
                                .collect::<Result<_, _>>()?,
                        })
                    }
                    change => Ok(change.clone()),
                })
                .collect::<Result<_, String>>()?;
            VisibleEffect::Continuous {
                handle,
                origin,
                targets,
                changes,
                duration,
            }
        }
        ResolvedEffectKind::CombatProhibition {
            affects,
            restriction,
        } => {
            use CombatProhibitionScope as S;
            VisibleEffect::CombatProhibition {
                handle,
                origin,
                affects: match affects {
                    S::Target { target } => S::Target {
                        target: target_view(*target)?,
                    },
                    S::Matching { filter } => S::Matching {
                        filter: filter.clone(),
                    },
                },
                restriction: *restriction,
                duration,
            }
        }
        ResolvedEffectKind::MoveReplacement {
            affects,
            from,
            to,
            instead,
        } => VisibleEffect::MoveReplacement {
            handle,
            origin,
            affects: match affects {
                MoveSubject::Target { target } => MoveSubject::Target {
                    target: set_views(std::slice::from_ref(target))?
                        .pop()
                        .ok_or("missing move replacement target")?
                        .1,
                },
                MoveSubject::Matching { filter } => MoveSubject::Matching {
                    filter: filter.clone(),
                },
                MoveSubject::Captured { objects, filter } => MoveSubject::Captured {
                    objects: set_views(objects)?.into_iter().map(|(_, v)| v).collect(),
                    filter: filter.clone(),
                },
            },
            from: from.clone(),
            to: to.clone(),
            instead: instead.clone(),
            duration,
        },
        ResolvedEffectKind::RegenerationShield { target } => VisibleEffect::RegenerationShield {
            handle,
            origin,
            target: target_view(*target)?,
            duration,
        },
        ResolvedEffectKind::ActivationProhibition { target, abilities } => {
            VisibleEffect::ActivationProhibition {
                handle,
                origin,
                target: target_view(*target)?,
                abilities: *abilities,
                duration,
            }
        }
        ResolvedEffectKind::UntapSkip { target, next } => VisibleEffect::UntapSkip {
            handle,
            origin,
            target: target_view(*target)?,
            next: *next,
            duration,
        },
        ResolvedEffectKind::Copy { target, values } => VisibleEffect::Copy {
            handle,
            origin,
            target: target_view(*target)?,
            copied_oracle_id: txn.copied_name(viewer, *target, values)?,
            duration,
        },

        ResolvedEffectKind::PreventDamage {
            kind,
            to,
            by,
            remaining,
            after,
        } => VisibleEffect::PreventDamage {
            after: after.clone(),
            handle,
            origin,
            kind: *kind,
            to_player: match to.as_deref() {
                Some([TargetEntity::Player { player }]) => Some(*player),
                _ => None,
            },
            to_players: to
                .as_ref()
                .filter(|targets| targets.len() != 1)
                .map(|targets| {
                    targets
                        .iter()
                        .filter_map(|target| match target {
                            TargetEntity::Player { player } => Some(*player),
                            _ => None,
                        })
                        .collect()
                }),
            to_object: match to.as_deref() {
                Some([TargetEntity::Object { object }]) => Some(target_view(*object)?),
                _ => None,
            },
            by_object: match by {
                Some(damage_rules::PreventedSources::One { object }) => Some(target_view(*object)?),
                _ => None,
            },
            by_filter: match by {
                Some(damage_rules::PreventedSources::Matching { filter }) => Some(filter.clone()),
                _ => None,
            },
            remaining: remaining.clone(),
            duration,
        },
        ResolvedEffectKind::AdditionalLandPlays { count } => VisibleEffect::AdditionalLandPlays {
            handle,
            origin,
            count: count.clone(),
            duration,
        },
        ResolvedEffectKind::PlayerKeywords { players, keywords } => VisibleEffect::PlayerKeywords {
            handle,
            origin,
            players: players.clone(),
            keywords: keywords.clone(),
            duration,
        },
        ResolvedEffectKind::MaximumHandSize { players, change } => VisibleEffect::MaximumHandSize {
            handle,
            origin,
            players: players.clone(),
            change: change.clone(),
            duration,
        },
        ResolvedEffectKind::PlayerRestriction { players, action } => {
            VisibleEffect::PlayerRestriction {
                handle,
                origin,
                players: players.clone(),
                action: action.clone(),
                duration,
            }
        }
        ResolvedEffectKind::SpellRule {
            caster,
            spells,
            from,
            next,
            gives,
            ..
        } => VisibleEffect::SpellRule {
            handle,
            origin,
            caster: *caster,
            spells: (!spells.is_empty()).then(|| spells.clone()),
            from: *from,
            next: *next,
            gives: match gives {
                SpellGift::Trigger { step } => mtg_contracts::kir::SpellRuleGift::Trigger {
                    ability: ability_layers::spell_rule_trigger(
                        txn.face_definition(e.origin.face_key())?,
                        *step,
                    )?
                    .clone(),
                },
                SpellGift::CantBeCountered => mtg_contracts::kir::SpellRuleGift::CantBeCountered,
                SpellGift::TapPayment { keyword } => {
                    mtg_contracts::kir::SpellRuleGift::TapPayment { keyword: *keyword }
                }
            },
            duration,
        },
        ResolvedEffectKind::DamageCantBePrevented { kind } => {
            VisibleEffect::DamageCantBePrevented {
                handle,
                origin,
                kind: *kind,
                duration,
            }
        }
        ResolvedEffectKind::PlayPermission {
            zone,
            objects,
            filter,
            action,
            ..
        } => VisibleEffect::PlayPermission {
            handle,
            origin,
            targets: set_views(objects)?
                .into_iter()
                .map(|(_, view)| view)
                .collect(),
            zone: *zone,
            filter: filter.clone(),
            action: *action,
            duration,
        },
    })
}

#[cfg(feature = "testkit")]
fn visible_effects(txn: &RulesTxn, viewer: PlayerId) -> Result<Vec<VisibleEffect>, String> {
    txn.visible_effects_from(viewer, &txn.published_effect_keys())
}

fn visible_effects_from<
    H: for<'a> From<&'a publish::HandleId<b'e'>>,
    O: for<'a> From<&'a publish::StoredObjectHandle>,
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
    let a = txn.damage_application(tx, pair)?;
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
        EffectKey::IntrinsicProtectionFromQuality { .. } => DamageEffectKind::ProtectionFromQuality,
        EffectKey::ShieldCounter { .. } => DamageEffectKind::ShieldCounter,
        EffectKey::Delayed { .. } => return Err("non-damage effect in choice".into()),
        EffectKey::StaticAbility { source, ability } => match txn
            .live_damage_rule(source, ability)?
            .ok_or("missing static damage rule")?
            .1
        {
            mtg_contracts::kir::StaticRule::ModifyDamage { .. } => DamageEffectKind::ModifyDamage,
            mtg_contracts::kir::StaticRule::RedirectDamage { .. } => {
                DamageEffectKind::RedirectDamage
            }
            _ => DamageEffectKind::PreventDamage,
        },
        EffectKey::Resolved { id } => match txn
            .state
            .rules
            .effects
            .iter()
            .find(|e| e.id == id)
            .ok_or("missing applicable effect")?
            .kind
        {
            ResolvedEffectKind::PreventDamage { .. } => DamageEffectKind::PreventDamage,

            ResolvedEffectKind::PlayerKeywords { .. } => DamageEffectKind::ProtectionFromEverything,
            _ => return Err("non-damage effect in choice".into()),
        },
    };
    let origin = txn.effect_origin_view(viewer, &pair.effect)?;

    let label = match pair.effect {
        EffectKey::IntrinsicProtectionFromQuality { .. } => a
            .qualification
            .as_deref()
            .and_then(|q| q.quality.as_ref()?.protection_name())
            .map(|name| format!("Protection from {name}")),
        EffectKey::IntrinsicProtectionFromColor { color, .. } => {
            fixed_color_protection::color_name(color).map(|name| format!("Protection from {name}"))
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
                .map(|d| rooms::label(txn, facts.object.card, &d.name))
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
        effect_source: origin.source,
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
