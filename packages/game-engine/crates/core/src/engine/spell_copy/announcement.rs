//! Freezing, storing, and validating announced spell/ability target tuples.
use std::collections::BTreeSet;

use mtg_contracts::{SpellProgram, TargetDomain, TargetSpec};

use super::targets::{distinct_slots, target_spec_at};
use super::{AnnouncedTarget, SpellAnnouncement, updates_for};
use crate::engine::{
    Candidate, CastOccurrence, ChosenOption, ObjectId, PlayerId, Rules, RulesTxn, StackId,
    StackInstance, TargetEntity, TargetRoute, Zone, cast, choices, costs, division, last_known,
    optional_costs, publish, state,
};

impl RulesTxn {
    #[inline]
    pub(in crate::engine) fn freeze_spell_announcement(
        &self,
        entry: &StackInstance,
    ) -> Result<SpellAnnouncement, String> {
        freeze_spell_announcement(self, entry)
    }

    #[inline]
    pub(in crate::engine) fn validate_frozen_announcement(
        &self,
        cast: &CastOccurrence,
        needed: bool,
    ) -> Result<bool, String> {
        validate_frozen_announcement(self, cast, needed)
    }

    #[inline]
    pub(super) fn valid_target_tuple(
        &self,
        program: &SpellProgram,
        announcement: &SpellAnnouncement,
        original: Option<PlayerId>,
        upper_stack: StackId,
    ) -> bool {
        valid_target_tuple(self, program, announcement, original, upper_stack)
    }

    #[inline]
    pub(super) fn valid_tuple_target(
        &self,
        target: &AnnouncedTarget,
        spec: &TargetSpec,
        upper_stack: StackId,
        mixed_entities: bool,
    ) -> bool {
        valid_tuple_target(self, target, spec, upper_stack, mixed_entities)
    }
}

pub fn freeze_spell_announcement(
    txn: &RulesTxn,
    entry: &StackInstance,
) -> Result<SpellAnnouncement, String> {
    let program = txn.program_for(entry)?;
    let targets = freeze_target_tuple(entry, program)?;
    let paid = txn.copied_payment(entry)?;
    // An original that could announce none of its card's options has no list.
    let options = match &entry.declaration.options {
        Some(rows) => Some(rows.iter().map(ChosenOption::without_picks).collect()),
        None if entry.kind.is_spell() => {
            let named = optional_costs::nameable_options(txn.stack_definition(entry)?, &[]);
            (!named.is_empty()).then(Vec::new)
        }
        None => None,
    };
    // What paid for an option isn't copied, nor what was read from it.
    let bound =
        (entry.declaration.bound.clone()).filter(|_| !entry.kind.is_spell() || !paid.is_empty());
    Ok(SpellAnnouncement {
        declaration: cast::Declaration {
            // CR 707.10: a copy refers to the object the original paid.
            paid,
            options,
            bound,
            hybrid: costs::copied_hybrid(txn, entry)?,
            ..entry.declaration.clone()
        },
        targets,
    })
}

/// CR 601.2c, 707.10: the selected program orders occurrences. Storage
/// columns keep their own offsets and do not determine printed order.
pub fn freeze_target_tuple(
    entry: &StackInstance,
    program: &SpellProgram,
) -> Result<Vec<AnnouncedTarget>, String> {
    check_tuple_domains(program)?;
    fn handles<T: Clone>(rows: &[Vec<T>], slot: usize) -> Result<Vec<T>, String> {
        if rows.len() != 4 {
            return Err("missing announced target handles".into());
        }
        rows.iter()
            .map(|row| {
                row.get(slot)
                    .cloned()
                    .ok_or_else(|| "missing target slot handle".into())
            })
            .collect()
    }
    fn at<T: Copy>(column: &[T], index: usize) -> Result<T, String> {
        column
            .get(index)
            .copied()
            .ok_or_else(|| "missing announced target column".into())
    }
    let count = entry.targets.len()
        + entry.player_targets.len()
        + entry.entity_targets.len()
        + entry.stack_targets.len();
    let mut targets = Vec::with_capacity(count);
    for (_, column, index) in choices::target_bindings(program, count)? {
        let target = match (column, entry.stack_targets.is_empty()) {
            (TargetRoute::StackOrBattlefield, false) | (TargetRoute::Stack, _) => {
                AnnouncedTarget::Stack {
                    stack: at(&entry.stack_targets, index)?,
                    handles: handles(&entry.announced_stack_targets, index)?,
                }
            }
            (TargetRoute::Entity, _) => AnnouncedTarget::Entity {
                entity: at(&entry.entity_targets, index)?,
                handles: handles(&entry.announced_entity_targets, index)?,
            },
            (TargetRoute::Player, _) => AnnouncedTarget::Player {
                player: at(&entry.player_targets, index)?,
            },
            (TargetRoute::StackOrBattlefield, true) | (TargetRoute::Object, _) => {
                AnnouncedTarget::Object {
                    object: at(&entry.targets, index)?,
                    handles: handles(&entry.announced_targets, index)?,
                }
            }
        };
        targets.push(target);
    }
    if targets.len() != count {
        return Err("unexpected announced target column".into());
    }
    Ok(targets)
}

/// CR 400.7, 608.2b: an announced target may have left its zone. Check
/// identities and viewer handles for live rows without reapplying filters.
pub(in crate::engine) fn validate_mixed_tuple(
    txn: &RulesTxn,
    entry: &StackInstance,
    program: &SpellProgram,
) -> Result<(), String> {
    let count = txn.bound_target_count(entry);
    let targets = freeze_target_tuple(entry, program)?;
    let limit = if entry.target_update.is_some() {
        StackId(txn.state.rules.next_stack_id)
    } else {
        entry.id
    };
    for (i, target) in targets.iter().enumerate() {
        let spec = target_spec_at(program, i, count).ok_or("missing mixed target specification")?;
        if !txn.valid_tuple_target(target, spec, limit, true) {
            return Err("snapshot mixed target slot invariant".into());
        }
        match target {
            AnnouncedTarget::Entity {
                entity: TargetEntity::Object { object },
                handles,
            } => {
                if txn.current(*object).is_ok_and(|live| {
                    let graveyard = spec.route() == Some(TargetRoute::Object)
                        && !spec.domain.is_battlefield_permanent();
                    if graveyard {
                        !matches!(live.zone, Zone::Graveyard { .. })
                    } else {
                        live.zone != Zone::Battlefield
                    }
                }) || handles.iter().enumerate().any(|(v, h)| {
                    txn.object_handle_id(PlayerId(v as u8), *object)
                        .ok()
                        .is_some_and(|actual| Some(actual) != h.as_ref())
                }) {
                    return Err("snapshot mixed entity target handle invariant".into());
                }
            }
            AnnouncedTarget::Stack { stack, handles }
                if *stack == entry.id
                    || (txn.state.rules.stack.iter().any(|row| row.id == *stack)
                        && handles.iter().enumerate().any(|(v, h)| {
                            txn.stack_handle_id(PlayerId(v as u8), *stack).ok() != Some(h)
                        })) =>
            {
                return Err("snapshot mixed stack target handle invariant".into());
            }
            _ => {}
        }
    }
    Ok(())
}

pub(super) fn check_tuple_domains(program: &SpellProgram) -> Result<(), String> {
    if program
        .targets
        .iter()
        .any(|spec| matches!(spec.domain, TargetDomain::PlayerGraveyardCards { .. }))
    {
        return Err("retarget:dependent_target_domain".into());
    }
    Ok(())
}

pub(super) fn write_target_tuple(entry: &mut StackInstance, targets: &[AnnouncedTarget]) {
    entry.targets.clear();
    entry.announced_targets = vec![vec![]; 4];
    entry.player_targets.clear();
    entry.entity_targets.clear();
    entry.announced_entity_targets.clear();
    entry.stack_targets.clear();
    entry.announced_stack_targets.clear();
    for target in targets {
        target.apply(entry);
    }
}

fn validate_frozen_announcement(
    txn: &RulesTxn,
    cast: &CastOccurrence,
    needed: bool,
) -> Result<bool, String> {
    let Some(announcement) = &cast.announcement else {
        return Ok(!needed);
    };
    let declared = &announcement.declaration;
    if !needed || declared.x != cast.x {
        return Ok(false);
    }
    let Some(receipt) = txn.state.rules.history.cast(cast.stack_id) else {
        return Ok(false);
    };
    if receipt.announcement_sha256.as_ref() != Some(&mtg_contracts::digest(announcement)?) {
        return Ok(false);
    }
    if let Some(live) = txn
        .state
        .rules
        .stack
        .iter()
        .find(|entry| entry.id == cast.stack_id)
    {
        let original = updates_for(txn, cast.stack_id)
            .next()
            .map(|(_, update)| Ok(update.before.clone()))
            .unwrap_or_else(|| txn.freeze_spell_announcement(live))?;
        return Ok(live.source == Some(cast.spell.object) && original == *announcement);
    }
    let definition = txn.fact_definition(&cast.spell)?;
    let program = state::spell_program(definition, declared.modes, declared.chosen())?;
    let mana_value = definition
        .characteristics
        .stack_mana_value(declared.x.as_ref());
    // The cast's own record adds the option that opened its zone, which a
    // copy never announces.
    let announced = (receipt.paid_costs.iter()).filter(|row| {
        (row.option.resolve(definition)).is_none_or(|option| option.opens.is_empty())
    });
    if mana_value != receipt.mana_value
        || declared.x.is_some() != definition.cost_announces_x()
        || declared.modes.is_some() != definition.modal_spell.is_some()
        || !announced.eq(declared.chosen())
        || !txn.valid_copied_payment(definition, cast.caster, &declared.paid)?
    {
        return Ok(false);
    }
    let expected = match (declared.paid.as_slice(), definition.printed_cost_object()) {
        ([paid], Some(cost)) => paid.bound_reads(
            txn,
            program,
            mtg_contracts::kir::Context::Spell,
            cost.action,
        )?,
        _ => None,
    };
    publish::StackBound::validate(
        txn,
        declared.bound.as_deref(),
        expected.map(|reads| publish::StackBound::Payment(*reads)),
    )?;
    last_known::validate_paid(txn, &declared.convoked_by)?;
    let objects = announcement
        .targets
        .iter()
        .filter_map(|target| match target.candidate() {
            Candidate::Object { object } => Some(object),
            _ => None,
        })
        .collect::<BTreeSet<_>>();
    Ok(objects.into_iter().eq(cast.targets.iter().copied())
        && txn.valid_target_tuple(program, announcement, Some(cast.caster), cast.stack_id))
}

pub fn valid_target_tuple(
    txn: &RulesTxn,
    program: &SpellProgram,
    announcement: &SpellAnnouncement,
    original: Option<PlayerId>,
    upper_stack: StackId,
) -> bool {
    let targets = &announcement.targets;
    let count = targets.len();
    let count_valid = program
        .target_count_bounds(u32::MAX, announcement.declaration.x.as_ref())
        .is_some_and(|(min, max)| (min as usize..=max as usize).contains(&count));
    check_tuple_domains(program).is_ok()
        && count_valid
        && division::valid_target_players(
            program,
            count,
            &announcement.declaration.target_players,
            original,
        )
        && targets.iter().enumerate().all(|(slot, target)| {
            let Some(spec) = target_spec_at(program, slot, count) else {
                return false;
            };
            txn.valid_tuple_target(
                target,
                spec,
                upper_stack,
                program.uses_mixed_entity_targets(),
            ) && targets[..slot].iter().enumerate().all(|(other, prior)| {
                !distinct_slots(program, slot, other) || target.candidate() != prior.candidate()
            })
        })
}

fn valid_tuple_target(
    txn: &RulesTxn,
    target: &AnnouncedTarget,
    spec: &TargetSpec,
    upper_stack: StackId,
    mixed_entities: bool,
) -> bool {
    let route = spec.route();
    let known_object = |object: ObjectId| txn.state.rules.cards.contains_key(&object.card);
    match target {
        AnnouncedTarget::Object { object, handles } => {
            !mixed_entities
                && matches!(
                    route,
                    Some(TargetRoute::Object | TargetRoute::StackOrBattlefield)
                )
                && handles.len() == 4
                && known_object(*object)
        }
        AnnouncedTarget::Player { player } => {
            !mixed_entities && route == Some(TargetRoute::Player) && player.0 < 4
        }
        AnnouncedTarget::Entity { entity, handles } => {
            let damage = route == Some(TargetRoute::Entity);
            handles.len() == 4
                && match *entity {
                    TargetEntity::Player { player } => {
                        (damage || mixed_entities && route == Some(TargetRoute::Player))
                            && player.0 < 4
                            && handles.iter().all(Option::is_none)
                    }
                    TargetEntity::Object { object } => {
                        (damage || mixed_entities && route == Some(TargetRoute::Object))
                            && known_object(object)
                            && handles.iter().all(Option::is_some)
                    }
                }
        }
        AnnouncedTarget::Stack { stack, handles } => {
            matches!(
                route,
                Some(TargetRoute::Stack | TargetRoute::StackOrBattlefield)
            ) && *stack < upper_stack
                && handles.len() == 4
        }
    }
}

/// CR 601.2c, 603.3d: validated picks retain the announcing viewer handles.
pub(in crate::engine) fn store_entity_tuple(txn: &mut RulesTxn, id: StackId) -> Result<(), String> {
    let input = txn
        .rules_mut()
        .pending
        .take()
        .ok_or("missing target input")?;
    txn.validate_pending(&input)?;
    let picks = input.rows()?;
    let routes: Vec<_> = choices::target_bindings(txn.program()?, picks.len())?
        .map(|(_, column, _)| column)
        .collect();
    if routes.len() != picks.len() {
        return Err("missing target occurrence".into());
    }
    let tuple = routes
        .into_iter()
        .zip(picks)
        .map(|(route, candidate)| capture_target(txn, route, candidate))
        .collect::<Result<Vec<_>, _>>()?;
    let entry = txn
        .rules_mut()
        .stack
        .last_mut()
        .filter(|e| e.id == id)
        .ok_or("missing invocation")?;
    write_target_tuple(entry, &tuple);
    Ok(())
}

pub(super) fn capture_target(
    txn: &mut RulesTxn,
    route: TargetRoute,
    candidate: &Candidate<Rules>,
) -> Result<AnnouncedTarget, String> {
    match (route, candidate) {
        (TargetRoute::Player, Candidate::Player { player }) => {
            Ok(AnnouncedTarget::Player { player: *player })
        }
        (TargetRoute::Entity, Candidate::Player { player }) => Ok(AnnouncedTarget::Entity {
            entity: TargetEntity::Player { player: *player },
            handles: vec![None; 4],
        }),
        (TargetRoute::Entity, Candidate::Object { object }) => Ok(AnnouncedTarget::Entity {
            entity: TargetEntity::Object { object: *object },
            handles: txn
                .capture_trigger_source_handles(*object)?
                .into_iter()
                .map(Some)
                .collect(),
        }),
        (TargetRoute::Object | TargetRoute::StackOrBattlefield, Candidate::Object { object }) => {
            Ok(AnnouncedTarget::Object {
                object: *object,
                handles: txn.capture_trigger_source_handles(*object)?,
            })
        }
        (TargetRoute::Stack | TargetRoute::StackOrBattlefield, Candidate::Stack { stack }) => {
            Ok(AnnouncedTarget::Stack {
                stack: *stack,
                handles: (0..4)
                    .map(|p| txn.stack_handle_id(PlayerId(p), *stack).cloned())
                    .collect::<Result<_, _>>()?,
            })
        }
        _ => Err("invalid target candidate".into()),
    }
}
