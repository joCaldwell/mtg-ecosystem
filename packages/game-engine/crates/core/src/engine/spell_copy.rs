//! CR 111.13, 601.2, 608.2h, 702.144, 704.5d/e, 707.9b/f, 707.10/10f.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use mtg_contracts::kir::{Ref, RetargetMode, Verb};
use tokens::TokenTemplate;

mod retarget;
use retarget::updates_for;
pub use retarget::{TargetUpdate, TargetUpdateId};
pub(super) use retarget::{
    valid_target_update, validate_live_target_update, validate_target_occurrence,
};

/// CR 707.10: whether a trigger copies the spell of its event, so its
/// witness freezes that spell's announcement.
pub(super) fn freezes_announcement(definition: &TriggeredAbility) -> bool {
    definition.programs().any(copies_event_spell)
}

pub(super) fn copies_event_spell(program: &SpellProgram) -> bool {
    program
        .instructions
        .iter()
        .any(|Instruction::Kernel { node, .. }| {
            let mut copies = false;
            mtg_contracts::kir::visit_verbs(node, &mut |verb| {
                copies |= matches!(
                    verb,
                    Verb::CopyStackObject {
                        what: Ref::EventStackObject,
                        ..
                    }
                );
            });
            copies
        })
}

/// The choices copied under CR 707.10, including the object a resolution
/// can read from the original sacrifice cost. Cast and mana receipts belong
/// to the original invocation.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SpellAnnouncement {
    mode_mask: Option<u8>,
    x: Option<Quantity>,
    costs: Option<Vec<CastOptionKey>>,
    hybrid: Vec<HybridPayment>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    paid: Vec<chosen_cost::PaidObject>,
    /// CR 702.51c: a copy was convoked by the original's creatures.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) convoked_by: Vec<PaidPermanent>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(in crate::engine) bound: Option<Box<publish::PaymentReads>>,
    pub targets: Vec<AnnouncedTarget>,
    /// CR 601.2c, 707.10: a per-player pick's player for each target.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    target_players: Vec<PlayerId>,
    /// CR 707.10, 115.7f: the copy keeps the original's division.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    divided: Vec<Quantity>,
}

#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "target", rename_all = "snake_case", deny_unknown_fields)]
pub enum AnnouncedTarget {
    Object {
        object: ObjectId,
        handles: Vec<publish::StoredObjectHandle>,
    },
    Player {
        player: PlayerId,
    },
    Entity {
        entity: TargetEntity,
        handles: Vec<Option<publish::StoredObjectHandle>>,
    },
    Stack {
        stack: StackId,
        handles: Vec<publish::HandleId<b's'>>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CopyProgress {
    copier: PlayerId,
    selected: Vec<AnnouncedTarget>,
}

struct Copies<'a> {
    copied: Copied<'a>,
    announcement: SpellAnnouncement,
    copier: PlayerId,
    count: u32,
    may_retarget: bool,
}

/// CR 707.10: what a copy copies, read from the original.
enum Copied<'a> {
    Spell {
        original: ObjectId,
        face_down: bool,
        definition: &'a Definition,
    },
    /// CR 113.7a, 707.10: a triggered ability on the stack. The copy has its
    /// source, face and event; its targets are checked against the source.
    Ability {
        entry: &'a StackInstance,
        program: &'a SpellProgram,
        characteristics: std::borrow::Cow<'a, Characteristics>,
    },
}

impl AnnouncedTarget {
    fn candidate(&self) -> Candidate<Rules> {
        match *self {
            Self::Object { object, .. }
            | Self::Entity {
                entity: TargetEntity::Object { object },
                ..
            } => Candidate::Object { object },
            Self::Player { player }
            | Self::Entity {
                entity: TargetEntity::Player { player },
                ..
            } => Candidate::Player { player },
            Self::Stack { stack, .. } => Candidate::Stack { stack },
        }
    }

    fn apply(&self, entry: &mut StackInstance) {
        match self {
            Self::Object { object, handles } => {
                entry.targets.push(*object);
                for (row, handle) in entry.announced_targets.iter_mut().zip(handles) {
                    row.push(handle.clone());
                }
            }
            Self::Player { player } => entry.player_targets.push(*player),
            Self::Entity { entity, handles } => {
                entry.entity_targets.push(*entity);
                entry.announced_entity_targets.resize_with(4, Vec::new);
                for (row, handle) in entry.announced_entity_targets.iter_mut().zip(handles) {
                    row.push(handle.clone());
                }
            }
            Self::Stack { stack, handles } => {
                entry.stack_targets.push(*stack);
                entry.announced_stack_targets.resize_with(4, Vec::new);
                for (row, handle) in entry.announced_stack_targets.iter_mut().zip(handles) {
                    row.push(handle.clone());
                }
            }
        }
    }
}

impl RulesTxn {
    #[inline]
    pub(crate) fn is_spell_copy(&self, entry: &StackInstance) -> bool {
        is_spell_copy(self, entry)
    }

    #[inline]
    pub(super) fn stack_entry_complete(&self, entry: &StackInstance) -> bool {
        stack_entry_complete(self, entry)
    }
}

fn is_spell_copy(txn: &RulesTxn, entry: &StackInstance) -> bool {
    let Some(source) = entry.source else {
        return false;
    };
    entry.kind.is_spell()
            && source.incarnation == 0
            && txn.state.rules.tokens.get(&source.card).is_some_and(|identity|
                matches!(identity.spec, TokenTemplate::SpellCopy { stack_id, .. } if stack_id == entry.id))
}
fn stack_entry_complete(txn: &RulesTxn, entry: &StackInstance) -> bool {
    entry.paid.as_ref() == Some(&entry.total_cost) || txn.is_spell_copy(entry)
}

impl RulesTxn {
    #[inline]
    pub(super) fn freeze_spell_announcement(
        &self,
        entry: &StackInstance,
    ) -> Result<SpellAnnouncement, String> {
        freeze_spell_announcement(self, entry)
    }

    #[inline]
    pub(super) fn validate_frozen_announcement(
        &self,
        cast: &CastOccurrence,
        needed: bool,
    ) -> Result<bool, String> {
        validate_frozen_announcement(self, cast, needed)
    }

    #[inline]
    fn valid_target_tuple(
        &self,
        program: &SpellProgram,
        announcement: &SpellAnnouncement,
        original: Option<PlayerId>,
        upper_stack: StackId,
    ) -> bool {
        valid_target_tuple(self, program, announcement, original, upper_stack)
    }

    #[inline]
    fn valid_tuple_target(
        &self,
        target: &AnnouncedTarget,
        spec: &TargetSpec,
        upper_stack: StackId,
        mixed_entities: bool,
    ) -> bool {
        valid_tuple_target(self, target, spec, upper_stack, mixed_entities)
    }

    #[inline]
    fn copy_plan(&self, frame: &Resolving) -> Result<Option<Copies<'_>>, String> {
        copy_plan(self, frame)
    }

    #[inline]
    pub(super) fn copy_operand_present(
        &self,
        frame: &Resolving,
        what: Ref,
    ) -> Result<bool, String> {
        copy_operand_present(self, frame, what)
    }

    #[inline]
    fn spell_copier(
        &self,
        frame: &Resolving,
        copier: &mtg_contracts::kir::PlayerExpr,
    ) -> Result<Option<PlayerId>, String> {
        spell_copier(self, frame, copier)
    }

    #[inline]
    pub(super) fn validate_copy_choice(
        &self,
        frame: &Resolving,
        progress: &CopyProgress,
    ) -> Result<(), String> {
        validate_copy_choice(self, frame, progress)
    }

    /// CR 115.7d, 707.10c: choose a final set of different targets
    /// together when the printed slots constrain one another. An old
    /// target is always an option, including an illegal one.
    #[inline]
    pub(super) fn copy_target_request(
        &self,
        frame: &Resolving,
        progress: &CopyProgress,
    ) -> Result<Option<Decision<Rules>>, String> {
        copy_target_request(self, frame, progress)
    }

    #[inline]
    fn copy_slot_candidates(
        &self,
        copy: &Copies<'_>,
        program: &SpellProgram,
        slot: usize,
    ) -> Result<Vec<Candidate<Rules>>, String> {
        copy_slot_candidates(self, copy, program, slot)
    }

    #[inline]
    fn changed_target(
        &mut self,
        original: AnnouncedTarget,
        candidate: Option<&Candidate<Rules>>,
        mixed: bool,
    ) -> Result<AnnouncedTarget, String> {
        changed_target(self, original, candidate, mixed)
    }

    #[inline]
    pub(super) fn copy_target_step(
        &mut self,
        frame: Resolving,
        progress: CopyProgress,
    ) -> Result<(), String> {
        copy_target_step(self, frame, progress)
    }

    #[inline]
    pub(super) fn begin_spell_copies(&mut self, frame: Resolving) -> Result<(), String> {
        begin_spell_copies(self, frame)
    }

    #[inline]
    fn place_spell_copies(
        &mut self,
        frame: Resolving,
        selected: &[AnnouncedTarget],
    ) -> Result<(), String> {
        place_spell_copies(self, frame, selected)
    }
}

pub fn freeze_spell_announcement(
    txn: &RulesTxn,
    entry: &StackInstance,
) -> Result<SpellAnnouncement, String> {
    let program = txn.program_for(entry)?;
    let targets = freeze_target_tuple(entry, program)?;
    Ok(SpellAnnouncement {
        mode_mask: entry.mode_mask,
        x: entry.x.clone(),
        costs: entry.selected_additional_costs.clone(),
        hybrid: entry.hybrid_colors.clone(),
        // CR 707.10: a copy refers to the object the original paid.
        paid: txn.copied_payment(entry)?,
        convoked_by: entry.convoked_by.clone(),
        bound: entry
            .bound
            .as_deref()
            .and_then(publish::StackBound::payment)
            .cloned()
            .map(Box::new),
        targets,
        target_players: entry.target_players.clone(),
        divided: entry.divided.clone(),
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
pub(super) fn validate_mixed_tuple(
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

fn check_tuple_domains(program: &SpellProgram) -> Result<(), String> {
    if program
        .targets
        .iter()
        .any(|spec| matches!(spec.domain, TargetDomain::PlayerGraveyardCards { .. }))
    {
        return Err("retarget:dependent_target_domain".into());
    }
    Ok(())
}

fn write_target_tuple(entry: &mut StackInstance, targets: &[AnnouncedTarget]) {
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
    if !needed || announcement.x != cast.x {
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
    let program = state::spell_program(
        definition,
        announcement.mode_mask,
        announcement.costs.as_deref(),
    )?;
    let mana_value = definition
        .characteristics
        .stack_mana_value(announcement.x.as_ref());
    // The cast's own record adds the option that opened its zone, which a
    // copy never announces.
    let announced = (receipt.paid_costs.iter()).filter(|key| {
        definition
            .cast_option(**key)
            .is_none_or(|option| option.opens.is_empty())
    });
    if mana_value != receipt.mana_value
        || announcement.x.is_some() != definition.cost_announces_x()
        || announcement.mode_mask.is_some() != definition.modal_spell.is_some()
        || !announced.eq(announcement.costs.iter().flatten())
        || !txn.valid_copied_payment(definition, cast.caster, &announcement.paid)?
    {
        return Ok(false);
    }
    let expected = match (
        announcement.paid.as_slice(),
        definition.printed_cost_object(),
    ) {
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
        announcement
            .bound
            .clone()
            .map(|reads| publish::StackBound::Payment(*reads))
            .as_ref(),
        expected.map(|reads| publish::StackBound::Payment(*reads)),
    )?;
    last_known::validate_paid(txn, &announcement.convoked_by)?;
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
        .target_count_bounds(u32::MAX, announcement.x.as_ref())
        .is_some_and(|(min, max)| (min as usize..=max as usize).contains(&count));
    check_tuple_domains(program).is_ok()
        && count_valid
        && division::valid_target_players(program, count, &announcement.target_players, original)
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
fn copy_plan<'txn>(txn: &'txn RulesTxn, frame: &Resolving) -> Result<Option<Copies<'txn>>, String> {
    let (node, _) = txn.resolving_node(frame)?;
    let Some(Verb::CopyStackObject {
        what,
        copier,
        count,
        may_retarget,
    }) = node.verb()
    else {
        return Err("missing spell copy instruction".into());
    };
    let Some(copier) = txn.spell_copier(frame, copier)? else {
        return Ok(None);
    };
    let count = txn
        .kernel_amount(frame, count)?
        .max(Quantity::zero())
        .to_u32()
        .ok_or("spell copy count limit")?;
    if count == 0 || !txn.is_live(copier) {
        return Ok(None);
    }
    let operand = txn.stack_operand(frame, *what)?;
    let (copied, announcement) = if let Some(cast) = operand.event_cast {
        let mut announcement = cast
            .announcement
            .clone()
            .ok_or("missing frozen spell announcement")?;
        if let Some(live) = txn.live_stack_operand(&operand, cast.caster) {
            announcement.targets = freeze_target_tuple(live, txn.program_for(live)?)?;
            announcement.target_players.clone_from(&live.target_players);
        } else if let Some((_, update)) = updates_for(txn, cast.stack_id).next_back() {
            announcement.targets.clone_from(&update.after);
        }
        (
            Copied::Spell {
                original: cast.spell.object,
                face_down: cast.spell.face_down.is_some(),
                definition: txn.fact_definition(&cast.spell)?,
            },
            announcement,
        )
    } else if let Some(live) =
        txn.live_stack_operand(&operand, txn.entry(frame.stack_id)?.controller)
    {
        let copied = match live.kind {
            StackKind::Spell => {
                let original = live.source_id()?;
                Copied::Spell {
                    original,
                    face_down: txn.is_face_down(original),
                    definition: txn.stack_definition(live)?,
                }
            }
            StackKind::Triggered { .. } | StackKind::Activated { .. } => Copied::Ability {
                entry: live,
                program: txn.program_for(live)?,
                characteristics: txn.targeting_characteristics(live)?,
            },
            StackKind::Replacement { .. } => return Err("a replacement is not on the stack".into()),
        };
        (copied, txn.freeze_spell_announcement(live)?)
    } else {
        return Ok(None);
    };
    let copy = Copies {
        copied,
        announcement,
        copier,
        count,
        may_retarget: *may_retarget,
    };
    check_tuple_domains(copy.program()?)?;
    Ok(Some(copy))
}
fn copy_operand_present(txn: &RulesTxn, frame: &Resolving, what: Ref) -> Result<bool, String> {
    let operand = txn.stack_operand(frame, what)?;
    Ok(operand.event_cast.is_some()
        || txn
            .live_stack_operand(&operand, txn.entry(frame.stack_id)?.controller)
            .is_some())
}
fn spell_copier(
    txn: &RulesTxn,
    frame: &Resolving,
    copier: &mtg_contracts::kir::PlayerExpr,
) -> Result<Option<PlayerId>, String> {
    if let Some(link) = frame.procedure {
        return txn.procedure_player(link, copier);
    }
    Ok(match txn.kernel_players(frame, copier)?.as_slice() {
        [player] => Some(*player),
        [] => None,
        _ => return Err("copy needs one copier".into()),
    })
}
fn validate_copy_choice(
    txn: &RulesTxn,
    frame: &Resolving,
    progress: &CopyProgress,
) -> Result<(), String> {
    if frame.procedure.is_some() {
        txn.validate_procedure_owner(frame)?;
    }
    let Some(copy) = txn.copy_plan(frame)? else {
        // CR 800.4a: a concession can remove the chooser or the stack
        // operand while the choice is suspended.
        let (node, _) = txn.resolving_node(frame)?;
        let Some(Verb::CopyStackObject {
            what,
            copier,
            may_retarget: true,
            ..
        }) = node.verb()
        else {
            return Err("missing spell copy instruction".into());
        };
        return if txn.spell_copier(frame, copier)? == Some(progress.copier)
            && (!txn.is_live(progress.copier) || !txn.copy_operand_present(frame, *what)?)
        {
            Ok(())
        } else {
            Err("missing spell copy plan".into())
        };
    };
    let program = copy.program()?;
    let n = copy.announcement.targets.len();
    if copy.copier != progress.copier
        || !copy.may_retarget
        || n == 0
        || progress.selected.len() >= n.saturating_mul(copy.count as usize)
        || (constrained(program) && !progress.selected.len().is_multiple_of(n))
        || progress.selected.chunks(n).any(|targets| {
            targets.iter().enumerate().any(|(slot, target)| {
                targets[..slot].iter().enumerate().any(|(other, prior)| {
                    distinct_slots(program, slot, other) && prior.candidate() == target.candidate()
                })
            })
        })
        || progress.selected.iter().enumerate().any(|(index, target)| {
            !target_spec_at(program, index % n, n).is_some_and(|spec| {
                txn.valid_tuple_target(
                    target,
                    spec,
                    StackId(txn.state.rules.next_stack_id),
                    program.uses_mixed_entity_targets(),
                )
            })
        })
    {
        return Err("snapshot spell copy target choice invariant".into());
    }
    Ok(())
}
/// CR 707.10: what a copy-target choice copies, read from the copy plan
/// rather than the live original, which may have left the stack.
pub(super) enum CopiedSpell<'a> {
    Spell {
        definition: &'a Definition,
        face_down: bool,
    },
    AbilitySource(ObjectId),
}
/// The spell, or the ability's source, a copy-target choice copies; none
/// for a retarget.
pub(super) fn copied_spell<'txn>(
    txn: &'txn RulesTxn,
    frame: &Resolving,
    choice: &ResolutionChoice,
) -> Option<CopiedSpell<'txn>> {
    let ResolutionChoice::CopyTargets { .. } = choice else {
        return None;
    };
    match txn.copy_plan(frame).ok()??.copied {
        Copied::Spell {
            definition,
            face_down,
            ..
        } => Some(CopiedSpell::Spell {
            definition,
            face_down,
        }),
        Copied::Ability { entry, .. } => entry.source_id().ok().map(CopiedSpell::AbilitySource),
    }
}
/// An old target with the printed line of the mode it was chosen for.
type OriginalSlot = (Candidate<Rules>, Option<String>);

/// CR 115.7, 707.10. Use the same frozen tuple and cursor as the pending offer.
/// An unconstrained copy asks for one occurrence at a time. Each target comes
/// with the printed line of the mode it was chosen for (CR 700.2c), if any.
pub(super) fn original_targets(
    txn: &RulesTxn,
    frame: &Resolving,
    choice: &ResolutionChoice,
) -> Result<Vec<OriginalSlot>, String> {
    match choice {
        ResolutionChoice::MergePlace => Ok(vec![]),
        ResolutionChoice::Retarget { affected } => {
            let entry = txn.entry(*affected)?;
            let program = txn.program_for(entry)?;
            let targets = freeze_target_tuple(entry, program)?;
            let modes = txn.announced_modes(entry);
            Ok(with_modes(program, &targets, 0..targets.len(), modes))
        }
        ResolutionChoice::CopyTargets { progress } => {
            let copy = txn.copy_plan(frame)?.ok_or("missing copy plan")?;
            let program = copy.program()?;
            let targets = &copy.announcement.targets;
            let asked = if !constrained(program) || targets.len() <= 1 {
                let slot = progress
                    .selected
                    .len()
                    .checked_rem(targets.len())
                    .ok_or("missing copy target")?;
                slot..slot + 1
            } else {
                0..targets.len()
            };
            Ok(with_modes(program, targets, asked, copy.modes(txn)))
        }
    }
}
/// The `asked` slots of `targets`, each with its mode's line. Modes that
/// cannot be read leave out only the line.
fn with_modes(
    program: &SpellProgram,
    targets: &[AnnouncedTarget],
    asked: std::ops::Range<usize>,
    modes: Result<Option<modal::AnnouncedModes>, String>,
) -> Vec<OriginalSlot> {
    let labels = modes.ok().flatten().map_or(vec![], |(_, labels)| labels);
    asked
        .map(|slot| {
            let mode = target_spec_at(program, slot, targets.len()).and_then(|spec| spec.mode);
            (
                targets[slot].candidate(),
                mode.and_then(|mode| labels.get(usize::from(mode)).cloned()),
            )
        })
        .collect()
}

fn copy_target_request(
    txn: &RulesTxn,
    frame: &Resolving,
    progress: &CopyProgress,
) -> Result<Option<Decision<Rules>>, String> {
    let Some(copy) = txn.copy_plan(frame)? else {
        return Ok(None);
    };
    let program = copy.program()?;
    let n = copy.announcement.targets.len();
    if n == 0 {
        return Err("missing copy target slots".into());
    }
    if constrained(program) && n > 1 {
        let options = (0..n)
            .map(|index| txn.copy_slot_candidates(&copy, program, index))
            .collect::<Result<Vec<_>, _>>()?;
        return if options.iter().any(|choices| !choices.is_empty()) {
            Ok(Some(tuple_offer(
                txn,
                copy.copier,
                program,
                &copy.announcement.targets,
                options,
                RetargetMode::ChooseNew,
            )?))
        } else {
            Ok(None)
        };
    }
    let slot = progress.selected.len() % n;
    let candidates = txn.copy_slot_candidates(&copy, program, slot)?;
    Ok((!candidates.is_empty())
        .then(|| txn.pick(copy.copier, Reason::ResolveEntityChoice, candidates, 0, 1)))
}
fn tuple_offer(
    txn: &RulesTxn,
    chooser: PlayerId,
    program: &SpellProgram,
    original: &[AnnouncedTarget],
    options: Vec<Vec<Candidate<Rules>>>,
    mode: RetargetMode,
) -> Result<Decision<Rules>, String> {
    let mut candidates = Vec::new();
    let mut slots = Vec::new();
    let mut rules = Vec::new();
    for (index, (old, mut choices)) in original.iter().zip(options.iter().cloned()).enumerate() {
        let old = old.candidate();
        let keep = mode == RetargetMode::ChooseNew;
        let optional = keep && txn.viewer_candidate(chooser, old.clone()).is_err();
        if optional && options.iter().any(|choices| choices.contains(&old)) {
            return Err("a legal alternative has no permitted target handle".into());
        }
        if keep && !optional {
            choices.push(old);
        }
        let allowed = choices
            .into_iter()
            .map(|choice| {
                let index = candidates
                    .iter()
                    .position(|candidate| *candidate == choice)
                    .unwrap_or_else(|| {
                        candidates.push(choice);
                        candidates.len() - 1
                    });
                index as u32
            })
            .collect();
        slots.push(Slot {
            role: SlotRole::Target { spec: index as u32 },
            subject: None,
            allowed,
            min: u32::from(!optional),
            max: 1,
            repeat: false,
        });
        for other in 0..index {
            if distinct_slots(program, index, other) {
                rules.push(JointRule::Distinct {
                    slots: vec![other as u32, index as u32],
                });
            }
        }
    }
    Ok(txn.decision(
        chooser,
        Reason::ResolveEntityChoice,
        candidates,
        Shape::Pick { slots, rules },
    ))
}

fn copy_slot_candidates(
    txn: &RulesTxn,
    copy: &Copies<'_>,
    program: &SpellProgram,
    slot: usize,
) -> Result<Vec<Candidate<Rules>>, String> {
    let spec = target_spec_at(program, slot, copy.announcement.targets.len())
        .ok_or("missing copy target spec")?;
    target_alternatives(
        txn,
        spec,
        copy.announcement.targets[slot].candidate(),
        TargetingSpell::Copy(copy),
        copy.announcement.target_players.get(slot).copied(),
    )
}

enum TargetingSpell<'a> {
    Live(&'a StackInstance),
    Copy(&'a Copies<'a>),
}

fn target_alternatives(
    txn: &RulesTxn,
    spec: &TargetSpec,
    original: Candidate<Rules>,
    spell: TargetingSpell<'_>,
    pick: Option<PlayerId>,
) -> Result<Vec<Candidate<Rules>>, String> {
    let (controller, exclude) = match &spell {
        TargetingSpell::Live(entry) => (entry.controller, Some(entry.id)),
        TargetingSpell::Copy(copy) => (copy.copier, None),
    };
    let mut candidates = Vec::new();
    match spec.domain {
        TargetDomain::AnyPlayer | TargetDomain::OpponentPlayer => {
            candidates.extend(
                txn.eligible_players(&spec.domain, controller)?
                    .into_iter()
                    .map(|player| Candidate::Player { player }),
            );
        }
        TargetDomain::AnyDamageTarget | TargetDomain::PlayerOrPlaneswalker => {
            candidates.extend(
                txn.targetable_players(controller)?
                    .into_iter()
                    .map(|player| Candidate::Player { player }),
            );
            for row in txn.state.rules.objects.values() {
                let object = row.id;
                if txn.damage_target_legal(
                    TargetEntity::Object { object },
                    controller,
                    spec.domain == TargetDomain::PlayerOrPlaneswalker,
                    || match &spell {
                        TargetingSpell::Live(entry) => txn.targeting_characteristics(entry),
                        TargetingSpell::Copy(copy) => {
                            Ok(std::borrow::Cow::Borrowed(copy.characteristics()))
                        }
                    },
                )? {
                    candidates.push(Candidate::Object { object });
                }
            }
        }
        _ => {
            if matches!(
                spec.domain,
                TargetDomain::Stack { .. } | TargetDomain::StackOrBattlefield
            ) {
                candidates.extend(
                    txn.eligible_stack_targets_for(spec, controller, exclude)
                        .into_iter()
                        .map(|stack| Candidate::Stack { stack }),
                );
            }
            if !matches!(spec.domain, TargetDomain::Stack { .. }) {
                for row in txn.state.rules.objects.values() {
                    let legal = match &spell {
                        TargetingSpell::Live(entry) => {
                            txn.object_target_legal_for(entry, row.id, spec, pick)?
                        }
                        TargetingSpell::Copy(copy) => {
                            let ability = copy.ability();
                            txn.object_target_legal_by(
                                row.id,
                                controller,
                                copy.characteristics(),
                                ability.and_then(|entry| entry.source),
                                spec,
                                XBound::Entry(copy.announcement.x.as_ref()),
                                removal::TargetBinding {
                                    entry: ability,
                                    pick,
                                },
                            )?
                        }
                    };
                    if legal {
                        candidates.push(Candidate::Object { object: row.id });
                    }
                }
            }
        }
    }
    // CR 115.7d, 707.10c: retaining an original does not require present legality.
    candidates.retain(|candidate| *candidate != original);
    Ok(candidates)
}
fn changed_target(
    txn: &mut RulesTxn,
    original: AnnouncedTarget,
    candidate: Option<&Candidate<Rules>>,
    mixed: bool,
) -> Result<AnnouncedTarget, String> {
    let Some(candidate) = candidate.filter(|candidate| **candidate != original.candidate()) else {
        return Ok(original);
    };
    let route = match original {
        AnnouncedTarget::Player { .. } => TargetRoute::Player,
        AnnouncedTarget::Entity { .. } => TargetRoute::Entity,
        _ if mixed => TargetRoute::StackOrBattlefield,
        AnnouncedTarget::Object { .. } => TargetRoute::Object,
        AnnouncedTarget::Stack { .. } => TargetRoute::Stack,
    };
    capture_target(txn, route, candidate)
}

/// CR 601.2c, 603.3d: validated picks retain the announcing viewer handles.
pub(super) fn store_entity_tuple(txn: &mut RulesTxn, id: StackId) -> Result<(), String> {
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

fn capture_target(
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
fn copy_target_step(
    txn: &mut RulesTxn,
    frame: Resolving,
    mut progress: CopyProgress,
) -> Result<(), String> {
    let Some(copy) = txn.copy_plan(&frame)? else {
        return txn.finish_instruction(frame, InstructionOutcome::Effect { actual: None });
    };
    let n = copy.announcement.targets.len();
    if n == 0 {
        return Err("missing copy target slots".into());
    }
    let total = n
        .checked_mul(copy.count as usize)
        .ok_or("copy target resource limit")?;
    let slot = progress.selected.len() % n;
    let mixed = target_spec_at(copy.program()?, slot, n)
        .is_some_and(|spec| spec.domain == TargetDomain::StackOrBattlefield);
    let originals = if n > 1 && constrained(copy.program()?) {
        copy.announcement.targets
    } else {
        vec![copy.announcement.targets[slot].clone()]
    };
    if txn.copy_target_request(&frame, &progress)?.is_some() {
        let pending = txn
            .rules_mut()
            .pending
            .take()
            .ok_or("missing copy target choice")?;
        txn.validate_pending(&pending)?;
        let Answer::Pick { picks } = &pending.answer else {
            return Err("expected copy target picks".into());
        };
        if picks.len() != originals.len() {
            return Err("incorrect copy target slot count".into());
        }
        for (original, pick) in originals.into_iter().zip(picks) {
            let candidate = match pick.as_slice() {
                [] => None,
                [index] => Some(pending.decision.candidate(*index)?),
                _ => return Err("too many replacement targets for slot".into()),
            };
            progress
                .selected
                .push(txn.changed_target(original, candidate, mixed)?);
        }
    } else {
        progress.selected.extend(originals);
    }
    if progress.selected.len() < total {
        txn.rules_mut().frame = Frame::ResolutionChoice {
            frame,
            choice: ResolutionChoice::CopyTargets { progress },
        };
        return Ok(());
    }
    txn.place_spell_copies(frame, &progress.selected)
}
fn begin_spell_copies(txn: &mut RulesTxn, frame: Resolving) -> Result<(), String> {
    let Some(copy) = txn.copy_plan(&frame)? else {
        return txn.finish_instruction(frame, InstructionOutcome::Effect { actual: None });
    };
    let count = copy.count;
    let chooser =
        (copy.may_retarget && !copy.announcement.targets.is_empty()).then_some(copy.copier);
    if matches!(copy.copied, Copied::Spell { .. }) {
        txn.check_token_capacity(count)?;
    }
    txn.check_stack_capacity(count as usize)?;
    txn.preflight_stack_ids(u64::from(count))?;
    if let Some(copier) = chooser {
        let progress = CopyProgress {
            copier,
            selected: vec![],
        };
        txn.rules_mut().frame = Frame::ResolutionChoice {
            frame,
            choice: ResolutionChoice::CopyTargets { progress },
        };
        Ok(())
    } else {
        txn.place_spell_copies(frame, &[])
    }
}

/// What each copy is made from, owned so the copies can be placed.
enum CopyTemplate {
    /// CR 707.10f: each spell copy is a new token card on the stack.
    Spell {
        original: ObjectId,
        original_face_down: bool,
        copied_oracle_id: Option<String>,
        definition: Definition,
        face: CardFace,
    },
    /// CR 707.10: an ability copy has the original's source, face and
    /// event; nothing is paid, activated or triggered.
    Ability(Box<StackInstance>),
}

fn place_spell_copies(
    txn: &mut RulesTxn,
    frame: Resolving,
    selected: &[AnnouncedTarget],
) -> Result<(), String> {
    let Some(copy) = txn.copy_plan(&frame)? else {
        return txn.finish_instruction(frame, InstructionOutcome::Effect { actual: None });
    };
    let controller = copy.copier;
    let template = match &copy.copied {
        Copied::Spell {
            original,
            face_down,
            ..
        } => {
            let (original, original_face_down) = (*original, *face_down);
            let values = txn.copiable_values(CopiableView::Spell {
                original,
                face_down: original_face_down,
            })?;
            let copied_oracle_id = txn.copied_oracle_id(&values)?;
            CopyTemplate::Spell {
                original,
                original_face_down,
                copied_oracle_id,
                definition: values.definition.clone(),
                face: values.face,
            }
        }
        Copied::Ability { entry, .. } => {
            CopyTemplate::Ability(Box::new(ability_copy(entry, controller)))
        }
    };
    let Copies {
        announcement,
        count,
        ..
    } = copy;
    if matches!(template, CopyTemplate::Spell { .. }) {
        txn.check_token_capacity(count)?;
    }
    txn.check_stack_capacity(count as usize)?;
    txn.preflight_stack_ids(u64::from(count))?;
    let mut children = Vec::with_capacity(count as usize);
    for index in 0..count {
        let id = StackId(txn.state.rules.next_stack_id);
        let mut entry = match &template {
            CopyTemplate::Spell {
                original,
                original_face_down,
                copied_oracle_id,
                definition,
                face,
            } => {
                let card = txn.next_token_card()?;
                txn.rules_mut().next_stack_id += 1;
                let source = ObjectId {
                    card,
                    face: *face,
                    incarnation: 0,
                };
                txn.insert_token_definition(
                    card,
                    controller,
                    tokens::TokenIdentity {
                        source: *original,
                        origin: None,
                        replaced_by: None,
                        spec: TokenTemplate::SpellCopy {
                            original: *original,
                            stack_id: id,
                            original_face_down: *original_face_down,
                            copied_oracle_id: copied_oracle_id.clone(),
                        },
                        definition: Some(tokens::token_copy_definition(definition, card)),
                    },
                );
                let object = txn.new_zone_object(
                    source,
                    controller,
                    Zone::Stack,
                    None,
                    None,
                    &Default::default(),
                );
                txn.rules_mut().objects.insert(card, object);
                let effect_source_handles = txn.capture_trigger_source_handles(source)?;
                let source_facts = Some(txn.object_before(source)?);
                StackInstance {
                    effect_source_handles,
                    source_facts,
                    source: Some(source),
                    paid: None,
                    cast_from: Zone::Stack,
                    ..copy_entry(StackKind::Spell, controller)
                }
            }
            CopyTemplate::Ability(entry) => {
                txn.rules_mut().next_stack_id += 1;
                (**entry).clone()
            }
        };
        entry.id = id;
        entry.mode_mask = announcement.mode_mask;
        entry.hybrid_colors.clone_from(&announcement.hybrid);
        entry
            .selected_additional_costs
            .clone_from(&announcement.costs);
        entry.x.clone_from(&announcement.x);
        entry.divided.clone_from(&announcement.divided);
        entry.chosen_payment.clone_from(&announcement.paid);
        entry.convoked_by.clone_from(&announcement.convoked_by);
        // CR 707.10: an ability copy keeps the original's bound, its
        // trigger event's reads or its payment's (`ability_copy`).
        if matches!(template, CopyTemplate::Spell { .. }) {
            entry.bound = (announcement.bound.clone())
                .map(|reads| Box::new(publish::StackBound::Payment(*reads)));
        }
        let targets = if selected.is_empty() {
            announcement.targets.as_slice()
        } else {
            let n = announcement.targets.len();
            &selected[index as usize * n..(index as usize + 1) * n]
        };
        write_target_tuple(&mut entry, targets);
        // CR 707.10: each of the copy's picks stays the original's player's.
        entry
            .target_players
            .clone_from(&announcement.target_players);
        txn.rules_mut().stack.push(entry);
        if let Some(events) = &mut txn.table_events {
            events.push(publish::table_events::Beat::Push(id));
        }
        txn.stage_target_triggers()?;
        txn.finish_target_triggers(id)?;
        if matches!(template, CopyTemplate::Spell { .. }) {
            txn.collect_copy_triggers(id)?;
        }
        children.push(id);
    }
    let rules = txn.rules_mut();
    rules
        .stack
        .iter_mut()
        .chain(rules.cold.detached.values_mut())
        .find(|entry| entry.id == frame.stack_id)
        .ok_or("missing resolving copy owner")?
        .cast_children
        .extend(children);
    txn.finish_instruction(frame, InstructionOutcome::Effect { actual: None })
}

/// A copy's entry before its announcement and targets are written.
fn copy_entry(kind: StackKind, controller: PlayerId) -> StackInstance {
    StackInstance {
        target_update: None,
        target_triggers: vec![],
        mode_mask: None,
        mode_condition: None,
        alternative_condition: None,
        cost_lock: None,
        hybrid_colors: vec![],
        selected_additional_costs: None,
        x: None,
        divided: vec![],
        counter_removal: None,
        death_controller: None,
        chosen_payment: vec![],
        bound: None,
        paid_costs: None,
        convoked_by: vec![],
        effect_source_handles: vec![],
        source_facts: None,
        entity_targets: vec![],
        announced_entity_targets: vec![],
        stack_targets: vec![],
        announced_stack_targets: vec![],
        kind,
        source_key: None,
        source_transforms: 0,
        player_targets: vec![],
        target_players: vec![],
        id: StackId(0),
        source: None,
        controller,
        copy_of: None,
        targets: vec![],
        announced_targets: vec![vec![]; 4],
        paid: Some(zero_mana_cost()),
        mana_uncounterable: false,
        mana_entry_counters: Vec::new(),
        play_cost: PlayCost::Printed,
        cast_children: vec![],
        departure: StackDeparture::Unchanged,
        total_cost: zero_mana_cost(),
        play_permission: None,
        cast_from: Zone::Stack,
    }
}

/// CR 113.7a, 603.4, 707.10: an ability's copy keeps what the ability was as
/// it triggered or was activated: its source and face, event, intervening
/// condition, the counters removed to pay for it and the controller it
/// triggered or was activated for (`copy_of`). It pays nothing.
fn ability_copy(original: &StackInstance, copier: PlayerId) -> StackInstance {
    StackInstance {
        counter_removal: original.counter_removal.clone(),
        death_controller: original.death_controller,
        effect_source_handles: original.effect_source_handles.clone(),
        source_facts: original.source_facts.clone(),
        source_key: original.source_key,
        source_transforms: original.source_transforms,
        source: original.source,
        copy_of: Some(original.copy_of.unwrap_or(original.controller)),
        cast_from: original.cast_from,
        bound: original.bound.clone(),
        ..copy_entry(original.kind.clone(), copier)
    }
}
impl Copies<'_> {
    fn program(&self) -> Result<&SpellProgram, String> {
        match &self.copied {
            Copied::Spell { definition, .. } => state::spell_program(
                definition,
                self.announcement.mode_mask,
                self.announcement.costs.as_deref(),
            ),
            Copied::Ability { program, .. } => Ok(program),
        }
    }

    /// CR 700.2, 707.10: the modes a copy keeps, with their printed lines.
    fn modes(&self, txn: &RulesTxn) -> Result<Option<modal::AnnouncedModes>, String> {
        match &self.copied {
            // A frozen cast may have no stack entry left to read.
            Copied::Spell { definition, .. } => definition
                .modal_spell
                .as_ref()
                .zip(self.announcement.mode_mask)
                .map(|(modal, key)| modal::labelled_modes(modal, key))
                .transpose(),
            Copied::Ability { entry, .. } => txn.announced_modes(entry),
        }
    }

    /// CR 115.4, 702.11b: the characteristics a copy's targets are checked
    /// against: the spell's own, or the ability's source.
    fn characteristics(&self) -> &Characteristics {
        match &self.copied {
            Copied::Spell { definition, .. } => &definition.characteristics,
            Copied::Ability {
                characteristics, ..
            } => characteristics,
        }
    }

    /// CR 113.7a, 707.10: an ability's copy has its source and event, so its
    /// targets read the same ones. A copied spell is its own source, which
    /// has no identity yet.
    fn ability(&self) -> Option<&StackInstance> {
        match &self.copied {
            Copied::Spell { .. } => None,
            Copied::Ability { entry, .. } => Some(entry),
        }
    }
}

/// CR 707.10c: copies and retargeting keep precisely the chosen occurrences.
fn target_spec_at(program: &SpellProgram, slot: usize, count: usize) -> Option<&TargetSpec> {
    choices::target_bindings(program, count)
        .ok()?
        .nth(slot)
        .map(|(spec, _, _)| spec)
}

fn distinct_slots(program: &SpellProgram, slot: usize, other: usize) -> bool {
    program.target_group().is_some()
        || program.variable_target_count().is_some()
        || program.targets[slot.max(other)]
            .announcement
            .distinct_from
            .contains(&(slot.min(other) as u32))
}

fn constrained(program: &SpellProgram) -> bool {
    program.target_group().is_some()
        || program.variable_target_count().is_some()
        || program
            .targets
            .iter()
            .any(|spec| !spec.announcement.distinct_from.is_empty())
}
