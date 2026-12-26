//! CR 603.8: state triggers.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt

use super::*;

impl RulesTxn {
    /// CR 603.8: every state trigger whose condition holds now and that has
    /// no instance pending or on the stack, in object-id order.
    #[inline]
    pub(in crate::engine) fn collect_state_triggers(&mut self) -> Result<(), String> {
        collect_state_triggers_impl(self)
    }
}

/// The battlefield objects whose copiable values print a state trigger.
/// Only a printed ability can be one: a grant or quoted ability never lowers
/// to a state trigger, so layered abilities add none outside this index.
fn state_trigger_sources(txn: &RulesTxn) -> Arc<[ObjectId]> {
    txn.state
        .rules
        .state_trigger_source_cache()
        .get_or_init(|| {
            txn.state
                .rules
                .objects
                .values()
                .filter(|object| object.present_on_battlefield())
                .filter(|object| {
                    txn.copiable_definition(object.id).is_ok_and(|definition| {
                        definition
                            .triggered
                            .iter()
                            .any(|ability| ability.condition.state().is_some())
                    })
                })
                .map(|object| object.id)
                .collect()
        })
        .clone()
}

/// CR 603.8: a state trigger doesn't trigger again while its earlier
/// instance from this incarnation waits to be put on the stack or is on it.
fn instance_exists(
    txn: &RulesTxn,
    source: ObjectId,
    held: &ability_layers::HeldTrigger<'_>,
) -> bool {
    let event = TriggerOccurrenceId::State(StateOccurrenceId {
        state_source: source,
    });
    txn.state
        .rules
        .pending_triggers
        .iter()
        .any(|pending| {
            pending.ability == held.ability && pending.source_key == held.key && pending.event == event
        })
        // CR 608.2m: an entry still resolving after it left the stack
        // hasn't finished resolving yet.
        || txn
            .state
            .rules
            .stack
            .iter()
            .chain(txn.state.rules.detached.values())
            .any(|entry| {
            matches!(
                &entry.kind,
                StackKind::Triggered { ability: stacked, event: stacked_event, .. }
                    if *stacked == held.ability
                        && entry.source_key == held.key
                        && *stacked_event == event
            )
        })
}

fn collect_state_triggers_impl(txn: &mut RulesTxn) -> Result<(), String> {
    if !txn.card_index.data.state_triggers {
        return Ok(());
    }
    let sources = state_trigger_sources(txn);
    for &source in sources.iter() {
        let mut triggered = vec![];
        {
            let object = txn.current(source)?;
            for held in txn.object_triggered_abilities(source)? {
                let Some(condition) = held.definition.condition.state() else {
                    continue;
                };
                if !instance_exists(txn, source, &held)
                    && txn.rule_holds(object.into(), Some(condition))?
                {
                    triggered.push((held.ability, held.key));
                }
            }
        }
        for ability in triggered {
            // CR 603.3a: the source's controller controls it.
            let facts = txn.object_before(source)?;
            let granted_by = ability
                .0
                .granted()
                .map(|grant| ability_layers::GrantedBy::read(txn, grant))
                .transpose()?;
            txn.enqueue_trigger(
                ability,
                facts.controller.into(),
                Some(facts),
                granted_by,
                None,
                None,
                (
                    TriggerOccurrenceId::State(StateOccurrenceId {
                        state_source: source,
                    }),
                    TriggerEventWitness::State,
                    EventBinding::default(),
                    0,
                ),
            )?;
        }
    }
    Ok(())
}
