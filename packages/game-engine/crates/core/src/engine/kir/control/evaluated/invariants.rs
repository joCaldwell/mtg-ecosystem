//! Draw-sequence, specialist-resume, address, and step-result invariants.
//! - `address`: step ordering, address validation, and lexical binding scope checks.
//! - `results`: step result, kept-entry, battlefield arrival, and reported-player invariants.

use std::collections::BTreeSet;

use mtg_contracts::kir::{Evaluated, EvaluatedVerb, Node, PlayerExpr, Resolved, Verb};

use super::{StepProgress, StepResult, Task, operands};
use crate::engine::{
    BatchCompletion, DrawProgress, Frame, FrameLink, PlayerDrawAttempts, PlayerId, Quantity,
    RulesTxn,
};

mod address;
mod results;

pub(super) use results::validate_step_result;

impl RulesTxn {
    #[inline]
    pub(in crate::engine::kir::control) fn validate_sequence(
        &self,
        task: &Task,
        progress: &StepProgress,
        verb: &Verb,
        resumed: bool,
    ) -> Result<(), String> {
        validate_sequence(self, task, progress, verb, resumed)
    }

    /// The saved task a suspended draw or specialist transaction resumes.
    #[inline]
    pub(super) fn specialist_resume(&self, frame: &Frame) -> Option<FrameLink> {
        specialist_resume(self, frame)
    }

    /// The frame a replacement order replays, with its saved link, or the
    /// current frame.
    #[inline]
    fn replayed_frame(&self) -> Result<(Option<FrameLink>, &Frame), String> {
        replayed_frame(self)
    }

    /// The current frame is the specialist transaction that resumes the task
    /// saved at `depth`.
    #[inline]
    pub(in crate::engine::kir::control) fn specialist_resumes(&self, depth: usize) -> bool {
        specialist_resumes(self, depth)
    }
}

impl StepProgress {
    /// A draw sequence that has not begun: no attempt, settled count,
    /// result or outcome yet.
    pub(in crate::engine::kir::control) fn unstarted_sequence(&self) -> bool {
        unstarted_sequence(self)
    }
}

fn unstarted_sequence(progress: &StepProgress) -> bool {
    matches!(progress, StepProgress::Sequence {
        players,
        at: 0,
        settled_counts,
        result,
        last: None,
        ..
    } if players.iter().all(|row| row.attempted == Quantity::zero() && row.failed == Quantity::zero())
        && settled_counts.iter().all(Option::is_none)
        && *result == StepResult {
            amount: Some(Quantity::zero()),
            ..StepResult::default()
        })
}

/// CR 608.2h, 121.2c: the member draws of one step were scheduled for every
/// live member when their counts were read, in APNAP order. The member
/// this task resumes into is a later seat, and every seat between them, or
/// after the last, that is still in the game and in the domain has its own
/// task, so no member's draws are dropped, repeated or reordered.
fn validate_member_draws(
    txn: &RulesTxn,
    task: &Task,
    var: u32,
    domain: &PlayerExpr,
) -> Result<(), String> {
    let &[ordinal] = task.iterations.as_slice() else {
        return Err("invalid distributed player task".into());
    };
    let next = match txn.saved_frame(task.resume) {
        Ok(Frame::Kernel { task: next })
            if next.path == task.path && next.bindings.contains_key(&var) =>
        {
            let &[next] = next.iterations.as_slice() else {
                return Err("invalid distributed player task".into());
            };
            Some(next)
        }
        _ => None,
    };
    let seats: Vec<PlayerId> = txn.apnap_seats().collect();
    let domain = txn.control_players(task, domain)?;
    let end = next.map_or(seats.len(), |next| next as usize);
    if next.is_some_and(|next| next <= ordinal)
        || seats
            .get(ordinal as usize + 1..end)
            .ok_or("invalid distributed player task")?
            .iter()
            .any(|seat| txn.is_live(*seat) && domain.contains(seat))
    {
        return Err("member draws differ from their player action".into());
    }
    Ok(())
}

fn validate_sequence_players(
    txn: &RulesTxn,
    players: &[PlayerDrawAttempts],
    at: usize,
    total: &Quantity,
    chosen: &[Quantity],
    settled_counts: &[Option<DrawProgress>],
    resumed: bool,
) -> Result<Quantity, String> {
    let mut attempts = Quantity::zero();
    let mut unique = BTreeSet::new();
    for (index, row) in players.iter().enumerate() {
        let progress = settled_counts[index].as_ref();
        let count = progress.map(|p| &p.originals);
        let total = chosen.get(index).unwrap_or(total);
        let children = progress.is_some_and(|p| !p.children.is_empty());
        if row.attempted.is_negative()
            || row.failed.is_negative()
            || row.failed > row.attempted
            || count.is_some_and(|count| count < total || &row.attempted > count)
            || (count.is_none() && row.attempted != Quantity::zero())
            || !unique.insert(row.player)
            || !txn.state.rules.original_seating.contains(&row.player)
            || (index < at && txn.is_live(row.player) && count != Some(&row.attempted))
            || progress.is_some_and(|p| !p.valid())
            || (children && (index != at || row.attempted == Quantity::zero()))
            || (index == at && count == Some(&row.attempted) && !children && !resumed)
            || (index > at && count.is_some())
        {
            return Err("invalid draw sequence prefix".into());
        }
        attempts.add(&row.attempted);
    }
    Ok(attempts)
}

/// `resumed`: the current frame resumes this task, which may then hold its
/// last recorded draw before advancing past it (CR 702.94a).
fn validate_sequence(
    txn: &RulesTxn,
    task: &Task,
    progress: &StepProgress,
    verb: &Verb,
    resumed: bool,
) -> Result<(), String> {
    let StepProgress::Sequence {
        players,
        at,
        total,
        chosen,
        settled_counts,
        result,
        last,
    } = progress
    else {
        return Err("missing draw sequence progress".into());
    };
    let Some((
        signature,
        Evaluated::PlayerAmount {
            player: operand,
            amount,
        },
    )) = verb.evaluated()
    else {
        return Err("missing sequence signature".into());
    };
    let scope = txn.player_action_scope(task)?;
    // CR 608.2h: a member's count was fixed before the first member drew;
    // one fixed at 0 waits, unstarted, to complete with no draw.
    if *at >= players.len()
        || settled_counts.len() != players.len()
        || total.is_negative()
        || (!chosen.is_empty()
            && (chosen.len() != players.len()
                || chosen
                    .iter()
                    .any(|count| *count <= Quantity::zero() || count > total)))
        || (*total == Quantity::zero() && (scope.is_none() || !unstarted_sequence(progress)))
    {
        return Err("invalid draw sequence position or count".into());
    }
    let attempts =
        validate_sequence_players(txn, players, *at, total, chosen, settled_counts, resumed)?;
    if let Some((var, domain)) = scope {
        // A count settled by an earlier step reads the same now; a count
        // read from the member was fixed against the state before the
        // first member drew, so it is kept as saved.
        if !mtg_contracts::kir::member_amount(var, amount)
            && operands::member_draw_count(txn, task, signature, amount)? != *total
        {
            return Err("invalid member draw quantity".into());
        }
        validate_member_draws(txn, task, var, domain)?;
    }
    if amount.as_fixed().is_some_and(|fixed| fixed != total)
        || (amount.is_announced_x()
            && txn
                .announced_x(txn.entry(txn.kernel_root()?.stack_id)?)?
                .as_ref()
                != Some(total))
        || attempts != Quantity::from(result.events.len() as i64)
        || (last.is_none() != (attempts == Quantity::zero() && *at == 0))
        || result.amount.as_ref().is_none_or(|amount| {
            *amount < Quantity::from(result.objects.len() as i64)
                || *amount > results::cards_drawn(txn, result)
        })
    {
        return Err("invalid draw sequence progress".into());
    }
    // The choices of an optional group or "up to N" draw (`Some(up_to)`).
    let mut parent = task.clone();
    let optional = match parent.path.pop() {
        Some(0) => match txn.node_at(&parent)?.0 {
            Node::Optional { chooser, up_to, .. } if chooser.is_group() || *up_to => Some(*up_to),
            _ => None,
        },
        _ => None,
    };
    // CR 107.1c: only an "up to N" draw keeps each player's own count.
    if !chosen.is_empty() && optional != Some(true) {
        return Err("invalid chosen draw counts".into());
    }
    if let Resolved::Present(expected) = txn.evaluated_players(task, operand)? {
        let mut actual = players
            .iter()
            .filter(|p| txn.is_live(p.player))
            .map(|p| p.player);
        if optional.is_some() {
            let mut next = actual.next();
            for player in expected {
                if next == Some(player) {
                    next = actual.next();
                }
            }
            if next.is_some() {
                return Err("invalid optional draw sequence recipient".into());
            }
        } else if !expected.into_iter().eq(actual) {
            return Err("invalid draw sequence recipient".into());
        }
    }
    let (first_batch, _) = txn.current_work()?;
    let last_completed = txn.kernel_root()?.last_kept_batch();
    if result.events.iter().any(|event| !event.path.is_empty())
        || result
            .events
            .first()
            .zip(last_completed)
            .is_some_and(|(first, last)| first.batch <= last)
    {
        return Err("draw sequence events overlap completed work".into());
    }
    let batches = first_batch..txn.state.rules.next_batch_id;
    txn.validate_result(result, &batches, EvaluatedVerb::Draw)
}

fn specialist_resume(_txn: &RulesTxn, frame: &Frame) -> Option<FrameLink> {
    match frame {
        Frame::SettleBatch { batch } => match &batch.completion {
            BatchCompletion::Evaluated { resume } => Some(*resume),
            _ => None,
        },
        Frame::CounterPlacement { transaction } => transaction.kernel,
        _ => None,
    }
}

// CR 616.1: a replacement order rolls its step back and replays the frame
// it saved, which may itself be a specialist over the kernel.
fn replayed_frame(txn: &RulesTxn) -> Result<(Option<FrameLink>, &Frame), String> {
    match &txn.state.rules.frame {
        Frame::ReplacementOrder { order } => {
            Ok((Some(order.resume), txn.saved_frame(order.resume)?))
        }
        frame => Ok((None, frame)),
    }
}

fn specialist_resumes(txn: &RulesTxn, depth: usize) -> bool {
    let Ok((link, frame)) = txn.replayed_frame() else {
        return false;
    };
    let resume = match frame {
        Frame::Kernel { .. } => link,
        frame => txn.specialist_resume(frame),
    };
    resume.is_some_and(|resume| resume.0 == depth)
        && !matches!(txn.state.rules.frame, Frame::CommanderReturn { .. })
}
