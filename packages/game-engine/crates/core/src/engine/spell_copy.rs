//! CR 111.13, 601.2, 608.2h, 702.144, 704.5d/e, 707.9b/f, 707.10/10f.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
//!
//! - `announcement`: freezing, storing, and validating announced target tuples.
//! - `retarget`: in-place target changes of a stack spell or ability and restore evidence.
//! - `targets`: copy-plan construction, copy target offers, validation, and stepping.
use super::*;
use mtg_contracts::kir::{Ref, RetargetMode, Verb};
use tokens::TokenTemplate;

mod announcement;
mod retarget;
mod targets;

use announcement::write_target_tuple;
pub use announcement::{freeze_spell_announcement, freeze_target_tuple, valid_target_tuple};
pub(super) use announcement::{store_entity_tuple, validate_mixed_tuple};
use retarget::updates_for;
pub use retarget::{TargetUpdate, TargetUpdateId};
pub(super) use retarget::{
    valid_target_update, validate_live_target_update, validate_target_occurrence,
};
pub(super) use targets::{CopiedSpell, copied_spell, original_targets};
use targets::{TargetingSpell, distinct_slots, target_alternatives, target_spec_at, tuple_offer};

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
    pub(super) declaration: cast::Declaration,
    pub targets: Vec<AnnouncedTarget>,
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
    entry.payment.paid.as_ref() == Some(&entry.payment.total) || txn.is_spell_copy(entry)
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
                    payment: cast::Payment::owed(zero_mana_cost()),
                    ..StackInstance::ability(id, controller, Some(source), StackKind::Spell)
                }
            }
            CopyTemplate::Ability(entry) => {
                txn.rules_mut().next_stack_id += 1;
                (**entry).clone()
            }
        };
        entry.id = id;
        // CR 707.10: each choice made for the original stays made, a pick's
        // player included.
        entry.declaration.clone_from(&announcement.declaration);
        let targets = if selected.is_empty() {
            announcement.targets.as_slice()
        } else {
            let n = announcement.targets.len();
            &selected[index as usize * n..(index as usize + 1) * n]
        };
        write_target_tuple(&mut entry, targets);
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

/// CR 113.7a, 603.4, 707.10: an ability's copy keeps what the ability was as
/// it triggered or was activated: its source and face, event, intervening
/// condition, the counters removed to pay for it and the controller it
/// triggered or was activated for (`copy_of`). It pays nothing.
fn ability_copy(original: &StackInstance, copier: PlayerId) -> StackInstance {
    StackInstance {
        death_controller: original.death_controller,
        effect_source_handles: original.effect_source_handles.clone(),
        source_facts: original.source_facts.clone(),
        source_key: original.source_key,
        source_transforms: original.source_transforms,
        copy_of: Some(original.copy_of.unwrap_or(original.controller)),
        ..StackInstance::ability(StackId(0), copier, original.source, original.kind.clone())
    }
}

impl Copies<'_> {
    fn program(&self) -> Result<&SpellProgram, String> {
        match &self.copied {
            Copied::Spell { definition, .. } => state::spell_program(
                definition,
                self.announcement.declaration.modes,
                self.announcement.declaration.chosen(),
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
                .zip(self.announcement.declaration.modes)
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
