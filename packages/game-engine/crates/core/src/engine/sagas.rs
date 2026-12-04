//! Saga rules. CR 505.4, 704.5s, 714.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;
use mtg_contracts::kir::CounterKind;

impl RulesTxn {
    /// CR 714.2d: only the chapter abilities the Saga currently has count.
    #[inline]
    fn final_chapter(&self, object: &Object, sources: Option<&[CardId]>) -> Result<u32, String> {
        final_chapter(self, object, sources)
    }

    /// CR 505.4, 714.3c: one simultaneous placement before priority.
    #[inline]
    pub(super) fn main_phase_lore_group(&self) -> Result<Option<EventGroup>, String> {
        main_phase_lore_group(self)
    }

    /// CR 704.5s, 714.4: any chapter still waiting for placement or on the
    /// stack protects its source incarnation, even when its abilities change.
    #[inline]
    pub(super) fn saga_sacrifice(
        &self,
        object: &Object,
        sources: Option<&[CardId]>,
    ) -> Result<Option<ProposedEvent>, String> {
        saga_sacrifice(self, object, sources)
    }
}

fn final_chapter(
    txn: &RulesTxn,
    object: &Object,
    sources: Option<&[CardId]>,
) -> Result<u32, String> {
    if !object.present_on_battlefield() || object.face_down {
        return Ok(0);
    }
    let definition = txn.copiable_definition(object.id)?;
    if !definition.characteristics.has_subtype("Saga")
        || !txn
            .structural_characteristics(object.id)?
            .has_subtype("Saga")
        || txn.printed_abilities_lost_with_sources(object.id, sources)?
    {
        return Ok(0);
    }
    Ok(definition
        .triggered
        .iter()
        .filter_map(|a| a.chapter)
        .max()
        .unwrap_or(0))
}
fn main_phase_lore_group(txn: &RulesTxn) -> Result<Option<EventGroup>, String> {
    let Some(player) = txn.state.rules.active else {
        return Ok(None);
    };
    if txn.state.rules.turn.step != TurnStep::PrecombatMain
        || !matches!(txn.state.rules.frame, Frame::EnterStep)
    {
        return Err("lore turn action outside precombat main entry".into());
    }
    let sources = txn.static_source_index();
    let mut occurrences = vec![];
    for object in txn
        .state
        .rules
        .objects
        .values()
        .filter(|o| o.controller == player)
    {
        if txn.final_chapter(object, Some(&sources))? != 0 {
            occurrences.push(ProposedEvent::PutCounters {
                object: object.id,
                counters: vec![CounterAmount {
                    counter: CounterKind::Lore,
                    amount: Quantity::from(1),
                }],
            });
        }
    }
    Ok((!occurrences.is_empty()).then_some(EventGroup::Simultaneous { occurrences }))
}
fn saga_sacrifice(
    txn: &RulesTxn,
    object: &Object,
    sources: Option<&[CardId]>,
) -> Result<Option<ProposedEvent>, String> {
    let lore = object.counter_count(&CounterKind::Lore);
    if lore == Quantity::zero() {
        return Ok(None);
    }
    let final_chapter = txn.final_chapter(object, sources)?;
    if final_chapter == 0 || lore < Quantity::from(i64::from(final_chapter)) {
        return Ok(None);
    }
    let pending = txn
        .state
        .rules
        .pending_triggers
        .iter()
        .filter_map(|trigger| {
            (trigger.source == Some(object.id)).then_some((trigger.source_face, trigger.ability))
        });
    let stacked = txn
        .state
        .rules
        .stack
        .iter()
        .filter_map(|entry| match entry.kind {
            StackKind::Triggered { ability, .. } if entry.source == Some(object.id) => {
                Some((entry.source_face, ability))
            }
            _ => None,
        });
    for (face, ability) in pending.chain(stacked) {
        if matches!(ability, EffectiveTriggerAbility::Intrinsic { .. })
            && txn
                .effective_trigger(object.id, face, ability)?
                .chapter
                .is_some()
        {
            return Ok(None);
        }
    }
    Ok(Some(ProposedEvent::Sacrifice {
        object: object.id,
        player: object.controller,
    }))
}
