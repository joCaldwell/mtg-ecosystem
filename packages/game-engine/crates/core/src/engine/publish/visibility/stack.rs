//! Stack entry and pending trigger projection.
use super::*;

impl RulesTxn {
    #[cfg(feature = "testkit")]
    #[inline]
    pub(crate) fn visible_pending_trigger(
        &self,
        viewer: PlayerId,
        id: TriggerId,
    ) -> Result<VisiblePendingTrigger, String> {
        visible_pending_trigger(self, viewer, id)
    }

    #[inline]
    pub(in crate::engine) fn visible_trigger_ability<
        O: for<'a> From<&'a publish::StoredObjectHandle>,
        E: for<'a> From<&'a HandleId<b'e'>>,
    >(
        &self,
        ability: EffectiveTriggerAbility,
        grantor: Option<&actions::GrantorFacts>,
        viewer: PlayerId,
    ) -> Result<VisibleTriggerAbility<O, E>, String> {
        visible_trigger_ability(self, ability, grantor, viewer)
    }

    #[inline]
    pub(crate) fn visible_stack(
        &self,
        viewer: PlayerId,
        index: usize,
    ) -> Result<VisibleStackEntry, String> {
        visible_stack(self, viewer, index)
    }

    #[inline]
    pub(super) fn project_stack_entry<
        H: for<'a> From<&'a HandleId<b's'>>,
        O: for<'a> From<&'a HandleId<b'o'>>,
        E: for<'a> From<&'a HandleId<b'e'>>,
    >(
        &self,
        viewer: PlayerId,
        index: usize,
    ) -> Result<VisibleStackEntry<H, O, E>, String> {
        project_stack_entry::<H, O, E>(self, viewer, index)
    }
}

#[cfg(feature = "testkit")]
fn visible_pending_trigger(
    txn: &RulesTxn,
    viewer: PlayerId,
    id: TriggerId,
) -> Result<VisiblePendingTrigger, String> {
    let trigger = txn
        .state
        .rules
        .pending_triggers
        .iter()
        .find(|t| t.id == id)
        .ok_or("missing pending trigger")?;
    let source = trigger
        .source
        .map(|source| -> Result<_, String> {
            Ok(VisibleTarget {
                legal: None,
                announced: trigger
                    .source_handles
                    .get(viewer.0 as usize)
                    .ok_or("missing trigger source reference")?
                    .into(),
                current: txn.handle_for(viewer, source).ok(),
            })
        })
        .transpose()?;
    let label = match trigger.ability {
        EffectiveTriggerAbility::Rule { ability } => Some(ability.label().into()),
        _ => txn.trigger_source_label(trigger.source_key, trigger.ability, trigger.own_grant()),
    };
    let named = match trigger.source {
        Some(source) if !matches!(trigger.ability, EffectiveTriggerAbility::FaceDown { .. }) => {
            let kept = trigger.source_facts.as_ref();
            let printed = matches!(trigger.ability, EffectiveTriggerAbility::Intrinsic { .. })
                && !source_face_down(txn, source, kept);
            ability_source(txn, source, kept, trigger.source_key, printed)?
        }
        _ => AbilitySource::default(),
    };
    Ok(VisiblePendingTrigger {
        label: label.map(std::borrow::Cow::into_owned),
        handle: txn
            .state
            .knowledge
            .visibility
            .get(viewer.0 as usize)
            .and_then(|k| k.trigger_handles.get(&id))
            .ok_or("missing trigger handle")?
            .clone(),
        source,
        oracle_id: named.oracle_id,
        source_name: named.name,
        ability: txn.visible_trigger_ability(
            trigger.ability,
            trigger.grantor.as_deref(),
            viewer,
        )?,
    })
}
/// CR 113.7a, 702.140e: the card that printed a merged permanent's ability;
/// none for a source that `kept` never saw merged.
fn component_oracle_id(
    txn: &RulesTxn,
    kept: Option<&ObjectBefore>,
    key: Option<copiable_identity::ValuesKey>,
) -> Result<Option<String>, String> {
    match (kept, key) {
        (Some(facts), Some(key)) if !facts.merged.is_empty() => txn.key_oracle_id(key),
        _ => Ok(None),
    }
}
/// CR 113.7a: a granted ability's grant as announced, with the handles its
/// record kept: a static's grantor, or the granting effect. Either may be
/// gone since.
fn announced_grant<
    O: for<'a> From<&'a publish::StoredObjectHandle>,
    E: for<'a> From<&'a HandleId<b'e'>>,
>(
    grant: ability_layers::GrantKey,
    record: Option<&actions::GrantorFacts>,
    viewer: PlayerId,
) -> Result<mtg_view::GrantedAbilityId<O, E>, String> {
    let seat = viewer.0 as usize;
    grant
        .try_map_handles(
            |_| match record {
                Some(actions::GrantorFacts::Object { handles, .. }) => handles
                    .get(seat)
                    .map(O::from)
                    .ok_or("missing announced grantor"),
                _ => Err("missing announced grantor"),
            },
            |_| match record {
                Some(actions::GrantorFacts::Effect { handles, .. }) => handles
                    .get(seat)
                    .map(E::from)
                    .ok_or("missing announced granting effect"),
                _ => Err("missing announced granting effect"),
            },
        )
        .map_err(Into::into)
}
fn visible_trigger_ability<
    O: for<'a> From<&'a publish::StoredObjectHandle>,
    E: for<'a> From<&'a HandleId<b'e'>>,
>(
    txn: &RulesTxn,
    ability: EffectiveTriggerAbility,
    grantor: Option<&actions::GrantorFacts>,
    viewer: PlayerId,
) -> Result<VisibleTriggerAbility<O, E>, String> {
    Ok(match ability {
        EffectiveTriggerAbility::Gained { gained: origin } => VisibleTriggerAbility::Gained {
            ability: origin.visible(txn)?,
        },
        EffectiveTriggerAbility::FaceDown { index, .. }
        | EffectiveTriggerAbility::Intrinsic { index } => {
            VisibleTriggerAbility::Intrinsic { index }
        }
        // CR 113.7a: the grantor as announced when it triggered; it may
        // have left since.
        // CR 113.7a: an effect's grant also names the installer each seat
        // was given as the effect began.
        EffectiveTriggerAbility::Granted { grant, .. } => VisibleTriggerAbility::Granted {
            grant: announced_grant(grant, grantor, viewer)?,
            installer: match (grant, grantor) {
                (ability_layers::GrantKey::Static { .. }, _) => None,
                (
                    ability_layers::GrantKey::Effect { .. },
                    Some(actions::GrantorFacts::Effect { installers, .. }),
                ) => Some(O::from(
                    installers
                        .get(viewer.0 as usize)
                        .ok_or("missing announced installer")?,
                )),
                _ => return Err("missing announced installer".into()),
            },
        },
        EffectiveTriggerAbility::Followup { creator, cursor } => {
            let row = txn.resolution_trigger_row(ResolutionTriggerKey { creator, cursor });
            if let Some((grant, index)) = row.and_then(|row| row.emblem()) {
                return Ok(VisibleTriggerAbility::Emblem {
                    label: txn.emblem_line(&grant, index)?.into(),
                });
            }
            let taken = row.into_iter().flat_map(|row| row.taken());
            let about = taken
                .flat_map(|taken| taken.live(txn))
                .filter_map(|object| txn.object_handle_id(viewer, object).ok())
                .map(O::from)
                .collect();
            VisibleTriggerAbility::Followup { about }
        }
        EffectiveTriggerAbility::Rule { ability } => VisibleTriggerAbility::Rule {
            label: ability.label().into(),
        },
        EffectiveTriggerAbility::Emblem { emblem, index } => VisibleTriggerAbility::Emblem {
            label: txn.emblem_line(&emblem, index)?.into(),
        },
    })
}

fn visible_stack(
    txn: &RulesTxn,
    viewer: PlayerId,
    index: usize,
) -> Result<VisibleStackEntry, String> {
    txn.project_stack_entry(viewer, index)
}

type StackIdentity<H, O, E> = (
    Option<O>,
    Option<VisibleAbility<H, O, E>>,
    Option<VisibleTriggered<H, O, E>>,
    bool,
);

/// How a stack item names its ability's source; nothing for a spell or a
/// sourceless ability.
#[derive(Default)]
pub(in crate::engine) struct AbilitySource {
    pub(in crate::engine) oracle_id: Option<String>,
    /// The source's own card, when the ability is another card's.
    pub(in crate::engine) source_oracle_id: Option<String>,
    /// A token source's name, when no printed card names it.
    pub(in crate::engine) name: Option<String>,
    /// The creator of the token whose values gave `name`.
    pub(in crate::engine) creator_oracle_id: Option<String>,
}

pub(in crate::engine) fn stack_ability_source(
    txn: &RulesTxn,
    instance: &StackInstance,
) -> Result<AbilitySource, String> {
    let Some(source) = instance.source.filter(|_| !instance.kind.is_spell()) else {
        return Ok(AbilitySource::default());
    };
    let kept = instance.source_facts.as_ref();
    let printed = match instance.kind {
        // The announced object handle identifies the source even after CR 708.9.
        StackKind::Triggered {
            ability: EffectiveTriggerAbility::FaceDown { .. },
            ..
        } => return Ok(AbilitySource::default()),
        StackKind::Triggered {
            ability: EffectiveTriggerAbility::Intrinsic { .. },
            ..
        } => !source_face_down(txn, source, kept),
        StackKind::Activated {
            ability: ActivatedAbilityIdentity::Printed { .. },
            ..
        } => true,
        _ => false,
    };
    let named = ability_source(txn, source, kept, instance.source_key, printed)?;
    // CR 708.2: a source turned face down since it was activated keeps older
    // facts, and is not named.
    Ok(match borrowing_key(txn, instance)? {
        Some(own) if !txn.is_face_down(source) => AbilitySource {
            oracle_id: named.oracle_id,
            ..key_source(txn, own)?
        },
        _ => named,
    })
}

/// The card a stack item is named by, as its row shows it; none for a rule's
/// own ability, The Ring, a token no card names, or a triggered ability
/// whose source is face down.
pub(in crate::engine) fn stack_card(
    txn: &RulesTxn,
    instance: &StackInstance,
) -> Result<Option<String>, String> {
    let emblem = match instance.kind {
        StackKind::Triggered { ability, .. } => ability.emblem_origin(txn),
        _ => None,
    };
    let card = match (emblem, instance.source) {
        (Some((emblem, _)), _) => match emblem.source.face() {
            Some(face) => txn.key_oracle_id(face)?,
            None => None,
        },
        (None, Some(source)) if instance.kind.is_spell() => {
            Some(txn.kept_ability_oracle_id(source, instance.source_facts.as_ref())?)
        }
        _ => stack_ability_source(txn, instance)?.oracle_id,
    };
    Ok(card.filter(|card| !card.is_empty()))
}

/// CR 708.2: whether `source` is face down, now or as `kept` last saw it.
fn source_face_down(txn: &RulesTxn, source: ObjectId, kept: Option<&ObjectBefore>) -> bool {
    txn.is_face_down(source) || kept.is_some_and(|facts| facts.face_down.is_some())
}

/// CR 113.7a, 707.9a: a `printed` ability names the card, or the token, whose
/// values `key` it is printed on; any other names what its source is, or was
/// last known as.
fn ability_source(
    txn: &RulesTxn,
    source: ObjectId,
    kept: Option<&ObjectBefore>,
    key: Option<copiable_identity::ValuesKey>,
    printed: bool,
) -> Result<AbilitySource, String> {
    if printed {
        let key = key.ok_or("this ability has no values key")?;
        let named = match source_face_down(txn, source, kept) {
            true => AbilitySource::default(),
            false => key_source(txn, key)?,
        };
        return Ok(AbilitySource {
            oracle_id: Some(txn.key_oracle_id(key)?.unwrap_or_default()),
            source_oracle_id: None,
            ..named
        });
    }
    let oracle_id = match component_oracle_id(txn, kept, key)? {
        Some(oracle_id) => oracle_id,
        None => txn.kept_ability_oracle_id(source, kept)?,
    };
    let name = txn.visible_ability_source_name(&oracle_id, source, kept)?;
    Ok(AbilitySource {
        // CR 708.2: only values that name a token name its creator.
        creator_oracle_id: match name {
            Some(_) => txn.source_creator_oracle_id(source, kept)?,
            None => None,
        },
        name: name.map(str::to_owned),
        source_oracle_id: None,
        oracle_id: Some(oracle_id),
    })
}

/// CR 111.4, 113.7a: the source `key` names: its card, or the name and the
/// creator of a token no card names.
pub(in crate::engine) fn key_source(
    txn: &RulesTxn,
    key: copiable_identity::ValuesKey,
) -> Result<AbilitySource, String> {
    let source_oracle_id = txn.key_oracle_id(key)?;
    let name = &txn.face_definition(key)?.name;
    Ok(match txn.state.rules.tokens.get(&key.card()) {
        Some(token) if source_oracle_id.is_none() && !name.is_empty() => AbilitySource {
            name: Some(name.clone()),
            creator_oracle_id: txn.token_creator_oracle_id(token)?,
            ..Default::default()
        },
        _ => AbilitySource {
            source_oracle_id,
            ..Default::default()
        },
    })
}

/// CR 113.7a, 113.10, 608.2h: the values the source of a printed ability was
/// last known by, when another card lent it the ability. A merged permanent
/// is its topmost component, and has every component's abilities as its own
/// (CR 702.140e, 731.2a); face-down values name nothing (CR 708.2).
pub(in crate::engine) fn borrowing_key(
    txn: &RulesTxn,
    instance: &StackInstance,
) -> Result<Option<copiable_identity::ValuesKey>, String> {
    let (
        StackKind::Activated {
            ability: ActivatedAbilityIdentity::Printed { .. },
            ..
        },
        Some(facts),
    ) = (&instance.kind, &instance.source_facts)
    else {
        return Ok(None);
    };
    let values = txn.copiable_values(facts.view())?;
    let lent = instance.program_key()?;
    if values.has_values(lent) || facts.merged.iter().any(|part| part.card == lent.card()) {
        return Ok(None);
    }
    let card = txn.copied_oracle_id(&values)?;
    let same_card = card.is_some() && card == txn.key_oracle_id(lent)?;
    Ok(values.naming_key().filter(|_| !same_card))
}

/// CR 603.2: a trigger's event operands, as this viewer may read them.
pub(in crate::engine::publish) fn event_reads<
    H: for<'a> From<&'a HandleId<b's'>>,
    O: for<'a> From<&'a HandleId<b'o'>>,
>(
    txn: &RulesTxn,
    viewer: PlayerId,
    instance: &StackInstance,
) -> Vec<TriggerEventRead<H, O>> {
    match (instance.declaration.bound.as_deref(), &instance.kind) {
        (
            Some(publish::StackBound::Trigger(reads)),
            StackKind::Triggered {
                witness, binding, ..
            },
        ) => reads.project(txn, viewer, witness, binding),
        _ => vec![],
    }
}

/// CR 602.2a, 603.3: the viewer's stack identity is available before targets and costs are chosen.
pub(in crate::engine::publish) fn stack_identity<
    H: for<'a> From<&'a HandleId<b's'>>,
    O: for<'a> From<&'a HandleId<b'o'>>,
    E: for<'a> From<&'a HandleId<b'e'>>,
>(
    txn: &RulesTxn,
    viewer: PlayerId,
    instance: &StackInstance,
) -> Result<StackIdentity<H, O, E>, String> {
    let AbilitySource {
        oracle_id,
        source_oracle_id,
        name: source_name,
        creator_oracle_id,
    } = stack_ability_source(txn, instance)?;
    let (spell, ability, triggered) = match &instance.kind {
        StackKind::Body { .. } => return Err("a body is not on the stack".into()),
        StackKind::Spell => (
            Some(
                txn.object_handle_id(viewer, instance.source_id()?)
                    .map(O::from)?,
            ),
            None,
            None,
        ),
        StackKind::Triggered {
            ability,
            source_handles,
            grantor,
            ..
        } => (
            None,
            None,
            Some(VisibleTriggered {
                handle: H::from(txn.stack_handle_id(viewer, instance.id)?),
                source: instance
                    .source
                    .map(|source| -> Result<_, String> {
                        Ok(VisibleTarget {
                            legal: None,
                            announced: source_handles
                                .get(viewer.0 as usize)
                                .ok_or("missing triggered source reference")?
                                .into(),
                            current: txn.object_handle_id(viewer, source).map(O::from).ok(),
                        })
                    })
                    .transpose()?,
                oracle_id,
                source_name,
                creator_oracle_id,
                ability: txn.visible_trigger_ability(*ability, grantor.as_deref(), viewer)?,
                text: txn.stack_ability_line(instance).map(Into::into),
            }),
        ),
        StackKind::Activated {
            ability,
            source_handles,
            grantor,
            ..
        } => (
            None,
            Some(VisibleAbility {
                handle: H::from(txn.stack_handle_id(viewer, instance.id)?),
                source: VisibleTarget {
                    legal: None,
                    announced: source_handles
                        .get(viewer.0 as usize)
                        .ok_or("missing announced ability source")?
                        .into(),
                    current: txn
                        .object_handle_id(viewer, instance.source_id()?)
                        .map(O::from)
                        .ok(),
                },
                oracle_id: oracle_id.ok_or("this ability has no source")?,
                source_oracle_id,
                source_name,
                creator_oracle_id,
                // CR 113.7a: the grantor as announced; it may have left.
                ability: match ability {
                    ActivatedAbilityIdentity::Printed { index } => {
                        ActivatedAbilityIdentity::Printed { index: *index }
                    }
                    ActivatedAbilityIdentity::Granted { grant } => {
                        ActivatedAbilityIdentity::Granted {
                            grant: announced_grant(
                                *grant,
                                grantor.as_deref().map(|record| &record.grantor),
                                viewer,
                            )?,
                        }
                    }
                    ActivatedAbilityIdentity::Exception {
                        static_index,
                        exception_index,
                    } => ActivatedAbilityIdentity::Exception {
                        static_index: *static_index,
                        exception_index: *exception_index,
                    },
                    ActivatedAbilityIdentity::Gained { .. } => {
                        return Err("a stack item holds a gained ability".into());
                    }
                },
                text: txn.stack_ability_line(instance).map(Into::into),
            }),
            None,
        ),
    };
    // CR 707.10: neither spell nor ability copies are cast or activated.
    let copy = txn.is_spell_copy(instance) || instance.copy_of.is_some();
    Ok((spell, ability, triggered, copy))
}

/// CR 601.2c, 700.2c-d: the targets of each of `modes` announced modes, as
/// references to the rows every seat's entry already lists.
fn mode_targets(
    txn: &RulesTxn,
    instance: &StackInstance,
    modes: usize,
) -> Result<Vec<Vec<StackTargetRef>>, String> {
    let mut rows = vec![vec![]; modes];
    let count = txn.bound_target_count(instance);
    if modes == 0 || count == 0 {
        return Ok(rows);
    }
    for (spec, route, index) in choices::target_bindings(txn.program_for(instance)?, count)? {
        let list = match route {
            TargetRoute::Player => StackTargetList::PlayerTargets,
            TargetRoute::Entity => StackTargetList::EntityTargets,
            TargetRoute::Stack => StackTargetList::StackTargets,
            TargetRoute::StackOrBattlefield if !instance.stack_targets.is_empty() => {
                StackTargetList::StackTargets
            }
            TargetRoute::Object | TargetRoute::StackOrBattlefield => StackTargetList::Targets,
        };
        spec.mode
            .and_then(|mode| rows.get_mut(usize::from(mode)))
            .ok_or("modal target without its announced mode")?
            .push(StackTargetRef {
                list,
                index: index as u32,
            });
    }
    Ok(rows)
}

/// CR 707.10: how many copies `entry` makes when a count it reads says so.
fn copies(txn: &RulesTxn, entry: &StackInstance) -> Result<Option<Quantity>, String> {
    use mtg_contracts::kir::Verb;
    if entry.kind.is_spell() || !txn.stack_entry_complete(entry) {
        return Ok(None);
    }
    let instructions = &txn.program_for(entry)?.instructions;
    let count = instructions.iter().find_map(|step| match step {
        Instruction::Kernel {
            node: mtg_contracts::kir::Node::Do(Verb::CopyStackObject { count, .. }),
            ..
        } => Some(count),
        Instruction::Kernel { .. } => None,
    });
    match count {
        Some(count) if count.as_fixed().is_none() => {
            txn.announcement_amount(entry, count).map(Some)
        }
        _ => Ok(None),
    }
}

fn project_stack_entry<
    H: for<'a> From<&'a HandleId<b's'>>,
    O: for<'a> From<&'a HandleId<b'o'>>,
    E: for<'a> From<&'a HandleId<b'e'>>,
>(
    txn: &RulesTxn,
    viewer: PlayerId,
    index: usize,
) -> Result<VisibleStackEntry<H, O, E>, String> {
    let instance = txn
        .state
        .rules
        .stack
        .get(index)
        .ok_or("missing stack projection row")?;
    let announced = instance
        .announced_targets
        .get(viewer.0 as usize)
        .ok_or("missing announcement viewer")?;
    // CR 608.2b. Reuse the resolution predicates, keeping presence separate
    // from legality. Mixed announcements interleave two dense columns.
    let (mut stack_legal, mut entity_legal) = (Vec::new(), Vec::new());
    if !instance.stack_targets.is_empty() || !instance.entity_targets.is_empty() {
        let bindings =
            choices::target_bindings(txn.program_for(instance)?, txn.bound_target_count(instance))?;
        for ((_, route, _), legal) in bindings.zip(txn.announced_target_legality(instance)?) {
            if matches!(route, TargetRoute::Stack | TargetRoute::StackOrBattlefield) {
                stack_legal.push(legal);
            } else {
                entity_legal.push(legal);
            }
        }
    }
    let targets = instance
        .targets
        .iter()
        .enumerate()
        .map(|(slot, target)| {
            Ok(VisibleTarget {
                legal: Some(txn.object_target_legal(instance, slot, *target)?),
                announced: announced
                    .get(slot)
                    .ok_or("missing announced target handle")?
                    .into(),
                current: txn.object_handle_id(viewer, *target).map(O::from).ok(),
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    let (spell, ability, triggered, copy) = stack_identity(txn, viewer, instance)?;
    let stack_targets = instance
        .stack_targets
        .iter()
        .enumerate()
        .map(|(slot, target)| {
            Ok(VisibleStackTarget {
                legal: *stack_legal
                    .get(slot)
                    .ok_or("missing stack target legality")?,
                announced: H::from(
                    instance
                        .announced_stack_targets
                        .get(viewer.0 as usize)
                        .and_then(|entries| entries.get(slot))
                        .ok_or("missing announced stack target")?,
                ),
                current: txn.stack_handle_id(viewer, *target).ok().map(H::from),
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    let entity_targets = instance
        .entity_targets
        .iter()
        .enumerate()
        .map(|(slot, target)| match target {
            TargetEntity::Player { player } => Ok(VisibleEntityTarget::Player { player: *player }),
            TargetEntity::Object { object } => Ok(VisibleEntityTarget::Object {
                object: VisibleTarget {
                    legal: Some(
                        *entity_legal
                            .get(slot)
                            .ok_or("missing entity target legality")?,
                    ),
                    announced: instance
                        .announced_entity_targets
                        .get(viewer.0 as usize)
                        .and_then(|row| row.get(slot))
                        .and_then(Option::as_ref)
                        .ok_or("missing entity announcement")?
                        .into(),
                    current: txn.object_handle_id(viewer, *object).map(O::from).ok(),
                },
            }),
        })
        .collect::<Result<Vec<_>, String>>()?;
    let (chosen_modes, chosen_mode_labels) = txn.announced_modes(instance)?.unzip();
    let mode_targets = mode_targets(txn, instance, chosen_modes.as_ref().map_or(0, Vec::len))?;
    let paid_costs = paid_costs::project(txn, viewer, instance)?;
    let (tax, cost_changes) = instance
        .payment
        .lock
        .as_ref()
        .map(|lock| {
            let (increases, changes) = lock.reasons();
            let tax = (*increases != Quantity::zero()).then(|| increases.clone());
            let rows = changes
                .iter()
                .map(|row| VisibleCostChange {
                    source: row.handles[viewer.0 as usize].as_ref().map(O::from),
                    gone: txn.current(row.source).is_err(),
                    label: mtg_view::spell_cost_change_label(&row.change),
                })
                .collect();
            (tax, rows)
        })
        .unwrap_or_default();
    Ok(VisibleStackEntry {
        bound: instance
            .declaration
            .bound
            .as_deref()
            .and_then(publish::StackBound::payment)
            .and_then(|bound| bound.project(txn, viewer, instance)),
        event_reads: event_reads(txn, viewer, instance),
        base_cost: costs::stack_base_cost(txn, instance)?,
        cost_changes,
        tax,
        paid_costs,
        mode_mask: chosen_modes
            .as_ref()
            .map(|modes| modes.iter().fold(0, |mask, &index| mask | (1 << index))),
        chosen_modes,
        chosen_mode_labels: chosen_mode_labels.unwrap_or_default(),
        mode_targets,
        declared: decision_context::declared_options(txn, instance)?,
        // CR 708.4: a face-down spell asks for nothing its hidden face prints.
        terms: (instance.kind.is_spell()
            && instance.payment.lock.is_some()
            && !txn.stack_entry_complete(instance))
        .then(|| match txn.is_face_down(instance.source_id()?) {
            true => Ok(vec![]),
            false => txn.spell_cost_terms(instance),
        })
        .transpose()?,
        x: instance.declaration.x.clone(),
        copies: copies(txn, instance)?,
        divided: instance.declaration.divided.clone(),
        hybrid_colors: instance.declaration.hybrid.clone(),
        mana_value: (instance.kind.is_spell()
            && !txn.is_face_down(instance.source_id()?)
            && (instance.declaration.x.is_some()
                || txn
                    .physical_definition(instance.source_id()?.card)?
                    .back_face
                    .is_some()))
        .then(|| txn.stack_mana_value(instance))
        .transpose()?,
        triggered,
        entity_targets,
        handle: { Some(H::from(txn.stack_handle_id(viewer, instance.id)?)) },
        stack_targets,
        spell,
        ability,
        player_targets: instance.player_targets.clone(),
        controller: instance.controller,
        cast_complete: txn.stack_entry_complete(instance),
        copy,
        flashback: casting::cast_with_flashback(txn, instance),
        permission_oracle_id: if instance.kind.is_spell() && !copy {
            casting::permission_oracle_id(
                txn,
                instance.permission(),
                Some(instance.source_id()?.card),
            )
        } else {
            None
        },
        cant_be_countered: txn.spell_cannot_be_countered(instance)?,
        targets,
    })
}
