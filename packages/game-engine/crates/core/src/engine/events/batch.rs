//! Event batch commit entry points, draw-instruction progress, and convenience movers.
//!
//! Children:
//! - `apply`: execution of committed batches, event groups, and leaf occurrences
//! - `commit`: batch capacity/authority checks, staging, and batch commit entry points
//! - `facts`: pre-event fact capture, controller-reconciliation facts, and controllerless exile

use std::collections::BTreeSet;

use mtg_contracts::Quantity;
use mtg_view::{PlayerId, Zone};

use super::{BatchCause, EventGroup};
use crate::engine::{
    Actual, DrawProgress, EventFacts, Facet, FacetKind, MoveOutcome, ObjectId, ProposedEvent,
    RulesTxn,
};

mod apply;
mod commit;
mod facts;

impl EventGroup {
    /// CR 701.24c: the shuffle follows the move even if a replacement
    /// diverts the card. The spell's controller need not own the library.
    pub(in crate::engine) fn move_and_shuffle(
        object: ObjectId,
        destination: Zone,
        player: PlayerId,
    ) -> Self {
        Self::Ordered {
            children: vec![
                Self::Occurrence {
                    proposed: ProposedEvent::Move {
                        object,
                        destination,
                    },
                },
                Self::Occurrence {
                    proposed: ProposedEvent::ShuffleLibrary {
                        player,
                        except: vec![],
                    },
                },
            ],
        }
    }
}

impl RulesTxn {
    #[inline]
    pub(crate) fn commit(
        &mut self,
        proposed: ProposedEvent,
        cause: BatchCause,
    ) -> Result<EventFacts, String> {
        commit(self, proposed, cause)
    }

    #[inline]
    pub(in crate::engine) fn settle_draw_instruction(
        &mut self,
        cause: BatchCause,
        player: PlayerId,
        amount: Quantity,
    ) -> Result<DrawProgress, String> {
        settle_draw_instruction(self, cause, player, amount)
    }

    #[inline]
    pub(crate) fn move_object_for(
        &mut self,
        object: ObjectId,
        destination: Zone,
        cause: BatchCause,
    ) -> Result<MoveOutcome, String> {
        move_object_for(self, object, destination, cause)
    }

    #[cfg(any(test, feature = "testkit"))]
    #[inline]
    pub(crate) fn move_object(
        &mut self,
        object: ObjectId,
        destination: Zone,
    ) -> Result<MoveOutcome, String> {
        move_object(self, object, destination)
    }
}

fn commit(
    txn: &mut RulesTxn,
    proposed: ProposedEvent,
    cause: BatchCause,
) -> Result<EventFacts, String> {
    let result = txn.commit_batch(cause, EventGroup::Occurrence { proposed })?;
    result
        .result(&[])
        .cloned()
        .ok_or_else(|| "missing singleton actual outcome".into())
}

fn settle_draw_instruction(
    txn: &mut RulesTxn,
    cause: BatchCause,
    player: PlayerId,
    amount: Quantity,
) -> Result<DrawProgress, String> {
    let (_, journal) = txn.with_actual_journal(|this| {
        this.commit(ProposedEvent::DrawInstruction { player, amount }, cause)
    })?;
    let [actual] = journal.actuals.as_slice() else {
        return Err("unexpected draw instruction actual count".into());
    };
    let Some(Facet::DrawInstruction { count, .. }) = actual.facet(FacetKind::DrawInstruction)
    else {
        return Err("missing settled draw instruction".into());
    };
    Ok(DrawProgress {
        originals: count.clone(),
        children: vec![],
    })
}

impl DrawProgress {
    pub(in crate::engine) fn valid(&self) -> bool {
        let mut keys = BTreeSet::new();
        self.originals > Quantity::zero()
            && self
                .children
                .iter()
                .all(|(key, count)| *count > Quantity::zero() && keys.insert(*key))
    }

    /// Commit one attempt. A positive replacement opens a child sequence,
    /// otherwise the leaf completes one draw at each exhausted depth.
    pub(in crate::engine) fn attempt(
        &mut self,
        txn: &mut RulesTxn,
        player: PlayerId,
        cause: BatchCause,
    ) -> Result<Actual, String> {
        let proposed = ProposedEvent::DrawAttempt {
            player,
            inherited: self.children.iter().map(|(key, _)| *key).collect(),
        };
        let (batch, mut journal) = txn.with_actual_journal(|this| {
            this.commit_batch(cause, EventGroup::Occurrence { proposed })
        })?;
        let [row] = batch.occurrences.as_slice() else {
            return Err("unexpected draw occurrence count".into());
        };
        let actual = journal
            .actuals
            .pop()
            .filter(|_| journal.actuals.is_empty())
            .ok_or("unexpected draw actual count")?;
        if let [application] = row.quantities.as_slice()
            && application.amount > Quantity::zero()
        {
            let [key] = application.applied.as_slice() else {
                return Err("draw expansion requires one replacement".into());
            };
            self.children.push((*key, application.amount.clone()));
        } else {
            while let Some((_, count)) = self.children.last_mut() {
                count.subtract(&Quantity::from(1));
                if *count > Quantity::zero() {
                    break;
                }
                self.children.pop();
            }
        }
        Ok(actual)
    }
}

fn move_object_for(
    txn: &mut RulesTxn,
    object: ObjectId,
    destination: Zone,
    cause: BatchCause,
) -> Result<MoveOutcome, String> {
    let group = EventGroup::Occurrence {
        proposed: ProposedEvent::Move {
            object,
            destination,
        },
    };
    let batch = txn.commit_batch(cause, group)?;
    let path: &[u32] = match batch.group {
        EventGroup::Ordered { .. } => &[0],
        _ => &[],
    };
    batch
        .result(path)
        .and_then(|facts| facts.movement.clone())
        .ok_or_else(|| "movement outcome invariant".into())
}

#[cfg(any(test, feature = "testkit"))]
fn move_object(
    txn: &mut RulesTxn,
    object: ObjectId,
    destination: Zone,
) -> Result<MoveOutcome, String> {
    txn.move_object_for(object, destination, BatchCause::Fixture)
}
