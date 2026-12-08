//! CR 111.13, 601.2, 608.2h, 702.144, 704.5d/e, 707.9b/f, 707.10/10f.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;
use mtg_contracts::kir::{Ref, RetargetMode, Verb};
use tokens::TokenTemplate;

mod retarget;
use retarget::updates_for;
pub use retarget::{TargetUpdate, TargetUpdateId};
pub(super) use retarget::{
    valid_target_update, validate_live_target_update, validate_target_occurrence,
};

pub(super) fn copies_event_spell(program: &SpellProgram) -> bool {
    program
        .instructions
        .iter()
        .any(|Instruction::Kernel { node, .. }| {
            let mut copies = false;
            mtg_contracts::kir::visit_verbs(node, &mut |verb| {
                copies |= matches!(
                    verb,
                    Verb::CopySpell {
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
    costs: Option<Vec<String>>,
    hybrid: Vec<HybridPayment>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    sacrificed: Option<Box<ObjectBefore>>,
    targets: Vec<AnnouncedTarget>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "target", rename_all = "snake_case", deny_unknown_fields)]
enum AnnouncedTarget {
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
    original: ObjectId,
    original_face_down: bool,
    definition: &'a Definition,
    announcement: SpellAnnouncement,
    copier: PlayerId,
    count: u32,
    may_retarget: bool,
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
        upper_stack: StackId,
    ) -> bool {
        valid_target_tuple(self, program, announcement, upper_stack)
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

fn freeze_spell_announcement(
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
        sacrificed: program
            .printed_sacrifice()
            .and(entry.sacrificed.as_ref())
            .map(|fact| Box::new(fact.clone())),
        targets,
    })
}
/// CR 601.2c, 707.10: the selected program orders occurrences. Storage
/// columns keep their own offsets and do not determine printed order.
fn freeze_target_tuple(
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
    fn next<T: Copy>(column: &[T], next: &mut usize) -> Result<(T, usize), String> {
        let index = *next;
        let value = column
            .get(index)
            .copied()
            .ok_or("missing announced target column")?;
        *next += 1;
        Ok((value, index))
    }
    let mut object = 0;
    let mut player = 0;
    let mut entity = 0;
    let mut stack = 0;
    let count = entry.targets.len()
        + entry.player_targets.len()
        + entry.entity_targets.len()
        + entry.stack_targets.len();
    let mut targets = Vec::with_capacity(count);
    for slot in 0..count {
        let spec = target_spec_at(program, slot).ok_or("missing announced target spec")?;
        let target = match spec.domain {
            _ if !entry.entity_targets.is_empty() && program.uses_mixed_entity_targets() => {
                let (entity, slot) = next(&entry.entity_targets, &mut entity)?;
                AnnouncedTarget::Entity {
                    entity,
                    handles: handles(&entry.announced_entity_targets, slot)?,
                }
            }
            TargetDomain::AnyPlayer | TargetDomain::OpponentPlayer => {
                let (player, _) = next(&entry.player_targets, &mut player)?;
                AnnouncedTarget::Player { player }
            }
            TargetDomain::AnyDamageTarget | TargetDomain::PlayerOrPlaneswalker => {
                let (entity, slot) = next(&entry.entity_targets, &mut entity)?;
                AnnouncedTarget::Entity {
                    entity,
                    handles: handles(&entry.announced_entity_targets, slot)?,
                }
            }
            TargetDomain::Stack { .. } | TargetDomain::StackOrBattlefield
                if !entry.stack_targets.is_empty() =>
            {
                let (stack, slot) = next(&entry.stack_targets, &mut stack)?;
                AnnouncedTarget::Stack {
                    stack,
                    handles: handles(&entry.announced_stack_targets, slot)?,
                }
            }
            TargetDomain::BattlefieldPermanent
            | TargetDomain::ControlledBattlefieldPermanent
            | TargetDomain::GraveyardCard { .. }
            | TargetDomain::OwnGraveyardCreatureCard
            | TargetDomain::OwnGraveyardCard
            | TargetDomain::StackOrBattlefield => {
                let (object, slot) = next(&entry.targets, &mut object)?;
                AnnouncedTarget::Object {
                    object,
                    handles: handles(&entry.announced_targets, slot)?,
                }
            }
            _ => return Err("unsupported announced target column".into()),
        };
        targets.push(target);
    }
    if (object, player, entity, stack)
        != (
            entry.targets.len(),
            entry.player_targets.len(),
            entry.entity_targets.len(),
            entry.stack_targets.len(),
        )
    {
        return Err("unexpected announced target column".into());
    }
    Ok(targets)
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
    let definition = txn.fact_definition(
        cast.spell.object,
        cast.spell.transforms,
        cast.spell.face_down,
    )?;
    let program = state::spell_program(
        definition,
        announcement.mode_mask,
        announcement.costs.as_deref(),
    )?;
    let mut mana_value = definition.characteristics.printed_mana_value();
    if let Some(x) = &announcement.x {
        mana_value.add(x);
    }
    if mana_value != receipt.mana_value
        || announcement.x.is_some() != definition.x_mana_cost
        || announcement.mode_mask.is_some() != definition.modal_spell.is_some()
        || announcement.costs.as_deref().unwrap_or_default() != receipt.paid_costs
        || announcement.sacrificed.is_some() != program.printed_sacrifice().is_some()
    {
        return Ok(false);
    }
    if let Some((fact, cost)) = announcement
        .sacrificed
        .as_ref()
        .zip(program.printed_sacrifice())
    {
        txn.validate_sacrificed_fact(fact, &cost.filter)?;
        if fact.controller != cast.caster {
            return Ok(false);
        }
    }
    let objects = announcement
        .targets
        .iter()
        .filter_map(|target| match target.candidate() {
            Candidate::Object { object } => Some(object),
            _ => None,
        })
        .collect::<BTreeSet<_>>();
    Ok(objects.into_iter().eq(cast.targets.iter().copied())
        && txn.valid_target_tuple(program, announcement, cast.stack_id))
}
fn valid_target_tuple(
    txn: &RulesTxn,
    program: &SpellProgram,
    announcement: &SpellAnnouncement,
    upper_stack: StackId,
) -> bool {
    use mtg_contracts::kir::VariableTargetCount;
    let targets = &announcement.targets;
    let count = targets.len();
    let count_valid = match program.variable_target_count() {
        Some(VariableTargetCount::Any) => true,
        Some(VariableTargetCount::ExactlyX) => announcement
            .x
            .as_ref()
            .and_then(Quantity::to_u32)
            .is_some_and(|x| count == x as usize),
        Some(VariableTargetCount::UpToX) => announcement
            .x
            .as_ref()
            .is_some_and(|x| x.to_u32().is_none_or(|x| count <= x as usize)),
        None => (program.minimum_target_count()..=program.targets.len()).contains(&count),
    };
    check_tuple_domains(program).is_ok()
        && count_valid
        && targets.iter().enumerate().all(|(slot, target)| {
            let Some(spec) = target_spec_at(program, slot) else {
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
    if mixed_entities && !matches!(target, AnnouncedTarget::Entity { .. }) {
        return false;
    }
    let known_object = |object: ObjectId| txn.state.rules.cards.contains_key(&object.card);
    match target {
        AnnouncedTarget::Object { object, handles } => {
            matches!(
                spec.domain,
                TargetDomain::BattlefieldPermanent
                    | TargetDomain::ControlledBattlefieldPermanent
                    | TargetDomain::GraveyardCard { .. }
                    | TargetDomain::OwnGraveyardCreatureCard
                    | TargetDomain::OwnGraveyardCard
                    | TargetDomain::StackOrBattlefield
            ) && handles.len() == 4
                && known_object(*object)
        }
        AnnouncedTarget::Player { player } => {
            matches!(
                spec.domain,
                TargetDomain::AnyPlayer | TargetDomain::OpponentPlayer
            ) && player.0 < 4
        }
        AnnouncedTarget::Entity { entity, handles } => {
            let damage = matches!(
                spec.domain,
                TargetDomain::AnyDamageTarget | TargetDomain::PlayerOrPlaneswalker
            );
            handles.len() == 4
                && match *entity {
                    TargetEntity::Player { player } => {
                        (damage || mixed_entities && spec.domain.is_player())
                            && player.0 < 4
                            && handles.iter().all(Option::is_none)
                    }
                    TargetEntity::Object { object } => {
                        (damage || mixed_entities && spec.domain.is_battlefield_permanent())
                            && known_object(object)
                            && handles.iter().all(Option::is_some)
                    }
                }
        }
        AnnouncedTarget::Stack { stack, handles } => {
            matches!(
                spec.domain,
                TargetDomain::Stack { .. } | TargetDomain::StackOrBattlefield
            ) && *stack < upper_stack
                && handles.len() == 4
        }
    }
}
fn copy_plan<'txn>(txn: &'txn RulesTxn, frame: &Resolving) -> Result<Option<Copies<'txn>>, String> {
    let (node, _) = txn.resolving_node(frame)?;
    let Some(Verb::CopySpell {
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
    let (original, original_face_down, definition, announcement) =
        if let Some(cast) = operand.event_cast {
            let mut announcement = cast
                .announcement
                .clone()
                .ok_or("missing frozen spell announcement")?;
            if let Some(live) = txn.live_stack_operand(&operand, cast.caster) {
                announcement.targets = freeze_target_tuple(live, txn.program_for(live)?)?;
            } else if let Some((_, update)) = updates_for(txn, cast.stack_id).next_back() {
                announcement.targets.clone_from(&update.after);
            }
            (
                cast.spell.object,
                cast.spell.face_down,
                txn.fact_definition(
                    cast.spell.object,
                    cast.spell.transforms,
                    cast.spell.face_down,
                )?,
                announcement,
            )
        } else if let Some(live) =
            txn.live_stack_operand(&operand, txn.entry(frame.stack_id)?.controller)
        {
            if !live.kind.is_spell() {
                return Err("spell copy operand is an ability".into());
            }
            let original = live.source_id()?;
            (
                original,
                txn.is_face_down(original),
                txn.stack_definition(live)?,
                txn.freeze_spell_announcement(live)?,
            )
        } else {
            return Ok(None);
        };
    check_tuple_domains(state::spell_program(
        definition,
        announcement.mode_mask,
        announcement.costs.as_deref(),
    )?)?;
    Ok(Some(Copies {
        original,
        original_face_down,
        definition,
        announcement,
        copier,
        count,
        may_retarget: *may_retarget,
    }))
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
        let Some(Verb::CopySpell {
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
            !target_spec_at(program, index % n).is_some_and(|spec| {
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
    let spec = target_spec_at(program, slot).ok_or("missing copy target spec")?;
    target_alternatives(
        txn,
        spec,
        copy.announcement.targets[slot].candidate(),
        TargetingSpell::Copy(copy),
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
) -> Result<Vec<Candidate<Rules>>, String> {
    let (controller, exclude) = match &spell {
        TargetingSpell::Live(entry) => (entry.controller, Some(entry.id)),
        TargetingSpell::Copy(copy) => (copy.copier, None),
    };
    let mut candidates = Vec::new();
    match spec.domain {
        TargetDomain::AnyPlayer | TargetDomain::OpponentPlayer => {
            candidates.extend(
                txn.eligible_players(&spec.domain, controller)
                    .into_iter()
                    .map(|player| Candidate::Player { player }),
            );
        }
        TargetDomain::AnyDamageTarget | TargetDomain::PlayerOrPlaneswalker => {
            candidates.extend(
                txn.live_players()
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
                            Ok(std::borrow::Cow::Borrowed(&copy.definition.characteristics))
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
                            txn.object_target_legal_for(entry, row.id, spec)?
                        }
                        TargetingSpell::Copy(copy) => txn.object_target_legal_by(
                            row.id,
                            controller,
                            &copy.definition.characteristics,
                            None,
                            spec,
                            XBound::Entry(copy.announcement.x.as_ref()),
                        )?,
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
    match (mixed, original, candidate) {
        (_, AnnouncedTarget::Player { .. }, Candidate::Player { player }) => {
            Ok(AnnouncedTarget::Player { player: *player })
        }
        (_, AnnouncedTarget::Entity { .. }, Candidate::Player { player }) => {
            Ok(AnnouncedTarget::Entity {
                entity: TargetEntity::Player { player: *player },
                handles: vec![None; 4],
            })
        }
        (_, AnnouncedTarget::Entity { .. }, Candidate::Object { object }) => {
            Ok(AnnouncedTarget::Entity {
                entity: TargetEntity::Object { object: *object },
                handles: txn
                    .capture_trigger_source_handles(*object)?
                    .into_iter()
                    .map(Some)
                    .collect(),
            })
        }
        (_, AnnouncedTarget::Object { .. }, Candidate::Object { object })
        | (true, AnnouncedTarget::Stack { .. }, Candidate::Object { object }) => {
            Ok(AnnouncedTarget::Object {
                object: *object,
                handles: txn.capture_trigger_source_handles(*object)?,
            })
        }
        (_, AnnouncedTarget::Stack { .. }, Candidate::Stack { stack })
        | (true, AnnouncedTarget::Object { .. }, Candidate::Stack { stack }) => {
            Ok(AnnouncedTarget::Stack {
                stack: *stack,
                handles: (0..4)
                    .map(|p| txn.stack_handle_id(PlayerId(p), *stack).cloned())
                    .collect::<Result<_, _>>()?,
            })
        }
        _ => Err("invalid copy target".into()),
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
    let mixed = target_spec_at(copy.program()?, slot)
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
    txn.check_token_capacity(count)?;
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
fn place_spell_copies(
    txn: &mut RulesTxn,
    frame: Resolving,
    selected: &[AnnouncedTarget],
) -> Result<(), String> {
    let Some(Copies {
        original,
        original_face_down,
        announcement,
        copier: controller,
        count,
        ..
    }) = txn.copy_plan(&frame)?
    else {
        return txn.finish_instruction(frame, InstructionOutcome::Effect { actual: None });
    };
    let values = txn.copiable_values(CopiableView::Spell {
        original,
        face_down: original_face_down,
    })?;
    let copied_oracle_id = txn.copied_oracle_id(&values)?;
    let CopiableValues {
        definition, face, ..
    } = values;
    let definition = definition.clone();
    txn.check_token_capacity(count)?;
    txn.check_stack_capacity(count as usize)?;
    txn.preflight_stack_ids(u64::from(count))?;
    let mut children = Vec::with_capacity(count as usize);
    for index in 0..count {
        let card = txn.next_token_card()?;
        let id = StackId(txn.state.rules.next_stack_id);
        txn.rules_mut().next_stack_id += 1;
        let source = ObjectId {
            card,
            face,
            incarnation: 0,
        };
        txn.insert_token_definition(
            card,
            controller,
            tokens::TokenIdentity {
                source: original,
                origin: None,
                spec: TokenTemplate::SpellCopy {
                    original,
                    stack_id: id,
                    original_face_down,
                    copied_oracle_id: copied_oracle_id.clone(),
                },
                definition: tokens::token_copy_definition(&definition, card),
            },
        );
        let object = txn.new_zone_object(
            source,
            controller,
            Zone::Stack,
            false,
            None,
            &Default::default(),
        );
        txn.rules_mut().objects.insert(card, object);
        let effect_source_handles = txn.capture_trigger_source_handles(source)?;
        let source_facts = Some(txn.object_before(source)?);
        let mut entry = StackInstance {
            target_update: None,
            target_triggers: vec![],
            mode_mask: announcement.mode_mask,
            mode_condition: None,
            alternative_condition: None,
            cost_lock: None,
            hybrid_colors: announcement.hybrid.clone(),
            selected_additional_costs: announcement.costs.clone(),
            x: announcement.x.clone(),
            counter_removal: None,
            death_controller: None,
            sacrificed: announcement.sacrificed.as_deref().cloned(),
            sacrificed_set: vec![],
            chosen_payment: vec![],
            effect_source_handles,
            source_facts,
            entity_targets: vec![],
            announced_entity_targets: vec![],
            stack_targets: vec![],
            announced_stack_targets: vec![],
            kind: StackKind::Spell,
            source_face: CardFace::Front,
            source_transforms: 0,
            player_targets: vec![],
            id,
            source: Some(source),
            controller,
            targets: vec![],
            announced_targets: vec![vec![]; 4],
            paid: None,
            mana_uncounterable: false,
            without_mana_cost: false,
            cast_children: vec![],
            departure: StackDeparture::Unchanged,
            total_cost: zero_mana_cost(),
            play_permission: None,
            cast_from: Zone::Stack,
        };
        let targets = if selected.is_empty() {
            announcement.targets.as_slice()
        } else {
            let n = announcement.targets.len();
            &selected[index as usize * n..(index as usize + 1) * n]
        };
        write_target_tuple(&mut entry, targets);
        txn.rules_mut().stack.push(entry);
        txn.stage_target_triggers()?;
        txn.finish_target_triggers(id)?;
        children.push(id);
    }
    let rules = txn.rules_mut();
    rules
        .stack
        .iter_mut()
        .chain(rules.detached.values_mut())
        .find(|entry| entry.id == frame.stack_id)
        .ok_or("missing resolving copy owner")?
        .cast_children
        .extend(children);
    txn.finish_instruction(frame, InstructionOutcome::Effect { actual: None })
}

impl Copies<'_> {
    fn program(&self) -> Result<&SpellProgram, String> {
        state::spell_program(
            self.definition,
            self.announcement.mode_mask,
            self.announcement.costs.as_deref(),
        )
    }
}

fn target_spec_at(program: &SpellProgram, slot: usize) -> Option<&TargetSpec> {
    program.targets.get(slot).or_else(|| {
        program
            .variable_target_count()
            .and_then(|_| program.targets.first())
    })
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

#[cfg(test)]
mod tuple_tests {
    use super::*;
    use mtg_contracts::{Chooser, EvaluationStage};

    fn setup() -> (RulesTxn, StackInstance, SpellProgram) {
        let prepared = Prepared::admit(
            Catalog::read(include_str!("../../../../tests/fixtures/expected-ir.json")).unwrap(),
            ScenarioConfig::land_return(),
        )
        .unwrap();
        let txn = RulesTxn::new(prepared);
        let source = txn.state.rules.objects[&CardId(1)].id;
        let entry = StackInstance {
            id: StackId(1),
            source: Some(source),
            controller: PlayerId(0),
            target_update: None,
            target_triggers: vec![],
            mode_mask: None,
            mode_condition: None,
            alternative_condition: None,
            cost_lock: None,
            hybrid_colors: vec![],
            selected_additional_costs: None,
            x: None,
            counter_removal: None,
            death_controller: None,
            sacrificed: None,
            sacrificed_set: vec![],
            chosen_payment: vec![],
            effect_source_handles: vec![],
            source_facts: None,
            entity_targets: vec![],
            announced_entity_targets: vec![],
            stack_targets: vec![],
            announced_stack_targets: vec![],
            kind: StackKind::Spell,
            source_face: CardFace::Front,
            source_transforms: 0,
            player_targets: vec![],
            targets: vec![],
            announced_targets: vec![vec![]; 4],
            paid: None,
            mana_uncounterable: false,
            without_mana_cost: false,
            cast_children: vec![],
            departure: StackDeparture::Unchanged,
            total_cost: zero_mana_cost(),
            play_permission: None,
            cast_from: Zone::Hand { owner: PlayerId(0) },
        };
        let program = txn.program_for(&entry).unwrap().clone();
        (txn, entry, program)
    }

    fn pair(program: &mut SpellProgram, second: TargetDomain) {
        program.targets = [TargetDomain::AnyPlayer, second]
            .into_iter()
            .enumerate()
            .map(|(slot, domain)| TargetSpec {
                slot: slot as u32,
                selection_id: format!("target_{slot}"),
                chooser: Chooser::Controller,
                stage: EvaluationStage::Announcement,
                domain,
                announcement: Default::default(),
                filter: None,
            })
            .collect();
    }

    fn object_target(object: ObjectId) -> AnnouncedTarget {
        AnnouncedTarget::Object {
            object,
            handles: (0..4)
                .map(|seat| publish::HandleId::new(seat, 1, None))
                .collect(),
        }
    }

    #[test]
    fn copy_freeze_orders_separate_columns_by_printed_occurrence() {
        let (txn, mut entry, mut program) = setup();
        pair(&mut program, TargetDomain::BattlefieldPermanent);
        let player = AnnouncedTarget::Player {
            player: PlayerId(1),
        };
        let object = object_target(txn.state.rules.objects[&CardId(2)].id);
        let targets = vec![player, object];
        write_target_tuple(&mut entry, &targets);
        assert_eq!(freeze_target_tuple(&entry, &program).unwrap(), targets);
    }

    #[test]
    fn copy_tuple_does_not_authenticate_a_foreign_graveyard_card() {
        let (mut txn, entry, mut program) = setup();
        pair(
            &mut program,
            TargetDomain::PlayerGraveyardCards {
                owner_slot: 0,
                maximum: 1,
            },
        );
        let mut announcement = freeze_spell_announcement(&txn, &entry).unwrap();
        let controller = PlayerId(0);
        let chosen_owner = PlayerId(1);
        let own_card = txn.state.rules.objects[&CardId(0)].id;
        let foreign_card = txn.state.rules.objects[&CardId(2)].id;
        for (card, owner) in [
            (own_card.card, controller),
            (foreign_card.card, chosen_owner),
        ] {
            txn.rules_mut().objects.get_mut(&card).unwrap().zone = Zone::Graveyard { owner };
        }
        announcement.targets = vec![
            AnnouncedTarget::Player {
                player: chosen_owner,
            },
            object_target(own_card),
        ];
        let accepted = valid_target_tuple(&txn, &program, &announcement, entry.id);
        assert!(
            !accepted,
            "copy tuple accepted the wrong player's graveyard"
        );
        assert_eq!(
            freeze_target_tuple(&entry, &program).unwrap_err(),
            "retarget:dependent_target_domain"
        );
    }
}
