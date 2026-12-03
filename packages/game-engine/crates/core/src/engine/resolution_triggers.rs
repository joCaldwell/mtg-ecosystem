//! One-shot triggered abilities owned by a resolving invocation.
//!
//! Step watchers cover the next end step, next turn's upkeep and a
//! controller's upkeep.
//! Reflexive watchers fire on the invocation's actual payment or move. A permanent
//! spell's paid alternative cost can register a step watcher against the
//! battlefield incarnation produced by resolution.
//!
//! CR 400.7j, 513.2, 603.7a–e, 603.12.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::tokens::TokenTemplate;
use super::*;
use mtg_contracts::kir::{CapturedPermanentDestination, DelayedEvent, Node};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum CreatorProgram {
    Spell {
        mode: Option<u8>,
    },
    /// The paid alternative cost supplies the trigger printed by this spell.
    PermanentCompletion,
    Activated {
        index: u32,
    },
    /// CR 113.7a: a granted ability's program is on its grantor's face.
    Granted {
        grant: ability_layers::GrantKey,
        face: CardFace,
    },
    Triggered {
        index: u32,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged, deny_unknown_fields)]
enum Capture {
    /// CR 400.7: the battlefield incarnation one move of `target` produced.
    Moved {
        target: ObjectId,
        actual: MoveOutcome,
    },
    /// CR 111.1, 603.7c, 607.3: every token one creation made, each as the
    /// incarnation that entered, in creation order.
    Created { created: Vec<ObjectId> },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Firing {
    trigger: TriggerId,
    occurrence: TriggerOccurrenceId,
    witness: TriggerEventWitness,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ResolutionTrigger {
    source: ObjectId,
    /// CR 113.7a, 712.18: the face whose program created this trigger.
    #[serde(default, skip_serializing_if = "CardFace::is_front")]
    source_face: CardFace,
    /// CR 701.27f: the source's transform count when this trigger was
    /// created.
    #[serde(default, skip_serializing_if = "state::is_zero_count")]
    source_transforms: u32,
    controller: PlayerId,
    creator_program: CreatorProgram,
    cursor: u32,
    first_batch: u64,
    turn: u64,
    step: TurnStep,
    source_facts: ObjectBefore,
    capture: Option<Capture>,
    firing: Option<Firing>,
    retired: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct StepStamp {
    batch: u64,
    turn: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ResolutionTriggerClock {
    end: Option<StepStamp>,
    upkeep: [Option<StepStamp>; 4],
}

impl CreatorProgram {
    fn of(entry: &StackInstance) -> Result<Self, String> {
        match entry.kind {
            StackKind::Spell => Ok(Self::Spell {
                mode: entry.mode_mask,
            }),
            StackKind::Activated { ability, .. } => Ok(match ability {
                ActivatedAbilityIdentity::Printed { index } => Self::Activated { index },
                ActivatedAbilityIdentity::Granted { grant } => Self::Granted {
                    grant,
                    face: entry
                        .kind
                        .grantor_face()
                        .ok_or("granted ability without its grantor")?,
                },
            }),
            StackKind::Triggered {
                ability: EffectiveTriggerAbility::Intrinsic { index },
                ..
            } => Ok(Self::Triggered { index }),
            StackKind::Triggered { .. } => Err("a resolution trigger cannot create another".into()),
        }
    }

    fn program(self, definition: &Definition) -> Option<&SpellProgram> {
        match self {
            Self::Spell { mode: None } => definition.spell.as_ref(),
            Self::Spell { mode: Some(mask) } => {
                definition.modal_spell.as_ref()?.selections.get(&mask)
            }
            Self::Activated { index } => {
                definition.activated.get(index as usize).map(|a| &a.program)
            }
            Self::Granted { grant, .. } => ability_layers::granted_activated(definition, grant)
                .ok()
                .map(|a| &a.program),
            Self::Triggered { index } => {
                definition.triggered.get(index as usize).map(|a| &a.program)
            }
            Self::PermanentCompletion => None,
        }
    }
}

impl ResolutionTrigger {
    fn due(&self, event: &DelayedEvent, step: TurnStep, owner: PlayerId, turn: u64) -> bool {
        match event {
            DelayedEvent::NextEndStep => {
                let offset = u64::from(matches!(self.step, TurnStep::End | TurnStep::Cleanup));
                step == TurnStep::End && self.turn.checked_add(offset) == Some(turn)
            }
            DelayedEvent::NextTurnUpkeep => {
                step == TurnStep::Upkeep && self.turn.checked_add(1) == Some(turn)
            }
            DelayedEvent::NextUpkeep { .. } => {
                step == TurnStep::Upkeep && turn > self.turn && owner == self.controller
            }
            _ => false,
        }
    }

    pub(super) fn refresh_source(&mut self, facts: &ObjectBefore) {
        if self.source == facts.object && self.firing.is_none() && !self.retired {
            self.source_facts = facts.clone();
        }
    }
}

impl RulesTxn {
    #[inline]
    fn resolution_trigger_root<'a>(
        &'a self,
        row: &'a ResolutionTrigger,
    ) -> Result<&'a Node, String> {
        resolution_trigger_root(self, row)
    }

    #[inline]
    fn resolution_trigger_node<'a>(
        &'a self,
        row: &'a ResolutionTrigger,
    ) -> Result<&'a Node, String> {
        resolution_trigger_node(self, row)
    }

    #[inline]
    fn resolution_trigger_producer<'a>(
        &'a self,
        row: &'a ResolutionTrigger,
        index: u32,
    ) -> Result<&'a Instruction, String> {
        resolution_trigger_producer(self, row, index)
    }

    /// CR 113.7a: the face whose program created this trigger.
    #[inline]
    pub(super) fn resolution_trigger_face(&self, creator: StackId) -> Result<CardFace, String> {
        resolution_trigger_face(self, creator)
    }

    /// CR 701.27f: the creating source's transform count at creation.
    #[inline]
    pub(super) fn resolution_trigger_transforms(&self, creator: StackId) -> Result<u32, String> {
        resolution_trigger_transforms(self, creator)
    }

    #[inline]
    pub(super) fn resolution_trigger_program(
        &self,
        creator: StackId,
    ) -> Result<&SpellProgram, String> {
        resolution_trigger_program(self, creator)
    }

    #[inline]
    fn register_resolution_trigger(
        &mut self,
        frame: &Resolving,
        capture: Option<Capture>,
    ) -> Result<(), String> {
        register_resolution_trigger(self, frame, capture)
    }

    #[inline]
    fn permanent_completion(
        &self,
        source: ObjectId,
    ) -> Result<&mtg_contracts::PermanentCompletion, String> {
        permanent_completion(self, source)
    }

    /// CR 603.7c, 608.3: capture the battlefield incarnation produced by a
    /// resolving permanent spell. Its paid cost supplies the registered body.
    #[inline]
    pub(super) fn register_permanent_completion(
        &mut self,
        creator: StackId,
        controller: PlayerId,
        source_facts: ObjectBefore,
        movement: MoveOutcome,
    ) -> Result<(), String> {
        register_permanent_completion(self, creator, controller, source_facts, movement)
    }

    /// CR 400.7, 608.2h: resolve the move on the bound graveyard source.
    /// The settled successor, if it entered, is available to later instructions.
    #[inline]
    pub(super) fn move_graveyard_source_to_battlefield(
        &mut self,
        frame: Resolving,
        block: u32,
    ) -> Result<(), String> {
        move_graveyard_source_to_battlefield(self, frame, block)
    }

    #[inline]
    pub(super) fn entry_move_outcome<'a>(
        entry: &StackInstance,
        outcome: &'a InstructionOutcome,
    ) -> Result<Option<&'a MoveOutcome>, String> {
        entry_move_outcome(entry, outcome)
    }

    #[inline]
    pub(super) fn execute_delayed_trigger(
        &mut self,
        frame: Resolving,
        capture_from: Option<u32>,
    ) -> Result<(), String> {
        execute_delayed_trigger(self, frame, capture_from)
    }

    #[inline]
    pub(super) fn collect_reflexive_payment(
        &mut self,
        cost: &ManaCost,
        batch: &CommittedBatch,
    ) -> Result<(), String> {
        collect_reflexive_payment(self, cost, batch)
    }

    /// CR 603.12: an actual move allows its independent trigger to fire.
    #[inline]
    pub(in crate::engine) fn collect_reflexive_move(
        &mut self,
        event: OccurrenceId,
        movement: MoveOutcome,
    ) -> Result<(), String> {
        collect_reflexive_move(self, event, movement)
    }

    #[inline]
    pub(super) fn collect_resolution_step(
        &mut self,
        event: &OccurrenceId,
        witness: &TriggerEventWitness,
    ) -> Result<(), String> {
        collect_resolution_step(self, event, witness)
    }

    #[inline]
    fn fire_resolution_trigger(
        &mut self,
        creator: StackId,
        occurrence: TriggerOccurrenceId,
        witness: TriggerEventWitness,
        binding: triggers::EventBinding,
    ) -> Result<(), String> {
        fire_resolution_trigger(self, creator, occurrence, witness, binding)
    }

    #[inline]
    pub(super) fn resolution_trigger_created_token(
        &self,
        source: ObjectId,
        needle: &TokenTemplate,
    ) -> Result<bool, String> {
        resolution_trigger_created_token(self, source, needle)
    }

    /// CR 603.7c, 702.26b: only the captured incarnations, while present.
    #[inline]
    pub(super) fn captured_battlefield_objects(
        &self,
        frame: &Resolving,
    ) -> Result<Vec<ObjectId>, String> {
        captured_battlefield_objects(self, frame)
    }

    #[inline]
    pub(super) fn execute_captured_permanent_move(
        &mut self,
        frame: Resolving,
        to: CapturedPermanentDestination,
        block: u32,
    ) -> Result<(), String> {
        execute_captured_permanent_move(self, frame, to, block)
    }
}

fn resolution_trigger_root<'a>(
    txn: &'a RulesTxn,
    row: &'a ResolutionTrigger,
) -> Result<&'a Node, String> {
    if row.creator_program == CreatorProgram::PermanentCompletion {
        return Ok(&txn.permanent_completion(row.source)?.delayed);
    }
    let definition = creator_definition(txn, row)?;
    let program = row
        .creator_program
        .program(definition)
        .ok_or("missing resolution trigger creator program")?;
    let [Instruction::Kernel { node, .. }] = program
        .instructions
        .get(row.cursor as usize..)
        .ok_or("invalid resolution trigger creator cursor")?
    else {
        return Err("resolution trigger creator must finish its program".into());
    };
    Ok(node)
}
/// The creator program's instruction at `index`, whose result a capture holds.
/// The definition holding the creator program: the grantor's face for a
/// granted ability (CR 113.7a), otherwise the source's.
fn creator_definition<'a>(
    txn: &'a RulesTxn,
    row: &ResolutionTrigger,
) -> Result<&'a Definition, String> {
    match row.creator_program {
        CreatorProgram::Granted { grant, face } => txn.face_definition(grant.grantor.card, face),
        _ => txn.face_definition(row.source.card, row.source_face),
    }
}
fn resolution_trigger_producer<'a>(
    txn: &'a RulesTxn,
    row: &'a ResolutionTrigger,
    index: u32,
) -> Result<&'a Instruction, String> {
    let definition = creator_definition(txn, row)?;
    row.creator_program
        .program(definition)
        .and_then(|program| program.instructions.get(index as usize))
        .filter(|_| index < row.cursor)
        .ok_or_else(|| "missing resolution trigger capture producer".into())
}
fn resolution_trigger_node<'a>(
    txn: &'a RulesTxn,
    row: &'a ResolutionTrigger,
) -> Result<&'a Node, String> {
    txn.resolution_trigger_root(row)?
        .resolution_followup()
        .map(|(trigger, _)| trigger)
        .ok_or_else(|| "missing final resolution trigger".into())
}
fn resolution_trigger_face(txn: &RulesTxn, creator: StackId) -> Result<CardFace, String> {
    Ok(txn
        .state
        .rules
        .resolution_triggers
        .get(&creator)
        .ok_or("missing resolution trigger creator")?
        .source_face)
}
fn resolution_trigger_transforms(txn: &RulesTxn, creator: StackId) -> Result<u32, String> {
    Ok(txn
        .state
        .rules
        .resolution_triggers
        .get(&creator)
        .ok_or("missing resolution trigger creator")?
        .source_transforms)
}
fn resolution_trigger_program(txn: &RulesTxn, creator: StackId) -> Result<&SpellProgram, String> {
    let row = txn
        .state
        .rules
        .resolution_triggers
        .get(&creator)
        .ok_or("missing resolution trigger creator")?;
    match txn.resolution_trigger_node(row)? {
        Node::Delayed { program, .. } | Node::Reflexive { program, .. } => Ok(program),
        _ => Err("invalid resolution trigger creator node".into()),
    }
}
fn register_resolution_trigger(
    txn: &mut RulesTxn,
    frame: &Resolving,
    capture: Option<Capture>,
) -> Result<(), String> {
    let entry = txn.entry(frame.stack_id)?;
    if !txn.is_live(entry.controller) {
        return Ok(());
    }
    // CR 608.2h, 702.26b: use the creating invocation's last-known
    // appearance when its source has left or phased out.
    let source_facts = txn.source_facts(entry)?;
    let row = ResolutionTrigger {
        source: entry.source_id()?,
        source_face: entry.program_face(),
        source_transforms: txn.current(entry.source_id()?).map_or(0, |o| o.transforms),
        controller: entry.controller,
        creator_program: CreatorProgram::of(entry)?,
        cursor: frame.cursor,
        first_batch: txn.state.rules.next_batch_id,
        turn: txn.state.rules.turn.number,
        step: txn.state.rules.turn.step,
        source_facts,
        capture,
        firing: None,
        retired: false,
    };
    if txn
        .rules_mut()
        .resolution_triggers
        .insert(frame.stack_id, row)
        .is_some()
    {
        return Err("duplicate resolution trigger creator".into());
    }
    txn.check_history_capacity()?;
    Ok(())
}
fn permanent_completion(
    txn: &RulesTxn,
    source: ObjectId,
) -> Result<&mtg_contracts::PermanentCompletion, String> {
    txn.copiable_definition(source)?
        .alternative_cost
        .as_ref()
        .and_then(|cost| cost.permanent_completion.as_ref())
        .ok_or_else(|| "missing alternative-cost completion".into())
}
fn register_permanent_completion(
    txn: &mut RulesTxn,
    creator: StackId,
    controller: PlayerId,
    source_facts: ObjectBefore,
    movement: MoveOutcome,
) -> Result<(), String> {
    if !txn.is_live(controller) {
        return Ok(());
    }
    let row = ResolutionTrigger {
        source: source_facts.object,
        source_face: source_facts.object.face,
        source_transforms: 0,
        controller,
        creator_program: CreatorProgram::PermanentCompletion,
        cursor: 0,
        first_batch: txn.state.rules.next_batch_id,
        turn: txn.state.rules.turn.number,
        step: txn.state.rules.turn.step,
        capture: Some(Capture::Moved {
            target: source_facts.object,
            actual: movement,
        }),
        source_facts,
        firing: None,
        retired: false,
    };
    if txn
        .rules_mut()
        .resolution_triggers
        .insert(creator, row)
        .is_some()
    {
        return Err("duplicate resolution trigger creator".into());
    }
    txn.check_history_capacity()?;
    Ok(())
}
fn move_graveyard_source_to_battlefield(
    txn: &mut RulesTxn,
    frame: Resolving,
    block: u32,
) -> Result<(), String> {
    let entry = txn.entry(frame.stack_id)?;
    let source = entry.source_id()?;
    let actual = if txn.current(source).is_ok_and(|object| {
        object.zone
            == (Zone::Graveyard {
                owner: entry.controller,
            })
    }) && !txn.state.rules.tokens.contains_key(&source.card)
    {
        let movement = txn.move_object_for(
            source,
            Zone::Battlefield,
            txn.instruction_cause(&frame, block)?,
        )?;
        Some(EventFacts {
            movement: Some(movement),
            ..Default::default()
        })
    } else {
        None
    };
    txn.finish_instruction(frame, InstructionOutcome::Effect { actual })
}
fn entry_move_outcome<'a>(
    entry: &StackInstance,
    outcome: &'a InstructionOutcome,
) -> Result<Option<&'a MoveOutcome>, String> {
    match outcome {
        InstructionOutcome::Effect { actual: None } => Ok(None),
        InstructionOutcome::Effect {
            actual:
                Some(EventFacts {
                    movement: Some(movement),
                    ..
                }),
        } if movement.previous == entry.source_id()?
            && movement.from
                == (Zone::Graveyard {
                    owner: entry.controller,
                })
            && movement.destination == Zone::Battlefield
            && movement.redirect.is_none()
            && movement.successor.card == movement.previous.card
            && movement.successor.face.is_front()
            && movement.previous.incarnation.checked_add(1)
                == Some(movement.successor.incarnation) =>
        {
            Ok(Some(movement))
        }
        _ => Err("invalid battlefield-entry movement outcome".into()),
    }
}
fn execute_delayed_trigger(
    txn: &mut RulesTxn,
    frame: Resolving,
    capture_from: Option<u32>,
) -> Result<(), String> {
    if let Some(producer) = capture_from {
        let outcome = frame
            .outcomes
            .get(producer as usize)
            .ok_or("missing delayed capture outcome")?;
        let entry = txn.entry(frame.stack_id)?;
        let capture = if let InstructionOutcome::Effect {
            actual:
                Some(EventFacts {
                    creation: Some(creation),
                    ..
                }),
        } = outcome
        {
            // CR 111.1, 614.16: every token the creation made, however
            // many a replacement made. Creating none captures nothing.
            let recipe = txn
                .program_for(entry)?
                .instructions
                .get(producer as usize)
                .and_then(Instruction::token_recipe)
                .ok_or("delayed capture without its creation")?;
            if creation.controller != entry.controller
                || !created_capture_holds(
                    txn,
                    entry.source_id()?,
                    entry.controller,
                    recipe,
                    &creation.objects,
                )
            {
                return Err("invalid delayed capture creation".into());
            }
            (!creation.objects.is_empty()).then(|| Capture::Created {
                created: creation.objects.clone(),
            })
        } else {
            RulesTxn::entry_move_outcome(entry, outcome)?.map(|actual| Capture::Moved {
                target: actual.previous,
                actual: actual.clone(),
            })
        };
        if capture.is_some() {
            txn.register_resolution_trigger(&frame, capture)?;
        }
    } else {
        txn.register_resolution_trigger(&frame, None)?;
    }
    txn.finish_instruction(frame, InstructionOutcome::Effect { actual: None })
}
fn collect_reflexive_payment(
    txn: &mut RulesTxn,
    cost: &ManaCost,
    batch: &CommittedBatch,
) -> Result<(), String> {
    let frame = txn.kernel_root()?.clone();
    let controller = txn.entry(frame.stack_id)?.controller;
    let [occurrence] = batch.occurrences.as_slice() else {
        return Err("reflexive payment must have one occurrence".into());
    };
    if !matches!(&occurrence.actual, EventFacts { player: Some(player), mana: Some(ManaChange { cost: Some(actual), .. }), .. }
            if *player == controller && actual == cost)
    {
        return Err("reflexive trigger requires actual payment".into());
    }
    txn.register_resolution_trigger(&frame, None)?;
    let witness = TriggerEventWitness::ResolutionPaid {
        player: controller,
        cost: cost.clone(),
    };
    let binding = txn.followup_event_binding(&witness)?;
    txn.fire_resolution_trigger(
        frame.stack_id,
        TriggerOccurrenceId::Batch(occurrence.id.clone()),
        witness,
        binding,
    )
}
fn collect_reflexive_move(
    txn: &mut RulesTxn,
    event: OccurrenceId,
    movement: MoveOutcome,
) -> Result<(), String> {
    let frame = txn.kernel_root()?.clone();
    if !txn.is_live(txn.entry(frame.stack_id)?.controller) {
        return Ok(());
    }
    txn.register_resolution_trigger(&frame, None)?;
    let witness = TriggerEventWitness::ResolutionMoved { movement };
    let binding = txn.followup_event_binding(&witness)?;
    txn.fire_resolution_trigger(
        frame.stack_id,
        TriggerOccurrenceId::Batch(event),
        witness,
        binding,
    )
}
fn collect_resolution_step(
    txn: &mut RulesTxn,
    event: &OccurrenceId,
    witness: &TriggerEventWitness,
) -> Result<(), String> {
    let TriggerEventWitness::StepBegan { turn, owner, .. } = witness else {
        return Ok(());
    };
    let stamp = Some(StepStamp {
        batch: event.batch,
        turn: turn.number,
    });
    match turn.step {
        TurnStep::End => txn.rules_mut().resolution_trigger_clock.end = stamp,
        TurnStep::Upkeep => {
            txn.rules_mut().resolution_trigger_clock.upkeep[owner.0 as usize] = stamp
        }
        _ => return Ok(()),
    }
    let mut ready = Vec::new();
    let unreserved = txn.remaining_stack_slots();
    for (&creator, row) in txn.state.rules.resolution_triggers.iter() {
        if row.retired || row.firing.is_some() || !txn.is_live(row.controller) {
            continue;
        }
        if let Node::Delayed { event: pattern, .. } = txn.resolution_trigger_node(row)?
            && row.due(pattern, turn.step, *owner, turn.number)
        {
            if ready.len() == unreserved {
                return txn.preflight_trigger_emission(ready.len() + 1);
            }
            ready.push(creator);
        }
    }
    if ready.is_empty() {
        return Ok(());
    }
    txn.preflight_trigger_emission(ready.len())?;
    let binding = txn.followup_event_binding(witness)?;
    for creator in ready {
        txn.fire_resolution_trigger(
            creator,
            TriggerOccurrenceId::Batch(event.clone()),
            witness.clone(),
            binding.clone(),
        )?;
    }
    Ok(())
}
fn fire_resolution_trigger(
    txn: &mut RulesTxn,
    creator: StackId,
    occurrence: TriggerOccurrenceId,
    witness: TriggerEventWitness,
    binding: triggers::EventBinding,
) -> Result<(), String> {
    let row = txn
        .state
        .rules
        .resolution_triggers
        .get(&creator)
        .ok_or("missing resolution trigger")?;
    if row.firing.is_some() || row.retired {
        return Err("resolution trigger already fired".into());
    }
    let (controller, source_facts) = (row.controller, row.source_facts.clone());
    let id = txn.enqueue_trigger(
        EffectiveTriggerAbility::Followup { creator },
        controller,
        Some(source_facts),
        None,
        None,
        None,
        (occurrence.clone(), witness.clone(), binding),
    )?;
    txn.rules_mut()
        .resolution_triggers
        .get_mut(&creator)
        .ok_or("missing resolution trigger")?
        .firing = Some(Firing {
        trigger: id,
        occurrence,
        witness,
    });
    txn.check_history_capacity()?;
    Ok(())
}
fn resolution_trigger_created_token(
    txn: &RulesTxn,
    source: ObjectId,
    needle: &TokenTemplate,
) -> Result<bool, String> {
    for (&creator, row) in txn.state.rules.resolution_triggers.iter() {
        if row.source != source || row.firing.is_none() {
            continue;
        }
        let program = txn.resolution_trigger_program(creator)?;
        if program.instructions.iter().any(|instruction| {
            match (super::tokens::creating_token_recipe(instruction), needle) {
                (
                    Some(mtg_contracts::kir::TokenSpec::Creature { spec }),
                    TokenTemplate::Created(wanted),
                ) => spec == wanted,
                (
                    Some(mtg_contracts::kir::TokenSpec::Predefined { kind }),
                    TokenTemplate::Predefined { kind: wanted },
                ) => kind == wanted,
                _ => false,
            }
        }) {
            return Ok(true);
        }
    }
    Ok(false)
}
fn captured_battlefield_objects(
    txn: &RulesTxn,
    frame: &Resolving,
) -> Result<Vec<ObjectId>, String> {
    let StackKind::Triggered {
        ability: EffectiveTriggerAbility::Followup { creator },
        ..
    } = txn.entry(frame.stack_id)?.kind
    else {
        return Err("captured permanent move has no delayed invocation".into());
    };
    let row = txn
        .state
        .rules
        .resolution_triggers
        .get(&creator)
        .ok_or("missing captured permanent move origin")?;
    let captured = match &row.capture {
        None => &[][..],
        Some(Capture::Moved { actual, .. }) => std::slice::from_ref(&actual.successor),
        Some(Capture::Created { created }) => created.as_slice(),
    };
    Ok(captured
        .iter()
        .copied()
        .filter(|target| {
            txn.current(*target)
                .is_ok_and(Object::present_on_battlefield)
        })
        .collect())
}
/// CR 111.1–2, 603.7c, 607.3: `created` is one creation's whole result:
/// distinct tokens with consecutive identities (allocated in creation
/// order, `tokens.rs`), each made by `source` with `recipe` and owned by
/// its creator `controller`, each still the incarnation that entered or
/// gone from the battlefield. Those still there entered together, and no
/// adjacent token of the same source entered with them. An earlier whole
/// creation of the same source and recipe is not told apart.
fn created_capture_holds(
    txn: &RulesTxn,
    source: ObjectId,
    controller: PlayerId,
    recipe: &mtg_contracts::kir::TokenSpec,
    created: &[ObjectId],
) -> bool {
    use mtg_contracts::kir::TokenSpec;
    let rules = &txn.state.rules;
    let made_here = |card: CardId| {
        rules.tokens.get(&card).is_some_and(|identity| {
            identity.source == source
                && match (&identity.spec, recipe) {
                    (TokenTemplate::Created(made), TokenSpec::Creature { spec }) => made == spec,
                    (TokenTemplate::Predefined { kind: made }, TokenSpec::Predefined { kind }) => {
                        made == kind
                    }
                    _ => false,
                }
        }) && rules
            .cards
            .get(&card)
            .is_some_and(|card| card.owner == controller)
    };
    let entered = |card: CardId| {
        rules
            .objects
            .get(&card)
            .filter(|object| object.id.incarnation == 0)
            .map(|object| object.battlefield_entry_timestamp)
    };
    let mut timestamp = None;
    for (index, member) in created.iter().enumerate() {
        let consecutive =
            index == 0 || created[index - 1].card.0.checked_add(1) == Some(member.card.0);
        if !consecutive
            || member.incarnation != 0
            || !member.face.is_front()
            || !made_here(member.card)
        {
            return false;
        }
        match rules.objects.get(&member.card) {
            Some(object) if object.id.incarnation == 0 => {
                if object.id != *member
                    || object.zone != Zone::Battlefield
                    || object.battlefield_entry_timestamp.is_none()
                    || timestamp.is_some_and(|t| Some(t) != object.battlefield_entry_timestamp)
                {
                    return false;
                }
                timestamp = object.battlefield_entry_timestamp;
            }
            _ => {}
        }
    }
    let (Some(first), Some(last)) = (created.first(), created.last()) else {
        return false;
    };
    timestamp.is_none_or(|t| {
        [first.card.0.checked_sub(1), last.card.0.checked_add(1)]
            .into_iter()
            .flatten()
            .map(CardId)
            .all(|card| !(made_here(card) && entered(card) == Some(Some(t))))
    })
}
fn execute_captured_permanent_move(
    txn: &mut RulesTxn,
    frame: Resolving,
    to: CapturedPermanentDestination,
    block: u32,
) -> Result<(), String> {
    let objects = txn.captured_battlefield_objects(&frame)?;
    let action = match to {
        CapturedPermanentDestination::Exile => wipes::SetMove::Exile,
        CapturedPermanentDestination::OwnersHand => wipes::SetMove::Hand,
    };
    txn.move_board_objects(frame, objects, action, block, false)
}

impl RulesTxn {
    #[inline]
    fn resolution_triggers_in_flight(&self) -> BTreeSet<StackId> {
        resolution_triggers_in_flight(self)
    }

    #[inline]
    pub(super) fn retire_resolution_triggers(&mut self) {
        retire_resolution_triggers(self)
    }

    #[inline]
    pub(super) fn resolution_trigger_history_charge(&self) -> usize {
        resolution_trigger_history_charge(self)
    }

    #[inline]
    pub(super) fn validate_resolution_trigger_invocation(
        &self,
        creator: StackId,
        source: ObjectId,
        controller: PlayerId,
        id: TriggerId,
        occurrence: &TriggerOccurrenceId,
        witness: &TriggerEventWitness,
    ) -> Result<(), String> {
        validate_resolution_trigger_invocation(
            self, creator, source, controller, id, occurrence, witness,
        )
    }

    #[inline]
    pub(super) fn validate_resolution_triggers(&self) -> Result<(), String> {
        validate_resolution_triggers(self)
    }
}

fn resolution_triggers_in_flight(txn: &RulesTxn) -> BTreeSet<StackId> {
    let creator = |ability| match ability {
        EffectiveTriggerAbility::Followup { creator } => Some(creator),
        EffectiveTriggerAbility::Intrinsic { .. }
        | EffectiveTriggerAbility::Granted { .. }
        | EffectiveTriggerAbility::Rule { .. } => None,
    };
    let rules = &txn.state.rules;
    rules
        .pending_triggers
        .iter()
        .filter_map(|trigger| creator(trigger.ability))
        .chain(
            rules
                .stack
                .iter()
                .chain(rules.detached.values())
                .filter_map(|entry| match entry.kind {
                    StackKind::Triggered { ability, .. } => creator(ability),
                    _ => None,
                }),
        )
        .collect()
}
fn retire_resolution_triggers(txn: &mut RulesTxn) {
    if txn.state.rules.resolution_triggers.is_empty() {
        return;
    }
    let in_flight = txn.resolution_triggers_in_flight();
    let retired: Vec<_> = txn
        .state
        .rules
        .resolution_triggers
        .iter()
        .filter_map(|(&id, row)| {
            (!row.retired
                && (row.firing.is_some() || !txn.is_live(row.controller))
                && !in_flight.contains(&id))
            .then_some(id)
        })
        .collect();
    if !retired.is_empty() {
        let rows = &mut txn.rules_mut().resolution_triggers;
        for id in retired {
            rows.get_mut(&id)
                .expect("collected from the same table")
                .retired = true;
        }
    }
}
fn resolution_trigger_history_charge(txn: &RulesTxn) -> usize {
    txn.state
        .rules
        .resolution_triggers
        .values()
        .fold(0usize, |total, row| {
            total.saturating_add(stored_history::payload_charge(row))
        })
}
fn validate_resolution_trigger_invocation(
    txn: &RulesTxn,
    creator: StackId,
    source: ObjectId,
    controller: PlayerId,
    id: TriggerId,
    occurrence: &TriggerOccurrenceId,
    witness: &TriggerEventWitness,
) -> Result<(), String> {
    let row = txn
        .state
        .rules
        .resolution_triggers
        .get(&creator)
        .ok_or("missing resolution trigger origin")?;
    if row.retired
        || row.source != source
        || row.controller != controller
        || !row.firing.as_ref().is_some_and(|f| {
            f.trigger == id && &f.occurrence == occurrence && &f.witness == witness
        })
    {
        return Err("resolution trigger firing provenance invariant".into());
    }
    Ok(())
}
fn validate_resolution_triggers(txn: &RulesTxn) -> Result<(), String> {
    let rules = &txn.state.rules;
    let clock = &rules.resolution_trigger_clock;
    let seated = |player| rules.original_seating.contains(&player);
    for stamp in clock.end.iter().chain(clock.upkeep.iter().flatten()) {
        if stamp.batch >= rules.next_batch_id || stamp.turn > rules.turn.number {
            return Err("resolution trigger step clock invariant".into());
        }
    }
    let in_flight = txn.resolution_triggers_in_flight();
    let mut consumed_ids = BTreeSet::new();
    for (&creator, row) in &rules.resolution_triggers {
        if creator.0 >= rules.next_stack_id
                || row.first_batch > rules.next_batch_id
                || row.turn == 0
                || row.turn > rules.turn.number
                || !seated(row.controller)
                || row.source != row.source_facts.object
                || rules.objects.get(&row.source.card).is_some_and(|object| {
                    object.id.incarnation < row.source.incarnation
                        || (object.id == row.source && object.zone != row.source_facts.zone)
                })
                || rules
                    .cards
                    .get(&row.source.card)
                    .is_none_or(|card| card.owner != row.source_facts.owner)
                || !seated(row.source_facts.controller)
                || !seated(row.source_facts.default_controller)
                || (!row.retired && row.firing.is_none() && !txn.is_live(row.controller))
                || (row.retired && row.firing.is_none() && txn.is_live(row.controller))
                || in_flight.contains(&creator) != (row.firing.is_some() && !row.retired)
                // CR 712.18: only a transforming card changes face or count.
                || ((row.source_face != row.source.face || row.source_transforms > 0)
                    && !txn.definition(row.source.card)?.transforms())
                || rules.objects.get(&row.source.card).is_some_and(|object| {
                    object.id == row.source && object.transforms < row.source_transforms
                })
        {
            return Err("resolution trigger origin invariant".into());
        }
        txn.validate_fact_identity(&row.source_facts)?;
        let from_completion = row.creator_program == CreatorProgram::PermanentCompletion;
        if matches!(
            row.creator_program,
            CreatorProgram::Spell { .. } | CreatorProgram::PermanentCompletion
        ) && (row.source_facts.zone != Zone::Stack
            || row.source_facts.controller != row.controller)
        {
            return Err("resolution trigger spell controller invariant".into());
        }
        if let Ok(entry) = txn.entry(creator)
            && (entry.source_id()? != row.source
                || entry.controller != row.controller
                || CreatorProgram::of(entry)? != row.creator_program
                || entry.paid.is_none()
                || !rules.frame.holds(&rules.frames, creator))
        {
            return Err("resolution trigger creator invocation invariant".into());
        }
        if let Some(firing) = &row.firing
            && (firing.trigger.0 >= rules.next_trigger_id || !consumed_ids.insert(firing.trigger))
        {
            return Err("duplicate or invalid resolution trigger firing".into());
        }
        match txn.resolution_trigger_node(row)? {
            Node::Delayed {
                event,
                capture_from,
                ..
            } => {
                // CR 111.1, 603.7c: the instruction whose result was captured.
                let producer = capture_from
                    .map(|index| txn.resolution_trigger_producer(row, index))
                    .transpose()?;
                if let Some(Capture::Created { created }) = &row.capture {
                    let holds = !from_completion
                        && *event == DelayedEvent::NextEndStep
                        && matches!(
                            row.creator_program,
                            CreatorProgram::Activated { .. }
                                | CreatorProgram::Granted { .. }
                                | CreatorProgram::Triggered { .. }
                        )
                        && producer
                            .and_then(Instruction::token_recipe)
                            .is_some_and(|recipe| {
                                created_capture_holds(
                                    txn,
                                    row.source,
                                    row.controller,
                                    recipe,
                                    created,
                                )
                            });
                    if !holds {
                        return Err("resolution trigger created capture invariant".into());
                    }
                } else if let Some(Capture::Moved {
                    target,
                    actual: movement,
                }) = &row.capture
                {
                    let capture_target = *target;
                    let landed = Zone::Battlefield;
                    let bound = match event {
                        DelayedEvent::NextEndStep if from_completion => {
                            movement.from == Zone::Stack && capture_target == row.source
                        }
                        DelayedEvent::NextEndStep if capture_from.is_some() => {
                            movement.from
                                == (Zone::Graveyard {
                                    owner: row.controller,
                                })
                                && capture_target == row.source
                                && row.source_facts.owner == row.controller
                                && producer.is_some_and(|i| i.token_recipe().is_none())
                        }
                        _ => false,
                    };
                    if !bound
                        || movement.previous != capture_target
                        || movement.destination != landed
                        || movement.successor.card != capture_target.card
                        || !movement.successor.face.is_front()
                        || capture_target.incarnation.checked_add(1)
                            != Some(movement.successor.incarnation)
                        || txn.copiable_definition(capture_target).is_err()
                        || txn.current(movement.previous).is_ok()
                        || rules
                            .objects
                            .get(&capture_target.card)
                            .is_some_and(|object| {
                                object.id.incarnation < movement.successor.incarnation
                                    || (object.id.incarnation == movement.successor.incarnation
                                        && (object.id != movement.successor
                                            || object.zone != landed))
                            })
                    {
                        return Err("resolution trigger captured incarnation invariant".into());
                    }
                } else if from_completion || capture_from.is_some() {
                    return Err("resolution trigger lacks captured movement".into());
                }
                let after = |stamp: &StepStamp| stamp.batch >= row.first_batch;
                let due = match event {
                    DelayedEvent::NextEndStep => clock.end.as_ref().is_some_and(after),
                    DelayedEvent::NextTurnUpkeep => clock
                        .upkeep
                        .iter()
                        .flatten()
                        .any(|stamp| after(stamp) && stamp.turn > row.turn),
                    DelayedEvent::NextUpkeep { .. } => clock.upkeep[row.controller.0 as usize]
                        .as_ref()
                        .is_some_and(after),
                    _ => return Err("unsupported delayed trigger event".into()),
                };
                if let Some(firing) = &row.firing {
                    let (
                        TriggerOccurrenceId::Batch(event_id),
                        TriggerEventWitness::StepBegan {
                            turn,
                            owner,
                            active,
                        },
                    ) = (&firing.occurrence, &firing.witness)
                    else {
                        return Err("invalid delayed trigger occurrence".into());
                    };
                    let last = match turn.step {
                        TurnStep::End => clock.end,
                        TurnStep::Upkeep if seated(*owner) => clock.upkeep[owner.0 as usize],
                        _ => None,
                    };
                    if !due
                        || !seated(*owner)
                        || active.is_some_and(|p| p != *owner)
                        || event_id.batch < row.first_batch
                        || turn.number < row.turn
                        || !row.due(event, turn.step, *owner, turn.number)
                        || last.is_none_or(|stamp| {
                            stamp.batch < event_id.batch
                                || stamp.turn < turn.number
                                || ((stamp.turn == turn.number) != (stamp.batch == event_id.batch))
                        })
                    {
                        return Err("delayed trigger step evidence invariant".into());
                    }
                } else if due && !row.retired {
                    return Err("delayed trigger already passed its matching step".into());
                }
            }
            Node::Reflexive {
                when: mtg_contracts::kir::ReflexiveWhen::PaidMana { payment },
                ..
            } => {
                if row.capture.is_some()
                    || !matches!(&row.firing,
                        Some(Firing { occurrence: TriggerOccurrenceId::Batch(event), witness: TriggerEventWitness::ResolutionPaid { player, cost }, .. })
                        if event.path.is_empty() && event.batch.checked_add(1) == Some(row.first_batch)
                            && *player == row.controller && cost == payment)
                {
                    return Err("reflexive trigger payment evidence invariant".into());
                }
            }
            Node::Reflexive {
                when: mtg_contracts::kir::ReflexiveWhen::Moved { step, to },
                ..
            } => {
                let Some(Firing {
                    occurrence: TriggerOccurrenceId::Batch(event),
                    witness: TriggerEventWitness::ResolutionMoved { movement },
                    ..
                }) = &row.firing
                else {
                    return Err("reflexive trigger is missing movement evidence".into());
                };
                let expected = RulesTxn::result_zone(*to);
                use mtg_contracts::kir::{Atom, EventObjectRole, EventPattern, Ref, SetExpr, Verb};
                let Node::Seq(nodes) = txn.resolution_trigger_root(row)? else {
                    return Err("reflexive movement without its sequence".into());
                };
                let Some((
                    Verb::Move {
                        what: SetExpr::One { object },
                        ..
                    },
                    _,
                )) = nodes
                    .get(*step as usize)
                    .and_then(mtg_contracts::kir::step_producer_verb)
                else {
                    return Err("reflexive movement without its producer".into());
                };
                let matching_subject = match object {
                    Ref::Source => movement.previous == row.source,
                    Ref::EventObject {
                        role: EventObjectRole::ZoneChangeSuccessor,
                    } if let CreatorProgram::Triggered { index } = row.creator_program => {
                        let definition = txn.face_definition(row.source.card, row.source_face)?;
                        let origin = definition
                            .triggered
                            .get(index as usize)
                            .ok_or("missing reflexive event source")?;
                        match origin.condition.pattern() {
                            EventPattern::Dies { object }
                                if object.0.contains(&Atom::Is {
                                    object: Ref::Source,
                                }) =>
                            {
                                movement.previous.card == row.source.card
                                    && row.source.incarnation.checked_add(1)
                                        == Some(movement.previous.incarnation)
                                    && matches!(movement.from, Zone::Graveyard { .. })
                            }
                            EventPattern::Enters { object }
                                if object.0.contains(&Atom::Is {
                                    object: Ref::Source,
                                }) =>
                            {
                                movement.previous == row.source
                                    && movement.from == Zone::Battlefield
                            }
                            _ => true,
                        }
                    }
                    _ => true,
                };
                if row.capture.is_some()
                    || !matching_subject
                    || event.batch >= row.first_batch
                    || movement.destination != expected
                    || movement.redirect.as_ref().is_some_and(|redirect| {
                        redirect.proposed_destination != expected
                            || redirect.destination != expected
                    })
                    || movement.previous.card != movement.successor.card
                    || movement.previous.incarnation.checked_add(1)
                        != Some(movement.successor.incarnation)
                    || movement.from == movement.destination
                    || !rules.cards.contains_key(&movement.previous.card)
                    || txn.current(movement.previous).is_ok()
                    || rules
                        .objects
                        .get(&movement.successor.card)
                        .is_some_and(|current| {
                            current.id.incarnation < movement.successor.incarnation
                                || (current.id.incarnation == movement.successor.incarnation
                                    && (current.id != movement.successor
                                        || current.zone != expected))
                        })
                {
                    return Err("reflexive trigger movement evidence invariant".into());
                }
            }
            _ => return Err("invalid resolution trigger origin node".into()),
        }
    }
    Ok(())
}
