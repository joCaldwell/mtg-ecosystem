//! History reduction from committed actuals (`reduce_history`, `exiling_instruction`).
use mtg_contracts::Instruction;

use crate::engine::history_query::{
    CompletedSpell, ExilingInstruction, HistoryAppearance, HistoryFact, HistoryId,
};
use crate::engine::{BatchCause, DamageKind, DamageRecipient, ObjectId, RulesTxn, Zone};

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
                    appearance: HistoryAppearance::moved(txn, &appearance)?,
                    completed_cast,
                    completing_spell,
                    exiling_instruction: None,
                    state_based: false,
                },
            );
        }
        if let Some(change) = actual.zone_change() {
            // CR 404.1, 700.11: a card is what is printed on it there.
            let card = |object: ObjectId, owner| {
                let printed = txn.physical_definition(object.card)?;
                let appearance = HistoryAppearance {
                    names: vec![],
                    keywords: vec![],
                    object: Some(object),
                    zone: Zone::Graveyard { owner },
                    controller: owner,
                    transforms: 0,
                    face_down: None,
                    copy: None,
                    merged: vec![],
                    token: false,
                    commander: false,
                    // CR 709.4: a split card has both its halves' there.
                    characteristics: printed.card_characteristics().into_owned(),
                };
                Ok::<_, String>(Box::new(appearance))
            };
            if let Zone::Graveyard { owner } = change.from {
                let card = card(change.previous, owner)?;
                push(owner, HistoryFact::LeftGraveyard { card });
            }
            for part in change.arrivals() {
                if let Zone::Graveyard { owner } = part.destination
                    && !txn.is_token_card(&[part.successor])
                {
                    let (from, card) = (change.from, card(part.successor, owner)?);
                    push(owner, HistoryFact::EnteredGraveyard { from, card });
                }
            }
        }
        if let Some((prior, _)) = actual.departure() {
            push(
                prior.controller,
                HistoryFact::Moved {
                    from: Some(Zone::Battlefield),
                    to: actual.zone_change().map(|change| change.destination),
                    appearance: HistoryAppearance::moved(txn, prior)?,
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
                    appearance: HistoryAppearance::moved(txn, prior)?,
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
            let card = actual.zone_change().map(|change| change.successor);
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
        if let Some(Facet::Did {
            player,
            action,
            completion,
        }) = actual.facet(FacetKind::Did)
        {
            push(
                *player,
                HistoryFact::Did {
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
        {
            let source = txn.damage_dealer(hit, resolving_source.as_deref())?;
            let source = Box::new((&source).into());
            let combat = *kind == DamageKind::Combat;
            let amount = hit.amount.clone();
            match hit.recipient {
                DamageRecipient::Player { player } => push(
                    player,
                    HistoryFact::Damaged {
                        source,
                        combat,
                        amount,
                    },
                ),
                DamageRecipient::Permanent { object } => {
                    let object = txn.object_before(object)?;
                    push(
                        object.controller,
                        HistoryFact::ObjectDamaged {
                            object: Box::new((&object).into()),
                            source,
                            combat,
                            amount,
                            excess: hit.excess.clone(),
                        },
                    );
                }
            }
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
        (node.resolution_followup()).is_some_and(|trigger| {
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
