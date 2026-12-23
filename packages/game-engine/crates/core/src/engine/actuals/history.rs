//! History reduction from committed actuals (`reduce_history`, `exiling_instruction`).
use mtg_contracts::Instruction;

use crate::engine::history_query::{CompletedSpell, ExilingInstruction, HistoryFact, HistoryId};
use crate::engine::{BatchCause, DamageKind, DamageRecipient, RulesTxn, Zone};

use super::{Actual, DrawStatus, Facet, FacetKind, LedgerDelta, MoveKind, Root, ZoneAction};

impl RulesTxn {
    /// CR 119.9, 603.6a, 603.10a, 700.4: keep the actual action and its
    /// appropriate pre- or post-event appearance exactly once.
    #[inline]
    pub(crate) fn reduce_history<'a>(
        &self,
        actuals: impl IntoIterator<Item = &'a Actual>,
    ) -> Result<LedgerDelta, String> {
        reduce_history(self, actuals)
    }
}

fn reduce_history<'a>(
    txn: &RulesTxn,
    actuals: impl IntoIterator<Item = &'a Actual>,
) -> Result<LedgerDelta, String> {
    let mut delta = LedgerDelta::default();
    for actual in actuals {
        let mut push = |player, fact| {
            delta.records.push(txn.history_record(
                HistoryId::Actual(actual.id.clone()),
                player,
                fact,
            ));
        };
        if let Some(entrant) = actual.entrant() {
            let appearance = txn.object_before(entrant)?;
            let resolved = match (actual.facet(FacetKind::Moved), &actual.cause) {
                (
                    Some(Facet::Moved {
                        change,
                        how: MoveKind::Resolved { stack_id },
                        ..
                    }),
                    BatchCause::SpellCompletion { player, .. },
                ) => Some((change, *stack_id, *player)),
                _ => None,
            };
            let completed_cast = resolved.and_then(|(change, stack_id, player)| {
                txn.state.rules.history.cast(stack_id).and_then(|cast| {
                    (cast.spell.object == Some(change.previous) && cast.spell.controller == player)
                        .then_some(stack_id)
                })
            });
            // CR 107.3m, 400.7d, 608.3f, 707.10: the resolving spell, cast or
            // copied, is still owned by its detached entry until the
            // rule step commits.
            let completing_spell = resolved
                .map(|(_, stack_id, _)| CompletedSpell::from_entry(txn, txn.entry(stack_id)?))
                .transpose()?;
            push(
                appearance.controller,
                HistoryFact::Moved {
                    from: actual.zone_change().map(|change| change.from),
                    to: Some(Zone::Battlefield),
                    appearance: Box::new((&appearance).into()),
                    completed_cast,
                    completing_spell,
                    exiling_instruction: None,
                    state_based: false,
                },
            );
        }
        if let Some((prior, _)) = actual.departure() {
            push(
                prior.controller,
                HistoryFact::Moved {
                    from: Some(Zone::Battlefield),
                    to: actual.zone_change().map(|change| change.destination),
                    appearance: Box::new(prior.into()),
                    completed_cast: None,
                    completing_spell: None,
                    exiling_instruction: exiling_instruction(txn, actual),
                    state_based: actual.origin.root == Root::StateBased,
                },
            );
        }
        // CR 701.21a: the sacrifice and its departure share one member, as
        // trigger collection pairs them. The actor is the sacrificing player.
        if let Some(Facet::ZoneAction(ZoneAction::Sacrifice { player })) =
            actual.facet(FacetKind::ZoneAction)
        {
            let (prior, _) = actual.departure().ok_or("missing sacrifice prior")?;
            push(
                *player,
                HistoryFact::Sacrificed {
                    appearance: Box::new(prior.into()),
                },
            );
        }
        if let Some(Facet::Created { creator, .. }) = actual.facet(FacetKind::Created) {
            push(*creator, HistoryFact::CreatedToken {});
        }
        if let Some(Facet::Life(change)) = actual.facet(FacetKind::Life)
            && change.current != change.previous
        {
            push(
                change.player,
                HistoryFact::Life {
                    gain: change.current > change.previous,
                    amount: change.amount(),
                },
            );
        }
        if let Some(Facet::ZoneAction(ZoneAction::Discard { player, cycled })) =
            actual.facet(FacetKind::ZoneAction)
        {
            let card = match actual.facet(FacetKind::Moved) {
                Some(Facet::Moved { change, .. })
                    if matches!(change.destination, Zone::Graveyard { .. }) =>
                {
                    Some(change.successor)
                }
                _ => None,
            };
            let cycled = *cycled;
            push(*player, HistoryFact::Discarded { cycled, card });
        }
        if let Some(Facet::Draw {
            player,
            status: DrawStatus::Completed,
        }) = actual.facet(FacetKind::Draw)
        {
            push(*player, HistoryFact::Drew {});
        }
        if let Some(Facet::KeywordAction {
            player,
            action,
            completion,
        }) = actual.facet(FacetKind::KeywordAction)
        {
            push(
                *player,
                HistoryFact::KeywordAction {
                    action: *action,
                    completion: completion.clone(),
                },
            );
        }
        if let Some(Facet::Damage {
            kind,
            hit,
            resolving_source,
            ..
        }) = actual.facet(FacetKind::Damage)
            && let DamageRecipient::Player { player } = hit.recipient
        {
            let source = txn.settled_damage_source(hit, resolving_source.as_deref())?;
            push(
                player,
                HistoryFact::Damaged {
                    source: Box::new(source.as_deref().unwrap_or(&hit.source).into()),
                    combat: *kind == DamageKind::Combat,
                    amount: hit.amount.clone(),
                },
            );
        }
    }
    Ok(delta)
}

/// CR 400.7j, 603.7c: the receipt joins the committing instruction's
/// cause to this actual departure, independent of the configured trace.
fn exiling_instruction(txn: &RulesTxn, actual: &Actual) -> Option<ExilingInstruction> {
    let movement = actual.zone_change()?;
    if movement.from != Zone::Battlefield || movement.destination != Zone::Exile {
        return None;
    }
    let BatchCause::Instruction {
        stack_id,
        cursor,
        source_block,
        source: Some(source),
        ..
    } = actual.cause
    else {
        return None;
    };
    let program = txn.program_for(txn.entry(stack_id).ok()?).ok()?;
    let name = program.instructions.get(cursor as usize)?.kept()?;
    let mut later = program.instructions.iter().skip(cursor as usize + 1);
    let taken = later.any(|instruction| {
        let Instruction::Kernel { node, .. } = instruction;
        (node.resolution_followup()).is_some_and(|(trigger, _)| {
            let mut takes = trigger.takes().iter();
            takes.any(|take| take.kept().is_some_and(|(_, of)| of == name))
        })
    });
    if !taken {
        return None;
    }
    Some(ExilingInstruction {
        stack_id,
        cursor,
        source_block,
        source,
        successors: movement.landed().collect(),
    })
}
