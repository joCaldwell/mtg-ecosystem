//! Proliferate's public resolution choice (CR 608.2c-d, 701.34, 800.4a).
//! CAP-10 slice 2d folds it into `Choose` and deletes this module.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;
use mtg_contracts::kir::{ChoiceSubjects, SubjectChoiceAction};

impl RulesTxn {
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
    let (from, _, _) = txn.subject_choice_spec(frame)?;
    let player = txn.entry(frame.stack_id)?.controller;
    if !txn.is_live(player) {
        return Ok(None);
    }
    match from {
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
    let (_, action, source_block) = txn.subject_choice_spec(&frame)?;
    if txn.subject_choice_request(&frame)?.is_none() {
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
