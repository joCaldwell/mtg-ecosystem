//! Public resolution choices for returning objects, copying tokens, adding
//! counters, and attachment (CR 608.2c-d, 701.3, 701.34, 701.36, 800.4a).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;
use mtg_contracts::kir::{ChoiceSubjects, SubjectChoiceAction};

impl RulesTxn {
    #[inline]
    fn attachment_choice_subjects(
        &self,
        frame: &Resolving,
        from: &ChoiceSubjects,
    ) -> Result<Vec<ObjectId>, String> {
        attachment_choice_subjects(self, frame, from)
    }

    #[inline]
    pub(in crate::engine) fn subject_choice_spec(
        &self,
        frame: &Resolving,
    ) -> Result<(&ChoiceSubjects, SubjectChoiceAction, u32), String> {
        subject_choice_spec(self, frame)
    }

    #[inline]
    pub(in crate::engine) fn subject_choice_request(
        &self,
        frame: &Resolving,
    ) -> Result<Option<Decision<Rules>>, String> {
        subject_choice_request(self, frame)
    }

    #[inline]
    pub(in crate::engine) fn subject_choice_step(
        &mut self,
        frame: Resolving,
    ) -> Result<(), String> {
        subject_choice_step(self, frame)
    }
}

fn attachment_choice_subjects(
    txn: &RulesTxn,
    frame: &Resolving,
    from: &ChoiceSubjects,
) -> Result<Vec<ObjectId>, String> {
    use mtg_contracts::kir::ResultZone;
    let ChoiceSubjects::Objects {
        set:
            SetExpr::LiveResult {
                step,
                zone: ResultZone::Battlefield,
                filter,
            },
    } = from
    else {
        return Err("attachment choice needs live battlefield results".into());
    };
    if !filter.is_empty() {
        return Err("attachment choice reads every live battlefield result".into());
    }
    let entry = txn.entry(frame.stack_id)?;
    if !txn.is_live(entry.controller) {
        return Ok(vec![]);
    }
    let Some(outcome) = frame.outcomes.get(*step as usize) else {
        return Err("missing attachment step result".into());
    };
    let mut objects = Vec::new();
    if let InstructionOutcome::Effect {
        actual: Some(facts),
    } = outcome
        && let Some(creation) = &facts.creation
    {
        for &object in &creation.objects {
            let identity = txn
                .state
                .rules
                .tokens
                .get(&object.card)
                .ok_or("missing attachment creation result")?;
            let valid_template = match &identity.spec {
                tokens::TokenTemplate::Created(spec) => creation.token.as_deref() == Some(spec),
                tokens::TokenTemplate::Predefined { kind } => creation.predefined == Some(*kind),
                tokens::TokenTemplate::TokenCopy { original } => {
                    creation.original == Some(*original)
                }
                tokens::TokenTemplate::SpellCopy { .. } => false,
            };
            if object.incarnation != 0
                || Some(identity.source) != entry.source
                || creation.controller != entry.controller
                || !valid_template
            {
                return Err("attachment choice has invalid creation results".into());
            }
            objects.push(object);
        }
    }
    objects.extend(
        outcome
            .moves()
            .filter(|movement| {
                movement.destination == Zone::Battlefield
                    && movement
                        .redirect
                        .as_ref()
                        .is_none_or(|redirect| redirect.proposed_destination == Zone::Battlefield)
            })
            .map(|movement| movement.successor),
    );
    let mut subjects = Vec::new();
    for object in objects {
        if txn.resolution_attachment_legal(entry.source_id()?, object)? {
            subjects.push(object);
        }
    }
    Ok(subjects)
}
fn subject_choice_spec<'txn>(
    txn: &'txn RulesTxn,
    frame: &Resolving,
) -> Result<(&'txn ChoiceSubjects, SubjectChoiceAction, u32), String> {
    let Some(Instruction::Kernel {
        node: Node::ChooseSubjects { from, action },
        source_block,
    }) = txn
        .program_for(txn.entry(frame.stack_id)?)?
        .instructions
        .get(frame.cursor as usize)
    else {
        return Err("missing resolution subject choice instruction".into());
    };
    Ok((from, *action, *source_block))
}
fn subject_choice_request(
    txn: &RulesTxn,
    frame: &Resolving,
) -> Result<Option<Decision<Rules>>, String> {
    let (from, action, _) = txn.subject_choice_spec(frame)?;
    let player = txn.entry(frame.stack_id)?.controller;
    if !txn.is_live(player) {
        return Ok(None);
    }
    match from {
        ChoiceSubjects::Objects {
            set: SetExpr::Matching { zone, filter },
        } => {
            let (objects, _) = txn.kernel_set(frame, zone, filter)?;
            Ok((!objects.is_empty())
                .then(|| txn.pick_objects(player, Reason::ResolveObjectChoice, objects, 1)))
        }
        from @ ChoiceSubjects::Objects {
            set: SetExpr::LiveResult { .. },
        } if action == SubjectChoiceAction::AttachSource => {
            let objects = txn.attachment_choice_subjects(frame, from)?;
            Ok((objects.len() > 1)
                .then(|| txn.pick_objects(player, Reason::ResolveObjectChoice, objects, 1)))
        }
        ChoiceSubjects::Objects { .. } => Err("invalid resolution object choice set".into()),
        ChoiceSubjects::CounterHolders => {
            let candidates: Vec<_> = txn
                .state
                .rules
                .objects
                .values()
                .filter(|row| txn.has_object_counters(row.id))
                .map(|row| Candidate::Object { object: row.id })
                .chain(
                    txn.live_players()
                        .into_iter()
                        .filter(|player| txn.has_player_counters(*player))
                        .map(|player| Candidate::Player { player }),
                )
                .collect();
            Ok((!candidates.is_empty()).then(|| {
                let max = candidates.len() as u32;
                txn.pick(player, Reason::ResolveEntityChoice, candidates, 0, max)
            }))
        }
    }
}
fn subject_choice_step(txn: &mut RulesTxn, frame: Resolving) -> Result<(), String> {
    let (from, action, source_block) = txn.subject_choice_spec(&frame)?;
    if action == SubjectChoiceAction::AttachSource {
        let subjects = txn.attachment_choice_subjects(&frame, from)?;
        let selected = match subjects.as_slice() {
            [] => None,
            [only] => Some(*only),
            _ => {
                let pending = txn
                    .rules_mut()
                    .pending
                    .take()
                    .ok_or("missing attachment choice")?;
                txn.validate_pending(&pending)?;
                Some(pending.object()?)
            }
        };
        let actual = if let Some(target) = selected {
            let source = txn.entry(frame.stack_id)?.source_id()?;
            txn.attach_during_resolution(&frame, source, target, source_block)?
        } else {
            None
        };
        return txn.finish_instruction(frame, InstructionOutcome::Effect { actual });
    }
    let Some(request) = txn.subject_choice_request(&frame)? else {
        txn.rules_mut().pending = None;
        return txn.finish_instruction(frame, InstructionOutcome::Effect { actual: None });
    };
    let pending = txn
        .rules_mut()
        .pending
        .take()
        .ok_or("missing subject choice")?;
    let cause = txn.instruction_cause(&frame, source_block)?;
    match action {
        SubjectChoiceAction::AttachSource => unreachable!("handled before requesting a choice"),
        SubjectChoiceAction::ReturnToOwnerHand => {
            txn.validate_pending(&pending)?;
            txn.return_chosen_to_owner_hand(frame, pending.object()?, source_block)
        }
        SubjectChoiceAction::CopyToken => {
            txn.validate_pending(&pending)?;
            let actual = txn.commit(
                ProposedEvent::CreateTokens {
                    controller: request.player,
                    source: txn.entry(frame.stack_id)?.source_id()?,
                    count: 1,
                    spec: TokenCreationSpec::Copy {
                        original: pending.object()?,
                    },
                    tapped: false,
                },
                cause,
            )?;
            txn.finish_instruction(
                frame,
                InstructionOutcome::Effect {
                    actual: Some(actual),
                },
            )
        }
        SubjectChoiceAction::AddExistingCounters { amount } => {
            // CR 800.4a: replacement ordering can lose members of the
            // accepted selection while retaining the rest.
            let entities = pending
                .entities()?
                .into_iter()
                .filter(|entity| match entity {
                    TargetEntity::Object { object } => txn.has_object_counters(*object),
                    TargetEntity::Player { player } => txn.has_player_counters(*player),
                })
                .collect();
            txn.add_existing_counters(frame, entities, Quantity::from(i64::from(amount)), cause)
        }
    }
}
