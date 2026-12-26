//! CR 111.13, 601.2, 608.2h, 702.144, 704.5d/e, 707.9b/f, 707.10/10f.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
//!
//! - `announcement`: freezing and validating what was announced.
//! - `retarget`: in-place target changes of a stack spell or ability and restore evidence.
//! - `targets`: copy-plan construction, copy target offers, validation, and stepping.
use super::targets::{Targeting, must_differ};
use super::*;
use mtg_contracts::kir::{CopyChange, Ref, RetargetMode, Verb};
use tokens::TokenTemplate;

mod announcement;
mod retarget;
mod targets;

use retarget::updates_for;
pub use retarget::{TargetUpdate, TargetUpdateId};
pub(super) use retarget::{
    valid_target_update, validate_live_target_update, validate_target_occurrence,
};
pub(super) use targets::{CopiedSpell, copied_spell, original_targets};
use targets::{alternatives, chosen_targets, tuple_offer};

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
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SpellAnnouncement {
    pub(super) declaration: cast::Declaration,
    pub targets: Picks,
}

#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CopyProgress {
    /// CR 608.2h, 707.10c: hold the invocation until the last target
    /// is chosen. A cast event already owns its frozen announcement.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) original: Option<StackId>,
    copier: PlayerId,
    /// The final targets of each copy so far, in printed order.
    selected: Vec<AnnouncedTarget>,
}

struct Copies<'a> {
    original: Option<StackId>,
    copied: Copied<'a>,
    /// CR 707.9: what the copies of a spell change in it.
    exceptions: &'a [CopyChange],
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
        /// The original's, as the exceptions change it.
        definition: std::borrow::Cow<'a, Definition>,
    },
    /// CR 113.7a, 707.10: a triggered ability on the stack. The copy has its
    /// source, face and event; its targets are checked against the source.
    Ability {
        entry: &'a StackInstance,
        program: &'a SpellProgram,
        characteristics: std::borrow::Cow<'a, Characteristics>,
    },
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

/// CR 608.2m, 707.10c, 800.4a–d: the copy is not on the stack yet.
/// Only the departure of the copier prevents placing it. The original
/// can leave independently once the choice has begun.
pub(super) fn revalidate_departure(txn: &mut RulesTxn) -> Result<(), String> {
    if let Frame::ResolutionChoice {
        frame,
        choice: ResolutionChoice::CopyTargets { progress },
    } = &txn.state.rules.frame
        && !txn.is_live(progress.copier)
    {
        let frame = frame.clone();
        txn.rules_mut().pending = None;
        txn.finish_instruction(frame, InstructionOutcome::Effect { actual: None })?;
    }
    Ok(())
}

fn begin_spell_copies(txn: &mut RulesTxn, frame: Resolving) -> Result<(), String> {
    let Some(copy) = txn.copy_plan(&frame)? else {
        return txn.finish_instruction(frame, InstructionOutcome::Effect { actual: None });
    };
    let count = copy.count;
    let original = copy.original;
    let chooser =
        (copy.may_retarget && copy.announcement.targets.count() != 0).then_some(copy.copier);
    if matches!(copy.copied, Copied::Spell { .. }) {
        txn.check_token_capacity(count)?;
    }
    txn.check_stack_capacity(count as usize)?;
    txn.preflight_stack_ids(u64::from(count))?;
    if let Some(copier) = chooser {
        let progress = CopyProgress {
            original,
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
        changes: Vec<CopyChange>,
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
            let mut definition = values.definition.clone();
            copiable_identity::change_definition(&mut definition, copy.exceptions);
            CopyTemplate::Spell {
                original,
                original_face_down,
                copied_oracle_id,
                changes: copy.exceptions.to_vec(),
                definition,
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
                changes,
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
                        source: Some(*original),
                        origin: None,
                        replaced_by: None,
                        spec: TokenTemplate::SpellCopy {
                            original: *original,
                            stack_id: id,
                            original_face_down: *original_face_down,
                            copied_oracle_id: copied_oracle_id.clone(),
                            changes: changes.clone(),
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
        // CR 707.10: use the copy's planned picks and the original shares.
        entry.declaration.clone_from(&announcement.declaration);
        entry.targets = if selected.is_empty() {
            announcement.targets.clone()
        } else {
            let n = announcement.targets.count();
            let own = &selected[index as usize * n..(index as usize + 1) * n];
            announcement.targets.retargeted(own)
        };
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
        effect_source_handles: original.effect_source_handles.clone(),
        source_facts: original.source_facts.clone(),
        source_key: original.source_key,
        source_transforms: original.source_transforms,
        link_origin: original.link_origin,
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

    /// CR 115.4, 702.11b, 707.10c: what chooses a copy's new targets.
    fn targeting(&self) -> Targeting<'_> {
        let entry = self.ability();
        Targeting {
            controller: self.copier,
            spell: entry.is_none(),
            characteristics: Some(std::borrow::Cow::Borrowed(self.characteristics())),
            source: entry.and_then(|entry| entry.source),
            // CR 707.10: whoever puts a copy of a spell on the stack owns it.
            owner: entry.is_none().then_some(self.copier),
            entry,
            itself: None,
            x: XBound::Entry(self.announcement.declaration.x.as_ref()),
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
